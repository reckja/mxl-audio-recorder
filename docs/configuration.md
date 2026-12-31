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
  "WEB_PORT": 8090,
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
| `STATE_DIR` | `/config` | text | Parsed only. Will hold state (edit list and so on) |
| `LIBRARY_DIR` | `/data/library` | text | Parsed only. Will hold the recordings (takes) |
| `WEB_PORT` | `8090` (placeholder, final value `TODO_`) | integer 1 to 65535 | Port of the HTTP server (binds `0.0.0.0`) |
| `NMOS_PORT` | `TODO_` (unset) | integer 1 to 65535 | Parsed only. The NMOS WebSocket is planned on `NMOS_PORT` + 1 |
| `NMOS_SEED` | not set | text | Parsed only. Will derive all NMOS IDs deterministically |
| `NMOS_LABEL` | not set | text | Parsed only |
| `NMOS_TAGS` | `{}` | JSON object, string to array of strings | Parsed only |
| `NMOS_HOST_ADDRESS` | not set | text (no IP check yet) | Parsed only. Planned: only an IP literal is announced |
| `NMOS_REGISTRY_ADDRESS` | not set | text | Parsed only |
| `NMOS_REGISTRY_PORT` | not set | integer 1 to 65535 | Parsed only |
| `NMOS_QUERY_ADDRESS` | not set | text | Parsed only. Planned default: the registry address |
| `NMOS_QUERY_PORT` | not set | integer 1 to 65535 | Parsed only. Planned default: registration port + 1 |
| `NMOS_DNS_SD` | `false` | `true`, `false`, `1`, `0` (any case) | Parsed only |
| `MXL_DOMAIN_SCAN_PATH` | `/Volumes/mxl` | text | Parsed only |
| `MXL_OUTPUT_DOMAIN_DIR` | not set | text | Parsed only |
| `MXL_OUTPUT_DOMAIN_ID` | not set | text | Parsed only |
| `MXL_HISTORY_DURATION_NS` | `200000000` | non-negative integer | Parsed only |
| `MXL_CLEANUP_ON_EXIT` | `false` | boolean as above | Parsed only |
| `SHUTDOWN_TIMEOUT_S` | `10` | integer, at least 1 | Time allowed for draining connections after SIGTERM |
| `RECORDER_RT_PRIORITY` | `off` | `off` or integer 1 to 49 | Parsed only. Planned: SCHED_FIFO priority of the recorder thread |
| `API_TOKEN` | not set | text | Parsed only. **Never logged** (printed as `<redacted>`). Authentication method `TODO_` |
| `WIDGET_FRAME_ANCESTORS` | `'self'` | text (not validated yet) | Parsed only. Planned: CSP `frame-ancestors` |

### Proposed WebRTC settings (not implemented)

`PREVIEW_PUBLISH_URL`, `PREVIEW_PATH_PREFIX`, `PREVIEW_WHEP_URL`, `MEDIAMTX_API_URL`,
`MEDIAMTX_RTSP_PORT`, `MEDIAMTX_WHEP_PORT`, `MEDIAMTX_ICE_UDP_PORT`, `MEDIAMTX_BIN` are a
proposal in specification section 8.1. They are **not** in the settings table and not
accepted by the code: a JSON file that contains them is rejected as unknown. Default
ports are `TODO_` and must differ from those of aPlay and the mixer. The path prefix
`stack/audio-recorder` is a proposal.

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
| `/readyz` | 503 until ready, then 200. Today ready is set right after the port is bound |
| `/metrics` | Prometheus text, prefix `mxl_recorder_` |

Metrics today: `mxl_recorder_build_info` (label `version`) and `mxl_recorder_mode`
(label `mode` with the values `edit` and `show`; 1 marks the active mode). There is no API
yet to change the mode. Metrics for the ring recording, writer thread, buffer and free
space are `TODO_` (names not decided). The planned `mxl_recorder_realtime` appears in the
contract (V12) but does not exist yet.

## Container defaults

The image runs as uid and gid 1000, creates `/config` and `/data/library`, exposes 8090
(placeholder) and starts `arec` as entry point. The example manifests in `deploy/` use
placeholders (see the `TODO_` markers there), a registry address in `192.0.2.0/24` and
take `API_TOKEN` from a secret, never inline.
