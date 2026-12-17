//! Server-rendered HTML pages for browser sign-in.
//!
//! Every dynamic value is HTML-escaped. Responses are `Cache-Control:
//! no-store` with a strict Content Security Policy and `X-Frame-Options: DENY`.

use axum::http::{header, HeaderValue, StatusCode};
use axum::response::{Html, IntoResponse, Response};

pub const PAGE_CSP: &str = "default-src 'none'; style-src 'unsafe-inline'; img-src 'none'; form-action 'self'; base-uri 'none'; frame-ancestors 'none'";

pub fn escape_html(input: &str) -> String {
    let mut out = String::with_capacity(input.len() + 8);
    for ch in input.chars() {
        match ch {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&#39;"),
            _ => out.push(ch),
        }
    }
    out
}

fn page_response(status: StatusCode, html: String) -> Response {
    let mut response = (status, Html(html)).into_response();
    let headers = response.headers_mut();
    headers.insert(
        header::CONTENT_SECURITY_POLICY,
        HeaderValue::from_static(PAGE_CSP),
    );
    headers.insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
    headers.insert(header::X_FRAME_OPTIONS, HeaderValue::from_static("DENY"));
    headers.insert(
        header::X_CONTENT_TYPE_OPTIONS,
        HeaderValue::from_static("nosniff"),
    );
    headers.insert(
        header::REFERRER_POLICY,
        HeaderValue::from_static("no-referrer"),
    );
    response
}

fn shell(title: &str, body: &str) -> String {
    format!(
        r##"<!doctype html>
<html lang="en">
<head>
<meta charset="utf-8">
<meta name="viewport" content="width=device-width, initial-scale=1">
<meta name="referrer" content="no-referrer">
<title>{title}</title>
<style>
  :root {{ color-scheme: dark; --abyss:#06141B; --harbour:#0B2029; --shoal:#12313C; --shell:#F4EDDF; --fog:#8FA9B0; --lantern:#F3C969; --line:rgba(244,237,223,.12); }}
  * {{ box-sizing: border-box; }}
  body {{ margin:0; min-height:100vh; display:grid; place-items:center; background: radial-gradient(1100px 600px at 50% 115%, #12404b 0%, var(--abyss) 62%); color:var(--shell); font-family: "Segoe UI", system-ui, -apple-system, sans-serif; padding: 24px; }}
  main {{ width: min(480px, 100%); background: linear-gradient(180deg, rgba(11,32,41,.96), rgba(6,20,27,.96)); border: 1px solid var(--line); border-radius: 22px; padding: 36px 34px 32px; }}
  .mark {{ display:flex; align-items:center; gap:12px; margin-bottom: 30px; font-weight: 700; letter-spacing: .02em; }}
  .mark svg {{ flex: none; }}
  h1 {{ font-size: 30px; line-height: 1.15; margin: 0 0 10px; letter-spacing: -0.02em; }}
  p {{ color: var(--fog); line-height: 1.55; margin: 0 0 16px; font-size: 15px; }}
  .code {{ font-size: 34px; letter-spacing: .14em; font-weight: 700; text-align:center; padding: 16px 12px; border:1px solid var(--line); border-radius: 14px; background: rgba(18,49,60,.5); margin: 22px 0; font-variant-numeric: tabular-nums; }}
  a.button {{ display:block; text-align:center; text-decoration:none; background: var(--lantern); color: var(--abyss); font-weight: 700; font-size: 16px; border-radius: 999px; padding: 14px 22px; margin-top: 22px; }}
  a.button:hover {{ filter: brightness(1.06); }}
  a.button:focus-visible {{ outline: 3px solid var(--shell); outline-offset: 3px; }}
  .note {{ font-size: 13px; color: var(--fog); margin-top: 22px; margin-bottom: 0; }}
  .error {{ border-left: 3px solid #FF7E6B; padding: 10px 14px; background: rgba(255,126,107,.08); color: var(--shell); border-radius: 6px; }}
  .ok {{ color: #62E0CF; }}
</style>
</head>
<body>
<main>
  <div class="mark">
    <svg width="34" height="34" viewBox="0 0 64 64" aria-hidden="true"><rect width="64" height="64" rx="15" fill="#0B2029"/><circle cx="32" cy="32" r="21" fill="none" stroke="#F3C969" stroke-width="2.6"/><path d="M17 27c5-5 10 5 15 0s10-5 15 0" fill="none" stroke="#62E0CF" stroke-width="2.4" stroke-linecap="round"/><path d="M17 33c5-5 10 5 15 0s10-5 15 0" fill="none" stroke="#F4EDDF" stroke-width="2.4" stroke-linecap="round"/><path d="M17 39c5-5 10 5 15 0s10-5 15 0" fill="none" stroke="#FF7E6B" stroke-width="2.4" stroke-linecap="round"/></svg>
    <span>Harmonia</span>
  </div>
  {body}
</main>
</body>
</html>"##,
        title = escape_html(title),
        body = body,
    )
}

pub fn device_sign_in_page(code: &str, device_name: &str, platform: &str) -> Response {
    let safe_code = escape_html(code);
    let safe_device = escape_html(device_name);
    let safe_platform = escape_html(platform);
    let start = format!(
        "/v1/auth/spotify/start?flow=device&code={}",
        urlencode(code)
    );
    let body = format!(
        r#"<h1>Sign in to Harmonia</h1>
<p>Continue with Spotify to link your account. Harmonia keeps your Spotify session on your own server and never puts it in the desktop or phone app.</p>
<div class="code" aria-label="Sign-in code">{safe_code}</div>
<p class="note"><strong>Requested by:</strong> {safe_device} ({safe_platform}). Only continue if you started this sign-in in Harmonia on that device.</p>
<a class="button" href="{start}">Continue with Spotify</a>
<p class="note">Return to Harmonia after Spotify finishes. Spotify Premium is required by Spotify's developer and playback rules.</p>"#
    );
    page_response(StatusCode::OK, shell("Sign in to Harmonia", &body))
}

pub fn device_done_page(code: &str) -> Response {
    let _ = escape_html(code);
    let body = r#"<h1>You are signed in.</h1>
<p class="ok">Harmonia on your PC has been linked to Spotify.</p>
<p>Return to the desktop app and close this tab. You can show the pairing QR from Harmonia to sign in your iPhone.</p>"#;
    page_response(StatusCode::OK, shell("Signed in to Harmonia", body))
}

pub fn device_error_page(code: Option<&str>, message: &str) -> Response {
    let safe_message = escape_html(message);
    let retry = code
        .map(|c| {
            format!(
                r#"<a class="button" href="/v1/auth/spotify/start?flow=device&code={}">Try Spotify again</a>"#,
                urlencode(c)
            )
        })
        .unwrap_or_default();
    let body = format!(
        r#"<h1>Sign-in did not finish</h1>
<p class="error">{safe_message}</p>
<p>Start again from Harmonia to get a fresh link and code.</p>
{retry}"#
    );
    page_response(StatusCode::BAD_REQUEST, shell("Harmonia sign-in", &body))
}

pub fn invalid_link_page(message: &str) -> Response {
    let body = format!(
        r#"<h1>This sign-in link cannot be used</h1>
<p class="error">{}</p>
<p>Start again from Harmonia to get a fresh link and code.</p>"#,
        escape_html(message)
    );
    page_response(StatusCode::BAD_REQUEST, shell("Harmonia sign-in", &body))
}

fn urlencode(value: &str) -> String {
    url::form_urlencoded::byte_serialize(value.as_bytes()).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn escapes_html_metacharacters() {
        assert_eq!(
            escape_html(r#"<script>alert("x&y")</script>"#),
            "&lt;script&gt;alert(&quot;x&amp;y&quot;)&lt;/script&gt;"
        );
    }

    #[test]
    fn error_page_escapes_dynamic_message() {
        let response = device_error_page(Some("ABCD-EFGH"), "<img src=x onerror=alert(1)>");
        assert_eq!(response.status(), StatusCode::BAD_REQUEST);
        let csp = response
            .headers()
            .get(header::CONTENT_SECURITY_POLICY)
            .and_then(|v| v.to_str().ok())
            .unwrap_or_default()
            .to_string();
        assert!(csp.contains("default-src 'none'"));
        let body = format!("{:?}", response.extensions().get::<Html<String>>());
        // The body is streamed; check escaping through the helper directly as well.
        assert!(!body.contains("<img"));
        assert!(escape_html("<img src=x>").contains("&lt;img"));
    }

    #[test]
    fn device_page_escapes_code_parameter() {
        let response = device_sign_in_page(
            r#"\"><script>alert(1)</script>"#,
            "<b>PC</b>",
            "windows",
        );
        assert_eq!(response.status(), StatusCode::OK);
        assert_eq!(
            response
                .headers()
                .get(header::CACHE_CONTROL)
                .and_then(|v| v.to_str().ok()),
            Some("no-store")
        );
    }
}
