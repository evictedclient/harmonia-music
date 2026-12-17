//! Harmonia backend binary.

use harmonia_backend::config::Config;
use tracing_subscriber::EnvFilter;

#[tokio::main]
async fn main() {
    let filter = EnvFilter::try_from_default_env()
        .unwrap_or_else(|_| EnvFilter::new("harmonia_backend=info,tower_http=info,warn"));
    tracing_subscriber::fmt()
        .with_env_filter(filter)
        .with_target(false)
        .init();

    let config = match Config::from_env() {
        Ok(config) => config,
        Err(message) => {
            eprintln!("harmonia-backend: configuration error: {message}");
            std::process::exit(2);
        }
    };
    if !config.spotify_configured() {
        tracing::warn!(
            "Spotify credentials are not configured; health and meta endpoints work, but sign-in and catalogue endpoints return 503 until SPOTIFY_CLIENT_ID, SPOTIFY_CLIENT_SECRET and HARMONIA_MASTER_KEY are set"
        );
    }
    if let Err(err) = harmonia_backend::serve(config).await {
        eprintln!("harmonia-backend: {err:#}");
        std::process::exit(1);
    }
}
