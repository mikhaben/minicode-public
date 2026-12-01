# Badges and plugins

Programs in a Minicode session can label its composer with passive text pills. Local plugins on that session's machine produce pills at turn boundaries. Clients render text, never third-party code. MiniBot does not support these badges/plugins.

## Sub-features

- `session-badges`: badges sit above the input, on the right on desktop and the left on iPhone, including on started conversations. The group is independent of the workspace bubble; overflow collapses behind a count and an empty group draws nothing.
- `badge-cli`: a session sets/clears only its own badges, with no target-session parameter, even with agent mode off. Badges persist as session attributes; a fresh conversation clears them.
- `local-plugins`: Settings > Plugins lists the selected machine's plugins. iPhone rows show the name, one-line description and enablement switch; a problem, changed manifest or last error replaces that description in the warning color, in that priority order. Its empty state shows an icon and short title. Desktop also shows folders and commands. Invalid plugins cannot be enabled. Changed manifests require renewed enablement.

## How a user gets there

Inside an isolated Minicode session with its CLI environment:

```sh
minicode-cli badge set --key role --text captain
minicode-cli badge clear --key role
```

On desktop or iPhone, open Settings > Plugins and choose the machine. Install into the folder returned by `plugins.list`, review the commands on desktop or in the manifest, enable the plugin and start a turn. A missing plugin folder lists as empty; the daemon does not create it for you. The [replay plugin](../../desktop/replay/scenarios/plugin-badge/replay) is a working synthetic manifest/script example.

### Trust boundary

Plugins run as the machine's user without a sandbox. They receive a scrubbed login environment and no Minicode CLI token or injected harness account credentials; that does not isolate them from files or credentials that user can read.

Enablement pins the manifest digest, not script contents. Editing a manifest turns the plugin off until re-enabled; editing its scripts changes what an enabled plugin executes without another trust prompt. Child plugin folders may be symlinks, but the manifest itself must be a regular file. Review what runs, not just the displayed name.

Commands execute their argv directly in the plugin folder, with one compact turn-context JSON line on stdin. The first stdout line supplies trimmed badge text; empty output clears it. Later output still counts toward the output limit. Plugin-produced keys occupy a separate namespace from CLI keys. Validation, limits and exact stdin shape belong to the source owners below.

Runs happen on turn start/settle, not a continuous polling loop. Enabling refreshes running sessions; an idle session waits for a turn boundary. Disabling removes badges even from idle sessions, rejects queued work and prevents an in-flight result from writing. Removed folders and changed manifests reconcile on startup, settings changes and listing. A command failure clears its badge and records an error rather than retaining stale success.

## Where it lives

- [Badge validation/writes](../../backend/crates/features/plugins/src/badges.rs), [manifest validation](../../backend/crates/features/plugins/src/manifest.rs) and [runner](../../backend/crates/features/plugins/src/runner.rs) own the command/limit contracts. [Protocol types](../../backend/crates/core/protocol/src/plugins.rs) describe listing; [CLI actions](../../backend/crates/workflows/agents/src/actions.json) restrict the caller's scope.
- [sessionBadges](../../packages/core/src/sessionRow.ts) and [native badge rules](../../desktop/crates/client/src/rules/appearance.rs) read `HostSession.attributes["module:plugins"]`, not nested `session.attributes`.
- [Desktop badges](../../desktop/apps/minicode/src/composer/badges.rs) and [phone badges](../../mobile/minicode-mobile/src/chat/ComposerBadges.tsx) render the group.
- [Desktop Plugins](../../desktop/apps/minicode/src/settings/remaining/plugins.rs) and [phone Plugins](../../mobile/minicode-mobile/src/screens/settings/PluginsPage.tsx) keep enablement/trust/error state machine-qualified.
- [Mock plugins](../../packages/host/src/mock/domains/plugins.ts) supplies fixture listing/digest checks without disk reads or command execution.

## How to prove it

Preconditions: synthetic isolated data, matching generated protocol and installed worktree dependencies. Use `native-replay` in [TESTING.md](../../test/TESTING.md); never install a test plugin into the owner's daemon root.

- Set `role` to `captain` during a held turn. The pill appears without reopening, including on a started conversation. Clear it: the group disappears. Five keys show three pills and `+2`.
- Enable the synthetic plugin on one machine and send. Observe its pill while running and its removal on settle. Change the manifest: the switch turns off and explains the change until enabled again.
- Disable while a badge exists: it disappears without another turn. Fail a command: the pill clears and Settings shows the error. On iPhone, check that a changed manifest or invalid-plugin reason takes priority over an older error and that renewed enablement clears the changed warning. Another machine's settings stay unchanged.

Joined proofs exercise the real isolated CLI/plugin process, daemon and composer:

```sh
heavy -- pnpm --filter @minicode/desktop-replay run replay --app minicode --scenario badge --out /tmp/minicode-badge-proof
heavy -- pnpm --filter @minicode/desktop-replay run replay --app minicode --scenario plugin-badge --out /tmp/minicode-plugin-proof
```

Inspect each `report.json` and capture for the rendered pill, not merely a successful CLI response. The fake harness holds a turn so a fast settle cannot make the running badge unobservable.

Automated: [backend plugin cases](../../backend/server/tests/it/plugins.rs), `minicode-plugins` unit tests, desktop `composer::tests::badges::`/`settings::remaining::plugins_tests::` and [phone Plugins tests](../../mobile/minicode-mobile/src/screens/settings/PluginsPage.test.tsx). Phone composer coverage lives in its existing chat tests. A changed shared mock requires affected phone suites and desktop mock-server checks, not only backend tests.

## Gotchas

- The workspace bubble is not a badge prerequisite. Testing only an empty/new composer misses started-session and attribute-only updates.
- A CLI receipt cannot prove client rendering. A mock listing cannot prove a real plugin process ran; joined replay crosses that boundary.
- A switch being enabled is not proof of a completed command. Idle sessions wait for their next turn boundary.
- Listing starts reconciliation without waiting for all removals; wait for the badge state, not just the list response.
- Folders, digest enablement and errors belong to the selected machine, never phone preferences or a merged list.
