use std::fs;
use std::path::Path;

use minicode_connection::link::ConnectInfo;

use super::*;
use crate::support::{node_missing, serve};
use crate::window::state::{MAIN, restored};
use crate::workspace::snapshot;

fn stored_snapshot(root: &Path) -> String {
    DeviceSettings::load(root)
        .get(snapshot::KEY)
        .unwrap_or_default()
        .to_owned()
}

fn stale_snapshot(root: &Path) {
    DeviceSettings::load(root)
        .set(snapshot::KEY, "{}")
        .expect("another window stored an older snapshot");
}

type Served = (crate::support::MockServer, tokio::runtime::Runtime);

fn opened<'a>(cx: &'a mut TestAppContext) -> Option<(Flow<'a>, Served)> {
    if node_missing() {
        eprintln!("skipped: node is not on PATH, so the mock server cannot start");
        return None;
    }
    let runtime = minicode_connection::runtime().expect("the connection runtime");
    let server = serve("demo");
    let source = Arc::new(ConnectInfo {
        url: server.url.clone(),
        ticket: server.ticket.clone(),
    });
    let mut flow = start(cx, runtime.handle().clone(), source);
    flow.open("session-2");
    let workspace = flow.workspace.clone();
    flow.cx
        .update(|window, cx| crate::window::watch(&workspace, MAIN, window, cx));
    Some((flow, (server, runtime)))
}

#[gpui::test]
fn quitting_saves_every_window_and_a_failed_save_keeps_the_app_open(cx: &mut TestAppContext) {
    let Some((flow, _served)) = opened(cx) else {
        return;
    };
    let root = flow.data.path().to_owned();
    stale_snapshot(&root);
    assert!(flow.cx.cx.update(crate::window::persist_every_window));
    assert!(
        stored_snapshot(&root).contains("session-2"),
        "quit stores the open tabs"
    );

    stale_snapshot(&root);
    fs::create_dir(root.join("device-settings.json.tmp")).expect("a blocked staging file");
    assert!(!flow.cx.cx.update(crate::window::persist_every_window));
    let problems = flow
        .workspace
        .read_with(flow.cx, |workspace, _| workspace.problems.clone());
    assert!(
        problems
            .iter()
            .any(|problem| problem.starts_with("Quit stopped: Saving device settings")),
        "{problems:?}"
    );
}

#[gpui::test]
fn closing_a_window_saves_its_tabs_and_its_bounds(cx: &mut TestAppContext) {
    let Some((flow, _served)) = opened(cx) else {
        return;
    };
    let root = flow.data.path().to_owned();
    stale_snapshot(&root);
    let bounds = flow.cx.update(|window, _| window.window_bounds());
    assert!(flow.cx.simulate_close());
    assert!(stored_snapshot(&root).contains("session-2"));
    assert_eq!(restored(&DeviceSettings::load(&root), MAIN), Some(bounds));
}

#[gpui::test]
fn new_window_opens_a_second_workspace_where_that_window_was_last_left(cx: &mut TestAppContext) {
    let Some((flow, _served)) = opened(cx) else {
        return;
    };
    let root = flow.data.path().to_owned();
    let left = gpui::WindowBounds::Windowed(gpui::Bounds {
        origin: gpui::point(gpui::px(120.), gpui::px(80.)),
        size: gpui::size(gpui::px(900.), gpui::px(640.)),
    });
    DeviceSettings::load(&root)
        .update(crate::window::state::KEY, |text| {
            crate::window::state::stored_with(text, "window-1", left)
        })
        .expect("a saved second window");
    let (opened_root, fresh_root) = (root.clone(), root.clone());
    flow.cx.update(|_, cx| {
        crate::window::install(
            move |label, cx| crate::app::open_window(None, &opened_root, false, label, cx),
            move |cx| crate::app::workspace_for(None, &fresh_root, false, cx),
            cx,
        )
    });
    flow.workspace.update_in(flow.cx, |workspace, window, cx| {
        workspace.invoke(
            &crate::shortcuts::Invoke {
                command: "App: New Window".into(),
            },
            window,
            cx,
        )
    });
    flow.cx.run_until_parked();
    let (windows, workspaces) = flow
        .cx
        .update(|_, cx| (cx.windows().len(), crate::window::workspaces(cx).len()));
    assert_eq!((windows, workspaces), (2, 2));
    let second = flow
        .cx
        .update(|_, cx| {
            cx.windows()
                .into_iter()
                .find_map(|window| window.downcast::<crate::offline::Shell>())
        })
        .expect("the new window");
    let shown = flow
        .cx
        .update(|_, cx| second.update(cx, |_, window, _| window.window_bounds()))
        .expect("the new window's bounds");
    assert_eq!(shown, left);
}

type ShellFlow<'a> = (Flow<'a>, Entity<crate::offline::Shell>, Served);

fn shell_flow(cx: &mut TestAppContext) -> Option<ShellFlow<'_>> {
    if node_missing() {
        eprintln!("skipped: node is not on PATH, so the mock server cannot start");
        return None;
    }
    let runtime = minicode_connection::runtime().expect("the connection runtime");
    let server = serve("demo");
    let source: Arc<dyn ConnectInfoSource> = Arc::new(ConnectInfo {
        url: server.url.clone(),
        ticket: server.ticket.clone(),
    });
    cx.executor().allow_parking();
    let (options, sent) = observed(crate::app::client_options());
    let data = tempfile::tempdir().expect("a temporary data root");
    let root = data.path().to_owned();
    let handle = runtime.handle().clone();
    let (shell, vcx) = cx.add_window_view(|window, cx| {
        let machines = cx.new(|_| Machines::new(handle, options));
        let machine = Machine::local(machines, source, cx);
        let (fresh_machine, fresh_root) = (machine.clone(), root.clone());
        crate::window::install(
            |_, _| Ok(()),
            move |cx| {
                crate::app::workspace_for(Some(fresh_machine.clone()), &fresh_root, false, cx)
            },
            cx,
        );
        let workspace = crate::app::workspace_for(Some(machine.clone()), &root, false, cx);
        crate::window::watch(&workspace, MAIN, window, cx);
        crate::offline::Shell::new(Some(machine), workspace, cx)
    });
    let workspace = shell.read_with(vcx, |shell, _| shell.workspace.clone());
    let mut flow = Flow {
        workspace,
        cx: vcx,
        sent,
        data,
    };
    flow.open("session-2");
    Some((flow, shell, (server, runtime)))
}

fn reload(flow: &mut Flow) {
    flow.workspace.update_in(flow.cx, |workspace, window, cx| {
        workspace.invoke(
            &crate::shortcuts::Invoke {
                command: "View: Reload".into(),
            },
            window,
            cx,
        )
    });
    flow.cx.run_until_parked();
}

fn shown(shell: &Entity<crate::offline::Shell>, flow: &mut Flow) -> Entity<Workspace> {
    shell.read_with(flow.cx, |shell, _| shell.workspace.clone())
}

#[gpui::test]
fn the_command_palette_names_reload_with_its_shortcut_and_runs_the_existing_reload_flow(
    cx: &mut TestAppContext,
) {
    let Some((mut flow, shell, _served)) = shell_flow(cx) else {
        return;
    };
    let first = flow.workspace.clone();
    flow.workspace.update_in(flow.cx, |workspace, window, cx| {
        workspace.open_palette(crate::palette::Mode::Commands, window, cx);
    });
    flow.cx.simulate_input("reload");
    flow.cx.simulate_a11y_activation();
    flow.cx.update(|window, cx| {
        window.refresh();
        window.simulate_next_frame(cx);
    });
    let controls = flow.cx.update(|window, _| {
        minicode_ui::a11y::Tree::read(window)
            .expect("the palette has an accessible tree")
            .controls()
    });
    assert!(
        controls
            .iter()
            .any(|control| control.name == "Reload Minicode ⌘⇧R"),
        "{controls:?}"
    );
    flow.cx.simulate_keystrokes("enter");
    flow.cx.run_until_parked();
    let fresh = shown(&shell, &mut flow);
    assert_ne!(
        fresh.entity_id(),
        first.entity_id(),
        "the palette reloads the window"
    );
    flow.workspace = fresh;
    flow.until("Reload preserves the selected session", |workspace, _| {
        (workspace.decks.active_session() == Some("session-2")).then_some(())
    });
}

#[gpui::test]
fn reload_rebuilds_the_window_from_its_saved_tabs_and_the_machine(cx: &mut TestAppContext) {
    let Some((mut flow, shell, _served)) = shell_flow(cx) else {
        return;
    };
    let first = flow.workspace.clone();
    reload(&mut flow);
    let fresh = shown(&shell, &mut flow);
    assert_ne!(fresh.entity_id(), first.entity_id(), "a new workspace");
    flow.workspace = fresh;
    flow.until("the reloaded window reopens its tab", |workspace, _| {
        (workspace.decks.active_session() == Some("session-2")).then_some(())
    });
}

fn edit_main(flow: &mut Flow) -> Entity<minicode_editor::Editor> {
    let root = flow.workspace.read_with(flow.cx, |workspace, cx| {
        workspace.tree_root(cx).expect("the session's project")
    });
    let main = format!("{root}/src/main.rs");
    flow.call::<minicode_connection::minicode_protocol::workspace::FilesWriteText>(
        minicode_connection::minicode_protocol::workspace::WriteTextParams {
            path: main.clone(),
            content: "fn main() {}\n".into(),
            expected: None,
        },
    );
    let actions = flow
        .view()
        .update(flow.cx, |view, cx| view.reply_actions(cx));
    flow.cx.update(|window, cx| {
        let path = minicode_ui::code_block::CodePath {
            path: "src/main.rs".into(),
            line: None,
        };
        (actions.open_path)(&path, window, cx);
    });
    let editor = flow.until("the file opens", |workspace, cx| {
        let file = workspace
            .decks
            .active_file()
            .filter(|file| file.path == main)?;
        let (pane, _) = workspace.editors.get(&file.id)?;
        pane.read(cx).editor().cloned()
    });
    editor.update(flow.cx, |editor, cx| {
        editor.update_model(cx, |model| {
            let end = model.len();
            model.edit(
                vec![(end..end, "// unsaved\n".into())],
                minicode_editor::Selection::new(end, end),
                minicode_editor::EditKind::Input,
            )
        })
    });
    flow.cx.run_until_parked();
    editor
}

#[gpui::test]
fn reload_with_an_unsaved_file_asks_cancel_keeps_the_edit_and_reload_discards_it(
    cx: &mut TestAppContext,
) {
    let Some((mut flow, shell, _served)) = shell_flow(cx) else {
        return;
    };
    let editor = edit_main(&mut flow);
    let first = flow.workspace.clone();
    assert!(first.read_with(flow.cx, |workspace, cx| workspace.has_unsaved_files(cx)));

    reload(&mut flow);
    flow.cx.simulate_prompt_answer(crate::confirm::CANCEL);
    flow.cx.run_until_parked();
    assert_eq!(shown(&shell, &mut flow).entity_id(), first.entity_id());
    assert!(
        editor
            .read_with(flow.cx, |editor, _| editor.model().text())
            .contains("// unsaved")
    );

    reload(&mut flow);
    flow.cx.simulate_prompt_answer(crate::window::RELOAD);
    flow.cx.run_until_parked();
    assert_ne!(shown(&shell, &mut flow).entity_id(), first.entity_id());
}

fn unsaved_shell(
    cx: &mut TestAppContext,
) -> Option<(ShellFlow<'_>, Entity<minicode_editor::Editor>)> {
    let (mut flow, shell, served) = shell_flow(cx)?;
    let editor = edit_main(&mut flow);
    assert!(
        flow.workspace
            .read_with(flow.cx, |workspace, cx| workspace.has_unsaved_files(cx))
    );
    Some(((flow, shell, served), editor))
}

fn kept(flow: &Flow, editor: &Entity<minicode_editor::Editor>) -> bool {
    editor
        .read_with(flow.cx, |editor, _| editor.model().text())
        .contains("// unsaved")
}

#[gpui::test]
fn command_q_with_an_unsaved_file_asks_once_cancel_keeps_it_and_quit_saves_the_tabs(
    cx: &mut TestAppContext,
) {
    let Some(((flow, _shell, _served), editor)) = unsaved_shell(cx) else {
        return;
    };
    let root = flow.data.path().to_owned();
    flow.cx.update(|_, cx| {
        cx.bind_keys([gpui::KeyBinding::new("cmd-q", minicode_launch::Quit, None)])
    });
    stale_snapshot(&root);

    flow.cx.simulate_keystrokes("cmd-q");
    flow.cx.run_until_parked();
    flow.cx.simulate_keystrokes("cmd-q");
    flow.cx.run_until_parked();
    let (question, _) = flow
        .cx
        .pending_prompt()
        .expect("⌘Q over an unsaved file asks first");
    assert_eq!(question, "Quit Minicode and discard unsaved changes?");
    flow.cx.simulate_prompt_answer(crate::confirm::CANCEL);
    flow.cx.run_until_parked();
    assert!(
        !flow.cx.has_pending_prompt(),
        "a second ⌘Q while asking does not stack another question"
    );
    assert_eq!(
        stored_snapshot(&root),
        "{}",
        "Cancel does not start quitting"
    );
    assert!(kept(&flow, &editor), "Cancel keeps the edit");

    flow.cx.simulate_keystrokes("cmd-q");
    flow.cx.run_until_parked();
    flow.cx.simulate_prompt_answer("Quit");
    flow.cx.run_until_parked();
    assert!(
        stored_snapshot(&root).contains("session-2"),
        "Quit stores the tabs and quits"
    );
}

#[gpui::test]
fn closing_a_window_with_an_unsaved_file_asks_cancel_keeps_it_and_close_removes_it(
    cx: &mut TestAppContext,
) {
    let Some(((flow, _shell, _served), editor)) = unsaved_shell(cx) else {
        return;
    };
    let root = flow.data.path().to_owned();
    let handle = flow.cx.update(|window, _| window.window_handle());
    stale_snapshot(&root);

    assert!(
        !flow.cx.simulate_close(),
        "the window stays open while it asks"
    );
    flow.cx.run_until_parked();
    assert!(
        !flow.cx.simulate_close(),
        "a second close does not close it"
    );
    flow.cx.run_until_parked();
    let (question, _) = flow
        .cx
        .pending_prompt()
        .expect("closing a window over an unsaved file asks first");
    assert_eq!(question, "Close this window and discard unsaved changes?");
    flow.cx.simulate_prompt_answer(crate::confirm::CANCEL);
    flow.cx.run_until_parked();
    assert!(!flow.cx.has_pending_prompt(), "it asked once");
    assert!(kept(&flow, &editor), "Cancel keeps the edit");
    assert_eq!(stored_snapshot(&root), "{}");

    assert!(!flow.cx.simulate_close());
    flow.cx.run_until_parked();
    flow.cx.simulate_prompt_answer("Close");
    flow.cx.run_until_parked();
    assert!(
        !flow.cx.cx.windows().contains(&handle),
        "Close removes the window"
    );
    assert!(stored_snapshot(&root).contains("session-2"));
}

fn quit_question(flow: &Flow) -> Option<String> {
    flow.cx.cx.pending_prompt().map(|(question, _)| question)
}

fn type_again(editor: &Entity<minicode_editor::Editor>, flow: &mut Flow) {
    editor.update(flow.cx, |editor, cx| {
        editor.update_model(cx, |model| {
            model.edit(
                vec![(0..0, "// later\n".into())],
                minicode_editor::Selection::new(0, 0),
                minicode_editor::EditKind::Input,
            )
        })
    });
    flow.cx.run_until_parked();
}

#[gpui::test]
fn a_native_quit_with_nothing_unsaved_proceeds_without_asking(cx: &mut TestAppContext) {
    let Some((flow, _shell, _served)) = shell_flow(cx) else {
        return;
    };
    assert!(flow.cx.cx.simulate_terminate_request());
    assert!(!flow.cx.has_pending_prompt());
}

#[gpui::test]
fn a_native_quit_over_an_unsaved_file_asks_once_and_cancel_keeps_the_edit_and_asks_again_next_time(
    cx: &mut TestAppContext,
) {
    let Some(((flow, _shell, _served), editor)) = unsaved_shell(cx) else {
        return;
    };
    let root = flow.data.path().to_owned();
    stale_snapshot(&root);

    assert!(
        !flow.cx.cx.simulate_terminate_request(),
        "the Dock's Quit or logging out is cancelled while a file is unsaved"
    );
    flow.cx.run_until_parked();
    assert!(
        !flow.cx.cx.simulate_terminate_request(),
        "a repeated request is cancelled too"
    );
    flow.cx.run_until_parked();
    assert_eq!(
        quit_question(&flow).as_deref(),
        Some(crate::window::QUIT_QUESTION)
    );
    flow.cx.simulate_prompt_answer(crate::confirm::CANCEL);
    flow.cx.run_until_parked();
    assert!(
        !flow.cx.has_pending_prompt(),
        "repeated requests share one question"
    );
    assert!(kept(&flow, &editor), "Cancel keeps the edit");
    assert_eq!(
        stored_snapshot(&root),
        "{}",
        "Cancel does not start quitting"
    );

    assert!(
        !flow.cx.cx.simulate_terminate_request(),
        "Cancel confirms nothing for a later request"
    );
    flow.cx.run_until_parked();
    assert_eq!(
        quit_question(&flow).as_deref(),
        Some(crate::window::QUIT_QUESTION)
    );
    flow.cx.simulate_prompt_answer(crate::confirm::CANCEL);
}

#[gpui::test]
fn quit_confirmed_by_the_question_lets_the_retried_native_quit_proceed_until_a_later_edit(
    cx: &mut TestAppContext,
) {
    let Some(((mut flow, _shell, _served), editor)) = unsaved_shell(cx) else {
        return;
    };
    let root = flow.data.path().to_owned();
    stale_snapshot(&root);

    assert!(!flow.cx.cx.simulate_terminate_request());
    flow.cx.run_until_parked();
    flow.cx.simulate_prompt_answer(crate::window::QUIT);
    flow.cx.run_until_parked();
    assert!(
        stored_snapshot(&root).contains("session-2"),
        "Quit stores the tabs before quitting"
    );
    assert!(
        flow.cx.cx.simulate_terminate_request(),
        "the quit the question confirmed proceeds"
    );
    assert!(!flow.cx.has_pending_prompt());

    type_again(&editor, &mut flow);
    assert!(
        !flow.cx.cx.simulate_terminate_request(),
        "an edit made after the answer was not part of what Quit discarded"
    );
    flow.cx.run_until_parked();
    assert_eq!(
        quit_question(&flow).as_deref(),
        Some(crate::window::QUIT_QUESTION)
    );
    flow.cx.simulate_prompt_answer(crate::confirm::CANCEL);
    flow.cx.run_until_parked();
    assert!(kept(&flow, &editor));
}

#[gpui::test]
fn one_native_quit_question_covers_every_window(cx: &mut TestAppContext) {
    let Some((mut flow, _served)) = opened(cx) else {
        return;
    };
    let root = flow.data.path().to_owned();
    let (opened_root, fresh_root) = (root.clone(), root.clone());
    flow.cx.update(|_, cx| {
        crate::window::install(
            move |label, cx| crate::app::open_window(None, &opened_root, false, label, cx),
            move |cx| crate::app::workspace_for(None, &fresh_root, false, cx),
            cx,
        )
    });
    let editor = edit_main(&mut flow);
    flow.workspace.update_in(flow.cx, |workspace, window, cx| {
        workspace.invoke(
            &crate::shortcuts::Invoke {
                command: "App: New Window".into(),
            },
            window,
            cx,
        )
    });
    flow.cx.run_until_parked();
    assert_eq!(
        flow.cx.update(|_, cx| crate::window::workspaces(cx).len()),
        2
    );

    assert!(!flow.cx.cx.simulate_terminate_request());
    flow.cx.run_until_parked();
    assert!(!flow.cx.cx.simulate_terminate_request());
    flow.cx.run_until_parked();
    assert_eq!(
        quit_question(&flow).as_deref(),
        Some(crate::window::QUIT_QUESTION)
    );
    flow.cx.simulate_prompt_answer(crate::confirm::CANCEL);
    flow.cx.run_until_parked();
    assert!(
        !flow.cx.has_pending_prompt(),
        "two windows and two requests still ask once"
    );
    assert!(kept(&flow, &editor));
}
