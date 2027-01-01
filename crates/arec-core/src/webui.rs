//! Delivery of the built web UI on the web port (SPECIFICATION.md 12.6).
//!
//! The router has only a fallback, so it is merged last: probes, metrics and the API always
//! win. Unknown paths below `/api` answer with the JSON 404 of the API, everything else with
//! a file below `WEB_ROOT` or, for paths without a file extension, `index.html`.

use std::path::{Component, Path, PathBuf};
use std::sync::Arc;

use axum::body::Body;
use axum::http::{header, HeaderValue, Method, StatusCode, Uri};
use axum::response::{IntoResponse, Response};
use axum::Router;

use crate::control::ApiError;

/// The directory the UI is served from (resolved once at start).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WebRoot {
    /// Canonical path of `WEB_ROOT`.
    dir: PathBuf,
}

impl WebRoot {
    /// Check `WEB_ROOT`. `None` when it is missing or has no `index.html` (not an error:
    /// the caller warns and serves no UI).
    pub fn open(dir: &Path) -> Option<Self> {
        let dir = std::fs::canonicalize(dir).ok()?;
        dir.join("index.html").is_file().then_some(Self { dir })
    }

    pub fn dir(&self) -> &Path {
        &self.dir
    }
}

/// Router with only a fallback. `None`: no UI; unknown paths are 404 (JSON below `/api`).
pub fn router(root: Option<WebRoot>) -> Router {
    let root = Arc::new(root);
    Router::new().fallback(move |method: Method, uri: Uri| {
        let root = root.clone();
        async move { respond(root.as_ref().as_ref(), &method, uri.path()).await }
    })
}

async fn respond(root: Option<&WebRoot>, method: &Method, path: &str) -> Response {
    if path == "/api" || path.starts_with("/api/") {
        return ApiError::not_found("there is no such endpoint").into_response();
    }
    let Some(root) = root else {
        return StatusCode::NOT_FOUND.into_response();
    };
    if method != Method::GET && method != Method::HEAD {
        let mut r = StatusCode::METHOD_NOT_ALLOWED.into_response();
        r.headers_mut()
            .insert(header::ALLOW, HeaderValue::from_static("GET, HEAD"));
        return r;
    }
    let Some(segments) = safe_segments(path) else {
        return StatusCode::NOT_FOUND.into_response();
    };
    if !segments.is_empty() {
        if let Some(resp) = file_response(root, &segments).await {
            return resp;
        }
        // A missing file with an extension is a real 404; anything else is a UI route.
        let last = segments.last().map(String::as_str).unwrap_or("");
        if Path::new(last).extension().is_some() {
            return StatusCode::NOT_FOUND.into_response();
        }
    }
    match file_response(root, &["index.html".to_string()]).await {
        Some(r) => r,
        None => StatusCode::NOT_FOUND.into_response(),
    }
}

/// Split and percent-decode a request path. `None` for anything that could leave the root
/// or reach hidden files: `..`, segments starting with `.`, `/` or `\` or NUL inside a
/// decoded segment, invalid UTF-8. Empty segments (`//`, trailing `/`) are dropped.
pub fn safe_segments(path: &str) -> Option<Vec<String>> {
    let mut out = Vec::new();
    for raw in path.split('/') {
        if raw.is_empty() {
            continue;
        }
        let seg = percent_decode(raw)?;
        if seg.is_empty()
            || seg.starts_with('.')
            || seg.contains(['/', '\\', '\0'])
            || Path::new(&seg).components().count() != 1
            || !matches!(
                Path::new(&seg).components().next(),
                Some(Component::Normal(_))
            )
        {
            return None;
        }
        out.push(seg);
    }
    Some(out)
}

fn percent_decode(s: &str) -> Option<String> {
    let b = s.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'%' {
            let hex = std::str::from_utf8(b.get(i + 1..i + 3)?).ok()?;
            out.push(u8::from_str_radix(hex, 16).ok()?);
            i += 3;
        } else {
            out.push(b[i]);
            i += 1;
        }
    }
    String::from_utf8(out).ok()
}

async fn file_response(root: &WebRoot, segments: &[String]) -> Option<Response> {
    let mut candidate = root.dir.clone();
    candidate.extend(segments);
    // Resolve symbolic links; the result must still lie below the root.
    let real = tokio::fs::canonicalize(&candidate).await.ok()?;
    if !real.starts_with(&root.dir) {
        return None;
    }
    if !tokio::fs::metadata(&real).await.ok()?.is_file() {
        return None;
    }
    let data = tokio::fs::read(&real).await.ok()?;
    let name = real.file_name()?.to_string_lossy().into_owned();
    let cache = if name == "index.html" {
        "no-cache"
    } else {
        "public, max-age=3600"
    };
    let mut r = Response::new(Body::from(data));
    let h = r.headers_mut();
    h.insert(
        header::CONTENT_TYPE,
        HeaderValue::from_static(content_type(&name)),
    );
    h.insert(header::CACHE_CONTROL, HeaderValue::from_static(cache));
    h.insert(
        header::X_CONTENT_TYPE_OPTIONS,
        HeaderValue::from_static("nosniff"),
    );
    Some(r)
}

/// Content type by file extension.
pub fn content_type(name: &str) -> &'static str {
    let ext = Path::new(name)
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();
    match ext.as_str() {
        "html" | "htm" => "text/html; charset=utf-8",
        "js" | "mjs" => "text/javascript; charset=utf-8",
        "css" => "text/css; charset=utf-8",
        "json" | "map" => "application/json",
        "svg" => "image/svg+xml",
        "png" => "image/png",
        "ico" => "image/x-icon",
        "woff2" => "font/woff2",
        "txt" | "md" => "text/plain; charset=utf-8",
        _ => "application/octet-stream",
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::http::{self, AppState};
    use axum::http::Request;
    use tower::ServiceExt;

    const INDEX: &str = "<!doctype html><title>aRec</title>";

    fn site() -> tempfile::TempDir {
        let d = tempfile::tempdir().unwrap();
        std::fs::write(d.path().join("index.html"), INDEX).unwrap();
        std::fs::write(d.path().join("app.js"), "console.log(1)").unwrap();
        std::fs::create_dir(d.path().join("sub")).unwrap();
        std::fs::write(d.path().join("sub/a.css"), "a{}").unwrap();
        std::fs::write(d.path().join(".secret"), "hidden").unwrap();
        d
    }

    /// Probes plus UI, as in the binary (the API router has its own tests).
    fn app(dir: Option<&Path>) -> Router {
        let root = dir.and_then(WebRoot::open);
        http::router(AppState::new()).merge(router(root))
    }

    async fn call(app: &Router, method: &str, path: &str) -> Response {
        app.clone()
            .oneshot(
                Request::builder()
                    .method(method)
                    .uri(path)
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap()
    }

    async fn text(r: Response) -> String {
        let b = axum::body::to_bytes(r.into_body(), 1 << 20).await.unwrap();
        String::from_utf8(b.to_vec()).unwrap()
    }

    fn header_of(r: &Response, name: header::HeaderName) -> String {
        r.headers()[name].to_str().unwrap().to_string()
    }

    #[tokio::test]
    async fn root_serves_index_without_cache() {
        let d = site();
        let r = call(&app(Some(d.path())), "GET", "/").await;
        assert_eq!(r.status(), StatusCode::OK);
        assert_eq!(header_of(&r, header::CACHE_CONTROL), "no-cache");
        assert_eq!(
            header_of(&r, header::CONTENT_TYPE),
            "text/html; charset=utf-8"
        );
        assert_eq!(text(r).await, INDEX);
    }

    #[tokio::test]
    async fn files_have_content_type_and_cache() {
        let d = site();
        let a = app(Some(d.path()));
        let r = call(&a, "GET", "/app.js").await;
        assert_eq!(r.status(), StatusCode::OK);
        assert_eq!(
            header_of(&r, header::CONTENT_TYPE),
            "text/javascript; charset=utf-8"
        );
        assert_eq!(header_of(&r, header::CACHE_CONTROL), "public, max-age=3600");
        assert_eq!(text(r).await, "console.log(1)");
        let r = call(&a, "GET", "/sub/a.css").await;
        assert_eq!(
            header_of(&r, header::CONTENT_TYPE),
            "text/css; charset=utf-8"
        );
        let r = call(&a, "GET", "/index.html").await;
        assert_eq!(header_of(&r, header::CACHE_CONTROL), "no-cache");
    }

    #[tokio::test]
    async fn unknown_path_without_extension_falls_back_to_index() {
        let d = site();
        let a = app(Some(d.path()));
        for p in ["/inputs/3", "/sub", "/sub/", "/x//y"] {
            let r = call(&a, "GET", p).await;
            assert_eq!(r.status(), StatusCode::OK, "{p}");
            assert_eq!(text(r).await, INDEX, "{p}");
        }
    }

    #[tokio::test]
    async fn missing_file_with_extension_is_404() {
        let d = site();
        let r = call(&app(Some(d.path())), "GET", "/missing.js").await;
        assert_eq!(r.status(), StatusCode::NOT_FOUND);
    }

    #[tokio::test]
    async fn path_traversal_is_refused() {
        let d = tempfile::tempdir().unwrap();
        let root = d.path().join("web");
        std::fs::create_dir(&root).unwrap();
        std::fs::write(root.join("index.html"), INDEX).unwrap();
        std::fs::write(d.path().join("outside.txt"), "top secret").unwrap();
        let a = app(Some(&root));
        for p in [
            "/../outside.txt",
            "/%2e%2e/outside.txt",
            "/%2E%2E%2Foutside.txt",
            "/sub/../../outside.txt",
            "/..%2foutside.txt",
            "/%2e%2e%5coutside.txt",
            "/.%2e/outside.txt",
            "/a%00b",
            "/%ff",
            "/%zz",
            "/%2",
            "/.hidden",
        ] {
            let r = call(&a, "GET", p).await;
            assert_eq!(r.status(), StatusCode::NOT_FOUND, "{p}");
        }
    }

    #[tokio::test]
    async fn hidden_files_are_not_served() {
        let d = site();
        let r = call(&app(Some(d.path())), "GET", "/.secret").await;
        assert_eq!(r.status(), StatusCode::NOT_FOUND);
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn symlink_out_of_the_root_is_not_followed() {
        let d = tempfile::tempdir().unwrap();
        let root = d.path().join("web");
        std::fs::create_dir(&root).unwrap();
        std::fs::write(root.join("index.html"), INDEX).unwrap();
        std::fs::write(d.path().join("outside.txt"), "top secret").unwrap();
        std::os::unix::fs::symlink(d.path().join("outside.txt"), root.join("link.txt")).unwrap();
        let r = call(&app(Some(&root)), "GET", "/link.txt").await;
        assert_eq!(r.status(), StatusCode::NOT_FOUND);
    }

    #[tokio::test]
    async fn probes_and_metrics_win_over_the_ui() {
        let d = site();
        let a = app(Some(d.path()));
        let r = call(&a, "GET", "/livez").await;
        assert_eq!(text(r).await, "ok\n");
        let r = call(&a, "GET", "/readyz").await;
        assert_eq!(r.status(), StatusCode::SERVICE_UNAVAILABLE);
        let r = call(&a, "GET", "/metrics").await;
        assert!(text(r).await.contains("mxl_recorder_build_info"));
    }

    #[tokio::test]
    async fn unknown_api_paths_are_json_404_not_index() {
        let d = site();
        let a = app(Some(d.path()));
        for p in ["/api", "/api/", "/api/v2/x", "/api/nothing"] {
            let r = call(&a, "GET", p).await;
            assert_eq!(r.status(), StatusCode::NOT_FOUND, "{p}");
            let body = text(r).await;
            let v: serde_json::Value = serde_json::from_str(&body).unwrap();
            assert_eq!(v["error"]["code"], "not_found", "{p}");
        }
        // Also without a UI.
        let r = call(&app(None), "GET", "/api/x").await;
        assert_eq!(r.status(), StatusCode::NOT_FOUND);
        assert!(text(r).await.contains("\"error\""));
    }

    #[tokio::test]
    async fn other_methods_are_405() {
        let d = site();
        let r = call(&app(Some(d.path())), "POST", "/").await;
        assert_eq!(r.status(), StatusCode::METHOD_NOT_ALLOWED);
    }

    #[tokio::test]
    async fn head_works() {
        let d = site();
        let r = call(&app(Some(d.path())), "HEAD", "/").await;
        assert_eq!(r.status(), StatusCode::OK);
    }

    #[tokio::test]
    async fn without_a_root_the_service_has_no_ui() {
        let a = app(None);
        assert_eq!(call(&a, "GET", "/").await.status(), StatusCode::NOT_FOUND);
        assert_eq!(call(&a, "GET", "/livez").await.status(), StatusCode::OK);
    }

    #[tokio::test]
    async fn missing_directory_or_index_means_no_ui() {
        assert!(WebRoot::open(Path::new("/nonexistent/arec-web")).is_none());
        let empty = tempfile::tempdir().unwrap();
        assert!(WebRoot::open(empty.path()).is_none());
        let a = app(Some(empty.path()));
        assert_eq!(call(&a, "GET", "/").await.status(), StatusCode::NOT_FOUND);
        assert_eq!(call(&a, "GET", "/livez").await.status(), StatusCode::OK);
    }

    #[test]
    fn content_types() {
        assert_eq!(content_type("a.svg"), "image/svg+xml");
        assert_eq!(content_type("a.WOFF2"), "font/woff2");
        assert_eq!(content_type("a.bin"), "application/octet-stream");
        assert_eq!(content_type("noext"), "application/octet-stream");
    }

    #[test]
    fn segments() {
        assert_eq!(safe_segments("/"), Some(vec![]));
        assert_eq!(
            safe_segments("/a/b%20c"),
            Some(vec!["a".into(), "b c".into()])
        );
        assert_eq!(safe_segments("/a/../b"), None);
    }
}
