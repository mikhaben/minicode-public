# Minicode — testability contract

Features and how to prove each: [docs/features/README.md](../docs/features/README.md).

Commands prefixed with `heavy --` go through the maintainer's local scheduler, which limits how many builds and suites run at once. Without it, drop the prefix and run those commands one at a time.

## Unit

Vitest covers shared headless packages and desktop tools; Jest covers phone UI packages. [package.json](../package.json) and each package's scripts own full commands. For a focused check, call the runner on named files, for example `NODE_OPTIONS=--no-experimental-webstorage pnpm --filter @minicode/client exec vitest run src/commands.test.ts`. Package scripts can run a whole suite and go through `heavy`. `pnpm check` covers TypeScript, tooling, code-policy guards and native capabilities. Native shipping compilation, Clippy and Rust tests belong to `pnpm check:native`; the TypeScript gate does not rebuild both native apps. The opt-in wire
suite (`pnpm --filter @minicode/host test:wire`) runs a real isolated daemon
built from `backend/`.
Replay tooling's lifecycle tests also build a test-mode host; they never launch the UI.
`pnpm test:process` runs them serially after `pnpm test` in C-ALL, outside the parallel package
suites so daemon and fake-harness processes do not compete with unrelated tests.

The host's Vitest pool is capped at two workers: constructing stress worlds across an unrestricted pool can exceed the tests' five-second deadline even without other packages running. When changing native crate dependencies/features, run `heavy -- node desktop/scripts/check-alone.mjs` from the root; it checks each crate alone to catch features supplied accidentally by another crate, and is separate from `check:native`.

## GitHub Actions

From the root, run `actionlint .github/workflows/*.yml` and compare the required check names in the [branch ruleset](../.github/rulesets/protected-branches.json) with the PR jobs in [CI](../.github/workflows/ci.yml). `node --test scripts/run-gate.test.mjs desktop/scripts/release-plan.test.mjs` checks gate failure reporting, that `pnpm test` runs one package suite at a time and every suite after a failure, and release eligibility with synthetic inputs. Hosted runner qualification requires an Actions run. See [CI verification](../DEV.md#ci-verification).

## Targets

### native test clocks and isolation

Native mock tests need a fresh root `pnpm install --frozen-lockfile`. Use a synthetic `--data-root`; debug apps refuse an unspecified real-data root. Never opt tests into owner data. The mock launcher and replay runner own process groups and stop them on completion; reconcile their cleanup receipts, not merely the wrapper's exit.

- GPUI timers use executor time. Advance its clock for animation deadlines, and wait on entity notifications for real I/O completion. A sleep does neither correctly. Activating a synthetic window is required before focus-in and focus-out callbacks; the workspace `Flow` window starts inactive, so a focus-loss test activates it first; simulated keystrokes send key-down only, so keyboard button activation also needs KeyUp.
- Independent tab commands advance beyond the debounce in `workspace/key_dispatch.rs`; drawing time does not advance the test clock. After rail drops/Esc, advance by `minicode_ui::reorder::MAKE_ROOM` and draw before measuring or pressing rows.
- A suspended-process test advances the scheduler clock directly, then drains the executor; normal `advance_clock` runs intermediate timers and models an awake process instead.
- Dispatch inside a window callback through `window.dispatch_action`, not `App::dispatch_action`, which cannot reborrow that active window. After resizing a headless test window, call `window.bounds_changed(cx)` to update layout. Popup fixtures draw first to complete their deferred fit, apply that bounds callback, then draw a fresh frame before locating and clicking. Activating before a deferred fit does not deliver a later resize callback in TestWindow; a fitted backing window can still have a clipped one-point viewport. Quick Composer's [fit_popup_before_input](../desktop/apps/minicode/tests/quick_composer/action_effects.rs#L4) owns that handoff.
- Test-window Tab dispatch draws dirty frames before keys. Keep the fixture limited to its tested surface instead of treating rendering cost as a timing wait.
- Native integration binaries are outside `--lib`. Select `--test workspace` for workspace snapshot restoration; use `--no-tests fail` so an empty filter cannot pass.
- The mock's manual Undo clock lives in Node, independently of GPUI time. Delivery journeys use `mock.fault` advance explicitly; see [the scheduler](../desktop/mock-server/src/scheduler.ts) and [delivery harness](../desktop/apps/minicode/src/workspace/flow/mock/delivery/mod.rs).

Rendered Vivid-status and attachment-placement regressions are in [the chat proof](../docs/features/chat.md#how-to-prove-it). A saved PNG alone does not assert preservation; those tests inspect painted scenes and layout.

Off-screen visual recipes below name ignored `capture_*` tests and their output variable. From `desktop/`, set that variable to an absolute scratch directory and run `CARGO_INCREMENTAL=0 heavy -- cargo nextest run --locked -p minicode-native --lib --run-ignored only --no-tests fail -E 'test(<capture name>)'`. Substitute the named integration target for `--lib` where specified. Read and inspect the emitted images; successful capture alone is not visual acceptance. Use synthetic fixtures, a managed deadline and the cleanup rules above.

### native-capabilities

From the root, with the Rust PATH from AGENTS.md:

```sh
heavy -- pnpm check:capabilities --out /tmp/minicode-capabilities.json
heavy -- node --test desktop/scripts/check-capabilities.test.mjs
(cd desktop && heavy -- cargo nextest run --locked -p minicode-capabilities)
```

The gate combines schema-backed native typed call sites with the shared core/client TypeScript
analyzer. It excludes test modules and test targets, and saves source/function witnesses even when
coverage or an allowlist entry fails. The Node suite builds its scanner and uses scratch repositories;
its private-unused-function control runs Clippy in a separate dependency-free workspace.
Clippy supplies the private dead-code check. An uncalled public library function remains an accepted
gap; these checks do not establish UI reachability or runtime behavior.

### native-replay

Platform: native Minicode and MiniBot, off screen through GPUI's headless Metal renderer.
Driver: `desktop/replay/run.mts`, one isolated real daemon and fake-harness per invocation.

From the root, with `PATH=/opt/homebrew/opt/rustup/bin:$PATH CARGO_INCREMENTAL=0`:

```sh
heavy -- pnpm --filter @minicode/desktop-replay run build
heavy -- pnpm --filter @minicode/desktop-replay run replay --app minicode --scenario chat --out /tmp/native-chat-proof
pnpm --filter @minicode/desktop-replay run doctor --out /tmp/native-chat-proof
```

Run `pnpm install --frozen-lockfile` first. Replay checks Cargo freshness before driving the real
views. Chat and home send two prompts and check their exact fixture replies; approval and sessions
exercise their own action files. Each case opens a second app instance with the same isolated app
root and a fresh ticket to verify persistence. The daemon is never the
in-process mock server. `--actions /absolute/file.json` selects a JSON array of native actions
(`click_id`, `click_label`, `type` with `into_id` or `into_label`, `wait_id`, `wait_label`, `key`,
`pause`), parsed by `minicode_launch::parity::parse_actions`. Keyboard Enter sends through the
actual composer after its catalog and selection are ready.

Supported app/case pairs: Minicode `chat`, `sessions`, `badge` and `plugin-badge`, MiniBot `home`, and both apps
`approval-allow`, `approval-deny`, `approval-stop`. `badge` holds its turn on a pending approval;
once the driver has drawn it (`turn-1.png`), `run.mts` reads the turn's CLI endpoint and token from
the fake harness's log and runs the isolated daemon's own `minicode-cli badge set --key role --text
captain`, token in the child's environment, while the driver waits for `composer-badge-role` in the
open composer; a pill that never arrives fails naming `composer-badge-role`. `plugin-badge` copies
the synthetic plugin `scenarios/plugin-badge/replay/` into the isolated data root's `plugins/`,
enables it through `settings.set` with the SHA-256 of its manifest, sends one prompt and waits for
`composer-badge-replay.status`, the text its `status.sh` prints. Unsupported or empty selections fail before
launch. Each case uses a new synthetic Git project and daemon/app data under `/tmp/mcw-*` with
fake harness executables and an ephemeral loopback endpoint, never the installed service or ports
3784/3785. MiniBot's seeding calls `minibot.home.ensure` and `minibot.profile.update` as MiniBot,
without a synthetic startup prompt. Its first UI prompt uses fake process 1.

The feature recipes name each command and its expected captures: [chat and home](../docs/features/chat.md),
[Allow, Deny and Stop](../docs/features/approval.md), and [session filtering/archive](../docs/features/sessions.md).

Each invocation owns its output directory while running. `report.json` records assertions,
captures, locator snapshots, action-receipt paths, daemon assertions, the window probe and cleanup.
`driver-actions.json` records completed actions; `host.log`, `fake.log` and `daemon.log` retain the
isolated run's logs. The app receives the endpoint and ticket only through its environment.
Actions and reports contain no credentials. `fake.log` holds the isolated daemon's CLI endpoint and
session token (`MINICODE_FAKE_LOG_ENV`); they grant nothing once that daemon exits. Builds have a 600 s
budget, capture processes and the daemon 180 s, and individual actions 15 s. A runtime action
failure writes a fresh `failure.png` and `failure-locators.json`; malformed actions rejected before
renderer creation cannot supply them. A hard crash or deadlock reports that final capture as
unavailable. The runner reaps its process groups in `finally`, retains host/fake logs, and removes
the synthetic daemon and app data. Concurrent runs need separate output directories. Phone testing
is unchanged.

### ios-sim

Platform: ios (Minicode and MiniBot)
Driver: XcodeBuildMCP for exploratory accessibility inspection; no checked-in driven phone suite. The test skill has no XcodeBuildMCP playbook.

**Launch**: `pnpm demo --app minicode|minibot --platform ios --device <booted simulator udid>` starts an owned Metro with the app's synthetic source and relaunches the installed debug build on it ([DEV.md](../DEV.md#open-the-apps-on-sample-data)); `node --test desktop/scripts/demo.test.mjs` covers its port, project-root, device and cleanup refusals. Its readiness is Metro serving this checkout, not the app's rendered state, and a repeatable UI suite is still unavailable. Build/setup instructions live in [DEV.md](../DEV.md) and [MiniBot's README](../mobile/minibot-mobile/README.md); a successful build alone is not readiness. Do not install on an owner's device or use real machine pairings as test setup.

**Doctor**: unavailable. No repository command verifies the selected simulator, build, run-owned Metro endpoint, synthetic source and authenticated state together. A responding Metro endpoint alone is insufficient.

**Auth**: MiniBot's development-only [synthetic source](../mobile/minibot-mobile/src/app/source.synthetic.ts) creates mock machines without real credentials. Minicode's development-only [sample source](../mobile/minicode-mobile/src/app/source.synthetic.ts) pairs one mock "Sample Mac" with an in-memory token when Metro has `EXPO_PUBLIC_MINICODE_SOURCE=host-mock`; [sourceMode](../mobile/minicode-mobile/src/app/sourceMode.ts) keeps its files in `Caches/minicode-synthetic`, and [its tests](../mobile/minicode-mobile/src/app/sampleSource.test.tsx) require planted owner files and the Keychain untouched. An untracked injected harness is not a supported proof contract.

**Seed / reset**: MiniBot development links choose a synthetic source case; source selection is in [App](../mobile/minibot-mobile/App.tsx). Minicode's case is fixed when Metro starts (`EXPO_PUBLIC_MINICODE_CASE`, default `agents`); a relaunch or JavaScript reload empties its sample folder and starts from the fixtures. Never reset owner preferences or SecureStore to manufacture isolation.

**Fixture**: MiniBot's `source=host-mock` uses `createMockHost`, including the `visuals` case, with no real harness. It is not a recorded agent replay. Minicode's sample source serves `createMockHost` scenarios `agents`, `demo` and `empty` in-process. Do not substitute a real agent.

**Routes**: after Metro loads, `minibot-public://dev?source=host-mock&case=visuals` opens the visuals fixture; `minibot-public://dev?source=host-mock&case=populated&screen=subagents/minibot-synthetic/native-agent-parent` opens the synthetic sub-agent page. Minicode has no deep-link route into or out of sample data.

**Handles**: use accessibility labels or test IDs exposed by the component, not coordinates or tab order. [MiniBot SheetCard](../mobile/minibot-mobile/src/modals/SheetCard.tsx) keeps controls individually accessible. The tab-role row driver workaround is `touch` down/up on an elementRef when `tap` cannot target it. Text entry that reports success without changing the field is a driver gap, not permission to call `onChangeText` through Metro's inspector.

**Run**: a repeatable driven UI suite is unavailable. Code-level phone suites are `heavy -- pnpm --filter @minicode/minicode-mobile test` and `heavy -- pnpm --filter @minicode/minibot-mobile test` from the root; [package scripts](../package.json) and the phone manifests own these commands. Jest rendering is not simulator proof.

**Artifacts**: unavailable for a driven phone run. No checked-in runner produces a run-specific action log, build/source identity, screenshots and side-effect receipts. Exploratory captures must declare their scratch path and tested build in their report; they do not constitute a repeatable suite.

**Cleanup**: unavailable as an automated phone-run contract. An exploratory run must record its own process handles, simulator app and scratch state before launch, stop only those owned resources and retain declared evidence. Do not shut down a shared simulator or kill Metro by process name. The simulator pasteboard can sync with the Mac clipboard, so never press Copy-type controls in checks.

**Evidence standards**: capture the real action through a stable handle and its visible result, then reopen or reload to check persistence and record the side effect. Internal setters and coordinate taps are not end-to-end proof. Simulator pushes do not exercise the notification service extension or background delivery; those remain device-only proof. Synthetic rendering does not prove native permissions, keyboard/gestures, VoiceOver or Hermes behavior.

Driver limits: a left-edge swipe preset can land as a tap, and restarting `backboardd` can break input until reboot; neither is a supported recovery step. Reinstalling MiniBot can clear its Metro address. Simulator notification registration can request a real Expo token, so a push check without an offline fixture is unavailable. Widget snapshot staging must use cfprefsd rather than a direct plist write; launching the app replaces the staged snapshot. These exploratory limitations do not supply a repeatable suite. Minicode's machine picker cannot select an offline machine.

## Not covered

- MiniBot on Android: `pnpm demo` can open an explicit emulator, but no driver, doctor, suite or artifact contract exists, and no Android run has been recorded.
- Phone replay: neither phone has a checked-in phone replay target.
- Repeatable simulator text entry and joined phone send/revise/reload journeys are not driven by a checked-in suite. Component tests and MiniBot development links provide narrower evidence.
- Installed-app service control, notifications, global hotkeys and owner files. Replay exercises
  the real native views and daemon with silent effects, not the installed app's OS integration.
