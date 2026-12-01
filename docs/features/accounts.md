# CLI accounts and usage

Claude Code, Codex, Pi and OpenCode own their sign-in on the selected machine. Minicode does not store a login, switch accounts, poll a usage meter or spend a reset. A turn can still report an authentication or billing refusal and an observed quota deadline.

Codex reports a deadline only from a matching exhausted window observed during the current attempt. An earlier turn, a retry that lost its timing, and other limit buckets do not supply a deadline.

## How a user gets there

When a turn reports an authentication problem, use the selected machine's provider CLI to sign in. Use the same data folder that the machine's provider settings name. A quota deadline does not send another turn; Resume on the same session is an explicit action.

## Where it lives

- [Provider folders](../../backend/crates/core/harness/src/data_folders/configuration.rs) validates marker names and saves only the selected harness's path. Running processes keep the environment they launched with.
- [Launch composition](../../backend/server/src/daemon/compose.rs) registers the four harnesses, their shared settings and model catalogs.
- [Codex refusals](../../backend/crates/core/integrations/src/codex/protocol/refusals.rs) and [OpenCode refusals](../../backend/crates/core/integrations/src/opencode/events/refusals.rs) keep provider messages and turn-level refusal reasons. [Chat](chat.md) covers explicit Resume and Dismiss.

## How to prove it

Use isolated data and fake CLIs as described in [TESTING.md](../../test/TESTING.md), never a real login, Keychain or provider. The [daemon boot case](../../backend/server/tests/it/daemon/compose.rs) checks that it registers no custody APIs or database tables. The [folder cases](../../backend/server/tests/it/providers/folders.rs) verify concurrent changes, the resolved launch paths and an unchanged synthetic credential marker. The four [harness replays](../../backend/server/tests/it/harness/golden.rs) and the [CLI refusal cases](../../backend/server/tests/it/sessions/usage_limit.rs) connect the real daemon's provider HTTP port to a failing local endpoint and check that nothing reaches it. The [resume cases](../../backend/server/tests/it/sessions/usage_resume.rs) check the original session across a restart and an explicit retry.

The [Minicode phone cards](../../mobile/minicode-mobile/src/chat/cards.test.tsx) and [MiniBot phone conversation](../../mobile/minibot-mobile/src/live/Conversation.test.tsx) render observed quota, Dismiss, explicit Resume and sign-in guidance naming the selected machine. The desktop [settings contract](../../desktop/apps/minicode/src/settings/sections/tests.rs) checks that the account page is absent. The [usage-limit capture](chat.md#how-to-prove-it) checks the desktop's observed and unknown reset states and CLI sign-in. Minicode iOS retains the Sessions widget and push updates; its snapshot no longer carries account usage.
