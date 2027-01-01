# Third-party notices

aRec itself is MIT licensed. The following direct dependencies of the Rust workspace are
used (all permissive). Transitive dependencies are listed in `Cargo.lock`.

| Crate | License | Note |
|---|---|---|
| axum | MIT | |
| tokio | MIT | |
| serde_json | MIT OR Apache-2.0 | |
| libc | MIT OR Apache-2.0 | |
| uuid | MIT OR Apache-2.0 | |
| mxl (`mxl-sys` transitively) | Apache-2.0 | Official MXL Rust bindings, git revision `218ddaa0a08c12ffe75fc475ae65aa3d9eef16d7` (platform pin), feature `mxl-not-built`: libmxl itself is not linked, it is loaded at run time |
| tower (tests only) | MIT | |
| hound (tests only) | Apache-2.0 | reads the WAV files back |
| tempfile (tests only) | MIT OR Apache-2.0 | |

Licenses of `mxl` and `mxl-sys` (Apache-2.0) were taken from the crates' manifests in the
pinned revision.

### Code taken from the MXL Audio Mixer (MIT)

Source: https://github.com/LeeO86/mxl-audio-mixer, Copyright (c) 2026 Adrian Hilber (MIT). The
following are adapted, not copied verbatim; each file says so in its header or comments:

- `crates/arec-core/src/engine/libmxl.rs`: loading libmxl at run time, opening a
  continuous-flow reader, reading the `channel_data` slices (from `src/mxlio/mod.rs`,
  `src/engine/dsp.rs`), domain lookup by `domain_def.json` (from `src/mxlio/domain.rs`).
- `crates/arec-core/src/engine/source.rs`: the TAI clock and sample-index arithmetic
  (from `src/timing.rs`).
- `crates/arec-core/src/engine/testing.rs` and `tests/engine_mxl.rs`: the counting test
  allocator (from `src/test_alloc.rs`) and the test flow definition (from
  `src/bin/mxl-mixer-tone.rs`).
aRec itself is MIT licensed. The following direct dependencies are used (all permissive).
Transitive dependencies are listed in `Cargo.lock`.

| Crate | License | Since |
|---|---|---|
| axum | MIT | M0 |
| tokio | MIT | M0 |
| serde_json | MIT OR Apache-2.0 | M0 |
| tower (tests only) | MIT | M0 |
| mxl-nmos (tag v0.1.2, https://github.com/LeeO86/mxl-nmos) | MIT OR Apache-2.0 | M2 |
| serde, futures, uuid, reqwest | MIT OR Apache-2.0 | M2 |
| tracing, tracing-subscriber | MIT | M2 |
| tempfile (tests only) | MIT OR Apache-2.0 | M2 |
| axum features `ws` and `json` (pulls `tokio-tungstenite` MIT, `tungstenite` MIT OR Apache-2.0, `sha1`, `base64`, `data-encoding`) | MIT, MIT OR Apache-2.0 | M3 |
| tokio-tungstenite (tests only, WebSocket client) | MIT | M3 |
| hound, mxl, uuid (tests of the `arec` crate only) | Apache-2.0, Apache-2.0, MIT OR Apache-2.0 | M3 |
| opus 0.4 (Rust bindings, https://github.com/SpaceManiac/opus-rs) | MIT OR Apache-2.0 | M10 |
| opusic-sys 0.7 (builds libopus from bundled source, static) and libopus itself (Xiph.Org, Skype, Octasic, CSIRO, Mozilla, Amazon and others) | BSD-3-Clause | M10 |
| libc (tests of the `arec` crate) | MIT OR Apache-2.0 | M10 |
| tokio feature `process` (MediaMTX child process) | MIT | M10 |
| MediaMTX v1.20.1 (https://github.com/bluenviron/mediamtx, **program**, not linked: started as a child process, binary in the container image only) | MIT | M10 |

Transitive licences seen with `cargo metadata` at M2 (no GPL, no AGPL): MIT, Apache-2.0,
Unicode-3.0, ISC, BSD-3-Clause, Zlib, CDLA-Permissive-2.0, and a few dual or triple licences.
One crate offers `MIT OR Apache-2.0 OR LGPL-2.1-or-later`; aRec uses it under MIT.
`aws-lc-sys` (through the TLS stack of `reqwest` and `mxl-nmos`) carries an ISC/OpenSSL-style
licence mix (`ISC AND (Apache-2.0 OR ISC) AND ...`); it is permissive. `TODO_` run `cargo deny`
with an allow list before the first release.

## Code taken from the MXL Audio Mixer (MIT)

Parts of `crates/arec-core/src/nmos.rs` and `crates/arec-core/src/state.rs` follow
`LeeO86/mxl-audio-mixer` (MIT): the receiver caps (1 to 64 channels), the domain scan
(`src/mxlio/domain.rs`), the activation callback and connection persistence
(`src/nmos.rs`, `src/main.rs`), the atomic state file helpers (`src/state.rs`), and the
output domain creation (`ensure_output_domain` in `crates/arec-core/src/engine/libmxl.rs`,
from `src/mxlio/domain.rs`). The
files name the origin in their header. `mxl-nmos` itself was extracted from the NMOS node of
`LeeO86/strom` (MIT OR Apache-2.0) and keeps both licence files.

TODO_ generate the full transitive license list automatically (for example with
`cargo about` or `cargo deny`) before the first release.

### Code taken over for monitoring (milestone 10)

From aPlay (`reckja/mxl-audio-player`, MIT, Copyright (c) 2026 reckja; same owner), which in turn
adapted parts from the MXL Audio Mixer (MIT, Copyright (c) 2026 Adrian Hilber). Adapted, not copied
verbatim; each file says so in its header:

- `crates/arec-core/src/monitor/rtsp.rs`: the RTSP publisher (OPTIONS, ANNOUNCE, SETUP, RECORD,
  interleaved RTP with Opus). Source `src/preview/rtsp.rs`.
- `crates/arec-core/src/monitor/mediamtx.rs`: the configuration of the built-in MediaMTX and the
  supervised child process with backoff. Source `src/preview/mediamtx.rs`.
- `crates/arec-core/src/monitor/downmix.rs`: the downmix preset format (`Db`, `Matrix`, `Downmix`),
  import of the mixer's settings, BS.775 reference rows. Source `src/downmix.rs`.
- `crates/arec-core/src/monitor/mix.rs`: the soft limiter and the power sum of single channels.
  Source `src/preview/monitor.rs`.
- The Opus settings (48 kHz, stereo, 10 ms, 128 kbit/s) and the WHEP forwarding follow
  `src/preview/mod.rs` and `src/api.rs`.

libopus (BSD-3-Clause) is linked statically; its `COPYING` is installed in the image under
`/usr/share/doc/libopus/COPYING`, the MediaMTX licence under `/usr/share/doc/mediamtx/LICENSE`
(`docker/Dockerfile`). Building needs `cmake` and a C compiler (no system libopus).

Planned but not yet included: the NMOS sender implementation. libmxl itself is not part of this repository (revision pinned in the Dockerfile
label `io.dmf.mxl.revision`). Their licenses will be listed here when they are added. GPL-licensed code must not be added.
Planned but not yet included: MXL (revision pinned in the Dockerfile label
`io.dmf.mxl.revision`). Its licence will be listed here when it is added. GPL-licensed code must not be added.

## Web UI prototype (`web/`)

The UI prototype is a React 19 single-page app built to one `dist/index.html`.
It is display and remote control only; no audio code from the libraries below
runs in the browser.

### audio-ui (ouestlabs)

- Source: https://github.com/ouestlabs/audio-ui (commit f6376bb, 2026-12-29)
- License: MIT, Copyright (c) 2025 Ouest Labs
- Used: Timeline primitives and element (timeline, clips, regions, marks, ruler,
  ticks, scrollbars, track resize), Meter primitive and element, `sortable-drag`,
  and the maia style excerpt for timeline and meter.
- Not used: the Web Audio engine (clip-player, mixer-engine, arrangement-engine),
  the waveform primitive and the headless `lib/models`.
- Vendored under `web/src/vendor/audio-ui/`, each file with a provenance header.
  One file is modified (`timeline.tsx`: fade-curve context menu and the
  `@audio-ui/icons` / context-menu imports removed; noted in its header).
- License text: `web/THIRD_PARTY_LICENSES/audio-ui-LICENSE.txt`, also shown in the
  app under menu "Open-Source-Hinweise".

### npm dependencies of the web UI

| Package | License | Note |
|---|---|---|
| react, react-dom (19) | MIT | |
| @ui-sdk/core, @ui-sdk/react (0.1.0-beta.26) | Apache-2.0 | required by audio-ui; text in `web/THIRD_PARTY_LICENSES/ui-sdk-LICENSE-Apache-2.0.txt` |
| class-variance-authority | Apache-2.0 | |
| clsx | MIT | |
| tailwind-merge | MIT | |
| tailwindcss, @tailwindcss/vite | MIT | build time |
| lightningcss (via tailwindcss) | MPL-2.0 | build time only, not bundled, unmodified |
| vite, @vitejs/plugin-react, vite-plugin-singlefile | MIT | build time |
| typescript | Apache-2.0 | build time |
| caniuse-lite (via browserslist) | CC-BY-4.0 | build time only, browser-support data, not bundled; data from caniuse.com |

Checked with `license-checker --production` (MIT 37, Apache-2.0 4, MPL-2.0 3,
ISC, BSD-3-Clause, 0BSD, BlueOak-1.0.0 one each). No GPL or AGPL. System fonts only.
