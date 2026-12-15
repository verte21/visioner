# `rex-stage`

Native GPU C4 Architecture (`C1–C4`) & Interactive Visual Learning Stage for **Rex** (and any Kitty-Graphics terminal, plus native 120 Hz Metal / Vulkan / DX12 pop-out window), built in pure Rust on **`anomalyco/rune`**.

## macOS Quick Start (Apple Silicon + 120 Hz Metal)

```sh
git clone --recurse-submodules git@github.com:verte21/rex-stage.git
cd rex-stage
cargo build --release -p rex-stage-cli
./target/release/rex-stage install
```

Then in **Rex for Mac**:
- `Alt+Cmd+D` — Toggle right-hand **Live Companion** split (`--follow-latest` auto-updates whenever an agent pushes a new visualization).
- `Shift+Cmd+D` — Toggle floating `92% × 90%` overlay.
- Inside the stage: `Space` Play/Pause, `←`/`→` Step, `1..9` Jump, `Enter` / double-click 3-phase **Portal Dive**, `Backspace` / breadcrumb click **Portal Ascend**, `Scroll` / `+` / `-` / `0` Zoom & Fit, `i` Explain/Inspect card, `f` Switch Flow, `[` / `]` Session history, `w` pop-out **120 Hz Native Metal window**.

## Key Features

- **Zero-HTML / Zero-Electron**: Single native Rust binary powered by `anomalyco/rune` (`wgpu` / Metal / Vulkan, `rune-motion` analytic springs, Windfoil GPU vector text, `rune-highlights` inline C4 Code preview).
- **Hierarchical C4 Roll-Up + Educational Archetypes**: Model deep (`customer -> payments.api.auth_mw`) once in `.c4stage` (or fenced ```` ```c4stage ```` blocks in `.md`) and drill across `C1 ↔ C2 ↔ C3 ↔ C4` with automatic ancestor edge roll-up and perimeter context neighbors. Supports `state`, `buffer`, and `concept` nodes plus `explain` + `inspect` step cards for visual learning.
- **Dual Presenter & Live Companion**:
  - **In-Rex Split / Overlay**: Adaptive Kitty Graphics (`z = 1` dirty `64×64` tiles for packet motion, auto-coalesced full-frame during zoom/portal dives; `z = 2` HUD overlays) with `--follow-latest` and `[` / `]` session history.
  - **120 Hz Native GPU Window (`w` or `--native`)**: Pops out the identical interactive scene into a native Metal / Vulkan / DX12 window with trackpad pinch-to-zoom and drag-panning.

## Quick Commands

```sh
# Validate a stage file (JSON diagnostics with fuzzy dotted-ID suggestions)
rex-stage check examples/checkout.c4stage --json

# Open in a Rex right-hand Live Companion split (auto-reuses open split)
rex-stage open examples/postgres_mvcc.c4stage --split right

# Render a headless PNG snapshot
rex-stage verify examples/postgres_mvcc.c4stage --step 2 --snap /tmp/mvcc.png
```

## Running Tests

```sh
cargo test -p c4-model -p c4-dsl
cargo test -p c4-layout -p c4-portal-choreography
cargo test -p kitty-shm-presenter -p rex-stage-cli
```
