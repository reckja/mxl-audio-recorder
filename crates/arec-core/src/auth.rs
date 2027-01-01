//! Token authentication of `/api/v1` (SPECIFICATION.md 14.1, proposal).
//!
//! One shared secret (`API_TOKEN`). It is sent as `Authorization: Bearer <token>` or, for
//! the browser WebSocket only, as the sub-protocol `arec.token.<token>`. Never in the URL.
//! The token is never logged and never part of an error message.

use std::sync::Arc;

use axum::extract::{Request, State};
use axum::http::{header, HeaderMap, HeaderValue, StatusCode};
use axum::middleware::Next;
use axum::response::{IntoResponse, Response};
use axum::Json;
use serde_json::json;

use crate::config::Secret;

/// Shortest and longest accepted token (characters).
pub const MIN_TOKEN_LEN: usize = 16;
pub const MAX_TOKEN_LEN: usize = 128;
/// Sub-protocol the server always selects on `/api/v1/ws`.
pub const WS_PROTOCOL: &str = "arec.v1";
/// Prefix of the sub-protocol that carries the token (browser WebSocket).
pub const WS_TOKEN_PREFIX: &str = "arec.token.";

/// Check the format of a configured token. The error text never contains the value.
pub fn validate_token(t: &str) -> Result<(), String> {
    let n = t.chars().count();
    if n < MIN_TOKEN_LEN {
        return Err(format!("too short (at least {MIN_TOKEN_LEN} characters)"));
    }
    if n > MAX_TOKEN_LEN {
        return Err(format!("too long (at most {MAX_TOKEN_LEN} characters)"));
    }
    if !t
        .bytes()
        .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'.' | b'_' | b'~'))
    {
        return Err("only the characters A-Z a-z 0-9 - . _ ~ are allowed".into());
    }
    Ok(())
}

/// Compare in constant time with respect to the content: no early exit at the first
/// differing byte. The length of the expected token is not a secret.
pub fn ct_eq(expected: &[u8], given: &[u8]) -> bool {
    let mut diff = u8::from(expected.len() != given.len());
    for (i, e) in expected.iter().enumerate() {
        let g = given.get(i).copied().unwrap_or(0);
        diff |= std::hint::black_box(e ^ g);
    }
    std::hint::black_box(diff) == 0
}

/// The token a request presents: the `Authorization` header wins; without it the
/// `Sec-WebSocket-Protocol` list is searched. `None` if neither carries one.
pub fn presented(headers: &HeaderMap) -> Option<&str> {
    if let Some(v) = headers.get(header::AUTHORIZATION) {
        let v = v.to_str().ok()?;
        let (scheme, rest) = v.split_once(' ')?;
        return scheme.eq_ignore_ascii_case("bearer").then(|| rest.trim());
    }
    headers
        .get_all(header::SEC_WEBSOCKET_PROTOCOL)
        .iter()
        .filter_map(|v| v.to_str().ok())
        .flat_map(|v| v.split(','))
        .find_map(|p| p.trim().strip_prefix(WS_TOKEN_PREFIX))
}

fn unauthorized() -> Response {
    let mut r = (
        StatusCode::UNAUTHORIZED,
        Json(json!({"error": {
            "code": "unauthorized",
            "message": "a valid API token is required (Authorization: Bearer <token>)"
        }})),
    )
        .into_response();
    r.headers_mut()
        .insert(header::WWW_AUTHENTICATE, HeaderValue::from_static("Bearer"));
    r
}

/// Middleware: let the request pass only with the right token.
pub async fn require(State(token): State<Arc<Secret>>, req: Request, next: Next) -> Response {
    let ok = presented(req.headers())
        .map(|t| ct_eq(token.expose().as_bytes(), t.as_bytes()))
        .unwrap_or(false);
    if ok {
        next.run(req).await
    } else {
        unauthorized()
    }
}

/// The start-up line about the state of the authentication (no secret in it).
pub fn startup_notice(token: Option<&Secret>) -> String {
    match token {
        Some(_) => "API authentication is on (API_TOKEN set); /livez, /readyz, /metrics and the web UI files stay open".into(),
        None => "WARNING: API_TOKEN is not set, /api/v1 (REST and WebSocket) is open to everyone who can reach the web port".into(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const GOOD: &str = "abcdefghijklmnop0123456789-._~XYZ";

    #[test]
    fn token_format() {
        assert!(validate_token(GOOD).is_ok());
        assert!(validate_token(&"a".repeat(16)).is_ok());
        assert!(validate_token(&"a".repeat(128)).is_ok());
        assert!(validate_token(&"a".repeat(15))
            .unwrap_err()
            .contains("short"));
        assert!(validate_token(&"a".repeat(129))
            .unwrap_err()
            .contains("long"));
        for bad in [
            "abcdefghijklmnop qrs",
            "abcdefghijklmnop,qrs",
            "abcdefghijklmnopäö1",
            "abcdefghijklmnop\"q",
            "abcdefghijklmnop/q=",
        ] {
            assert!(validate_token(bad).unwrap_err().contains("only"), "{bad}");
        }
    }

    #[test]
    fn errors_never_contain_the_value() {
        let secret = "short secret!";
        assert!(!validate_token(secret).unwrap_err().contains(secret));
        let secret = "has a space in it, long enough";
        assert!(!validate_token(secret).unwrap_err().contains(secret));
    }

    #[test]
    fn comparison_is_exact() {
        assert!(ct_eq(b"abc", b"abc"));
        assert!(!ct_eq(b"abc", b"abd"));
        assert!(!ct_eq(b"abc", b"ab"));
        assert!(!ct_eq(b"abc", b"abcd"));
        assert!(!ct_eq(b"abc", b""));
        assert!(!ct_eq(b"abc", b"abc\0"));
        assert!(!ct_eq(b"ab\0", b"ab"));
        assert!(ct_eq(b"", b""));
    }

    #[test]
    fn comparison_looks_at_every_byte() {
        // A difference in the first or in the last byte is found the same way; there is no
        // early exit (timing itself is not measured here, it would be flaky).
        let a = vec![b'x'; 64];
        let mut first = a.clone();
        first[0] = b'y';
        let mut last = a.clone();
        last[63] = b'y';
        assert!(!ct_eq(&a, &first));
        assert!(!ct_eq(&a, &last));
        assert!(ct_eq(&a, &a.clone()));
    }

    fn headers(pairs: &[(&'static str, &'static str)]) -> HeaderMap {
        let mut h = HeaderMap::new();
        for (k, v) in pairs {
            h.append(*k, HeaderValue::from_static(v));
        }
        h
    }

    #[test]
    fn presented_from_bearer_header() {
        assert_eq!(
            presented(&headers(&[("authorization", "Bearer tok")])),
            Some("tok")
        );
        assert_eq!(
            presented(&headers(&[("authorization", "bearer tok")])),
            Some("tok")
        );
        assert_eq!(
            presented(&headers(&[("authorization", "Basic dG9r")])),
            None
        );
        assert_eq!(presented(&headers(&[("authorization", "tok")])), None);
        assert_eq!(presented(&headers(&[])), None);
    }

    #[test]
    fn presented_from_websocket_protocol() {
        let h = headers(&[("sec-websocket-protocol", "arec.v1, arec.token.tok")]);
        assert_eq!(presented(&h), Some("tok"));
        let h = headers(&[
            ("sec-websocket-protocol", "arec.v1"),
            ("sec-websocket-protocol", "arec.token.t2"),
        ]);
        assert_eq!(presented(&h), Some("t2"));
        assert_eq!(
            presented(&headers(&[("sec-websocket-protocol", "arec.v1")])),
            None
        );
    }

    #[test]
    fn the_header_wins_over_the_protocol() {
        let h = headers(&[
            ("authorization", "Bearer bad"),
            ("sec-websocket-protocol", "arec.token.good"),
        ]);
        assert_eq!(presented(&h), Some("bad"));
    }

    #[test]
    fn notice_has_no_secret() {
        let t = Secret::new(GOOD);
        assert!(!startup_notice(Some(&t)).contains(GOOD));
        assert!(startup_notice(None).starts_with("WARNING"));
    }
}
