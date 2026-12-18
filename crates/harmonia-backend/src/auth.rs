//! Authentication: Harmonia device tokens, Spotify OAuth device/mobile flows.

use crate::crypto::hash_secret;
use crate::db::{
    create_device_with_tokens, issue_tokens_for_device, load_devices, new_id, now_ms, random_secret,
};
use crate::error::AppError;
use crate::pages;
use crate::ratelimit::{enforce, ClientPeer};
use crate::state::AppState;
use crate::ws::broadcast_devices_changed;
use axum::extract::{FromRequestParts, Path, Query, State};
use axum::http::header;
use axum::http::request::Parts;
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Redirect, Response};
use axum::Json;
use harmonia_protocol::error_codes::DEVICE_CODE_EXPIRED;
use harmonia_protocol::{
    AccountSummary, DeviceAuthPollRequest, DeviceAuthStart, DeviceAuthStartRequest,
    DevicePollResponse, MeResponse, MobileAuthExchangeRequest, MobileAuthStart,
    MobileAuthStartRequest, Platform, RefreshRequest, SpotifyProfile, TokenPair,
    DEVICE_CODE_TTL_SECS, OAUTH_EXCHANGE_TTL_SECS, PRODUCT_VERSION, PROTOCOL_VERSION,
};
use harmonia_spotify::oauth::{generate_code_verifier, generate_state};
use harmonia_spotify::{code_challenge_s256, SpotifyTokenBundle, SpotifyTokens};
use rand::rngs::OsRng;
use rand::Rng;
use serde::Deserialize;
use sqlx::Row;

/// Authenticated device extracted from `Authorization: Bearer hmn_at_...`.
#[derive(Debug, Clone)]
pub struct AuthDevice {
    pub token_id: String,
    pub device_id: String,
    pub device_name: String,
    pub platform: Platform,
    pub account_id: String,
    pub account: AccountSummary,
}

pub fn bearer_token(headers: &HeaderMap) -> Option<String> {
    let raw = headers.get(header::AUTHORIZATION)?.to_str().ok()?.trim();
    let (scheme, token) = raw.split_once(' ')?;
    if !scheme.eq_ignore_ascii_case("bearer") {
        return None;
    }
    let token = token.trim();
    if token.is_empty() || token.len() > 300 {
        return None;
    }
    Some(token.to_string())
}

pub async fn authenticate_access_token(
    state: &AppState,
    token: &str,
) -> Result<AuthDevice, AppError> {
    let now = now_ms();
    let hash = hash_secret(token);
    let row = sqlx::query(
        "SELECT t.id AS token_id, t.expires_at, t.revoked_at AS token_revoked_at, \
                d.id AS device_id, d.name AS device_name, d.platform, d.account_id, d.revoked_at AS device_revoked_at \
         FROM device_tokens t JOIN devices d ON d.id = t.device_id \
         WHERE t.token_hash = ? AND t.kind = 'access'",
    )
    .bind(&hash)
    .fetch_optional(state.db())
    .await?;
    let Some(row) = row else {
        return Err(AppError::unauthorized("Sign in is required."));
    };
    let revoked_at: Option<i64> = row.get("token_revoked_at");
    let device_revoked_at: Option<i64> = row.get("device_revoked_at");
    let expires_at: i64 = row.get("expires_at");
    if revoked_at.is_some() || device_revoked_at.is_some() || expires_at <= now {
        return Err(AppError::unauthorized(
            "Your session has expired. Sign in again.",
        ));
    }
    let token_id: String = row.get("token_id");
    let device_id: String = row.get("device_id");
    let account_id: String = row.get("account_id");
    let mut conn = state.db().acquire().await?;
    let account = crate::db::account_summary(&mut conn, &account_id).await?;
    let platform_raw: String = row.get("platform");
    Ok(AuthDevice {
        token_id,
        device_id,
        device_name: row.get("device_name"),
        platform: platform_raw.parse().unwrap_or(Platform::Windows),
        account_id,
        account,
    })
}

/// Re-check an established WebSocket session against the database. Used on
/// every sweep and inbound message so token expiry and device revocation close
/// live sockets instead of only blocking new requests.
pub async fn access_token_is_valid(state: &AppState, auth: &AuthDevice) -> bool {
    let now = now_ms();
    let row: Result<Option<i64>, _> = sqlx::query_scalar(
        "SELECT 1 FROM device_tokens t JOIN devices d ON d.id = t.device_id \
         WHERE t.id = ? AND t.device_id = ? AND d.account_id = ? AND t.kind = 'access' \
           AND t.revoked_at IS NULL AND d.revoked_at IS NULL AND t.expires_at > ?",
    )
    .bind(&auth.token_id)
    .bind(&auth.device_id)
    .bind(&auth.account_id)
    .bind(now)
    .fetch_optional(state.db())
    .await;
    matches!(row, Ok(Some(_)))
}

impl FromRequestParts<AppState> for AuthDevice {
    type Rejection = AppError;

    async fn from_request_parts(
        parts: &mut Parts,
        state: &AppState,
    ) -> Result<Self, Self::Rejection> {
        let token = bearer_token(&parts.headers)
            .ok_or_else(|| AppError::unauthorized("Sign in is required."))?;
        authenticate_access_token(state, &token).await
    }
}

// ---------------------------------------------------------------------------
// Helpers
// ---------------------------------------------------------------------------

fn clean_device_name(name: &str) -> Result<String, AppError> {
    let trimmed = name.trim();
    if trimmed.is_empty() || trimmed.chars().count() > 64 {
        return Err(AppError::validation(
            "Device name must be between 1 and 64 characters.",
        ));
    }
    if trimmed.chars().any(|c| c.is_control()) {
        return Err(AppError::validation(
            "Device name contains invalid characters.",
        ));
    }
    Ok(trimmed.to_string())
}

fn validate_user_code(code: &str) -> Result<String, AppError> {
    let trimmed = code.trim().to_ascii_uppercase();
    if trimmed.len() > 16
        || trimmed.is_empty()
        || !trimmed
            .bytes()
            .all(|b| b.is_ascii_uppercase() || b.is_ascii_digit() || b == b'-')
    {
        return Err(AppError::bad_request("Invalid sign-in code."));
    }
    Ok(trimmed)
}

fn generate_user_code() -> String {
    const ALPHABET: &[u8] = b"ABCDEFGHJKLMNPQRSTUVWXYZ23456789";
    let mut rng = OsRng;
    let mut chars = Vec::with_capacity(8);
    for _ in 0..8 {
        let idx = rng.gen_range(0..ALPHABET.len());
        chars.push(ALPHABET[idx] as char);
    }
    format!(
        "{}{}{}{}-{}{}{}{}",
        chars[0], chars[1], chars[2], chars[3], chars[4], chars[5], chars[6], chars[7]
    )
}

fn urlencode(value: &str) -> String {
    url::form_urlencoded::byte_serialize(value.as_bytes()).collect()
}

fn append_query(base: &str, pairs: &[(&str, &str)]) -> String {
    match url::Url::parse(base) {
        Ok(mut url) => {
            {
                let mut query = url.query_pairs_mut();
                for (key, value) in pairs {
                    query.append_pair(key, value);
                }
            }
            url.into()
        }
        Err(_) => format!(
            "{base}?{}",
            pairs
                .iter()
                .map(|(k, v)| format!("{k}={}", urlencode(v)))
                .collect::<Vec<_>>()
                .join("&")
        ),
    }
}

fn error_key_for_page(error: Option<&str>) -> &'static str {
    match error.unwrap_or("") {
        "access_denied" => "access_denied",
        "server_error" => "server_error",
        _ => "server_error",
    }
}

fn error_message(key: &str) -> &'static str {
    match key {
        "access_denied" => "Spotify sign-in was cancelled or denied.",
        _ => "Spotify sign-in did not finish. Try again.",
    }
}

fn mobile_error_redirect(return_to: &str, state: &str, key: &str) -> Response {
    let location = append_query(return_to, &[("error", key), ("state", state)]);
    Redirect::to(&location).into_response()
}

fn device_error_redirect(user_code: Option<&str>, key: &str) -> Response {
    match user_code {
        Some(code) => Redirect::to(&format!(
            "/device?code={}&error={}",
            urlencode(code),
            urlencode(key)
        ))
        .into_response(),
        None => pages::invalid_link_page(error_message(key)).into_response(),
    }
}

/// Upsert the Harmonia account + encrypted Spotify token bundle after OAuth.
async fn link_spotify_account(
    state: &AppState,
    profile: &SpotifyProfile,
    tokens: &SpotifyTokens,
    scopes: Option<&str>,
) -> Result<String, AppError> {
    let now = now_ms();
    let bundle = SpotifyTokenBundle::from_response(tokens.clone(), None, now)
        .map_err(|e| AppError::internal(format!("spotify token bundle: {e}")))?;
    let plaintext = serde_json::to_vec(&bundle)?;
    let sealed = state
        .vault()?
        .seal(&plaintext)
        .map_err(|e| AppError::internal(format!("seal spotify tokens: {e}")))?;

    let mut tx = state.db().begin().await?;
    let existing = sqlx::query("SELECT account_id FROM spotify_links WHERE spotify_user_id = ?")
        .bind(&profile.id)
        .fetch_optional(&mut *tx)
        .await?;
    let account_id = if let Some(row) = existing {
        let account_id: String = row.get("account_id");
        sqlx::query(
            "UPDATE spotify_links SET display_name = ?, image_url = ?, product = ?, token_ciphertext = ?, scopes = ?, updated_at = ? WHERE account_id = ?",
        )
        .bind(&profile.display_name)
        .bind(&profile.image_url)
        .bind(&profile.product)
        .bind(&sealed)
        .bind(scopes)
        .bind(now)
        .bind(&account_id)
        .execute(&mut *tx)
        .await?;
        sqlx::query(
            "UPDATE accounts SET display_name = ?, avatar_url = ?, updated_at = ? WHERE id = ?",
        )
        .bind(&profile.display_name)
        .bind(&profile.image_url)
        .bind(now)
        .bind(&account_id)
        .execute(&mut *tx)
        .await?;
        account_id
    } else {
        let account_id = new_id();
        sqlx::query(
            "INSERT INTO accounts (id, display_name, avatar_url, created_at, updated_at) VALUES (?, ?, ?, ?, ?)",
        )
        .bind(&account_id)
        .bind(&profile.display_name)
        .bind(&profile.image_url)
        .bind(now)
        .bind(now)
        .execute(&mut *tx)
        .await?;
        sqlx::query(
            "INSERT INTO spotify_links (account_id, spotify_user_id, display_name, image_url, product, token_ciphertext, scopes, linked_at, updated_at) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?)",
        )
        .bind(&account_id)
        .bind(&profile.id)
        .bind(&profile.display_name)
        .bind(&profile.image_url)
        .bind(&profile.product)
        .bind(&sealed)
        .bind(scopes)
        .bind(now)
        .bind(now)
        .execute(&mut *tx)
        .await?;
        account_id
    };
    tx.commit().await?;
    Ok(account_id)
}

// ---------------------------------------------------------------------------
// Device sign-in flow
// ---------------------------------------------------------------------------

pub async fn device_start(
    State(state): State<AppState>,
    headers: HeaderMap,
    ClientPeer(peer): ClientPeer,
    Json(req): Json<DeviceAuthStartRequest>,
) -> Result<Json<DeviceAuthStart>, AppError> {
    enforce(
        state.limiter(),
        &headers,
        peer,
        state.config().trust_proxy,
        "device_start",
        30,
        600,
    )?;
    state.spotify()?;
    let device_name = clean_device_name(&req.device_name)?;
    let now = now_ms();
    let device_code = random_secret();
    let user_code = generate_user_code();
    let expires_at = now + DEVICE_CODE_TTL_SECS * 1000;
    sqlx::query(
        "INSERT INTO device_codes (id, device_code_hash, user_code, device_name, platform, status, created_at, expires_at, interval_secs) VALUES (?, ?, ?, ?, ?, 'pending', ?, ?, 2)",
    )
    .bind(new_id())
    .bind(hash_secret(&device_code))
    .bind(&user_code)
    .bind(&device_name)
    .bind(req.platform.as_str())
    .bind(now)
    .bind(expires_at)
    .execute(state.db())
    .await?;
    Ok(Json(DeviceAuthStart {
        verification_url: format!("{}/device?code={}", state.config().public_url, user_code),
        device_code,
        user_code,
        expires_in: DEVICE_CODE_TTL_SECS as u32,
        interval: 2,
    }))
}

#[derive(Debug, Deserialize)]
pub struct DevicePageQuery {
    pub code: Option<String>,
    pub done: Option<String>,
    pub error: Option<String>,
}

pub async fn device_page(
    State(state): State<AppState>,
    Query(query): Query<DevicePageQuery>,
) -> Response {
    if query.done.as_deref() == Some("1") {
        return pages::device_done_page(query.code.as_deref().unwrap_or_default());
    }
    if let Some(error) = query.error.as_deref() {
        let key = error_key_for_page(Some(error));
        return pages::device_error_page(query.code.as_deref(), error_message(key));
    }
    let Some(raw_code) = query.code.as_deref() else {
        return pages::invalid_link_page("The sign-in link has no code.").into_response();
    };
    let Ok(code) = validate_user_code(raw_code) else {
        return pages::invalid_link_page("This sign-in code is not valid.").into_response();
    };
    let now = now_ms();
    let row = sqlx::query(
        "SELECT status, expires_at, device_name, platform FROM device_codes WHERE user_code = ?",
    )
    .bind(&code)
    .fetch_optional(state.db())
    .await;
    match row {
        Ok(Some(row)) => {
            let status: String = row.get("status");
            let expires_at: i64 = row.get("expires_at");
            let device_name: String = row.get("device_name");
            let platform: String = row.get("platform");
            if status == "pending" && expires_at > now {
                pages::device_sign_in_page(&code, &device_name, &platform)
            } else {
                pages::invalid_link_page("This sign-in code has expired or was already used.")
                    .into_response()
            }
        }
        Ok(None) => {
            pages::invalid_link_page("This sign-in code is not recognized.").into_response()
        }
        Err(err) => {
            tracing::error!(error = %err, "device page db error");
            pages::invalid_link_page("Sign-in is temporarily unavailable.").into_response()
        }
    }
}

#[derive(Debug, Deserialize)]
pub struct StartQuery {
    pub flow: Option<String>,
    pub code: Option<String>,
}

/// `GET /v1/auth/spotify/start?flow=device&code=USER-CODE` — begins Spotify OAuth
/// for a browser device sign-in. (Mobile start returns the Spotify URL directly.)
pub async fn spotify_start(
    State(state): State<AppState>,
    headers: HeaderMap,
    ClientPeer(peer): ClientPeer,
    Query(query): Query<StartQuery>,
) -> Result<Response, AppError> {
    enforce(
        state.limiter(),
        &headers,
        peer,
        state.config().trust_proxy,
        "oauth_start",
        40,
        600,
    )?;
    let integration = state.spotify()?;
    if query.flow.as_deref() != Some("device") {
        return Err(AppError::bad_request("Unsupported sign-in flow."));
    }
    let raw_code = query
        .code
        .as_deref()
        .ok_or_else(|| AppError::bad_request("Missing sign-in code."))?;
    let Ok(user_code) = validate_user_code(raw_code) else {
        return Ok(pages::invalid_link_page("This sign-in code is not valid.").into_response());
    };
    let now = now_ms();
    let row = sqlx::query(
        "SELECT device_code_hash, device_name, platform, status, expires_at FROM device_codes WHERE user_code = ?",
    )
    .bind(&user_code)
    .fetch_optional(state.db())
    .await?;
    let Some(row) = row else {
        return Ok(
            pages::invalid_link_page("This sign-in code is not recognized.").into_response(),
        );
    };
    let status: String = row.get("status");
    let expires_at: i64 = row.get("expires_at");
    if status != "pending" || expires_at <= now {
        return Ok(
            pages::invalid_link_page("This sign-in code has expired or was already used.")
                .into_response(),
        );
    }

    let oauth_state = generate_state();
    let verifier = generate_code_verifier();
    let challenge = code_challenge_s256(&verifier);
    let expires_at = now + DEVICE_CODE_TTL_SECS * 1000;
    sqlx::query(
        "INSERT INTO oauth_states (id, state_hash, verifier, flow, device_code_hash, user_code, device_name, platform, created_at, expires_at) VALUES (?, ?, ?, 'device', ?, ?, ?, ?, ?, ?)",
    )
    .bind(new_id())
    .bind(hash_secret(&oauth_state))
    .bind(&verifier)
    .bind(row.get::<String, _>("device_code_hash"))
    .bind(&user_code)
    .bind(row.get::<String, _>("device_name"))
    .bind(row.get::<String, _>("platform"))
    .bind(now)
    .bind(expires_at)
    .execute(state.db())
    .await?;

    let authorize = integration.oauth.authorize_url(
        &state.config().spotify_redirect_uri(),
        &oauth_state,
        &challenge,
    );
    Ok(Redirect::to(&authorize).into_response())
}

#[derive(Debug, Deserialize)]
pub struct CallbackQuery {
    pub code: Option<String>,
    pub state: Option<String>,
    pub error: Option<String>,
}

/// `GET /v1/auth/spotify/callback` — shared OAuth callback for device + mobile flows.
pub async fn spotify_callback(
    State(state): State<AppState>,
    Query(query): Query<CallbackQuery>,
) -> Response {
    let Some(raw_state) = query.state.as_deref().filter(|s| !s.is_empty()) else {
        return pages::invalid_link_page("The sign-in callback is missing its state.")
            .into_response();
    };
    let now = now_ms();
    let state_hash = hash_secret(raw_state);
    let row = sqlx::query(
        "SELECT id, verifier, flow, device_code_hash, user_code, device_name, platform, return_to, expires_at, consumed_at FROM oauth_states WHERE state_hash = ?",
    )
    .bind(&state_hash)
    .fetch_optional(state.db())
    .await;
    let row = match row {
        Ok(Some(row)) => row,
        Ok(None) => {
            return pages::invalid_link_page(
                "This sign-in request is not recognized. Start again from Harmonia.",
            )
            .into_response();
        }
        Err(err) => {
            tracing::error!(error = %err, "oauth callback lookup failed");
            return pages::invalid_link_page("Sign-in is temporarily unavailable.").into_response();
        }
    };
    let expires_at: i64 = row.get("expires_at");
    let consumed_at: Option<i64> = row.get("consumed_at");
    if consumed_at.is_some() || expires_at <= now {
        return pages::invalid_link_page(
            "This sign-in request has expired or was already used. Start again from Harmonia.",
        )
        .into_response();
    }
    let id: String = row.get("id");
    let consumed =
        sqlx::query("UPDATE oauth_states SET consumed_at = ? WHERE id = ? AND consumed_at IS NULL")
            .bind(now)
            .bind(&id)
            .execute(state.db())
            .await;
    match consumed {
        Ok(result) if result.rows_affected() == 1 => {}
        Ok(_) => {
            return pages::invalid_link_page("This sign-in request was already used.")
                .into_response();
        }
        Err(err) => {
            tracing::error!(error = %err, "oauth callback consume failed");
            return pages::invalid_link_page("Sign-in is temporarily unavailable.").into_response();
        }
    }

    let flow: String = row.get("flow");
    let verifier: String = row.get("verifier");
    let device_code_hash: Option<String> = row.get("device_code_hash");
    let user_code: Option<String> = row.get("user_code");
    let device_name: Option<String> = row.get("device_name");
    let return_to: Option<String> = row.get("return_to");

    let is_mobile = flow == "mobile";
    let redirect_error = |key: &str| -> Response {
        if is_mobile {
            let target = return_to
                .clone()
                .filter(|uri| uri == &state.config().mobile_redirect_uri)
                .unwrap_or_else(|| state.config().mobile_redirect_uri.clone());
            mobile_error_redirect(&target, raw_state, key)
        } else {
            device_error_redirect(user_code.as_deref(), key)
        }
    };

    if let Some(error) = query.error.as_deref() {
        let key = error_key_for_page(Some(error));
        return redirect_error(key);
    }
    let Some(code) = query.code.as_deref().filter(|c| !c.is_empty()) else {
        return redirect_error("server_error");
    };
    let Ok(integration) = state.spotify() else {
        return redirect_error("server_error");
    };

    let tokens = match integration
        .oauth
        .exchange_code(code, &state.config().spotify_redirect_uri(), &verifier)
        .await
    {
        Ok(tokens) => tokens,
        Err(err) => {
            tracing::warn!(error = %err, "Spotify token exchange failed");
            return redirect_error("server_error");
        }
    };
    let profile = match integration.api.current_user(&tokens.access_token).await {
        Ok(profile) if !profile.id.trim().is_empty() => profile,
        Ok(_) => {
            tracing::warn!("Spotify profile response had no user id");
            return redirect_error("server_error");
        }
        Err(err) => {
            tracing::warn!(error = %err, "Spotify profile fetch failed");
            return redirect_error("server_error");
        }
    };
    let account_id =
        match link_spotify_account(&state, &profile, &tokens, tokens.scope.as_deref()).await {
            Ok(account_id) => account_id,
            Err(err) => {
                tracing::error!(error = %err, "linking Spotify account failed");
                return redirect_error("server_error");
            }
        };

    if is_mobile {
        let exchange_code = random_secret();
        let exchange_expires = now + OAUTH_EXCHANGE_TTL_SECS * 1000;
        let insert = sqlx::query(
            "INSERT INTO mobile_exchange_codes (id, code_hash, account_id, device_name, created_at, expires_at) VALUES (?, ?, ?, ?, ?, ?)",
        )
        .bind(new_id())
        .bind(hash_secret(&exchange_code))
        .bind(&account_id)
        .bind(device_name.as_deref().unwrap_or("iPhone"))
        .bind(now)
        .bind(exchange_expires)
        .execute(state.db())
        .await;
        if let Err(err) = insert {
            tracing::error!(error = %err, "storing mobile exchange code failed");
            return redirect_error("server_error");
        }
        let target = return_to
            .filter(|uri| uri == &state.config().mobile_redirect_uri)
            .unwrap_or_else(|| state.config().mobile_redirect_uri.clone());
        let location = append_query(&target, &[("code", &exchange_code), ("state", raw_state)]);
        return Redirect::to(&location).into_response();
    }

    // Device flow: approve the waiting browser sign-in.
    let Some(code_hash) = device_code_hash else {
        return pages::invalid_link_page("This sign-in request is incomplete.").into_response();
    };
    let updated = sqlx::query(
        "UPDATE device_codes SET status = 'approved', approved_account_id = ? WHERE device_code_hash = ? AND status = 'pending' AND expires_at > ?",
    )
    .bind(&account_id)
    .bind(&code_hash)
    .bind(now)
    .execute(state.db())
    .await;
    match updated {
        Ok(result) if result.rows_affected() == 1 => {
            let done = format!(
                "/device?code={}&done=1",
                urlencode(user_code.as_deref().unwrap_or_default())
            );
            Redirect::to(&done).into_response()
        }
        Ok(_) => {
            pages::invalid_link_page("This sign-in request has expired. Start again from Harmonia.")
                .into_response()
        }
        Err(err) => {
            tracing::error!(error = %err, "approving device code failed");
            pages::invalid_link_page("Sign-in is temporarily unavailable.").into_response()
        }
    }
}

pub async fn device_poll(
    State(state): State<AppState>,
    headers: HeaderMap,
    ClientPeer(peer): ClientPeer,
    Json(req): Json<DeviceAuthPollRequest>,
) -> Result<Json<DevicePollResponse>, AppError> {
    enforce(
        state.limiter(),
        &headers,
        peer,
        state.config().trust_proxy,
        "device_poll",
        600,
        600,
    )?;
    state.spotify()?;
    if req.device_code.is_empty() || req.device_code.len() > 256 {
        return Err(AppError::bad_request("Invalid device code."));
    }
    let now = now_ms();
    let hash = hash_secret(&req.device_code);
    let row = sqlx::query(
        "SELECT id, device_name, platform, status, approved_account_id, expires_at, interval_secs, last_polled_at FROM device_codes WHERE device_code_hash = ?",
    )
    .bind(&hash)
    .fetch_optional(state.db())
    .await?
    .ok_or_else(|| AppError::not_found("Sign-in request was not found."))?;
    let expires_at: i64 = row.get("expires_at");
    if expires_at <= now {
        return Err(AppError::new(
            StatusCode::GONE,
            DEVICE_CODE_EXPIRED,
            "This sign-in request has expired. Start again from Harmonia.",
        ));
    }
    let id: String = row.get("id");
    let status: String = row.get("status");
    let interval_secs: i64 = row.get("interval_secs");
    match status.as_str() {
        "pending" => {
            let last_polled_at: Option<i64> = row.get("last_polled_at");
            if let Some(last) = last_polled_at {
                if now.saturating_sub(last) < interval_secs * 1000 {
                    sqlx::query("UPDATE device_codes SET last_polled_at = ? WHERE id = ?")
                        .bind(now)
                        .bind(&id)
                        .execute(state.db())
                        .await?;
                    return Ok(Json(DevicePollResponse::SlowDown {
                        interval: (interval_secs + 2).max(4) as u32,
                    }));
                }
            }
            sqlx::query("UPDATE device_codes SET last_polled_at = ? WHERE id = ?")
                .bind(now)
                .bind(&id)
                .execute(state.db())
                .await?;
            Ok(Json(DevicePollResponse::Pending {
                interval: interval_secs.max(1) as u32,
            }))
        }
        "approved" => {
            let account_id: Option<String> = row.get("approved_account_id");
            let Some(account_id) = account_id else {
                return Err(AppError::internal("approved device code has no account"));
            };
            let device_name: String = row.get("device_name");
            let platform_raw: String = row.get("platform");
            let platform: Platform = platform_raw.parse().unwrap_or(Platform::Windows);
            let mut tx = state.db().begin().await?;
            let consumed = sqlx::query(
                "UPDATE device_codes SET status = 'completed' WHERE id = ? AND status = 'approved'",
            )
            .bind(&id)
            .execute(&mut *tx)
            .await?;
            if consumed.rows_affected() != 1 {
                return Err(AppError::new(
                    StatusCode::GONE,
                    DEVICE_CODE_EXPIRED,
                    "This sign-in request was already completed.",
                ));
            }
            let pair = create_device_with_tokens(&mut tx, &account_id, &device_name, platform, now)
                .await?;
            tx.commit().await?;
            broadcast_devices_changed(&state, &account_id, Some(pair.device.clone())).await;
            Ok(Json(DevicePollResponse::Approved {
                token: Box::new(pair),
            }))
        }
        _ => Err(AppError::new(
            StatusCode::GONE,
            DEVICE_CODE_EXPIRED,
            "This sign-in request has already been completed. Start again from Harmonia.",
        )),
    }
}

// ---------------------------------------------------------------------------
// Mobile OAuth fallback
// ---------------------------------------------------------------------------

pub async fn mobile_start(
    State(state): State<AppState>,
    headers: HeaderMap,
    ClientPeer(peer): ClientPeer,
    Json(req): Json<MobileAuthStartRequest>,
) -> Result<Json<MobileAuthStart>, AppError> {
    enforce(
        state.limiter(),
        &headers,
        peer,
        state.config().trust_proxy,
        "mobile_start",
        30,
        600,
    )?;
    let integration = state.spotify()?;
    let device_name = clean_device_name(&req.device_name)?;
    let now = now_ms();
    let oauth_state = generate_state();
    let verifier = generate_code_verifier();
    let challenge = code_challenge_s256(&verifier);
    let expires_at = now + 10 * 60 * 1000;
    sqlx::query(
        "INSERT INTO oauth_states (id, state_hash, verifier, flow, device_name, return_to, created_at, expires_at) VALUES (?, ?, ?, 'mobile', ?, ?, ?, ?)",
    )
    .bind(new_id())
    .bind(hash_secret(&oauth_state))
    .bind(&verifier)
    .bind(&device_name)
    .bind(&state.config().mobile_redirect_uri)
    .bind(now)
    .bind(expires_at)
    .execute(state.db())
    .await?;
    let auth_url = integration.oauth.authorize_url(
        &state.config().spotify_redirect_uri(),
        &oauth_state,
        &challenge,
    );
    Ok(Json(MobileAuthStart {
        auth_url,
        state: oauth_state,
    }))
}

pub async fn mobile_exchange(
    State(state): State<AppState>,
    headers: HeaderMap,
    ClientPeer(peer): ClientPeer,
    Json(req): Json<MobileAuthExchangeRequest>,
) -> Result<Json<TokenPair>, AppError> {
    enforce(
        state.limiter(),
        &headers,
        peer,
        state.config().trust_proxy,
        "mobile_exchange",
        30,
        300,
    )?;
    state.spotify()?;
    if req.exchange_code.is_empty() || req.exchange_code.len() > 256 {
        return Err(AppError::unauthorized("This sign-in code is not valid."));
    }
    let device_name = clean_device_name(&req.device_name)?;
    let now = now_ms();
    let hash = hash_secret(&req.exchange_code);
    let mut tx = state.db().begin().await?;
    let row = sqlx::query(
        "SELECT id, account_id, device_name, expires_at, consumed_at FROM mobile_exchange_codes WHERE code_hash = ?",
    )
    .bind(&hash)
    .fetch_optional(&mut *tx)
    .await?
    .ok_or_else(|| AppError::unauthorized("This sign-in code is not valid."))?;
    let expires_at: i64 = row.get("expires_at");
    let consumed_at: Option<i64> = row.get("consumed_at");
    let id: String = row.get("id");
    if consumed_at.is_some() || expires_at <= now {
        return Err(AppError::unauthorized(
            "This sign-in code has expired. Sign in again.",
        ));
    }
    let updated = sqlx::query(
        "UPDATE mobile_exchange_codes SET consumed_at = ? WHERE id = ? AND consumed_at IS NULL AND expires_at > ?",
    )
    .bind(now)
    .bind(&id)
    .bind(now)
    .execute(&mut *tx)
    .await?;
    if updated.rows_affected() != 1 {
        return Err(AppError::unauthorized(
            "This sign-in code was already used.",
        ));
    }
    let account_id: String = row.get("account_id");
    let pair =
        create_device_with_tokens(&mut tx, &account_id, &device_name, req.platform, now).await?;
    tx.commit().await?;
    broadcast_devices_changed(&state, &account_id, Some(pair.device.clone())).await;
    Ok(Json(pair))
}

// ---------------------------------------------------------------------------
// Refresh, logout, devices
// ---------------------------------------------------------------------------

pub async fn refresh(
    State(state): State<AppState>,
    headers: HeaderMap,
    ClientPeer(peer): ClientPeer,
    Json(req): Json<RefreshRequest>,
) -> Result<Json<TokenPair>, AppError> {
    enforce(
        state.limiter(),
        &headers,
        peer,
        state.config().trust_proxy,
        "refresh",
        240,
        300,
    )?;
    let raw = req.refresh_token.trim();
    if raw.is_empty() || raw.len() > 300 {
        return Err(AppError::unauthorized("Sign in again."));
    }
    let now = now_ms();
    let hash = hash_secret(raw);
    let mut tx = state.db().begin().await?;
    let row = sqlx::query(
        "SELECT t.id AS token_id, t.device_id, t.expires_at, t.revoked_at, d.account_id, d.revoked_at AS device_revoked_at \
         FROM device_tokens t JOIN devices d ON d.id = t.device_id \
         WHERE t.token_hash = ? AND t.kind = 'refresh'",
    )
    .bind(&hash)
    .fetch_optional(&mut *tx)
    .await?;
    let Some(row) = row else {
        return Err(AppError::unauthorized("Sign in again."));
    };
    let token_id: String = row.get("token_id");
    let device_id: String = row.get("device_id");
    let expires_at: i64 = row.get("expires_at");
    let revoked_at: Option<i64> = row.get("revoked_at");
    let device_revoked_at: Option<i64> = row.get("device_revoked_at");
    let account_id: String = row.get("account_id");

    if revoked_at.is_some() {
        // Reuse of an already rotated refresh token: revoke every token for
        // this device. The transaction commits so the revocation persists.
        sqlx::query(
            "UPDATE device_tokens SET revoked_at = COALESCE(revoked_at, ?) WHERE device_id = ?",
        )
        .bind(now)
        .bind(&device_id)
        .execute(&mut *tx)
        .await?;
        tx.commit().await?;
        let kicked = state.hub().kick_device(&account_id, &device_id);
        if kicked {
            broadcast_devices_changed(&state, &account_id, None).await;
        }
        return Err(AppError::unauthorized(
            "This session was replaced. Sign in again.",
        ));
    }
    if expires_at <= now || device_revoked_at.is_some() {
        sqlx::query("UPDATE device_tokens SET revoked_at = ? WHERE id = ? AND revoked_at IS NULL")
            .bind(now)
            .bind(&token_id)
            .execute(&mut *tx)
            .await?;
        tx.commit().await?;
        return Err(AppError::unauthorized(
            "Your session has expired. Sign in again.",
        ));
    }
    let rotated =
        sqlx::query("UPDATE device_tokens SET revoked_at = ? WHERE id = ? AND revoked_at IS NULL")
            .bind(now)
            .bind(&token_id)
            .execute(&mut *tx)
            .await?;
    if rotated.rows_affected() != 1 {
        return Err(AppError::unauthorized("Sign in again."));
    }
    let pair = issue_tokens_for_device(&mut tx, &device_id, now).await?;
    tx.commit().await?;
    Ok(Json(pair))
}

pub async fn me(
    State(state): State<AppState>,
    auth: AuthDevice,
) -> Result<Json<MeResponse>, AppError> {
    let devices = load_devices(&state, &auth.account_id, Some(&auth.device_id)).await?;
    let mut conn = state.db().acquire().await?;
    let spotify = crate::db::spotify_profile(&mut conn, &auth.account_id).await?;
    Ok(Json(MeResponse {
        account: auth.account,
        spotify,
        devices,
        current_device_id: auth.device_id,
        server_time: now_ms(),
    }))
}

pub async fn revoke_current_device(
    State(state): State<AppState>,
    auth: AuthDevice,
) -> Result<StatusCode, AppError> {
    let now = now_ms();
    let mut tx = state.db().begin().await?;
    sqlx::query("UPDATE devices SET revoked_at = ? WHERE id = ? AND account_id = ?")
        .bind(now)
        .bind(&auth.device_id)
        .bind(&auth.account_id)
        .execute(&mut *tx)
        .await?;
    sqlx::query(
        "UPDATE device_tokens SET revoked_at = ? WHERE device_id = ? AND revoked_at IS NULL",
    )
    .bind(now)
    .bind(&auth.device_id)
    .execute(&mut *tx)
    .await?;
    tx.commit().await?;
    state.hub().kick_device(&auth.account_id, &auth.device_id);
    crate::ws::stop_playback_after_device_leave(
        &state,
        &auth.account_id,
        &auth.device_id,
        &auth.device_name,
    )
    .await;
    broadcast_devices_changed(&state, &auth.account_id, None).await;
    Ok(StatusCode::NO_CONTENT)
}

pub async fn revoke_device(
    State(state): State<AppState>,
    auth: AuthDevice,
    Path(device_id): Path<String>,
) -> Result<StatusCode, AppError> {
    if device_id.is_empty() || device_id.len() > 64 {
        return Err(AppError::not_found("Device was not found."));
    }
    if device_id != auth.device_id {
        // Each device keeps its own sign-in. Disconnecting another device must
        // never sign that device out of Harmonia.
        return Err(AppError::forbidden(
            "Each device signs in separately. Sign out on that device instead.",
        ));
    }
    let now = now_ms();
    let mut tx = state.db().begin().await?;
    let updated = sqlx::query(
        "UPDATE devices SET revoked_at = ? WHERE id = ? AND account_id = ? AND revoked_at IS NULL",
    )
    .bind(now)
    .bind(&device_id)
    .bind(&auth.account_id)
    .execute(&mut *tx)
    .await?;
    if updated.rows_affected() == 0 {
        return Err(AppError::not_found("Device was not found."));
    }
    sqlx::query(
        "UPDATE device_tokens SET revoked_at = ? WHERE device_id = ? AND revoked_at IS NULL",
    )
    .bind(now)
    .bind(&device_id)
    .execute(&mut *tx)
    .await?;
    tx.commit().await?;
    state.hub().kick_device(&auth.account_id, &device_id);
    crate::ws::stop_playback_after_device_leave(
        &state,
        &auth.account_id,
        &device_id,
        &auth.device_name,
    )
    .await;
    broadcast_devices_changed(&state, &auth.account_id, None).await;
    Ok(StatusCode::NO_CONTENT)
}

// ---------------------------------------------------------------------------
// Misc public endpoints
// ---------------------------------------------------------------------------

pub async fn healthz(State(state): State<AppState>) -> Json<serde_json::Value> {
    Json(serde_json::json!({
        "status": "ok",
        "version": PRODUCT_VERSION,
        "uptime_secs": state.0.started_at.elapsed().as_secs()
    }))
}

pub async fn meta(State(state): State<AppState>) -> Json<serde_json::Value> {
    Json(serde_json::json!({
        "name": "harmonia-backend",
        "version": PRODUCT_VERSION,
        "protocol_version": PROTOCOL_VERSION,
        "spotify_configured": state.config().spotify_configured(),
    }))
}

pub async fn not_found() -> AppError {
    AppError::not_found("This endpoint does not exist.")
}
