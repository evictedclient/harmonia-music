//! In-memory fixed-window rate limiting and client IP extraction.
//!
//! X-Forwarded-For is trusted only when `TRUST_PROXY=true` (the Docker/Caddy
//! deployment sets it). Direct connections use the socket peer address.

use crate::error::AppError;
use axum::extract::{ConnectInfo, FromRequestParts};
use axum::http::request::Parts;
use axum::http::HeaderMap;
use std::collections::HashMap;
use std::convert::Infallible;
use std::net::{IpAddr, SocketAddr};
use std::sync::Mutex;
use std::time::{Duration, Instant};

/// Optional peer socket address. Unlike `ConnectInfo<T>`, this extractor never
/// rejects a request when the server was created without connect info (for
/// example in unit tests); the IP then falls back to `"unknown"`.
#[derive(Debug, Clone, Copy)]
pub struct ClientPeer(pub Option<SocketAddr>);

impl<S: Send + Sync> FromRequestParts<S> for ClientPeer {
    type Rejection = Infallible;

    async fn from_request_parts(parts: &mut Parts, _state: &S) -> Result<Self, Self::Rejection> {
        Ok(ClientPeer(
            parts
                .extensions
                .get::<ConnectInfo<SocketAddr>>()
                .map(|info| info.0),
        ))
    }
}

const CLEANUP_THRESHOLD: usize = 4096;

#[derive(Debug)]
struct Bucket {
    window_start: Instant,
    count: u32,
}

#[derive(Debug, Default)]
pub struct RateLimiter {
    buckets: Mutex<HashMap<String, Bucket>>,
}

impl RateLimiter {
    pub fn new() -> Self {
        Self::default()
    }

    /// Returns `Ok(())` when allowed, or `Err(retry_after_secs)`.
    pub fn check(&self, key: &str, limit: u32, window: Duration) -> Result<(), u64> {
        let now = Instant::now();
        let Ok(mut guard) = self.buckets.lock() else {
            // A poisoned limiter must not block sign-in; fail closed softly by
            // refusing the request with a short retry.
            return Err(1);
        };
        if guard.len() > CLEANUP_THRESHOLD {
            guard.retain(|_, bucket| now.duration_since(bucket.window_start) < window);
        }
        let bucket = guard.entry(key.to_string()).or_insert(Bucket {
            window_start: now,
            count: 0,
        });
        if now.duration_since(bucket.window_start) >= window {
            bucket.window_start = now;
            bucket.count = 0;
        }
        if bucket.count >= limit {
            let remaining = window.saturating_sub(now.duration_since(bucket.window_start));
            return Err(remaining.as_secs().max(1));
        }
        bucket.count += 1;
        Ok(())
    }
}

/// Resolve the client IP for rate limiting. X-Forwarded-For is honored only
/// when the server is explicitly configured to trust its reverse proxy.
///
/// Reverse proxies such as Caddy append the address they observed to any
/// client-supplied header, so the right-most valid address is the trustworthy
/// one. Using the left-most value would let clients pick their rate bucket.
pub fn client_ip(headers: &HeaderMap, peer: Option<SocketAddr>, trust_proxy: bool) -> String {
    if trust_proxy {
        if let Some(forwarded) = headers.get("x-forwarded-for").and_then(|v| v.to_str().ok()) {
            if let Some(ip) = forwarded
                .rsplit(',')
                .filter_map(|part| part.trim().parse::<IpAddr>().ok())
                .next()
            {
                return ip.to_string();
            }
        }
    }
    peer.map(|addr| addr.ip().to_string())
        .unwrap_or_else(|| "unknown".to_string())
}

/// Enforce a named per-IP limit, mapping failures to `AppError::rate_limited`.
pub fn enforce(
    limiter: &RateLimiter,
    headers: &HeaderMap,
    peer: Option<SocketAddr>,
    trust_proxy: bool,
    bucket: &str,
    limit: u32,
    window_secs: u64,
) -> Result<(), AppError> {
    let ip = client_ip(headers, peer, trust_proxy);
    let key = format!("{bucket}:{ip}");
    limiter
        .check(&key, limit, Duration::from_secs(window_secs))
        .map_err(AppError::rate_limited)
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::http::HeaderValue;

    #[test]
    fn limits_and_resets() {
        let limiter = RateLimiter::new();
        assert!(limiter.check("k", 2, Duration::from_secs(60)).is_ok());
        assert!(limiter.check("k", 2, Duration::from_secs(60)).is_ok());
        let retry = limiter.check("k", 2, Duration::from_secs(60)).unwrap_err();
        assert!(retry >= 1);
        assert!(limiter.check("other", 2, Duration::from_secs(60)).is_ok());
    }

    #[test]
    fn forwarded_for_is_only_trusted_with_flag() {
        let mut headers = HeaderMap::new();
        // A client may prepend a fake address; the proxy appends the real one.
        headers.insert(
            "x-forwarded-for",
            HeaderValue::from_static("203.0.113.9, 10.0.0.2"),
        );
        let peer = SocketAddr::from(([10, 0, 0, 1], 1234));
        assert_eq!(client_ip(&headers, Some(peer), false), "10.0.0.1");
        assert_eq!(client_ip(&headers, Some(peer), true), "10.0.0.2");
    }

    #[test]
    fn invalid_forwarded_for_falls_back_to_peer() {
        let mut headers = HeaderMap::new();
        headers.insert("x-forwarded-for", HeaderValue::from_static("not-an-ip"));
        let peer = SocketAddr::from(([10, 0, 0, 1], 1234));
        assert_eq!(client_ip(&headers, Some(peer), true), "10.0.0.1");
    }
}
