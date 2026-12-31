# Third-party notices

aRec itself is MIT licensed. At milestone 0 the following direct dependencies are
used (all permissive). Transitive dependencies are listed in `Cargo.lock`.

| Crate | License |
|---|---|
| axum | MIT |
| tokio | MIT |
| serde_json | MIT OR Apache-2.0 |
| tower (tests only) | MIT |

TODO_ generate the full transitive license list automatically (for example with
`cargo about` or `cargo deny`) before the first release.

Planned but not yet included: code from the MXL Audio Mixer (MIT), if taken over for
WebRTC listening (to be listed here when it happens), MXL (revision pinned in the Dockerfile label
`io.dmf.mxl.revision`), NMOS implementation, WebRTC stack. Their licenses will be
listed here when they are added. GPL-licensed code must not be added.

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
