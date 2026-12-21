# Plot destinations and Results outline design

## Intent

Plots have three visual destinations — presentation slide, screen, and PDF —
but publication quality is the primary contract. Every destination attempt has
an ordered fallback chain that ends at the publication-quality artifact.

Results no longer needs a separate Provenance panel. Figures belong in the
document outline tree at their actual document position, marked as an image or
plot and clickable to jump to their source.

## Destinations

- **Publication (canonical):** A4 with 16 mm notebook margins, text width
  178 mm, plot width 0.8 × text width = 142.4 mm (≈538 CSS px), plot-area
  aspect `h/w = 0.618`, print typography from the base profile. The QMD's
  existing `plots/foo.html` path is the publication artifact, so fallback is
  always available and existing documents stay valid.
- **Slide:** existing resolution profiles (`res1280x720`, `res2560x1440`).
- **Screen:** viewport profile when available, otherwise slide profile.

Optional artifacts live beside the publication file:

- `plots/foo.screen.html`
- `plots/foo.slide.html`
- `plots/foo.pdf` (for export; HTML display falls back to publication)

## Fallback chains

- screen → `foo.screen.html` → `foo.slide.html` → `foo.html`
- slide → `foo.slide.html` → `foo.html`
- pdf → `foo.pdf` → `foo.html`

Variants are usable only when they exist, are non-empty, and are not older than
the publication artifact. Publication is mandatory; a missing publication
artifact is an error.

## Template API

`_destinations.py` in the Bokeh templates owns publication geometry, destination
profiles, artifact paths, fallback resolution, and a `render_destinations`
helper that renders publication first and records failed derivative attempts as
fallback entries in a sidecar manifest (`foo.plot.json`).

## Display resolver

`resolve_plot_artifact(chapter_path, name, destination)` returns the chosen
artifact, its resolved destination, whether it fell back, and its dimensions.
NumTac's live editor and markdown preview request the screen artifact, swap the
iframe to it asynchronously, and keep the publication iframe if resolution or
load fails.

## Results outline

Remove the Results editor split and Provenance panel. Extend outline nodes with
figure entries parsed from Markdown images and raw plot iframes. Figures sit
under the nearest preceding heading in document order with a plot/image glyph
and caption/filename, and clicking one selects its source line.
