# NumTacStudio Startup Flashcard Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Show a branded startup flashcard with the rocket illustration and author/licence line when NumTacStudio opens.

**Architecture:** The startup card is static markup and inline CSS in `index.html` so it paints before the JavaScript bundle; `main.ts` fades it out after the app mounts, with an inline failsafe timeout. The image lives in `public/`, and the licence is added at the project root.

**Tech Stack:** Tauri v2, Vite, HTML/CSS, TypeScript, Node QA script.

**Spec:** `docs/superpowers/specs/2026-12-22-startup-flashcard-design.md`

## Global Constraints

- Author text exactly: `A. R. Murali`.
- Licence line exactly: `© 2026 A. R. Murali · Open source under the MIT License`.
- Image source: `~/Downloads/Gemini_Generated_Image_d9e3769cb4b78b48.jpeg`.
- Do not modify `demo.html` or introduce a splash there.
- No new dependencies.

## Review Focus

- If module loading fails before `main.ts` runs, the splash must still leave — covered by an inline failsafe timeout.
- A missing image must not leave an empty box without accessible text — image has `alt="NumTacStudio rocket illustration"`.
- `prefers-reduced-motion` must skip animations — smoke check via CSS declaration.
- Narrow windows must fit the card and wrap the licence line — CSS uses `min(62vmin, 440px)` and centered wrapping text.
- QA navigations to `demo.html` must not show or block on the splash — asserted in the QA script.

---

### Task 1: License and splash asset

**Files:**
- Create: `LICENSE`
- Create: `public/startup-card.jpg` (copied from `~/Downloads/Gemini_Generated_Image_d9e3769cb4b78b48.jpeg`)
- Modify: `package.json` (add `"license": "MIT"`)
- Modify: `src-tauri/Cargo.toml` (add `license = "MIT"`)

**Interfaces:**
- Consumes: none
- Produces: `/startup-card.jpg` static asset; MIT licence metadata

- [ ] **Step 1: Copy the image into `public/`**

```bash
cp ~/Downloads/Gemini_Generated_Image_d9e3769cb4b78b48.jpeg public/startup-card.jpg
```

- [ ] **Step 2: Add the MIT `LICENSE` file at the repository root**

Use the standard MIT text with `Copyright (c) 2026 A. R. Murali`.

- [ ] **Step 3: Add licence metadata**

Add `"license": "MIT"` to `package.json` and `license = "MIT"` to `src-tauri/Cargo.toml`.

- [ ] **Step 4: Verify files**

Run: `file public/startup-card.jpg && head -3 LICENSE && grep -n '"license"' package.json && grep -n '^license' src-tauri/Cargo.toml`
Expected: JPEG data shown, MIT copyright line present, both metadata entries found.

- [ ] **Step 5: Commit**

```bash
git add LICENSE public/startup-card.jpg package.json src-tauri/Cargo.toml
git commit -m "chore: add NumTacStudio startup flashcard asset and MIT licence"
```

### Task 2: Startup splash markup, dismissal and QA

**Files:**
- Modify: `index.html` (add `#startup-splash` markup, inline styles, failsafe script)
- Modify: `src/main.ts` (dismiss the splash after mount)
- Create: `tools/qa-startup-splash.mjs`

**Interfaces:**
- Consumes: `/startup-card.jpg` from Task 1
- Produces: `#startup-splash` element that disappears after startup

- [ ] **Step 1: Write the failing QA script**

Create `tools/qa-startup-splash.mjs` following the existing QA scripts' CDP pattern (connect to `http://127.0.0.1:9222`, `QA_BASE` default `http://localhost:1420`). It must assert:

1. Navigating to `${base}/` shows `#startup-splash` with visible image `img[src="/startup-card.jpg"]` (`naturalWidth > 0`) and text containing `© 2026 A. R. Murali` and `Open source under the MIT License`.
2. The element is removed within 5 seconds of navigation.
3. Navigating to `${base}/demo.html?chapter=chapter-01&stage=instruct` has no `#startup-splash`.

- [ ] **Step 2: Run the QA script to verify it fails**

Run: `node tools/qa-startup-splash.mjs`
Expected: FAIL because `#startup-splash` does not exist.

- [ ] **Step 3: Add splash markup, styles and failsafe to `index.html`**

Inside `<body>` before `<div id="app">`, add `#startup-splash` containing the rocket image, `NumTacStudio` wordmark and exact licence line `© 2026 A. R. Murali · Open source under the MIT License`. Inline `<style>` in `<head>`: fixed full-window dark navy overlay, centered column, image card `width: min(62vmin, 440px)` with rounded corners/shadow, text colors, fade transition, `@media (prefers-reduced-motion: reduce)` disabling animation/transition. Add an inline `<script>` failsafe that removes `#startup-splash` after 4000 ms if still present.

- [ ] **Step 4: Dismiss the splash from `main.ts`**

After `mount(App, { target })`, define/execute dismissal logic: wait for `window` load (or immediately if already loaded) and until at least 1200 ms have elapsed since module start, add class `is-leaving` to `#startup-splash`, then remove it after 400 ms. Guard against a missing element.

- [ ] **Step 5: Run the QA script to verify it passes**

Run: `node tools/qa-startup-splash.mjs`
Expected: PASS with all three assertions and screenshot path.

- [ ] **Step 6: Run type check**

Run: `npm run check`
Expected: 0 errors and 0 warnings.

- [ ] **Step 7: Commit**

```bash
git add index.html src/main.ts tools/qa-startup-splash.mjs
git commit -m "feat: add startup flashcard to NumTacStudio"
```
