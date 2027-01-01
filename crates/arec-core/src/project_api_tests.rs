//! The project API (SPECIFICATION.md 12.7) against a real listener on port 0, with the engine
//! on fake flows, like the tests of the other endpoints.

use super::*;

const SEC: i64 = 48_000;

async fn project(r: &Rig) -> Value {
    let (st, v) = r.get("/api/v1/project").await;
    assert_eq!(st, 200, "{v}");
    v
}

fn clips(p: &Value) -> Vec<Value> {
    p["clips"].as_array().unwrap().clone()
}

fn clip_of<'a>(cs: &'a [Value], track: &str) -> &'a Value {
    cs.iter()
        .find(|c| c["trackId"] == track)
        .unwrap_or_else(|| panic!("no clip on {track}"))
}

/// Records `id` for a moment on the armed inputs and returns the take.
async fn record(r: &Rig, id: &str, ms: u64) -> Value {
    let (st, v) = r.post("/api/v1/transport/record", json!({"id": id})).await;
    assert_eq!(st, 201, "{v}");
    tokio::time::sleep(Duration::from_millis(ms)).await;
    let (st, v) = r.post("/api/v1/transport/stop", json!({})).await;
    assert_eq!(st, 200, "{v}");
    v["take"].clone()
}

/// Frames of the first channel of `slot` in a take (the slots differ by a few frames).
fn slot_frames(take: &Value, slot: &str) -> Value {
    take["files"]
        .as_array()
        .unwrap()
        .iter()
        .find(|f| f["slot"] == slot && f["channel"] == 1)
        .unwrap()["frames"]
        .clone()
}

/// A rig with in-1 (stereo, armed) and in-2 (mono, armed), both connected.
pub(super) async fn rig() -> Rig {
    let r = Rig::new().await;
    let a = r.new_input().await;
    let b = r.new_input().await;
    r.connect(&a, 2).await;
    r.connect(&b, 1).await;
    for id in [&a, &b] {
        r.patch(&format!("/api/v1/inputs/{id}"), json!({"armed": true}))
            .await;
    }
    tokio::time::sleep(Duration::from_millis(250)).await;
    r
}

/// A finished take written by hand into the library: `slot` with one channel of a known
/// signal (`frames` samples, see `known_signal`).
pub(super) fn write_take(lib: &std::path::Path, id: &str, start: u64, slot: &str, frames: usize) {
    use crate::engine::wav::{WavMeta, WavWriter, DEFAULT_MAX_FILE_BYTES};
    let dir = lib.join(id);
    std::fs::create_dir_all(&dir).unwrap();
    let meta = WavMeta {
        start_index: start,
        channel_name: "c".into(),
        channel_index: 1,
        take_name: id.into(),
        part: 1,
        unix_seconds: 1_798_761_600,
    };
    let name = format!("{slot}_01.wav");
    let mut w = WavWriter::create(&dir.join(&name), &meta, DEFAULT_MAX_FILE_BYTES).unwrap();
    w.write(&known_signal(frames)).unwrap();
    w.finish().unwrap();
    let body = json!({
        "format_version": 1, "id": id, "name": format!("Name {id}"), "sample_rate": 48000,
        "file_format": "wav-float32-mono", "start_index": start, "created_unix": 5, "complete": true,
        "files": [{"slot": slot, "channel": 1, "part": 1, "file": name, "start_index": start, "frames": frames}],
    });
    std::fs::write(dir.join("take.json"), body.to_string()).unwrap();
}

/// 0.25 in the first quarter, -0.5 in the second, 0 after that, with a spike of 0.75 at the end.
pub(super) fn known_signal(frames: usize) -> Vec<f32> {
    (0..frames)
        .map(|i| {
            if i == frames - 1 {
                0.75
            } else if i < frames / 4 {
                0.25
            } else if i < frames / 2 {
                -0.5
            } else {
                0.0
            }
        })
        .collect()
}

// ---- recording and the timeline ----------------------------------------------------------

#[tokio::test]
async fn a_recording_shows_a_live_clip_and_puts_real_clips_on_the_timeline() {
    let r = rig().await;
    let mut ws = r.ws().await;
    let p = project(&r).await;
    assert_eq!(
        (p["format"].as_str(), p["version"].as_u64()),
        (Some("arec-project"), Some(1))
    );
    assert_eq!(p["tracks"].as_array().unwrap().len(), 2);
    assert_eq!(p["tracks"][0]["format"], "stereo");
    assert_eq!(p["groups"].as_array().unwrap().len(), 1);
    assert!(clips(&p).is_empty());

    r.post("/api/v1/transport/record", json!({"id": "t1"}))
        .await;
    tokio::time::sleep(Duration::from_millis(500)).await;
    let p = project(&r).await;
    let live = clips(&p);
    assert_eq!(live.len(), 2);
    let l = clip_of(&live, "in-1");
    assert_eq!(
        (l["live"].as_bool(), l["id"].as_str()),
        (Some(true), Some("live-t1-in-1"))
    );
    until("the live clip grows", || async {
        clip_of(&clips(&project(&r).await), "in-1")["dur"]
            .as_i64()
            .unwrap()
            > 5_000
    })
    .await;
    // The clip of the running take is not addressable.
    let (st, e) = r
        .post(
            "/api/v1/project/clips/delete",
            json!({"clipIds": ["live-t1-in-1"]}),
        )
        .await;
    assert_eq!(
        (st, e["error"]["code"].as_str()),
        (409, Some("clip_recording"))
    );
    // It is not part of the project file.
    let (st, _) = r
        .post(
            "/api/v1/project/clips/split",
            json!({"clipIds": ["live-t1-in-1"], "at": 1}),
        )
        .await;
    assert_eq!(st, 409);

    let (_, stop) = r.post("/api/v1/transport/stop", json!({})).await;
    let take = &stop["take"];
    let p = project(&r).await;
    let cs = clips(&p);
    assert_eq!(cs.len(), 2);
    assert!(cs.iter().all(|c| c.get("live").is_none()));
    let c = clip_of(&cs, "in-1");
    assert_eq!(c["takeId"], "t1");
    assert_eq!(c["start"], take["startIndex"]);
    assert_eq!(c["dur"], slot_frames(take, "in-1"));
    assert_eq!(
        (
            c["srcOffset"].as_i64(),
            c["chOffset"].as_array().unwrap().len()
        ),
        (Some(0), 2)
    );
    assert_eq!(
        clip_of(&cs, "in-2")["chOffset"].as_array().unwrap().len(),
        1
    );
    // No undo step for a recording.
    assert_eq!(
        (p["canUndo"].as_bool(), p["canRedo"].as_bool()),
        (Some(false), Some(false))
    );
    // The WebSocket announced the clips (event "system") with a revision.
    let m = next(&mut ws, |m| {
        m["type"] == "project" && m["event"] == "system" && m["delta"]["clips"].is_object()
    })
    .await;
    assert_eq!(m["delta"]["clips"]["upsert"].as_array().unwrap().len(), 2);
    assert!(m["revision"].as_u64().unwrap() > 0);
}

#[tokio::test]
async fn commands_answer_with_the_change_and_undo_and_redo_work() {
    let r = rig().await;
    let take = { record(&r, "t1", 600).await };
    let mut ws = r.ws().await;
    let id = clip_of(&clips(&project(&r).await), "in-2")["id"]
        .as_str()
        .unwrap()
        .to_string();
    let start = take["startIndex"].as_i64().unwrap();

    let (st, v) = r
        .post(
            "/api/v1/project/clips/split",
            json!({"clipIds": [id], "at": start + 10_000, "coalesce": "k"}),
        )
        .await;
    assert_eq!(st, 200, "{v}");
    assert_eq!(
        (
            v["changed"].as_bool(),
            v["canUndo"].as_bool(),
            v["canRedo"].as_bool()
        ),
        (Some(true), Some(true), Some(false))
    );
    let right = v["created"][0].as_str().unwrap().to_string();
    assert_eq!(v["delta"]["clips"]["upsert"].as_array().unwrap().len(), 2);
    let rev = v["revision"].as_u64().unwrap();
    let m = next(&mut ws, |m| {
        m["type"] == "project" && m["event"] == "changed"
    })
    .await;
    assert_eq!(m["revision"].as_u64(), Some(rev));
    assert_eq!(m["canUndo"], true);

    // Patch, trim, move, status.
    let (st, v) = r
        .patch(
            &format!("/api/v1/project/clips/{right}"),
            json!({"gainDb": -3.0, "fadeIn": 100, "bad": true}),
        )
        .await;
    assert_eq!(st, 200, "{v}");
    let (_, c) = r.get(&format!("/api/v1/project/clips/{right}")).await;
    assert_eq!(
        (
            c["gainDb"].as_f64(),
            c["fadeIn"].as_i64(),
            c["bad"].as_bool()
        ),
        (Some(-3.0), Some(100), Some(true))
    );
    assert_eq!(c["sources"][0]["slot"], "in-2");
    assert_eq!(c["sources"][0]["channel"], 0);
    let (st, v) = r
        .post(
            "/api/v1/project/clips/trim",
            json!({"clipId": right, "edge": "start", "to": start + 12_000}),
        )
        .await;
    assert_eq!(st, 200, "{v}");
    let (st, v) = r
        .post(
            "/api/v1/project/clips/move",
            json!({"clipIds": [right], "delta": 3 * SEC}),
        )
        .await;
    assert_eq!(st, 200, "{v}");
    let (_, c) = r.get(&format!("/api/v1/project/clips/{right}")).await;
    assert_eq!(c["start"].as_i64(), Some(start + 12_000 + 3 * SEC));

    // Undo walks back, redo forward.
    let before = project(&r).await;
    let (st, v) = r.post("/api/v1/project/undo", json!({})).await;
    assert_eq!((st, v["changed"].as_bool()), (200, Some(true)));
    let mid = project(&r).await;
    assert_ne!(mid["clips"], before["clips"]);
    let (_, v) = r.post("/api/v1/project/redo", json!({})).await;
    assert_eq!(v["changed"], true);
    assert_eq!(project(&r).await["clips"], before["clips"]);
    let mut n = 0;
    while r.post("/api/v1/project/undo", json!({})).await.1["changed"] == true {
        n += 1;
    }
    // Split, patch, trim, move: four steps.
    assert_eq!(n, 4);
    let (_, v) = r.post("/api/v1/project/undo", json!({})).await;
    assert_eq!(
        (
            v["changed"].as_bool(),
            v["canUndo"].as_bool(),
            v["canRedo"].as_bool()
        ),
        (Some(false), Some(false), Some(true))
    );
    assert_eq!(clips(&project(&r).await).len(), 2);

    // Errors are JSON with a code.
    for (path, body, status, code) in [
        (
            "/api/v1/project/clips/split",
            json!({"clipIds": ["nope"], "at": 1}),
            404,
            "not_found",
        ),
        (
            "/api/v1/project/clips/split",
            json!({"at": 1}),
            400,
            "invalid_request",
        ),
        (
            "/api/v1/project/clips/split",
            json!({"clipIds": ["x"], "at": 1, "extra": 1}),
            400,
            "invalid_request",
        ),
        (
            "/api/v1/project/clips/split",
            json!({"clipIds": [], "at": 1}),
            400,
            "invalid_request",
        ),
        (
            "/api/v1/project/clips/move",
            json!({"clipIds": [id], "delta": 1, "level": "planet"}),
            400,
            "invalid_request",
        ),
        (
            "/api/v1/project/clips/patch",
            json!({"clipIds": [id], "patch": {"gainDb": 99}}),
            400,
            "invalid_request",
        ),
        (
            "/api/v1/project/clips/patch",
            json!({"clipIds": [id], "patch": {"nope": 1}}),
            400,
            "invalid_request",
        ),
        (
            "/api/v1/project/clips/trim",
            json!({"clipId": id, "edge": "middle", "to": 1}),
            400,
            "invalid_request",
        ),
        (
            "/api/v1/project/markers",
            json!({"name": "x"}),
            400,
            "invalid_request",
        ),
        (
            "/api/v1/project/takes/zz/insert",
            json!({"at": 0}),
            409,
            "take_missing",
        ),
    ] {
        let (st, e) = r.post(path, body).await;
        assert_eq!(
            (st, e["error"]["code"].as_str()),
            (status, Some(code)),
            "{path}"
        );
    }
    // A copy on top of the original overlaps.
    let (st, e) = r
        .post(
            "/api/v1/project/clips/move",
            json!({"clipIds": [id], "delta": 100, "copy": true}),
        )
        .await;
    assert_eq!(
        (st, e["error"]["code"].as_str()),
        (409, Some("target_busy"))
    );
    assert_eq!(r.get("/api/v1/project/clips/nope").await.0, 404);
}

#[tokio::test]
async fn range_normalize_reads_the_audio_and_paste_places_copies() {
    let r = rig().await;
    let take = record(&r, "t1", 700).await;
    let start = take["startIndex"].as_i64().unwrap();
    // The fake flow has amplitude 0.5 on channel 1 of the stereo input: normalize to -0.1 dBFS.
    let (st, v) = r
        .post("/api/v1/project/range", json!({"op": "normalize", "a": start + 2_400, "b": start + 12_000, "trackIds": ["in-1"]}))
        .await;
    assert_eq!(st, 200, "{v}");
    let id = v["created"][0].as_str().unwrap();
    let (_, c) = r.get(&format!("/api/v1/project/clips/{id}")).await;
    assert_eq!(c["gainDb"].as_f64(), Some(5.9));
    assert_eq!(c["sources"].as_array().unwrap().len(), 2);
    // Cut returns the pieces; paste puts them somewhere free.
    let (_, v) = r
        .post(
            "/api/v1/project/range",
            json!({"op": "cut", "a": start + 20_000, "b": start + 30_000, "trackIds": ["in-2"]}),
        )
        .await;
    let removed = v["removed"].clone();
    assert_eq!(removed.as_array().unwrap().len(), 1);
    let (st, v) = r
        .post(
            "/api/v1/project/clips/paste",
            json!({"clips": removed, "at": start + 20_000}),
        )
        .await;
    assert_eq!(st, 200, "{v}");
    assert_eq!(v["created"].as_array().unwrap().len(), 1);
    // Copy changes nothing.
    let (_, v) = r
        .post(
            "/api/v1/project/range",
            json!({"op": "copy", "a": start, "b": start + 1000}),
        )
        .await;
    assert_eq!(
        (
            v["changed"].as_bool(),
            v["removed"].as_array().unwrap().len()
        ),
        (Some(false), 2)
    );
    let (st, _) = r
        .post(
            "/api/v1/project/range",
            json!({"op": "bogus", "a": 0, "b": 1}),
        )
        .await;
    assert_eq!(st, 400);
}

#[tokio::test]
async fn library_actions_from_take_properties_to_deleting_it() {
    let r = Rig::new().await;
    let a = r.new_input().await;
    assert_eq!(a, "in-1");
    write_take(&r.library(), "lib1", 1_000_000, "in-1", 48_000);
    // The take is in the library, not on the timeline.
    assert!(clips(&project(&r).await).is_empty());
    let (st, v) = r
        .post(
            "/api/v1/project/takes/lib1/insert",
            json!({"at": 5_000_000}),
        )
        .await;
    assert_eq!(st, 200, "{v}");
    let (_, p) = r.get("/api/v1/project").await;
    let c = clip_of(&clips(&p), "in-1").clone();
    assert_eq!(
        (
            c["start"].as_i64(),
            c["dur"].as_i64(),
            c["refAlign"].as_i64()
        ),
        (Some(5_000_000), Some(48_000), Some(5_000_000))
    );
    // The place is taken.
    let (st, e) = r
        .post(
            "/api/v1/project/takes/lib1/insert",
            json!({"at": 5_010_000}),
        )
        .await;
    assert_eq!(
        (st, e["error"]["code"].as_str()),
        (409, Some("target_busy"))
    );
    // Properties: name, note, status, colour.
    let (st, _) = r
        .patch(
            "/api/v1/project/takes/lib1",
            json!({"name": "Opener", "note": "n", "bad": true, "color": "#112233"}),
        )
        .await;
    assert_eq!(st, 200);
    let p = project(&r).await;
    assert_eq!(
        (
            p["takes"][0]["id"].as_str(),
            p["takes"][0]["name"].as_str(),
            p["takes"][0]["bad"].as_bool()
        ),
        (Some("lib1"), Some("Opener"), Some(true))
    );
    assert_eq!(
        r.patch("/api/v1/project/takes/none", json!({"bad": true}))
            .await
            .0,
        404
    );
    assert_eq!(
        r.patch("/api/v1/project/takes/lib1", json!({"color": "red"}))
            .await
            .0,
        400
    );
    // Off the timeline; the library keeps it; undo brings the clip back.
    assert_eq!(
        r.post("/api/v1/project/takes/lib1/remove", json!({}))
            .await
            .0,
        200
    );
    assert!(clips(&project(&r).await).is_empty());
    assert_eq!(r.get("/api/v1/takes/lib1").await.0, 200);
    assert_eq!(r.post("/api/v1/project/undo", json!({})).await.0, 200);
    assert_eq!(clips(&project(&r).await).len(), 1);
    // Deleting the take from the library removes everything that belongs to it.
    assert_eq!(r.delete("/api/v1/takes/lib1").await.0, 204);
    let p = project(&r).await;
    assert!(clips(&p).is_empty() && p["takes"].as_array().unwrap().is_empty());
    assert_eq!(
        r.post("/api/v1/project/undo", json!({})).await.1["changed"],
        false
    );
}

#[tokio::test]
async fn groups_tracks_markers_and_envelopes() {
    let r = Rig::new().await;
    r.new_input().await;
    r.new_input().await;
    let (st, v) = r
        .post(
            "/api/v1/project/groups",
            json!({"name": "Publikum", "color": "#010203"}),
        )
        .await;
    assert_eq!(st, 201, "{v}");
    let g = v["created"][0].as_str().unwrap().to_string();
    let (st, _) = r
        .patch(
            "/api/v1/project/tracks/in-2",
            json!({"groupId": g, "color": "#445566", "height": 80}),
        )
        .await;
    assert_eq!(st, 200);
    // Flags are a change of their own.
    assert_eq!(
        r.patch(
            "/api/v1/project/tracks/in-2",
            json!({"mute": true, "height": 1})
        )
        .await
        .0,
        400
    );
    let (st, v) = r
        .patch(
            "/api/v1/project/tracks/in-2",
            json!({"mute": true, "solo": true}),
        )
        .await;
    assert_eq!(st, 200, "{v}");
    let p = project(&r).await;
    let t = &p["tracks"][1];
    assert_eq!(
        (
            t["id"].as_str(),
            t["groupId"].as_str(),
            t["mute"].as_bool(),
            t["height"].as_i64()
        ),
        (Some("in-2"), Some(g.as_str()), Some(true), Some(80))
    );
    let (st, e) = r.delete(&format!("/api/v1/project/groups/{g}")).await;
    assert_eq!(
        (st, e["error"]["code"].as_str()),
        (409, Some("group_not_empty"))
    );
    assert_eq!(
        r.patch(
            &format!("/api/v1/project/groups/{g}"),
            json!({"collapsed": true, "name": "x"})
        )
        .await
        .0,
        400
    );
    assert_eq!(
        r.patch(
            &format!("/api/v1/project/groups/{g}"),
            json!({"collapsed": true})
        )
        .await
        .0,
        200
    );
    assert_eq!(
        r.patch("/api/v1/project/groups/none", json!({"name": "x"}))
            .await
            .0,
        404
    );

    let (st, v) = r.post("/api/v1/project/markers", json!({"t": 1234})).await;
    assert_eq!(st, 201, "{v}");
    let m = v["created"][0].as_str().unwrap().to_string();
    assert_eq!(
        r.patch(
            &format!("/api/v1/project/markers/{m}"),
            json!({"name": "Intro"})
        )
        .await
        .0,
        200
    );
    assert_eq!(project(&r).await["markers"][0]["name"], "Intro");
    assert_eq!(
        r.delete(&format!("/api/v1/project/markers/{m}")).await.0,
        200
    );
    let (st, v) = r
        .send(
            reqwest::Method::PUT,
            "/api/v1/project/envs",
            Some(json!({"a": 10, "b": 5000, "gainDb": -2.0, "fadeIn": 100})),
        )
        .await;
    assert_eq!(st, 200, "{v}");
    let env = v["created"][0].as_str().unwrap().to_string();
    assert_eq!(project(&r).await["envs"][0]["gainDb"], -2.0);
    assert_eq!(
        r.delete(&format!("/api/v1/project/envs/{env}")).await.0,
        200
    );
    assert_eq!(r.delete("/api/v1/project/envs/none").await.0, 404);
}

// ---- show mode ---------------------------------------------------------------------------

#[tokio::test]
async fn show_mode_locks_editing_but_not_markers_mute_solo_or_folding() {
    let r = rig().await;
    record(&r, "t1", 400).await;
    let id = clip_of(&clips(&project(&r).await), "in-2")["id"]
        .as_str()
        .unwrap()
        .to_string();
    let (_, v) = r
        .post("/api/v1/project/markers", json!({"t": 100, "name": "M"}))
        .await;
    let marker = v["created"][0].as_str().unwrap().to_string();
    r.send(
        reqwest::Method::PUT,
        "/api/v1/mode",
        Some(json!({"mode": "show"})),
    )
    .await;
    let locked = [
        r.post("/api/v1/project/clips/delete", json!({"clipIds": [id]}))
            .await,
        r.patch(
            &format!("/api/v1/project/clips/{id}"),
            json!({"gainDb": 1.0}),
        )
        .await,
        r.post("/api/v1/project/undo", json!({})).await,
        r.post("/api/v1/project/redo", json!({})).await,
        r.post("/api/v1/project/groups", json!({})).await,
        r.patch("/api/v1/project/tracks/in-1", json!({"height": 70}))
            .await,
        r.patch(
            &format!("/api/v1/project/markers/{marker}"),
            json!({"t": 5}),
        )
        .await,
        r.delete(&format!("/api/v1/project/markers/{marker}")).await,
        r.patch("/api/v1/project/takes/t1", json!({"bad": true}))
            .await,
        r.send(
            reqwest::Method::PUT,
            "/api/v1/project",
            Some(project(&r).await),
        )
        .await,
        r.post(
            "/api/v1/project/range",
            json!({"op": "delete", "a": 0, "b": 10}),
        )
        .await,
    ];
    for (st, e) in locked {
        assert_eq!(
            (st, e["error"]["code"].as_str()),
            (409, Some("show_mode")),
            "{e}"
        );
    }
    // Allowed: set and rename a marker, mute, solo, fold.
    assert_eq!(
        r.post("/api/v1/project/markers", json!({"t": 200})).await.0,
        201
    );
    assert_eq!(
        r.patch(
            &format!("/api/v1/project/markers/{marker}"),
            json!({"name": "Renamed"})
        )
        .await
        .0,
        200
    );
    assert_eq!(
        r.patch("/api/v1/project/tracks/in-1", json!({"mute": true}))
            .await
            .0,
        200
    );
    assert_eq!(
        r.patch("/api/v1/project/tracks/in-1", json!({"folded": true}))
            .await
            .0,
        200
    );
    let gid = project(&r).await["groups"][0]["id"]
        .as_str()
        .unwrap()
        .to_string();
    assert_eq!(
        r.patch(
            &format!("/api/v1/project/groups/{gid}"),
            json!({"collapsed": true})
        )
        .await
        .0,
        200
    );
    // The clips are unchanged.
    assert_eq!(clip_of(&clips(&project(&r).await), "in-2")["gainDb"], 0.0);
    r.send(
        reqwest::Method::PUT,
        "/api/v1/mode",
        Some(json!({"mode": "edit"})),
    )
    .await;
    assert_eq!(
        r.post("/api/v1/project/clips/delete", json!({"clipIds": [id]}))
            .await
            .0,
        200
    );
}

#[tokio::test]
async fn editing_goes_on_while_recording_in_edit_mode_and_import_does_not() {
    let r = rig().await;
    record(&r, "old", 400).await;
    let old = clip_of(&clips(&project(&r).await), "in-2").clone();
    let start = old["start"].as_i64().unwrap();
    r.post("/api/v1/transport/record", json!({"id": "run"}))
        .await;
    tokio::time::sleep(Duration::from_millis(200)).await;
    // Edit the finished clip at a cut cursor of the client while the recording runs (6.5).
    let (st, v) = r
        .post(
            "/api/v1/project/clips/split",
            json!({"clipIds": [old["id"]], "at": start + 5_000}),
        )
        .await;
    assert_eq!(st, 200, "{v}");
    // The project cannot be replaced meanwhile.
    let (st, e) = r
        .send(
            reqwest::Method::PUT,
            "/api/v1/project",
            Some(project(&r).await),
        )
        .await;
    assert_eq!((st, e["error"]["code"].as_str()), (409, Some("recording")));
    r.post("/api/v1/transport/stop", json!({})).await;
    // The new take overwrote nothing visible here (it starts later) and undo leaves it alone.
    r.post("/api/v1/project/undo", json!({})).await;
    let cs = clips(&project(&r).await);
    assert!(cs.iter().any(|c| c["takeId"] == "run"));
    assert_eq!(
        cs.iter()
            .filter(|c| c["takeId"] == "old" && c["trackId"] == "in-2")
            .count(),
        1
    );
}

// ---- file and restart ----------------------------------------------------------------------

#[tokio::test]
async fn the_project_is_saved_on_its_own_and_comes_back_after_a_restart() {
    let dir = tempfile::tempdir().unwrap();
    let first = Rig::with(dir, loaded()).await;
    first.new_input().await;
    write_take(&first.library(), "lib1", 1_000_000, "in-1", 48_000);
    first
        .post(
            "/api/v1/project/takes/lib1/insert",
            json!({"at": 2_000_000}),
        )
        .await;
    first
        .post("/api/v1/project/markers", json!({"t": 7, "name": "Keep"}))
        .await;
    let saved = first.dir.path().join("state").join("project.json");
    until("autosave", || async {
        saved.exists() && std::fs::read_to_string(&saved).unwrap().contains("Keep")
    })
    .await;
    let before = project(&first).await;
    let Rig { dir, rec, .. } = first;
    rec.project_flush().unwrap();
    drop(rec);

    let second = Rig::with(dir, loaded()).await;
    let after = project(&second).await;
    assert_eq!(after["clips"], before["clips"]);
    assert_eq!(after["markers"], before["markers"]);
    assert_eq!(after["tracks"], before["tracks"]);
    // Undo is not kept over a restart (12.7).
    assert_eq!(after["canUndo"], false);
    let c = clip_of(&clips(&after), "in-1").clone();
    assert_eq!(c["start"], 2_000_000);
    // The counter goes on: no id is used twice.
    let (_, v) = second
        .post("/api/v1/project/markers", json!({"t": 9}))
        .await;
    let fresh = v["created"][0].as_str().unwrap();
    assert!(after["markers"]
        .as_array()
        .unwrap()
        .iter()
        .all(|m| m["id"] != fresh));
}

#[tokio::test]
async fn a_project_can_be_exported_and_imported_and_bad_files_are_refused() {
    let r = Rig::new().await;
    r.new_input().await;
    write_take(&r.library(), "lib1", 1_000_000, "in-1", 48_000);
    r.post(
        "/api/v1/project/takes/lib1/insert",
        json!({"at": 2_000_000}),
    )
    .await;
    let exported = project(&r).await;
    r.post(
        "/api/v1/project/clips/delete",
        json!({"clipIds": [exported["clips"][0]["id"]]}),
    )
    .await;
    let (st, v) = r
        .send(
            reqwest::Method::PUT,
            "/api/v1/project",
            Some(exported.clone()),
        )
        .await;
    assert_eq!(st, 200, "{v}");
    assert_eq!(v["clips"], exported["clips"]);
    assert_eq!(v["canUndo"], false, "import clears undo");
    // A project that is not valid is refused and changes nothing.
    let mut bad = exported.clone();
    bad["clips"][0]["trackId"] = json!("in-99");
    let (st, e) = r
        .send(reqwest::Method::PUT, "/api/v1/project", Some(bad))
        .await;
    assert_eq!(
        (st, e["error"]["code"].as_str()),
        (400, Some("invalid_request"))
    );
    assert!(e["error"]["message"].as_str().unwrap().contains("in-99"));
    let mut newer = exported.clone();
    newer["version"] = json!(7);
    assert_eq!(
        r.send(reqwest::Method::PUT, "/api/v1/project", Some(newer))
            .await
            .0,
        400
    );
    assert_eq!(
        r.send(
            reqwest::Method::PUT,
            "/api/v1/project",
            Some(json!({"format": "x"}))
        )
        .await
        .0,
        400
    );
    assert_eq!(project(&r).await["clips"], exported["clips"]);
}

// ---- waveform ---------------------------------------------------------------------------

#[tokio::test]
async fn peaks_of_a_known_file_and_the_errors() {
    let r = Rig::new().await;
    write_take(&r.library(), "w1", 100, "in-1", 4_000);
    let (st, v) = r
        .get("/api/v1/takes/w1/peaks?slot=in-1&channel=1&columns=4")
        .await;
    assert_eq!(st, 200, "{v}");
    assert_eq!(
        (
            v["takeId"].as_str(),
            v["from"].as_i64(),
            v["to"].as_i64(),
            v["columns"].as_u64()
        ),
        (Some("w1"), Some(0), Some(4_000), Some(4))
    );
    assert_eq!(v["framesPerColumn"], 1000.0);
    assert_eq!(v["min"], json!([0.25, -0.5, 0.0, 0.0]));
    assert_eq!(v["max"], json!([0.25, -0.5, 0.0, 0.75]));
    // A window.
    let (_, v) = r
        .get("/api/v1/takes/w1/peaks?slot=in-1&from=900&to=1100&columns=2")
        .await;
    assert_eq!(
        (v["min"].clone(), v["max"].clone()),
        (json!([0.25, -0.5]), json!([0.25, -0.5]))
    );
    // A long file from the cache, repeated: same answer, side file written.
    write_take(&r.library(), "w2", 0, "in-1", 200_000);
    let (_, a) = r.get("/api/v1/takes/w2/peaks?slot=in-1&columns=10").await;
    assert_eq!(a["min"][0], 0.25);
    assert_eq!(a["min"][3], -0.5);
    assert_eq!(a["max"][9], 0.75);
    assert!(r.dir.path().join("state/peaks/w2/in-1_01.wav.pk").exists());
    assert_eq!(
        r.get("/api/v1/takes/w2/peaks?slot=in-1&columns=10").await.1,
        a
    );
    // Deleting the take removes the cache too.
    assert_eq!(r.delete("/api/v1/takes/w2").await.0, 204);
    assert!(!r.dir.path().join("state/peaks/w2").exists());

    for (path, status, code) in [
        ("/api/v1/takes/w1/peaks", 400, "invalid_request"),
        (
            "/api/v1/takes/w1/peaks?slot=in-1&columns=0",
            400,
            "invalid_request",
        ),
        (
            "/api/v1/takes/w1/peaks?slot=in-1&columns=9000",
            400,
            "invalid_request",
        ),
        (
            "/api/v1/takes/w1/peaks?slot=in-1&columns=x",
            400,
            "invalid_request",
        ),
        (
            "/api/v1/takes/w1/peaks?slot=in-1&channel=0",
            400,
            "invalid_request",
        ),
        (
            "/api/v1/takes/w1/peaks?slot=in-1&from=50&to=40",
            400,
            "invalid_request",
        ),
        ("/api/v1/takes/w1/peaks?slot=..%2Fx", 400, "invalid_request"),
        (
            "/api/v1/takes/w1/peaks?slot=in-1&bogus=1",
            400,
            "invalid_request",
        ),
        ("/api/v1/takes/w1/peaks?slot=in-7", 404, "not_found"),
        (
            "/api/v1/takes/w1/peaks?slot=in-1&channel=2",
            404,
            "not_found",
        ),
        ("/api/v1/takes/nope/peaks?slot=in-1", 404, "not_found"),
    ] {
        let (st, e) = r.get(path).await;
        assert_eq!(
            (st, e["error"]["code"].as_str()),
            (status, Some(code)),
            "{path}"
        );
    }
    // A take that did not finish has no final files.
    let dir = r.library().join("open");
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(
        dir.join("take.json"),
        json!({"id": "open", "name": "o", "sample_rate": 48000, "start_index": 1, "created_unix": 1, "complete": false, "files": []}).to_string(),
    )
    .unwrap();
    let (st, e) = r.get("/api/v1/takes/open/peaks?slot=in-1").await;
    assert_eq!(
        (st, e["error"]["code"].as_str()),
        (409, Some("take_incomplete"))
    );
}

#[tokio::test]
async fn the_peaks_of_a_recorded_take_match_the_fake_signal() {
    let r = rig().await;
    let take = record(&r, "t1", 500).await;
    let frames = slot_frames(&take, "in-1").as_i64().unwrap();
    let (st, v) = r
        .get("/api/v1/takes/t1/peaks?slot=in-1&channel=1&columns=8")
        .await;
    assert_eq!(st, 200, "{v}");
    assert_eq!(v["to"].as_i64(), Some(frames));
    // The fake flow is a sine of amplitude 0.5 on channel 1 and 0.25 on channel 2 (engine/testing).
    assert!(
        v["max"]
            .as_array()
            .unwrap()
            .iter()
            .all(|x| (x.as_f64().unwrap() - 0.5).abs() < 1e-6),
        "{v}"
    );
    let (_, v) = r
        .get("/api/v1/takes/t1/peaks?slot=in-1&channel=2&columns=4")
        .await;
    assert!(
        v["min"]
            .as_array()
            .unwrap()
            .iter()
            .all(|x| (x.as_f64().unwrap() + 0.25).abs() < 1e-3),
        "{v}"
    );
    assert!(
        v["max"]
            .as_array()
            .unwrap()
            .iter()
            .all(|x| (x.as_f64().unwrap() - 0.25).abs() < 1e-3),
        "{v}"
    );
}

#[tokio::test]
async fn the_api_token_protects_the_project_too() {
    let r = Rig::secured().await;
    for (m, p) in [
        (reqwest::Method::GET, "/api/v1/project"),
        (reqwest::Method::POST, "/api/v1/project/undo"),
        (reqwest::Method::GET, "/api/v1/takes/x/peaks?slot=in-1"),
    ] {
        let resp = r.http.request(m, r.url(p)).send().await.unwrap();
        assert_eq!(resp.status().as_u16(), 401, "{p}");
    }
    let resp = r
        .http
        .get(r.url("/api/v1/project"))
        .bearer_auth(TOKEN)
        .send()
        .await
        .unwrap();
    assert_eq!(resp.status().as_u16(), 200);
}
