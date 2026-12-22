# NumTacStudio Startup Flashcard Design

## Intent

When NumTacStudio opens, show a brief branded startup flashcard using the latest
NumTacStudio rocket illustration, with the author and open-source licence shown
under it. The scientist sees a finished, intentional launch surface instead of
an empty WebView while the app boots.

## Goals

- Display the 2048×2048 Gemini rocket illustration
  (`~/Downloads/Gemini_Generated_Image_d9e3769cb4b78b48.jpeg`) as the startup
  flashcard.
- Show the author and licence line: `© 2026 A. R. Murali · Open source under
  the MIT License`.
- Show the flashcard immediately on the desktop app startup page, keep it
  visible for a few seconds (~3 s) while the app mounts, then fade it out
  smoothly.
- Include a **Don't show again** checkbox persisted in
  `localStorage` (`numtac.splashDontShow`); when checked, future launches skip
  the splash before first paint.
- Add the MIT `LICENSE` file and licence metadata to the project.
- Leave `demo.html` and the QA harness untouched.

## Non-goals

- No separate native Tauri splash window.
- No splash on every study open, reload, or panel switch.
- No new dependencies.

## Constraints

- Author display name is exact: `A. R. Murali`.
- Licence is exact: MIT License, copyright `2026 A. R. Murali`.
- The splash must not depend on the Svelte bundle loading before it paints.
- Respect `prefers-reduced-motion`.
- Existing QA scripts navigate to `demo.html`; they must stay unaffected.

## Approaches

1. **Inline startup markup in `index.html`, dismissed from `main.ts`
   (chosen).** The card is present in the initial HTML and CSS, so it paints
   before the WebView finishes loading JavaScript; `main.ts` fades it once the
   app has mounted and a minimum display time has elapsed. A small inline
   failsafe removes it if module loading fails. `demo.html` has its own entry
   page, so QA is unaffected.
2. **A Svelte splash component.** Easier to theme, but it cannot appear until
   Svelte and the app bundle have loaded, leaving the exact blank-startup gap
   the flashcard is meant to cover.
3. **A second native Tauri splash window.** Shows earliest, but requires window
   orchestration, positioning and closing logic far beyond this small feature.

## Design

- Copy the source image to `public/startup-card.jpg`; Vite bundles it into the
  app and serves it at `/startup-card.jpg`.
- Add `#startup-splash` markup and inline styles to `index.html`: full-window
  dark navy (`#0a1626`) backdrop, centered illustration card with rounded
  corners and soft shadow, `NumTacStudio` wordmark, and the author/licence line.
- In `main.ts`, after mounting the app, dismiss the splash after a minimum
  visible duration (3 s) with a fade (~450 ms). An inline failsafe in
  `index.html` removes the splash after 6 s if module loading fails.
- The checkbox binds to `numtac.splashDontShow`; a tiny head script adds
  `html.splash-skip` before paint so a saved skip never flashes the card.
- Add `LICENSE` at the repository root with the standard MIT text, and add
  `"license": "MIT"` to `package.json` and `license = "MIT"` to
  `src-tauri/Cargo.toml`.
- Add `tools/qa-startup-splash.mjs` to verify the image and text appear on the
  main startup page, fade out, and never appear on `demo.html`.
