//! The export API (SPECIFICATION.md 9.4) against a real listener on port 0.

use super::project::{known_signal, write_take};
use super::*;

async fn wait_job(r: &Rig, id: &str, state: &str) -> Value {
    let end = Instant::now() + Duration::from_secs(20);
    loop {
        let (st, v) = r.get(&format!("/api/v1/exports/{id}")).await;
        assert_eq!(st, 200, "{v}");
        if v["state"] == state {
            return v;
        }
        assert!(Instant::now() < end, "timed out waiting for {state}: {v}");
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
}

/// A rig with the input `in-1` and a take of 48000 known frames on its timeline at 2000000.
async fn rig_with_clip() -> Rig {
    let r = Rig::new().await;
    r.new_input().await;
    write_take(&r.library(), "lib1", 1_000_000, "in-1", 48_000);
    let (st, v) = r
        .post(
            "/api/v1/project/takes/lib1/insert",
            json!({"at": 2_000_000}),
        )
        .await;
    assert_eq!(st, 200, "{v}");
    r
}

#[tokio::test]
async fn a_job_renders_serves_its_file_and_a_zip_and_can_be_deleted() {
    let r = rig_with_clip().await;
    let mut ws = r.ws().await;
    let (st, job) = r
        .post(
            "/api/v1/exports",
            json!({"range": {"kind": "all"}, "bitDepth": 32}),
        )
        .await;
    assert_eq!(st, 201, "{job}");
    let id = job["id"].as_str().unwrap().to_string();
    let name = job["files"][0]["name"].as_str().unwrap().to_string();
    let done = wait_job(&r, &id, "done").await;
    assert_eq!(done["progress"]["fraction"], 1.0);
    assert_eq!(done["files"][0]["state"], "done");
    let (_, list) = r.get("/api/v1/exports").await;
    assert_eq!(list["exports"].as_array().unwrap().len(), 1);

    // the file: a copy of the source, bit for bit at 32-bit float
    let resp = r
        .http
        .get(r.url(&format!("/api/v1/exports/{id}/files/{name}")))
        .send()
        .await
        .unwrap();
    assert_eq!(resp.status(), 200);
    assert_eq!(resp.headers()["content-type"], "audio/wav");
    assert!(resp.headers()["content-disposition"]
        .to_str()
        .unwrap()
        .starts_with("attachment; filename="));
    let bytes = resp.bytes().await.unwrap();
    assert_eq!(
        bytes.len() as u64,
        done["files"][0]["bytes"].as_u64().unwrap()
    );
    let mut rd = hound::WavReader::new(std::io::Cursor::new(bytes.to_vec())).unwrap();
    let got: Vec<f32> = rd.samples::<f32>().map(|s| s.unwrap()).collect();
    assert_eq!(got, known_signal(48_000));

    // the zip holds the same file
    let z = r
        .http
        .get(r.url(&format!("/api/v1/exports/{id}/download")))
        .send()
        .await
        .unwrap();
    assert_eq!(z.headers()["content-type"], "application/zip");
    let z = z.bytes().await.unwrap();
    let files = crate::export::zip::tests::read_zip(&z);
    assert_eq!(files.len(), 1);
    assert_eq!(files[0].0, name);
    assert_eq!(files[0].1, bytes.to_vec());

    // unknown file names, and nothing outside the job
    let (st, _) = r.get(&format!("/api/v1/exports/{id}/files/job.json")).await;
    assert_eq!(st, 404);
    // the WebSocket said so
    let mut saw = Vec::new();
    while let Ok(Some(Ok(m))) = tokio::time::timeout(Duration::from_millis(300), ws.next()).await {
        if let Ok(t) = m.into_text() {
            let v: Value = serde_json::from_str(t.as_str()).unwrap_or(Value::Null);
            if v["type"] == "export" {
                saw.push((
                    v["event"].as_str().unwrap().to_string(),
                    v["job"]["state"].as_str().unwrap().to_string(),
                ));
            }
        }
    }
    assert!(saw.contains(&("state".into(), "done".into())), "{saw:?}");

    // a finished job cannot be cancelled; delete removes it and its files
    let (st, e) = r
        .post(&format!("/api/v1/exports/{id}/cancel"), json!({}))
        .await;
    assert_eq!(
        (st, e["error"]["code"].as_str()),
        (409, Some("export_finished"))
    );
    let dir = r.library().join(".export").join(&id);
    assert!(dir.join("job.json").exists());
    assert_eq!(r.delete(&format!("/api/v1/exports/{id}")).await.0, 204);
    assert!(!dir.exists());
    assert_eq!(r.get(&format!("/api/v1/exports/{id}")).await.0, 404);
}

#[tokio::test]
async fn bad_requests_the_show_mode_and_failed_jobs() {
    let r = rig_with_clip().await;
    let bad = |b: Value| {
        let r = &r;
        async move { r.post("/api/v1/exports", b).await }
    };
    let (st, e) = bad(json!({"range": {"kind": "all"}, "bitDepth": 8})).await;
    assert_eq!(
        (st, e["error"]["code"].as_str()),
        (400, Some("invalid_request"))
    );
    let (st, e) = bad(json!({"range": {"kind": "all"}, "surprise": true})).await;
    assert_eq!(
        (st, e["error"]["code"].as_str()),
        (400, Some("invalid_request"))
    );
    let (st, e) = bad(json!({"bitDepth": 24})).await;
    assert_eq!(
        (st, e["error"]["code"].as_str()),
        (400, Some("invalid_request"))
    );
    let (st, e) = bad(json!({"range": {"kind": "all"}, "tracks": ["in-9"]})).await;
    assert_eq!(
        (st, e["error"]["code"].as_str()),
        (400, Some("invalid_request"))
    );
    let (st, e) = bad(json!({"range": {"kind": "sections"}})).await;
    assert_eq!(
        (st, e["error"]["code"].as_str()),
        (400, Some("nothing_to_export"))
    );
    assert_eq!(r.get("/api/v1/exports/nope").await.0, 404);
    assert_eq!(r.delete("/api/v1/exports/nope").await.0, 404);

    // show mode: no new export, but what exists stays readable
    let (_, job) = r
        .post("/api/v1/exports", json!({"range": {"kind": "all"}}))
        .await;
    let id = job["id"].as_str().unwrap().to_string();
    wait_job(&r, &id, "done").await;
    r.send(
        reqwest::Method::PUT,
        "/api/v1/mode",
        Some(json!({"mode": "show"})),
    )
    .await;
    let (st, e) = bad(json!({"range": {"kind": "all"}})).await;
    assert_eq!((st, e["error"]["code"].as_str()), (409, Some("show_mode")));
    assert_eq!(r.get(&format!("/api/v1/exports/{id}")).await.0, 200);
    r.send(
        reqwest::Method::PUT,
        "/api/v1/mode",
        Some(json!({"mode": "edit"})),
    )
    .await;

    // the audio of the take is gone: the job fails and keeps no file
    std::fs::remove_file(r.library().join("lib1").join("in-1_01.wav")).unwrap();
    let (_, job) = r
        .post("/api/v1/exports", json!({"range": {"kind": "all"}}))
        .await;
    let id = job["id"].as_str().unwrap().to_string();
    let failed = wait_job(&r, &id, "failed").await;
    assert_eq!(failed["error"]["code"], "source_missing");
    let name = failed["files"][0]["name"].as_str().unwrap();
    let (st, e) = r.get(&format!("/api/v1/exports/{id}/files/{name}")).await;
    assert_eq!(
        (st, e["error"]["code"].as_str()),
        (409, Some("export_not_done"))
    );
    assert!(!r.library().join(".export").join(&id).join(name).exists());
    // the export directory is not a take
    let (_, takes) = r.get("/api/v1/takes").await;
    assert_eq!(
        takes["takes"].as_array().unwrap().len(),
        1,
        "only lib1: {takes}"
    );
}

#[tokio::test]
async fn the_export_needs_the_token_like_the_rest_of_the_api() {
    let r = Rig::secured().await;
    assert_eq!(r.get("/api/v1/exports").await.0, 401);
    assert_eq!(
        r.post("/api/v1/exports", json!({"range": {"kind": "all"}}))
            .await
            .0,
        401
    );
}

#[tokio::test]
async fn the_running_take_is_exported_as_far_as_it_is_written() {
    let r = super::project::rig().await;
    r.post("/api/v1/transport/record", json!({"id": "run1"}))
        .await;
    tokio::time::sleep(Duration::from_millis(700)).await;
    let (st, job) = r
        .post(
            "/api/v1/exports",
            json!({"range": {"kind": "all"}, "bitDepth": 32, "tracks": ["in-2"]}),
        )
        .await;
    assert_eq!(st, 201, "{job}");
    let id = job["id"].as_str().unwrap().to_string();
    let done = wait_job(&r, &id, "done").await;
    let frames = done["files"][0]["frames"].as_u64().unwrap();
    assert!(frames > 1000, "{done}");
    let name = done["files"][0]["name"].as_str().unwrap().to_string();
    let exported: Vec<f32> =
        hound::WavReader::open(r.library().join(".export").join(&id).join(&name))
            .unwrap()
            .samples::<f32>()
            .map(|s| s.unwrap())
            .collect();
    assert_eq!(exported.len() as u64, frames);
    // the recording was not disturbed and the export is a prefix of what was recorded
    let (st, _) = r.post("/api/v1/transport/stop", json!({})).await;
    assert_eq!(st, 200);
    let recorded: Vec<f32> = hound::WavReader::open(r.library().join("run1").join("in-2_01.wav"))
        .unwrap()
        .samples::<f32>()
        .map(|s| s.unwrap())
        .collect();
    assert!(recorded.len() >= exported.len());
    assert_eq!(&recorded[..exported.len()], &exported[..]);
}
