# Minicode

> [!WARNING]
> **Build-from-source alpha.** There are no downloadable releases yet. Expect bugs and breaking changes.

Minicode lets you work with coding agents on your own machines from a desktop or phone. The daemon on each machine runs the agents and owns their sessions. Pair another device to follow a session, send a prompt or answer an approval while the agent keeps working on its host.

- **Minicode** is the project and session workspace. It has native macOS and Linux desktops and an iPhone app.
- **MiniBot** (shown as **Mini** in the app) has one ongoing home chat per connected machine. It has a macOS desktop and an iOS and Android app. Its sessions are separate from Minicode's.

## Get started

1. Follow the [setup guide](DEV.md#setup), then [build and install on an Apple-silicon Mac](DEV.md#install-on-macos) or [run Minicode from source on Linux](DEV.md#build-and-exercise-the-desktops).
2. Install a supported agent CLI such as Claude Code or Codex on the machine where you want it to run, then sign in on that machine. Minicode starts the shared daemon when it connects. On MiniBot, open **Settings → Machines** and choose **Install and Start** on first setup.
3. To connect your phone, build the mobile app, then scan a pairing code from the desktop. The phone apps ship as source. [Phone build and signing guide](DEV.md#build-the-phone-apps-for-your-devices)

The daemon retains its sessions when you close the desktop app. Agent credentials and machine settings belong to each host.

## Development

See the development handbook for workspace setup and checks, and the feature map for where to work. [Development handbook](DEV.md) · [Feature map](docs/features/README.md)

Report security issues privately through GitHub or by email, as the security policy describes. Minicode is available under the MIT license. [Security policy](SECURITY.md) · [License](LICENSE)
