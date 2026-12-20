---
name: visioner
description: Interactive GPU C4 Architecture, Visual Deep-Learning & Code-Spec engine (`visioner`) using `.vision` / `.c4stage` files inside Rex.
---

# Visioner — Interactive GPU C4, Learning & Code-Spec Engine

`visioner` renders hierarchical IcePanel-grade C1–C4 architecture diagrams with on-demand concept animations, expandable Deep-Dive notes, and deterministic architecture-to-code contract extraction (`visioner spec`).

Choose the workflow skill that matches the user's intent:

- **Client C4 Solution Architecture & Live Demos (`/vis`)** → read `~/.agents/skills/vis/SKILL.md` (`[mode: c4]`)
- **Concept & Repository Deep Learning (`/vis-learn`)** → read `~/.agents/skills/vis-learn/SKILL.md` (`[mode: learn]`)
- **Architecture-to-Code Implementation (`/vis-build`)** → read `~/.agents/skills/vis-build/SKILL.md` (`[mode: build]`)

---

## Core `.vision` / `.c4stage` Grammar

Both `.vision` and `.c4stage` files (as well as ```` ```vision ```` / ```` ```c4stage ```` Markdown blocks) are supported. Run `visioner schema` for a quick live cheat sheet.

```vision
workspace "Solution or Concept Title" [mode: c4] {
  notes "## Mental Model\nOptional workspace deep dive opened with `e`."

  actor customer "Customer" "Short 1-sentence role"
  external stripe "Stripe" "External payment processor"

  system commerce "Commerce Platform" "Core domain platform" {
    service api "Checkout API" "Validates cart and triggers payment" [tech: "Rust / Axum", status: proposed, source: "src/api.rs:12..48"] {
      notes "## Under the Hood\nDetailed explanation or design rationale shown in the Deep Dive drawer."
      component auth "JWT Guard" "Verifies Bearer tokens" [tech: "JWKS"]
    }
    database db "Orders DB" "Transactional order & outbox store" [tech: "PostgreSQL 17"]
    api -> db "TX: order + outbox" [protocol: "SQL"]
  }

  customer -> commerce.api.auth "POST /v1/orders" [protocol: "HTTPS"]
  commerce.api -> stripe "Capture PaymentIntent" [protocol: "HTTPS"]

  flow order_flow "1. Order Lifecycle" {
    step "1. Submit Order" {
      explain "Concise 1-2 sentence explanation displayed in the bottom story strip."
      source "src/api.rs:12..48"
      notes "## Trade-offs & Failure Modes\n- Idempotency key prevents double charges on retries."
      inspect "Request" {
        idempotency_key: "idem_981"
        status: "pending -> authorized"
      }
      level root
      focus customer, commerce
      send customer -> commerce "POST /v1/orders"
      mutate commerce [badge: "AUTHORIZED", accent: emerald]
    }
  }
}
```

### Purpose Modes (`[mode: c4 | learn | build]`)
- **`c4`** (`C4 Architect`): Clean IcePanel canvas for client demos and solution scaffolding; highlights `[status: proposed]` cards with emerald dashed borders and `[status: risk]` flags.
- **`learn`** (`Deep Learn`): Emphasizes `Deep Dive (e)` notes on workspaces, entities, and flow steps, plus `Notes` badges on annotated leaf cards.
- **`build`** (`Code Build`): Displays `Code Linked X/Y` readiness and `⚡ Spec` pills on unlinked leaf entities ready to scaffold into real repository code.

### Entity Lifecycle Statuses (`[status: ...]`)
- `existing` (default) — live production system or component.
- `proposed` — newly designed component (emerald dashed border + `Proposed` chip).
- `implemented` — built and verified (`Built` chip).
- `risk` — bottleneck, security risk, or deprecation candidate (coral `Risk` chip).

### Authoring Rules for Crisp, Zero-Overlap Visuals
1. **3–6 nodes per scope**; push detail into nested C2 containers and C3/C4 components.
2. **Short edge labels** (2–4 words) + `[protocol: "HTTPS"|"gRPC"|"Kafka"|"SQL"]`.
3. **Never write raw code walls inside cards** — link real files with `source: "path:start..end"` and put conceptual depth in `notes "..."`.
4. **Always validate before opening**: `visioner check <file> --json`.

---

## Essential CLI Reference

- **Fast structural repo scan (<50 ms, 0 LLM tokens)**: `visioner scan [repo] [--json] [--diff [rev]] [--emit-vision out.vision]`
- **Validate**: `visioner check <file.vision> --json`
- **Open / hot-reload in Rex right split**: `visioner open <file.vision> --purpose c4|learn|build --split right`
- **Switch live viewer mode**: `visioner purpose c4|learn|build`
- **Extract code-generation spec**: `visioner spec <file.vision> [entity_path] --json`
- **Live viewer status**: `visioner status --json`
- **Headless PNG verification**: `visioner verify <file.vision> --width 1280 --height 800 --snap /tmp/out.png`
- **Viewer keys**: `/` or `g` Switcher (type to filter, `Tab` switches Project / Library), `m` Mode (`C4`/`Learn`/`Build`), `e` Deep Dive Notes, `f` Flows picker, `c` Docked Live Step-to-Code Panel (syncs automatically as you step `←`/`→`/`Space`), `Enter` Dive / Code, `Backspace` Up, `t` Themes, `w` 120 Hz Metal window.
