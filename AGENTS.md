# Rules for contributors and agents

- Spec first: change SPECIFICATION.md before behaviour. It is normative.
- Tests first: write or adjust the test before the code.
- Small PRs, one concern each. No push to `main`; use branches and PRs.
- No tags without owner approval.
- No secrets, real hostnames or real IPs anywhere (code, docs, tests, CI).
  Examples use only `example.com` and `192.0.2.0/24`.
- No GPL code or dependencies. Permissive licenses only; update THIRD_PARTY_NOTICES.md.
- Audio thread: no allocation, no locks, no logging.
- Do not invent ports, labels or metric names. Unknown values are marked `TODO_`.
- Before every PR: `cargo fmt --all -- --check`,
  `cargo clippy --all-targets -- -D warnings`, `cargo test --all`.
- Update CHANGELOG.md under `## [Unreleased]`.
- `web/` is the UI prototype; do not mix UI and backend changes in one PR.
