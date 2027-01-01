# Architecture

This page separates what **exists today** from what the
[specification](../SPECIFICATION.md) **plans**. Planned parts are marked as such. Where the
specification leaves a value open, it is shown as `TODO_`.

## What exists today (milestone 3)

The repository is a Cargo workspace with two crates.

| Crate | Content today |
|---|---|
| `arec` | The binary. Parses `--config <file.json>`, `--version`, `--help`, loads the settings, starts the engine (libmxl loaded at run time), binds `0.0.0.0:<WEB_PORT>` and `0.0.0.0:<NMOS_PORT>`, serves HTTP, REST API and WebSocket, handles SIGTERM and SIGINT |
| `arec-core` | The library. `config` (environment > JSON file > defaults, validation, exit codes), `http` (`/livez`, `/readyz`, `/metrics`, graceful drain with timeout), `inputs` (input slot registry and connection rules), `nmos` (NMOS node on `mxl-nmos`), `state` (files under `STATE_DIR`), `engine` (recording engine), `control` (wires engine, registry and node; commands, sampler, metrics), `api` (REST and WebSocket), `takes` (the take library) |

There is no WebRTC code yet. `/readyz` is 503 until the registry has accepted the NMOS node
(when a registry is configured), `STATE_DIR` and `LIBRARY_DIR` are writable and libmxl is
loaded (see [roadmap](roadmap.md), contract rule V7). The service starts without libmxl and
says why it is not ready. The REST API and the WebSocket are described in [api.md](api.md).

```mermaid
flowchart LR
    subgraph arec_bin["crate arec (binary)"]
        CLI["CLI: --config, --version, --help"]
        SIG["signal handling: SIGTERM, SIGINT"]
    end
    subgraph core["crate arec-core (library)"]
        CFG["config: env, JSON file, defaults"]
        HTTP["http: livez, readyz, metrics"]
        API["api: REST and WebSocket"]
        CTL["control: recorder, policy, sampler"]
        REG["inputs and nmos: slots, IS-04, IS-05"]
        ENG["engine: reader, ring, writer, takes"]
    end
    CLI --> CFG
    CLI --> HTTP
    SIG --> CTL
    HTTP --> API
    API --> CTL
    CTL --> REG
    CTL --> ENG
    REG -- "FlowAttach" --> ENG
```

`control::Recorder` is the only place that knows engine, registry and node together. The
registry calls the engine through the `FlowAttach` trait and asks `RecorderPolicy` before every
connection change (show mode, armed, recording). A **sampler thread** (not a tokio task, the
engine's lock can be held for a while by `stop_take`) reads levels every 50 ms and the status
every 250 ms and `send`s them into a bounded broadcast buffer (256 messages); WebSocket handlers
read from it, so the engine never waits for a client. A client that falls behind the buffer or
does not take a message within 5 s is closed and gets the whole state when it reconnects.

## Planned overall structure

aRec follows one principle: **one receiver per track** (an input slot without a fixed
channel count) for recording and **one sender per
track** for playback, plus a **timecode receiver**. It shares the platform contract
V1-V14 with its sister project, the MXL audio player (aPlay).

```mermaid
flowchart LR
    MXLIN["MXL flows in"] --> RX["NMOS receiver per track"]
    RX --> REC["recorder thread"]
    REC --> WR["writer thread"]
    WR --> LIB[("library: one mono file per channel")]
    REC -- "pass-through if armed" --> TX["NMOS sender per track"]
    LIB --> PLAY["playback engine"]
    PLAY --> TX
    TX --> MXLOUT["MXL flows out"]
    REC --> MET["meters and peaks"]
    MET -- "WebSocket" --> UI["web UI"]
    API["REST API"] <--> UI
    API --> STATE[("state: edit list, groups, takes, markers")]
    LTC["LTC receiver"] --> REC
```

## Audio path and threads (engine implemented in milestone 1, wired in milestone 3)

Recording:

1. One **reader thread** per connected input slot reads blocks of 10 ms from the MXL flow
   (float32, 48 kHz, planar) 50 ms behind the platform clock (sample index = TAI x 48000),
   and stores them in a lock-free ring addressed by sample index. Missing blocks become
   silence and are counted as gaps. It also keeps peak and RMS per channel in atomics.
2. The **reader thread must not allocate, lock or log** (checked with a counting
   allocator). It never writes to disk itself (contract rule V12). `RECORDER_RT_PRIORITY`
   applies SCHED_FIFO to it.
3. The **writer thread** drains the rings and writes one mono WAV (32-bit float, with `bext`
   time reference and `iXML` channel name) per channel to `LIBRARY_DIR/<take-id>/`. Headers
   are updated every second, so a crash loses at most about a second; files are split
   before 4 GiB. If the writer falls behind, the lost samples are silence in the file and
   are counted. The container choice is assumption A1 in the
   [implementation plan](../IMPLEMENTATION_PLAN.md).
4. Playback reads the files block by block from disk, never the whole file into memory,
   and feeds the sender of each track.
5. Edits are stored as an **edit list** under `STATE_DIR` (and the library). Source files
   are never changed. Storage format (the contract mentions SQLite): see V11 in the
   [implementation plan](../IMPLEMENTATION_PLAN.md).

Priorities (planned):

| Work | Priority |
|---|---|
| Recorder thread | Real-time opt-in via `RECORDER_RT_PRIORITY` (`off`, or 1 to 49; SCHED_FIFO needs the capability `cap_sys_nice+p`, otherwise SCHED_OTHER with a warning) |
| Writer thread | `TODO_` not specified |
| Opus encoder (monitoring) | Own thread, never in the audio thread. Recording has priority |
| Export, also during recording | Throttled, low priority, pauses when the write buffer is full. Recording has priority. Rate and threads: `TODO_` |

`RECORDER_RT_PRIORITY` is applied to the reader threads (milestone 1); the result is the metric `mxl_recorder_realtime`.

## Monitoring path (backend implemented, milestone 10)

Monitoring is a listening path only. It follows the chain used by aPlay:
Opus (stereo, 10 ms frames, 128 kbit/s), sent via RTSP to MediaMTX, played in the browser
over WHEP. Expected latency is about 80 to 150 ms (a guideline, not guaranteed).

```mermaid
flowchart LR
    SEL["channel selection per session"] --> DM["downmix BS.775 from 3.0 up"]
    DM --> LIM["soft limiter"]
    LIM --> ENC["Opus encoder thread"]
    ENC -- "RTSP" --> MTX["MediaMTX"]
    MTX -- "WHEP" --> BR["browser"]
```

```mermaid
sequenceDiagram
    participant B as Browser
    participant R as aRec
    participant M as MediaMTX
    B->>R: start listening
    R->>M: publish Opus over RTSP
    B->>M: WHEP offer
    M-->>B: answer, then audio over WebRTC
    loop keepalive
        B->>R: keepalive
    end
    Note over R: without keepalive listening stops after 15 s
```

Details from the specification:

- Listening starts on demand with a keepalive; without keepalive it stops after 15 s.
- WHEP answers 404 and 503 are shown in the UI as "not ready" (exact wording `TODO_`).
- Levels do not travel over WebRTC; they come over a WebSocket (10 Hz, dBFS per channel,
  with clip indication per channel).
- Two listening sources (proposal): live inputs, and recorded files.
- The setting names `PREVIEW_PUBLISH_URL`, `PREVIEW_PATH_PREFIX`, `PREVIEW_WHEP_URL`,
  `MEDIAMTX_API_URL`, `MEDIAMTX_RTSP_PORT`, `MEDIAMTX_WHEP_PORT`,
  `MEDIAMTX_ICE_UDP_PORT`, `MEDIAMTX_BIN` are a proposal in the specification and are read by
  the code. The three ports and `PREVIEW_PATH_PREFIX` default to 8974, 8619, 8219 and
  `stack/audio-recorder` (decision by Jan, 31 Dec 2026; check against the real port overview of the stack once available); they differ from those of aPlay and the mixer.
  `MEDIAMTX_API_URL` is read but not used yet.
- On the platform the recorder uses the shared MediaMTX of the stack like aPlay (RTSP 8554,
  WHEP 8889, ICE UDP 8189 as platform values; API on localhost 9997). Only
  `PREVIEW_PATH_PREFIX` separates the programs. The built-in MediaMTX ports apply only in
  stand-alone operation.
- The browser sends WHEP requests to the recorder's own web port
  (`POST /api/v1/whep/<path>`; 404 until the stream exists, 503 without MediaMTX). UDP ICE
  does not pass through the ingress. MXL needs no port, only paths.
- Open: ICE port and TURN, a shared crate with aPlay.
- The downmix is configurable by preset through `GET /api/v1/downmix`, `PUT`, `DELETE` and
  `GET /api/v1/downmix/reference`. Authentication: `TODO_`.

How it is built (SPECIFICATION.md 8.1.2): a session thread per browser session is a consumer of
the engine's rings, like the writer thread (`Engine::tap`). The real-time reader threads are not
involved: no lock, no allocation on their path. The session thread mixes 10 ms blocks about
20 ms behind the ring head, encodes Opus, and sends over RTSP (interleaved RTP over TCP) to
MediaMTX; when MediaMTX is away it retries every second. Without `PREVIEW_PUBLISH_URL` the
recorder supervises its own MediaMTX child process (`monitor/mediamtx.rs`). Code in
`crates/arec-core/src/monitor/`: `downmix.rs` (preset, BS.775), `mix.rs` (mix and limiter),
`session.rs` (thread), `rtsp.rs`, `mediamtx.rs`, `mod.rs` (sessions, WHEP proxy).

## NMOS and MXL (receiver half implemented, milestone 2)

- One NMOS receiver per track connects to an MXL audio flow. The receiver has **no fixed
  channel count**: it is an input slot. There is no fixed number of slots and no
  setting for it: each new track (*Create track*) creates a new receiver, registered with
  the registry at creation, and deleting a track removes it. The 64-channel limit applies to
  the sum of connected channels, not to the number of slots. Technical upper limit of the
  slot count: `TODO_`. Implemented: `insert_receiver` and `erase` of `mxl-nmos` announce and
  withdraw a receiver at runtime, and the connection is released before it is removed (tested
  against a mock registry, not yet against nmos-cpp). On an IS-05 activation the recorder
  reads the flow description and takes the channel count; the track format, width and
  (if the user has not set one) the name follow from the connection (specification 3.6).
  Receiver capabilities in IS-04 are audio, float32, 48 kHz and 1 to 64 channels
  (`urn:x-nmos:cap:format:channel_count` min 1, max 64), the same form the AMX uses. Slot IDs come from `NMOS_SEED`, are created once when the track is created and never depend on the position; the slot key is `in-<n>`,
  `n` only grows and is kept in `STATE_DIR/inputs.json`.
  The receiver label is `<NMOS_LABEL> Eingang N` (proposal, `TODO_` final: the platform connects by label, so a change is breaking).
  A connection change is refused (IS-05 answers HTTP 500 with the reason) while the track is
  armed or recording, and in show mode; so is a connection that brings the sum above 64 channels.
  The name of the track is taken from the label of the connected sender (Query API of the
  registry), else from the flow, unless the user has named the track. Active connections are
  saved in `STATE_DIR/connections.json` and re-applied at start (after the armed state of the
  inputs has been given to the engine). The engine is connected through the `FlowAttach` trait
  (`inputs.rs`, adapter `control::EngineAttach`); without libmxl every connection is refused with
  the reason. One NMOS sender per track (not yet implemented) publishes a flow in the
  output domain (`MXL_OUTPUT_DOMAIN_DIR`, `MXL_OUTPUT_DOMAIN_ID`). An additional receiver
  takes the timecode.
- Not provided: the NMOS WebSocket on `NMOS_PORT` + 1 (`mxl-nmos` has none; `TODO_` whether it is needed).
- IDs are derived deterministically from `NMOS_SEED`; only IP literals are announced;
  registration works without DNS-SD via `NMOS_REGISTRY_ADDRESS` and `_PORT`. IS-05 is
  handled as in contract rule V9. See [configuration.md](configuration.md) and the
  contract table in the [implementation plan](../IMPLEMENTATION_PLAN.md).

## HTTP surface

Implemented: `/livez`, `/readyz`, `/metrics` and the REST API with the WebSocket under
`/api/v1` on the web port (milestone 3, draft in specification 12.2 and 12.3, see
[api.md](api.md)). Planned: widgets, config export and import
(`GET/POST /api/v1/config/export|import`, contract rule V10). Authentication through
`API_TOKEN` (specification 14.1, proposal): with a token `/api/v1` needs it (Bearer header or,
for the browser WebSocket, a sub-protocol); without one **the API is open**.

## Web UI

The UI in `web/` is React 19 built on [audio-ui](https://github.com/ouestlabs/audio-ui)
(MIT, vendored under `web/src/vendor/audio-ui/`). The audio engine of audio-ui is not
used: the UI is display and remote control only. The build is a single self-contained
`web/dist/index.html`.

Today the prototype simulates operation without a backend: selection, undo, ring
recording, CSV, project export, monitoring, pass-through, CPU and RAM and display delay.
It is **not a reference for backend behaviour**; the specification is.

```mermaid
flowchart LR
    subgraph today["today"]
        P["UI prototype with simulated data"]
    end
    subgraph planned["planned"]
        U["web UI"] -- "REST" --> A["arec API"]
        A -- "WebSocket meters" --> U
        U -- "WHEP" --> MTX["MediaMTX"]
    end
    P -. "milestone 4 connects it" .-> U
```

## Security and operation

- The container runs as non-root (uid and gid 1000). The example Kubernetes manifest sets
  a read-only root file system.
- No secrets in logs or metrics. `API_TOKEN` is never printed (the code prints
  `<redacted>`); a malformed token is refused at start without echoing it.
- Embedding as a widget is allowed only according to `WIDGET_FRAME_ANCESTORS` (not
  implemented yet).
