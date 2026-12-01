use super::*;

#[gpui::test]
fn escape_takes_a_held_message_back_with_its_raw_whitespace(cx: &mut TestAppContext) {
    let mut journey = Journey::new(cx);
    let raw = "  Exact raw message\n  ";
    journey.type_text(raw);
    journey.flow.cx.simulate_keystrokes("enter");
    assert_eq!(journey.text(), "");
    journey.held(raw);
    assert_eq!(journey.prompt_ids("Exact raw message").len(), 1);
    assert_eq!(journey.calls("sessions.send")[0]["params"]["undoMs"], 2500);
    journey.flow.cx.simulate_keystrokes("escape");
    journey.restored(raw);
    assert_eq!(journey.messages("Exact raw message"), 0);
    assert!(journey.calls("sessions.cancel").is_empty());
}

#[gpui::test]
fn sending_an_existing_draft_keeps_its_one_prompt_through_transport_and_hold(
    cx: &mut TestAppContext,
) {
    use minicode_connection::minicode_protocol::sessions::{SessionDraftParams, SessionsDraft};
    let mut journey = Journey::new(cx);
    let text = "A draft already in the transcript";
    journey.flow.call::<SessionsDraft>(SessionDraftParams {
        session_id: "session-6".into(),
        text: text.into(),
        attachments: Vec::new(),
        app: None,
    });
    let draft = journey.flow.until(
        "the daemon's draft is in the transcript",
        |workspace, cx| {
            live_value(workspace, cx)?
                .session
                .blocks
                .iter()
                .find_map(|block| match block.as_ref() {
                    Block::User(user) if user.draft && user.text == text => Some(user.clone()),
                    _ => None,
                })
        },
    );
    let gate = journey
        .transport
        .next("sessions.send", transport::Outcome::Forward, true);
    let actions = journey
        .flow
        .view()
        .update(journey.flow.cx, |view, cx| view.reply_actions(cx));
    journey.flow.cx.update(|window, cx| {
        actions
            .send_draft
            .as_ref()
            .expect("send the existing draft")(&draft, window, cx)
    });
    journey.flow.until_sent_as("sessions.send", text);
    assert_eq!(journey.prompt_ids(text).len(), 1);
    gate.release();
    journey.held(text);
    assert_eq!(journey.prompt_ids(text).len(), 1);
}

#[gpui::test]
fn continue_from_the_feed_sends_at_once_and_the_next_typed_message_is_held(
    cx: &mut TestAppContext,
) {
    use minicode_app_client::rules::follow_up::CONTINUE_PROMPT;
    let mut journey = Journey::new(cx);
    let actions = journey
        .flow
        .view()
        .update(journey.flow.cx, |view, cx| view.reply_actions(cx));
    journey.flow.cx.update(|window, cx| {
        actions
            .continue_turn
            .as_ref()
            .expect("an idle session offers Continue")(None, window, cx)
    });
    journey.flow.until_sent_as("sessions.send", CONTINUE_PROMPT);
    assert!(
        journey.calls("sessions.send")[0]["params"]["undoMs"].is_null(),
        "Continue is not the user's message, so it is not held for Undo"
    );
    assert!(
        !journey.shows("composer-undo"),
        "nothing to undo after Continue"
    );
    journey.type_text("Typed after Continue");
    journey.flow.cx.simulate_keystrokes("enter");
    journey.held("Typed after Continue");
}

#[gpui::test]
fn a_held_send_marks_its_project_without_inventing_foreground_work(cx: &mut TestAppContext) {
    use minicode_connection::minicode_protocol::sessions::{SessionCancelParams, SessionsCancel};
    let mut journey = Journey::new(cx);
    let cwd = journey
        .flow
        .workspace
        .read_with(journey.flow.cx, |workspace, cx| {
            workspace.tree_root(cx).expect("project")
        });
    let running = journey
        .flow
        .workspace
        .read_with(journey.flow.cx, |workspace, _| {
            workspace
                .sessions
                .rows()
                .filter(|row| row.cwd == cwd && row.status == SessionStatus::Running)
                .map(|row| row.id.clone())
                .collect::<Vec<_>>()
        });
    for session_id in running {
        journey.flow.call::<SessionsCancel>(SessionCancelParams {
            session_id,
            run_id: None,
            agents: None,
            app: None,
        });
    }
    let busy = |workspace: &Workspace, cx: &App| {
        let model = workspace.rail_model(cx);
        model
            .projects
            .iter()
            .chain(&model.pinned)
            .chain(model.groups.iter().flat_map(|group| &group.projects))
            .find(|project| project.path == cwd)
            .expect("visible project")
            .busy
    };
    journey.flow.until(
        "the synthetic project has no foreground work",
        |workspace, cx| (!busy(workspace, cx)).then_some(()),
    );
    let gate = journey
        .transport
        .next("sessions.send", transport::Outcome::Forward, true);
    journey.type_text("Sending is not foreground work");
    journey.click("composer-send");
    journey
        .flow
        .until_sent_as("sessions.send", "Sending is not foreground work");
    assert!(
        journey
            .flow
            .workspace
            .read_with(journey.flow.cx, |workspace, cx| busy(workspace, cx))
    );
    gate.release();
    journey.held("Sending is not foreground work");
    journey
        .flow
        .until("the navigation index sees the hold", |workspace, _| {
            workspace
                .sessions
                .rows()
                .find(|row| row.id == "session-6")
                .filter(|row| row.sending)
                .map(|_| ())
        });
    assert!(
        !journey
            .composer()
            .read_with(journey.flow.cx, |input, _| input.is_busy())
    );
}

#[gpui::test]
fn undoing_a_follow_up_leaves_the_running_turn_untouched(cx: &mut TestAppContext) {
    follow_up(cx, false);
}

#[gpui::test]
fn escape_takes_a_follow_up_back_instead_of_arming_stop(cx: &mut TestAppContext) {
    follow_up(cx, true);
}

fn follow_up(cx: &mut TestAppContext, escape: bool) {
    let mut journey = Journey::new(cx);
    journey.running("Already running");
    let run = journey
        .flow
        .workspace
        .read_with(journey.flow.cx, |workspace, cx| {
            live_value(workspace, cx).expect("live").run_id.clone()
        });
    journey
        .flow
        .view()
        .update(journey.flow.cx, |view, _| view.set_undo_send(true));
    journey.type_text("Undo this follow-up only");
    journey.flow.cx.simulate_keystrokes("enter");
    journey.held("Undo this follow-up only");
    assert_eq!(
        journey.prompt_ids("Undo this follow-up only"),
        Vec::<String>::new()
    );
    assert!(
        journey
            .flow
            .cx
            .debug_bounds("backend-message-queue")
            .is_some(),
        "held follow-ups appear in the queue, never as a bubble"
    );
    if escape {
        journey.flow.cx.simulate_keystrokes("escape");
    } else {
        journey.click("composer-undo");
    }
    journey.restored("Undo this follow-up only");
    journey
        .flow
        .workspace
        .read_with(journey.flow.cx, |workspace, cx| {
            let host = live_value(workspace, cx).expect("live");
            assert_eq!(host.run_id, run);
            assert!(
                !host
                    .session
                    .queued_messages
                    .iter()
                    .any(|row| row.text == "Undo this follow-up only")
            );
            assert!(
                !user_texts(host)
                    .iter()
                    .any(|row| row == "Undo this follow-up only")
            );
        });
    assert!(journey.calls("sessions.cancel").is_empty());
}

#[gpui::test]
fn one_prompt_identity_survives_transport_hold_and_the_daemon_echo(cx: &mut TestAppContext) {
    let mut journey = Journey::new(cx);
    let gate = journey
        .transport
        .next("sessions.send", transport::Outcome::Forward, true);
    let text = "One identity through the window";
    journey.type_text(text);
    journey.click("composer-send");
    journey.flow.until_sent_as("sessions.send", text);
    let command = journey.calls("sessions.send")[0]["commandId"]
        .as_str()
        .expect("command")
        .to_owned();
    assert_eq!(journey.prompt_ids(text), vec![format!("user:{command}")]);
    assert!(journey.flow.cx.debug_bounds("composer-undo").is_none());
    gate.release();
    journey.held(text);
    assert_eq!(journey.prompt_ids(text), vec![format!("user:{command}")]);
    journey.elapse_undo();
    journey.flow.until(
        "the Undo window expires into a running turn",
        |workspace, cx| {
            let host = live_value(workspace, cx)?;
            (host.status == SessionStatus::Running && host.session.sending.is_empty()).then_some(())
        },
    );
    assert_eq!(journey.prompt_ids(text), vec![format!("user:{command}")]);
    assert_eq!(journey.calls("sessions.send").len(), 1);
}

#[gpui::test]
fn leaving_a_held_conversation_sends_once_and_does_not_restore_its_draft(cx: &mut TestAppContext) {
    let mut journey = Journey::new(cx);
    let raw = "  Keep on leave\n ";
    journey.type_text(raw);
    journey.click("composer-send");
    journey.held(raw);
    let view = journey.flow.view();
    journey.flow.open("session-9");
    journey.elapse_undo();
    journey
        .flow
        .until("the hidden session's held message is delivered", |_, cx| {
            let host = view.read(cx).live().value()?;
            (host.session.sending.is_empty()
                && user_texts(host)
                    .iter()
                    .any(|text| text.trim() == "Keep on leave"))
            .then_some(())
        });
    journey.flow.open("session-6");
    assert_eq!(journey.text(), "");
    let calls = journey.calls("sessions.send");
    assert_eq!(calls.len(), 1);
    assert_eq!(calls[0]["params"]["text"], "Keep on leave");
    assert_eq!(calls[0]["params"]["undoMs"], 2500);
}

#[gpui::test]
fn sending_starts_at_the_tap_but_undo_waits_for_the_machine_hold(cx: &mut TestAppContext) {
    let mut journey = Journey::new(cx);
    let gate = journey
        .transport
        .next("sessions.send", transport::Outcome::Forward, true);
    journey.type_text("Held, then taken back");
    journey.click("composer-send");
    journey
        .flow
        .until_sent_as("sessions.send", "Held, then taken back");
    assert_eq!(journey.prompt_ids("Held, then taken back").len(), 1);
    assert!(journey.flow.cx.debug_bounds("composer-undo").is_none());
    journey.type_text("Typing stays available during transport");
    assert_eq!(journey.text(), "Typing stays available during transport");
    journey.flow.cx.simulate_keystrokes("enter");
    journey.flow.cx.run_until_parked();
    assert_eq!(
        journey.calls("sessions.send").len(),
        1,
        "Enter sends nothing while the held send waits for its receipt"
    );
    assert_eq!(journey.text(), "Typing stays available during transport");
    gate.release();
    journey.held("Held, then taken back");
    journey.click("composer-undo");
    journey.restored("Held, then taken back");
    assert_eq!(journey.messages("Held, then taken back"), 0);
    assert!(journey.calls("sessions.cancel").is_empty());
}
