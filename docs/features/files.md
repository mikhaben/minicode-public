# Explorer and file editor

Minicode desktop opens machine files in tabs. Text is editable; images have a read-only viewer.

## Sub-features

- `source`: UTF-8 text opens even with an unknown extension, a dotfile name or no extension.
- `document-preview`: Markdown opens as a preview; SVG opens as XML source. Both have Source and
  Preview controls and remember the chosen view while the app runs.
- `save`: ⌘S and File ▸ Save write the focused text file, including dotfiles such as `.env`,
  from its text, its find bar or its Preview. File ▸ Save is disabled when no file holds focus;
  the in-window File menu on Linux and Windows saves the active tab's focused file. A clean file
  can be saved again. Failures stay in the footer as `Save failed: …` and keep the typed text
  unsaved. A save while the file's machine is offline fails at once and queues nothing;
  ⌘S saves again after it reconnects.
- `unsaved-guards`: ⌘Q, the Dock's Quit and logging out on macOS, closing a window, Reload, closing
  tabs, archiving or deleting a session, archiving a project and deleting in Explorer ask before
  discarding unsaved files. Quit and window close ask once however often they are requested; Cancel
  keeps every buffer. The Dock's Quit and logging out are cancelled while the question is open;
  answering Quit then quits, but a cancelled logout has to be started again. Closing the last file
  tab, after any question, leaves an empty workspace. Explorer's Delete question counts the open
  files with unsaved edits but does not pause automatic saves. While any other of these questions
  is open, automatic saves wait; answering No or Cancel restarts the typing timer. After Yes on archiving or deleting a session or a project, they keep
  waiting until the request ends: success closes the tabs without writing, and a failure keeps the
  tab and restarts the timer. Each question and request pauses them on its own, so one ending never
  resumes saves another still holds; they resume when the last one ends, and never for a window
  closed or reloaded with Yes. An automatic save still formatting when they start to wait writes
  nothing; ⌘S still writes.
- `save-modes`: Settings > Chat > Editor > Save is Manual (default), After typing stops or On
  focus loss, stored on the machine as two flags: `editor.autosave` (After typing stops; it wins
  when both are set, so an older stored `true` keeps that mode) and `editor.saveOnFocusLoss`.
  After typing stops saves one second after the last edit. A ⌘S refused while that timer is
  pending puts the timer back; a refused timed save waits for the next edit. On focus loss saves a changed file when
  keyboard focus leaves it for another tab, panel or overlay, or when its window stops being the
  app's main window (another Minicode window or another app); its own find bar, Preview view and
  review comment box are still the file, and it starts no timer. Neither mode writes a clean file
  or a revision already being written. When the file changed elsewhere, neither mode writes: the
  footer shows the conflict with `Discard edits and reload`, and the typed text stays. File ▸
  Autosave is checked for either automatic mode; choosing it from Manual picks After typing stops,
  and from either automatic mode picks Manual. ⌘S works in every mode.
- `images`: supported raster images open with fit and zoom controls.
- `unreadable`: binary and non-UTF-8 files show their byte count, not an empty editor. Failed size
  inspection keeps the original read error and explains why the size is unavailable.
- `phone-preview`: both phones open SVG as source, unknown-extension UTF-8 as text and unreadable
  files as a byte-count state. Supported photos and Markdown retain their existing renderers.

## How a user gets there

- Open a session, select Explorer and click a file. Clicking another file can replace a clean
  preview tab; editing pins it.
- Go to File and file references in the conversation also open the editor. A line reference opens
  the source view, including Markdown and SVG.
- Changes opens a review tab with the source and Git baseline.

## Where it lives

- [tree_event](../../desktop/apps/minicode/src/workspace/filesystem.rs#L359) routes
  Explorer events into tabs; [sync_preview](../../desktop/apps/minicode/src/workspace/panes.rs#L5)
  selects the image viewer or editor.
- [EditorPane](../../desktop/apps/minicode/src/files/editor_pane.rs) reads, edits and reports
  unreadable files, and watches its editor, preview and window for focus loss; the editor counts
  its find and replace fields as itself (`Editor::contains_focused`) and emits
  `EditorEvent::SearchFocusLeft` when one of them loses focus;
  [Saver](../../desktop/apps/minicode/src/files/saver.rs) formats, queues and writes saves against
  the last known disk text and owns the save status; the editor's ⌘S binding emits
  `EditorEvent::SaveRequested` from [its actions](../../desktop/crates/editor/src/element/actions.rs);
  the Save row is in [the Chat settings page](../../desktop/apps/minicode/src/settings/remaining/chat.rs); [DocumentPreview](../../desktop/apps/minicode/src/files/document_preview.rs)
  draws Markdown and SVG, its Markdown as rows of the shared
  [DocumentList](../../desktop/crates/ui/src/document.rs), which the artifact pane also uses.
- [ImageFile](../../desktop/apps/minicode/src/files/preview.rs) draws raster images;
  [file preview rules](../../desktop/crates/client/src/rules/file_preview.rs) classify their paths
  and sniff their bytes.
- [Editor language registry](../../desktop/crates/syntax/src/editor.rs) maps file names to bundled
  highlight grammars; [daemon file reads](../../backend/crates/features/workspace/src/files/read.rs#L81)
  enforce UTF-8 and the text size limit.
- [Phone preview rules](../../packages/core/src/filePreview.ts) and
  [FilePreviewPage](../../packages/ui-native/src/FilePreview.tsx) own the separate read-only phone
  surface.

## How to prove it

Use the isolated mock world and off-screen native tools in [test/TESTING.md](../../test/TESTING.md).

- Click `icon.svg` in Explorer: XML is visible and highlighted. Click Preview: the drawing appears.
  Click Source: the same editable text returns.
- Open `notes.unregistered`, `LICENSE` and a dotfile: the text appears without requiring a known
  language. Open `Cargo.lock`, `Makefile`, `.env`, `.mts`, `.cts`, `.nix`, `.luau` and `.zig` files:
  the editor selects the bundled grammar.
- Expand `assets`, click `logo.png`: the image viewer appears. Click `archive.bin`: the editor
  reports `Binary file, 4 bytes` without a text buffer or save action.
- Capture the SVG source, SVG preview, raster viewer and binary state.
- `capture_dotenv_command_s_save_states` (same output variable, `save/`) opens `.env` from Explorer
  in the real shell, types, presses `{"key":"s","meta":true}` and waits on the footer's
  `editor-save-status` locator for Saved, a refused write and a conflict;
  `capture_editor_save_setting` (`SETTINGS_KIT_CAPTURE_OUT`) draws the Save row in all three choices.
- `capture_explorer_file_kinds` uses `EXPLORER_CAPTURE_OUT` and the [off-screen capture convention](../../test/TESTING.md#native-test-clocks-and-isolation). Its driver waits for Explorer and clicks each file; a parity editor expectation alone does not open one.
- Open a `.env`, type a line and press ⌘S: the footer reads `Saved` and the file on disk has the
  line. Press ⌘S again: it saves again without an error.
- Choose Settings > Chat > Save > After typing stops, open a file and type: about a second later
  the footer reads `Saved`.
- Choose Settings > Chat > Save > On focus loss, open a file, type, then click another Explorer
  file or switch apps: the first file is written once. Close a dirty tab and answer the prompt
  with Yes: nothing is written. Change the file elsewhere before leaving it: the disk keeps the
  other change and the footer offers `Discard edits and reload`.
- On either phone, tap an SVG, unknown-extension text or binary attachment. The read-only File
  page shows source, text or a byte-count state and keeps Close available; SVG must not open Photo.

Automated: `files::editor_pane::control_tests` (⌘S through the editor keymap, the typing timer
and its reschedule after a refused ⌘S, switching to Manual, focus-loss saves, refused and held writes, external changes),
`rules::settings::editor_save_tests` in `minicode-app-client`, the `settings/merge` vectors,
`workspace::flow::mock::editor_files::on_focus_loss_saves_a_dotenv_when_another_explorer_file_takes_focus_and_a_discarded_tab_writes_nothing`,
`workspace::flow::mock::editor_files::on_focus_loss_treats_the_find_and_replace_bars_as_the_file_and_saves_once_when_focus_leaves_them`,
`workspace::flow::mock::editor_files::leaving_the_find_bar_saves_nothing_when_files_save_manually_or_after_typing`,
`settings::remaining::tests::each_save_choice_persists_on_the_machine_and_an_older_autosave_preference_reads_as_after_typing`,
`files::editor_pane::save_conflict_tests` (an edit before the watch's first disk check, and a
real change elsewhere, in both automatic modes), `files::editor_pane::offline_save_tests`,
`files::saver::watch_tests`, `files::saver::hold_tests`, `workspace::flow::mock::save_keys`,
`workspace::flow::mock::unsaved_guards`, `workspace::flow::mock::discard_holds`, the ⌘Q, native
quit and window-close tests in `workspace::flow::windows`,
`desktop/crates/ui/tests/should_terminate.rs`, `app_menu::tests`, `workspace::menu_bar::tests`,
`settings::remaining::tests::a_refused_second_write_when_choosing_on_focus_loss_leaves_manual_and_names_the_failure`,
`files::editor_pane::file_kind_tests`, the `minicode-syntax` `file_kinds` integration
target and `desktop/apps/minicode/tests/editor_pane.rs`.
Phone checks: `packages/core/src/filePreview.test.ts`, `packages/ui-native/src/FilePreview.test.tsx`,
`mobile/minicode-mobile/src/chat/attachments/MessageAttachments.test.tsx` and
`mobile/minibot-mobile/src/live/Attachment.test.tsx`.

## Gotchas

- Editor callbacks such as `on_comment` run while the editor is being updated, so they must not
  read the editor. Save is an `EditorEvent` instead: GPUI delivers it after the update, so the
  saver can read the text. A synchronous save callback aborted the app on ⌘S
  (`cannot read Editor while it is already being updated`).
- Switching files can stop drawing an editor before focus moves, and GPUI then reports no
  focus-out. `EditorPane::set_active(false)` also saves when the pane held focus as it was hidden.
  A closed tab is dropped without being deactivated, so a discarded buffer is never saved.
- A native confirmation sheet takes key status from its window, which stays main. Focus-loss saving
  checks `cx.active_window()` so a sheet does not save a file the user is about to discard. The
  test platform cannot show a sheet; that case is proven only by reading the code.
- Every write carries the text last read from disk as `expected`. A file changed elsewhere, renamed
  or deleted refuses the write and keeps the buffer. The watch's first stat always reports a
  change, so a disk notice while the buffer is dirty reads the file and marks a conflict only when
  its text differs from that baseline; an answer that arrives after a newer save started is
  dropped. An automatic save skipped for a marked conflict shows it in the footer instead of
  staying silent.
- One shared watch entry serves every open copy of a path. A save records the new mtime there,
  so it notifies the other copies itself; otherwise another tab or window would never see the
  change.
- ⌘S is bound twice: in the editor's text (`CodeEditor`, an editor event) and on the file pane
  (`FileEditor`, the pane's own action). The text binding handles it first, so one press saves
  once; the pane binding covers Preview and the find bar, which sit outside the text.
- AppKit's own terminate (Dock ▸ Quit, logging out) does not dispatch the Quit action. A vendored
  GPUI patch, `App::on_should_terminate`, answers `applicationShouldTerminate:`: while a file is
  unsaved it cancels the quit and shows the ⌘Q question. After Quit, the retried terminate proceeds
  only while every unsaved buffer is one the user agreed to discard, at the revision they saw. macOS
  cannot resume a cancelled logout. Tests drive the hook through the test platform; the AppKit
  selector itself is checked only by quitting a synthetic dev build by hand.

- When deliberately reviewing highlighting differences, `MINICODE_WRITE_SYNTAX_LEDGER=1` enables the [syntax corpus test](../../desktop/crates/syntax/tests/corpus.rs) to rewrite `known-differences.json`. Review the changes before accepting them; normal runs must reject new, changed or stale differences.

- A rendered SVG can be visually empty even when its source is valid. Source remains available
  if its image cannot be decoded.
- Raster routing is extension-based; byte sniffing validates the image after opening. A raster
  image with an unknown extension is not automatically routed to the image viewer.
- The daemon's text cap is shared by known and unknown extensions. The syntax corpus ledgers pin
  grammar differences; extending file-name recognition does not rewrite the frozen React vectors.
- The phones have no Explorer or editable file tabs. Their shared preview classifies unknown
  files by contents, not extension: the initial text choice does not mean a binary is readable.
