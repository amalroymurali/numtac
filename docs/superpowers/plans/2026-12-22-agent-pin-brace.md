# Agent Pin Brace Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:executing-plans to implement this plan task-by-task.

**Goal:** Add the per-stage OpenCode pin with brace rim and scrollbar marker, plus the chapter breadcrumb in the title bar.

**Architecture:** A small reactive `agentPin` store holds per-stage offsets and the current viewport measurement. `QmdEditor` maps offsets through edits, renders the scrollbar pin, and publishes measurements on scroll/resize/edit. `AgentPinBrace` overlays the OpenCode pane edge in `StagePane`. The title bar reads `study.selected`.

**Tech Stack:** Svelte 5 runes, CodeMirror 6, TypeScript, Node/CDP QA.

**Spec:** `docs/superpowers/specs/2026-12-22-agent-pin-brace-and-titlebar-design.md`

## Global Constraints

- Pin stages: `scratchpad`, `results`, `present`, `draft`, `publish`.
- Brace and pin use the app accent colour and must never change OpenCode pane layout.
- Brace responds to scrolling; off-screen pin clamps to top/bottom with a direction arrow.

## Review Focus

- Pin offset stays attached to the same text after edits above it.
- Pin line off-screen above and below both update brace state and direction arrow.
- Clicking the scrollbar pin scrolls to the pin without moving the editor selection.
- Chapter breadcrumb updates when switching chapters and truncates long titles.

---

### Task 1: Pin store and editor marker

**Files:**
- Create: `src/lib/agentPin.svelte.ts`
- Modify: `src/lib/components/QmdEditor.svelte`
- Modify: `src/lib/components/ProseStage.svelte`
- Modify: `src/lib/components/StageWorkspace.svelte`

- [ ] Write `tools/qa-agent-pin.mjs` covering visible pin, scroll response, scrollbar click and pin move.
- [ ] Add the store, QmdEditor scrollbar marker/measurement and docbar pin control.
- [ ] Run `node tools/qa-agent-pin.mjs`, `npm run check`.

### Task 2: Brace overlay and title bar

**Files:**
- Create: `src/lib/components/AgentPinBrace.svelte`
- Modify: `src/lib/components/StagePane.svelte`
- Modify: `src/App.svelte`

- [ ] Add brace overlay to the OpenCode pane and rail pin glyph.
- [ ] Add chapter breadcrumb and left-corner title padding.
- [ ] Extend QA for brace state/geometry and chapter name; run all checks.
