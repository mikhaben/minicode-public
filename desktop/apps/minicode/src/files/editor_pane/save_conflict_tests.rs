use super::control_tests::{
    DOTENV, choose_save, disk, dotenv_pane, reactivate, settled, text, written,
};
use super::*;
use crate::files::saver::{AUTOSAVE_DELAY, CHANGED_ON_DISK, DISK_RELOAD_DELAY};
use crate::settings::flow_tests::{Fixture, until};
use gpui::TestAppContext;
use minicode_app_client::rules::settings::EditorSave;
use minicode_connection::minicode_protocol::workspace::{FilesWriteText, WriteTextParams};

const OPENED: &str = "SYNTHETIC_FLAG=off\n";
const ELSEWHERE: &str = "SYNTHETIC_FLAG=external\n";

enum DiskCheck {
    Reached,
    SawAnotherChange,
}

fn open_with_the_first_stat_held<'a>(
    save: EditorSave,
    fixture: &Fixture,
    cx: &'a mut TestAppContext,
) -> (Entity<EditorPane>, &'a mut gpui::VisualTestContext) {
    fixture
        .faults()
        .send(serde_json::json!({ "action": "hold", "method": "files.stat" }));
    let (pane, cx) = dotenv_pane(fixture, cx);
    choose_save(save, fixture, &pane, cx);
    until(cx, "the watch asks for the first stat", |_| {
        !fixture.calls("files.stat").is_empty()
    });
    (pane, cx)
}

fn release_the_first_stat_until(
    check: DiskCheck,
    fixture: &Fixture,
    pane: &Entity<EditorPane>,
    cx: &mut gpui::VisualTestContext,
) {
    let reads = fixture.calls("files.readText").len();
    fixture
        .faults()
        .send(serde_json::json!({ "action": "release", "method": "files.stat" }));
    until(cx, "the first stat reaches the saver", |cx| {
        let saver = pane.read(cx).saver().expect("saver").read(cx);
        saver.disk_reload_scheduled() || saver.pending_disk()
    });
    cx.executor().advance_clock(DISK_RELOAD_DELAY);
    until(cx, "the first stat's disk check", |cx| {
        let pending_disk = pane
            .read(cx)
            .saver()
            .expect("saver")
            .read(cx)
            .pending_disk();
        match check {
            DiskCheck::Reached => pending_disk || fixture.calls("files.readText").len() > reads,
            DiskCheck::SawAnotherChange => pending_disk,
        }
    });
}

fn change_the_file_elsewhere(fixture: &Fixture) {
    fixture.faults().call::<FilesWriteText>(WriteTextParams {
        path: DOTENV.into(),
        content: ELSEWHERE.into(),
        expected: None,
    });
}

fn status(pane: &Entity<EditorPane>, cx: &mut gpui::VisualTestContext) -> SaveStatus {
    pane.read_with(cx, |pane, cx| {
        pane.saver().expect("saver").read(cx).status().clone()
    })
}

fn the_conflict() -> SaveStatus {
    SaveStatus::Failed {
        message: CHANGED_ON_DISK.into(),
        conflict: true,
    }
}

fn the_typing_timer_fires(cx: &mut gpui::VisualTestContext) {
    cx.simulate_input("#");
    cx.executor().advance_clock(AUTOSAVE_DELAY);
    cx.run_until_parked();
}

#[gpui::test]
fn an_edit_made_before_the_watchs_first_stat_still_saves_on_focus_loss(cx: &mut TestAppContext) {
    let fixture = Fixture::new(cx);
    let (pane, cx) = open_with_the_first_stat_held(EditorSave::OnFocusLoss, &fixture, cx);
    cx.simulate_input("EXTRA=1\n");
    release_the_first_stat_until(DiskCheck::Reached, &fixture, &pane, cx);

    cx.deactivate_window();
    assert_eq!(
        settled(&pane, cx, "the focus-loss save"),
        SaveStatus::Saved,
        "an unchanged disk is not a conflict"
    );
    assert_eq!(disk(&fixture), "EXTRA=1\nSYNTHETIC_FLAG=off\n");
    assert!(!pane.read_with(cx, |pane, cx| pane.is_dirty(cx)));
}

#[gpui::test]
fn an_edit_made_before_the_watchs_first_stat_still_saves_after_typing_stops(
    cx: &mut TestAppContext,
) {
    let fixture = Fixture::new(cx);
    let (pane, cx) = open_with_the_first_stat_held(EditorSave::AfterTyping, &fixture, cx);
    cx.simulate_input("EXTRA=1\n");
    release_the_first_stat_until(DiskCheck::Reached, &fixture, &pane, cx);

    the_typing_timer_fires(cx);
    assert_eq!(
        settled(&pane, cx, "the typing save"),
        SaveStatus::Saved,
        "an unchanged disk is not a conflict"
    );
    assert_eq!(disk(&fixture), "EXTRA=1\n#SYNTHETIC_FLAG=off\n");
}

#[gpui::test]
fn a_real_change_elsewhere_stops_typing_saves_visibly_and_keeps_both_texts(
    cx: &mut TestAppContext,
) {
    let fixture = Fixture::new(cx);
    let (pane, cx) = open_with_the_first_stat_held(EditorSave::AfterTyping, &fixture, cx);
    cx.simulate_input("EXTRA=1\n");
    change_the_file_elsewhere(&fixture);
    release_the_first_stat_until(DiskCheck::SawAnotherChange, &fixture, &pane, cx);

    the_typing_timer_fires(cx);
    assert_eq!(
        status(&pane, cx),
        the_conflict(),
        "the footer says the file changed and offers Discard instead of staying silent"
    );
    assert!(
        written(&fixture).is_empty(),
        "no automatic write was attempted"
    );
    assert_eq!(disk(&fixture), ELSEWHERE);
    assert_eq!(text(&pane, cx), "EXTRA=1\n#SYNTHETIC_FLAG=off\n");
    assert!(pane.read_with(cx, |pane, cx| pane.is_dirty(cx)));

    cx.simulate_keystrokes("cmd-s");
    assert!(matches!(
        settled(&pane, cx, "⌘S over the other change"),
        SaveStatus::Failed { conflict: true, .. }
    ));
    assert_eq!(
        written(&fixture)
            .into_iter()
            .map(|(_, _, expected)| expected)
            .collect::<Vec<_>>(),
        vec![Some(OPENED.to_owned())],
        "⌘S only replaces the text it opened"
    );
    assert_eq!(disk(&fixture), ELSEWHERE);
    assert_eq!(text(&pane, cx), "EXTRA=1\n#SYNTHETIC_FLAG=off\n");
}

#[gpui::test]
fn a_real_change_elsewhere_stops_focus_loss_saves_visibly_and_keeps_both_texts(
    cx: &mut TestAppContext,
) {
    let fixture = Fixture::new(cx);
    let (pane, cx) = open_with_the_first_stat_held(EditorSave::OnFocusLoss, &fixture, cx);
    cx.simulate_input("EXTRA=1\n");
    change_the_file_elsewhere(&fixture);
    release_the_first_stat_until(DiskCheck::SawAnotherChange, &fixture, &pane, cx);

    cx.deactivate_window();
    cx.run_until_parked();
    assert_eq!(
        status(&pane, cx),
        the_conflict(),
        "the footer says the file changed and offers Discard instead of staying silent"
    );
    assert!(
        written(&fixture).is_empty(),
        "no automatic write was attempted"
    );
    assert_eq!(disk(&fixture), ELSEWHERE);
    assert_eq!(text(&pane, cx), "EXTRA=1\nSYNTHETIC_FLAG=off\n");

    reactivate(cx);
    cx.simulate_a11y_activation();
    crate::files::keyboard::press(cx, "Button", "Discard edits and reload");
    until(cx, "Discard loads the other change", |cx| {
        pane.read(cx)
            .editor()
            .is_some_and(|editor| editor.read(cx).model().text() == ELSEWHERE)
    });
    assert!(!pane.read_with(cx, |pane, cx| pane.is_dirty(cx)));
    assert_eq!(status(&pane, cx), SaveStatus::Idle);
}
