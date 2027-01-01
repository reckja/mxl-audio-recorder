# Configuration reference

Source: section 11 of the [specification](../SPECIFICATION.md) (German) and
`crates/arec-core/src/config.rs`. Unknown values are marked `TODO_`.

## How settings are resolved

All settings come from **environment variables**, optionally from a **JSON file**.
Precedence: **environment > file > default**.

- An empty environment value counts as **not set** (the code also treats an empty value in
  the file as not set).
- The JSON file uses the same names as the environment variables. **Unknown keys in the
  file are rejected.** Unknown environment variables are ignored.
- File values: strings, numbers and booleans are accepted; `null` is skipped; arrays are
  rejected; an object (for `NMOS_TAGS`) is accepted as JSON.
- Text values must not have leading or trailing whitespace.
- Start with a file: `arec --config <file.json>`. The location of a default file is
  `TODO_` (today only `--config <path>`).

Example file (placeholder values):

```json
{
  "WEB_PORT": 8210,
  "NMOS_LABEL": "aRec example",
  "NMOS_REGISTRY_ADDRESS": "192.0.2.10",
  "SHUTDOWN_TIMEOUT_S": 10
}
```

## Command line

| Argument | Effect |
|---|---|
| `--config <file.json>` | Read the JSON file |
| `--version`, `-V` | Print `arec <version>` and exit |
| `--help`, `-h` | Print usage and exit |

## Settings

"Effect today" says what the current scaffold does with the value. **Parsed only** means
the value is read and validated but nothing uses it yet. A column "applies immediately or
after restart" is missing in the specification (contract rule V1) and is `TODO_`.

| Setting | Default | Validation | Effect today |
|---|---|---|---|
| `STATE_DIR` | `/config` | text, must be writable (else exit 78) | Holds `inputs.json` (input slots), `connections.json` (active IS-05 connections), `node-id` (NMOS node ID when no seed is set), `downmix.json` (monitoring downmix preset, absent = BS.775) and `mediamtx.yml` (generated configuration of the built-in MediaMTX). Will hold more state later |
| `LIBRARY_DIR` | `/data/library` | text | Holds the recordings: `<take-id>/take.json` and one WAV per channel. Created if missing; must be writable, else `/readyz` is 503 |
| `EXPORT_DIR` | `<LIBRARY_DIR>/.export` (proposal) | text | Results of the export jobs, one directory `<job-id>/` per job with the audio files and `job.json`. Created when needed; a dot directory so that the library does not read it as a take. Jobs are removed 24 hours after they end |
| `WEB_PORT` | `8210` (decision by Jan, 31 Dec 2026; check against the real port overview of the stack once available) | integer 1 to 65535 | Port of the HTTP server (binds `0.0.0.0`) |
| `NMOS_PORT` | `3362` | integer 1 to 65535 | Port of the NMOS Node and Connection API (binds `0.0.0.0`; bind failure exit 75). An NMOS WebSocket on `NMOS_PORT` + 1 (3363) is not provided: `mxl-nmos` has none (`TODO_`) |
| `MEDIAMTX_RTSP_PORT` | `8974` | integer 1 to 65535 | Built-in MediaMTX only (no `PREVIEW_PUBLISH_URL`): RTSP, bound to `127.0.0.1`. A taken port exits 75 (only when the program exists) |
| `MEDIAMTX_WHEP_PORT` | `8619` | integer 1 to 65535 | Built-in MediaMTX only: WHEP, bound to `127.0.0.1`, reached through `POST /api/v1/whep/<path>` |
| `MEDIAMTX_ICE_UDP_PORT` | `8219` | integer 1 to 65535 | Built-in MediaMTX only: UDP port of WebRTC audio. The browser must reach it directly |
| `PREVIEW_PATH_PREFIX` | `stack/audio-recorder` | `a-z 0-9 - . _` and `/` between non-empty parts (else exit 78); leading and trailing `/` dropped | Path prefix on MediaMTX (`<prefix>/<session>`); the only thing that separates programs on a shared MediaMTX |
| `PREVIEW_PUBLISH_URL` | not set (proposal) | `rtsp://host[:port]`, no credentials, no path (else exit 78) | RTSP base of the **shared** MediaMTX. Not set: the recorder runs its own MediaMTX |
| `PREVIEW_WHEP_URL` | not set (proposal) | `http://` or `https://` URL, no credentials (else exit 78) | WHEP base of the MediaMTX for the WHEP proxy. Not set: built-in `http://127.0.0.1:<MEDIAMTX_WHEP_PORT>`; with a shared MediaMTX WHEP answers 503 |
| `MEDIAMTX_API_URL` | not set (proposal) | `http://` or `https://` URL | Parsed only (no path management yet) |
| `MEDIAMTX_BIN` | `mediamtx` (proposal) | text, a path or a name in `PATH` | Program of the built-in MediaMTX. If it is not found the recorder still starts (warning; `GET /api/v1/monitor` says `available: false`) |
| `NMOS_SEED` | not set | text | Derives all NMOS IDs deterministically (UUIDv5). Without it the node ID is kept in `STATE_DIR/node-id` |
| `NMOS_LABEL` | not set (`aRec`, `TODO_` final name) | text | Node label and prefix of the device and receiver labels (`<NMOS_LABEL> Eingang N`). Takes effect at start |
| `NMOS_TAGS` | `{}` | JSON object, string to array of strings | Tags on the node and the device |
| `NMOS_HOST_ADDRESS` | not set (first non-loopback IPv4 of the host) | IPv4 literal, not `0.0.0.0`, not loopback (else exit 78) | The only address announced in IS-04 (`href`, `api.endpoints`) |
| `NMOS_REGISTRY_ADDRESS` | not set | IPv4 literal or DNS name; needs `NMOS_REGISTRY_PORT` | Static registry. Unset: no registration, `/readyz` ready at once |
| `NMOS_REGISTRY_PORT` | not set | integer 1 to 65535; needs `NMOS_REGISTRY_ADDRESS` | Registration API port |
| `NMOS_QUERY_ADDRESS` | not set (the registry address) | IPv4 literal or DNS name | Query API for the readiness check and for sender labels |
| `NMOS_QUERY_PORT` | not set (registry port + 1) | integer 1 to 65535 | Query API port |
| `NMOS_DNS_SD` | `false` | `true`, `false`, `1`, `0` (any case) | `true` is refused with exit 78: this build has no DNS-SD support (`mxl-nmos` feature `dns-sd` off) |
| `MXL_LIB_PATH` | not set (proposal) | text | Directory with `libmxl.so.1`. Unset: the dynamic linker finds it (`LD_LIBRARY_PATH`). `off`: libmxl is not loaded (development and tests; the engine is "unavailable", not a readiness condition). A library that cannot be loaded does not stop the service: `/readyz` is 503 with the reason |
| `MXL_DOMAIN_SCAN_PATH` | `/Volumes/mxl` | text | Directories below it with a `domain_def.json` are the MXL domains the NMOS node offers (`constraints`, activation) and the engine opens flows in |
| `MXL_OUTPUT_DOMAIN_DIR` | not set | text | Also listed as a visible domain if it has a `domain_def.json` |
| `MXL_OUTPUT_DOMAIN_ID` | not set | text | Parsed only |
| `MXL_HISTORY_DURATION_NS` | `200000000` | non-negative integer | Parsed only |
| `MXL_CLEANUP_ON_EXIT` | `false` | boolean as above | Parsed only |
| `SHUTDOWN_TIMEOUT_S` | `10` | integer, at least 1 | Time allowed for draining connections after SIGTERM |
| `RECORDER_RT_PRIORITY` | `off` | `off` or integer 1 to 49 | SCHED_FIFO priority of the reader threads; without the right (`cap_sys_nice+p`) a warning and SCHED_OTHER. Shown as `mxl_recorder_realtime` |
| `API_TOKEN` | not set | 16 to 128 characters of `A-Z a-z 0-9 - . _ ~` (proposal, specification 14.1) | Set: `/api/v1` (REST and WebSocket) needs the token, see [api.md](api.md#authentication). Not set: the API is open and the start logs a warning. Wrong format: exit 78 (the message names the key and the reason, never the value). **Never logged** (printed as `<redacted>`) |
| `WEB_ROOT` | not set (proposal, specification 12.6); `/app/web` in the container image | text, a directory | Directory of the built web UI (`web/dist`). Served on `WEB_PORT`, see "Web UI" below. Not set or empty: no UI. A missing directory or one without `index.html` is not an error: a warning at start, no UI, `/readyz` unaffected |
| `WIDGET_FRAME_ANCESTORS` | `'self'` | text (not validated yet) | Parsed only. Planned: CSP `frame-ancestors` |

### WebRTC settings

The defaults of the ports and of `PREVIEW_PATH_PREFIX` are a decision by Jan (31 Dec 2026); check
them against the real port overview of the stack once available. `PREVIEW_PUBLISH_URL`,
`PREVIEW_WHEP_URL`, `MEDIAMTX_API_URL` and `MEDIAMTX_BIN` are a proposal in specification
section 8.1 (milestone 10). None of the three URLs has a default; examples for the stack are
`TODO_`. Without `PREVIEW_PUBLISH_URL` the recorder starts its own MediaMTX as a child process
(configuration `STATE_DIR/mediamtx.yml`, restarted with a 1 s to 30 s backoff, stopped at
shutdown). The WHEP client of the recorder does not use `HTTP_PROXY`: MediaMTX is an internal
service.

**Operation on the platform.** The recorder takes the same route as aPlay: same variables,
the shared MediaMTX of the stack, only its own path prefix.

| Setting | Meaning on the platform |
|---|---|
| `PREVIEW_PUBLISH_URL` | RTSP target on the shared MediaMTX (platform value: port 8554) |
| `PREVIEW_WHEP_URL` | WHEP base of the shared MediaMTX (platform value: port 8889) |
| `MEDIAMTX_API_URL` | MediaMTX API, reachable on localhost only (port 9997) |
| `PREVIEW_PATH_PREFIX` | The only thing that separates the programs on the shared MediaMTX |

- The ports 8554 (RTSP), 8889 (WHEP) and 8189 (ICE UDP) are the platform values already in
  use in the stack. The UDP port stays the same, so nothing new has to be opened.
- The built-in MediaMTX ports and `MEDIAMTX_BIN` apply **only in stand-alone operation**.
- WHEP requests go to the recorder's own web port: `POST /api/v1/whep/<path>`. The answer
  is 404 until the stream exists and 503 without MediaMTX.
- UDP ICE does not pass through the ingress; the browser must reach the ICE UDP port of
  MediaMTX directly.
- With the built-in MediaMTX, `NMOS_HOST_ADDRESS` is also the ICE address.
- MXL needs no port, only paths.

For comparison (reference only): aPlay web 8200, NMOS 3352, MediaMTX 8964 / 8609 / 8209;
mixer web 8190, NMOS 3342.

Requests to the NMOS registry and Query API follow `HTTP_PROXY` (also `ALL_PROXY`); list the
registry in `NO_PROXY` where a proxy is set.

**Network openings:**

| Direction | Port | Purpose |
|---|---|---|
| Ingress to recorder | TCP `WEB_PORT` | UI, API, WHEP |
| Internal | `NMOS_PORT` and `NMOS_PORT` + 1 | NMOS API and WebSocket |
| Outgoing to registry and query | `NMOS_REGISTRY_PORT`, `NMOS_QUERY_PORT` | registration, query |
| Outgoing to shared MediaMTX | RTSP (8554), API (9997, localhost) | publish, path management |
| Browser to MediaMTX | UDP ICE (8189) | WebRTC audio |

Open: check the ports against the real port overview of the stack (which port pairs are
really free).

### Settings of the user interface

Ring recording, take automation, shortcuts, row height, learn assignments, language,
colour scheme, widths of track list and side panel, and display delay are UI settings
(specification sections 3.1, 5, 6.3, 6.7, 8.1.1, 8.2, 13.1). Whether and where they are
persisted (project, `STATE_DIR`, browser) is `TODO_`. The prototype keeps them in the
browser.

## Exit codes and signals

| Situation | Behaviour |
|---|---|
| Invalid value or unknown argument | Message with key and reason, exit code **78** |
| Port cannot be bound | Exit code **75** |
| SIGTERM | Orderly shutdown within `SHUTDOWN_TIMEOUT_S`, exit code **143**. `/readyz` turns to not ready first |
| SIGINT | Same shutdown, exit code 130 (in the code; not listed in the specification) |

## HTTP endpoints

All on the web port.

| Path | Behaviour |
|---|---|
| `/livez` | 200 while the process runs |
| `/readyz` | 503 until ready, then 200. Ready means: the registry has accepted the node (if one is configured), `STATE_DIR` and `LIBRARY_DIR` are writable, libmxl is loaded. The 503 text names the reason |
| `/metrics` | Prometheus text, prefix `mxl_recorder_` |
| `/api/v1/...` | REST API and WebSocket (draft), see [api.md](api.md) |
| `/api`, any other unknown path below `/api` | 404 with the JSON error object, never the UI |
| `/`, other files and paths | The web UI if `WEB_ROOT` is set (see below); else 404 |

### Web UI

With `WEB_ROOT` set, the UI comes from the same port as the API (no CORS). Order: probes,
metrics and API first, then the UI.

- `GET /` gives `index.html` (`Cache-Control: no-cache`). Other `GET` and `HEAD` paths give
  the file of that name below `WEB_ROOT` (`Cache-Control: public, max-age=3600`, content
  type by extension). Other methods: 405.
- A path that has no file: with a file extension 404, without one `index.html` (status 200).
- Path traversal is refused (404): `..`, hidden segments (starting with `.`), `\`, NUL,
  bad percent-encoding, and symbolic links that lead out of `WEB_ROOT`.
- `WEB_ROOT` is checked once at start.

Metrics (the names beyond the first two are a proposal, specification 12.1): `mxl_recorder_build_info`
(label `version`), `mxl_recorder_mode` (label `mode`, 1 marks the active mode; switch it with
`PUT /api/v1/mode`), `mxl_recorder_realtime`, `_engine_available`, `_nmos_registered`, `_recording`,
`_takes_total`, `_inputs`, `_inputs_armed`, `_connected_channels`, `_write_buffer_fill`,
`_free_bytes`, `_websocket_clients`, `_monitor_sessions`, `_monitor_dropped_frames_total`, with the built-in
MediaMTX `_mediamtx_running` and `_mediamtx_restarts_total`, and per input (label `input`) `_gap_events_total`,
`_gap_frames_total`, `_overrun_frames_total`, `_errors_total` (label `cause`: `read`, `write`).
Metrics for the ring recording, CPU and RAM are `TODO_`.

## Container defaults

The image runs as uid and gid 1000, creates `/config` and `/data/library`, contains the
built web UI in `/app/web` (`WEB_ROOT=/app/web`), exposes 8210 (placeholder) and starts
`arec` as entry point. It does not contain libmxl (`MXL_LIB_PATH`).
First test on the platform: [platform-test.md](platform-test.md). The example manifests in `deploy/` use
placeholders (see the `TODO_` markers there), a registry address in `192.0.2.0/24` and
take `API_TOKEN` from a secret, never inline.
