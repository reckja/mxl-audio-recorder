//! Minimal HTTP surface: /livez, /readyz, /metrics. The API is in [`crate::api`].

use std::future::Future;
use std::io;
use std::sync::atomic::{AtomicBool, AtomicU8, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use axum::extract::State;
use axum::http::{header, StatusCode};
use axum::response::IntoResponse;
use axum::routing::get;
use axum::Router;
use tokio::net::TcpListener;

/// Operating mode (see SPECIFICATION.md). Default is Edit (Vorschlag).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Mode {
    Edit = 0,
    Show = 1,
}

impl Mode {
    pub fn as_str(self) -> &'static str {
        match self {
            Mode::Edit => "edit",
            Mode::Show => "show",
        }
    }
}

/// Extra metric lines (already in Prometheus text form, prefix `mxl_recorder_`), added by
/// the control layer.
pub type MetricsProvider = Arc<dyn Fn() -> String + Send + Sync>;

#[derive(Default)]
pub struct AppState {
    ready: AtomicBool,
    mode: AtomicU8,
    not_ready_reason: Mutex<Option<String>>,
    metrics: Mutex<Option<MetricsProvider>>,
}

impl std::fmt::Debug for AppState {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("AppState")
            .field("ready", &self.is_ready())
            .field("mode", &self.mode())
            .finish_non_exhaustive()
    }
}

impl AppState {
    pub fn new() -> Arc<Self> {
        Arc::new(Self::default())
    }

    /// Why `/readyz` says 503 (shown in the response text); `None` clears it.
    pub fn set_not_ready_reason(&self, reason: Option<String>) {
        *self
            .not_ready_reason
            .lock()
            .unwrap_or_else(|e| e.into_inner()) = reason;
    }

    /// Add the metrics of the control layer to `/metrics`.
    pub fn set_metrics_provider(&self, provider: MetricsProvider) {
        *self.metrics.lock().unwrap_or_else(|e| e.into_inner()) = Some(provider);
    }

    pub fn set_ready(&self, ready: bool) {
        self.ready.store(ready, Ordering::SeqCst);
    }

    pub fn is_ready(&self) -> bool {
        self.ready.load(Ordering::SeqCst)
    }

    pub fn set_mode(&self, mode: Mode) {
        self.mode.store(mode as u8, Ordering::SeqCst);
    }

    pub fn mode(&self) -> Mode {
        if self.mode.load(Ordering::SeqCst) == Mode::Show as u8 {
            Mode::Show
        } else {
            Mode::Edit
        }
    }
}

pub fn router(state: Arc<AppState>) -> Router {
    Router::new()
        .route("/livez", get(livez))
        .route("/readyz", get(readyz))
        .route("/metrics", get(metrics))
        .with_state(state)
}

async fn livez() -> &'static str {
    "ok\n"
}

async fn readyz(State(s): State<Arc<AppState>>) -> impl IntoResponse {
    if s.is_ready() {
        (StatusCode::OK, "ready\n".to_string())
    } else {
        let reason = s
            .not_ready_reason
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clone();
        let text = match reason {
            Some(r) => format!("not ready: {r}\n"),
            None => "not ready\n".to_string(),
        };
        (StatusCode::SERVICE_UNAVAILABLE, text)
    }
}

/// Render Prometheus text exposition (prefix `mxl_recorder_`).
pub fn render_metrics(state: &AppState) -> String {
    let mut out = String::new();
    out.push_str("# HELP mxl_recorder_build_info Build information.\n");
    out.push_str("# TYPE mxl_recorder_build_info gauge\n");
    out.push_str(&format!(
        "mxl_recorder_build_info{{version=\"{}\"}} 1\n",
        crate::VERSION
    ));
    out.push_str("# HELP mxl_recorder_mode Current operating mode (1 = active).\n");
    out.push_str("# TYPE mxl_recorder_mode gauge\n");
    let active = state.mode();
    for m in [Mode::Edit, Mode::Show] {
        out.push_str(&format!(
            "mxl_recorder_mode{{mode=\"{}\"}} {}\n",
            m.as_str(),
            u8::from(m == active)
        ));
    }
    let provider = state
        .metrics
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .clone();
    if let Some(p) = provider {
        out.push_str(&p());
    }
    out
}

async fn metrics(State(s): State<Arc<AppState>>) -> impl IntoResponse {
    (
        [(
            header::CONTENT_TYPE,
            "text/plain; version=0.0.4; charset=utf-8",
        )],
        render_metrics(&s),
    )
}

#[derive(Debug, PartialEq, Eq)]
pub enum Outcome {
    /// All connections drained within the timeout.
    Graceful,
    /// Timeout expired; remaining connections were dropped.
    TimedOut,
}

/// Serve until `shutdown` resolves, then drain for at most `timeout`.
pub async fn serve(
    listener: TcpListener,
    state: Arc<AppState>,
    shutdown: impl Future<Output = ()>,
    timeout: Duration,
) -> io::Result<Outcome> {
    serve_router(listener, router(state), shutdown, timeout).await
}

/// Like [`serve`] with a finished router (probes plus API).
pub async fn serve_router(
    listener: TcpListener,
    app: Router,
    shutdown: impl Future<Output = ()>,
    timeout: Duration,
) -> io::Result<Outcome> {
    let (tx, rx) = tokio::sync::oneshot::channel::<()>();
    let server = axum::serve(listener, app).with_graceful_shutdown(async {
        let _ = rx.await;
    });
    let mut server = Box::pin(std::future::IntoFuture::into_future(server));
    tokio::pin!(shutdown);
    tokio::select! {
        r = &mut server => return r.map(|_| Outcome::Graceful),
        _ = &mut shutdown => {}
    }
    let _ = tx.send(());
    match tokio::time::timeout(timeout, server).await {
        Ok(r) => r.map(|_| Outcome::Graceful),
        Err(_) => Ok(Outcome::TimedOut),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::body::Body;
    use axum::http::Request;
    use tower::ServiceExt;

    async fn get_path(state: &Arc<AppState>, path: &str) -> (StatusCode, String) {
        let resp = router(state.clone())
            .oneshot(Request::get(path).body(Body::empty()).unwrap())
            .await
            .unwrap();
        let status = resp.status();
        let b = axum::body::to_bytes(resp.into_body(), 1 << 20)
            .await
            .unwrap();
        (status, String::from_utf8(b.to_vec()).unwrap())
    }

    #[tokio::test]
    async fn livez_is_always_ok() {
        let s = AppState::new();
        assert_eq!(get_path(&s, "/livez").await.0, StatusCode::OK);
    }

    #[tokio::test]
    async fn readyz_503_until_ready() {
        let s = AppState::new();
        assert_eq!(
            get_path(&s, "/readyz").await.0,
            StatusCode::SERVICE_UNAVAILABLE
        );
        s.set_ready(true);
        assert_eq!(get_path(&s, "/readyz").await.0, StatusCode::OK);
    }

    #[tokio::test]
    async fn readyz_says_why_it_is_not_ready() {
        let s = AppState::new();
        s.set_not_ready_reason(Some("libmxl is not loaded".into()));
        let (st, body) = get_path(&s, "/readyz").await;
        assert_eq!(st, StatusCode::SERVICE_UNAVAILABLE);
        assert_eq!(body, "not ready: libmxl is not loaded\n");
    }

    #[tokio::test]
    async fn metrics_of_the_control_layer_are_appended() {
        let s = AppState::new();
        s.set_metrics_provider(Arc::new(|| "mxl_recorder_inputs 2\n".to_string()));
        let (_, body) = get_path(&s, "/metrics").await;
        assert!(body.contains("mxl_recorder_build_info"));
        assert!(body.ends_with("mxl_recorder_inputs 2\n"));
    }

    #[tokio::test]
    async fn metrics_have_prefix_build_info_and_mode() {
        let s = AppState::new();
        let (st, body) = get_path(&s, "/metrics").await;
        assert_eq!(st, StatusCode::OK);
        assert!(body.contains("mxl_recorder_build_info{version=\""));
        assert!(body.contains("mxl_recorder_mode{mode=\"edit\"} 1"));
        assert!(body.contains("mxl_recorder_mode{mode=\"show\"} 0"));
        s.set_mode(Mode::Show);
        let (_, body) = get_path(&s, "/metrics").await;
        assert!(body.contains("mxl_recorder_mode{mode=\"show\"} 1"));
        for l in body
            .lines()
            .filter(|l| !l.starts_with('#') && !l.is_empty())
        {
            assert!(l.starts_with("mxl_recorder_"), "{l}");
        }
    }

    #[tokio::test]
    async fn unknown_path_404() {
        let s = AppState::new();
        assert_eq!(get_path(&s, "/nope").await.0, StatusCode::NOT_FOUND);
    }

    #[tokio::test]
    async fn serve_stops_on_shutdown() {
        let l = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let out = serve(l, AppState::new(), async {}, Duration::from_secs(2))
            .await
            .unwrap();
        assert_eq!(out, Outcome::Graceful);
    }
}
