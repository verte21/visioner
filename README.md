# Visioner (`visioner` / `/vis`)

**Native GPU C4 Architecture, Visual Deep-Learning & Code-Spec Engine** built in pure Rust on [`anomalyco/rune`](https://github.com/anomalyco/rune) (Metal / Vulkan / DX12).

Zero Electron. Zero browser DOM. Zero manual pixel coordinates. Model your system once in plain `.vision` / `.c4stage` text and explore it interactively across `C1 ↔ C2 ↔ C3 ↔ C4` inside **Rex** (or any Kitty-Graphics terminal) and a **120 Hz native GPU pop-out window** (`~46 MB` RSS, `0.0%` idle CPU).

![OAuth 2.1 PKCE Deep-Learning Walkthrough](docs/media/oauth2_pkce_learn.webp)

---

## One Engine, Three AI-Era Workflows

In the AI era, writing boilerplate code is cheap—**architectural clarity, mental models, and exact module boundaries** are what matter. Visioner separates those jobs into three purpose-adapted modes (`m` to switch live, or launch via dedicated agent skills):

### 1. Client C4 Solution Architecture (`/vis` · `[mode: c4]`)
Fast IcePanel-style solution scaffolding for live client workshops and architecture rounds:
- **Hierarchical C1–C4 Portal Dives**: Model deep canonical links (`customer -> commerce.api.auth`) once; Visioner automatically rolls up edges across System Context (`C1`), Containers (`C2`), Components (`C3`), and Code (`C4`).
- **Lifecycle Statuses**: Differentiate `[status: existing]`, `[status: proposed]` (emerald dashed border + `Proposed` chip), `[status: implemented]` (`Built`), and `[status: risk]` (`Risk`).
- **Zero-Crossing Layout Engine**: Acyclic Sugiyama ranking with `skrifa`-measured card bounds, adaptive reciprocal Bezier corridors, and screen-space zero-overlap edge-label placement.

![C1 to C4 Portal Dive & Inline Code Drawer](docs/media/saas_c4_portal_dive.webp)

### 2. Concept & Repository Deep Learning (`/vis-learn` · `[mode: learn]`)
Turn complex distributed-systems protocols or unfamiliar repositories into interactive mental models:
- **Scannable Canvas + On-Demand Deep Dive (`e`)**: Keep cards clean and readable while attaching rich Markdown `notes` (*Mental Model*, *Under the Hood*, *Trade-offs & Failure Modes*) to workspaces, entities, and individual flow steps.
- **Guided Concept Animations (`f` / `Space`)**: Two-beat next-target directional zoom before diving into lower levels, smooth 3-phase portal morphs, looping comet packets, and live state-inspection panels.

### 3. Architecture-to-Code Transition (`/vis-build` · `[mode: build]`)
Move cleanly from an approved C4 diagram into real repository code without losing sync:
- **Deterministic Spec Extraction (`visioner spec`)**: Exports structured JSON or Markdown contracts for any entity (or all unlinked `proposed` leaf modules): tech stack, inbound/outbound callers & protocols, `@todo`s, flow payloads, and state invariants.
- **Bidirectional C4 Code Links**: Shows `Code Linked X/Y` readiness and `⚡ Spec` badges on unlinked components; once implemented, `source: "path:start..end"` opens syntax-highlighted code inline (`c`) or jumps directly to `$EDITOR` (`o`).

![Code-Build Mode & Saga Packet Choreography](docs/media/checkout_build_flow.webp)

---

## Quick Start

### Build & Install (macOS Apple Silicon / Linux / Windows)

```sh
git clone --recurse-submodules git@github.com:verte21/rex-stage.git
cd rex-stage
cargo build --release --bin visioner
./target/release/visioner install
```

`visioner install` installs:
- `~/.local/bin/visioner` (plus backwards-compatible symlink `~/.local/bin/rex-stage -> visioner`)
- `~/.config/rex/visioner.lua` (auto-wired into `~/.config/rex/init.lua` and reloaded in Rex)
- `~/.agents/skills/visioner/SKILL.md`
- Built-in example library in `~/.local/share/visioner/examples/`

### Using Visioner Inside Rex & AI Agents
- **`Alt+Cmd+E`**: Toggle right-hand **Live Companion** split (`--follow-latest` auto-loads every diagram your agent writes or updates).
- **`Shift+Cmd+E`** (or `Cmd+S → Shift+P`): Toggle floating `92% × 90%` overlay.
- **Agent Slash Commands** (`opencode` / `agy`):
  - `/vis <brief | path | dock | float | native | close>` — Scaffold client C4 solution architecture (`mode: c4`) or control the viewer.
  - `/vis-learn <topic | repo>` — Author a `[mode: learn]` deep-dive diagram with expandable `notes` and concept animations.
  - `/vis-build [file] [entity]` — Extract contracts via `visioner spec`, scaffold repo code, and link `source:` back into the diagram.

---

## `.vision` / `.c4stage` DSL Quick Reference

Both `.vision` and `.c4stage` files (and fenced ```` ```vision ```` / ```` ```c4stage ```` blocks inside `.md`) are supported.

```vision
workspace "Checkout Platform" [mode: c4] {
  notes "## Mental Model\nTransactional outbox guarantees ledger writes and webhook events stay atomic."

  actor customer "Customer" "Mobile & Web buyer"
  external stripe "Stripe API" "Card acquiring & 3DS"

  system payments "Payments Platform" "Core checkout, risk scoring, and ledger" {
    service api "Checkout API" "Validates idempotency and orchestrates charges" [tech: "Rust / Axum", status: proposed, source: "examples/sample_src/checkout_api.rs:1..20"] {
      notes "## Under the Hood\nLocks Idempotency-Key in Redis for 24h before calling Stripe."
      component auth_mw "Auth & Idempotency" "Verifies JWT and idempotency key" [tech: "Redis NX EX"]
      component orchestrator "Charge Orchestrator" "Calls Risk, Stripe, and Ledger" [tech: "Axum"]
    }
    database ledger_db "Ledger DB" "Double-entry journals + outbox rows" [tech: "PostgreSQL 17"]
    api.orchestrator -> ledger_db "Append journal + outbox" [protocol: "SQL Tx"]
  }

  customer -> payments.api.auth_mw "POST /v1/charges" [protocol: "HTTPS"]
  payments.api.orchestrator -> stripe "Capture PaymentIntent" [protocol: "HTTPS"]

  flow card_charge "1. Card Charge" {
    step "1. Authorize & Capture" {
      explain "Customer submits a charge with an idempotency key; Payments captures via Stripe."
      notes "## Failure Modes\n- Duplicate retries hit Redis NX lock and return the original journal ID."
      inspect "Charge State" {
        idempotency_key: "idem_981"
        status: "pending -> captured"
      }
      level root
      focus customer, payments, stripe
      send customer -> payments "POST /v1/charges"
      send payments -> stripe "Capture PaymentIntent"
      mutate payments [badge: "CAPTURED", accent: emerald]
    }
  }
}
```

---

## Built-in Examples Catalog

All 8 built-in examples are available directly inside Visioner via the **Learning Library** tab (`/` or `g` → `Tab`):

| Example | Domain & Purpose | Highlights | Linked C4 Source |
| :--- | :--- | :--- | :--- |
| [oauth2_pkce.c4stage](examples/oauth2_pkce.c4stage) | **OAuth 2.0 / 2.1 PKCE** (`learn`) | 3 flows (PKCE walkthrough, stolen code defense, refresh family revocation) + Deep-Dive `notes` | [oauth2_pkce.js](examples/sample_src/oauth2_pkce.js) |
| [oauth2_device_flow.c4stage](examples/oauth2_device_flow.c4stage) | **OAuth 2.0 Device Flow (RFC 8628)** (`c4`/`learn`) | Browserless CLI/TV polling, `slow_down` backoff, separate-device MFA approval | [oauth2_device_flow.js](examples/sample_src/oauth2_device_flow.js) |
| [oauth2_m2m_token_exchange.c4stage](examples/oauth2_m2m_token_exchange.c4stage) | **M2M & RFC 8693 Token Exchange** (`c4`/`learn`) | Secretless EdDSA `private_key_jwt`, downscoped on-behalf-of delegation (`act` claim) | [oauth2_m2m_token_exchange.js](examples/sample_src/oauth2_m2m_token_exchange.js) |
| [saas_event_platform.c4stage](examples/saas_event_platform.c4stage) | **Event-Driven SaaS Commerce** (`c4`) | C1–C4 multi-system saga, Kafka Event Mesh, Outbox Relay & Stripe compensating rollback | [outbox_relay.rs](examples/sample_src/outbox_relay.rs) |
| [checkout.c4stage](examples/checkout.c4stage) | **Checkout & Double-Entry Ledger** (`c4`/`build`) | Idempotency locks, ONNX velocity scoring, signed HMAC webhooks | [checkout_api.rs](examples/sample_src/checkout_api.rs), [checkout_service.js](examples/sample_src/checkout_service.js), [risk_scorer.rs](examples/sample_src/risk_scorer.rs) |
| [ai_agent_rag_platform.c4stage](examples/ai_agent_rag_platform.c4stage) | **AI Coding Agent & Hybrid RAG** (`c4`/`learn`) | Hybrid vector + BM25 retrieval, Firecracker tool sandbox, streaming orchestration | — |
| [postgres_mvcc.c4stage](examples/postgres_mvcc.c4stage) | **PostgreSQL MVCC Internals** (`learn`) | `xmin`/`xmax` tuple visibility, snapshot isolation, WAL & vacuum lifecycle | — |
| [rex_stage_architecture.c4stage](examples/rex_stage_architecture.c4stage) | **Visioner Self-Architecture** (`c4`) | Compiler, Sugiyama router, Portal choreographer, Rune Metal & Kitty presenter | Workspace crates |

---

## CLI Reference

```sh
# Validate a .vision or .c4stage file (JSON diagnostics with fuzzy path suggestions)
visioner check examples/oauth2_pkce.c4stage --json

# Open or hot-reload in a Rex right-hand split (with optional purpose override)
visioner open examples/checkout.c4stage --purpose c4 --split right

# Switch the live viewer's purpose mode (c4 | learn | build)
visioner purpose build

# Extract deterministic module contracts for code generation (JSON or Markdown)
visioner spec examples/checkout.c4stage payments.api --json

# Record an animated WebP showcase directly from the Metal GPU renderer
visioner record examples/oauth2_pkce.c4stage -o docs/media/demo.webp --mode flow --purpose learn

# Render a single headless PNG snapshot (C4 explore, scoped dive, notes, or switcher)
visioner verify examples/oauth2_pkce.c4stage --selected auth_server --open-notes --snap /tmp/out.png

# Inspect live viewer state, switch themes (10 built-in dark/light palettes), or print DSL grammar
visioner status --json
visioner theme tokyo-night
visioner schema
```

---

## Viewer Controls

| Key / Gesture | Action |
| :--- | :--- |
| Click card / `Tab` | Select entity and inspect connections |
| Double-click / `Enter` / `Zoom in ⤵` | Smooth 3-phase **Portal Dive** (or open C4 Code on leaf nodes) |
| `Backspace` / `↑ Up` / Breadcrumb | Smooth **Portal Ascend** |
| `/` or `g` | Open 2-tab **Visioner Switcher** (type to filter across all decks, `Tab` switches Project / Library) |
| `m` | Cycle purpose mode (`C4` → `Learn` → `Build`) |
| `e` | Toggle expandable **Deep Dive** notes drawer |
| `f` | Open **Flows / Walkthroughs** picker |
| `Space` / `←` `→` / `1..9` / `r` | Auto-play, step, jump, or replay active animation step |
| `c` / `o` | Inline syntax-highlighted **C4 Code** preview / open in `$EDITOR` |
| `t` / `Shift+T` | Open **10-Theme Picker** / quick-cycle themes |
| Trackpad pinch / Scroll / Drag / `0` | 1:1 cursor-anchored zoom, pan, and Fit Viewport |
| `w` | Pop out into a **120 Hz Native GPU Window** |

---

## Security & Local Sandboxing

Visioner is hardened for safely opening untrusted `.vision` / `.c4stage` diagrams from third-party repositories:
- **Workspace-Bounded `source:` & `include` Resolution**: Rejects absolute paths, leading-`-` option-injection paths, and `..`/symlink escapes outside the enclosing workspace/repository root.
- **Bounded File Reads**: Enforces regular-file checks and strict size caps (`2 MiB` for inline code previews, `8 MiB` for DSL sources) so special files/FIFOs or huge logs cannot hang or OOM the viewer.
- **Safe Editor Launch**: Validates target regular files before spawning `$VISUAL`/`$EDITOR` and uses `open -t --` on macOS fallback so non-text payloads (`.app`, `.command`, `.pkg`) are never executed.
- **Private Local IPC & Shared Memory**: Restricts `~/.local/state/visioner` to `0700`, Unix domain sockets (`t.sock` / `n.sock`) to `0600`, and POSIX SHM frame buffers to `O_CREAT | O_EXCL` with `0600`.

---

## Workspace Architecture & Testing

```
crates/
  c4-model/                  Canonical C1–C4 domain model, purpose modes, & scope roll-up
  c4-dsl/                    Forgiving .vision / .c4stage lexer, parser, diagnostics, & surgical mutator
  c4-layout/                 Sugiyama ranker, skrifa typography metrics, & zero-crossing Bezier router
  c4-portal-choreography/    Inset-aware spring camera, 2-beat dive anticipation, & packet director
  c4-rune-view/              GPU Rune scene, HUD, Deep-Dive notes drawer, 2-tab switcher, & recorder
  kitty-shm-presenter/       Adaptive Kitty Graphics POSIX SHM / zlib frame presenter
  rex-stage-cli/             `visioner` CLI, `visioner spec`, IPC bridge, Kitty & native window hosts
```

Run the full test suite:

```sh
cargo test --workspace
```
