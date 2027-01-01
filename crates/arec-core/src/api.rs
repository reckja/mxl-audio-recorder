//! REST API under `/api/v1` and the WebSocket `/api/v1/ws` (SPECIFICATION.md 12.2, 12.3).
//!
//! The handlers are thin: the commands are in [`crate::control::Recorder`]. Errors are
//! JSON `{"error":{"code","message"}}`.

use std::sync::Arc;
use std::time::Duration;

use axum::body::Bytes;
use axum::extract::ws::{CloseFrame, Message, WebSocket, WebSocketUpgrade};
use axum::extract::{Path, State};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use axum::{Json, Router};
use serde::de::DeserializeOwned;
use serde::{Deserialize, Deserializer};
use serde_json::{json, Value};
use tokio::sync::broadcast;

use crate::config::Secret;
use crate::control::{ApiError, RecordRequest, Recorder};
use crate::http::Mode;
use crate::VERSION;

/// Close code "try again later" for a client that is too slow.
const CLOSE_TOO_SLOW: u16 = 1013;
/// Close code "going away" for the shutdown.
const CLOSE_GOING_AWAY: u16 = 1001;

impl IntoResponse for ApiError {
    fn into_response(self) -> Response {
        (
            self.status,
            Json(json!({"error": {"code": self.code, "message": self.message}})),
        )
            .into_response()
    }
}

type Rec = State<Arc<Recorder>>;
type ApiResult<T> = Result<T, ApiError>;

/// The API routes, mounted on `/api/v1`. Merge with [`crate::http::router`]. With a
/// `token` every request under `/api/v1` (also unknown paths and the WebSocket) must
/// present it first (SPECIFICATION.md 14.1); `None` leaves the API open.
pub fn router(recorder: Arc<Recorder>, token: Option<Secret>) -> Router {
    let api = Router::new()
        .route("/version", get(version))
        .route("/health", get(health))
        .route("/state", get(state))
        .route("/inputs", get(list_inputs).post(create_input))
        .route("/inputs/arm", post(arm_all))
        .route(
            "/inputs/{id}",
            get(get_input).patch(patch_input).delete(delete_input),
        )
        .route("/mode", get(get_mode).put(put_mode))
        .route("/transport", get(get_transport))
        .route("/transport/record", post(record))
        .route("/transport/stop", post(stop))
        .route("/takes", get(list_takes))
        .route("/ring", get(get_ring).put(put_ring))
        .route(
            "/takes/{id}",
            get(get_take).patch(patch_take).delete(delete_take),
        )
        .route("/monitor", get(get_monitor))
        .route(
            "/monitor/{session}",
            get(get_monitor_session)
                .put(put_monitor_session)
                .delete(delete_monitor_session),
        )
        .route("/monitor/{session}/keepalive", post(monitor_keepalive))
        .route("/whep/{*path}", post(whep))
        .route(
            "/downmix",
            get(get_downmix).put(put_downmix).delete(delete_downmix),
        )
        .route("/downmix/reference", get(get_downmix_reference))
        .route("/ws", get(ws))
        .fallback(|| async { ApiError::not_found("there is no such endpoint") })
        .with_state(recorder);
    let api = match token {
        // Added last, so it is the outermost layer and also covers the fallback.
        Some(t) => api.layer(axum::middleware::from_fn_with_state(
            Arc::new(t),
            crate::auth::require,
        )),
        None => api,
    };
    Router::new().nest("/api/v1", api)
}

/// The body of a request: empty means "all defaults", anything else must be valid JSON of
/// the expected shape (unknown fields are refused).
fn body<T: DeserializeOwned + Default>(bytes: &Bytes) -> ApiResult<T> {
    if bytes.iter().all(u8::is_ascii_whitespace) {
        return Ok(T::default());
    }
    serde_json::from_slice(bytes).map_err(|e| ApiError::invalid(format!("invalid body: {e}")))
}

/// Present (also as `null`) or absent: `Some(None)` is `null`.
fn present<'de, D, T>(d: D) -> Result<Option<Option<T>>, D::Error>
where
    D: Deserializer<'de>,
    T: Deserialize<'de>,
{
    Option::<T>::deserialize(d).map(Some)
}

async fn version() -> Json<Value> {
    Json(json!({"name": "aRec", "version": VERSION, "apiVersion": 1}))
}

async fn health(State(r): Rec) -> Json<crate::control::HealthJson> {
    Json(r.health())
}

async fn state(State(r): Rec) -> Json<crate::control::StateJson> {
    Json(r.state_json())
}

async fn list_inputs(State(r): Rec) -> Json<Value> {
    Json(json!({"inputs": r.inputs_json()}))
}

async fn create_input(State(r): Rec) -> ApiResult<(StatusCode, Json<crate::control::InputJson>)> {
    Ok((StatusCode::CREATED, Json(r.create_input().await?)))
}

async fn get_input(State(r): Rec, Path(id): Path<String>) -> ApiResult<Json<Value>> {
    let input = r
        .input(&id)
        .ok_or_else(|| ApiError::not_found(format!("there is no input {id}")))?;
    Ok(Json(serde_json::to_value(input).unwrap_or(Value::Null)))
}

#[derive(Debug, Default, Deserialize)]
#[serde(deny_unknown_fields)]
struct PatchInput {
    #[serde(default, deserialize_with = "present")]
    name: Option<Option<String>>,
    armed: Option<bool>,
    thru: Option<bool>,
}

async fn patch_input(
    State(r): Rec,
    Path(id): Path<String>,
    bytes: Bytes,
) -> ApiResult<Json<crate::control::InputJson>> {
    let p: PatchInput = body(&bytes)?;
    Ok(Json(r.patch_input(&id, p.name, p.armed, p.thru).await?))
}

async fn delete_input(State(r): Rec, Path(id): Path<String>) -> ApiResult<StatusCode> {
    r.remove_input(&id).await?;
    Ok(StatusCode::NO_CONTENT)
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct ArmBody {
    armed: bool,
}

async fn arm_all(State(r): Rec, bytes: Bytes) -> ApiResult<Json<crate::control::ArmAllResult>> {
    let b: ArmBody = serde_json::from_slice(&bytes).map_err(|e| {
        ApiError::invalid(format!(
            "invalid body (expected {{\"armed\": true|false}}): {e}"
        ))
    })?;
    Ok(Json(r.arm_all(b.armed).await?))
}

async fn get_mode(State(r): Rec) -> Json<Value> {
    Json(json!({"mode": r.mode().as_str()}))
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct ModeBody {
    mode: String,
}

async fn put_mode(State(r): Rec, bytes: Bytes) -> ApiResult<Json<Value>> {
    let b: ModeBody = serde_json::from_slice(&bytes).map_err(|e| {
        ApiError::invalid(format!(
            "invalid body (expected {{\"mode\": \"edit\"|\"show\"}}): {e}"
        ))
    })?;
    let mode = match b.mode.as_str() {
        "edit" => Mode::Edit,
        "show" => Mode::Show,
        other => {
            return Err(ApiError::invalid(format!(
                "unknown mode '{other}' (edit or show)"
            )))
        }
    };
    r.set_mode(mode)?;
    Ok(Json(json!({"mode": mode.as_str()})))
}

async fn get_transport(State(r): Rec) -> Json<Value> {
    Json(json!({"recording": r.recording()}))
}

#[derive(Debug, Default, Deserialize)]
#[serde(deny_unknown_fields)]
struct RecordBody {
    name: Option<String>,
    id: Option<String>,
}

async fn record(State(r): Rec, bytes: Bytes) -> ApiResult<(StatusCode, Json<Value>)> {
    let b: RecordBody = body(&bytes)?;
    let rec = r
        .start_recording(RecordRequest {
            name: b.name,
            id: b.id,
        })
        .await?;
    Ok((StatusCode::CREATED, Json(json!({"recording": rec}))))
}

async fn stop(State(r): Rec) -> ApiResult<Json<Value>> {
    Ok(Json(json!({"take": r.stop_recording().await?})))
}

async fn list_takes(State(r): Rec) -> Json<Value> {
    Json(json!({"takes": r.takes().await}))
}

async fn get_take(
    State(r): Rec,
    Path(id): Path<String>,
) -> ApiResult<Json<crate::takes::TakeJson>> {
    Ok(Json(r.take(&id).await?))
}

async fn get_ring(State(r): Rec) -> Json<crate::ring::RingJson> {
    Json(r.ring_json())
}

async fn put_ring(State(r): Rec, bytes: Bytes) -> ApiResult<Json<crate::ring::RingJson>> {
    let p: crate::ring::RingPatch = body(&bytes)?;
    Ok(Json(r.put_ring(p).await?))
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct PatchTake {
    good: bool,
}

async fn patch_take(
    State(r): Rec,
    Path(id): Path<String>,
    bytes: Bytes,
) -> ApiResult<Json<crate::takes::TakeJson>> {
    let p: PatchTake = serde_json::from_slice(&bytes).map_err(|e| {
        ApiError::invalid(format!(
            "invalid body (expected {{\"good\": true|false}}): {e}"
        ))
    })?;
    Ok(Json(r.patch_take(&id, p.good).await?))
}

async fn delete_take(State(r): Rec, Path(id): Path<String>) -> ApiResult<StatusCode> {
    r.delete_take(&id).await?;
    Ok(StatusCode::NO_CONTENT)
}

// ---- monitoring (8.1.2) ---------------------------------------------------------------

async fn get_monitor(State(r): Rec) -> Json<crate::monitor::MonitorStatus> {
    Json(r.monitor_status())
}

#[derive(Debug, Default, Deserialize)]
#[serde(deny_unknown_fields)]
struct MonitorBody {
    #[serde(default)]
    select: Vec<crate::monitor::session::Selection>,
}

async fn put_monitor_session(
    State(r): Rec,
    Path(session): Path<String>,
    bytes: Bytes,
) -> ApiResult<Json<Value>> {
    let b: MonitorBody = body(&bytes)?;
    Ok(Json(match r.monitor_put(&session, b.select)? {
        Some(info) => serde_json::to_value(info).unwrap_or(Value::Null),
        None => json!({"session": session, "state": "stopped"}),
    }))
}

async fn get_monitor_session(
    State(r): Rec,
    Path(session): Path<String>,
) -> ApiResult<Json<crate::monitor::SessionInfo>> {
    Ok(Json(r.monitor_get(&session)?))
}

async fn monitor_keepalive(State(r): Rec, Path(session): Path<String>) -> ApiResult<StatusCode> {
    r.monitor_keepalive(&session)?;
    Ok(StatusCode::NO_CONTENT)
}

async fn delete_monitor_session(
    State(r): Rec,
    Path(session): Path<String>,
) -> ApiResult<StatusCode> {
    r.monitor_delete(&session)?;
    Ok(StatusCode::NO_CONTENT)
}

/// WHEP through the web port (8.1.2): the offer goes on to MediaMTX, status and answer come
/// back. The browser needs no second port.
async fn whep(
    State(r): Rec,
    Path(path): Path<String>,
    headers: axum::http::HeaderMap,
    bytes: Bytes,
) -> ApiResult<Response> {
    let content_type = headers
        .get(axum::http::header::CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
        .unwrap_or("application/sdp")
        .to_string();
    let (status, ctype, out) = r.whep(&path, &content_type, bytes.to_vec()).await?;
    let mut reply =
        Response::builder().status(StatusCode::from_u16(status).unwrap_or(StatusCode::BAD_GATEWAY));
    if let Some(c) = ctype {
        reply = reply.header(axum::http::header::CONTENT_TYPE, c);
    }
    reply
        .body(axum::body::Body::from(out))
        .map_err(|e| ApiError::internal(e.to_string()))
}

async fn get_downmix(State(r): Rec) -> Json<Value> {
    Json(serde_json::to_value(r.downmix()).unwrap_or(Value::Null))
}

async fn put_downmix(State(r): Rec, bytes: Bytes) -> ApiResult<Json<Value>> {
    let v: Value = serde_json::from_slice(&bytes)
        .map_err(|e| ApiError::invalid(format!("invalid body: {e}")))?;
    let d = r.set_downmix(v)?;
    Ok(Json(serde_json::to_value(d).unwrap_or(Value::Null)))
}

async fn delete_downmix(State(r): Rec) -> ApiResult<Json<Value>> {
    Ok(Json(
        serde_json::to_value(r.reset_downmix()?).unwrap_or(Value::Null),
    ))
}

async fn get_downmix_reference() -> Json<Value> {
    Json(serde_json::to_value(crate::monitor::downmix::defaults()).unwrap_or(Value::Null))
}

// ---- WebSocket ------------------------------------------------------------------------

async fn ws(State(r): Rec, upgrade: WebSocketUpgrade) -> Response {
    // The browser offers `arec.v1` next to the token protocol; only `arec.v1` is selected,
    // so the token is never sent back.
    upgrade
        .protocols([crate::auth::WS_PROTOCOL])
        .on_upgrade(move |socket| client(r, socket))
}

/// Send one message; a client that does not take it within `timeout` is gone.
async fn send(socket: &mut WebSocket, msg: Message, timeout: Duration) -> Result<(), ()> {
    match tokio::time::timeout(timeout, socket.send(msg)).await {
        Ok(Ok(())) => Ok(()),
        _ => Err(()),
    }
}

async fn close(socket: &mut WebSocket, code: u16, reason: &'static str, timeout: Duration) {
    let frame = CloseFrame {
        code,
        reason: reason.into(),
    };
    let _ = send(socket, Message::Close(Some(frame)), timeout).await;
}

/// One client: the whole state first, then every message of the broadcast buffer. The
/// sampler and the engine never wait for this task; a client that falls behind the buffer
/// is closed and takes the state again when it reconnects.
async fn client(r: Arc<Recorder>, mut socket: WebSocket) {
    let _count = r.ws_guard();
    let timeout = r.ws_send_timeout();
    // Subscribe first: a change between reading the state and subscribing would be lost.
    let mut rx = r.subscribe();
    let mut closing = r.closing();
    if *closing.borrow() {
        close(&mut socket, CLOSE_GOING_AWAY, "shutting down", timeout).await;
        return;
    }
    let first = json!({"type": "state", "state": r.state_json()}).to_string();
    if send(&mut socket, Message::Text(first.into()), timeout)
        .await
        .is_err()
    {
        return;
    }
    loop {
        tokio::select! {
            msg = rx.recv() => match msg {
                Ok(text) => {
                    if send(&mut socket, Message::Text((*text).into()), timeout).await.is_err() {
                        return;
                    }
                }
                Err(broadcast::error::RecvError::Lagged(_)) => {
                    close(&mut socket, CLOSE_TOO_SLOW, "too slow", timeout).await;
                    return;
                }
                Err(broadcast::error::RecvError::Closed) => return,
            },
            _ = closing.changed() => {
                close(&mut socket, CLOSE_GOING_AWAY, "shutting down", timeout).await;
                return;
            }
            incoming = socket.recv() => match incoming {
                // Clients send nothing we act on; pings are answered by axum.
                Some(Ok(Message::Close(_))) | Some(Err(_)) | None => return,
                Some(Ok(_)) => {}
            },
        }
    }
}

#[cfg(test)]
#[path = "api_tests.rs"]
mod tests;
