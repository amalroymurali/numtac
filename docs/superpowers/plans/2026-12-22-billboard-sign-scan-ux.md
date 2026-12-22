# BillBoard Sign Scan UX Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Make BillBoard conflict scanning visibly active, deduplicated, and cached across proposal signing.

**Architecture:** Rust `scan_code_conflicts` gets an in-memory cache keyed by chapter, title, rows and a SHA-256 snapshot of `code/` files. The Svelte store tracks scan start time and exposes a shared `checkSign`; a `ScanBanner` component renders elapsed time in BillBoard and Decisions.

**Tech Stack:** Rust/Tauri, Svelte 5, Node CDP QA.

**Spec:** `docs/superpowers/specs/2026-12-22-billboard-sign-scan-ux-design.md`

## Global Constraints

- Cache only successful scan results; errors/timeouts are not cached.
- Cache key includes chapter path, card title, ordered rows and all `code/` file contents.
- Existing conflict semantics stay unchanged.

## Review Focus

- Double-clicking Sign starts exactly one scan.
- Changing code content invalidates the cache even if file size/mtime matches.
- Decisions sign flow shows the banner and reuses the cached scan.
- Demo harness stays compatible with existing BillBoard QA.

---

### Task 1: Backend code-scan cache

**Files:**
- Modify: `src-tauri/src/agent_bridge.rs`

**Interfaces:**
- Produces: `scan_code_conflicts_with(chapter, title, rows, run)` (private helper used by `scan_code_conflicts` and tests)

- [ ] **Step 1: Write failing tests** for cache reuse, code-content invalidation, row invalidation, and error non-caching in `agent_bridge.rs`.
- [ ] **Step 2: Run cargo test to verify failure** (`scan_code_conflicts_with` missing).
- [ ] **Step 3: Implement code file inventory refactor, SHA-256 snapshot, bounded cache and `scan_code_conflicts_with`; route `scan_code_conflicts` through it.**
- [ ] **Step 4: Run cargo test** — all tests pass.
- [ ] **Step 5: Commit.**

### Task 2: Scan banner and deduplication UI

**Files:**
- Create: `src/lib/components/ScanBanner.svelte`
- Modify: `src/lib/billboard.svelte.ts`
- Modify: `src/lib/components/BillboardStage.svelte`
- Modify: `src/lib/components/BillboardCard.svelte`
- Modify: `src/lib/components/DecisionsStage.svelte`
- Modify: `src/demo.ts`
- Create: `tools/qa-billboard-scan.mjs`

**Interfaces:**
- Produces: `billboard.checking`, `billboard.scanStartedAt`, `billboard.checkSign(chapterPath, title)`
- Consumes: Task 1 cache behavior

- [ ] **Step 1: Write failing QA script** `qa-billboard-scan.mjs` covering banner/elapsed, double-click single scan, Decisions banner, cache reuse, and disabled other Sign buttons.
- [ ] **Step 2: Run QA to verify failure.**
- [ ] **Step 3: Implement store state/guard, ScanBanner, card prop, stage wiring, Decisions wiring, demo delay/cache/count controls.**
- [ ] **Step 4: Run `npm run check` and QA script; verify existing BillBoard QA passes.**
- [ ] **Step 5: Commit.**
