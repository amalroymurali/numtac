# BillBoard design

## Intent

BillBoard is a chapter-specific panel of **cards**. A card holds a named group
of one or more `variable = value` rows, extracted from Instruct or ScratchPad
prose by an agent or created directly. Cards sit in sections on one structured
canvas rendered by the app.

Only the card's **title and variable/value rows** are locked when signed. Its
section, placement, display style, source note and everything else about how
the BillBoard renders it stay free.

A card becomes a mandate for agents and executions only through a signed
Decision. A card that is merely on the BillBoard is an unsigned draft and has
no authority.

## Goals

- A visually strong, technically precise BillBoard canvas: sections, cards,
  tabular values, clear signed seal versus draft state.
- A card can be generated from selected prose in Instruct or ScratchPad and
  added to the BillBoard by the agent; the user confirms the draft card.
- Signing a card is a Decision: the user signs a `sign_card` Decision that
  names the card's title and carries its rows. An existing, already-signed
  Decision path and signature scheme is reused.
- Active signed cards are enforced, not merely suggested:
  - included as absolute mandates in every agent brief and OpenCode prompt;
  - conflicting decision signatures are refused;
  - conflicting run/execute requests are refused before spawning;
  - explicit conflicting assignments in app-mediated agent insertions are
    refused before they reach the buffer.
- Human-readable storage and history: `billboard.qmd` in the chapter folder
  and normal Decision blocks in `decisions.qmd`.

## Non-goals

- Rendering BillBoard through Quarto. The structured Svelte canvas is the first
  implementation; the stored format stays Quarto-friendly so a rendered canvas
  can be added later without changing card data or signatures.
- Letting an agent sign cards. Agents may draft cards only.
- Replacing the Decisions panel or the parameter ledger.
- Blocking arbitrary prose written directly to disk by the shared OpenCode
  session's edit tool. That needs a gated write tool and is a separate change;
  §Enforcement states exactly what is guaranteed.

## Decisions already made

- **Structured app canvas first.** BillBoard parses structured data and draws
  cards in Svelte, rather than rendering a Quarto HTML canvas.
- **Card granularity.** A card is a multi-variable group; it may contain one
  row. Its rows are an ordered list of `variable` and `value` strings; units
  live in the value string (`1.0 mm`).
- **Signing via Decision.** There is no separate card signature type. A signed
  Decision with action `sign_card` is the mandate.
- **Title is the visible identity.** The card's user-defined title is how the
  Decision names it. Arcane Decision ids are internal links only and never
  shown as the card identifier.
- **Only variables and values are locked.** Layout, sections, source notes
  and styling are not part of the signed payload.

## Storage

### `billboard.qmd`

`billboard.qmd` is an **optional** chapter-root file. It is added to the
allowed entries in `fs_guard` but is **not** added to the required files in
`CHAPTER_FILES`, so existing v1 chapters still validate and v2 stays a superset.
New chapters created by v2 include an empty BillBoard file; old chapters create
it on first card write.

Format (Quarto-friendly fenced divs and pipe tables):

```markdown
# BillBoard

## Domain baseline

::: {.numtac-card}
### Domain baseline

| Variable | Value |
| --- | --- |
| Re_tau | 180 |
| domain.length | 25 mm |

Source: instruct.qmd:14
:::

## Mesh

::: {.numtac-card}
### Mesh baseline

| Variable | Value |
| --- | --- |
| mesh.dx | 1.0 mm |
:::
```

- `##` headings are BillBoard **sections**. Section order is display layout.
- Each `::: {.numtac-card}` fenced div is a card. The first `###` heading is
  the card title; the first pipe table is its rows (`Variable`, `Value`).
- `Source:` and any other prose inside the card are display metadata, not
  signed data. Missing table or empty card is a parse error shown on that
  card, not a chapter failure.
- Card titles are unique per chapter using the title identity in §Comparison
  rules. Duplicate titles are flagged and cannot be signed.
- Parsing is strict per card and tolerant per file: malformed card blocks are
  reported in the UI and preserved on write; valid cards still show.
- Writes go through a backend command using atomic replace, preserving unknown
  prose/sections. Only the app writes `billboard.qmd`; the shared OpenCode
  profile continues to deny root-file writes, keeping signed card display data
  out of the agent's reach. Agents author cards through the app command below.

### Mandates in `decisions.qmd`

A `sign_card` Decision is proposed with:

- action: `sign_card`
- parameters JSON: `{"card":"Domain baseline"}` (no section, source or styling)
- `### What`: `Sign BillBoard card "Domain baseline"`
- `### Values`: the card rows in order, using the existing
  `ValuePair { name, value }` shape.

The existing `canonical_v2` signature already covers action, parameters and
values, so the Decision signature locks the card title and rows with no
signature-format change. Signing uses the existing proposed → signed Decision
transition, validation and append-only log.

Lifecycle actions (both signed Decisions):

- `sign_card`: makes the rows active for that title; a newer signed `sign_card`
  for the same title supersedes the older one.
- `retire_card`: parameters `{"card":"..."}`; retires the mandate for that
  title. A retired card can be edited or removed freely.

Active mandate resolution:

1. Collect all blocks with a verified signature whose action is `sign_card` or
   `retire_card` and whose parameters parse to a card title.
2. For each title, the latest signed block wins (log order; signed-at/time).
3. If it is `sign_card`, its `### Values` rows are the mandate for that title.
   If `retire_card`, there is no mandate.
4. Signed Decision rows, never the current BillBoard file, are the enforced
   values.

### Card states

`billboard_read` resolves each card (and each active mandate) into one state:

- **signed:** active mandate exists and file rows are equivalent to its rows,
  with no pending revision.
- **revising:** active mandate exists, file rows differ, and the newest
  matching unsigned `PROPOSED` `sign_card` Decision for the title has values
  equivalent to the file rows. The canvas shows both sets: "in force" signed
  rows (enforced) and "proposed" rows awaiting signature.
- **stale:** active mandate exists, file rows differ, and no matching unsigned
  sign proposal exists (external edit, rejected/deleted proposal, or user
  edited again after proposing). Signed values stay enforced; actions are
  Restore signed values, Revise & sign, Retire.
- **retiring:** active mandate exists and a matching unsigned `retire_card`
  proposal exists; the mandate stays enforced until signed.
- **awaiting signature:** no active mandate, and a matching unsigned
  `sign_card` proposal exists for the card's current file rows.
- **retired:** newest signed lifecycle Decision for the title is `retire_card`;
  the card is ordinary board data again and can be edited or removed.
- **draft:** none of the above; unsigned card, no authority.
- **missing:** an active mandate has no matching card in `billboard.qmd`
  (deleted block, renamed/deleted file, absent optional file). `billboard_read`
  synthesises a placeholder card for it in a top "Signed mandates not on board"
  section with state `missing` and actions Restore card (writes the signed rows
  back into a Recovered section), Revise & sign, Retire. A mandate is therefore
  always visible and manageable even if the file loses the card.

### Proposal drift and revisions

- `billboard_propose_sign` snapshots the card's current ordered rows into the
  proposed Decision's `### Values`.
- Signing that proposal (`transition` to `SIGNED`) re-reads the card from
  `billboard.qmd` and requires the card to still exist under the same normalized
  title with the same ordered variable keys and equivalent values. If it
  drifted, deleted or was renamed, signing is refused with code `cardChanged`
  and `decisions.qmd` is left untouched; the unsigned proposal still exists and
  can be deleted, and BillBoard shows it as out of date. Signing `retire_card`
  requires the title to still have an active mandate, otherwise `cardChanged`.
- Editing a signed card is an explicit Revise action: the new rows are written
  to `billboard.qmd` under the same title and a new `sign_card` Decision is
  proposed. The old signed Decision remains the enforced mandate until the new
  one is signed, and the card shows `revising` while the proposal matches the
  file rows. If the proposal is rejected, deleted or its rows no longer match
  the file, the card falls back to `stale` and the user can Restore or propose
  again. `billboard_update_card` always writes the file rows; it is allowed for
  drafts and explicit revision (including stale cards), never changes the
  mandate, and refuses editing rows of a `signed` card without the Revise
  action.
- Proposing or signing `sign_card` runs a blocking conflict scan
  (`billboard_check_sign`): deterministic prose assignments in the current
  stage files plus a read-only agent scan of `code/` for semantic conflicts.
  For the append-only ScratchPad only each variable's latest explicit
  assignment counts, so superseded history never blocks a card; symbolic
  definitions (for example `Re_tau = u_\tau \delta / \nu`) are not value
  conflicts. Successful code scans are cached in memory by chapter, title,
  rows and a content snapshot of `code/`; any code or row edit invalidates the
  cache, and errors are never cached. Conflicted cards are not proposed or
  signed. Instead the app writes a prefilled `## Decision draft` into the
  ScratchPad (`Resolve BillBoard conflicts for "<card>"`); the scientist pushes and signs
  it, the build agent applies the resolving edit under that decision, and a
  clean re-scan afterward is enough to propose/sign the card (no backend link
  to the resolution decision is required).
- Card rows hold **values only**: formulas, expressions, equations and
  derivations are refused on add/edit/revise and propose/sign (`formulaValue`);
  a short parenthetical note is allowed (`72.0022 Hz (target 72 Hz)` passes,
  `50 Dj = 2.5 m` fails).

Signed decisions cannot be deleted (`delete_unsigned` already refuses them).
Editing needs care: today `edit_decision_full` removes every block for an id
and appends one fresh unsigned `PROPOSED` block, clearing the signature; that
is allowed for ordinary decisions before execution. For the mandate lifecycle
actions (`sign_card` and `retire_card`) editing would erase the signed block the
mandate depends on. Therefore:

- `decision_log::edit_decision_full` (and the Tauri edit command) refuses to
  edit any decision whose blocks carry action `sign_card` or `retire_card`,
  with error code `mandateDecisionLocked`. An unsigned lifecycle proposal is
  changed by deleting it (`delete_unsigned`, already allowed) and proposing
  again from BillBoard, not by editing its action or values.
- `DecisionsStage` hides Edit for those decisions; the only changes are a new
  Revise & sign or Retire proposal from BillBoard.
- Ordinary decisions keep their existing edit behaviour unchanged.

The existing parameter ledger will also include `sign_card` values as signed
values; this is desirable and no special hiding is required.

### Comparison rules

One shared comparator drives every gate and the prose scanner.

- **Card title identity:** trim, collapse internal whitespace, Unicode
  lowercase. Display keeps the user's original spelling. Duplicate titles are
  refused by this key.
- **Variable name key:** trim; strip matching enclosing `$`, backticks or
  asterisks; convert common LaTeX Greek commands to ASCII (`\tau` → `tau`,
  `\nu` → `nu`, `\delta` → `delta`, etc.); drop `{}` and whitespace around `_`;
  lowercase. Two names are the same variable when their keys are equal.
  `Re_tau`, `$Re_\tau$` and `re_tau` therefore all match. Dots are significant:
  `domain.length` is not `length`.
- **Value equivalence:** trim, collapse whitespace, normalise U+2212 to `-`,
  `π` to `pi`. If both values parse as an optional sign, decimal/scientific
  number and trailing unit, they are equivalent when the numbers are equal
  within `1e-12` relative tolerance and the trailing unit strings (whitespace
  collapsed, case-sensitive) are equal. `180` and `180.0`, `1.0 mm` and
  `1 mm`, `8pi` and `8π` are equivalent. Different units are never converted:
  `25 mm` conflicts with `0.025 m`. Non-numeric values compare as trimmed,
  lowercased, whitespace-collapsed strings.
- **Different value** means `!value_equivalent`.

### Parameters and prose comparison

- `parameters` is parsed as JSON when possible. The gate walks objects and
  arrays recursively. At any depth, an object key whose variable key matches an
  active card variable and whose value is a string, number or boolean is
  compared to the card value with value equivalence (numbers stringified
  plainly). Arrays and nested objects are recursed into; no key is reserved, so
  runner fields like `command`, `args`, `task` only matter when they match a
  card variable name. Non-object or non-JSON parameters are treated as text
  for the prose scanner only.
- `### Values` rows match by variable key and compare by value equivalence.
- The **prose scanner** is deterministic and covers explicit assignment forms
  only: `name = value`, `name := value`, `name → value`, `name is set to value`
  and Markdown table rows `| name | value |`, tolerant of enclosing `$`,
  backticks or bold around the name/value and varied spacing. It matches the
  card variable's raw spelling and its LaTeX/subscript marks. It does not infer
  natural-language statements or unit conversions. False negatives in free
  prose are accepted; structured gates remain complete.

## Card lifecycle and UI

New stage `billboard`, label **BillBoard**, added to `Stage` / `STAGES` /
`STAGE_LABELS` / stage tabs; default stage order places it after ScratchPad.
It renders `BillboardStage.svelte` (no prose editor, no right-hand QmdPreview).

Canvas visual language:

- A large scrollable canvas on the app background, section bands with strong
  technical rules and a quiet grid; cards laid out in a responsive grid per
  section.
- Card: title, table of `variable | value` rows with aligned tabular numerals,
  source line in muted mono, and a status strip.
  - **Draft:** dashed outline, muted "unsigned · not in force" strip.
  - **Awaiting signature:** draft plus a linked proposed Decision indicator.
  - **Signed:** accent seal, "signed by <name> · <date>", link to the signing
    Decision in Decisions; values are not editable.
  - **Stale:** warning strip naming the difference between the file rows and
    the signed Decision rows.
- Both light/paper and dark themes use the existing `--accent`, `--panel`,
  `--border`, `--mono` tokens; no new hard-coded palette.
- Actions:
  - Add empty draft card; edit draft title/rows; delete draft card.
  - Move card between sections / reorder sections and cards (display only,
    never changes a signature).
  - Sign card: disabled for duplicates, stale, or cards with empty rows.
    Clicking proposes the `sign_card` Decision and takes the user to Decisions
    to sign it. BillBoard shows "awaiting signature" until a signed transition
    exists.
  - Revise signed card: explicit action unlocks rows for editing under the same
    title and proposes a new `sign_card` Decision; the old mandate stays in
    force until the new one is signed.
  - Retire signed card: proposes a `retire_card` Decision; mandate stays active
    until signed.
  - Restore signed values on a stale card.
- Title edits are allowed only while the card is unsigned (draft). Signed card
  title is its identity; to change it the user retires the old card and creates
  a new draft.

### Authoring from the editor and by the agent

- Instruct and ScratchPad editors get a "Card from selection" action in the
  docbar/selection toolbar (also manual Add card on BillBoard).
- The action sends the selection plus a small amount of surrounding context to
  the local agent runner with a strict JSON card schema:
  `{ "title": string, "rows": [{ "variable": string, "value": string }] }`.
  The prompt includes existing active mandates so the agent reports conflicts
  rather than silently generating contradicting rows, and requires concrete
  values only (no formulas or equations).
- The result opens a draft card preview/editor; the user can fix title and
  rows and presses **Add to BillBoard**. The guarded backend command
  `billboard_add_card` validates shape, rejects duplicate titles, assigns it a
  section (default section or the section the user picked) and writes the draft
  card to `billboard.qmd`.
- Manual creation uses the same command and validation.
- Agents never write `billboard.qmd` directly and never sign. Draft cards are
  informational only; only a signed Decision turns a card into a mandate.

## Enforcement

A single backend module (`billboard`/mandates) resolves active mandates for a
chapter and exposes them to gates, brief builders and commands.

### Agent context

Every spawned-agent prompt (`agent_bridge` build, follow-up, insert/draft/present
prompts, etc.) and every OpenCode shared-session user prompt proxied through
`opencode_web` gets a leading **BillBoard mandates** block listing each active
card title, signer/time and rows, followed by:

> These values are absolute. Do not contradict, recompute, replace or run with
> another value. If a task requires a different value, stop and report the
> conflict.

Draft cards are not included as mandates. The injection is generated fresh per
prompt and never persisted into the chapter files.

### Decision gate

Before any Decision is signed or edited (`decision_log::transition`,
`sign_new`, edit paths, and the Tauri commands that call them):

- For normal decisions: compare the Decision's `### Values` rows and
  `parameters` against active card rows using the shared comparison rules above.
  A same-name row or key with a different value is refused with an error naming
  the card title, variable, mandated value and proposed value.
- For `sign_card`: validate proposal drift as specified above, ignore the same
  card title when checking conflicts, refuse conflicts with any other active
  card, reject duplicate/empty/unsignable state, and use the snapshot rows
  (which must still equal the card's current rows).
- For `retire_card`: accept only a title with an active mandate.
- A refused signing leaves `decisions.qmd` untouched (no appended block).

To change a value, the user revises and signs the card first; then decisions
using the new value pass.

### Execution gate

Every path that runs a signed decision or job (`agent_runner`, `agent_live`
execute queue, `ssh_bridge` and any present-run path that consumes decision
parameters) calls the same check before spawning:

- Decision values and parameter keys conflicting with an active mandate are
  refused with the same conflict error.
- The task/arguments prose is scanned for explicit assignments of active card
  variables; conflicting explicit assignments are refused before spawn.
- Historical decisions signed before a card existed are therefore stopped at
  execution time by the newer mandate.

### App-mediated prose gate

- `insert_live` snippets and other app-mediated generated text insertions are
  scanned before they reach the editor buffer. Explicit assignment forms
  (`Re_tau = 395`, `Re_tau := 395`, `$Re_\tau = 395$`, `Re_tau → 395` and
  Markdown table rows for the variable) whose value differs from the active
  mandate are refused with a conflict error; the snippet is not inserted.
- Human saves of stage files are **not** refused by the mandate scanner:
  ScratchPad is an append-only record and may legitimately retain old values,
  and the scientist must be able to save their own prose. Existing prose is
  covered by the proposal advisory above and the OpenCode audit warning.
- The shared OpenCode pane's direct file writes cannot be intercepted before
  they hit the filesystem. `web_edit_audit` scans its audited diff and surfaces
  a mandate-conflict banner immediately; a hard pre-write block awaits a gated
  write tool (separate project, already raised for agent pinning).
- The scanner is deliberately deterministic: card variable names, explicit
  assignment operators, whitespace/`$`/backtick tolerant. It does not attempt
  natural-language inference; structured values have the complete hard gate
  above.

## Backend surface (new commands)

- `billboard_read(chapterPath) -> BillboardView`: sections, cards, parse
  errors, and per-card signing state resolved against the Decision log.
- `billboard_add_card(chapterPath, section, title, rows) -> BillboardView`
- `billboard_update_card(chapterPath, title, rows|section)` (drafts and
  explicit revisions; never changes a mandate)
- `billboard_remove_card(chapterPath, title)` (refused while an active mandate
  exists; removes drafts, retired cards and stale/orphan file cards)
- `billboard_restore_card(chapterPath, title)` (writes a missing or stale card
  back from its signed mandate rows)
- `billboard_move_card(chapterPath, title, section, index)` (display only)
- `billboard_propose_sign(chapterPath, title) -> CardProposal` (creates the
  proposed `sign_card` Decision; refuses conflicts/duplicates; returns advisory
  prose conflicts)
- `billboard_propose_retire(chapterPath, title) -> Decision`
- `billboard_generate_card(chapterPath, stage, selection, before, after)`
  starts/runs the local card agent and returns a draft card for confirmation.
- `billboard_mandates(chapterPath) -> Vec<Mandate>` for tests/other commands.

Rust module layout: `src-tauri/src/billboard.rs` (parse/serialize/atomic write,
schema validation), `src-tauri/src/mandates.rs` (resolve active cards from the
Decision log, conflict checks, prose scanner, prompt block). Frontend:
`src/lib/billboard.svelte.ts` store, `src/lib/components/BillboardStage.svelte`,
`BillboardCard.svelte`, `CardComposer.svelte`; API bindings and demo harness
fixtures/commands.

## Verification

- Rust unit tests: schema allows optional `billboard.qmd` without requiring it;
  parser/serializer roundtrip and malformed-card tolerance; duplicate title
  normalization; atomic write; `sign_card` canonical signature verifies and
  values are covered; active mandate latest-wins including retire; conflict
  checks for sign/edit/execute; prose scanner positive/negative cases.
- Frontend/QA `tools/qa-billboard.mjs`: stage tab present, sections/cards
  render, draft vs signed seal, revising/stale/missing states, Sign proposes a
  Decision and uses the title (not an id) as identity, signing in Decisions
  moves the card to signed, conflicting decision signing is refused, conflicting
  agent insertion refused, proposal drift refused at signing, missing mandate
  placeholder and restore, lifecycle Decision edit hidden/refused, visual
  screenshot in paper and dark themes.
- Existing suites remain green; broad stage-list changes update all references
  and QA scripts that assume eight stages.
