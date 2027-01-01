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
use axum::routing::{get, patch, post};
use axum::{Json, Router};
use serde::de::DeserializeOwned;
use serde::{Deserialize, Deserializer};
use serde_json::{json, Value};
use tokio::sync::broadcast;

use crate::project::ops::{ClipPatch, Edge, Level, RangeOp};
use crate::project::{Clip, FadeShape, Op};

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
        .route("/takes/{id}/peaks", get(get_peaks))
        .merge(project_routes())
        .merge(export_routes())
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

// ---- project (12.7) -------------------------------------------------------------------

fn export_routes() -> Router<Arc<Recorder>> {
    Router::new()
        .route("/exports", get(list_exports).post(create_export))
        .route("/exports/{id}", get(get_export).delete(delete_export))
        .route("/exports/{id}/cancel", post(cancel_export))
        .route("/exports/{id}/files/{name}", get(export_file))
        .route("/exports/{id}/download", get(export_download))
}

async fn create_export(State(r): Rec, bytes: Bytes) -> ApiResult<(StatusCode, Json<Value>)> {
    let job = r.export_create(&bytes)?;
    Ok((StatusCode::CREATED, Json(json!(job))))
}

async fn list_exports(State(r): Rec) -> Json<Value> {
    Json(json!({"exports": r.export_list()}))
}

async fn get_export(State(r): Rec, Path(id): Path<String>) -> ApiResult<Json<Value>> {
    Ok(Json(json!(r.export_get(&id)?)))
}

async fn cancel_export(State(r): Rec, Path(id): Path<String>) -> ApiResult<Json<Value>> {
    Ok(Json(json!(r.export_cancel(&id)?)))
}

async fn delete_export(State(r): Rec, Path(id): Path<String>) -> ApiResult<StatusCode> {
    r.export_delete(&id)?;
    Ok(StatusCode::NO_CONTENT)
}

/// A body fed by a blocking job through a small bounded channel: memory stays bounded and a
/// client that goes away stops the job.
fn blocking_body(
    job: impl FnOnce(&mut ChanWriter, &dyn Fn() -> bool) -> std::io::Result<()> + Send + 'static,
) -> axum::body::Body {
    let (tx, rx) = tokio::sync::mpsc::channel::<Result<Bytes, std::io::Error>>(4);
    tokio::task::spawn_blocking(move || {
        let mut w = ChanWriter {
            tx: tx.clone(),
            buf: Vec::with_capacity(CHUNK),
        };
        let gone = || tx.is_closed();
        let r = job(&mut w, &gone).and_then(|()| w.flush_chunk());
        if let Err(e) = r {
            let _ = tx.blocking_send(Err(e));
        }
    });
    axum::body::Body::from_stream(futures::stream::unfold(rx, |mut rx| async move {
        rx.recv().await.map(|item| (item, rx))
    }))
}

const CHUNK: usize = 256 * 1024;

struct ChanWriter {
    tx: tokio::sync::mpsc::Sender<Result<Bytes, std::io::Error>>,
    buf: Vec<u8>,
}

impl ChanWriter {
    fn flush_chunk(&mut self) -> std::io::Result<()> {
        if self.buf.is_empty() {
            return Ok(());
        }
        let b = Bytes::from(std::mem::replace(&mut self.buf, Vec::with_capacity(CHUNK)));
        self.tx
            .blocking_send(Ok(b))
            .map_err(|_| std::io::Error::from(std::io::ErrorKind::BrokenPipe))
    }
}

impl std::io::Write for ChanWriter {
    fn write(&mut self, data: &[u8]) -> std::io::Result<usize> {
        self.buf.extend_from_slice(data);
        if self.buf.len() >= CHUNK {
            self.flush_chunk()?;
        }
        Ok(data.len())
    }

    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

async fn export_file(
    State(r): Rec,
    Path((id, name)): Path<(String, String)>,
) -> ApiResult<Response> {
    let (path, len) = r.export_file(&id, &name)?;
    let body = blocking_body(move |w, gone| {
        use std::io::{Read, Write};
        let mut f = std::fs::File::open(path)?;
        let mut buf = vec![0u8; 64 * 1024];
        loop {
            if gone() {
                return Err(std::io::Error::from(std::io::ErrorKind::BrokenPipe));
            }
            let n = f.read(&mut buf)?;
            if n == 0 {
                return Ok(());
            }
            w.write_all(&buf[..n])?;
        }
    });
    Ok(attachment("audio/wav", &name, Some(len), body))
}

async fn export_download(State(r): Rec, Path(id): Path<String>) -> ApiResult<Response> {
    let entries = r.export_zip(&id)?;
    let body = blocking_body(move |w, gone| crate::export::zip::write_zip(w, &entries, gone));
    Ok(attachment(
        "application/zip",
        &format!("export-{}.zip", &id[..8.min(id.len())]),
        None,
        body,
    ))
}

/// File names are restricted to `A-Za-z0-9äöüÄÖÜ_.-` (SPECIFICATION.md 9.3), so the
/// quoted name needs no escaping; others are replaced to be safe.
fn attachment(ct: &'static str, name: &str, len: Option<u64>, body: axum::body::Body) -> Response {
    let safe: String = name
        .chars()
        .map(|c| {
            if c.is_ascii_graphic() && c != '"' && c != '\\' {
                c
            } else {
                '_'
            }
        })
        .collect();
    let mut resp = Response::new(body);
    let h = resp.headers_mut();
    h.insert("content-type", axum::http::HeaderValue::from_static(ct));
    if let Ok(v) = axum::http::HeaderValue::from_str(&format!("attachment; filename=\"{safe}\"")) {
        h.insert("content-disposition", v);
    }
    if let Some(n) = len {
        h.insert("content-length", axum::http::HeaderValue::from(n));
    }
    resp
}

fn project_routes() -> Router<Arc<Recorder>> {
    Router::new()
        .route("/project", get(get_project).put(put_project))
        .route("/project/undo", post(project_undo))
        .route("/project/redo", post(project_redo))
        .route("/project/groups", post(create_group))
        .route(
            "/project/groups/{id}",
            patch(patch_group).delete(delete_group),
        )
        .route("/project/tracks/{id}", patch(patch_track))
        .route("/project/clips/split", post(clips_split))
        .route("/project/clips/delete", post(clips_delete))
        .route("/project/clips/duplicate", post(clips_duplicate))
        .route("/project/clips/move", post(clips_move))
        .route("/project/clips/drop", post(clips_drop))
        .route("/project/clips/trim", post(clips_trim))
        .route("/project/clips/patch", post(clips_patch))
        .route("/project/clips/paste", post(clips_paste))
        .route("/project/clips/{id}", get(get_clip).patch(patch_clip))
        .route("/project/clips/{id}/sync", post(clip_sync))
        .route("/project/range", post(project_range))
        .route("/project/envs", axum::routing::put(put_env))
        .route("/project/envs/{id}", axum::routing::delete(delete_env))
        .route("/project/markers", post(create_marker))
        .route(
            "/project/markers/{id}",
            patch(patch_marker).delete(delete_marker),
        )
        .route("/project/takes/{id}", patch(patch_project_take))
        .route("/project/takes/{id}/insert", post(take_insert))
        .route("/project/takes/{id}/remove", post(take_remove))
}

/// A body that must be present and have the expected shape; `coalesce` (12.7) is taken out
/// first.
fn strict<T: DeserializeOwned>(bytes: &Bytes) -> ApiResult<(T, Option<String>)> {
    let mut v: Value = serde_json::from_slice(bytes)
        .map_err(|e| ApiError::invalid(format!("invalid body: {e}")))?;
    let coalesce = match v.as_object_mut().and_then(|o| o.remove("coalesce")) {
        None | Some(Value::Null) => None,
        Some(Value::String(s)) => Some(s),
        Some(_) => return Err(ApiError::invalid("coalesce must be a text")),
    };
    let t =
        serde_json::from_value(v).map_err(|e| ApiError::invalid(format!("invalid body: {e}")))?;
    Ok((t, coalesce))
}

async fn get_project(State(r): Rec) -> Json<Value> {
    Json(r.project_json())
}

async fn put_project(State(r): Rec, bytes: Bytes) -> ApiResult<Json<Value>> {
    Ok(Json(r.project_import(&bytes)?))
}

async fn project_undo(State(r): Rec) -> ApiResult<Json<Value>> {
    Ok(Json(r.project_undo(false)?))
}

async fn project_redo(State(r): Rec) -> ApiResult<Json<Value>> {
    Ok(Json(r.project_undo(true)?))
}

async fn run(r: &Arc<Recorder>, op: Op, coalesce: Option<String>) -> ApiResult<Json<Value>> {
    Ok(Json(r.project_apply(op, coalesce).await?))
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct GroupBody {
    name: Option<String>,
    color: Option<String>,
    index: Option<usize>,
    collapsed: Option<bool>,
}

async fn create_group(State(r): Rec, bytes: Bytes) -> ApiResult<(StatusCode, Json<Value>)> {
    let b: GroupBody = if bytes.iter().all(u8::is_ascii_whitespace) {
        GroupBody {
            name: None,
            color: None,
            index: None,
            collapsed: None,
        }
    } else {
        strict(&bytes)?.0
    };
    if b.index.is_some() || b.collapsed.is_some() {
        return Err(ApiError::invalid("only name and color can be given"));
    }
    let v = r
        .project_apply(
            Op::CreateGroup {
                name: b.name,
                color: b.color,
            },
            None,
        )
        .await?;
    Ok((StatusCode::CREATED, Json(v)))
}

async fn patch_group(
    State(r): Rec,
    Path(id): Path<String>,
    bytes: Bytes,
) -> ApiResult<Json<Value>> {
    let (b, c): (GroupBody, _) = strict(&bytes)?;
    if let Some(collapsed) = b.collapsed {
        if b.name.is_some() || b.color.is_some() || b.index.is_some() {
            return Err(ApiError::invalid(
                "collapsed is sent on its own (it is not an undo step)",
            ));
        }
        return run(&r, Op::CollapseGroup { id, collapsed }, c).await;
    }
    run(
        &r,
        Op::UpdateGroup {
            id,
            name: b.name,
            color: b.color,
            index: b.index,
        },
        c,
    )
    .await
}

async fn delete_group(State(r): Rec, Path(id): Path<String>) -> ApiResult<Json<Value>> {
    run(&r, Op::DeleteGroup { id }, None).await
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct TrackBody {
    group_id: Option<String>,
    index: Option<usize>,
    #[serde(default, deserialize_with = "crate::project::ops::present")]
    color: Option<Option<String>>,
    #[serde(default, deserialize_with = "crate::project::ops::present")]
    height: Option<Option<u32>>,
    mute: Option<bool>,
    solo: Option<bool>,
    expanded: Option<bool>,
    folded: Option<bool>,
}

async fn patch_track(
    State(r): Rec,
    Path(id): Path<String>,
    bytes: Bytes,
) -> ApiResult<Json<Value>> {
    let (b, c): (TrackBody, _) = strict(&bytes)?;
    let flags = b.mute.is_some() || b.solo.is_some() || b.expanded.is_some() || b.folded.is_some();
    let structure =
        b.group_id.is_some() || b.index.is_some() || b.color.is_some() || b.height.is_some();
    if flags && structure {
        return Err(ApiError::invalid(
            "mute, solo, expanded and folded are sent on their own (they are not undo steps)",
        ));
    }
    if flags {
        return run(
            &r,
            Op::TrackFlags {
                id,
                mute: b.mute,
                solo: b.solo,
                expanded: b.expanded,
                folded: b.folded,
            },
            c,
        )
        .await;
    }
    run(
        &r,
        Op::UpdateTrack {
            id,
            group_id: b.group_id,
            index: b.index,
            color: b.color,
            height: b.height,
        },
        c,
    )
    .await
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct SplitBody {
    clip_ids: Vec<String>,
    at: i64,
    #[serde(default)]
    level: Level,
}

async fn clips_split(State(r): Rec, bytes: Bytes) -> ApiResult<Json<Value>> {
    let (b, c): (SplitBody, _) = strict(&bytes)?;
    run(
        &r,
        Op::Split {
            ids: b.clip_ids,
            at: b.at,
            level: b.level,
        },
        c,
    )
    .await
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct IdsBody {
    clip_ids: Vec<String>,
    #[serde(default)]
    level: Level,
}

async fn clips_delete(State(r): Rec, bytes: Bytes) -> ApiResult<Json<Value>> {
    let (b, c): (IdsBody, _) = strict(&bytes)?;
    run(
        &r,
        Op::Delete {
            ids: b.clip_ids,
            level: b.level,
        },
        c,
    )
    .await
}

async fn clips_duplicate(State(r): Rec, bytes: Bytes) -> ApiResult<Json<Value>> {
    let (b, c): (IdsBody, _) = strict(&bytes)?;
    run(
        &r,
        Op::Duplicate {
            ids: b.clip_ids,
            level: b.level,
        },
        c,
    )
    .await
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct MoveBody {
    clip_ids: Vec<String>,
    delta: i64,
    #[serde(default)]
    copy: bool,
    #[serde(default)]
    level: Level,
}

async fn clips_move(State(r): Rec, bytes: Bytes) -> ApiResult<Json<Value>> {
    let (b, c): (MoveBody, _) = strict(&bytes)?;
    run(
        &r,
        Op::Move {
            ids: b.clip_ids,
            delta: b.delta,
            copy: b.copy,
            level: b.level,
        },
        c,
    )
    .await
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct DropBody {
    clip_id: String,
    start: i64,
    track_id: String,
    ch: Option<u32>,
    to_row: Option<u32>,
    #[serde(default)]
    copy: bool,
}

async fn clips_drop(State(r): Rec, bytes: Bytes) -> ApiResult<Json<Value>> {
    let (b, c): (DropBody, _) = strict(&bytes)?;
    run(
        &r,
        Op::Drop {
            id: b.clip_id,
            start: b.start,
            track_id: b.track_id,
            ch: b.ch,
            to_row: b.to_row,
            copy: b.copy,
        },
        c,
    )
    .await
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct TrimBody {
    clip_id: String,
    edge: Edge,
    to: i64,
    #[serde(default)]
    level: Level,
}

async fn clips_trim(State(r): Rec, bytes: Bytes) -> ApiResult<Json<Value>> {
    let (b, c): (TrimBody, _) = strict(&bytes)?;
    run(
        &r,
        Op::Trim {
            id: b.clip_id,
            edge: b.edge,
            to: b.to,
            level: b.level,
        },
        c,
    )
    .await
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct PatchClipsBody {
    clip_ids: Vec<String>,
    #[serde(default)]
    level: Level,
    patch: ClipPatch,
}

async fn clips_patch(State(r): Rec, bytes: Bytes) -> ApiResult<Json<Value>> {
    let (b, c): (PatchClipsBody, _) = strict(&bytes)?;
    run(
        &r,
        Op::Patch {
            ids: b.clip_ids,
            level: b.level,
            patch: b.patch,
        },
        c,
    )
    .await
}

async fn patch_clip(State(r): Rec, Path(id): Path<String>, bytes: Bytes) -> ApiResult<Json<Value>> {
    let (patch, c): (ClipPatch, _) = strict(&bytes)?;
    run(
        &r,
        Op::Patch {
            ids: vec![id],
            level: Level::Block,
            patch,
        },
        c,
    )
    .await
}

async fn get_clip(State(r): Rec, Path(id): Path<String>) -> ApiResult<Json<Value>> {
    Ok(Json(r.project_clip(&id)?))
}

async fn clip_sync(State(r): Rec, Path(id): Path<String>) -> ApiResult<Json<Value>> {
    run(&r, Op::Sync { id }, None).await
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct PasteBody {
    clips: Vec<Clip>,
    at: i64,
}

async fn clips_paste(State(r): Rec, bytes: Bytes) -> ApiResult<Json<Value>> {
    let (b, c): (PasteBody, _) = strict(&bytes)?;
    run(
        &r,
        Op::Paste {
            clips: b.clips,
            at: b.at,
        },
        c,
    )
    .await
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct RangeBody {
    op: RangeOp,
    a: i64,
    b: i64,
    track_ids: Option<Vec<String>>,
}

async fn project_range(State(r): Rec, bytes: Bytes) -> ApiResult<Json<Value>> {
    let (b, c): (RangeBody, _) = strict(&bytes)?;
    run(
        &r,
        Op::Range {
            op: b.op,
            a: b.a,
            b: b.b,
            track_ids: b.track_ids,
        },
        c,
    )
    .await
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct EnvBody {
    a: i64,
    b: i64,
    gain_db: Option<f64>,
    fade_in: Option<i64>,
    fade_out: Option<i64>,
    in_shape: Option<FadeShape>,
    out_shape: Option<FadeShape>,
}

async fn put_env(State(r): Rec, bytes: Bytes) -> ApiResult<Json<Value>> {
    let (b, c): (EnvBody, _) = strict(&bytes)?;
    run(
        &r,
        Op::EnvSet {
            a: b.a,
            b: b.b,
            gain_db: b.gain_db,
            fade_in: b.fade_in,
            fade_out: b.fade_out,
            in_shape: b.in_shape,
            out_shape: b.out_shape,
        },
        c,
    )
    .await
}

async fn delete_env(State(r): Rec, Path(id): Path<String>) -> ApiResult<Json<Value>> {
    run(&r, Op::EnvDelete { id }, None).await
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct MarkerBody {
    t: Option<i64>,
    name: Option<String>,
    take_id: Option<String>,
}

async fn create_marker(State(r): Rec, bytes: Bytes) -> ApiResult<(StatusCode, Json<Value>)> {
    let (b, c): (MarkerBody, _) = strict(&bytes)?;
    let t = b.t.ok_or_else(|| ApiError::invalid("t is required"))?;
    let v = r
        .project_apply(
            Op::AddMarker {
                t,
                name: b.name,
                take_id: b.take_id,
            },
            c,
        )
        .await?;
    Ok((StatusCode::CREATED, Json(v)))
}

async fn patch_marker(
    State(r): Rec,
    Path(id): Path<String>,
    bytes: Bytes,
) -> ApiResult<Json<Value>> {
    let (b, c): (MarkerBody, _) = strict(&bytes)?;
    if b.take_id.is_some() {
        return Err(ApiError::invalid("takeId cannot be changed"));
    }
    run(
        &r,
        Op::UpdateMarker {
            id,
            t: b.t,
            name: b.name,
        },
        c,
    )
    .await
}

async fn delete_marker(State(r): Rec, Path(id): Path<String>) -> ApiResult<Json<Value>> {
    run(&r, Op::DeleteMarker { id }, None).await
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct TakeMetaBody {
    #[serde(default, deserialize_with = "crate::project::ops::present")]
    name: Option<Option<String>>,
    note: Option<String>,
    bad: Option<bool>,
    #[serde(default, deserialize_with = "crate::project::ops::present")]
    color: Option<Option<String>>,
}

async fn patch_project_take(
    State(r): Rec,
    Path(id): Path<String>,
    bytes: Bytes,
) -> ApiResult<Json<Value>> {
    let (b, c): (TakeMetaBody, _) = strict(&bytes)?;
    run(
        &r,
        Op::TakeMeta {
            id,
            name: b.name,
            note: b.note,
            bad: b.bad,
            color: b.color,
        },
        c,
    )
    .await
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct InsertBody {
    at: i64,
    track_ids: Option<Vec<String>>,
}

async fn take_insert(
    State(r): Rec,
    Path(id): Path<String>,
    bytes: Bytes,
) -> ApiResult<Json<Value>> {
    let (b, c): (InsertBody, _) = strict(&bytes)?;
    run(
        &r,
        Op::TakeInsert {
            id,
            at: b.at,
            track_ids: b.track_ids,
        },
        c,
    )
    .await
}

async fn take_remove(State(r): Rec, Path(id): Path<String>) -> ApiResult<Json<Value>> {
    run(&r, Op::TakeRemove { id }, None).await
}

/// `GET /takes/{id}/peaks?slot=&channel=&columns=&from=&to=` (12.7).
async fn get_peaks(
    State(r): Rec,
    Path(id): Path<String>,
    axum::extract::RawQuery(query): axum::extract::RawQuery,
) -> ApiResult<Json<crate::project::peaks::Peaks>> {
    let (mut slot, mut channel, mut columns, mut from, mut to) =
        (None, 1u64, 1024usize, None, None);
    let num = |k: &str, v: &str| -> ApiResult<i64> {
        v.parse::<i64>()
            .map_err(|_| ApiError::invalid(format!("{k} must be a whole number")))
    };
    for pair in query
        .as_deref()
        .unwrap_or("")
        .split('&')
        .filter(|p| !p.is_empty())
    {
        let (k, v) = pair.split_once('=').unwrap_or((pair, ""));
        match k {
            "slot" => slot = Some(v.to_string()),
            "channel" => {
                channel = u64::try_from(num(k, v)?)
                    .map_err(|_| ApiError::invalid("channel starts at 1"))?
            }
            "columns" => {
                columns = usize::try_from(num(k, v)?)
                    .map_err(|_| ApiError::invalid("columns must be positive"))?
            }
            "from" => from = Some(num(k, v)?),
            "to" => to = Some(num(k, v)?),
            other => return Err(ApiError::invalid(format!("unknown parameter {other}"))),
        }
    }
    let slot = slot.ok_or_else(|| ApiError::invalid("slot is required"))?;
    if channel == 0
        || !slot
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
    {
        return Err(ApiError::invalid("slot or channel is not valid"));
    }
    Ok(Json(
        r.take_peaks(&id, slot, channel, from, to, columns).await?,
    ))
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
