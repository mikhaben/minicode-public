use super::*;
use crate::settings::flow_tests::{Fixture, until};
use gpui::TestAppContext;
use minicode_theme::{DEFAULT_APPEARANCE, derive_theme};

const OPENED: &str = "fn main() {}\n";

type Written = Rc<RefCell<Vec<String>>>;

fn formatter_answering_later() -> (FormatPort, oneshot::Sender<FormatOutcome>) {
    let (answer, waiting) = oneshot::channel();
    let waiting = Rc::new(RefCell::new(Some(waiting)));
    let port: FormatPort = Rc::new(move |_, _, _, cx| match waiting.borrow_mut().take() {
        Some(waiting) => {
            cx.background_spawn(async move { waiting.await.unwrap_or(FormatOutcome::Skipped) })
        }
        None => Task::ready(FormatOutcome::Skipped),
    });
    (port, answer)
}

fn formatter_skipping() -> FormatPort {
    Rc::new(|_, _, _, _| Task::ready(FormatOutcome::Skipped))
}

fn recording_writes() -> (WritePort, Written) {
    let written = Written::default();
    let record = written.clone();
    let port: WritePort = Rc::new(move |params, _| {
        record.borrow_mut().push(params.content);
        Task::ready(Ok(()))
    });
    (port, written)
}

fn opened_after_typing(
    name: &str,
    format_on_save: bool,
    format: FormatPort,
    fixture: &Fixture,
    cx: &mut TestAppContext,
) -> (Entity<Saver>, Entity<Editor>, Written) {
    let path = format!("/Users/demo/code/minicode/{name}");
    fixture.faults().call::<FilesWriteText>(WriteTextParams {
        path: path.clone(),
        content: OPENED.into(),
        expected: None,
    });
    let (write, written) = recording_writes();
    let (saver, editor) = cx.update(|cx| {
        let theme = derive_theme(&DEFAULT_APPEARANCE);
        let family = minicode_ui::font::mono_family(cx);
        let look = minicode_editor::EditorLook::minicode(&theme, family.clone(), family);
        let editor = cx.new(|cx| Editor::new(OPENED, None, look, cx));
        let settings = SaveSettings {
            format_on_save,
            save: EditorSave::AfterTyping,
        };
        let saver = cx.new(|cx| {
            Saver::new(
                fixture.machine.clone(),
                path.clone(),
                OPENED,
                editor.clone(),
                settings,
                cx,
            )
            .with_ports(format, write)
        });
        (saver, editor)
    });
    until(cx, "the watch asks for the first stat", |_| {
        !fixture.calls("files.stat").is_empty()
    });
    (saver, editor, written)
}

fn type_line(editor: &Entity<Editor>, line: &str, cx: &mut TestAppContext) {
    editor.update(cx, |editor, cx| {
        editor.update_model(cx, |model| {
            model.edit(
                vec![(0..0, line.into())],
                Selection::new(0, 0),
                EditKind::Input,
            )
        })
    });
    cx.run_until_parked();
}

fn typing_timer_passes(cx: &mut TestAppContext) {
    cx.run_until_parked();
    cx.executor().advance_clock(AUTOSAVE_DELAY * 3);
    cx.run_until_parked();
}

fn hold(saver: &Entity<Saver>, cx: &mut TestAppContext) -> AutosaveHold {
    saver.update(cx, |saver, cx| saver.hold_automatic_saves(cx))
}

fn status(saver: &Entity<Saver>, cx: &mut TestAppContext) -> SaveStatus {
    saver.read_with(cx, |saver, _| saver.status().clone())
}

#[gpui::test]
fn a_typing_save_still_formatting_when_saves_are_held_writes_nothing_and_command_s_still_writes(
    cx: &mut TestAppContext,
) {
    let fixture = Fixture::new(cx);
    let (format, answer) = formatter_answering_later();
    let (saver, editor, written) =
        opened_after_typing("held-typing-save.rs", true, format, &fixture, cx);
    type_line(&editor, "// held\n", cx);
    cx.executor().advance_clock(AUTOSAVE_DELAY);
    cx.run_until_parked();
    assert_eq!(
        status(&saver, cx),
        SaveStatus::Saving,
        "the typing save waits on the formatter"
    );

    let paused = hold(&saver, cx);
    answer.send(FormatOutcome::Skipped).ok();
    cx.run_until_parked();
    assert!(
        written.borrow().is_empty(),
        "a typing save that was formatting when a discard question held saves writes nothing"
    );
    assert_eq!(status(&saver, cx), SaveStatus::Idle);
    assert!(saver.read_with(cx, |saver, _| saver.is_dirty()));
    typing_timer_passes(cx);
    assert!(
        written.borrow().is_empty(),
        "no typing save runs while held"
    );

    saver.update(cx, |saver, cx| saver.save(false, cx));
    until(cx, "⌘S saves while automatic saves are held", |cx| {
        saver.read(cx).status() == &SaveStatus::Saved
    });
    assert_eq!(
        *written.borrow(),
        vec![format!("// held\n{OPENED}")],
        "an explicit save is the user's own choice and still writes"
    );
    drop(paused);
}

#[gpui::test]
fn typing_saves_resume_only_after_the_last_of_two_holds_ends_in_either_order(
    cx: &mut TestAppContext,
) {
    let fixture = Fixture::new(cx);
    let (saver, editor, written) = opened_after_typing(
        "overlapping-holds.rs",
        false,
        formatter_skipping(),
        &fixture,
        cx,
    );

    for (round, first_ends_first) in [(1, true), (2, false)] {
        type_line(&editor, &format!("// round {round}\n"), cx);
        let (first, second) = (hold(&saver, cx), hold(&saver, cx));
        let last = if first_ends_first {
            drop(first);
            second
        } else {
            drop(second);
            first
        };
        typing_timer_passes(cx);
        assert_eq!(
            written.borrow().len(),
            round - 1,
            "one finished operation must not resume saves another still holds (round {round})"
        );

        drop(last);
        typing_timer_passes(cx);
        assert_eq!(
            written.borrow().len(),
            round,
            "the typing save resumes once the last hold ends (round {round})"
        );
    }
}

#[gpui::test]
fn a_hold_owned_by_a_cancelled_task_ends_with_it(cx: &mut TestAppContext) {
    let fixture = Fixture::new(cx);
    let (saver, editor, written) = opened_after_typing(
        "cancelled-hold.rs",
        false,
        formatter_skipping(),
        &fixture,
        cx,
    );
    type_line(&editor, "// cancelled\n", cx);
    let paused = hold(&saver, cx);
    let question = cx.spawn(async move |_| {
        let _paused = paused;
        std::future::pending::<()>().await
    });
    typing_timer_passes(cx);
    assert!(written.borrow().is_empty(), "the pending task still holds");

    drop(question);
    typing_timer_passes(cx);
    assert_eq!(
        written.borrow().len(),
        1,
        "dropping the task that owned the hold resumes typing saves"
    );
}
