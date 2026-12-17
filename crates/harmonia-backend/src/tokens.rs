//! Spotify token vault access and single-flight access-token refresh.

use crate::db::now_ms;
use crate::error::AppError;
use crate::state::AppState;
use harmonia_protocol::error_codes;
use harmonia_spotify::oauth::SpotifyTokenBundle;
use harmonia_spotify::SpotifyError;
use sqlx::Row;

/// Key used for catalogue cache entries belonging to an account.
pub fn catalog_cache_key(account_id: &str, suffix: &str) -> String {
    format!("{account_id}:catalog:{suffix}")
}

/// Drop every cached catalogue response for an account after a mutation.
pub fn invalidate_catalog(state: &AppState, account_id: &str) {
    state
        .cache()
        .invalidate_prefix(&format!("{account_id}:catalog:"));
}

/// Spotify user id linked to a Harmonia account, or `spotify_not_linked`.
pub async fn spotify_user_id(state: &AppState, account_id: &str) -> Result<String, AppError> {
    state.spotify()?;
    let row = sqlx::query("SELECT spotify_user_id FROM spotify_links WHERE account_id = ?")
        .bind(account_id)
        .fetch_optional(state.db())
        .await?;
    row.map(|row| row.get::<String, _>("spotify_user_id"))
        .ok_or_else(AppError::spotify_not_linked)
}

async fn load_bundle(state: &AppState, account_id: &str) -> Result<SpotifyTokenBundle, AppError> {
    let row = sqlx::query("SELECT token_ciphertext FROM spotify_links WHERE account_id = ?")
        .bind(account_id)
        .fetch_optional(state.db())
        .await?;
    let Some(row) = row else {
        return Err(AppError::spotify_not_linked());
    };
    let sealed: String = row.get("token_ciphertext");
    let plaintext = state
        .vault()?
        .open(&sealed)
        .map_err(|e| AppError::internal(format!("opening Spotify token vault: {e}")))?;
    serde_json::from_slice(&plaintext)
        .map_err(|e| AppError::internal(format!("decoding Spotify token bundle: {e}")))
}

async fn store_bundle(
    state: &AppState,
    account_id: &str,
    bundle: &SpotifyTokenBundle,
) -> Result<(), AppError> {
    let plaintext = serde_json::to_vec(bundle)?;
    let sealed = state
        .vault()?
        .seal(&plaintext)
        .map_err(|e| AppError::internal(format!("sealing Spotify token bundle: {e}")))?;
    sqlx::query(
        "UPDATE spotify_links SET token_ciphertext = ?, updated_at = ? WHERE account_id = ?",
    )
    .bind(&sealed)
    .bind(now_ms())
    .bind(account_id)
    .execute(state.db())
    .await?;
    Ok(())
}

/// Return a valid Spotify access token for the account.
///
/// * `stale_token = None`: refresh when the stored access token is expired or
///   within 30 seconds of expiry.
/// * `stale_token = Some(token)`: called after Spotify answered 401 for that
///   token. Refresh only if the stored token is still that same token (so
///   concurrent requests do not cause duplicate refreshes).
///
/// A per-account async lock serializes refreshes.
pub async fn get_access_token(
    state: &AppState,
    account_id: &str,
    stale_token: Option<&str>,
) -> Result<String, AppError> {
    let integration = state.spotify()?;
    let now = now_ms();
    let bundle = load_bundle(state, account_id).await?;
    let needs_refresh = match stale_token {
        Some(stale) => bundle.access_token == stale,
        None => bundle.is_expired(now, 30),
    };
    if !needs_refresh {
        return Ok(bundle.access_token);
    }

    let lock = state.refresh_lock(account_id);
    let _guard = lock.lock().await;
    let now = now_ms();
    let bundle = load_bundle(state, account_id).await?;
    let needs_refresh = match stale_token {
        Some(stale) => bundle.access_token == stale,
        None => bundle.is_expired(now, 30),
    };
    if !needs_refresh {
        return Ok(bundle.access_token);
    }

    let refreshed = match integration.oauth.refresh_token(&bundle.refresh_token).await {
        Ok(tokens) => tokens,
        Err(SpotifyError::Unauthorized) | Err(SpotifyError::BadRequest(_)) => {
            return Err(AppError::conflict(
                error_codes::SPOTIFY_NOT_LINKED,
                "Spotify access expired. Sign in with Spotify again.",
            ));
        }
        Err(err) => return Err(AppError::from_spotify(err)),
    };
    let new_bundle = SpotifyTokenBundle::from_response(refreshed, Some(&bundle.refresh_token), now)
        .map_err(|e| AppError::internal(format!("Spotify refresh bundle: {e}")))?;
    store_bundle(state, account_id, &new_bundle).await?;
    Ok(new_bundle.access_token)
}

/// Run a Spotify API call with a valid token and one transparent retry after
/// a 401 (refresh + retry).
pub async fn with_spotify_token<T, F, Fut>(
    state: &AppState,
    account_id: &str,
    call: F,
) -> Result<T, AppError>
where
    F: Fn(String) -> Fut,
    Fut: std::future::Future<Output = Result<T, SpotifyError>>,
{
    let token = get_access_token(state, account_id, None).await?;
    match call(token.clone()).await {
        Ok(value) => Ok(value),
        Err(SpotifyError::Unauthorized) => {
            let new_token = get_access_token(state, account_id, Some(&token)).await?;
            call(new_token).await.map_err(AppError::from_spotify)
        }
        Err(err) => Err(AppError::from_spotify(err)),
    }
}
