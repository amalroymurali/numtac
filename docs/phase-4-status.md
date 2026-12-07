# Phase 4 — status report

Date: 2026-12-04 · Build: 0.1.0 · Schema revision: 1

Scope: the decision gate — Sign / Reject / Defer / Postpone, HMAC-SHA256
signatures inside `workbench.qmd`, a RUN button that only fires on a verified
signature, the restricted runner, and the SSH submission stub.

## Implemented

| Item | Where |
| ---- | ----- |
| Machine-local signing key (0600, generated on first use) | `src-tauri/src/signing.rs` |
| HMAC-SHA256 over a canonical decision payload | `signing::canonical`, `sign`, `verify` |
| Signed status transitions, appended not rewritten | `workbench_log::transition` |
| Latest-status summary per decision id + verification | `workbench_log::summarise` |
| Sign / Reject / Defer / Postpone in the table | `WorkbenchStage.svelte` |
| RUN gated on `SIGNED` **and** a verifying signature | `agent_runner::run` |
| Allow-listed subprocess, chapter cwd, minimal env, timeout | `agent_runner.rs` |
| Every run appended to `workbench.qmd` immediately | `agent_runner::run` |
| SSH submission stub with Slurm job id | `src-tauri/src/ssh_bridge.rs` |

## The signature

```
numtacstudio/decision/v1
id:<id>
action:<action>
parameters:<parameters>
status:<STATUS>
signed-by:<user>
signed-at:<ISO-8601>
```

HMAC-SHA256 over exactly those bytes, hex-encoded, stored in the block. Because
every field is covered, a signature cannot be moved to another decision, another
status, or another time. `verify` compares in constant time.

The key lives in `~/Library/Application Support/NumTacStudio/signing.key`
(mode 0600, 32 bytes from `/dev/urandom`). `NUMTAC_SIGNING_KEY` overrides the
path so tests never touch the real key.

## Append-only transitions

Instruction §1.2 forbids rewriting the log, and §6.3 says signing "appends (or
updates the status of)" a block. Those are reconciled by **appending** a new
signed block with the same `id` and the new status. The table shows the latest
block per id and a small badge with how many transitions exist, so the full
history stays in the file and nothing is ever rewritten.

## The gate

RUN is enabled only when the selected decision's latest status is `SIGNED` **and**
its signature verifies. The backend repeats both checks before spawning anything,
so a UI bug or a hand-edited log cannot start a run.

## The runner

- the command comes from the decision's own `parameters` JSON:
  `{"command": "bash", "args": ["code/echo.sh"], "timeout_seconds": 30}`;
- only bare names from a fixed list may run: `bash`, `sh`, `zsh`, `python3`,
  `Rscript`, `quarto` — an absolute path is refused;
- the working directory is the canonicalised chapter, the environment is cleared
  and rebuilt (`PATH`, `HOME`, `NUMTAC_CHAPTER`, `NUMTAC_WRITE_ROOTS`);
- stdin is null, output is capped at 64 KiB per stream, and the child is killed
  when `timeout_seconds` expires;
- the result is appended immediately:
  `### Run <iso> [ok|exit N|timeout]` with decision, command, exit code,
  duration and the captured streams in fenced blocks.

**Honest limitation.** This does not confine writes at the OS level: an
allow-listed interpreter can still write anywhere the user can. The run record
says `sandbox: none` so the log never overstates the guarantee. OS-level
confinement (a `sandbox-exec` profile or a container) belongs in phase 6, and the
record field is already there for it.

## The SSH stub

`submit_job` reads `{"host", "remote_dir", "script", "partition", "time_limit"}`
from a signed decision, runs `ssh <host> "cd <dir> && sbatch [-p …] [-t …] <script>"`,
parses `Submitted batch job <id>`, and appends a `### Job <iso> [submitted]` block.
Host, paths, partition and time limit are validated against a conservative
character set before they reach the shell string. Credentials are the user's
existing SSH agent/keys; the app stores none.

## Agent bridge (added after the phase-4 review)

The **Build agent…** button in the Decisions panel hands the chapter to a local
coding agent. It builds one brief containing all six documents, signs a decision
for the task, then runs `opencode`/`claude` in the chapter and logs every tool
call and the final answer. The gate is the same one: the signature is re-verified
before the subprocess starts, and the log is snapshotted so an agent rewrite is
detected.

The ScratchPad is a split: the `scratchpad.qmd` editor on the left and the real
OpenCode web UI on the right. A loopback proxy seeds the web UI's connection and
forces the `plan` agent with a session ruleset that denies the built-in edit,
shell and browser tools. The global `shell` MCP server is deliberately allowed
as the audited escape hatch: every `run` call is logged under
`~/.local/state/oc-shell/`, full output goes to a log file, and returned text is
capped at 64 KB. The chat is free conversation and is not written to
`decisions.qmd`. **Add to ScratchPad** inserts the newest reply into the editor
buffer, and **Make decision** fills the Decisions composer; neither signs
anything. The build agent is only reachable from Decisions.

The Decisions panel now proposes unsigned entries, signs them through the row's
Sign/Reject/Postpone buttons, and queues every signed, verified build decision.
**EXECUTE n** runs the queue through the build agent and appends a `### Agent`
post-execute entry for each decision; `list_executions` parses those entries back
into the row's **Exec** view.

See `docs/agent-bridge.md` for the briefs, the `--auto` finding and the honest
limitations (no OS sandbox; the agent inherits the user's opencode config).

## Verification

```sh
cd numtac-app/src-tauri && cargo test    # 90 tests
cd numtac-app && npm run check           # svelte-check: 0 errors, 0 warnings
cd numtac-app && npm run tauri build     # release .app
```

Observed on this machine (2026-12-04):

- `cargo test` → 76 unit + 2 fixture + 5 payload-shape + 7 HTTP tests pass.
  New coverage: the RFC 4231 HMAC-SHA256 vector, canonical-payload separation,
  ISO-8601 conversion, UUID shape, 0600 key creation, signed transitions,
  latest-status summarisation, refusal of an unsigned decision, refusal of a
  command outside the allow-list, refusal of a path instead of a name, a real
  `bash code/hello.sh` run whose output lands in the log, and a timeout kill.
- `npm run check` → 0 errors, 0 warnings.
- Driven through the UI: selecting the `PROPOSED` decision left RUN disabled
  ("Decision is PROPOSED"); pressing Sign produced `7d1f0c4a → SIGNED`, the row
  turned `SIGNED` with a ✓ and a `2` history badge, and RUN enabled; pressing RUN
  reported `Ran bash code/echo.sh — exit 0 in 12 ms` and the log grew to 1268 B
  with the `### Run … [ok]` block and the captured output.

Manual check:

1. Open `samples/demo-study`, `chapter-01`, `Workbench`.
2. Click the id `7d1f0c4a`; RUN stays disabled with a reason in the header.
3. Press **Sign**: a new signed block is appended, the row shows `SIGNED ✓ 2`,
   and RUN turns green.
4. Press **RUN**: the log gains a `### Run …` entry with the smoke-test output.
5. Press **Reject** on the same decision: RUN goes back to disabled and the log
   keeps all three blocks.
