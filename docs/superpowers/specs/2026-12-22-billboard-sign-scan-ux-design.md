# BillBoard Sign Scan UX Design

## Intent

Signing a BillBoard card waits on a read-only OpenCode scan of `code/`, which can
take several seconds to tens of seconds. The wait previously looked like a
freeze and repeated clicks could start duplicate scans.

## Goals

- Show a visible scanning banner with the card title and elapsed seconds while
  `billboard_check_sign` runs, in both BillBoard and Decisions.
- Prevent duplicate sign/scan clicks while a scan is running; disable all card
  Sign buttons during a scan.
- Cache successful code-conflict scan results keyed by chapter, card title and
  rows, and a content fingerprint of the chapter's `code/` files. A clean scan
  reused when signing the proposal avoids paying the delay twice; any code or
  card-row change invalidates the cache.

## Non-goals

- No change to the conflict rules or what blocks signing.
- No cache persistence across app restarts; in-memory only.
- No cancellation of an in-flight OpenCode subprocess.

## Constraints

- The backend remains the source of truth for conflict checks.
- Errors/timeouts are never cached.
- Existing `demo.html` QA harness stays in parity with delay/cache controls.
