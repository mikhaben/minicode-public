use super::*;

#[gpui::test]
fn resume_and_force_steer_use_the_backend_queue_controls(cx: &mut TestAppContext) {
    let fixture = Fixture::with_server(cx, crate::support::serve_manual("demo"));
    let rig = setup_queue(cx, fixture);
    let (_, cx) = mount(&rig, cx);
    let resume = located("resume-backend-queue", cx);
    cx.simulate_click(resume.center(), Modifiers::none());
    until(cx, "queue resumes", |cx| {
        !rig.fixture.calls("sessions.queue.resume").is_empty()
            && !rig.queue.read(cx).pending.contains("resume")
            && rig.queue.read(cx).source.session.busy
    });
    assert!(
        rig.queue
            .read_with(cx, |queue, _| !queue.failures.contains_key("resume"))
    );
    rig.queue.update(cx, |queue, cx| {
        queue.source.session.queue_status = Some(QueueStatus::Active);
        queue.source.session.queued_messages[0].follow_up =
            Some(minicode_connection::minicode_protocol::settings::FollowUpBehavior::Steer);
        cx.notify();
    });
    cx.simulate_a11y_activation();
    minicode_launch::testing::render_frame(cx);
    assert!(cx.debug_bounds("steer-backend-queued-demo").is_none());
    assert!(
        cx.debug_bounds("edit-backend-queued-demo").is_none()
            && cx.debug_bounds("remove-backend-queued-demo").is_none(),
        "a steering row does not offer Edit or Remove while it delivers"
    );
    let states = cx
        .update(|window, _| minicode_ui::a11y::Tree::read(window))
        .expect("queue tree")
        .controls();
    assert!(states.iter().any(|control| control.name == "Steering…"));
    rig.queue.update(cx, |queue, cx| {
        queue.source.status = minicode_connection::minicode_protocol::sessions::SessionStatus::Running;
        queue.source.run_id = Some("compact".into());
        queue.source.session.blocks.push(
            serde_json::from_value(serde_json::json!({
                "id": "compact", "role": "user", "text": "/compact",
                "compaction": { "origin": "user" }, "turn": { "runId": "compact", "state": "running" }
            })).expect("a running compact block"),
        );
        cx.notify();
    });
    let force = located("force-backend-queued-demo", cx);
    cx.simulate_click(force.center(), Modifiers::none());
    until(
        cx,
        "the machine takes the force-steered row out of the queue",
        |cx| {
            rig.queue
                .read(cx)
                .source
                .session
                .queued_messages
                .iter()
                .all(|message| message.id != "queued-demo")
        },
    );
    assert_eq!(
        rig.fixture.calls("sessions.queue.forceSteer")[0]["params"]["queueId"],
        "queued-demo"
    );
}
