use super::*;

#[tokio::test]
async fn a_queued_report_survives_restart_once_and_keeps_its_paused_place() {
    let harness = ScriptedHarness::new(Vec::new())
        .then(vec![
            submit(),
            ask_approval("hold"),
            ScriptStep::Interrupt,
            ScriptStep::Emit(HarnessSignal::TurnSettled {
                outcome: TurnOutcome::Cancelled,
            }),
        ])
        .then(vec![submit(), completed()]);
    let first = engine(Fixture::with_agents().await, harness).await;
    let parent = first.create("create-parent").await;
    let child = child(&first, &parent).await;
    first.send(&parent, "parent-turn", "Working").await.unwrap();
    first
        .until(&parent, "approval", |value| {
            crate::support::pending_approval(value).is_some()
        })
        .await;
    first
        .command(
            "sessions.queue",
            "owner-before",
            json!({
                "sessionId": parent, "text": "Owner first", "followUp": "queue"
            }),
        )
        .await
        .unwrap();
    let waiting = first.fixture.find(&parent).await.unwrap();
    first
        .command(
            "sessions.cancel",
            "stop",
            json!({ "sessionId": parent, "runId": waiting.run_id }),
        )
        .await
        .unwrap();
    first
        .until(&parent, "the user stops the parent", |value| {
            !value.session.busy
        })
        .await;
    first.fixture.sql("CREATE TRIGGER refuse_report BEFORE UPDATE OF state ON agent_batches WHEN NEW.state = 'accepted' BEGIN SELECT RAISE(ABORT, 'report admission refused'); END").await;
    let captured = crate::support::logs::Captured::install();
    first.send(&child, "child-turn", "Check").await.unwrap();
    captured.wait_for("agents.report", |_| true).await;
    first
        .command(
            "sessions.queue",
            "owner-before",
            json!({ "sessionId": parent, "text": "Owner first", "followUp": "queue" }),
        )
        .await
        .unwrap();
    let deadline = tokio::time::Instant::now() + crate::support::test_module::WAIT;
    loop {
        let state = first
            .fixture
            .rows("SELECT state FROM agent_batches WHERE kind = 'outcome'")
            .await;
        if state == vec![vec![Some("pending".to_owned())]] {
            break;
        }
        assert!(
            state == vec![vec![Some("claimed".to_owned())]]
                && tokio::time::Instant::now() < deadline,
            "the refused report doesn't wait: {state:?}"
        );
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    assert_eq!(
        first
            .fixture
            .find(&parent)
            .await
            .unwrap()
            .session
            .queued_messages
            .len(),
        1
    );
    first.fixture.sql("DROP TRIGGER refuse_report").await;
    first
        .command(
            "sessions.queue",
            "owner-before",
            json!({ "sessionId": parent, "text": "Owner first", "followUp": "queue" }),
        )
        .await
        .unwrap();
    first
        .until(&parent, "report retries into the queue", |value| {
            value.session.queued_messages.len() == 2
        })
        .await;
    let queued = first
        .fixture
        .find(&parent)
        .await
        .unwrap()
        .session
        .queued_messages;
    assert_eq!(queued[1].follow_up, Some(FollowUpBehavior::Queue));
    assert_eq!(
        first
            .fixture
            .rows("SELECT state FROM agent_batches WHERE kind = 'outcome'")
            .await,
        vec![vec![Some("accepted".to_owned())]]
    );
    let fixture = first.stop().await;
    fixture
        .sql("UPDATE agent_batches SET state = 'claimed' WHERE kind = 'outcome'")
        .await;
    let again = engine(
        fixture,
        ScriptedHarness::new(vec![
            submit(),
            completed(),
            submit(),
            completed(),
            submit(),
            completed(),
        ]),
    )
    .await;
    assert_eq!(
        again
            .fixture
            .find(&parent)
            .await
            .unwrap()
            .session
            .queued_messages,
        queued
    );
    assert!(submits(&again.harness.calls()).is_empty());
    assert_eq!(
        again
            .fixture
            .rows("SELECT state FROM agent_batches WHERE kind = 'outcome'")
            .await,
        vec![vec![Some("accepted".to_owned())]]
    );
    again
        .command(
            "sessions.queue.resume",
            "resume",
            json!({ "sessionId": parent }),
        )
        .await
        .unwrap();
    again
        .until(&parent, "report consumed once after restart", |value| {
            !value.session.busy
                && value.session.queued_messages.is_empty()
                && messages(value).len() == 1
        })
        .await;
    assert_eq!(
        messages(&again.fixture.find(&parent).await.unwrap()),
        queued[1]
            .agent_messages
            .iter()
            .filter(|message| message.kind != AgentMessageKind::Notice)
            .collect::<Vec<_>>()
    );
    assert_eq!(
        submits(&again.harness.calls())
            .iter()
            .map(|input| input.text.as_str())
            .collect::<Vec<_>>(),
        [
            minicode_transcript::continuation::CONTINUE_PROMPT,
            "Owner first",
            &queued[1].text
        ]
    );
    again.stop().await;
}

#[tokio::test]
async fn reports_stay_pending_when_the_parents_checkout_is_removed() {
    let fixture = Fixture::with_agents().await;
    let mut parent = fixture.session("removed-parent", Vec::new());
    parent.agent_mode = Some(minicode_protocol::sessions::AgentModeSetting::Orchestrate);
    parent.session.worktree_removed = true;
    fixture
        .save(
            &parent,
            None,
            super::super::fields(),
            minicode_sessions::store::SaveEvent::Changed,
        )
        .await;
    let engine = engine(fixture, ScriptedHarness::new(vec![submit(), completed()])).await;
    let child = child(&engine, &parent.session.id).await;
    engine.send(&child, "child-turn", "Check").await.unwrap();
    engine
        .until(&child, "child settled", |value| !value.session.busy)
        .await;
    engine
        .command(
            "sessions.draft",
            "barrier",
            json!({ "sessionId": child, "text": "Later" }),
        )
        .await
        .unwrap();
    assert!(
        engine
            .fixture
            .find(&parent.session.id)
            .await
            .unwrap()
            .session
            .queued_messages
            .is_empty()
    );
    assert_eq!(
        engine
            .fixture
            .rows("SELECT state FROM agent_batches WHERE kind = 'outcome'")
            .await,
        vec![vec![Some("pending".to_owned())]]
    );
    assert_eq!(submits(&engine.harness.calls()).len(), 1);
    engine.stop().await;
}

#[tokio::test]
async fn a_report_is_queued_without_consuming_the_owners_draft() {
    let harness = ScriptedHarness::new(Vec::new())
        .then(vec![submit(), completed()])
        .then(vec![submit(), completed()]);
    let engine = engine(Fixture::with_agents().await, harness).await;
    let parent = engine.create("create-parent").await;
    let child = child(&engine, &parent).await;
    engine
        .command(
            "sessions.draft",
            "draft",
            json!({ "sessionId": parent, "text": "Owner draft" }),
        )
        .await
        .unwrap();
    engine.send(&child, "child-turn", "Check").await.unwrap();
    engine
        .until(&parent, "report queued behind the draft", |value| {
            value.session.queued_messages.len() == 1
        })
        .await;
    let waiting = engine.fixture.find(&parent).await.unwrap();
    let draft = waiting
        .session
        .blocks
        .iter()
        .find_map(|block| match &**block {
            Block::User(user) if user.draft && user.text == "Owner draft" => Some(user.id.clone()),
            _ => None,
        })
        .unwrap();
    assert!(messages(&waiting).is_empty());
    assert_eq!(submits(&engine.harness.calls()).len(), 1);
    engine
        .command(
            "sessions.removeDraft",
            "remove",
            json!({ "sessionId": parent, "draftBlockId": draft }),
        )
        .await
        .unwrap();
    engine
        .until(
            &parent,
            "the report runs after the owner removes the draft",
            |value| !value.session.busy && messages(value).len() == 1,
        )
        .await;
    assert_eq!(submits(&engine.harness.calls()).len(), 2);
    engine.stop().await;
}

#[tokio::test]
async fn another_sessions_queued_message_cannot_be_steered_removed_or_held() {
    let harness = ScriptedHarness::new(vec![
        submit(),
        ask_approval("hold"),
        ScriptStep::Steer(Admission::Accepted),
        ScriptStep::Respond,
        completed(),
        submit(),
        completed(),
        submit(),
        completed(),
    ]);
    let engine = engine(Fixture::with_agents().await, harness).await;
    let parent = engine.create("create-parent").await;
    engine
        .send(&parent, "parent-turn", "Working")
        .await
        .unwrap();
    engine
        .until(&parent, "approval", |value| {
            crate::support::pending_approval(value).is_some()
        })
        .await;
    let agent = |id: &str, kind: AgentMessageKind, from: &str, body: &str| AgentMessage {
        version: 1,
        kind,
        from: from.to_owned(),
        to: parent.clone(),
        generation: None,
        request_id: None,
        delivery_id: Some(format!("{id}:{}", parent)),
        status: (kind == AgentMessageKind::Outcome).then_some(AgentMessageStatus::Settled),
        truncated: false,
        body: body.to_owned(),
        ..AgentMessage::default()
    };
    let incoming = [
        (
            "report",
            agent("report", AgentMessageKind::Outcome, "worker", "Done"),
        ),
        (
            "operator",
            agent(
                "operator",
                AgentMessageKind::Message,
                "operator",
                "Also check",
            ),
        ),
    ];
    for (id, message) in &incoming {
        let queued = engine.core().command(
            "sessions.queue",
            json!({ "sessionId": parent, "text": message.body, "followUp": "queue" }),
            CommandContext {
                messages: vec![message.clone()],
                ..CommandContext::system(CommandId((*id).to_owned()), AppId::MINICODE)
            },
        );
        queued.await.unwrap();
    }
    for own in ["own-steered", "own-removed"] {
        let params = json!({ "sessionId": parent, "text": own, "followUp": "queue" });
        engine.command("sessions.queue", own, params).await.unwrap();
    }
    for (queue_id, _) in &incoming {
        for method in [
            SessionsQueueUpdate::NAME,
            SessionsQueueSteer::NAME,
            SessionsQueueRemove::NAME,
            SessionsQueueHold::NAME,
        ] {
            let params = json!({ "sessionId": parent, "queueId": queue_id, "text": "Edited", "attachments": [] });
            let refused = engine
                .core()
                .command(
                    method,
                    params,
                    from_desktop(&format!("{method}-{queue_id}")),
                )
                .await;
            assert_eq!(
                refusal(refused),
                (ErrorCode::Unsupported, Some("agent_message".to_owned())),
                "{method} {queue_id}"
            );
        }
    }
    let held = engine.fixture.find(&parent).await.unwrap();
    assert_eq!(held.session.editing_queued_message_id, None);
    let queued_ids = |value: &HostSession| -> Vec<String> {
        value
            .session
            .queued_messages
            .iter()
            .map(|item| item.id.clone())
            .collect()
    };
    assert_eq!(
        queued_ids(&held),
        ["report", "operator", "own-steered", "own-removed"]
    );

    let own = |id: &str| json!({ "sessionId": parent, "queueId": id });
    let core = engine.core();
    core.command(
        SessionsQueueHold::NAME,
        own("own-steered"),
        from_desktop("hold-own"),
    )
    .await
    .unwrap();
    core.command(
        SessionsQueueRelease::NAME,
        own("own-steered"),
        from_desktop("release-own"),
    )
    .await
    .unwrap();
    core.command(
        SessionsQueueSteer::NAME,
        own("own-steered"),
        from_desktop("steer-own"),
    )
    .await
    .unwrap();
    core.command(
        SessionsQueueRemove::NAME,
        own("own-removed"),
        from_desktop("remove-own"),
    )
    .await
    .unwrap();
    engine
        .calls_until("the user's steer", |calls| {
            calls.iter().any(
                |call| matches!(call, Call::Steer { input, .. } if input.text == "own-steered"),
            )
        })
        .await;
    let left = engine.fixture.find(&parent).await.unwrap();
    assert_eq!(queued_ids(&left), ["report", "operator"]);

    engine
        .command(
            "sessions.approve",
            "approve",
            json!({
                "sessionId": parent, "runId": left.run_id, "requestId": "hold", "decision": "allow"
            }),
        )
        .await
        .unwrap();
    let done = engine
        .until(
            &parent,
            "both incoming messages ran as their own turns",
            |value| !value.session.busy && messages(value).len() == 2,
        )
        .await;
    assert_eq!(messages(&done), vec![&incoming[0].1, &incoming[1].1]);
    assert!(done.session.queued_messages.is_empty());
    let texts: Vec<String> = submits(&engine.harness.calls())
        .iter()
        .map(|input| input.text.clone())
        .collect();
    assert_eq!(texts, ["Working", "Done", "Also check"]);
    engine.stop().await;
}
