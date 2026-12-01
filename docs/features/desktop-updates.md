# Desktop updates

Tagged macOS releases of Minicode and Mini check for updates automatically. The user chooses when
to install and relaunch.

## Sub-features

- **Check.** Sparkle checks each app's signed feed in the background and on request.
- **Install.** Sparkle verifies the ZIP signature before extraction. The app and payload in the
  installed bundle share a Developer ID identity and [release version](../../DEV.md#release).

## How a user gets there

- Open the Minicode or Mini app menu and choose **Check for Updates…**.
- Open a tagged release app to start its automatic checks. Choose when to install from the update prompt.
- On Linux, use the [package or AppImage installation steps](../../DEV.md#install-on-linux).

## Where it lives

- [Updater startup and action](../../desktop/crates/platform/src/updater.rs)
- [Minicode app menu](../../desktop/apps/minicode/src/app_menu.rs) and [shared launcher and Mini menu](../../desktop/crates/launch/src/lib.rs)
- [Sparkle bundle signing](../../desktop/scripts/sparkle.mjs) and [notarization and feed signing](../../desktop/scripts/release-macos.mjs)
- [Release tag hand-off](../../.github/workflows/release-tag.yml) and [release workflow](../../.github/workflows/release.yml)

## How to prove it

Use two isolated app versions, a fixture feed, authorized test signing material, and the native
isolation described in [Testing](../../test/TESTING.md).

1. Choose **Check for Updates…** in each app menu and verify the request uses that app's feed. Observe a scheduled request without choosing Install. The GUI and daemon both keep running.
2. Serve a changed signed XML, then restore the XML and serve a modified ZIP. Both are rejected.
3. Restore the original files and cancel the update. The running app and daemon still serve.
4. Accept the valid update. Verify the new GUI version and confirm the same busy daemon keeps serving across the app relaunch. Keep the updater output and daemon lifecycle logs.

Run `node --test desktop/scripts/sparkle.test.mjs desktop/scripts/release-plan.test.mjs` from the root. To exercise the actual Sparkle signing tool on macOS, set `MINICODE_TEST_SPARKLE_DIR` to the verified Sparkle distribution for that run. Test daemon waiting with `cargo nextest run --locked -p minicode-connection --test lifecycle` from `desktop/`.

## Gotchas

- Source builds, previews and build-only dispatch artifacts have Sparkle disabled.
- Each app trusts the Sparkle key pinned in its `desktop/packaging/apps/<app>/app.json`. Installed apps reject a feed signed with any other key, so a release whose pin differs from the latest release's is refused before signing.
- Relaunching the new GUI brings its payload to the [existing service rules](connections.md#local-service-states). Running work delays replacement. A change of signing identity requires confirmation. Remote machines follow their [own update mode](../../backend/docs/protocol.md#machines).
- Both appcasts ship together. If just one GUI updates and installs a daemon with a different protocol, the other GUI may need its own update before it can reconnect. A GUI that already speaks the new protocol reconnects by itself once the daemon changes.
