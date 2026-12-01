use super::control_tests::{disk, dotenv_pane, settled, text, written};
use super::*;
use crate::settings::flow_tests::{Fixture, until};
use crate::settings::remaining::online;
use gpui::TestAppContext;

#[gpui::test]
fn command_s_while_the_machine_is_offline_says_so_and_saves_once_it_reconnects(
    cx: &mut TestAppContext,
) {
    let fixture = Fixture::new(cx);
    let (pane, cx) = dotenv_pane(&fixture, cx);
    let faults = fixture.faults();
    faults.send(serde_json::json!({ "action": "drop" }));
    until(cx, "the machine goes offline", |cx| {
        !online(&fixture.machine, cx)
    });

    cx.simulate_input("EXTRA=1\n");
    cx.simulate_keystrokes("cmd-s");
    let status = settled(
        &pane,
        cx,
        "the offline save answers instead of saving forever",
    );
    assert!(
        matches!(&status, SaveStatus::Failed { conflict: false, message } if message.contains("offline")),
        "{status:?}"
    );
    assert_eq!(text(&pane, cx), "EXTRA=1\nSYNTHETIC_FLAG=off\n");
    assert!(pane.read_with(cx, |pane, cx| pane.is_dirty(cx)));

    faults.send(serde_json::json!({ "action": "release" }));
    cx.update(|_, cx| fixture.machine.reconnect(cx));
    until(cx, "the machine reconnects", |cx| {
        online(&fixture.machine, cx)
    });
    cx.simulate_keystrokes("cmd-s");
    assert_eq!(settled(&pane, cx, "the retried save"), SaveStatus::Saved);
    assert_eq!(disk(&fixture), "EXTRA=1\nSYNTHETIC_FLAG=off\n");
    assert_eq!(
        written(&fixture).len(),
        1,
        "the offline ⌘S queued no write that lands later"
    );
}
