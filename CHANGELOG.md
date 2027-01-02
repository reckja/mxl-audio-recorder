# Changelog

All notable changes are documented here. Format based on Keep a Changelog;
versioning follows SemVer.

## [Unreleased]

### Fixed
- Container workflow: the release step no longer fails when the GitHub release of the tag was created by hand; it adds the image digest and the notes to it.

## [0.1.0] - 2027-01-02

First release for a test on the MXL platform. Contents: NMOS receivers per input (1 to 64
channels, created at run time), recording of MXL flows to one mono WAV file per channel
(32-bit float, BWF `bext`/iXML), takes, ring recording, pass-through with an NMOS sender per
input, listening over WebRTC (downmix, Opus, MediaMTX, WHEP), non-destructive editing on a
project model with undo/redo and waveforms, export (BWF/RF64, 16/24/32f, dither), optional
token authentication (`API_TOKEN`), REST API and WebSocket (`/api/v1`, draft), metrics and
probes, and the web UI in live mode. Many values are proposals or `TODO_` (see
SPECIFICATION.md 15 and IMPLEMENTATION_PLAN.md). See `docs/platform-test.md` for the test
procedure and the known limits. Details follow below.

### Added (web UI, live mode)
- Editing on the project API: the timeline shows the project (`GET /project`, WebSocket `project` deltas with
  revision check) with move (also across tracks), trim, split, delete, duplicate, copy/paste, gain, fades, good/bad,
  range operations, range gain envelope, markers, groups, mute/solo/fold, and server-side undo/redo. Drags preview
  locally and send one command on release; a refused command (409 `target_busy` ...) is shown and rolled back.
  Library: place a take on the timeline, remove it, mark it bad. Real waveforms from `GET /takes/{id}/peaks`,
  growing live clips while recording, show-mode locks. Export range "Markierter Bereich" is enabled.
- Token: a backend protected by `API_TOKEN` (401 `unauthorized`) is asked for once in a dialog (password
  field); the token lives in `sessionStorage` only, goes out as `Bearer` (REST) and as the
  `arec.token.<token>` sub-protocol (WebSocket), and is asked for again after the next 401 (also when only the
  WebSocket is refused). Never logged, shown or put in the URL.
- Ring recording dialog, status (window, segments, limit, free-space time, `limitExceeded`) and "RING" tag
  from `GET/PUT /ring` and the WebSocket; locked in show mode and while recording. Take status "good"
  (`PATCH /takes/{id}`) and a ring mark in the library.
- Pass-through switch per track (`PATCH /inputs/{id}` with `thru`) and the state of `thruLive`.
- Monitoring over WebRTC: monitor session, WHEP exchange in the browser, keepalive, retry on 404 and 503,
  readable errors (`unsupported_format`, `monitor_limit`), downmix note and the mix the backend reports.
- Export dialog: creates export jobs (`POST /exports`: scope, range, bit depth, dither, split, cue markers, bad clips,
  mute/solo), follows progress from the WebSocket `export` message, cancel, delete and ZIP download (with a token the
  file is fetched with `Authorization`). Groups and markers are read from `GET /project`.

### Added (milestone 11, export, backend only)
- **Export jobs** (SPECIFICATION.md 9.3 and 9.4, proposal): `POST/GET /api/v1/exports`, `GET/DELETE
  /api/v1/exports/{id}`, `POST .../cancel`, `GET .../files/{name}`, `GET .../download` (ZIP), WebSocket
  message `export`. Renders the project (clips with source offset, channel offset, gain, fades, range
  envelopes, mute/solo, good/bad) to BWF WAV with `bext` (time reference) and `iXML` (track and channel
  names, Ambisonics fields), optional cue markers; RF64 above 4 GiB, 16/24 bit with TPDF dither or 32 bit
  float, range or sections between markers, one file per track or per channel. Streaming in blocks of
  16384 frames, one worker thread with low priority, rate limit and pause while recording, cancel, clean-up
  after 24 h. New setting `EXPORT_DIR` (default `<LIBRARY_DIR>/.export`).

### Added (milestones 12 and 13, backend only)
- **Ring recording** (SPECIFICATION.md 3.1, proposal): setting `{on, by, minutes, gb, protect}` in
  `STATE_DIR/ring.json`, `GET/PUT /api/v1/ring`; ring takes are written in sample-exact segments,
  the oldest whole segments of all ring takes are deleted to keep the window within a time or size
  limit; protection of takes marked good (`PATCH /api/v1/takes/{id}`); ring takes a crash left open
  are completed at the next start; `ring` in `state`, in the 1 Hz `status` message and as its own
  WebSocket message; metrics `mxl_recorder_ring_*` (proposed names).
- **Pass-through** (3.4): `thru` per input (default on, PATCH, persistent, usable in show mode and
  while recording); an armed, connected input is written to an MXL flow in the own output domain
  (`MXL_OUTPUT_DOMAIN_DIR`) with the same sample indexes, in its own thread (recording untouched);
  `thruLive` in the input, metrics `mxl_recorder_thru_*`.
- **NMOS sender per connected input** (3.4, proposal, backend only): IS-04 Source, Flow and Sender in the
  own output domain, label `<NMOS_LABEL> Ausgang N` (new label scheme, `TODO_` to confirm), ids stable
  from `NMOS_SEED` and `out-<n>`; IS-05 `master_enable` mirrors `thru` in both directions (PATCH `thru`
  sets `staged`/`active`, activating the sender switches `thru`; only the own output flow is accepted);
  a changed channel count keeps the ids and updates the source channels and `mxl_flow_id`; the sender
  is withdrawn on disconnect and on deleting the input; sender states are not saved in
  `connections.json`.

### Fixed
- The libmxl read path named the range `[start, start + count)` by `start`; libmxl names a range by
  the index of its last sample. Recorded samples were 479 samples ahead of their index. Fixed and
  covered by a test that a periodic signal could not give.

### Added

- Authentication of the HTTP interface (proposal, SPECIFICATION.md 14.1): with `API_TOKEN` set,
  everything under `/api/v1/` (REST, unknown paths, WebSocket) needs the token, as
  `Authorization: Bearer <token>` or, for the browser WebSocket, as the sub-protocol
  `arec.token.<token>` (never in the URL). Constant-time comparison, otherwise 401
  `{"error":{"code":"unauthorized"}}`. `/livez`, `/readyz`, `/metrics`, `GET /` and the UI
  files stay open. Without `API_TOKEN` the API is open and the start logs a warning.
- `API_TOKEN` is validated: 16 to 128 characters of `A-Z a-z 0-9 - . _ ~`, otherwise exit 78
  (the message never contains the value).

### Added (editing model in the backend, no `web/`)

- Project (SPECIFICATION.md 6, new 12.7, proposal): the non-destructive edit state in
  `crates/arec-core/src/project/`: groups, tracks (one per input), clips, markers, range
  envelopes and take properties; times in frames on the platform clock. Commands with undo and
  redo (200 steps, in memory, same `coalesce` key within 1 s is one step), checks for source
  limits, overlaps, formats and the 64-channel sum, group/block/channel level, single channels
  moved to mono tracks and back, range commands (mute, cut, delete, copy, duplicate, normalize).
- REST `/api/v1/project...` and WebSocket message `project` (deltas with a revision); show mode
  locks editing; editing is allowed while recording in edit mode (clips of the running take are
  virtual and not editable until the stop).
- A stopped take puts its clips on the timeline by itself (no undo step); what it records over is
  cut out as one undo step (3.3, proposal). Deleting a take removes its clips and undo entries.
- Project file `STATE_DIR/project.json` (atomic, autosave, saved at shutdown); an unusable file is moved
  aside, never overwritten.
- `GET /api/v1/takes/{id}/peaks`: min/max per column from the WAV files (parts, late start), cached in
  memory and in `STATE_DIR/peaks/`.

### Added (milestone 10: monitoring over WebRTC, backend only, no `web/`)
- Listening path (SPECIFICATION.md 8.1, new section 8.1.2): a thread per browser session reads
  the engine's rings (`Engine::tap`; the real-time reader threads are untouched), mixes 10 ms
  blocks, encodes Opus (stereo, 10 ms, 128 kbit/s) and publishes over RTSP to MediaMTX. Channel
  selection per input (block or single 1-based channel), downmix from three channels after
  ITU-R BS.775 (centre and surrounds -3 dB, heights -6 dB, LFE left out), single channels as a
  mono power sum, soft limiter on the listening branch only. Retries the RTSP connection every
  second; stops 15 s after the last keepalive; at most 8 sessions.
- API: `GET /api/v1/monitor`, `PUT|GET|DELETE /api/v1/monitor/{session}`,
  `POST /api/v1/monitor/{session}/keepalive`, `POST /api/v1/whep/{path}` (WHEP passed on to
  MediaMTX, 404 until the stream exists, 503 without MediaMTX), `GET|PUT|DELETE /api/v1/downmix`,
  `GET /api/v1/downmix/reference` (preset in the format of the MXL Audio Mixer, saved in
  `STATE_DIR/downmix.json`). New error codes `monitor_limit` (409) and `unsupported_format` (400).
- Built-in MediaMTX as a supervised child process (restart with 1 s to 30 s backoff, stopped at
  shutdown, exit 75 on a taken port, only RTSP and WHEP on loopback and the ICE UDP port are
  opened; configuration `STATE_DIR/mediamtx.yml`). Without the program the recorder still starts
  (`available: false`). The container image contains MediaMTX v1.20.1 (checksum pinned).
- Settings `PREVIEW_PUBLISH_URL`, `PREVIEW_WHEP_URL`, `MEDIAMTX_API_URL` (read only) and
  `MEDIAMTX_BIN`; `PREVIEW_PATH_PREFIX` is now validated (exit 78). Without
  `PREVIEW_PUBLISH_URL` the built-in MediaMTX is used, with it the shared one of the stack.
- Metrics (names are a proposal): `mxl_recorder_monitor_sessions`,
  `mxl_recorder_monitor_dropped_frames_total`, and with the built-in MediaMTX
  `mxl_recorder_mediamtx_running` and `mxl_recorder_mediamtx_restarts_total`.
- Dependencies: `opus` 0.4 (MIT OR Apache-2.0; libopus BSD-3-Clause, built from source by
  `opusic-sys`, needs `cmake` in the build image), tokio feature `process`. Code adapted from aPlay
  (MIT) is listed in THIRD_PARTY_NOTICES.md.
- Not included: UI connection, groups, listening to recorded files, Ambisonics downmix,
  WHEP session resource (`PATCH`/`DELETE`), `MEDIAMTX_API_URL` use. The new endpoints fall under
  the `API_TOKEN` check of `/api/v1`.

### Added (web UI delivery and platform test, backend and container only)
- The backend serves the built web UI on `WEB_PORT`: `GET /`, static files and an
  `index.html` fallback for paths without extension; probes, metrics and `/api` win, unknown
  paths below `/api` are JSON 404. New setting `WEB_ROOT` (proposal, SPECIFICATION.md 12.6;
  not set: no UI, missing directory: warning only). Safe path resolution, content types,
  `index.html` not cached. tokio feature `fs`; no new crates.
- Container image: extra `node:22` build stage (`npm ci`, `npm run build` in `web/`), UI in
  `/app/web`, `WEB_ROOT=/app/web`. The CI `image` job starts the container and checks `GET /`
  (HTML with `<title>`), `/api/v1/version` and the JSON 404 below `/api`.
- `deploy/k8s/deployment.yaml` with the environment variables for a platform test,
  `deploy/compose.example.yaml`, and `docs/platform-test.md` (first test on the platform).

### Added (milestone 4b: web UI connected to the backend, `web/` only)
- **Live mode** of the web UI (SPECIFICATION.md 13.2): when `/api/v1/version` answers on the same
  origin (JSON with `apiVersion`), the UI loads `GET /api/v1/state`, follows `/api/v1/ws` (reconnect
  with backoff 0.5 s to 10 s, connection status in the header) and drives the backend: create,
  rename, arm and delete inputs, "arm all", record and stop, edit/show mode, and the take library
  (list, delete after confirmation). Live meters (`peakDb`) and the status bar (gaps, write
  buffer, free space) come from the WebSocket. Backend errors (409/503 codes) are shown as
  German/English messages. Without a backend (artifact, file, `vite dev`, or `?demo`) the UI
  stays the simulated prototype, unchanged.
- In live mode everything that is not at the backend yet (editing, clips, markers, groups,
  export, ring recording, monitoring, playback, pass-through, mute, solo, CSV, project file,
  take dialog) is greyed out with the tooltip "follows in a later version"; simulated displays
  (CPU, RAM, "MXL flow connected") are not shown. The timeline shows no clips.
- Tests: `web/test/live.cjs` (Playwright against `web/test/mock-backend.cjs`, a small
  `node:http` mock with the API shapes of `docs/api.md`; no new dependency).

### Added (milestone 3: API and WebSocket, backend only)
- The recording engine (milestone 1) is wired to the input registry and NMOS node (milestone 2)
  in the binary: `FlowAttach` on the engine, a real `ConnectionPolicy` (show mode, armed,
  recording), the engine config from the settings, saved armed state given to the engine at
  start, SIGTERM/SIGINT close the running take (files complete) and then withdraw the NMOS
  node, within `SHUTDOWN_TIMEOUT_S`. Exit codes stay 143, 130, 75, 78.
- REST API under `/api/v1` (JSON, errors as `{"error":{"code","message"}}`): version, health,
  state, inputs (create, read, rename, arm, delete, "arm all"), mode, transport (record, stop),
  takes (list, read, delete). Draft in SPECIFICATION.md 12.2, described in `docs/api.md`. **No
  authentication yet** (`API_TOKEN` is read but not checked, `TODO_`).
- WebSocket `/api/v1/ws`: the first message is the whole state, then input, recording and mode
  events, meters (peak and RMS per channel in dBFS, about 20 Hz) and status (about 1 Hz). The
  engine never waits for clients: a bounded buffer, slow clients are cut off.
- `STATE_DIR/inputs.json` keeps `armed` per input (older files stay readable).
- New setting `MXL_LIB_PATH` (proposal): directory with `libmxl.so.1`, unset = linker path,
  `off` = do not load. Without libmxl the service starts, `/readyz` is 503 with the reason and
  starting a take answers 503 `engine_unavailable`.
- `/readyz` is ready when the registry accepted the node (if configured), `STATE_DIR` and
  `LIBRARY_DIR` are writable and libmxl is loaded; 503 names the reason.
- `/metrics` (names are a proposal, SPECIFICATION.md 12.1): `mxl_recorder_realtime`,
  `_engine_available`, `_nmos_registered`, `_recording`, `_takes_total`, `_inputs`,
  `_inputs_armed`, `_connected_channels`, `_write_buffer_fill`, `_free_bytes`,
  `_websocket_clients`, and per input `_gap_events_total`, `_gap_frames_total`,
  `_overrun_frames_total`, `_errors_total{cause}`.
- Engine: `slot_armed`, `is_recording`, `forget_slot`, `UnavailableFactory`.
- Tests: HTTP and WebSocket against port 0 with the fake engine, CLI restart test, CLI test
  without libmxl, and an end-to-end test with real libmxl (`crates/arec/tests/e2e_mxl.rs`,
  only with `MXL_LIB_PATH`, skipped in CI).

### Changed
- **Breaking (pre-release):** the binary no longer refuses every connection: with libmxl an IS-05
  activation now opens the flow. `/readyz` needs libmxl (use `MXL_LIB_PATH=off` only for
  development and tests).
- axum gets the features `json` and `ws`.

### Added (milestone 2, receiver half)
- NMOS node on `mxl-nmos` v0.1.2 (IS-04 v1.3, IS-05 v1.2, BCP-007-03 MXL transport) on
  `NMOS_PORT`, with registration at a static registry, persistence of the active connections
  (`STATE_DIR/connections.json`) and re-applying them at start.
- Input slots (SPECIFICATION 3.6): each slot is one NMOS receiver (audio, float32, 48 kHz,
  1 to 64 channels), created and removed at run time, key `in-<n>` never reused
  (`STATE_DIR/inputs.json`), IDs from `NMOS_SEED`. Connection rules: sum of connected channels
  at most 64, no change while armed/recording or in show mode (refused as HTTP 500 with the
  reason), track name from the sender label (Query API) or the flow unless set by the user.
  The engine attaches through the `FlowAttach` trait (milestone 1); until then the binary
  refuses every connection.
- `/readyz` is 503 until the registry has accepted the node (when `NMOS_REGISTRY_ADDRESS` is
  set), at shutdown the node withdraws all resources (Node last) within `SHUTDOWN_TIMEOUT_S`.
- Tests: unit tests with a fake engine, HTTP tests of the node and a mock registry, CLI tests
  for exit codes 78 and 75 and readiness.

### Changed
- **Breaking (pre-release):** `NMOS_HOST_ADDRESS` must be an IPv4 literal that is neither
  `0.0.0.0` nor loopback, `NMOS_DNS_SD=true` is refused (exit 78, no DNS-SD in this build),
  `STATE_DIR` must be writable (exit 78). Receiver label scheme `<NMOS_LABEL> Eingang N`
  (proposal): the platform routes by label, so a later change is breaking.
- Minimum Rust version 1.80 to 1.97 (required by `mxl-nmos`).
- The binary logs with `tracing` to stderr.
- SPECIFICATION.md 3.6, 11, 12, 15: closed open points for caps (same form as the AMX), runtime
  add/remove, rejection of activations; the NMOS WebSocket on `NMOS_PORT`+1 is not provided.

### Documentation
- Concept "NMOS inputs without a fixed track width" (request by Jan, 31 Dec 2026; item 29):
  one input slot per track (created with *Create track*, no fixed slot count), each an NMOS receiver without a fixed channel count, registered at creation and removed with the track; format,
  width and name follow the connection; locks while armed/recording and in show mode;
  source loss counted as a gap; connection indicator per track (nothing connected /
  connected / no signal, warning for armed unconnected tracks, *Arm all* counts them, never
  blocks recording; metric/API name `TODO_`); CSV format only for unconnected slots. In
  SPECIFICATION.md (2, 3, 3.6, 6.4, 10, 11, 15), `docs/concepts.md`, `architecture.md`,
  `user-guide.md`, `configuration.md`, `roadmap.md`, IMPLEMENTATION_PLAN.md. Open (`TODO_`):
  slot count upper limit, receiver add/remove at runtime in IS-04, receiver label scheme (breaking change for label-based routing),
  IS-04 caps, AMX reporting in NMOS, channel names, rejected activations, over 64 channels.
- `docs/`: table of contents, concepts, architecture (with Mermaid diagrams), user guide for
  the web UI, configuration reference, development guide and roadmap, in English. The
  specification stays German and is linked.
- Platform operation of the WebRTC path: shared MediaMTX (RTSP 8554, WHEP 8889, ICE UDP 8189,
  API on localhost 9997), variables, WHEP via own web port, network openings table, MXL needs
  no port; in SPECIFICATION.md, `docs/configuration.md`, `docs/architecture.md`,
  `docs/roadmap.md`. Open: check ports against the real port overview.

### Added
- Recording engine core (milestone 1), module `arec-core::engine`, not yet wired into the
  binary (milestone 3): flow readers behind a `FlowSource` trait (libmxl loaded at run time,
  fake flow for tests), real-time reader thread (no allocation, locks or logging; gaps
  counted, never guessed; optional SCHED_FIFO from `RECORDER_RT_PRIORITY`), lock-free ring
  addressed by sample index, writer thread with one mono 32-bit float WAV per channel
  (BWF `bext` time reference = sample index, iXML channel name, header updates every second,
  new part before 4 GiB), takes under `LIBRARY_DIR/<take-id>/` with `take.json`, peak/RMS
  meters, status (gaps, write buffer fill, free space), at most 64 channels in total, TAI
  clock check, clean shutdown. Assumptions A1-A8 in IMPLEMENTATION_PLAN.md. Tests with a fake
  sine flow and, when `MXL_LIB_PATH` is set, with real libmxl (sample-exact).
- Dependencies: `mxl` (Apache-2.0, git, revision pinned to the platform), `libc`, `uuid`;
  tests: `hound`, `tempfile`.
- Settings `MEDIAMTX_RTSP_PORT` (8974), `MEDIAMTX_WHEP_PORT` (8619),
  `MEDIAMTX_ICE_UDP_PORT` (8219), `PREVIEW_PATH_PREFIX` (`stack/audio-recorder`): parsed and
  validated, tests added (decision by Jan, 31 Dec 2026).
- Project scaffold: Cargo workspace (`arec`, `arec-core`), configuration
  (env > JSON file > default, exit code 78 on invalid values), HTTP server with
  `/livez`, `/readyz`, `/metrics`, graceful shutdown (exit 143), port bind failure
  (exit 75), Dockerfile, CI workflows, example deployment manifests.
- UI prototype in `web/` (React 19, single `dist/index.html`) built on
  [audio-ui](https://github.com/ouestlabs/audio-ui) by Ouest Labs (MIT), vendored
  under `web/src/vendor/audio-ui/` (one file modified, noted in its header). It simulates
  tracks and groups, clip selection (click, Shift, Ctrl/Cmd, rectangle), undo/redo,
  editable shortcuts, project JSON/ZIP, formats up to 7.1.4 including 3.0, ring
  recording and CSV track names, without a backend. Third-party notice in
  `THIRD_PARTY_NOTICES.md` and `web/THIRD_PARTY_LICENSES/`.
- SPECIFICATION.md: new normative sections from the prototype round (terms and edit
  levels group/block/channel, selection and move rules, undo and shortcuts, track
  management and CSV names, vertical meters, take naming and take automation, markers,
  ring recording, project export, deviations from audio-ui), WebRTC listening
  (Opus, MediaMTX, WHEP; proposal) and the base facts (receiver and sender per track,
  timecode receiver with LTC first, clock = sample index on the platform clock, one mono
  file per channel, multichannel BWF/RF64 export, non-destructive editing, edit/show mode).
- IMPLEMENTATION_PLAN.md: rule texts, status and evidence for platform contract V1-V14
  (all currently "Luecke", partly touched: V1, V6, V7, V8, V12); milestones for the new
  UI features.

- SPECIFICATION.md (round 3 decisions, 31 Dec 2026): monitoring downmix from 3.0 up
  (BS.775, listening branch only, recording stays discrete, soft limiter, mixer preset format,
  `/downmix` API), per-session monitor selection without level/pan, display delay for
  monitoring (modes automatic/on/off, default 100 ms is a proposal), new formats (7.1, 4.0
  quad, first-order Ambisonics AmbiX), channel order table, pass-through per track, key R
  guard, overwrite, loop and range gain/fades, clip good/bad status, take back from library,
  cut cursor during recording (edit mode), export dialog and export during recording (edit
  mode, throttled), learn mode, language and theme, manual, CPU/RAM display, panel and list
  widths. Section 3.5 (per-channel delay compensation) is a proposal only; open points
  consolidated in section 15.
- IMPLEMENTATION_PLAN.md: round 3 items sorted into milestones 5-7, 10, 11, 13 and new
  milestones 14-16; acceptance is now milestone 17. V1-V14 table unchanged.

### Changed
- Minimum supported Rust version is now 1.87 (required by the `mxl` crate). The build stage
  of `docker/Dockerfile` installs `clang` and `libclang-dev` (bindgen in `mxl-sys`).
- Port defaults (decision by Jan, 31 Dec 2026; to be checked against the real port overview
  of the stack): `WEB_PORT` 8210 (was placeholder 8090), `NMOS_PORT` 3362 (was unset, now
  `u16`, NMOS WebSocket 3363). Example Kubernetes manifest and Dockerfile `EXPOSE` follow.
  Exit code 75 on a port that cannot be bound is unchanged.
- SPECIFICATION.md 8.1: the former rule "no downmix of multichannel blocks to stereo" is
  reversed (downmix from 3.0 up, monitoring only). "Hörweg" is called "Mithören" in the UI.
- SPECIFICATION.md: the lock "editing during recording" applies in show mode only; export is
  edit mode only.
- SPECIFICATION.md: milestone numbers renumbered (timecode 9, WebRTC 10, export 11);
  Undo/Redo is no longer open (details TODO_); Show mode locks ring recording, marker
  deletion and format changes.
- README.md: status note mentions the UI prototype.
