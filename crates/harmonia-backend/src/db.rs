//! Database connection, migrations and shared persistence helpers.

use crate::crypto::hash_secret;
use crate::error::AppError;
use crate::state::AppState;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use base64::Engine;
use harmonia_protocol::{
    AccountSummary, DeviceSummary, Platform, SpotifyProfile, TokenPair, ACCESS_TOKEN_PREFIX,
    ACCESS_TOKEN_TTL_SECS, REFRESH_TOKEN_PREFIX, REFRESH_TOKEN_TTL_SECS,
};
use rand::rngs::OsRng;
use rand::RngCore;
use sqlx::sqlite::{SqliteConnectOptions, SqliteJournalMode, SqlitePoolOptions, SqliteSynchronous};
use sqlx::{Row, SqliteConnection, SqlitePool};
use std::str::FromStr;
use std::time::Duration;
use uuid::Uuid;

pub fn now_ms() -> i64 {
    harmonia_spotify::oauth::now_ms()
}

/// 32 random bytes, base64url without padding.
pub fn random_secret() -> String {
    let mut buf = [0u8; 32];
    OsRng.fill_bytes(&mut buf);
    URL_SAFE_NO_PAD.encode(buf)
}

pub fn new_access_token() -> String {
    format!("{ACCESS_TOKEN_PREFIX}{}", random_secret())
}

pub fn new_refresh_token() -> String {
    format!("{REFRESH_TOKEN_PREFIX}{}", random_secret())
}

pub fn new_id() -> String {
    Uuid::new_v4().to_string()
}

/// Create the parent directory of a file-backed SQLite URL when needed.
pub fn ensure_sqlite_parent(database_url: &str) -> std::io::Result<()> {
    let Some(rest) = database_url.strip_prefix("sqlite://") else {
        return Ok(());
    };
    if database_url.contains(":memory:") || database_url.contains("mode=memory") {
        return Ok(());
    }
    let path_part = rest.split('?').next().unwrap_or("");
    if path_part.is_empty() {
        return Ok(());
    }
    let path = std::path::Path::new(path_part);
    if let Some(parent) = path.parent() {
        if !parent.as_os_str().is_empty() {
            std::fs::create_dir_all(parent)?;
        }
    }
    Ok(())
}

pub async fn connect(database_url: &str) -> Result<SqlitePool, sqlx::Error> {
    // Best-effort parent directory creation; a failure surfaces in connect.
    let _ = ensure_sqlite_parent(database_url);
    let options = SqliteConnectOptions::from_str(database_url)?
        .create_if_missing(true)
        .foreign_keys(true)
        .journal_mode(SqliteJournalMode::Wal)
        .synchronous(SqliteSynchronous::Normal)
        .busy_timeout(Duration::from_secs(5));
    let max_connections =
        if database_url.contains(":memory:") || database_url.contains("mode=memory") {
            1
        } else {
            5
        };
    SqlitePoolOptions::new()
        .max_connections(max_connections)
        .acquire_timeout(Duration::from_secs(10))
        .connect_with(options)
        .await
}

pub async fn run_migrations(pool: &SqlitePool) -> Result<(), sqlx::Error> {
    sqlx::query("CREATE TABLE IF NOT EXISTS _migrations (name TEXT PRIMARY KEY, applied_at INTEGER NOT NULL)")
        .execute(pool)
        .await?;
    for (name, sql) in [
        ("0001_init", include_str!("../migrations/0001_init.sql")),
        (
            "0002_sync_and_library",
            include_str!("../migrations/0002_sync_and_library.sql"),
        ),
    ] {
        let applied: Option<String> =
            sqlx::query_scalar("SELECT name FROM _migrations WHERE name = ?")
                .bind(name)
                .fetch_optional(pool)
                .await?;
        if applied.is_none() {
            let mut tx = pool.begin().await?;
            sqlx::raw_sql(sql).execute(&mut *tx).await?;
            sqlx::query("INSERT INTO _migrations (name, applied_at) VALUES (?, ?)")
                .bind(name)
                .bind(now_ms())
                .execute(&mut *tx)
                .await?;
            tx.commit().await?;
        }
    }
    Ok(())
}

pub async fn account_summary(
    conn: &mut SqliteConnection,
    account_id: &str,
) -> Result<AccountSummary, AppError> {
    let row =
        sqlx::query("SELECT id, display_name, avatar_url, created_at FROM accounts WHERE id = ?")
            .bind(account_id)
            .fetch_optional(&mut *conn)
            .await?
            .ok_or_else(|| AppError::internal(format!("account {account_id} missing")))?;
    Ok(AccountSummary {
        id: row.get("id"),
        display_name: row.get("display_name"),
        avatar_url: row.get("avatar_url"),
        created_at: row.get("created_at"),
    })
}

pub async fn spotify_profile(
    conn: &mut SqliteConnection,
    account_id: &str,
) -> Result<Option<SpotifyProfile>, AppError> {
    let row = sqlx::query(
        "SELECT spotify_user_id, display_name, image_url, product FROM spotify_links WHERE account_id = ?",
    )
    .bind(account_id)
    .fetch_optional(&mut *conn)
    .await?;
    Ok(row.map(|row| SpotifyProfile {
        id: row.get("spotify_user_id"),
        display_name: row.get("display_name"),
        image_url: row.get("image_url"),
        product: row.get("product"),
    }))
}

/// Insert token rows for an existing device and return the token pair.
pub async fn issue_tokens_for_device(
    conn: &mut SqliteConnection,
    device_id: &str,
    now: i64,
) -> Result<TokenPair, AppError> {
    let device_row = sqlx::query(
        "SELECT id, account_id, name, platform, created_at, last_seen_at, revoked_at FROM devices WHERE id = ?",
    )
    .bind(device_id)
    .fetch_optional(&mut *conn)
    .await?
    .ok_or_else(|| AppError::unauthorized("Device no longer exists."))?;
    if device_row.get::<Option<i64>, _>("revoked_at").is_some() {
        return Err(AppError::unauthorized("Device has been unlinked."));
    }
    let account_id: String = device_row.get("account_id");
    let platform_raw: String = device_row.get("platform");
    let platform: Platform = platform_raw.parse().unwrap_or(Platform::Windows);

    let account = account_summary(&mut *conn, &account_id).await?;
    let spotify = spotify_profile(&mut *conn, &account_id).await?;

    let access_token = new_access_token();
    let refresh_token = new_refresh_token();
    let access_expires_at = now + ACCESS_TOKEN_TTL_SECS * 1000;
    let refresh_expires_at = now + REFRESH_TOKEN_TTL_SECS * 1000;

    sqlx::query(
        "INSERT INTO device_tokens (id, device_id, token_hash, kind, expires_at, created_at) VALUES (?, ?, ?, 'access', ?, ?)",
    )
    .bind(new_id())
    .bind(device_id)
    .bind(hash_secret(&access_token))
    .bind(access_expires_at)
    .bind(now)
    .execute(&mut *conn)
    .await?;

    sqlx::query(
        "INSERT INTO device_tokens (id, device_id, token_hash, kind, expires_at, created_at) VALUES (?, ?, ?, 'refresh', ?, ?)",
    )
    .bind(new_id())
    .bind(device_id)
    .bind(hash_secret(&refresh_token))
    .bind(refresh_expires_at)
    .bind(now)
    .execute(&mut *conn)
    .await?;

    sqlx::query("UPDATE devices SET last_seen_at = ? WHERE id = ?")
        .bind(now)
        .bind(device_id)
        .execute(&mut *conn)
        .await?;

    Ok(TokenPair {
        access_token,
        refresh_token,
        access_expires_at,
        refresh_expires_at,
        device: DeviceSummary {
            id: device_id.to_string(),
            name: device_row.get("name"),
            platform,
            online: false,
            is_current: true,
            created_at: device_row.get("created_at"),
            last_seen_at: now,
        },
        account,
        spotify,
        server_time: now,
    })
}

/// Create a new device and issue tokens in one call (caller controls the
/// transaction). Returns the token pair.
pub async fn create_device_with_tokens(
    conn: &mut SqliteConnection,
    account_id: &str,
    device_name: &str,
    platform: Platform,
    now: i64,
) -> Result<TokenPair, AppError> {
    let device_id = new_id();
    sqlx::query(
        "INSERT INTO devices (id, account_id, name, platform, created_at, last_seen_at) VALUES (?, ?, ?, ?, ?, ?)",
    )
    .bind(&device_id)
    .bind(account_id)
    .bind(device_name)
    .bind(platform.as_str())
    .bind(now)
    .bind(now)
    .execute(&mut *conn)
    .await?;
    issue_tokens_for_device(&mut *conn, &device_id, now).await
}

/// List non-revoked devices for an account with live presence flags.
pub async fn load_devices(
    state: &AppState,
    account_id: &str,
    current_device_id: Option<&str>,
) -> Result<Vec<DeviceSummary>, AppError> {
    let rows = sqlx::query(
        "SELECT id, name, platform, created_at, last_seen_at FROM devices WHERE account_id = ? AND revoked_at IS NULL ORDER BY created_at ASC",
    )
    .bind(account_id)
    .fetch_all(state.db())
    .await?;
    let account = account_id.to_string();
    Ok(rows
        .into_iter()
        .map(|row| {
            let id: String = row.get("id");
            let platform_raw: String = row.get("platform");
            DeviceSummary {
                online: state.hub().is_online(&account, &id),
                is_current: current_device_id.is_some_and(|current| current == id),
                platform: platform_raw.parse().unwrap_or(Platform::Windows),
                id,
                name: row.get("name"),
                created_at: row.get("created_at"),
                last_seen_at: row.get("last_seen_at"),
            }
        })
        .collect())
}

pub async fn device_summary(
    state: &AppState,
    account_id: &str,
    device_id: &str,
) -> Result<Option<DeviceSummary>, AppError> {
    let row = sqlx::query(
        "SELECT id, name, platform, created_at, last_seen_at FROM devices WHERE id = ? AND account_id = ? AND revoked_at IS NULL",
    )
    .bind(device_id)
    .bind(account_id)
    .fetch_optional(state.db())
    .await?;
    Ok(row.map(|row| {
        let platform_raw: String = row.get("platform");
        let id: String = row.get("id");
        DeviceSummary {
            online: state.hub().is_online(account_id, &id),
            is_current: false,
            platform: platform_raw.parse().unwrap_or(Platform::Windows),
            id,
            name: row.get("name"),
            created_at: row.get("created_at"),
            last_seen_at: row.get("last_seen_at"),
        }
    }))
}
