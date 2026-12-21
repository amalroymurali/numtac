# Editor paper background — design

## Intent

Let the NumTacStudio source editor wear the same paper surface as the
CERFACS notebook template, and let the scientist choose that surface in
Preferences.

## Source asset

The CERFACS notebook template defines its paper look in
`~/Workspace/COLIBRI/Presentations/src/templates/quarto-cerfacs-notebook/_common/notebook.css`:

- `--cq-paper: #f9f4e2` — warm page tint.
- `--cq-grain` — an 80 px seamless PNG grain tile (black and white at up to
  10 % alpha), inlined as a data URI so WebKit rasterises it reliably.

The grain PNG is copied out of that data URI into the app as a bundled asset.

## Design

- Add **Background** under Preferences → Editor, with two choices:
  - **Palette** — the current solid palette background (default).
  - **Paper** — `#f9f4e2` with the 80 px grain tile repeated over it.
- The choice is stored with the other editor preferences in `localStorage`,
  and “Reset editor” / “Restore defaults” return it to **Palette**.
- Apply the background only to the CodeMirror editor host and editor surface.
  Text, selection, cursor and active-line colours continue to come from the
  selected palette; the preview pane and the rest of the app are unchanged.
- If the palette is dark, the paper background still wins when selected; the
  user can switch the palette back to Light or Sepia for dark text on paper.

## Alternatives considered

- **CSS-only generated noise (SVG filter)** — rejected: WebKit does not
  rasterise `feTurbulence` in a CSS background, which is why the CERFACS
  template inlines a PNG tile.
- **Apply the paper as a new palette** — rejected: background texture is
  independent of syntax/text colours; a separate Background control keeps the
  existing palette choices usable.

## Size

Small change: one bundled image asset, a preference field and two CSS rules.
