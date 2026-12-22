# BillBoard Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Ship the chapter BillBoard canvas: signed card mandates through Decisions, enforcement in agents and runs, and a structured Svelte canvas.

**Architecture:** `billboard.qmd` is an optional chapter-root file holding sections and `.numtac-card` fenced divs. Signed `sign_card` / `retire_card` Decisions in `decisions.qmd` are the mandate source of truth. A Rust `mandates` module resolves active cards, compares values, scans prose and validates every sign/execute gate. A Svelte canvas reads `billboard_read` and drives add/edit/move/propose commands.

**Tech Stack:** Rust/Tauri commands, serde, HMAC decision log, Svelte 5 runes, TypeScript, CDP QA.

**Spec:** `docs/superpowers/specs/2026-12-22-billboard-design.md`

## Global Constraints

- Optional `billboard.qmd` must not make v1 chapters invalid.
- Card title and variable/value rows are locked; sections, layout, source notes and styling are display-only.
- Signing goes through Decisions with action `sign_card`; retirement through `retire_card`; agents never sign.
- Signed Decision rows are the enforced source of truth; the file can drift (`revising` / `stale` states).
- Human saves are not blocked; hard gates cover decisions, execution, app-mediated agent insertions and structured parameters.

## Review Focus

- A card edited between proposing and signing must not sign stale rows.
- Two signed cards assigning the same variable different values must not both become active.
- A signed card missing from `billboard.qmd` must remain visible/enforceable and restorable.
- Retiring, then re-signing a card, must resolve latest-wins from the log.
- A conflicting explicit assignment in a signed decision or agent insertion must be refused before writes/spawns.

---

### Task 1: BillBoard file model, comparison and mandate resolution

**Files:**
- Create: `src-tauri/src/billboard.rs`, `src-tauri/src/mandates.rs`
- Modify: `src-tauri/src/fs_guard.rs` (optional allowed `billboard.qmd`), `src-tauri/src/chapter_index.rs` (new chapter scaffold), `src-tauri/src/decision_log.rs` (transition keeps `### Values` in signed block), `src-tauri/src/lib.rs`

**Interfaces:**
- `billboard::{CardRow, RawCard, BillboardDoc, parse, render, find_card, add_card, update_card, remove_card, move_card, move_section, restore_card, read_view}`
- `mandates::{Mandate, Proposal, normalize_title, normalize_variable, value_equivalent, rows_equivalent, active_mandates, pending_proposals, validate_decision, validate_sign_transition, validate_edit, validate_execution, scan_text_conflicts, scan_stage_conflicts, validate_prose, prompt_block}`

- [ ] Write Rust tests for parsing/roundtrip, optional schema, card states, latest-wins, retire, comparison, conflict/insert gates, and transition values.
- [ ] Implement the modules and schema update; run `cargo test --lib --offline`.

### Task 2: Enforcement and agent context

**Files:**
- Modify: `src-tauri/src/decision_log.rs`, `src-tauri/src/agent_runner.rs`, `src-tauri/src/agent_bridge.rs`, `src-tauri/src/agent_live.rs`, `src-tauri/src/ssh_bridge.rs`, `src-tauri/src/insert_live.rs`, `src-tauri/src/opencode_web.rs`, `src-tauri/src/web_edit_audit.rs`

- [ ] Hook sign/edit/execute gates and lifecycle Decision edit lock.
- [ ] Inject mandates into spawned prompts and proxied OpenCode prompts; scan/refuse agent insertions.
- [ ] Add tests; run `cargo test --lib --offline`.

### Task 3: Commands, API and demo harness

**Files:**
- Modify: `src-tauri/src/commands.rs`, `src-tauri/src/lib.rs`, `src/lib/api.ts`, `src/demo.ts`
- Create: `src/lib/billboard.svelte.ts` (if shared store needed)

- [ ] Add `billboard_read/add/update/remove/restore/move/propose_sign/propose_retire/generate_card/mandates` commands.
- [ ] Mirror in `api.ts` and the demo mock with fixture board + decision-driven states.
- [ ] Run `cargo test --lib --offline`, `npm run check`.

### Task 4: Canvas UI and editor card composer

**Files:**
- Create: `src/lib/components/BillboardStage.svelte`, `BillboardCard.svelte`, `CardComposer.svelte`
- Modify: `src/lib/stages.ts`, `src/lib/ui.svelte.ts`, `src/lib/components/StagePane.svelte`, `src/lib/components/ProseStage.svelte`

- [ ] Add `billboard` stage/tab after ScratchPad and route to `BillboardStage`.
- [ ] Build sections, stateful cards, actions (draft/edit/revise/sign/retire/restore/move) and composer.
- [ ] Add “Card from selection” in Instruct/ScratchPad toolbar using `billboard_generate_card` then `CardComposer` → `billboard_add_card`.
- [ ] Add `tools/qa-billboard.mjs`; run it and `npm run check`.

### Task 5: Docs, full verification and build

- [ ] Update `docs/panels.md`, `docs/commands.md`, `docs/agent-bridge.md`.
- [ ] Run full `cargo test --lib --offline`, `npm run check`, relevant QA scripts.
- [ ] Commit, rebuild, reinstall/relaunch `NumTac v2`.
