# Development

## Prerequisites

- Rust, stable channel (`rust-toolchain.toml` selects `stable` with `rustfmt` and
  `clippy`). Minimum supported version: 1.97 (required by `mxl-nmos`; the `mxl` crate needs 1.87).
- `git` (the `mxl` and `mxl-nmos` crates are git dependencies) and `libclang`
  (`clang`, `libclang-dev`; the `mxl-sys` crate runs bindgen at build time). libmxl itself
  is **not** needed to build or to run the normal tests.
- For the UI prototype: Node.js 22 (as used by CI) and npm.
- For the container: Docker.

## Build

```sh
cargo build --release
./target/release/arec --version
```

The binary is `arec`; the workspace has the crates `arec` and `arec-core`.

UI prototype (`web/`):

```sh
cd web
npm ci
npm run build   # tsc --noEmit, then vite build -> web/dist/index.html (single file)
npm run dev     # development server (vite)
```

`web/dist/index.html` is self-contained and opens directly in a browser. It makes no
network requests.

Container:

```sh
docker build -f docker/Dockerfile -t mxl-audio-recorder:local .
docker run --rm mxl-audio-recorder:local --version
```

## Test

Before every pull request (also run by CI on pull requests and on pushes to `main`):

```sh
cargo fmt --all -- --check
cargo clippy --all-targets -- -D warnings
cargo test --all
```

Tests today: configuration (precedence, empty values, unknown keys, ports, exit code 78,
secret redaction), HTTP routes and metrics, shutdown behaviour and exit codes
(`crates/arec/tests/cli.rs`), and the recording engine (ring, WAV/BWF files, gap counting,
file splitting, takes, no allocation in the reader) against a fake sine flow.

Tests with real libmxl (`crates/arec-core/tests/engine_mxl.rs`, and the black-box test of the
whole binary `crates/arec/tests/e2e_mxl.rs`: input over the API, IS-05 connection, take, SIGTERM
during a take, restart) run only when
`MXL_LIB_PATH` names the directory containing `libmxl.so.1`; otherwise they print a note and
pass without doing anything. CI does not have libmxl, so CI does not run them. Locally:

```sh
MXL_LIB_PATH=/path/to/mxl/lib LD_LIBRARY_PATH=/path/to/mxl/lib \
  cargo test -p arec-core --test engine_mxl -- --test-threads=2
MXL_LIB_PATH=/path/to/mxl/lib LD_LIBRARY_PATH=/path/to/mxl/lib \
  cargo test -p arec --test e2e_mxl -- --test-threads=2
```

The CLI tests run the binary with `MXL_LIB_PATH=off` (no libmxl needed, `/readyz` does not wait
for it). The API tests (`crates/arec-core/src/api_tests.rs`) serve on port 0 with the engine on
fake flows.

Web: CI runs `npm ci` and `npm run build` in `web/` (type check plus build). There is no
unit test runner for the UI.

### Playwright tests (UI prototype)

The end-to-end checks for the prototype are Node scripts in `web/test/` (`smoke.cjs`,
`flows*.cjs`, `en-check.cjs`, and helpers). They drive the built `web/dist/index.html`
with Playwright in Chromium and print PASS and FAIL lines. `en-check.cjs` checks that the
English UI shows no German words outside demo data.

Notes, honestly stated:

- Playwright is **not** listed in `web/package.json`; install it separately
  (`TODO_` declare it as a dev dependency and add an npm script).
- The scripts currently contain absolute paths to a local checkout and a local
  screenshot folder; adjust them before running elsewhere (`TODO_` make them portable).
- They are not run by CI today.

## Repository rules

From [AGENTS.md](../AGENTS.md):

- **Spec first**: change `SPECIFICATION.md` before behaviour. It is normative.
- **Tests first**: write or adjust the test before the code.
- **Small pull requests**, one concern each. `web/` is the UI prototype: do not mix UI
  and backend changes in one pull request.
- **No push to `main`**; use branches and pull requests.
- **No tags** without owner approval.
- **No secrets, real hostnames or real IPs** anywhere (code, docs, tests, CI). Examples use
  only `example.com` and `192.0.2.0/24`.
- **No GPL code or dependencies.** Permissive licenses only; update
  `THIRD_PARTY_NOTICES.md`.
- **Audio thread: no allocation, no locks, no logging.**
- **Do not invent ports, labels or metric names.** Unknown values are marked `TODO_`.
- Update `CHANGELOG.md` under `## [Unreleased]`.

## Branch and pull request flow

1. Create a branch from `main`.
2. Change the specification first if behaviour changes; then write the test; then the
   code. Update `CHANGELOG.md` under `## [Unreleased]`.
3. Run the three cargo commands above (and `npm run build` if you touched `web/`).
4. Open a small pull request. CI runs three jobs: `test` (fmt, clippy, tests), `image`
   (builds the container, which includes the web UI, and smoke-tests `--version`, `GET /` with the page title, `/api/v1/version` and the JSON 404 below `/api`) and `web` (`npm ci`, `npm run build`).
5. After the merge, the container workflow runs on `main` (next section).

Dependabot checks cargo, GitHub Actions and the Docker base image weekly.

## Container workflow

The `container` workflow builds and pushes images to
`ghcr.io/reckja/mxl-audio-recorder`.

| Trigger | Image tags |
|---|---|
| **Every push to `main`** | `nightly-dev` and `git-<sha7>` (first seven characters of the commit) |
| Tag `v*.*.*` (only with owner approval) | `<version>`, `<major>.<minor>`, `<major>` |

For a tag the workflow also checks that the tag matches the version in `Cargo.toml`, that
`CHANGELOG.md` has a section `## [<version>]`, and that the image does not exist yet
(release images are never overwritten). It then creates a GitHub release with the
changelog section as notes. **Do not create tags without owner approval.**

The image build arguments are `VERSION` and `REVISION` (the commit). Nightly images carry
the version `0.0.0-git-<sha7>`.

## Third-party code

The UI prototype vendors parts of [audio-ui](https://github.com/ouestlabs/audio-ui) (MIT)
under `web/src/vendor/audio-ui/`; one file is modified and noted in its header. Licenses
are in `THIRD_PARTY_NOTICES.md` and `web/THIRD_PARTY_LICENSES/`. Code taken from the MXL
audio mixer (MIT) would also have to be listed there; this has not happened yet.
