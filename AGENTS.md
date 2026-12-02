# Minicode

## North star

Minicode gives its user desktop and phone access to coding-agent sessions across machines. The daemon owns execution; clients render and control it. Preserve responsive interaction, machine isolation and trust. This purpose guides the requested work, not permission to broaden it.

## Orientation

This repository contains the Rust daemon in [backend/](backend/AGENTS.md), the GPUI desktops in `desktop/`, and the Expo phones in `mobile/`. Minicode's phone is iOS-only; MiniBot's phone supports iOS and Android. MiniBot is a separate app, not another view of Minicode's records.

Use [the feature map](docs/features/README.md) to find behavior across layers and [test/TESTING.md](test/TESTING.md) to choose isolated proof. The map explicitly leaves some screens unmapped; neither it nor capability analysis proves complete UI coverage. [DEV.md](DEV.md) owns setup, installation and releases. Read [backend/AGENTS.md](backend/AGENTS.md) before backend work and [MiniBot mobile's instructions](mobile/minibot-mobile/AGENTS.md) before that app.

Shared headless behavior runs from apps through `packages/client` and `packages/core`, then `packages/host` and `packages/protocol`. MiniBot-specific shared rules live in `packages/minibot`. Phone rendering and native adapters belong in `packages/ui-native` and `packages/platform-native`; native desktop OS integration belongs in `desktop/crates/`. Do not duplicate a sibling app's logic. Keep root shared packages outside `mobile/`; the boundary and layout checks enforce their imports and placement.

The backend and desktop are separate Cargo workspaces. Desktop path-depends on the backend's kernel, protocol, client and display crates; their workspace dependencies resolve against `backend/Cargo.toml`, not the desktop manifest. Read [desktop/vendor/PATCHES.md](desktop/vendor/PATCHES.md) before touching vendored GPUI.

## Ownership and scope

- Each machine owns its setup, logins, CLI paths, settings, projects, skills, MCP servers, plugins and pairings. Clients edit them there; nothing is merged or synced across machines. A device owns its own identity and presentation preferences.
- Shared behavior and protocol correctness reach every supporting app: Minicode desktop and iOS, and MiniBot desktop and mobile. Each app keeps its own presentation. A platform-specific visual request stays on that platform and the requested surface; it does not authorize a mobile redesign or changes to adjacent surfaces.
- Explicit task scope wins. Report a required shared-behavior companion outside that scope rather than silently expanding it. Handoffs name affected apps and exclusions.
- Minicode and MiniBot share one local daemon service. MiniBot's first local Install and Start and a shared Stop require explicit user actions. Quitting a GUI leaves the daemon running.
- Each record belongs to one app. MiniBot sees only its own sessions, with one endless home session per machine. Its fixture entry points are development-only; live code never falls back to demo records.
- Remove a feature's code, settings/storage keys, assets, shortcuts and tests when removing the feature. Do not hide it behind a flag.

## Safety

Tests and checks never use a real user's data, credentials, Keychain/Secret Service or clipboard. They never bind daemon ports 3784/3785 or run a real harness, `launchctl`, `systemctl` or `loginctl`. Use synthetic data, injected tools and isolated ephemeral endpoints. Native UI proofs use headless replay or off-screen captures; phone checks follow the testability contract. Installs on a real device, real accounts, services and releases require explicit authority.

Use the same signing identity across local Mac installs that should retain macOS permission grants. Installation and real release downloads belong to the maintainer's integration session.

Before the first public release, storage schemas change in place and old databases refuse startup. Never add compatibility readers or migrations during that period, and never delete data automatically. The maintainer uses a local procedure for data-preserving development updates.

## Checks and development

Install once per checkout or managed worktree with `pnpm install --frozen-lockfile`. Native mock tests refuse a missing or stale install. Homebrew rustup may need `export PATH=/opt/homebrew/opt/rustup/bin:$PATH`; each workspace pins its toolchain.

- `pnpm check` covers TypeScript, both phones' `lint` (Expo ESLint with the React compiler rules, then the app's structure check), shared/package tests, serial replay lifecycle tests, boundaries, themes and native capability analysis. It does not replace shipping native compilation.
- `pnpm check:native` covers shipping binaries, Clippy, native tests, doctests and source/vendor/process/icon guards. Keep the worktree's HEAD still while it runs: a release test compares the commit built into the binary with the checkout's.
- Both gates' steps are listed in [scripts/run-gate.mjs](scripts/run-gate.mjs). A gate runs every step, then lists each step that failed with its exit code, and each step not run because a step it needs failed.
- `(cd backend && cargo xtask check)` covers backend formatting, lint, tests, orphan scans and architecture.
- A worktree that has run the backend and native checks holds about 90 GB of Cargo targets, half of it in the two `target/debug/incremental` folders, which a lane may delete for its own worktree at the cost of a rebuild. Check free space before those checks when several lanes build: a full disk makes the shell hooks refuse every command.
- Run `pnpm check`, `pnpm check:native` and the backend xtask check one at a time. Beside another build or suite, the backend's daemon-start tests, the `service install` tests and the replay lifecycle test time out.
- The [CI workflow](.github/workflows/ci.yml) runs the workspace and native gates on macOS and the backend gate on Linux. Branch protection requires the workspace and Linux x64 jobs. Keep using a Metal-capable Mac for native acceptance until the hosted native job is qualified. See [CI verification](DEV.md#ci-verification).
- `pnpm lint` checks first-party TypeScript, JavaScript (`.js`, `.mjs`, `.cjs`) and Rust comment/length policy, reusing the installed phone ESLint and native Rust scanner. Frozen violations are in [the counted baseline](scripts/code-standards-baseline.json); the backend xtask's source step also needs Node.
- A focused Vitest invocation needs `NODE_OPTIONS=--no-experimental-webstorage`: Node's built-in web storage interferes with localStorage fixtures. Run it from the package's folder; from the repository root `pnpm exec vitest` finds no command.
- Minicode phone Jest runs the React Compiler, matching Metro. Its `src/testing/renderCount.ts` measures committed component work; use `src/chat/Requests.test.tsx` for the synthetic Other-answer typing path. These counts do not measure native keyboard frames.
- Inline visual captures: `(cd desktop && VISUALS_CAPTURE_OUT=<scratch dir> cargo nextest run --locked -p minicode-native -p minibot-native --run-ignored only -E 'test(~visuals_capture)')` writes Minicode's PNGs from the mock server's `visuals` fixture and MiniBot's in Night and Day; look at them against the catalog mock.
- In `desktop/`, use `cargo fmt --check` or `cargo fmt -p <crate>`, not `cargo fmt --all`, which traverses missing vendored example targets. Native integration binaries are not selected by `--lib`; use the target named in the feature recipe.
- Native image-preview checks select `photos::tests` in `minicode-ui` and `composer::tests::photo_viewer` in `minicode-native`; [chat's proof recipe](docs/features/chat.md#how-to-prove-it) covers decoding and the picker-to-viewer click with synthetic files.
- Native usage-limit corner captures use `USAGE_LIMIT_CAPTURE_OUT` with `capture_usage_limit_corners`; the isolated session draws the real notice and composer for a future, elapsed or unknown reset, plus CLI sign-in recovery, without connecting to a daemon.
- For connected public pairing proof, run the native `pair_address_submits_only_the_https_origin_and_can_dismiss` case with `MINICODE_TEST_PUBLIC_PAIRING_REQUEST_OUT` set to a scratch JSON path. Feed that file's JSON into `MINICODE_TEST_PUBLIC_PAIRING_PARAMS` for the fake-service stable-port case in [connections](docs/features/connections.md#how-to-prove-it).
- Website marks and hostname aliases live in `desktop/crates/ui/src/website_icons.rs`; the native `capture_inline_link_examples` test renders sent-message links without fetching real pages. See [chat's proof recipe](docs/features/chat.md#how-to-prove-it) for its output variable.
- After editing a feed website mark, its aliases or the fallback globe, run `node scripts/generate-feed-website-marks.mjs` with `rsvg-convert` on PATH. The drift check in `pnpm check` verifies the phones' PNG and alias index hashes without the rasterizer.

The schema source is `backend/server/schema/protocol.schema.json`. A wire change regenerates it under the backend instructions, then runs `pnpm --filter @minicode/protocol generate`; both generated files and affected clients land together. The protocol TypeScript generator rejects `minItems`, so an array minimum is enforced by the daemon and stated in `backend/docs/protocol.md`, not in the schema. Clients do not gate UI on advertised capabilities: a missing method fails that call with `not_found`. Capability analysis proves typed production call sites, not reachability or runtime behavior.

External JavaScript dependencies use the root pnpm catalogs. No new dependency without an approved reason. Keep the existing compiler/linter versions.

When an authorized rename or split moves frozen comments, move their existing signature entries in the counted baseline to the destination file and update their locator lines; remove the old entries, preserve occurrence counts and rerun the policy check. This does not authorize new comments or transferring an oversized file's allowance to a new file.

## Project knowledge

Use the [feature map](docs/features/README.md) for connections, sessions, plugins, automations and time wording, and the [wire contract](backend/docs/protocol.md) for daemon behavior clients rely on. Phone contracts live in the [Minicode](mobile/minicode-mobile/README.md) and [MiniBot](mobile/minibot-mobile/README.md) handbooks. Before animation CPU, redraw, scrolling or streaming work, load the project [native-render-performance skill](.agents/skills/native-render-performance/SKILL.md).

[CLI account recovery](docs/features/accounts.md) uses the selected machine's provider CLI and configured data folder.

## Delivery

Delivery: pull request to develop.

In this repository, `develop` is the default branch. The maintainer will use `main` for production releases, promoting `develop` to `main` by PR and tagging releases from `main`. [Release process](DEV.md#release)

Commit as `type(scope): subject`; scopes are `desktop`, `mobile`, `protocol`, `host`, `core`, `modals`, `minibot`, `minibot-mobile`, `minibot-desktop`, `backend`, `workspace` and `plan`.

At most three writer lanes run at once. Follow the shared delivery/worktree policy and host allocator; an assigned managed worktree is authoritative. Coordinate cleanup with the delivery owner. Before retirement, a lane that built a Cargo workspace cleans that workspace's targets, never another lane's build folder.
