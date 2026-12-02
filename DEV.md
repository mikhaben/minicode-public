# Developing and releasing Minicode

Setup, installation and release procedures. Commands here can affect real devices, accounts and services; reading them is not approval to run them. Use [test/TESTING.md](test/TESTING.md) for synthetic proof and [AGENTS.md](AGENTS.md) for check boundaries. Run commands from the repository root unless stated otherwise. Backend data and payload procedures belong to [backend/DEV.md](backend/DEV.md).

## Setup

This alpha is available as source. Follow the local build instructions below; there are no downloadable desktop packages yet.

Use Node 24.19.0 and pnpm 11.20.0; the workspace pins dependencies in `pnpm-lock.yaml`. Install once at the root, not separately inside either app:

```sh
npm install --global pnpm@11.20.0
pnpm install --frozen-lockfile
```

The native desktop and the daemon in `backend/` need Rust from rustup; each one's `rust-toolchain.toml` selects the version. On macOS, install Xcode's command-line tools. With Homebrew rustup, add it to PATH:

```sh
export PATH=/opt/homebrew/opt/rustup/bin:$PATH
```

`pnpm check` builds the daemon offline, so fetch the backend's locked crates once after cloning and again after `backend/Cargo.lock` changes:

```sh
(cd backend && cargo fetch --locked)
```

On Debian/Ubuntu, native desktop builds need these system packages:

```sh
sudo apt-get update
sudo apt-get install -y build-essential pkg-config cmake clang libclang-dev curl ca-certificates file git xz-utils python3 dpkg-dev rpm libarchive-tools libxkbcommon-dev libxkbcommon-x11-dev libwayland-dev libx11-xcb-dev libxcb1-dev libfontconfig1-dev libfreetype6-dev libdbus-1-dev libasound2-dev libgtk-3-dev libglib2.0-dev-bin librsvg2-common
```

The iOS Simulator needs macOS, Xcode with an iOS Simulator runtime, and CocoaPods. No Apple developer account is needed for a Simulator build.

Remote hosts accessed through SSH need `sqlite3` on PATH once their public daemon database exists. Minicode uses it for a read-only identity check before staging files or running a launcher. If it is missing, install it on that host and retry; Minicode does not install it automatically. A fresh remote directory needs no database reader for its first setup.

## Build and exercise the desktops

The desktops are native GPUI applications: Minicode Public and MiniBot Public. Build both shipping binaries with:

```sh
pnpm build
```

These are debug builds. A debug app uses the development namespace, `~/.minicode-public/dev`, and starts its daemon as a background process instead of installing a login service. It needs the daemon's path in `MINICODE_PUBLIC_HOST_BIN`; without it, the app reports `not_installed`. To run Minicode from source on macOS or Linux:

```sh
(cd backend && cargo build --locked -p minicode-host)
MINICODE_PUBLIC_HOST_BIN="$PWD/backend/target/debug/minicode-public-host" desktop/target/debug/minicode-native
```

On Linux, build and run Minicode with the same commands. Pairing and peer credentials need the Secret Service keyring described in [Install on Linux](#install-on-linux).

On a Metal-capable Mac, use the real-daemon headless runner for isolated development rather than an installed service:

```sh
pnpm --filter @minicode/desktop-replay run build
pnpm --filter @minicode/desktop-replay run replay --app minicode --scenario chat --out /tmp/native-chat-proof
pnpm --filter @minicode/desktop-replay run replay --app minibot --scenario home --out /tmp/native-home-proof
```

Replay owns ephemeral daemon/app roots and a fake harness. It never opens a window on your screen. See [test/TESTING.md](test/TESTING.md) for scenarios, deadlines and evidence.

Install `cargo-nextest` for both Rust gates. Run the three gates one at a time on a shared machine.

## Open the apps on sample data

`pnpm demo` opens an app on fictional sessions for screenshots and recordings. Nothing reaches a real machine, account or saved setting.

```sh
pnpm demo --list
pnpm demo                                   # Minicode desktop, agents case
pnpm demo --app minibot                     # MiniBot desktop, home case
```

The desktop apps run from `desktop/target/release`; build them once with `(cd desktop && cargo build --release --locked --bin minicode-native --bin minibot-native)`, or pass `--bin`. Each run starts the mock server, gives the app a new temporary data root, and deletes it when you quit the app or press Ctrl-C. Notifications and the dock badge stay silent. Running again starts from the fixtures. MiniBot's `home` case opens the set-up home chat: send any prompt for a running turn, an approval you can Allow or Deny, and a streamed reply. Cases listed as display only show a fixed state whose controls do not resolve.

The phones use their installed debug build. Build and install it on a simulator or emulator once, without Expo's Metro:

```sh
pnpm --filter @minicode/minicode-mobile exec expo run:ios --no-bundler --device <simulator>
pnpm --filter @minicode/minibot-mobile exec expo run:ios --no-bundler --device <simulator>
pnpm --filter @minicode/minibot-mobile exec expo run:android --no-bundler --device <emulator>
```

If MiniBot was installed with the regular Android command using `--port 8082`, rebuild and reinstall it with the `--no-bundler` command above before using the demo; that build must use the default port 8081.

Then `pnpm demo --app minicode --platform ios --device <simulator udid>` starts Metro for that app with its sample source and restarts the app on it; MiniBot takes `--platform ios` or `android`. Android needs an emulator serial such as `emulator-5554`; the emulator's debug build loads JavaScript from the host's `127.0.0.1:8081` (`10.0.2.2:8081` inside the emulator), so MiniBot's Android Metro serves port 8081 on IPv4 loopback, without `adb reverse`. Without `--device`, the launcher prints the command that opens the app. It refuses a Metro port that is already in use instead of sharing it, and never opens a physical phone. Metro's output appears in the terminal; React Native's in-app warning notifications stay hidden while sample data shows. To reset, relaunch the app or reload JavaScript; Ctrl-C closes the app, then Metro. Sample data lives in memory and in a folder of the app's caches that each start empties; the installed app's machines, tokens, drafts and caches are never read.

## CI verification

The [CI workflow](.github/workflows/ci.yml) checks the proposed merge for PRs into `develop` and `main`. It also checks the resulting commit when either branch advances. In GitHub Actions, select **CI** and then **Run workflow** to run the same gates on demand.

| Job | Command | Branch protection |
| --- | --- | --- |
| Workspace (macOS) | `pnpm check` | Required |
| Backend (Linux) | `cargo xtask check` on x64 | Required |
| Native (macOS) | `pnpm check:native` on Apple silicon | Visible on each run. Keep it optional until the hosted runner passes a cold run. |

The native job checks for a Metal device and Xcode's shader tools before running the full gate. The first hosted run must establish whether the runner has enough disk and memory and can run the Metal tests within the job timeout. Until then, use a Metal-capable Mac for native acceptance. CI gates use synthetic fixtures and GitHub-hosted runners.

The weekly run at 03:17 UTC on Mondays checks the same backend gate on ARM64 on `mikhaben/minicode-public`'s default branch, `develop`. That covers a second shipping daemon architecture and picks up changes to the hosted image. PRs, branch pushes and manual runs each cancel older CI runs for the same PR or ref and event. The release publisher has its own concurrency group.

CI has read-only repository access and uses no signing secrets. PRs can restore cached dependencies. Protected-branch pushes save the pnpm store and Cargo caches, and the scheduled ARM64 job can save its own Cargo cache. CI retains failed gate logs for seven days. The Workspace job samples the runner's swap, free memory and Node process sizes every 15 seconds during `pnpm check` and keeps that log for seven days, whatever the result. `pnpm test` runs one package's suite at a time, so the two phone suites never share the runner's memory, and a failing suite does not stop the ones after it. See [workflow checks](test/TESTING.md#github-actions) for local validation.

## Run the iPhone app in the Simulator

```sh
pnpm --filter @minicode/minicode-mobile exec expo run:ios
```

Expo generates `mobile/minicode-mobile/ios/`, installs native dependencies, builds the app, and launches it in the Simulator with Metro. It starts with no machine and offers Add a machine; for sample sessions, see [Open the apps on sample data](#open-the-apps-on-sample-data). Pair it with a running daemon (Pair a device in the desktop's Settings → Connections shows a QR code and a link) to see sessions. Generated `ios/` files are ignored; change the app's Expo config or source instead. See [the mobile README](mobile/minicode-mobile/README.md) for the current feature limits and build-only commands.

## Run MiniBot

Mini pairs directly with live daemons. Its native desktop is `desktop/apps/minibot`; Settings → Machines requires explicit Install and Start for first local setup and shares Minicode's [local service controls](docs/features/connections.md#local-service-states).

The Expo app targets iOS and Android and pairs directly with machines. For iOS, use `pnpm --filter @minicode/minibot-mobile exec expo run:ios --port 8082` on a simulator or connected iPhone; camera capture needs a real device. Development builds accept `minibot-public://dev?scenario=…` demo links. The [mobile README](mobile/minibot-mobile/README.md#development) covers generated native projects and Android SDK/Gradle setup. `export:ios` and `export:android` only bundle JavaScript; they do not compile, install or validate native behavior.

See the [phone README](mobile/minibot-mobile/README.md) for live/demo boundaries and the synthetic source selector. Unsupported development previews never become fixture-backed live controls. Native proof recipes are in [the feature map](docs/features/README.md).

## Build the phone apps for your devices

Both phone apps ship as source. The Simulator needs no Apple or Expo account. To sign for your iPhone, copy [`.env.example`](.env.example) to `.env.local` at the repository root. Set `APPLE_TEAM_ID` to your team and, if needed, set `MINICODE_PUBLIC_IOS_BUNDLE_IDENTIFIER` or `MINIBOT_PUBLIC_IOS_BUNDLE_IDENTIFIER` to an ID registered to it. Use a paid Apple Developer account for the push entitlement. Private build overrides are ignored. Public builds cannot use either private app’s bundle ID.

Both Expo configs read root `.env` and `.env.local`; `.env.local` overrides `.env` and variables already in the build process override both. Unset values leave the checked-in app IDs in place and do not select an Apple team or Expo project. Keep tokens, key files and certificate passwords out of these files. Local Apple signing uses Xcode and Keychain; EAS and GitHub handle their own credentials. Private env files are not tracked, exported or uploaded to EAS.

Minicode's widgets and notification extension also need an App Group registered to your team. Register `group.com.mikeben.minicode.public` before generating the Xcode project. The two extension targets inherit the app's group entitlement and use bundle ID suffixes `.widgets` and `.notifications`.

Pairing and chat work without an Expo project; push notifications do not. Use an Expo project you own for each app. Copy its owner and project ID from the Expo dashboard to `MINICODE_PUBLIC_EXPO_OWNER` and `MINICODE_PUBLIC_EXPO_PROJECT_ID`, or the equivalent `MINIBOT_PUBLIC_EXPO_OWNER` and `MINIBOT_PUBLIC_EXPO_PROJECT_ID`. Do not put personal project settings in `app.json`. Then give Expo the push credentials:

- **iPhone.** Run `eas credentials` from the app's folder, choose iOS and set up a push notifications key. Apple issues the key only to a paid developer account.
- **MiniBot on Android.** Put your Firebase project's client config at `mobile/minibot-mobile/google-services.public.json` for local builds. The file is ignored and not uploaded by EAS; `google-services.json` is not used. Generate an FCM V1 service account key in Firebase and upload it with `eas credentials` (Android, then Google Service Account, then the FCM V1 push key). Keep the service account key outside the checkout; it is not the client config.

The preview profiles do not prompt for push setup, so these steps also apply to EAS preview builds. [Expo push setup](https://docs.expo.dev/push-notifications/push-notifications-setup/) · [FCM V1 credentials](https://docs.expo.dev/push-notifications/fcm-credentials/)

With Developer Mode on and the iPhone connected to Xcode, run the command for your app:

```sh
pnpm --filter @minicode/minicode-mobile ios:device
pnpm --filter @minicode/minibot-mobile exec expo run:ios --device --port 8082
```

Expo builds a debug app signed with your Apple team, installs it on the iPhone you pick and starts Metro. Keep the Mac and phone on the same network while using the debug app. For an app that runs without Metro, use an EAS preview build.

If Expo says it found no provisioning profile, open the generated `ios/` workspace in Xcode, select your team and the connected iPhone, then build with automatic signing to create the profiles. Run the Expo command again.

For an Android debug build of MiniBot, use `MINIBOT_PUBLIC_ANDROID_PACKAGE` if you need a different application ID. It must match your Firebase client config if you use push. With Android Studio, an Android SDK and an emulator or USB-debugging device available, run:

```sh
pnpm --filter @minicode/minibot-mobile exec expo run:android --device --port 8082
```

## Install the iPhone apps (EAS preview builds)

EAS preview builds are ad hoc builds signed for iPhones registered to your Apple Developer account. Set the local owner and project ID first so the EAS CLI can find your project. In each project's EAS **preview** environment, set the same Expo owner, project ID, Apple team and any bundle ID override you use locally. The cloud worker does not receive your local env files. Put signing and push credentials in EAS's credential store, not in app config or `EXPO_PUBLIC_*` variables. The checked-in profiles live in [Minicode's eas.json](mobile/minicode-mobile/eas.json) and [MiniBot's eas.json](mobile/minibot-mobile/eas.json).

Build from the app's folder, so EAS finds `eas.json` (the `eas` CLI is installed globally and logged in to your Expo account):

```sh
(cd mobile/minicode-mobile && pnpm deploy:ios-preview)
(cd mobile/minibot-mobile && pnpm deploy:ios-preview)
```

The root [.easignore](.easignore) controls what EAS uploads, including exclusions for Git history and maintainer documents. EAS installs the pnpm workspace, generates `ios/` and builds in the cloud. The first build asks you to sign in to Apple and uses your distribution certificate and ad hoc provisioning profile. Choose your iPhone from the device list. When the build finishes, open its link or QR code on the iPhone to install it.

An iPhone that isn't in the profile can't install the build. Register it with `eas device:create`, then build again; EAS regenerates the profile with the new device. On the iPhone, internal builds need Developer Mode (Settings → Privacy & Security → Developer Mode).

An agent, or any shell without a terminal, builds with `eas build --platform ios --profile preview --non-interactive --no-wait` from the app's folder. That mode reuses Expo's stored credentials without logging in to Apple or checking them. A new capability or device requires a refreshed ad hoc profile; reusing an invalid profile can fail in the cloud and consume a build. Without configured App Store Connect API credentials for `--refresh-ad-hoc-provisioning-profile`, run `pnpm deploy:ios-preview` per app in a real terminal to refresh it. Do not script Apple's interactive prompts. Ctrl+C after the upload leaves the cloud build running.

Each app's version comes from `version` in its `app.json`; EAS manages the build number remotely (`appVersionSource: remote`).

## Release

### Branches and protection

Contributors open PRs into `develop`, the default branch. Promote to production through a PR from this repository's `develop` to `main`. Use merge commits so the promoted commits stay in the shared history. Publication starts only when the maintainer pushes a new version tag on the promoted history.

The [branch ruleset](.github/rulesets/protected-branches.json) requires PRs, the Workspace (macOS) and Backend (Linux) jobs, and resolved review threads. A sole maintainer can merge without a code review approval. The maintainer's PR-only bypass is for emergencies and leaves a PR record. Record the reason in the PR.

Keep approval enabled for first-time contributors' fork workflows in the repository's Actions settings. When a run awaits approval, review the proposed changes, including any workflow or build changes, before approving it. [Approving runs from forks](https://docs.github.com/en/actions/how-tos/manage-workflow-runs/approve-runs-from-forks)

The release tag rulesets give only the maintainer permission to [create `v*` tags](.github/rulesets/release-tag-creation.json) and prevent [tag updates and deletion](.github/rulesets/release-tag-immutability.json). GitHub applies these protections after a repository admin installs the definitions. Public repositories on GitHub Free support branch and tag rulesets. Private repositories require an eligible paid plan. [GitHub ruleset availability](https://docs.github.com/en/repositories/configuring-branches-and-merges-in-your-repository/managing-rulesets/about-rulesets)

Before the first tag, also turn on these repository settings and read each one back:

- **Release immutability.** A published release's assets and tag can't change, so an installed app's update and the daemon's remote downloads keep matching their checksums. After the first release, check that `gh api repos/<owner>/<repo>/releases/tags/<tag> --jq .immutable` prints `true`. [Immutable releases](https://docs.github.com/en/code-security/how-tos/secure-your-supply-chain/establish-provenance-and-integrity/prevent-release-changes)
- **Private vulnerability reporting.** Turn it on under Settings → Security. Then, signed out or as a non-admin account, check that **Report a vulnerability** appears under Security → Advisories. [Private reporting setup](https://docs.github.com/en/code-security/how-tos/report-and-fix-vulnerabilities/configure-vulnerability-reporting/configure-for-a-repository)
- **The `release` environment.** Create an environment named `release`, limit its deployment branches to `develop`, and store the signing and notarization secrets below in it rather than as repository secrets.

### Signing and the packaging smoke run

Each stable release publishes the daemon, desktop packages and the two Sparkle feeds from one commit. A new `v*` tag push starts the small [Release tag](.github/workflows/release-tag.yml) workflow, which has no permissions or secrets. After a successful hand-off, GitHub starts the [Release workflow](.github/workflows/release.yml) from the default branch, `develop`, so the tagged commit cannot change the code that decides whether it may release. That workflow first checks that the tag is on production `main`, that its version is newer than every published release and that both apps keep their pinned update keys. Only then do the signing jobs, which alone can use the `release` environment, check out the tagged commit. Both macOS apps and the daemon payload use the same Developer ID Application certificate. Packaging signs the apps and nested Sparkle code. The workflow notarizes and staples each app before signing and verifying its final ZIP and appcast. [Daemon signing credentials](backend/DEV.md#signing-secrets)

| `release` environment secrets | Purpose |
| --- | --- |
| `MINICODE_SPARKLE_PRIVATE_KEY` and `MINIBOT_SPARKLE_PRIVATE_KEY` | Sparkle private-key exports matching each app's pinned public key |
| Secrets `NOTARY_API_KEY_BASE64`, `NOTARY_KEY_ID` and `NOTARY_ISSUER_ID` | Base64-encoded App Store Connect team API `.p8` key and its key and issuer IDs |

Each app's Sparkle public key is pinned as `sparklePublicKey` in its `desktop/packaging/apps/<app>/app.json`. Before the first release, generate a separate key pair for each app with Sparkle's `generate_keys`, commit both public keys through the normal PR flow and store the private keys in the `release` environment. A release with no pinned key, a private key that doesn't match the pin, or a pin that differs from the latest release's fails before anything is signed: installed apps trust only the key they shipped with, so a changed key would strand them. Keep both private keys backed up. Each app verifies its appcast and ZIP with its own key. The workflow takes the feed host from `github.repository` and publishes both feeds and archives together. [Sparkle signing and publishing](https://sparkle-project.org/documentation/publishing/)

To check packaging on an approved revision already merged to `develop`, dispatch the build-only workflow on that branch. Dispatch from any other branch can't reach the `release` environment. It uses the certificate secrets, accepts matching `-dev` versions and uploads smoke artifacts without publishing a release. Build-only packages are not notarized or stapled and do not include Sparkle. Check those on the approved tagged release path.

```sh
gh workflow run release.yml --repo mikhaben/minicode-public --ref develop
```

Smoke artifacts include packaged-executable captures and logs. Linux jobs exercise deb and rpm installs and the AppImage as a non-root user under Xvfb, offline.

### Third-party notices

Every package carries the files [THIRD_PARTY_NOTICES.md](THIRD_PARTY_NOTICES.md) lists. Three of them are generated: `backend/crates.NOTICE`, `desktop/apps/minicode/crates.NOTICE` and `desktop/apps/minibot/crates.NOTICE` list the Rust crates compiled into the daemon and each app for its release targets, with each crate's license text. Each file records a digest of its lockfile, every Cargo manifest in the workspaces it builds from, [the cargo-about config](scripts/crate-notices/about.toml), [the template](scripts/crate-notices/notices.hbs) and the upstream license copies in [supplements](scripts/crate-notices/supplements). The notices assume the release builds' default features. `pnpm check` fails when a lockfile or manifest change leaves them stale, when a release build selects features, or when one carries cargo-about's generic license text for a crate that ships no license file. Regenerate them after any `Cargo.lock` or `Cargo.toml` change, with network access:

```sh
cargo install cargo-about --locked --version 0.9.3 --features cli --root /tmp/cargo-about-0.9.3
PATH=/tmp/cargo-about-0.9.3/bin:$PATH node scripts/crate-notices.mjs
```

The script refuses another cargo-about version and writes nothing when cargo-about would use its own SPDX text for a crate, which drops the crate's copyright line. Clarify that crate in `about.toml` with the license file from its repository at the published commit and that file's checksum, then run it again. When cargo-about cannot fetch the file, because the crate name covers several versions with different texts or its repository is not on GitHub, GitLab or Bitbucket, copy the upstream file into `supplements` and add its pinned URL to `supplements/sources.json`; `pnpm check` fails on a copy without a source.

### Publish from main

1. Before the first public release, complete the backend's [storage check](backend/DEV.md#before-the-first-public-release). On a release preparation branch, set the same stable version in `[workspace.package].version` in `backend/Cargo.toml` and in both `desktop/packaging/apps/{minicode,minibot}/app.json` descriptors. Run `(cd backend && cargo update --workspace --offline)`, regenerate the [crate notices](#third-party-notices), and include the resulting lockfile and notice changes in the PR to `develop`.
2. After the version PR merges and the release checks pass, open and merge the promotion PR from this repository's `develop` to `main`. Wait for CI on `main`. Tag the promotion merge commit with the matching `v<version>` and push that exact tag.
3. After publication, open a PR to `develop` for the next `-dev` version. Keep `main` on the promoted release.

```sh
tag=v0.2.0
promotion_commit=REPLACE_WITH_PROMOTION_MERGE_SHA
git fetch origin refs/heads/main:refs/remotes/origin/main &&
  test "$promotion_commit" = "$(git rev-parse refs/remotes/origin/main)" &&
  git tag -a "$tag" "$promotion_commit" -m "Minicode $tag" &&
  git push origin "refs/tags/$tag"
```

Use the approved version and merge SHA in that example. Watch the Release run that follows the tag's Release tag run, and check that the release has both appcasts and their archives, the daemon payload with its `LICENSE` and `crates.NOTICE`, the Linux packages, and `SHA256SUMS`. The release workflow must reject tagged commits outside `main`'s history. [Release workflow](.github/workflows/release.yml) · [Artifact matrix](desktop/scripts/release-plan.mjs)

Release checkouts require complete Git history (`fetch-depth: 0`); shallow checkouts are refused before path-limited provenance lookup. Local source builds follow [Install on macOS](#install-on-macos). `node desktop/scripts/release-plan.mjs --dry-run` validates the job/asset matrix without signing, downloading or publishing. Each package includes only its platform's daemon; the unchanged all-target manifest lets that daemon verify remote-platform files downloaded from the same release. Developer downloads resolve the repository from the checkout's GitHub origin; CI supplies `github.repository`. A source build cannot set up another platform's machine: a `-dev` build has no release from which to fetch its missing platform payload. Windows and Intel Macs are unsupported.

If an unpublished Release run fails for a transient reason, rerun it with `gh run rerun <run-id> --repo mikhaben/minicode-public`. If the code needs a fix, use a new higher version and promote it through the same PR flow. Keep existing tags at their original commits. The publish job checks the tag against every published stable version before moving the latest feed.

## Native packaging and installation

Native packaging identities, versions and assets belong to `desktop/packaging/apps/{minicode,minibot}/app.json`, consumed by both the Rust packager and JavaScript installer. The bundles are `Minicode Public.app` and `MiniBot Public.app`; archive names are `Minicode-darwin-arm64.zip` and `MiniBot-darwin-arm64.zip`. The apps share the [daemon lifecycle](docs/features/connections.md#local-service-states).

Each app icon has one Icon Composer source with light and dark appearances: `mobile/minibot-mobile/assets/mini.icon` (MiniBot's phone and desktop) and `mobile/minicode-mobile/assets/minicode.icon` (Minicode's phone, through `ios.icon`). After editing MiniBot's, rebuild the desktop set from a copy named `AppIcon.icon`, so the catalog's icon is `AppIcon`: `xcrun actool AppIcon.icon --compile <out> --app-icon AppIcon --platform macosx --minimum-deployment-target 14.0 --output-partial-info-plist <out>/p.plist`, then copy `Assets.car` and `AppIcon.icns` (as `icon.icns`) into `desktop/packaging/apps/minibot/icons/` and refresh the PNG and ICO sizes from `iconutil -c iconset <out>/AppIcon.icns`.

## Install on macOS

Use an Apple-silicon Mac. Complete [Setup](#setup), then commit tracked changes under `backend/` before packaging. From your checkout, build and install both apps:

```sh
pnpm --filter @minicode/desktop install:app --app minicode --app minibot
```

The installer builds one daemon payload for both apps, validates their payloads and shared helper signatures, asks before quitting each selected app, replaces its bundle under `~/Applications`, and opens it. A single `--app minicode` or `--app minibot` installs only that app; `--dry-run` prints the steps without building or replacing anything. It does not retire previews or their preferences.

Local builds need no Apple signing identity. [Building the payload locally](backend/DEV.md#building-the-payload-locally) explains support for shallow checkouts and missing GitHub origins, build stamps and unordered-update confirmation.

With `MINICODE_CODESIGN_IDENTITY` unset, local builds sign ad hoc and print: "Signed ad hoc: macOS will ask for this app's permissions again after each rebuild." To keep existing grants, set `MINICODE_CODESIGN_IDENTITY` in the repository root's ignored `.env.local` to the same identity used for the previous install, for example `"Apple Development: <name> (<team id>)"`. This selects a certificate already in Keychain. It is not a private key. From the repository root, pass that file to the existing installer:

```sh
node --env-file=.env.local desktop/scripts/install-app.mjs --app minicode --app minibot
```

The installer uses that identity for both apps and their shared daemon. It does not read a local env file unless you pass one. Tagged GitHub releases use their separate Developer ID signing environment.

Minicode can install and start the shared service on connect; Mini requires an explicit first Install and Start. Quitting either GUI leaves the daemon running. The [Connections feature](docs/features/connections.md#local-service-states) describes the controls and recovery for each state.

Once a macOS release is published, download its archive for Minicode or Mini and move the app into Applications. The source installer can also fetch a published tag using GitHub CLI 2.95.0 or later without logging in.

```sh
pnpm --filter @minicode/desktop install:app --app minicode --app minibot --release v0.2.0
```

The source installer checks the release checksum, payload stamp, and shared signing identity. The published apps check for updates automatically and offer **Check for Updates…** in each app menu. Installing an update requires user action. Source builds, previews, and build-only dispatch artifacts have Sparkle disabled. A move from an Apple Development build to a Developer ID release can require new macOS permission grants and daemon update confirmation. [GitHub CLI 2.95.0 release notes](https://github.com/cli/cli/releases/tag/v2.95.0) · [Desktop updates](docs/features/desktop-updates.md)

## Install on Linux

Use a desktop session with systemd user services and a running Secret Service keyring such as GNOME Keyring or KWallet's Secret Service support. Peer credentials never fall back to plaintext. A missing or locked keyring is reported when pairing needs to read or save credentials.

For the alpha, [run Minicode from source](#build-and-exercise-the-desktops). Once Linux packages are published, use the following instructions to install a release or update it. Choose `linux-x64` for x86_64 or `linux-arm64` for aarch64.

```sh
target=linux-x64; tag=v0.2.0
repo=OWNER/REPO
gh release download "$tag" --repo "$repo" --pattern "Minicode-$target.*" --pattern SHA256SUMS --dir minicode-release
(cd minicode-release && sha256sum --ignore-missing --check SHA256SUMS)
```

Do not install if any checksum fails. Use the same `target` variable in the following commands.

On Debian, Ubuntu, or Linux Mint:

```sh
sudo apt install "./minicode-release/Minicode-$target.deb"
```

On Fedora or a compatible RPM desktop:

```sh
sudo dnf install "./minicode-release/Minicode-$target.rpm"
```

For the AppImage, no root install is needed:

```sh
chmod +x "minicode-release/Minicode-$target.AppImage"
"./minicode-release/Minicode-$target.AppImage"
```

Native Linux runtime and packaging prerequisites are defined by `desktop/scripts/docker/linux-native.Dockerfile` and validated by `desktop/scripts/docker/linux-runtime.sh`; no browser engine runs in the desktop app.

AppImage also needs a compatible desktop and FUSE runtime. On Ubuntu 22.04/24.04, the FUSE 2 library packages are `libfuse2`/`libfuse2t64` respectively. If FUSE is unavailable, run with `APPIMAGE_EXTRACT_AND_RUN=1` before the AppImage command. Packages target glibc 2.35 or newer; they are not for musl-based distributions such as Alpine. There is no Linux `install:app` script.

Launch Minicode Public from the application menu, or run the AppImage. The app installs the daemon as `minicode-public-host.service` in your systemd user manager, and keeps it running after the window closes. Inspect it with `systemctl --user status minicode-public-host.service`; stop, start or restart it from this computer's entry in Settings → Connections.

The backend installer requires lingering so the service can outlive logout. With no unit file and no user-manager sockets, it can bootstrap a manager only when systemd reports that user's manager is inactive with no pending job. It then enables lingering, checks `Linger=yes` and rechecks service ownership before activation. An unreachable or unidentified manager is not proof of absence. If policy refuses and lingering is still off, installation fails with `linger_disabled`. An administrator must run:

```sh
sudo loginctl enable-linger "$(id -un)"
```

Then retry in Minicode. Uninstalling the service leaves lingering enabled because other user services may need it.

## Reset daemon data

The daemon's production/development namespaces are `~/.minicode-public/prod` and `~/.minicode-public/dev`. Never delete `~/.minicode-public` itself: it also holds managed worktrees. Before the first public release, schemas change in place and incompatible databases refuse startup instead of migrating or deleting themselves. The active harness login lives outside the daemon's namespace. Read [the backend's data-folder notes](backend/DEV.md#data-folders) for what a database-only versus namespace reset loses, parked-login recovery and backup/refusal handling.

When database preflight refuses an update, both apps show Update not installed with its message.
The serving daemon keeps running; that bundled candidate is not retried automatically. Read the
refusal and choose a build that can open the database, restore a suitable backup, or explicitly
reset data below. After resolving it, press Update to retry the candidate; bundling another build
also permits an automatic attempt. Restart alone does not resolve a database-format refusal.

Stop in the app or run `minicode-public-host service uninstall`, then quit both desktop apps before deleting data. Delete the named database and its `-wal` and `-shm` sidecars, or delete the namespace data folder only when you intend to erase all its daemon data. Reopen the app and choose Start for an intact install, Repair and Start for damage, or Install and Start when absent. The repair and install actions reinstall the bundled runtime and login service. Project checkouts are outside the namespace; devices may need pairing again.
