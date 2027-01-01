# mxl-audio-recorder

A multitrack recorder and player for [MXL](https://github.com/dmf-mxl/mxl) audio flows
(working title **aRec**). It records up to 64 channels from MXL flows, plays them back
sample-accurately onto MXL flows, and offers non-destructive, DAW-style editing in the
browser.

- **One NMOS receiver per track** feeds the recording, **one NMOS sender per track**
  carries the playback. An extra receiver takes an external timecode.
- **Made for live use.** An edit mode for preparing and cutting, and a show mode that
  locks everything that could endanger a recording.
- **Sister project of the MXL audio player** and built for the same platform: same
  contract, same listening path, same look.

## Status

Early work in progress.

- The user interface is a **prototype** in [`web/`](web/). It simulates operation in the
  browser with made-up data (no audio, no backend).
- The backend is just being built up (milestone 0: configuration, `/livez`, `/readyz`,
  `/metrics`, graceful shutdown, container build; milestone 2, receiver half: NMOS input
  slots with IS-04/IS-05 and registration). There is no audio or MXL media code yet.
- [SPECIFICATION.md](SPECIFICATION.md) is normative (German). The plan and its milestones
  are in [IMPLEMENTATION_PLAN.md](IMPLEMENTATION_PLAN.md).

## Concepts

| Term | Meaning |
|---|---|
| **Group** | An ordering group of tracks, for example *Audience*, *Playback*, *Drums*. |
| **Track** | A mono channel or a multichannel block. |
| **Channel** | One channel of an unfolded block. |

Editing works on three levels: group, block and channel.

Track formats: mono, stereo, 3.0, 4.0 (quadro), 4.0 (first-order ambisonics, AmbiX),
5.1, 7.1, 5.1.4 and 7.1.4. Internally every channel is its own mono file; export writes
BWF/RF64 multichannel WAV or single tracks.

## Features (as specified)

Taken from [SPECIFICATION.md](SPECIFICATION.md); see there for details and open points.

**Recording**
- Up to 64 channels (float32, 48 kHz), per-track record arm, "arm all", level meters
  before and during recording, overwrite at the cursor.
- Ring recording limited by time or storage, with protection for good takes.
- Pass-through of an armed track's input to its sender.
- NMOS inputs without a fixed width: create a track, route any sender onto it, and the format,
  channel count and name follow the connection. A status dot shows whether a stream is routed.

**Takes and library**
- Take dialog after stop (keep, bad take, delete with confirmation, note as a marker).
- Library by recording time, group filter, hiding of bad takes, good/bad per clip.
- Markers, loop, time selection and timecode (LTC first).

**Editing**
- Cut, move, trim, gain in dB, short fades, range editing, undo and redo.
- Explorer-style selection, dragging clips between tracks, editing while recording
  (edit mode only, with a separate edit cursor).
- Freely assignable keys and controls ("learn" mode), project JSON and ZIP, names as CSV.

**Listening and monitoring**
- Listening in the browser over WebRTC (Opus), with a stereo downmix for tracks of 3.0 and above;
  the recording itself is never downmixed.
- Display delay that keeps cursor and meters in step with what you hear.
- CPU and RAM display, including the write buffer of the recording.

**Output**
- Export of a range from marker to marker, also while recording (edit mode only,
  throttled so the recording always has priority).

**Interface**
- Edit mode and show mode, German and English, dark, light and automatic colour scheme,
  built-in manual.

Not a goal: in-ear monitoring over MXL (latency too high), audio effects.

## Screenshots

Screenshots of the UI prototype (simulated data).

![Overview](docs/screenshots/overview.png)

| | |
|---|---|
| ![Take dialog](docs/screenshots/take-dialog.png) | ![Show mode](docs/screenshots/show-mode.png) |
| ![Export](docs/screenshots/export.png) | ![Monitoring](docs/screenshots/monitoring.png) |
| ![Ring recording](docs/screenshots/ring-recording.png) | ![Shortcuts](docs/screenshots/shortcuts.png) |

## Try the prototype

```sh
cd web
npm ci
npm run build
```

The build produces a single self-contained file, `web/dist/index.html`, which opens
directly in a browser. Nothing is sent anywhere. For development use `npm run dev`.

## Build and test

### Backend (Rust)

```sh
cargo build --release
./target/release/arec --version

cargo fmt --all -- --check
cargo clippy --all-targets -- -D warnings
cargo test --all
```

The binary is called `arec`; the crates are `arec` and `arec-core`.

### Container

```sh
docker build -f docker/Dockerfile -t mxl-audio-recorder:local .
docker run --rm mxl-audio-recorder:local --version
```

Images are published to `ghcr.io/reckja/mxl-audio-recorder` by the `container` workflow.
Example manifests are in `deploy/` (placeholders, see the `TODO_` markers there).

## Configuration

All settings come from environment variables, optionally from a JSON file
(`arec --config <file.json>`). Precedence: environment, then file, then default.
The full table with defaults is in section 11 of [SPECIFICATION.md](SPECIFICATION.md).
Final ports and other values that are not decided yet are marked `TODO_` there.

## License

MIT, see [LICENSE](LICENSE). Third-party licenses are listed in
[THIRD_PARTY_NOTICES.md](THIRD_PARTY_NOTICES.md). The UI prototype vendors parts of
[audio-ui](https://github.com/ouestlabs/audio-ui) (MIT).

## Contributing

Rules for contributors and agents are in [AGENTS.md](AGENTS.md): specification first,
tests first, small pull requests, no secrets or real hostnames, permissive licenses only.
