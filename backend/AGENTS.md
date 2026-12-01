# Minicode backend

The Rust daemon owns execution, storage and machine-local setup; clients render and control it. This is a separate Cargo workspace inside Minicode. Read [the root instructions](../AGENTS.md) for product boundaries, scope and delivery, and [DEV.md](DEV.md) for data resets, signing and payload builds. The daemon runtime needs no Node; the repository's source-policy check invoked by xtask uses Node.

## Architecture

Crates depend downward through base, engines, features, workflows and products into the host composition root. Same-layer exceptions are explicit in [architecture.toml](architecture.toml), enforced by `cargo xtask check-architecture`. A lower layer defines a port; the host connects modules without making sibling features depend on each other.

Useful cross-layer owners:

- [Composition root](server/src/daemon/compose.rs), `MODULES`: module registration and adapters. Registries, workspace dependencies/member list, harness/forge registration and capability ledgers are parent-owned; a lane needs an approved receipt delta to edit them.
- [Protocol crate](crates/core/protocol/src/lib.rs): public wire types. Its doc comments become schema descriptions; preserve them. [The checked-in schema](server/schema/protocol.schema.json) is the clients' generation input.
- [Display crate](crates/core/display/src/lib.rs): pure text/display rules shared with native desktops. Changes must retain the frozen cross-language vectors.
- [Platform crate](crates/core/platform/src/lib.rs): OS behavior and audited unsafe code. Domain state and transitions stay plain data/pure functions; runtime executes their effects.
- [Plugin feature map](../docs/features/plugins.md): read before changing the CLI, runner or plugin environment.
- [Transport contract](docs/protocol.md): pairing HTTP is hand-typed by clients, not generated from the WebSocket schema.

The daemon serves sockets and pairing, not a website. Every record belongs to one app: UI hellos state the app, and handlers resolve ownership through `ctx.owner(...)`; another app's record is indistinguishable from a missing one. MiniBot policy is separate from Minicode's.

Only expose an item publicly when another workspace member, integration target or native client uses it. The desktop path-depends on kernel, protocol, client and display; check those consumers before restricting their API.

## Checks

Use rustup's pinned toolchain, `--locked`, and `PATH=/opt/homebrew/opt/rustup/bin:$PATH` where Homebrew requires it. `CARGO_NET_OFFLINE=true` also reaches xtask's nested Cargo commands.

- `cargo xtask check` is the integrated gate: source policy, fmt, Clippy, nextest, orphan scans and architecture. Source policy reuses `../scripts/check-code-standards.mjs --rust --backend`; it requires Node but no phone dependency install.
- `cargo xtask check-architecture` checks the declarative layer/config rules without running the app.
- Focused tests use `MINICODE_TEST=1 cargo nextest run --workspace --locked --no-tests fail -E '<filter>'`. Always build the workspace feature set; do not replace `--workspace` with `-p`.
- `cargo xtask linux-check` runs the isolated suite in Docker. Its image build is the only network step; the run mounts source/registry read-only and builds offline. Missing registry entries need a separate authorized fetch. Emulated amd64 failures need classification, not attribution by assumption.

Unit names are crate/module paths; integration tests are `minicode-host::it` under `server/tests/it/`. A filter on `test(~client::)` misses the client crate's unit tests; include `binary_id(minicode-client)`. Subscription-step changes also exercise transport and terminals.

Service-install tests run separately because fixtures record the built host's digest and activation probes compete for macOS executable checks. Do not relink the host or run the native suite alongside them. Only the readiness-budget test uses `MINICODE_FAKE_SERVICE_PAYLOAD=1`; other service tests exercise real isolated payloads through fake managers.

Remote automation has no deterministic integration driver for the scheduler's desktop-gated real-time tick. Pure `remote::followed` tests cover session reading, not a complete scheduled remote look. Real release downloads, real harnesses, SSH machines and installed services remain owner checks.

## Test isolation and contracts

Tests never touch owner data, account stores, Keychain, clipboard or real app storage. Set `MINICODE_TEST=1`; fixtures provide a temporary HOME, `MINICODE_TEST_ROOT` and data root, fake executables and ephemeral loopback/socket endpoints. Never resolve a harness, `security`, `gh`, `ssh` or a shell from the owner's PATH. A missing-isolation refusal is a test defect, not permission to weaken the guard. No real service tools, network calls or daemon ports 3784/3785.

Use pause points, positive completion signals and paused Tokio time, not timing-based waits or retries. Frozen goldens are contracts: recording mode creates a missing name, never replaces an approved golden to hide red. A wanted contract change needs the governing decision and a new name.

Errors have explicit typed codes, never codes inferred from text. Library errors use `thiserror`; `anyhow` stays in host binaries and xtask. A hit limit returns `limit_exceeded` and ends its message with `<name>=<max>, asked for <actual>`. Consequential limits need a specification, measurement or named policy receipt.

## Storage and protocol changes

Follow the [root storage policy](../AGENTS.md#safety). Keep each module's schema, storage fixture and snapshot ledger in sync. Reset and recovery boundaries are in [DEV.md](DEV.md#data-folders).

After a wire change, regenerate the schema with `MINICODE_TEST=1 MINICODE_UPDATE_SCHEMA=1 cargo nextest run --workspace --locked -E 'test(=protocol::schema::snapshot_is_current)'`, then generate TypeScript from the repository root with `pnpm --filter @minicode/protocol generate`. Commit both outputs and required clients together. Frozen generation baselines never change in place; a breaking change increments the generation without an old-shape compatibility branch. Freezing generation N copies the regenerated schema to `server/tests/fixtures/protocol/gen<N>-schema.json`, appends `<N> <sha256>` to `baselines.txt`, adds `gen<N>/` hello and welcome fixtures, and gives each live replay its own `_g<N>` golden. For an unchanged case, keep the recorded field subset and change its handshake generation; for an intentional contract change, write the expected field and frame deltas separately, then compare with the current runtime. `MINICODE_UPDATE_GOLDENS=1` records full current frames for inspection; don't include incidental fields or overwrite older bytes.

A shared backend behavior change reaches each supporting app. Platform-specific presentation and explicit scope follow the root rules, not an automatic sibling redesign.

## Workspace hygiene

Dependency versions/features belong once in root workspace dependencies. Keep Cargo.lock committed; do not add a tool or dependency without approval. The architecture check owns structural restrictions; source policy freezes existing comment/length violations rather than rewriting legacy files.

Coordinate worktree retirement and Cargo cleanup with the delivery owner. Take disk-budget measurements from a clean clone.
