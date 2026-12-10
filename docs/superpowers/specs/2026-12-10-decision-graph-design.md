# Decision graph — design

**Date:** 2026-12-10
**Status:** approved
**Scope:** small change — one component, one toggle, a demo fixture, one QA script.

## Intent

The Decisions panel lists blocks in a table. The log is append-only and keeps a
decision's `id` across edits and status changes, so its history is already
linear and ordered. This change draws that history: a read-only graph with time
flowing down the page, so a scientist can see which proposal became signed,
which was executed, which was rejected and which revision superseded which.

It is a **visualisation of the existing model**. No new fields, no schema
change, no signature change, nothing re-signed.

## Goals

- A `Table | Graph` toggle in the Decisions panel header.
- Top-down layout: older at the top, newer below, one lane per decision `id`.
- Nodes coloured by status; the last block of an id is the current state, the
  earlier ones are muted as superseded history.
- Edges join consecutive blocks of the same id, labelled with what happened
  (`signed`, `revised`, `executed`, `rejected`, `postponed`).
- Click a node → the existing decision viewer popup.

## Non-goals

- Cross-decision edges (`motivated_by`, `depends_on`, `refutes`, `supports`).
  Those need declared links; the additive route is a `### Link` block appended
  under a decision, which is a later decision and not part of this change.
- Contradiction detection.
- Editing from the graph.
- Zoom/pan controls.

## Constraints

- Read-only: the graph never writes.
- No new dependency: the SVG is hand-drawn in the component.
- Blocks without `### What` fall back to `action`, exactly like the table.
- The running app is not rebuilt or relaunched for this change; it ships with
  the v2 build.

## Approach

Chosen: **lifecycle graph from the existing log**. The two alternatives were a
radial mindmap (cannot draw a cycle, and the user asked for a top-down time
arrow with visible connections) and a declared-dependency graph (needs a new
signed field and re-signing — deferred, see Non-goals).

## Design

**Files:** `src/lib/components/DecisionGraph.svelte` (new),
`src/lib/components/DecisionsStage.svelte` (toggle + mount),
`src/demo.ts` (fixture already has repeated ids), `tools/qa-decision-graph.mjs`
(new), `docs/panels.md`.

**Data.** The component takes the same `Decision[]` the table renders. Group by
`id`, order each group by timestamp (falling back to block order), last block
is current.

**Layout.** `y` from the block's timestamp (equal steps when timestamps are
missing or equal), `x` from the lane index. Lanes ordered by first appearance.
Each node is a rounded rectangle with the short id, the status and one line of
`what ?? action ?? heading`. Consecutive blocks in a lane are joined by a
vertical cubic curve; the edge label sits beside it.

**Interaction.** Click → `viewingId = item.id`, reusing the viewer already in
`DecisionsStage`. No hover state beyond a cursor.

**Overflow.** The SVG fits the panel width; if it is taller than the panel it
scrolls vertically.

## Left to the builder

- Exact node width/height, font sizes, lane spacing and label placement.
- Whether an edge label is always shown or only on the current lane.
- Whether a long `what` wraps to two lines or truncates with the full text in
  the viewer.
