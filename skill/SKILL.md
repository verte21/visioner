---
name: rex-stage
description: Visualize software architecture (C1-C4 drill-down), request flows, protocols, databases, concurrency, and algorithms as interactive animated GPU diagrams inside Rex using rex-stage (.c4stage). Use whenever the user asks to visualize/animate/explain a concept visually (/viz) OR whenever best judgement indicates an animated step-by-step diagram with state inspection will teach far faster than a wall of text.
---

# `rex-stage` — Visual Explanation & C4 Architecture Workflow

Replace long walls of explanatory text with a **concise 5–8 line mental model in chat** paired with an interactive, animated `.c4stage` visualization displayed live in the user's Rex Live Companion split (`Alt+Cmd+D`) or floating overlay (`Shift+Cmd+D`).

## When to Trigger

1. **Explicit request**: User runs `/viz` or asks to visualize, animate, or explain a topic visually.
2. **Best judgement**: User asks how a multi-step protocol, database internal (MVCC, WAL, B-Tree, LSM), distributed consensus (Raft, 2PC), concurrency scheduler, or codebase architecture works—where stepping through animated packets and live state transitions teaches 5x faster than prose.

## Authoring a `.c4stage` Visualization

Save ephemeral explanations to `/tmp/rex-stage/<topic-slug>.c4stage` (or inside a project's `architecture/<topic>.c4stage` / fenced ```` ```c4stage ```` block in `.md` when documenting a repo).

### Design Rules for Fast Learning
- **Zero manual coordinates**: Declare entities and relationships; `rex-stage` computes deterministic Sugiyama DAG layouts and Bézier ports automatically.
- **Model deep, view at any level (`C1–C4`)**: Declare `actor`, `external`, `system`, `container`, `component` (plus `state`, `buffer`, `concept` for algorithms/CS internals) and write relationships once at the deepest dotted path (`customer -> payments.api.auth_mw`). `rex-stage` rolls them up automatically across `C1 ↔ C2 ↔ C3`.
- **Attach real `source: "path/to/file:line"`** when explaining a codebase so clicking/pressing `Enter` on a leaf opens the inline syntax-highlighted C4 Code drawer.
- **Always include an interactive `flow` with `explain` + `inspect`**:
  - Every `step` must have a crisp 1–2 sentence `explain "..."` teaching *why* the step matters.
  - Use `inspect "State" { key: "old -> new" }` to show concrete memory, header, lock, or DB row transitions.
  - Use `send a -> b "payload"` (or `parallel { send ... }`) for animated packets and `mutate node [badge: "...", accent: emerald|amber|rose|cyan|violet]` for live state badges.
  - Use `drill_into <path>` and `ascend_to <path|root>` to choreograph animated 3-phase C4 portal dives.
  - Add a second `flow` block when comparing two approaches (e.g., *Optimistic vs Pessimistic Locking*) so the user can toggle with `f`.

## CLI Workflow

1. **Validate syntax & dotted paths**:
   ```sh
   rex-stage check /tmp/rex-stage/<slug>.c4stage --json
   ```
   Fix any reported `line`/`column` errors using the returned `suggestions`.
2. **Push to the user's Live Companion (or open a right split if none is active)**:
   ```sh
   rex-stage open /tmp/rex-stage/<slug>.c4stage --split right
   ```
   If the user already has `stage-dock` (`Alt+Cmd+D`) or `stage-float` (`Shift+Cmd+D`) open, `rex-stage open` hot-morphs the existing pane automatically without creating duplicate splits.
3. **Co-drive live during Q&A**:
   ```sh
   rex-stage flow step 2
   rex-stage drill payments.risk
   rex-stage ascend root
   ```
4. **Incremental surgical edits on existing architecture files**:
   ```sh
   rex-stage query arch.c4stage --scope payments --depth 2 --json
   rex-stage model upsert arch.c4stage payments.risk.cache --kind cache --label "Feature Cache" --tech "Redis"
   rex-stage model link arch.c4stage payments.risk.velocity -> payments.risk.cache "Lookup" --protocol "RESP"
   ```
5. **Reply concisely in chat**: 5–8 lines max (core mental model + 3 key takeaways + clickable `[<slug>.c4stage](file:///tmp/rex-stage/<slug>.c4stage)` link + reminder of `Space` Play, `←`/`→` Step, `Enter` Dive, `w` 120Hz window).
