# REST API and WebSocket (draft, milestone 3)

Source: sections 12.2 and 12.3 of the [specification](../SPECIFICATION.md) (German,
normative). This page is a short summary. **Everything here is a draft**: names and shapes are
a proposal until Jan confirms them. Authentication is optional, see
[Authentication](#authentication): **without `API_TOKEN` the API is open**; do not expose the
web port to untrusted networks, and use TLS (reverse proxy) when a token is set.

- Base path `/api/v1`, JSON (UTF-8), field names in camelCase as in the UI prototype in `web/`.
- The UI's *track* is an **input slot**: `id` is the slot key `in-<n>` (never reused).
- Errors: `{"error":{"code":"...","message":"..."}}`. Codes: 400 `invalid_request`, 404
  `not_found`, 409 `show_mode`, `armed`, `recording`, `already_recording`, `not_recording`,
  `nothing_armed`, `take_exists`, `take_running`, `monitor_limit`, 400 also `unsupported_format`,
  503 `engine_unavailable`, `shutting_down`, 500 `internal`. The project adds 409 `target_busy`, `drop_refused`,
  `clip_recording`, `take_missing`, `take_incomplete`, `tracks_missing`, `group_not_empty`, `audio_unavailable`.
  Read `code`, not `message`.

## Authentication

Proposal, specification 14.1. Set `API_TOKEN` (16 to 128 characters of `A-Z a-z 0-9 - . _ ~`,
for example `openssl rand -hex 16`) and every request under `/api/v1/` needs it, including
unknown paths and the WebSocket:

```sh
curl -H "Authorization: Bearer $API_TOKEN" http://192.0.2.10:8210/api/v1/state
```

- Missing or wrong token: **401**, header `WWW-Authenticate: Bearer`, body
  `{"error":{"code":"unauthorized","message":"..."}}` (same answer for both cases).
- Browser WebSocket: the constructor cannot set headers, so the token goes in the
  sub-protocol list. The server selects `arec.v1` and never sends the token back:
  `new WebSocket(url, ["arec.v1", "arec.token." + token])`. A token in the URL (`?token=`)
  is **not** supported on purpose (URLs end up in proxy logs, history and referrers).
  Clients that can set headers use `Authorization: Bearer` for the WebSocket too. If the
  header is present it wins; an invalid one is not rescued by the protocol.
- How the web UI should use it (UI work comes separately): ask the user for the token on the
  first 401, send it as `Authorization: Bearer` with `fetch` and as the sub-protocol for
  the WebSocket, keep it in memory or `sessionStorage` (never in the URL), ask again on
  the next 401.
- Not protected: `/livez`, `/readyz` (probes cannot send headers), `/metrics` (scrapers; no
  secrets in it, restrict it in the network if needed), `GET /` and the UI files (the UI
  must load to ask for the token).
- The token is compared in constant time and never logged. Without `API_TOKEN` the API is open
  and the start logs a warning.

## Endpoints

| Request | Effect |
|---|---|
| `GET /api/v1/version` | `{name, version, apiVersion}` |
| `GET /api/v1/health` | readiness in detail (same conditions as `/readyz`) |
| `GET /api/v1/state` | the whole state: mode, engine, recording, inputs, status |
| `GET /api/v1/inputs`, `GET /api/v1/inputs/{id}` | inputs |
| `POST /api/v1/inputs` | create an input (201); its NMOS receiver is registered |
| `PATCH /api/v1/inputs/{id}` | `{name?, armed?, thru?}`; a text name sets `nameUser`, `null` releases it; `thru` is the pass-through switch (default `true`, also usable in show mode and while recording) |
| `DELETE /api/v1/inputs/{id}` | remove input and receiver (204); 409 in show mode, while armed or recording |
| `POST /api/v1/inputs/arm` | `{armed: true\|false}`, "arm all"; answers `{changed, unconnected}`; 409 while recording |
| `GET /api/v1/mode`, `PUT /api/v1/mode` | `edit` or `show` (not persistent, starts as `edit`) |
| `GET /api/v1/transport` | `{recording}` |
| `POST /api/v1/transport/record` | `{name?, id?}` starts a take (201); 409 `nothing_armed` unless an armed input is connected |
| `POST /api/v1/transport/stop` | stops the take, answers `{take}` |
| `GET /api/v1/takes`, `GET /api/v1/takes/{id}` | takes from `LIBRARY_DIR/<id>/take.json` |
| `DELETE /api/v1/takes/{id}` | delete a take for good (204) |
| `PATCH /api/v1/takes/{id}` | `{good}`: take status "good" (proposal); protects ring segments |
| `GET /api/v1/ring`, `PUT /api/v1/ring` | ring recording: `{config, status}`; `PUT` takes any of `{on, by: "time"\|"size", minutes, gb, protect}`, 409 while recording and in show mode (proposal) |
| `GET /api/v1/monitor` | monitoring status: `{available, mediamtx{builtin, running, restarts, lastExit}, whep, maxSessions, sessions[]}` |
| `PUT /api/v1/monitor/{session}` | start or change the listening of a browser session: `{select:[{input, channel?}]}` (channel 1-based, none = the whole block); an empty list ends it. Answers `{session, path, whepUrl, state, error, keepaliveSeconds, selection[], downmix}` |
| `GET /api/v1/monitor/{session}` | the same, 404 without a session |
| `POST /api/v1/monitor/{session}/keepalive` | keeps it alive (204); without keepalive it stops after 15 s |
| `DELETE /api/v1/monitor/{session}` | stops it (204) |
| `POST /api/v1/whep/{path}` | WHEP offer (`application/sdp`) passed on to MediaMTX; 404 until the stream exists, 503 without MediaMTX |
| `GET /api/v1/downmix`, `PUT`, `DELETE` | downmix preset (BS.775 by default, format of the MXL Audio Mixer); `DELETE` resets |
| `GET /api/v1/downmix/reference` | the BS.775 reference in the preset format |
| `GET /api/v1/ws` | WebSocket |

An input:

```json
{"id":"in-1","number":1,"nmosId":"<uuid>","label":"aRec Eingang 1","name":"Stage Mics",
 "nameUser":false,"format":"stereo","channels":2,"armed":false,"armedUnconnected":false,
 "thru":true,"thruLive":{"active":false,"domainId":null,"flowId":null,"frames":0,"errors":0,"lastError":null},
 "connection":{"state":"connected","domainId":"<uuid>","flowId":"<uuid>","senderId":"<uuid>"},
 "level":{"peakDb":-12.3,"rmsDb":-20.1},
 "live":{"gapEvents":0,"gapFrames":0,"overrunFrames":0,"readErrors":0,"writeErrors":0,
         "recordedFrames":0,"bufferFill":0.0,"lastError":null}}
```

`connection.state` is `disconnected`, `pending` (the flow does not exist yet), `connected` or
`no_signal` (the flow is open, the last block could not be read). Proposed colours for the UI:
grey, orange, green, orange; red when `armedUnconnected` or `live.lastError` is set. `format`
is one of `mono`, `stereo`, `3.0`, `4.0`, `5.1`, `7.1`, `5.1.4`, `7.1.4`, `n<N>` (the ids of
the prototype); it is `null` without a connection.

## Export (backend only)

Renders the project to audio files as a **job**. **Draft**, see SPECIFICATION.md 9.3 and 9.4 (German,
normative). Edit mode only for creating a job (409 `show_mode`); reading, cancelling, deleting and
downloading work in show mode too.

| Request | Effect |
|---|---|
| `POST /api/v1/exports` | `{range, tracks? \| groupId?, bitDepth?, dither?, split?, container?, markers?, includeBad?, applyMuteSolo?, includeRunning?}`; 201 with the job. `range` is `{kind:"all"}`, `{kind:"free"\|"selection", a, b}` (frames), `{kind:"markers", from, to}` (marker ids) or `{kind:"sections", markers?}` |
| `GET /api/v1/exports`, `GET /api/v1/exports/{id}` | the jobs (`state`: `queued`, `running`, `done`, `failed`, `cancelled`; `progress`, `files[]`, `skipped[]`, `error`) |
| `POST /api/v1/exports/{id}/cancel` | cancel a queued or running job (409 `export_finished` when it has ended) |
| `DELETE /api/v1/exports/{id}` | delete the job and its files (204) |
| `GET /api/v1/exports/{id}/files/{name}` | one result file (`audio/wav`), only when the job is `done` (409 `export_not_done`) |
| `GET /api/v1/exports/{id}/download` | all result files as a ZIP (stored, ZIP64 when needed), streamed |

One job runs at a time in a worker thread with the lowest priority; at most 4 more wait (409
`export_queue_full`). Output: one WAV/BWF file per track and section (or one mono file per channel with
`split:"channel"`), 16 or 24 bit with TPDF dither, or 32 bit float; RF64 above 4 GiB minus 64 KiB. While a
recording runs the export writes at most 16 MiB/s and pauses at a write-buffer fill of 0.5 (proposal,
values `TODO_`). The WebSocket sends `{"type":"export","event":"state"|"progress","job":{...}}`.

## Project (editing, backend only)

The non-destructive edit state: groups, tracks, clips, markers, range envelopes and take
properties, with undo and redo. **Draft**, see SPECIFICATION.md 12.7 (German, normative). The audio
of the takes is never changed. Times are **frames** (48 kHz samples) on the platform clock, not
seconds; channel indexes are 0-based.

| Request | Effect |
|---|---|
| `GET /api/v1/project` | the project (`groups, tracks, takes, clips, markers, envs`) plus `revision`, `canUndo`, `canRedo`; while recording also one virtual clip per recording slot (`live: true`, growing `dur`) |
| `PUT /api/v1/project` | replace it (import); edit mode, not while recording; clears undo |
| `POST /api/v1/project/undo`, `.../redo` | one step back or forward (200, `changed: false` when there is none) |
| `POST /api/v1/project/groups`, `PATCH`/`DELETE .../groups/{id}` | groups (delete only when empty) |
| `PATCH /api/v1/project/tracks/{id}` | `{groupId?, index?, color?, height?}` or `{mute?, solo?, expanded?, folded?}` (no undo) |
| `POST /api/v1/project/clips/{split,delete,duplicate,move,drop,trim,patch,paste}` | clip commands; `clipIds` plus `level` (`group`, `block`, `channel`) |
| `GET`/`PATCH /api/v1/project/clips/{id}`, `POST .../clips/{id}/sync` | one clip (with `sources[]`), change it, make it synchronous |
| `POST /api/v1/project/range` | `{op: mute\|delete\|cut\|copy\|duplicate\|normalize, a, b, trackIds?}` |
| `PUT /api/v1/project/envs`, `DELETE .../envs/{id}` | gain and fades over a range |
| `POST /api/v1/project/markers`, `PATCH`/`DELETE .../markers/{id}` | markers |
| `PATCH /api/v1/project/takes/{id}` | `{name?, note?, bad?, color?}`; `bad` sets all clips of the take |
| `POST /api/v1/project/takes/{id}/insert`, `.../remove` | put a library take on the timeline, take it off again |
| `GET /api/v1/takes/{id}/peaks?slot=&channel=&columns=&from=&to=` | min and max per column from the WAV files (`channel` 1-based) |

Every change answers `{revision, canUndo, canRedo, changed, created[], delta}`; the WebSocket sends
`{"type":"project","event":"changed|undo|redo|system|replaced","revision":N,"delta":{...}}`. A client that
misses a revision reloads `GET /project`. Commands with the same `coalesce` text within a second are one
undo step (dragging). Show mode refuses editing (409 `show_mode`); setting and renaming markers, mute,
solo and folding stay. A recording puts its clips on the timeline when it stops (no undo step); clips
it overwrites are cut out as one undo step. The project is saved in `STATE_DIR/project.json` (autosave).

## Monitoring (milestone 10, backend only)

Listening is a path of its own (SPECIFICATION.md 8.1 and 8.1.2): a thread per browser session
mixes the chosen channels from the engine's rings, encodes Opus (stereo, 10 ms, 128 kbit/s)
and publishes it over RTSP to MediaMTX; the browser plays it over WHEP.

1. `PUT /api/v1/monitor/s1` with `{"select":[{"input":"in-1"},{"input":"in-2","channel":3}]}`.
   A whole block from three channels (3.0, 4.0 Quadro, 5.1, 7.1, 5.1.4, 7.1.4) is downmixed
   to stereo after ITU-R BS.775 (centre and surrounds -3 dB, heights -6 dB, LFE left out), mono
   and stereo stay as they are, single channels add up as a mono power sum on both ears, a soft
   limiter acts on the listening branch only. Recording, meters and files are untouched.
2. The browser posts its WebRTC offer to the `whepUrl` of the answer (relative to the web
   port). 404 means the stream is not there yet (retry), 503 that MediaMTX is not reachable.
3. `POST .../keepalive` at least every 15 s; `DELETE` ends it.

Not done yet: groups (the client expands them into tracks), listening to recorded files,
Ambisonics downmix, trickle ICE / the WHEP session resource, authentication.

## WebSocket

The server sends JSON objects with a `type`; clients send nothing that is acted on. With
`API_TOKEN` set the handshake needs the token (see Authentication), otherwise it is refused with 401.

| `type` | Content |
|---|---|
| `state` | **first message**: the same as `GET /api/v1/state` |
| `input` | `{event, id, input}`; `event` is `created`, `removed`, `connected`, `pending`, `disconnected`, `renamed`, `armed`, `thru` or `state` (`connected` and `no_signal` switch); `input` is the whole object, `null` for `removed` |
| `recording` | `{recording, take}`: start (`take` null) and stop (`recording` null, `take` set) |
| `project` | `{event, revision, canUndo, canRedo, delta?}`: a change of the project (see Project) |
| `mode` | `{mode}` |
| `ring` | `{event, ring}`: `event` is `config` or `segment`; `ring` as `GET /api/v1/ring` (proposal) |
| `meters` | about 20 Hz: `{inputs:{"in-1":{peakDb:[..],rmsDb:[..]}}}`, dBFS per channel, floor -120 |
| `status` | about 1 Hz: `{status, inputs:{"in-1":{live, thruLive}}, ring}` with gap counters, write buffer fill, free bytes, pass-through output and ring window |

A client that cannot keep up is closed (code 1013) and takes the state again when it
reconnects; the shutdown closes sockets with code 1001.

## Try it

```sh
curl -s -X POST http://192.0.2.10:8210/api/v1/inputs
curl -s -X PATCH http://192.0.2.10:8210/api/v1/inputs/in-1 -d '{"name":"Stage","armed":true}'
curl -s -X POST http://192.0.2.10:8210/api/v1/transport/record -d '{"name":"Soundcheck"}'
curl -s -X POST http://192.0.2.10:8210/api/v1/transport/stop
```

(`192.0.2.10` is a documentation address.) Connecting an input to an MXL flow is done over
NMOS (IS-05) on `NMOS_PORT`, not over this API.

## Web UI (live mode)

The web UI in `web/` uses this API when it is served from the same origin (it probes
`GET /api/v1/version`; a JSON answer with `apiVersion` is required, a 401 `unauthorized` also counts as a
backend). It reads `state`, then follows the WebSocket, and calls `POST/PATCH/DELETE /inputs`
(including `thru`), `POST /inputs/arm`, `PUT /mode`, `POST /transport/record|stop`, `GET /takes`,
`PATCH /takes/{id}` (good), `DELETE /takes/{id}`, the project API (`GET /project` and all `/project/...` commands: clips, range, envelopes, markers, groups, tracks, takes, undo/redo, `GET /takes/{id}/peaks`), the export jobs (`/exports`, cancel, delete, download), `GET/PUT /ring` and the monitor session
(`PUT|DELETE /monitor/{session}`, `POST .../keepalive`, `POST /whep/{path}`). With `API_TOKEN` set it asks
for the token once (password field), keeps it in `sessionStorage` only and sends it as `Bearer` and as the
WebSocket sub-protocol. Recording time is taken from `live.recordedFrames` (48 kHz), the meters show
`peakDb`, `writeBufferFill` is read as a fraction 0 to 1. Editing is connected (time is converted between
frames and seconds in `web/src/backend/project.ts`); playback, loop, CSV and project file import stay greyed out
("follows in a later version"). See SPECIFICATION.md 13.2.

## Ring recording and pass-through (proposals)

- **Ring recording** (SPECIFICATION.md 3.1): with `on` set, a take started afterwards is a ring
  take. It is written in segments (`min(10 min, max(5 s, limit/3))`); when a new segment opens,
  the oldest whole segments of all ring takes are deleted until the window plus the new segment
  fits the limit (`by: "time"`: `minutes`; `by: "size"`: `gb`, 1 GB = 10^9 bytes). With `protect`,
  segments of takes with `good: true` are kept (set it with `PATCH /takes/{id}`). Non-ring takes
  are never touched. Segment boundaries are sample-exact: the next part starts at the next sample.
  A ring take a crash left open is completed at the next start (`recovered: true`).
- **Pass-through** (3.4): an armed, connected input with `thru` on is written to an MXL flow in the
  own output domain (`MXL_OUTPUT_DOMAIN_DIR`), same sample indexes. There is **no NMOS sender for
  it yet** (`TODO_`); `thruLive.domainId` and `thruLive.flowId` name the flow.
