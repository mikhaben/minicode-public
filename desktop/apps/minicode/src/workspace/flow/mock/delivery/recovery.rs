use super::*;
use transport::Outcome;

fn edit_last(journey: &mut Journey) {
    journey.running("Original editable turn");
    journey.flow.stop();
    journey.flow.until(
        "the original turn stops and becomes editable",
        |workspace, cx| {
            let view = open_view(workspace).read(cx);
            (view.live().value()?.status == SessionStatus::Idle
                && view.transcript().editable().is_some())
            .then_some(())
        },
    );
    let actions = journey
        .flow
        .view()
        .update(journey.flow.cx, |view, cx| view.reply_actions(cx));
    journey
        .flow
        .cx
        .update(|window, cx| (actions.edit_last_turn)(window, cx));
    assert_eq!(journey.text(), "Original editable turn");
}

#[gpui::test]
fn a_retried_uncertain_send_keeps_its_raw_draft_for_undo(cx: &mut TestAppContext) {
    let mut journey = Journey::new(cx);
    journey
        .transport
        .next("sessions.send", Outcome::Disconnect, false);
    let raw = "  Uncertain, then held\n ";
    journey.type_text(raw);
    journey.click("composer-send");
    let local = journey.flow.uncertain();
    assert_eq!(journey.text(), "");
    assert_ne!(
        journey.navigation_kind(),
        minicode_app_client::rules::session_list::RowIndicatorKind::Sending
    );
    let command = journey.calls("sessions.send")[0]["commandId"].clone();
    journey.flow.retry(local);
    journey.held(raw);
    journey.click("composer-undo");
    journey.restored(raw);
    let calls = journey.calls("sessions.send");
    assert_eq!(calls.len(), 2);
    assert_eq!(calls[1]["commandId"], command);
    assert_eq!(calls[1]["params"], calls[0]["params"]);
}

#[gpui::test]
fn uncertainty_clears_sending_without_copying_the_draft_or_cancelling(cx: &mut TestAppContext) {
    uncertain(cx, false);
}

#[gpui::test]
fn a_stop_during_transport_does_not_cancel_an_uncertain_send(cx: &mut TestAppContext) {
    uncertain(cx, true);
}

fn uncertain(cx: &mut TestAppContext, deferred_stop: bool) {
    let mut journey = Journey::new(cx);
    let gate = journey
        .transport
        .next("sessions.send", Outcome::Disconnect, true);
    journey.type_text("Uncertain, not running");
    journey.click("composer-send");
    journey
        .flow
        .until_sent_as("sessions.send", "Uncertain, not running");
    if deferred_stop {
        journey.flow.stop();
    }
    gate.release();
    let local = journey.flow.uncertain();
    assert_eq!(journey.text(), "");
    assert!(
        !journey
            .composer()
            .read_with(journey.flow.cx, |input, _| input.is_busy())
    );
    assert!(journey.flow.cx.debug_bounds("composer-undo").is_none());
    journey.flow.stop();
    let retry = journey
        .transport
        .next("sessions.send", Outcome::Disconnect, true);
    journey
        .flow
        .view()
        .update(journey.flow.cx, |view, cx| view.retry(local, cx));
    journey.flow.until_sent("\"method\":\"sessions.send\"", 2);
    retry.release();
    journey.flow.uncertain();
    assert_eq!(journey.text(), "");
    assert!(
        !journey
            .composer()
            .read_with(journey.flow.cx, |input, _| input.is_busy())
    );
    journey.flow.retry(local);
    journey.held("Uncertain, not running");
    journey.elapse_undo();
    journey.flow.until(
        "the retried send becomes real running work",
        |workspace, cx| (live_value(workspace, cx)?.status == SessionStatus::Running).then_some(()),
    );
    assert!(journey.calls("sessions.cancel").is_empty());
    let calls = journey.calls("sessions.send");
    assert_eq!(calls.len(), 3);
    assert!(
        calls
            .iter()
            .all(|call| call["commandId"] == calls[0]["commandId"])
    );
}

#[gpui::test]
fn an_edited_resend_stays_sending_through_undo_then_replaces_the_turn(cx: &mut TestAppContext) {
    let mut journey = Journey::new(cx);
    edit_last(&mut journey);
    let rows = journey
        .flow
        .workspace
        .read_with(journey.flow.cx, |workspace, cx| {
            user_texts(live_value(workspace, cx).expect("live")).len()
        });
    let gate = journey
        .transport
        .next("sessions.editLastTurn", Outcome::Forward, true);
    journey.type_text("Edited working handoff");
    journey.click("composer-send");
    journey
        .flow
        .until_sent_as("sessions.editLastTurn", "Edited working handoff");
    assert_eq!(
        journey.navigation_kind(),
        minicode_app_client::rules::session_list::RowIndicatorKind::Sending
    );
    assert_eq!(
        journey
            .flow
            .workspace
            .read_with(journey.flow.cx, |workspace, cx| user_texts(
                live_value(workspace, cx).expect("live")
            )
            .len()),
        rows
    );
    gate.release();
    journey.held("Edited working handoff");
    assert_eq!(
        journey.calls("sessions.editLastTurn")[0]["params"]["undoMs"],
        2500
    );
    journey.elapse_undo();
    journey.flow.until(
        "the edited turn starts without adding another prompt",
        |workspace, cx| {
            let host = live_value(workspace, cx)?;
            (host.status == SessionStatus::Running
                && user_texts(host)
                    .last()
                    .is_some_and(|text| text == "Edited working handoff"))
            .then_some(())
        },
    );
    assert_eq!(
        journey
            .flow
            .workspace
            .read_with(journey.flow.cx, |workspace, cx| user_texts(
                live_value(workspace, cx).expect("live")
            )
            .len()),
        rows
    );
}

#[gpui::test]
fn a_refused_edited_resend_restores_its_edited_draft(cx: &mut TestAppContext) {
    let mut journey = Journey::new(cx);
    edit_last(&mut journey);
    journey.transport.next(
        "sessions.editLastTurn",
        Outcome::Refuse { uncertain: false },
        false,
    );
    let text = "Edited message the daemon refuses";
    journey.type_text(text);
    journey.click("composer-send");
    journey.flow.until_sent_as("sessions.editLastTurn", text);
    journey.restored(text);
    assert!(
        !journey
            .composer()
            .read_with(journey.flow.cx, |input, _| input.is_busy())
    );
}

#[gpui::test]
fn an_uncertain_edited_resend_leaves_the_composer_draft_empty(cx: &mut TestAppContext) {
    let mut journey = Journey::new(cx);
    edit_last(&mut journey);
    journey.transport.next(
        "sessions.editLastTurn",
        Outcome::Refuse { uncertain: true },
        false,
    );
    journey.type_text("Edited message with an unknown outcome");
    journey.click("composer-send");
    journey.flow.uncertain();
    assert_eq!(journey.text(), "");
    assert!(
        !journey
            .composer()
            .read_with(journey.flow.cx, |input, _| input.is_busy())
    );
}
