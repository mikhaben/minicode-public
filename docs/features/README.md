# Minicode feature map

What the apps do for their users, one file per feature: where its code lives, how to prove it in
the running app, and its traps. The tools that drive the app are in
[test/TESTING.md](../../test/TESTING.md).

| Feature | File | Read when |
| --- | --- | --- |
| Start a Minicode session or use MiniBot's home, send prompts, read the reply | [chat.md](chat.md) | the composer, sending, streaming or the transcript changes |
| Show an agent's charts, numbers and drawings in its reply | [visuals.md](visuals.md) | `minicode-cli visuals`, the visual catalog, `visual` blocks, their drawing or the Mermaid look change |
| Show session badges and enable local machine plugins | [plugins.md](plugins.md) | badge commands, composer pills, plugin manifests, execution or Settings > Plugins changes |
| Approve a tool call in either native app | [approval.md](approval.md) | approval requests, Allow or Deny, or Stop during a request change |
| Sign in to a provider CLI, select its data folder or recover from a turn refusal | [accounts.md](accounts.md) | CLI folder selection, sign-in guidance or observed quota and refusal handling changes |
| Minicode session list: filters and archive | [sessions.md](sessions.md) | the session list, its filters or archiving changes |
| MiniBot Archive: open archived chats on desktop and phone | [sessions.md](sessions.md) | MiniBot's archive listing, paging, row actions or bulk deletion changes |
| Automations and MiniBot routines: the Automations page, results in chats, run sessions, Run history, the rail dot, `@@` mentions, palette search and `minicode-cli automations` | [automations.md](automations.md) | how an automation runs, delivers, pauses or reports, or any of its entry points change |
| Recover native source, paired-peer and SSH connections | [connections.md](connections.md) | ticketed peer transport, network return, wake, window activation or liveness changes |
| Update Minicode and Mini on macOS | [desktop-updates.md](desktop-updates.md) | Sparkle, desktop packaging, trust keys, appcasts or release versions change |
| Name, protect and clean up a machine's worktrees | [worktrees.md](worktrees.md) | branch naming, cleanup rules, local-file policy or removal activity changes |
| Open and edit files from Explorer, preview documents and images | [files.md](files.md) | file opening, source/preview mode, language recognition or unreadable files change |
| Give a Minicode project a name, colour and None, Icon, Mascot or Logo mark | [projects.md](projects.md) | the Project appearance popover or any place that draws a project mark changes |
| How long ago, dates, clock times and durations in both apps | [time.md](time.md) | any screen shows a time, or a time rule or its wording changes |
| Minicode desktop's History tab: commit graph, author avatars and the author card | [history.md](history.md) | `git.history`, `git.commitAuthors`, the lane graph or the History tab's columns change |

Sweep order for a broad check: chat, visuals, plugins, approval, accounts, sessions, automations, connections, desktop updates, worktrees, files, projects, time, history.

Not mapped yet: Inbox, Notes, Search, the Changes tab, Terminal,
other Settings pages, projects beyond their appearance, Minicode's model and mode pickers, MiniBot's other screens, and other phone screens.
