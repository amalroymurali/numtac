# Decision completion — design

Date: 2026-12-14
Status: approved (option B of the brainstorm)

## Intent

A signed decision is authorised; it is "executed" only when a post-execute
record exists (`### Agent … [ok]` or `### Job`). When the work is finished
somewhere else — a build chat, a manual run, or the bot simply reports it is
done — no record is written and the decision stays in the EXECUTE queue
forever. The scientist needs an explicit way to close it.

## What "completed" is

An **execution fact, not a new authorisation**. The decision keeps its
`SIGNED` status and signature. The append-only log gains a completion block:

```
### Completed 2026-12-14T12:40:00Z [ok]
- decision: 2e6091a5-…
- by: roymurali
- note: the bot reported the run finished
```

It is read like `### Agent` / `### Job` / `### Chat`: kind `completed`,
status `ok`, tied by `- decision: <id>`.

## Behaviour

- **Mark completed** is an explicit button on a `SIGNED` decision that is not
  already completed. It appends the block and reloads the table.
- The row shows `SIGNED` with a small `completed` mark (distinct from
  `executed`), the EXECUTE queue drops it, and the Exec column counts the
  record.
- **Idempotent.** A second completion returns the decision unchanged; one
  record per decision.
- **Only signed decisions.** A `PROPOSED`, `REJECTED`, `POSTPONED` or
  `DEFERRED` decision is refused (`notSigned`).
- **Reversible by the log, not the UI.** Completion is append-only; undoing it
  means a new record, never a rewrite. The UI offers no "un-complete".
- **The bot does not write it.** The build agent never edits `decisions.qmd`;
  the bot's "done" is the reason the scientist clicks the button.

## Non-goals

- No new `COMPLETED` status, no second signature, no change to `is_decided`.
- No auto-detection of a bot's completion from chat text.
- No edit or delete of a completion record.

## Compatibility

Every existing decision and signature is untouched: a log with no
`### Completed` blocks reads exactly as today.
