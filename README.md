<p align="center">
  <img src="docs/media/visioner-icon.png" alt="Visioner Icon" width="116" height="116">
</p>

<h1 align="center">Visioner</h1>

<p align="center">
  <strong>Native GPU C4 Architecture, Visual Deep-Learning &amp; Code-Spec Engine</strong><br>
  Built in pure Rust on <a href="https://github.com/anomalyco/rune"><code>anomalyco/rune</code></a> (Metal · Vulkan · DX12)
</p>

<p align="center">
  <img src="https://img.shields.io/badge/Rust-2024-DEA584?style=flat-square&logo=rust&logoColor=white" alt="Rust 2024">
  <img src="https://img.shields.io/badge/GPU-Metal%20%7C%20Vulkan%20%7C%20DX12-60A5FA?style=flat-square" alt="GPU Backends">
  <img src="https://img.shields.io/badge/Idle%20CPU-0.0%25-34D399?style=flat-square" alt="0.0% Idle CPU">
  <img src="https://img.shields.io/badge/Memory-~46%20MB-A78BFA?style=flat-square" alt="~46 MB RSS">
  <img src="https://img.shields.io/badge/Repo%20Scan-%3C50%20ms-22D3EE?style=flat-square" alt="<50 ms Repo Scan">
  <img src="https://img.shields.io/badge/License-MIT-94A3B8?style=flat-square" alt="MIT License">
</p>

<p align="center">
  <a href="#one-engine-three-ai-era-workflows">Workflows</a> ·
  <a href="#terminals--coding-agents">Terminals &amp; Agents</a> ·
  <a href="#quick-start">Quick Start</a> ·
  <a href="#vision--c4stage-dsl">DSL</a> ·
  <a href="#built-in-examples">Examples</a> ·
  <a href="#cli-reference">CLI</a> ·
  <a href="#engine-architecture">Architecture</a>
</p>

<br>

<p align="center">
  <img src="docs/media/oauth2_pkce_learn.webp" alt="OAuth 2.1 PKCE Deep-Learning Walkthrough" width="100%">
</p>

<p align="center">
  <img src="docs/media/saas_c4_portal_dive.webp" alt="C1 to C4 Portal Dive" width="49%">
  <img src="docs/media/c3_code_sidebar.webp" alt="C3 Altitude Track & Architecture-Aware Code Sidebar" width="49%">
</p>

---

> [!TIP]
> **Zero Electron. Zero browser DOM. Zero manual pixel coordinates.** Model a system once in plain `.vision` / `.c4stage` text—or scan an existing repository in under `50 ms` with `visioner scan`—and explore `C1 ↔ C2 ↔ C3 ↔ C4` live inside **Ghostty, Rex, Herdr, Kitty, WezTerm**, or a **120 Hz native Metal window**.

## One Engine, Three AI-Era Workflows

In the AI era, boilerplate is cheap—**architectural clarity, mental models, and exact module boundaries** are what compound. Visioner adapts one GPU canvas to three workflows (`m` to switch live, or invoke directly via agent skills):

### 1. Client C4 Solution Architecture (`/vis` · `[mode: c4]`)
Fast IcePanel-style solution scaffolding for live client workshops and architecture rounds:
- **4-Level Altitude Track & Lit Scope Stage**: Instant top-center orientation (`C1 Context` Blue → `C2 Containers` Cyan → `C3 Components` Violet → `C4 Code` Emerald) with clickable ancestor jumps and a lit container boundary stage.
- **Hierarchical C1–C4 Portal Dives**: Declare deep canonical links (`customer -> commerce.api.auth`) once; Visioner automatically rolls up edges across levels with smooth 3-phase portal morphs and razor-sharp direct screen-space zoom typography.
- **Lifecycle Statuses & Zero-Crossing Layout**: Differentiate `[status: existing]`, `[status: proposed]` (emerald dashed border + `Proposed` chip), `[status: implemented]`, and `[status: risk]` on an acyclic Sugiyama layout with `skrifa`-measured card bounds and zero-overlap edge labels.

### 2. Concept & Repository Deep Learning (`/vis-learn` · `[mode: learn]`)
Turn complex distributed-systems protocols or unfamiliar repositories into interactive mental models:
- **Sub-50 ms Multi-Threaded Repo Scanner (`visioner scan`)**: Parallel workspace & import-graph scanner for Rust, TypeScript/JavaScript, Python, and Go (`--emit-vision`, `--diff [rev]`, `--json`) that turns a live codebase into a navigable C1–C3 `.vision` model instantly.
- **Scannable Canvas + Expandable Deep Dive (`e`)**: Keep cards clean while attaching structured Markdown `notes` (*Mental Model*, *Under the Hood*, *Trade-offs & Failure Modes*) to workspaces, entities, and flow steps.
- **Guided Concept Animations (`f` / `Space`)**: Two-beat directional zoom before diving into lower levels, looping comet packets, state-inspection tables, and **live step-to-code sync**.

### 3. Architecture-to-Code Transition (`/vis-build` · `[mode: build]`)
Move cleanly from an approved C4 diagram into real repository code—and navigate code right back through the architecture:
- **Architecture-Aware Full-Height Code Sidebar (`c` / `</> Code`)**: Docks cleanly beside the diagram without overlapping cards, loads full-file context with soft-wrapped `rune-highlights` syntax coloring, auto-centers on the entity's target lines, and renders clickable **`Callers ←` / `Calls →`** chips to hop across the call chain while highlighting peers on the C4 canvas.
- **Deterministic Spec Extraction (`visioner spec`)**: Exports structured JSON or Markdown contracts for any entity (or all unlinked `proposed` leaf modules): tech stack, inbound/outbound callers & protocols, `@todo`s, flow payloads, and invariants.
- **One-Key Editor Jump (`o`)**: Pops straight to the exact file and line in `$VISUAL` / `$EDITOR` (with split support in Rex for `nvim`/`hx`, or direct jump in Zed / VS Code).

<p align="center">
  <img src="docs/media/checkout_build_flow.webp" alt="Code-Build Mode & Saga Packet Choreography" width="92%">
</p>

---

## Terminals & Coding Agents

Visioner renders the exact same `anomalyco/rune` scene through two thin native outputs—no MCP server or browser required:

| Environment | How Visioner Blends In |
| :--- | :--- |
| **Ghostty · Kitty · WezTerm** | Inline GPU canvas inside any terminal split via Kitty Graphics (`POSIX SHM` / level-1 `zlib`) + SGR pixel mouse. Run `visioner watch` in one split and drive it live from your agent split over Unix IPC. |
| **Rex** | First-class Lua companion (`Alt+Cmd+E` docked right split, `Shift+Cmd+E` floating overlay, per-session IPC isolation, `o` splits `nvim`/`hx` below). |
| **Herdr** | Renders inline inside persistent `hc` Kitty-graphics panes (`herdr-app`) and stays alive across window restarts. |
| **Alacritty · iTerm2 · Apple Terminal · VS Code** | Pure **120 Hz Native Metal/wgpu Window** (`visioner open --native` or press `w`) synced to the exact same live IPC socket. |
| **OpenCode · Antigravity (`agy`) · Claude Code · Amp** | Deterministic JSON CLI (`scan`, `check`, `spec`, `model`, `status`, `verify --snap`) + `~/.agents/skills/` (`visioner`, `/vis`, `/vis-learn`, `/vis-build`). |

---

## Quick Start

### Install Prebuilt Binary (macOS Apple Silicon)

```sh
curl -fsSL https://github.com/verte21/visioner/releases/latest/download/visioner-aarch64-apple-darwin.tar.gz \
  | tar -xz -C /tmp && /tmp/visioner install && rm -f /tmp/visioner
```

### Build from Source (macOS / Linux / Windows)

```sh
git clone --recurse-submodules https://github.com/verte21/visioner.git
cd visioner
cargo build --release --bin visioner
./target/release/visioner install
```

`visioner install` installs:
- `~/.local/bin/visioner`
- `~/.config/rex/visioner.lua` (auto-wired into `~/.config/rex/init.lua` and reloaded in Rex)
- `~/.agents/skills/visioner/SKILL.md`
- Built-in example library in `~/.local/share/visioner/examples/`

### 60-Second Tour

```sh
# 1. Open the interactive OAuth 2.1 PKCE C1–C4 walkthrough inline in your terminal
visioner open examples/oauth2_pkce.c4stage

# 2. Scan any local repository into an interactive C4 architecture diagram (<50 ms)
visioner scan . --emit-vision /tmp/repo.vision && visioner open /tmp/repo.vision

# 3. Or pop out the 120 Hz native GPU window from any terminal
visioner open examples/oauth2_pkce.c4stage --native
```

### Live Companion in Rex & AI Agents
- **`Alt+Cmd+E`**: Toggle right-hand **Live Companion** split (`--follow-latest` hot-reloads every `.vision` file your agent writes).
- **`Shift+Cmd+E`** (or `Cmd+S → Shift+P`): Toggle floating `92% × 90%` overlay.
- **Agent Slash Commands**:
  - `/vis <brief | path | dock | float | native | close>` — Client C4 architecture (`mode: c4`) & viewer control.
  - `/vis-learn <topic | repo>` — Deep-learning diagram (`mode: learn`) with expandable `notes` and concept flows.
  - `/vis-build [file] [entity]` — Extract `visioner spec` contracts, implement code, and link `source:` back.

---

## `.vision` / `.c4stage` DSL

Both `.vision` and `.c4stage` files—and fenced ```` ```vision ```` / ```` ```c4stage ```` blocks inside `.md`—are supported.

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
      source "examples/sample_src/checkout_api.rs:1..20"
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

## Built-in Examples

All 8 built-in examples are available inside Visioner via the **Learning Library** tab (`/` or `g` → `Tab`):

| Example | Domain & Mode | Highlights | Linked C4 Source |
| :--- | :--- | :--- | :--- |
| [oauth2_pkce.c4stage](examples/oauth2_pkce.c4stage) | **OAuth 2.0 / 2.1 PKCE** (`learn`) | 3 flows (PKCE walkthrough, stolen code defense, refresh family revocation) + Deep-Dive `notes` | [oauth2_pkce.js](examples/sample_src/oauth2_pkce.js) |
| [oauth2_device_flow.c4stage](examples/oauth2_device_flow.c4stage) | **OAuth 2.0 Device Flow (RFC 8628)** (`c4`/`learn`) | Browserless CLI/TV polling, `slow_down` backoff, separate-device MFA approval | [oauth2_device_flow.js](examples/sample_src/oauth2_device_flow.js) |
| [oauth2_m2m_token_exchange.c4stage](examples/oauth2_m2m_token_exchange.c4stage) | **M2M & RFC 8693 Token Exchange** (`c4`/`learn`) | Secretless EdDSA `private_key_jwt`, downscoped on-behalf-of delegation (`act` claim) | [oauth2_m2m_token_exchange.js](examples/sample_src/oauth2_m2m_token_exchange.js) |
| [saas_event_platform.c4stage](examples/saas_event_platform.c4stage) | **Event-Driven SaaS Commerce** (`c4`) | C1–C4 multi-system saga, Kafka Event Mesh, Outbox Relay & Stripe compensating rollback | [outbox_relay.rs](examples/sample_src/outbox_relay.rs) |
| [checkout.c4stage](examples/checkout.c4stage) | **Checkout & Double-Entry Ledger** (`c4`/`build`) | Idempotency locks, ONNX velocity scoring, signed HMAC webhooks | [checkout_api.rs](examples/sample_src/checkout_api.rs), [checkout_service.js](examples/sample_src/checkout_service.js), [risk_scorer.rs](examples/sample_src/risk_scorer.rs) |
| [ai_agent_rag_platform.c4stage](examples/ai_agent_rag_platform.c4stage) | **AI Coding Agent & Hybrid RAG** (`c4`/`learn`) | Hybrid vector + BM25 retrieval, Firecracker tool sandbox, streaming orchestration | — |
| [postgres_mvcc.c4stage](examples/postgres_mvcc.c4stage) | **PostgreSQL MVCC Internals** (`learn`) | `xmin`/`xmax` tuple visibility, snapshot isolation, WAL & vacuum lifecycle | — |
| [visioner_architecture.c4stage](examples/visioner_architecture.c4stage) | **Visioner Self-Architecture** (`c4`) | Compiler, Sugiyama router, Portal choreographer, Rune Metal & Kitty presenter | Workspace crates |

---

## CLI Reference

```sh
# Scan a repository (or git diff) and emit a ready-to-open .vision C4 diagram in <50 ms
visioner scan . --emit-vision docs/architecture/repo.vision
visioner scan . --diff main --json

# Validate a .vision or .c4stage file (JSON diagnostics with fuzzy path suggestions)
visioner check examples/oauth2_pkce.c4stage --json

# Open inline, split right in Rex, watch live updates, or launch the 120 Hz native GPU window
visioner open examples/checkout.c4stage --purpose c4 --split right
visioner watch
visioner open examples/oauth2_pkce.c4stage --native

# Switch live purpose mode (c4 | learn | build) or extract deterministic code-gen contracts
visioner purpose build
visioner spec examples/checkout.c4stage payments.api --json

# Record an animated WebP showcase or render a headless PNG verification snapshot
visioner record examples/oauth2_pkce.c4stage -o docs/media/demo.webp --mode flow --purpose learn
visioner verify examples/oauth2_pkce.c4stage --scope auth_server.token_ep --code auth_server.token_ep.signer --snap /tmp/out.png

# Inspect live viewer state, switch themes (10 built-in dark/light palettes), or print DSL grammar
visioner status --json
visioner theme tokyo-night
visioner schema
```

### Viewer Controls

| Key / Gesture | Action |
| :--- | :--- |
| Click card / `Tab` | Select entity and inspect connections |
| Click `</> Code` / `c` | Open or switch the **Architecture-Aware Code Sidebar** (click `← Callers` / `Calls →` chips to hop through code) |
| Double-click / `Enter` / `Zoom in ⤵` | Smooth 3-phase **Portal Dive** (or open C4 Code on leaf nodes) |
| `Backspace` / `↑ Up` / Altitude Track | Smooth **Portal Ascend** (click any `C1 • C2 • C3 • C4` step in top-center track) |
| `/` or `g` | Open 2-tab **Visioner Switcher** (type to filter, `Tab` switches Project / Library) |
| `m` | Cycle purpose mode (`C4` → `Learn` → `Build`) |
| `e` | Toggle expandable **Deep Dive** notes drawer |
| `f` | Open **Flows / Walkthroughs** picker |
| `Space` / `←` `→` / `1..9` / `r` | Auto-play, step, jump, or replay active animation step |
| `o` | Open current entity's `source:file:line` directly in `$VISUAL` / `$EDITOR` |
| `t` / `Shift+T` | Open **10-Theme Picker** / quick-cycle themes |
| Trackpad pinch / Scroll / Drag / `0` | Cursor-anchored sharp zoom, pan, and Fit Viewport |
| `w` | Pop out into a **120 Hz Native GPU Window** |

---

## Engine Architecture

![readme diagram 1](./diagrams/readme.svg)

<details>
<summary>Mermaid source</summary>

```mermaid
flowchart LR
  Input[".vision / .c4stage or Repo Scan"] --> Parser["c4-dsl & c4-model"]
  Parser --> Layout["c4-layout (Sugiyama + skrifa)"]
  Layout --> Choreo["c4-portal-choreography"]
  Choreo --> View["c4-rune-view (anomalyco/rune)"]
  View --> Kitty["kitty-shm-presenter (Inline Terminal)"]
  View --> Native["120 Hz Native Metal Window"]
  CLI["visioner-cli (IPC + Scan + Spec)"] -.-> Input
  CLI -.-> Choreo
```

</details>

| Crate | Responsibility |
| :--- | :--- |
| `crates/c4-model` | Canonical C1–C4 domain model, purpose modes, & hierarchical scope roll-up |
| `crates/c4-dsl` | Forgiving `.vision` / `.c4stage` lexer, parser, diagnostics, & surgical mutator |
| `crates/c4-layout` | Acyclic Sugiyama ranker, `skrifa` typography metrics, & zero-crossing Bezier router |
| `crates/c4-portal-choreography` | Inset-aware spring camera, 2-beat dive anticipation, & flow packet director |
| `crates/c4-rune-view` | Direct screen-space Rune GPU scene, 4-level altitude HUD, code sidebar, & WebP recorder |
| `crates/kitty-shm-presenter` | Adaptive Kitty Graphics POSIX SHM / zlib frame presenter & SGR pixel mouse |
| `crates/visioner-cli` | `visioner` CLI, `<50 ms` `repo_scanner`, `spec` extractor, Unix IPC, & terminal/native hosts |

### Security & Local Sandboxing
- **Workspace-Bounded `source:` & `include` Resolution**: Rejects absolute paths, leading-`-` option injection, and `..`/symlink escapes outside the enclosing workspace root.
- **Bounded File Reads**: Enforces regular-file checks and strict caps (`2 MiB` code previews, `8 MiB` DSL sources) so FIFOs or huge files cannot hang or OOM the viewer.
- **Safe Editor Launch**: Validates target regular files before spawning `$VISUAL`/`$EDITOR` and uses `open -t --` on macOS fallback.
- **Private Local IPC & Shared Memory**: Restricts `~/.local/state/visioner` to `0700`, Unix sockets (`t.sock` / `n.sock`) to `0600`, and POSIX SHM buffers to `O_CREAT | O_EXCL` with `0600`.

### Testing

```sh
cargo test --workspace
```
