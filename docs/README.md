# aRec documentation

aRec (repository `mxl-audio-recorder`) is a multitrack recorder and player for
[MXL](https://github.com/dmf-mxl/mxl) audio flows. See the [project README](../README.md)
for a short overview.

**Honest status:** the backend is a scaffold (configuration, `/livez`, `/readyz`,
`/metrics`, graceful shutdown, container build) plus the receiver half of the NMOS node
(input slots, IS-04/IS-05, registration). There is no audio or MXL code yet, and no sender.
The web UI in `web/` is a prototype that simulates everything in the browser with made-up
data. Most pages below therefore describe the **specified** behaviour and mark clearly what
exists today. See [roadmap.md](roadmap.md).

## Contents

| Page | What it covers |
|---|---|
| [concepts.md](concepts.md) | Terms: group, track, channel, formats, takes, clips, edit and show mode, library, markers, ring recording, monitoring, pass-through, display delay |
| [architecture.md](architecture.md) | Crates, audio path, writer and encoder threads, priorities, WebRTC path, NMOS, web UI (text and Mermaid diagrams) |
| [user-guide.md](user-guide.md) | Operating the web UI: recording, takes, editing, export, monitoring, learn mode, shortcuts, language, theme |
| [configuration.md](configuration.md) | Configuration reference (environment, JSON file, defaults), exit codes, HTTP endpoints |
| [api.md](api.md) | REST API and WebSocket (draft, milestone 3): endpoints, objects, events, error codes |
| [platform-test.md](platform-test.md) | First test of the container on the platform: pull, start, UI, input, connect over NMOS, record, check files, known limits, what to report |
| [development.md](development.md) | Building, testing, repository rules, branch and pull request flow, container workflow |
| [roadmap.md](roadmap.md) | Milestones, platform contract status, open points and `TODO_` list |

## Source documents (repository root)

| Document | Language | Role |
|---|---|---|
| [SPECIFICATION.md](../SPECIFICATION.md) | German | Normative. Behaviour changes go here first |
| [IMPLEMENTATION_PLAN.md](../IMPLEMENTATION_PLAN.md) | German | Milestones and platform contract V1-V14 with status |
| [AGENTS.md](../AGENTS.md) | English | Rules for contributors and agents |
| [CHANGELOG.md](../CHANGELOG.md) | English | Changes per release |
| [THIRD_PARTY_NOTICES.md](../THIRD_PARTY_NOTICES.md) | English | Third-party licenses |

The English pages in this folder summarise the German specification. If they disagree,
the specification wins; please open an issue or a pull request that fixes the page.

## Conventions

- `TODO_` marks a value or decision that is not made yet. Nothing is invented to fill it.
- "(proposal)" marks a proposal from the specification that is not confirmed.
- Examples use only `example.com` and `192.0.2.0/24`.
- Screenshots live in `docs/screenshots/` and show the UI prototype with simulated data.
