# Tool approval

In Supervised mode the agent asks before running a tool; the user allows or denies it in the turn.

## Sub-features

- `pending` shows the waiting request with Allow and Deny.
- `allow` runs the tool and the turn goes on to its answer.
- `deny` refuses the tool.
- `stop-pending` stops the turn while the request waits.
- `automation-runs`: an automation run below Full access asks like any session; a run session's request is raised to the chat it runs under ([automations](automations.md)).

## How a user gets there

Use a Supervised session whose agent asks for a tool. Minicode's Needs you filter finds waiting
sessions; MiniBot shows the request in its home conversation. Minicode's desktop also shows a
notice card for every session waiting on an approval or a question, open or not, except the
session that has the conversation focus.

## Where it lives

- [Minicode transcript](../../desktop/apps/minicode/src/transcript/turns.rs) and [MiniBot conversation](../../desktop/apps/minibot/src/conversation.rs): the rendered request.
- [RequestActions](../../desktop/crates/ui/src/request_actions.rs#L162): the native approval controls.
- [Notice cards](../../desktop/apps/minicode/src/notices/workspace.rs) pick the waiting sessions;
  [approvals.rs](../../desktop/apps/minicode/src/notices/approvals.rs) draws their cards.
- [Approval fixtures](../../desktop/replay/scenarios/approval-allow/default.jsonl), [denial fixture](../../desktop/replay/scenarios/approval-deny/default.jsonl) and [stop fixture](../../desktop/replay/scenarios/approval-stop/default.jsonl): distinct fake-harness expectations.

## How to prove it

Use `native-replay` in [TESTING.md](../../test/TESTING.md), after its build step:

```sh
for app in minicode minibot; do
  for scenario in approval-allow approval-deny approval-stop; do
    heavy -- pnpm --filter @minicode/desktop-replay run replay --app "$app" --scenario "$scenario" --out "/tmp/monorepo-p2-${app}-${scenario}"
  done
done
```

Each case sends `List the files`, waits for the real request, then allows, denies or stops it.
Allow produces `Two entries.`; Deny produces `Tool denied by the user.`.
Stop removes the pending request and leaves the turn idle with a cancelled approval.
Each `report.json` checks the daemon decision and its persistence after relaunch.

Inspect the waiting capture (`turn-1.png` for Minicode, `step-2.png` for MiniBot), the final
`capture.png`, and `relaunch/capture.png`. `driver-actions.json` records the completed inputs.

Automated: the [Minicode](../../desktop/apps/minicode/tests/replay_capture.rs) and
[MiniBot](../../desktop/apps/minibot/src/replay_capture.rs) drivers run each app/case pair.

## Gotchas

- Deny is proved by a script expecting deny, not by reusing the allow result.
- The stop actions use the composer's double-Escape route. They do not substitute a daemon cancel
  call for user input.
- These fixtures never execute the requested shell command on the owner's machine.
