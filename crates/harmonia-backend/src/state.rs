//! Process-wide application state shared by all handlers.

use crate::cache::CatalogCache;
use crate::config::Config;
use crate::crypto::Vault;
use crate::error::AppError;
use crate::ratelimit::RateLimiter;
use crate::ws::Hub;
use harmonia_spotify::{OAuthClient, SpotifyApi};
use sqlx::SqlitePool;
use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::Instant;

#[derive(Clone)]
pub struct SpotifyIntegration {
    pub oauth: OAuthClient,
    pub api: SpotifyApi,
}

pub struct Inner {
    pub config: Config,
    pub db: SqlitePool,
    pub http: reqwest::Client,
    pub spotify: Option<SpotifyIntegration>,
    pub vault: Option<Vault>,
    pub hub: Hub,
    pub limiter: RateLimiter,
    pub cache: CatalogCache,
    pub refresh_locks: Mutex<HashMap<String, Arc<tokio::sync::Mutex<()>>>>,
    pub started_at: Instant,
}

#[derive(Clone)]
pub struct AppState(pub Arc<Inner>);

impl AppState {
    pub fn new(config: Config, db: SqlitePool) -> Result<Self, AppError> {
        let http = reqwest::Client::builder()
            .timeout(std::time::Duration::from_secs(20))
            .connect_timeout(std::time::Duration::from_secs(5))
            .user_agent(concat!("HarmoniaBackend/", env!("CARGO_PKG_VERSION")))
            .build()
            .map_err(|e| AppError::internal(format!("http client: {e}")))?;

        let spotify = if config.spotify_configured() {
            let client_id = config.spotify_client_id.clone().unwrap_or_default();
            let client_secret = config.spotify_client_secret.clone().unwrap_or_default();
            let oauth = OAuthClient::new(client_id, client_secret, http.clone()).with_endpoints(
                config.authorize_endpoint.clone(),
                config.token_endpoint.clone(),
            );
            let api = SpotifyApi::with_client(http.clone(), config.api_base.clone());
            Some(SpotifyIntegration { oauth, api })
        } else {
            None
        };
        let vault = config.master_key.map(Vault::new);

        Ok(Self(Arc::new(Inner {
            config,
            db,
            http,
            spotify,
            vault,
            hub: Hub::new(),
            limiter: RateLimiter::new(),
            cache: CatalogCache::new(),
            refresh_locks: Mutex::new(HashMap::new()),
            started_at: Instant::now(),
        })))
    }

    pub fn init(config: Config, db: SqlitePool) -> Result<Self, AppError> {
        Self::new(config, db)
    }

    pub fn config(&self) -> &Config {
        &self.0.config
    }

    pub fn db(&self) -> &SqlitePool {
        &self.0.db
    }

    pub fn hub(&self) -> &Hub {
        &self.0.hub
    }

    pub fn limiter(&self) -> &RateLimiter {
        &self.0.limiter
    }

    pub fn cache(&self) -> &CatalogCache {
        &self.0.cache
    }

    pub fn spotify(&self) -> Result<&SpotifyIntegration, AppError> {
        self.0
            .spotify
            .as_ref()
            .ok_or_else(AppError::spotify_not_configured)
    }

    pub fn vault(&self) -> Result<&Vault, AppError> {
        self.0
            .vault
            .as_ref()
            .ok_or_else(AppError::spotify_not_configured)
    }

    pub fn refresh_lock(&self, account_id: &str) -> Arc<tokio::sync::Mutex<()>> {
        let mut guard = match self.0.refresh_locks.lock() {
            Ok(guard) => guard,
            Err(poisoned) => poisoned.into_inner(),
        };
        guard
            .entry(account_id.to_string())
            .or_insert_with(|| Arc::new(tokio::sync::Mutex::new(())))
            .clone()
    }
}
