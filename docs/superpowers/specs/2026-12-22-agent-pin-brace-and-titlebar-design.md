# Agent pin brace and title-bar chapter design

## Intent

Give the shared OpenCode agent a visible per-stage pin in the live editor:
a curly-brace rim on the OpenCode pane and a pin mark in the editor scrollbar.
The pin must track the pinned line as the editor scrolls. Also show the selected
chapter in the top title bar alongside the study, starting from the left corner.

## Agent pin

- One in-memory anchor per chapter path + stage (`scratchpad`, `results`,
  `present`, `draft`, `publish`), stored as a character offset so edits before
  the pin move it via CodeMirror's change mapping.
- New pins start at the end of the stage document. A `✦` button in the docbar
  (and Option-click on a line) moves the pin to the cursor/click.
- The editor draws a `✦` button in the right scrollbar track at the pin's
  document position; clicking it scrolls the pin line to the centre without
  moving the cursor. Its tooltip names the file and 1-based line.
- `AgentPinBrace` overlays the OpenCode pane's left edge with a thin curly brace
  whose point tracks the pinned line's viewport Y, clamped inside the pane. When
  the line is above/below the viewport the point sticks to the top/bottom and
  shows `▲`/`▼`.
- A collapsed OpenCode rail shows a small `✦` indicator while a pin is active.
- Scroll, resize, document edit and pin move all recompute the view via a
  requestAnimationFrame-batched measurement.

## Title bar

- Brand breadcrumb becomes `NumTacStudio / <study> / <chapter title or id>`.
- The title bar's left padding shrinks to the normal 0.85rem so the breadcrumb
  starts at the left corner.
