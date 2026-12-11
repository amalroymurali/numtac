# Decision ledger — design

Date: 2026-12-11
Status: awaiting approval

## Intent

In a scientific-computing chapter a decision is an **engineering choice of a
value for a quantity**: `dx = 1.6 mm`, `fwh period = 16`, `domain length = 8π`.
Its attributes are **when** it was decided and **in what order**, plus the
answer it carries (signed, rejected, postponed). The current table lists
decisions as prose and the graph draws blocks in lanes; neither answers the
question the scientist actually has: *what is the current value of this
quantity, and how did it get there?*

## What the view must say

- **Quantities** — the variables a chapter decides, grouped by category.
- **Current value** — at any moment every quantity has a value. The ledger
  shows the value as of now, and can show the value as of a chosen time.
- **History** — every value that quantity has taken, newest first, each with
  its decision time, order, status and a link to the decision. A quantity is
  decided several times, from different opinions, until one value is final.
- **Types** — decision vs surprise, and the decision status.
- **Timeline and order** — every entry carries its decision time and its
  position in the append-only log.
- **Connections** — histories are sometimes connected: the quantities that one
  decision set together are linked at that moment.

## Where the values come from: an agent, not the author

The scientist maintains only the decisions table, as today: What, Why, Details,
action. They do **not** write `### Values` by hand.

An **index agent** reads the log and infers, for every block, the quantities it
decided and their values — and, where the prose supports it, which quantities a
value depends on. The ledger is a view over that inferred index.

- **Explicit wins.** If a block already carries a `### Values` section, those
  pairs are used verbatim and the agent is not asked about that block. The
  section stays supported, it is simply optional.
- **The log is untouched.** The index is a cache in the app's data directory,
  keyed by the chapter and the log fingerprint, with one entry per block. It is
  rebuildable at any time; the decisions table remains the only source of truth.
- **Incremental.** A re-index only asks the agent about blocks that are new or
  whose text changed, so the usual case is one cheap call for the last few
  decisions.
- **Explicit, never silent.** The ledger shows *Index with the agent* when there
  is no index, and *Re-index (N new)* when the log moved. Nothing spends a model
  call on its own.
- **Inferred is marked.** A value or link the agent inferred is drawn as
  inferred (muted, `~`), distinct from the facts the log proves (a `### Values`
  pair, or two quantities one block set together). The UI never presents an
  inference as a recorded decision.

The agent answers per block with JSON: `{ "values": [{ "name", "value" }],
"dependsOn": ["other.quantity"] }`. It is asked to return `[]` when the block
decided no quantity (a pure action), and to reuse an existing parameter name
when the prose refers to one, so the ledger does not fragment.

## The index (the real deliverable)

The view is a consumer. The thing that must exist is an **index of every
parameter**, built from any decisions table:

- Input: the parsed blocks of a `decisions.qmd` (or any decision table), in
  file order, plus the inferred pairs for the blocks that have no explicit
  values.
- Output, per parameter: every value it has taken, each with its **value**,
  **decision time**, **order in the log**, **status**, the decision id, and the
  block's What/Why/Details.
- **Current value** = the last entry with a decided status (SIGNED / EXECUTED);
  proposals that are not signed are kept apart as pending opinions.
- **Value as of** an order position = the last decided entry at or before it.
  Order, not a parsed date, is the tie-break: the log is append-only, so file
  position is the true sequence and survives equal or missing timestamps.
- **Connections** = entries that share a decision id (set together).
- It is a pure function of the blocks, so it works on any chapter's table and
  is unit-testable without a UI.

A Tauri command returns the index for a chapter; the ledger queries it.

## Model

A decision block may carry **zero or more `(quantity, value)` pairs**.

- One pair is the common case.
- A run configuration may set several (`mesh.dx`, `mesh.y_plus`, `run.nodes`).
- An action with no value (`Rerun the sweep`) has none: it stays in the
  chronological table and in the ledger's timeline but is not a quantity row.

A quantity's name is dotted: `mesh.dx`, `recording.fwh_period`. The segment
before the first dot is its **category**, so grouping needs no extra field.

A quantity is therefore a **step function of time**: the value it holds between
two decisions. `As of` a time, the ledger is the full state of the chapter —
every quantity with the value it held then. Several proposals for the same
quantity at the same time are different opinions; none of them is the value
until one is signed.

**Connections** come from the decision itself: every quantity in one block's
`### Values` section changed together at that moment. That is a fact in the
log, not a guess. The ledger marks it (`changed with: mesh.y_plus, run.nodes`)
and links the histories; nothing else is inferred.

## Log syntax

Appended to a decision block, only when present:

```
### Values
- mesh.dx = 1.6 mm
- mesh.y_plus = 0.6
```

`- name = value` per line, first `=` splits. It sits after `### Details`, reads
naturally in the markdown, and leaves old blocks untouched.

## Signature

The canonical payload gains the rendered Values section **only when it is
non-empty**, exactly like Details: blocks written before this change keep a
byte-identical payload and every existing signature still verifies. Removing a
signed value breaks the signature.

## Entry

- **ScratchPad draft** gains a `### Values` section in the template.
- **Composer** gains a Quantity field and a Value field (the common single
  pair); several pairs are written one per line in a small Values editor.
- **Push as proposal** parses the section into the block.

## The view

`Table | Ledger` replaces `Table | Graph`. The ledger is read-only:

```
GEOMETRY                                      3 quantities
  domain length    8π           04 Dec 09:54  SIGNED   ▸ 2 values
  clip x           1.600000 m   09 Dec 22:34  SIGNED   ▸ 3 values

MESH                                          3 quantities
  dx               1.6 mm       11 Dec 12:33  PROPOSED ▸ 1 value
  y+               0.6          10 Dec 14:44  SIGNED   ▸ 2 values
```

- One row per quantity, groups by category, rows sorted by most recent
  decision.
- The value shown is the value **as of now**: the latest decided block. A newer
  unsigned proposal is shown as `proposed: …` beside it (several are counted),
  never as the current value.
- An **As of** control (a time scrubber) rewinds the whole ledger to the state
  at that moment, so "what was the mesh when we ran the gate" is answerable.
- Expanding a row lists its values newest first with time, order, status and
  the decision's What; clicking one opens the existing viewer. The values a
  block set together are listed with it, and each is marked in its own row.
- A quantity whose values were all rejected falls back to the previous decided
  value and says so.

## Non-goals

- No inferred semantic relations ("dx forces y+"). The only connections are
  the two the log proves: the same quantity over time, and quantities set by
  one decision.
- No editing of values outside the normal edit path.
- The chronological table and the append-only log stay as they are.

## Compatibility

Every existing decision keeps working: no values means no ledger row, and the
table shows it exactly as today.
