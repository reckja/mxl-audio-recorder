# First test on the platform

A short procedure for the first run of aRec next to the MXL platform. It covers what exists
in v0.1: NMOS receivers, recording to mono WAV files and the web UI on the web port. Values
the repository does not know are marked `TODO_`. Examples use only `192.0.2.0/24` and
`example.com`.

## Before you start

- An MXL domain with at least one flow (an audio sender on the platform), on the host that
  runs the container.
- `libmxl.so.1` at the platform pin (`218ddaa0a08c12ffe75fc475ae65aa3d9eef16d7`). The image
  does **not** contain libmxl; mount it and point `MXL_LIB_PATH` at its directory (`TODO_`:
  where the platform keeps it).
- An NMOS registry and an NMOS controller that can make IS-05 connections. The registration
  port is `TODO_`.
- Space for the recordings. Rough size: 64 channels at 48 kHz, 32-bit float, need about
  12 MB/s.

## 1. Pull the image

Images are built by the `container` workflow (`.github/workflows/container.yaml`):

| Trigger | Tags |
|---|---|
| every push to `main` | `git-<sha7>` (first seven characters of the commit) and `nightly-dev` |
| a release tag `vX.Y.Z` (needs owner approval) | `X.Y.Z`, `X.Y`, `X` |

For a test take a `git-<sha7>` tag: it names one exact commit, `nightly-dev` moves.

```sh
docker pull ghcr.io/reckja/mxl-audio-recorder:git-abc1234   # replace with the real sha7
```

`docker inspect` shows the commit in the label `org.opencontainers.image.revision`. If the
pull is refused, the package is private: log in to `ghcr.io` first.

## 2. Start it

Use [`deploy/compose.example.yaml`](../deploy/compose.example.yaml) (or
[`deploy/k8s/deployment.yaml`](../deploy/k8s/deployment.yaml)) as a base and replace the
placeholders:

| What | Setting |
|---|---|
| Ports | `WEB_PORT` 8210 (UI and API), `NMOS_PORT` 3362 (the defaults) |
| MXL domain | mount it at `MXL_DOMAIN_SCAN_PATH` (default `/Volumes/mxl`); directories below it with a `domain_def.json` are offered as domains |
| libmxl | `MXL_LIB_PATH` |
| Registry | `NMOS_REGISTRY_ADDRESS`, `NMOS_REGISTRY_PORT`; `NMOS_HOST_ADDRESS` must be reachable from registry and controller |
| Volumes | `STATE_DIR` (default `/config`: inputs, connections), `LIBRARY_DIR` (default `/data/library`: recordings); both writable for uid 1000 |
| Real-time | `RECORDER_RT_PRIORITY` 1 to 49 plus the capability `SYS_NICE`; optional for a first test |

The image sets `WEB_ROOT=/app/web` (the built UI). Without libmxl the service still starts,
but `/readyz` stays 503 and nothing connects.

Check that it runs:

```sh
curl -s http://192.0.2.20:8210/readyz      # "ready", or "not ready: <reason>"
curl -s http://192.0.2.20:8210/api/v1/version
curl -s http://192.0.2.20:8210/metrics | grep mxl_recorder_engine_available
```

`mxl_recorder_engine_available 1` means libmxl is loaded. With `RECORDER_RT_PRIORITY` set,
`mxl_recorder_realtime 1` means the priority took effect; 0 means it did not (warning in
the log).

## 3. Open the UI

Open `http://192.0.2.20:8210/` (the host that runs the container). The page comes from the
same port as the API. Set `API_TOKEN` (see below): without it anybody who reaches the port can
record and delete, so keep the test network closed. With a token the UI asks for it once.

## 4. Create an input

Create an input (a track) in the UI. Every input becomes one NMOS receiver, labelled
`<NMOS_LABEL> Eingang N`, and is registered at the registry. Arm the input. Via the API
the same is:

```sh
curl -s -X POST  http://192.0.2.20:8210/api/v1/inputs
curl -s -X PATCH http://192.0.2.20:8210/api/v1/inputs/in-1 -d '{"name":"Test","armed":true}'
```

## 5. Connect in the NMOS controller

In the NMOS controller select a sender of the platform and connect it to the receiver of
the input (IS-05 with the MXL transport). The UI shows the input as connected, with a level
meter. The format follows the flow (mono to 7.1.4, or `n<N>` for other widths). Connections
are saved in `STATE_DIR/connections.json` and restored after a restart.

If nothing connects: read `/readyz`, the container log and `GET /api/v1/inputs`
(`connection.state`: `disconnected`, `pending`, `connected`, `no_signal`).

## 6. Record

Press record (or `POST /api/v1/transport/record`), wait a while, stop. Recording needs at
least one armed and connected input. Stopping closes the files; so does SIGTERM
(`docker stop`).

## 7. Check the files

```sh
ls -l /data/library/*/        # in the container; on the host: your LIBRARY_DIR volume
cat /data/library/<take-id>/take.json
```

Expect one directory per take with `take.json` and one mono WAV per channel (32-bit float,
48 kHz). Open a WAV in any editor, compare the length with the time you recorded and
listen for dropouts. Then check the counters of the take in `take.json` and in
`GET /api/v1/inputs`: `live.gapEvents`, `live.gapFrames`, `live.overrunFrames`,
`live.readErrors`, `live.writeErrors`. They should stay 0. Prometheus has the same as
`mxl_recorder_gap_events_total`, `_gap_frames_total`, `_overrun_frames_total`,
`_errors_total` and `mxl_recorder_write_buffer_fill`.

## Known limits of v0.1

- **Authentication is optional.** Without `API_TOKEN` the API is open (the start logs a
  warning). For the test set a token (16 to 128 characters, see
  [api.md](api.md#authentication)) and send it as `Authorization: Bearer`; `/livez`, `/readyz`
  and `/metrics` stay open, and there is no TLS, so the token is readable on the network.
- **Not measured or not verified on the platform:** listening over WebRTC with a real browser
  and MediaMTX (latency, audio), real-time priority in the container, throughput with 64
  channels on real disks, exports over 4 GiB, the load of an export on a running recording.
- **Not built:** normalising in the export, marker CSV, project import with audio ZIP,
  playback from the library to MXL/NMOS (the player), time bases other than recording time in
  the UI, take dialog (name, note, colour), TLS (use a reverse proxy).
- The API and the metric names beyond `mxl_recorder_build_info` and `mxl_recorder_mode` are
  a draft.
- The UI delivered in the image is the prototype bound to the API in live mode; parts that the backend
  does not provide yet may be missing or simulated (see [roadmap.md](roadmap.md)).
- The image has no libmxl; the capability for the real-time priority is not verified for a
  non-root user (`TODO_`).

## What to report back

Please send:

1. Image tag and commit (`org.opencontainers.image.revision`), start method, host OS and
   kernel, CPU.
2. Whether `/readyz` became ready and after how long; the log of the start if not.
3. What you connected (number of senders and channels, formats, sample rate) and whether
   the connection worked in the controller and in the UI.
4. Recording length, number of takes and channels, the size of the files, and whether the
   length and content match.
5. The counters above (gaps, overruns, errors) and `mxl_recorder_write_buffer_fill` at its
   highest, with and without `RECORDER_RT_PRIORITY`.
6. Behaviour at restart (`docker restart`): inputs and connections back? Stop during a
   take: are the files complete?
7. Anything in the UI that did not match the API or the documentation.
