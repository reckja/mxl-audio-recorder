# Roadmap and status

## Honest status

- **Backend: scaffold plus engine core.** Milestone 0: workspace, configuration,
  `/livez`, `/readyz`, `/metrics`, graceful shutdown (exit 143), bind failure (exit 75),
  invalid configuration (exit 78), Dockerfile, CI, example manifests. Milestone 1 adds the
  recording engine as a library module (`arec-core::engine`): reading MXL flows, one mono
  WAV per channel, takes, meters, status. It is tested with a fake flow and, locally, with
  real libmxl. It is **not wired** into the binary yet: no engine is created in `main`,
  there is no HTTP or WebSocket interface and no metrics for it (milestone 3). There is
  no NMOS or WebRTC code.
- **UI: prototype with simulated data.** It shows and lets you try the specified
  operation in the browser. Tracks, levels, takes, monitoring, CPU and RAM, export and
  project files are simulated. It is not evidence that the backend behaves this way.
- **Platform contract V1-V14:** 0 fulfilled, 14 gaps (V1, V2, V6, V7, V8 and V12 partly
- **Backend: scaffold plus half of milestone 2.** Milestone 0 is done: workspace, configuration,
  `/livez`, `/readyz`, `/metrics`, graceful shutdown (exit 143), bind failure (exit 75),
  invalid configuration (exit 78), Dockerfile, CI, example manifests. Milestone 2 has its
  receiver half (branch `m2-nmos-inputs`): input slots as NMOS receivers, IS-04 and IS-05 with
  the MXL transport, registration, persistence, readiness and shutdown. There is no audio,
  MXL media or WebRTC code, and no NMOS sender.
- **UI: prototype with simulated data.** It shows and lets you try the specified
  operation in the browser. Tracks, levels, takes, monitoring, CPU and RAM, export and
  project files are simulated. It is not evidence that the backend behaves this way.
- **Platform contract V1-V14:** 1 fulfilled (V4), 13 gaps (V1, V3, V5, V6, V7, V8, V9 and V12 partly
  touched). "Fulfilled" requires code **and** a test covering the whole rule.

The milestone numbers are those of
[IMPLEMENTATION_PLAN.md](../IMPLEMENTATION_PLAN.md) (German) and are referenced by the
[specification](../SPECIFICATION.md).

## Milestones

| # | Milestone | Content | Status |
|---|---|---|---|
| 0 | Scaffold | Workspace, config, `/livez`, `/readyz`, `/metrics`, SIGTERM, Docker, CI | In progress (current state) |
| 1 | Engine core | Read MXL, recorder and writer thread, one mono file per channel, clock as sample index | Library module done and tested; not wired into `arec` (milestone 3) |
| 2 | NMOS | Receiver (input slot without fixed channel count, format from the connection) and sender per track, health, metrics and shutdown complete | Open |
| 1 | Engine core | Read MXL, recorder and writer thread, one mono file per channel, clock as sample index | Open |
| 2 | NMOS | Receiver (input slot without fixed channel count, format from the connection) and sender per track, health, metrics and shutdown complete | In progress: receiver half done, sender, engine connection and metrics open |
| 3 | API and WebSocket | Transport, meters, live peaks | Open |
| 4 | Web UI | Connect the prototype in `web/` to the backend | Open |
| 5 | Takes | Take dialog with name suggestion, take automation, library, markers, clip status good/bad, take back from library to timeline, side panel | Open |
| 6 | Tracks and formats | Create group and track, colours, formats (3.0, 4.0 quadro, 4.0 ambisonics, 7.1, 7.1.4), CSV names with format column, resizable track list, group bar | Open |
| 7 | Cut and selection | Non-destructive editing, selection model, levels group/block/channel, moving to other tracks, cut cursor in edit mode, range with gain and fade handles, loop | Open |
| 8 | Undo and shortcuts | Undo and redo (editing only), freely assignable shortcuts with learn mode | Open |
| 9 | Timeline and timecode | LTC receiver | Open |
| 10 | WebRTC | Monitoring (Opus, MediaMTX, WHEP), monitor mix per session, downmix from 3.0 (BS.775) with preset format and `/downmix` API, soft limiter, display delay | Open |
| 11 | Export and project | BWF and RF64 multichannel, project as JSON plus audio ZIP, export dialog, export during recording (edit mode, throttled), ambisonics name in iXML | Open |
| 12 | Ring recording | Segments, time and storage limit, protection of good takes, display | Open |
| 13 | Modes | Edit and show mode with locks; pass-through per track operable in show mode | Open |
| 14 | Learn | Learn for any function, list, double assignment, JSON export and import, Web MIDI | Open |
| 15 | Interface and manual | Language, light/dark/system, markdown manual (bilingual, new window), readable shortcut dialog, ring recording dialog | Open |
| 16 | Displays | CPU and RAM (process, system), write buffer fill, pass-through, display delay | Open |
| 17 | Acceptance | Check V1-V14, then v1.0.0 | Open |

Planned order: learn, interface and displays (14 to 16) build on web UI and API (3, 4).
Takes and track management (5, 6) need only engine and API. Cut (7) needs the track and
clip models of 5 and 6. Undo (8) builds on the editing commands of 7. Export and project
(11) need the finished models. Ring recording (12) needs takes, writer and free-space
metrics. The modes (13) lock the functions of 5 to 12 last.

The per-channel delay compensation (specification 3.5) is a proposal and has no milestone.

## Platform contract V1-V14 (short)

Status from the implementation plan (milestone 0 and the receiver half of milestone 2).

| ID | Topic | What exists |
|---|---|---|
| V1 | Configuration | Precedence, empty values, unknown file keys, exit 78, token redaction (all tested). Missing: "effect" column, use of `STATE_DIR` and `LIBRARY_DIR` |
| V2 | MXL domains and flows | Settings parsed only |
| V3 | NMOS identity | Receivers: IDs from `NMOS_SEED`, stable slot keys, label and tags (tested). Missing: senders |
| V4 | Registry without DNS-SD | Fulfilled: registry and query settings, query defaults, registration against a mock registry (tested) |
| V5 | IP addresses only | `NMOS_HOST_ADDRESS` checked (IPv4 literal, exit 78), announced address tested. Default address (first non-loopback IPv4) not tested here |
| V6 | Ports | `WEB_PORT`, `NMOS_PORT` served, port validation, bind failure exit 75 for both. Missing: NMOS WebSocket on +1 (not in `mxl-nmos`), listening ports |
| V7 | Health and metrics | Routes, `build_info`, `mode`. `/readyz` waits for the registry (no flows yet); writer, buffer, memory and error metrics missing |
| V8 | Clean shutdown | SIGTERM, drain with timeout, exit 143, NMOS deregistration (Node last). Recording, MXL and MediaMTX parts do not exist |
| V9 | IS-05 | Receiver side (staged PATCH, `master_enable`, refusals, Query API for names). Missing: senders |
| V10 | Export and import | Nothing in the backend |
| V11 | State and media separate | Directories as settings and volumes only |
| V12 | Real-time and resources | Non-root image, priority setting parsed. No priority applied, no audio thread |
| V13 | Widgets | Setting read only |
| V14 | Acceptance and v1.0.0 | Table exists. Acceptance is milestone 17 |

## Open points (specification section 15)

Technical, still `TODO_`:

- Ports (`WEB_PORT` 8210, `NMOS_PORT` 3362, MediaMTX 8974/8619/8219): decision by Jan, 31 Dec 2026; check against the real port overview of the stack once available.
- Raw recording format; undo depth and persistence; timecode sources and frame rate.
- WebRTC: defaults of the URL settings, ICE port and TURN, shared crate with aPlay.
- Location of the JSON configuration file (today only `--config <path>`).
- Endpoints for the ZIP package and project export; CSV format (encoding, separator).
- Metrics for ring recording, writer thread, buffer and free space (V7); names of the CPU,
  RAM and write buffer display (8.3).
- Channel order of 5.1.4 and 7.1.4 (2.1); iXML field names for ambisonics.
- Input slots without a fixed track width (3.6): upper limit of the slot count, adding and removing receivers at
  runtime in IS-04, receiver label scheme (breaking change), IS-04 caps, AMX reporting in NMOS (check in the AMX implementation and
  adopt), channel names, forbidden activation, over 64 channels.
- Downmix: preset JSON structure and path prefix of `/downmix`, ambisonics downmix, 4.0
  quadro in the preset.
- Overwrite: behaviour with several affected clips (3.3).
- Pass-through: added latency and switching during recording (3.4).
- Protection of good takes with mixed clip status (5.1).
- Learn: where assignments are stored, comparison with aPlay, use in show mode (6.7).
- Export: throttling (9.2), file names for duplicate marker names (9.1).
- Manual: where the files live (13.1).

Proposals, not decided:

- Channel delay concept (3.5), separate from the decided display delay.
- Default 100 ms for the display delay and its automatic measurement.
- Ring recording per group instead of for the whole recording.
- Shuttle Pro through key mapping or WebHID.
- Power sum for several selected single channels in monitoring.
- Two listening sources, live and file.

Further `TODO_` items found in the specification and code:

- Show mode: full list of locks (section 10).
- Container format and metadata (`bext`, `iXML`) of exports (section 9).
- Transport details: play, stop, locate, loop (section 4).
- REST API and WebSocket, authentication method for `API_TOKEN` (section 12).
- Wording of the "monitoring not ready" message (8.1).
- Writer thread priority (not specified).
- Declare Playwright in `web/package.json` and make the test scripts portable.

## Contributing to the roadmap

Change the specification first, then the plan, then the code (see
[development.md](development.md)).
