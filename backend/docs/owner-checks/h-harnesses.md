# H-HARNESSES: real turns on an existing `dev` daemon

**Owner check, not approved or run.** Automated acceptance uses fake executables and frozen captures; it never proves a real CLI/account works. Record the owner's approval before executing this script. Approval must name the selected installed harnesses, accounts, scratch folder, daemon namespace and run.

## Scope and prerequisites

- An already-running Minicode `dev` daemon (never `prod`). The script does not start a daemon, install a service, change harness settings, or resolve a harness executable itself. The daemon uses the owner's configured installed CLI paths and real accounts.
- A built `minicode-host` at an absolute path, Python 3, and an owner-created empty scratch project. Select supported model ids from the owner's installed harness catalogs; capture-version/model pins are offline regression fixtures, not requirements on today's installed CLIs.
- Native CLI conversations, credential access, provider network use/billing and persistent Minicode session/project records are real effects. The scratch project and daemon/native session data remain for inspection. Never automate removal of the owner's storage.
- Check `dev` port/data ownership as in [H-DEV-REAL](h-dev-real.md) before starting a daemon manually. This script assumes that precondition; it never calls a service manager or binds a port.

## Inspect safely first

[`h-harnesses.py`](h-harnesses.py) defaults to **dry run**: it only prints a plan, makes no API/subprocess/network calls, and does not open the supplied binary, scratch directory or credentials. Example placeholders are deliberate; replace them with installed model ids before executing:

```sh
python3 docs/owner-checks/h-harnesses.py \
  --host /absolute/path/minicode-host --cwd /absolute/path/empty-scratch \
  --model claude=claude:INSTALLED_MODEL \
  --model codex=codex:INSTALLED_MODEL \
  --model opencode=opencode:PROVIDER/INSTALLED_MODEL \
  --model pi=pi:PROVIDER/INSTALLED_MODEL
```

The default selects all four harnesses. Repeat `--harness <id>` to select only installed/approved ones; every selected harness needs an explicit `--model`. Do not present a subset run as proof for omitted harnesses.

## Execute only after current recorded approval

Run the same command with `--execute --approval-reference '<recorded owner approval locator>'`. This is not authorization to execute it during build/review. Execution refuses `MINICODE_TEST=1`; dry run remains safe in test mode. The fake-safe interlock tests are `python3 -I docs/owner-checks/h-harnesses_test.py`; they mock every subprocess entry and never execute an API client.

For each selected harness the script calls `projects.open`, `sessions.create` (supervised, fixed title), subscribes to `session` and waits for its positive initial snapshot, then calls `sessions.send` with a text-only no-tools prompt. It applies snapshot/delta updates until the session is **idle**, then checks a `sessions.list` snapshot for the provider's latest turn being **settled** (`latestTurn` is a list-summary field, not a transcript-subscription field). It does not equate CLI/process exit with provider completion. A subscription deadline of 600 seconds follows H-DEV-REAL's owner-check ceiling; a missing/refused/failed/aborted turn fails the run, and every subscription client is terminated/reaped.

Pass: each selected harness prints `PASS`, returns `H_HARNESSES_PONG` in assistant text, settles idle, and shows no error notice. `streamed intermediate save` records whether an intermediate streaming block was observed; a short reply can land in a single save, so that diagnostic is not a separate pass condition. Record command, built revision, harness versions, selected models, approval locator and each result. Keep failed output rather than retrying until green.

## Offline evidence and limits

`harness::captures::*` drives every supported recording through native fake scenarios, actual integration APIs and the shared contract invariants. The inventory is `server/tests/it/harness/captures.rs`: its `capture_tests!` lists are the full replays, `EXCLUDED` is D112's exact list of recordings that lack what a full replay needs (Orca's batch-lead and cancel-async, Claude's missing CLI approval in `tool_call_denied_write`, Pi's missing fork history in `thread_rollback`), and `capture_inventory_has_*` fails when a receipt in `server/tests/captures/receipts/` is neither. Parsing or a partial prefix is not a successful full replay. Existing denial and rewind contract tests remain required.

## What each harness is qualified for

Evidence comes in four kinds. **Source-reviewed**: the adapter was read against the harness's own source or docs at a named version. **Capture-tested**: a recording replays through the adapter; each receipt's `sourceCliVersion` names the CLI that produced it. **Fake-tested**: our own scenarios under `server/tests/scenarios/<harness>/`, not recordings. **Owner-checked live**: this runbook, which has not run. No harness has a qualified version range, and no runtime check refuses an untested release except OpenCode's 2.x gate, so a newer CLI can open and still differ from what is described here.

| Harness | Supported contract | Evidence | Not established |
| --- | --- | --- | --- |
| Pi | RPC JSONL. A `prompt` success is admission, never consumption. A turn settles after `agent_settled`, an idle `get_state` and `get_session_stats`; `agent_settled.aborted` settles it cancelled, ahead of any failure. An extension confirm names no tool call, so it is its own approval with its own text. | Source-reviewed against installed Pi 1.3.0 (`docs/json.md`, `docs/rpc-extension-ui.md`, `dist/core/agent-session.js`); capture-tested on the versions in the Pi receipts. | Exactly-once native Steer input: Pi reports no consumption, so admitted steers are retained, never replayed. Queue waits in the daemon until settlement. |
| Claude Code | stream-json with the stdio permission tool. The native safe-input lane for Steer is enabled only when the main session's `init` lists `msg_lifecycle_v1` and `interrupt_cancel_queued_v1` (`claude/core.rs`); otherwise a write is admission only. Queue waits in the daemon until settlement. | Capability negotiation per process; capture-tested on the versions in the Claude receipts. | A capability in `init` shows that feature, not that the rest of that release behaves as captured. |
| Codex | app-server JSON-RPC. A `turn/start` answer is admission. A request must name the root's running turn or a running, unstopped descendant turn; any other is refused. | Capture-tested on the versions in the Codex receipts; request shapes source-reviewed against the app-server schema T3 generates from upstream 687a119f. | No consumed-input receipt, so an uncertain steer is never resent. A descendant still running after the root turn that spawned it ended has no supported interaction policy. While no root turn runs, its approval is declined, its question skipped and its MCP elicitation cancelled, all without a card. While a later root turn runs, that turn's mode decides its requests: Full access accepts its commands, file changes, permission escalations and MCP confirmations, and Supervised shows the card in that turn. Which turn such a request belongs to, and whether it should reach the user, is open. |
| OpenCode | 2.x only: `opencode --version` and `/api/info` must report 2.x, and an unauthenticated request must get 401 (`opencode/protocol.rs`, `opencode/v2.rs`). Native Steer input uses inbox ids and delivery events on exactly 2.0.32. Queue waits in the daemon until settlement. | Source-reviewed against OpenCode 2.0.32 for safe input; capture-tested on the versions in the OpenCode receipts. | Other 2.x releases run without the native safe-input lane; 1.x and 3.x are refused. A reconnect reconciles status and inbox, not every output frame missed meanwhile. |

OpenCode's recorder uses `<any>` for app instruction text; None-instructions replay retains those setup requests/replies in the receipt without pretending to consume them. Donor-only model listing, child-policy installation, cleanup/listing and Codex thread metadata replies are likewise raw receipt evidence, not invented provider behavior. Active Claude background intervention and Orca mid-turn dispatch use Minicode's supported steer API and count only actual accepted submit/compaction settlements. These offline adaptations do not certify donor-specific client behavior, installed CLIs, real accounts, owner services or Linux execution.
