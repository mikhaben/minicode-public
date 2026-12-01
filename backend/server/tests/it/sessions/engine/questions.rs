use super::*;

fn pending_test_question() -> ScriptStep {
    emit(HarnessEvent::QuestionAsked {
        request_id: RequestId("3".to_owned()),
        title: None,
        questions: vec![UserQuestion {
            id: "q1".to_owned(),
            header: None,
            prompt: "Choose".to_owned(),
            multi_select: false,
            allow_custom: false,
            options: vec![
                UserQuestionOption {
                    id: "yes".to_owned(),
                    label: "Yes".to_owned(),
                    description: None,
                },
                UserQuestionOption {
                    id: "other".to_owned(),
                    label: "Other".to_owned(),
                    description: None,
                },
            ],
        }],
        call_id: None,
        auto_resolve_at: None,
    })
}

fn answer_file() -> serde_json::Value {
    let path = std::env::current_exe().unwrap();
    json!({ "path": path, "name": "it", "mimeType": "application/octet-stream",
        "kind": "file", "size": 1 })
}

#[tokio::test]
async fn stores_a_pending_question_and_refuses_a_stale_answer() {
    let question = pending_test_question();
    let harness = ScriptedHarness::new(vec![submit(), question, ScriptStep::Respond]);
    let engine = Engine::start(harness).await;
    let id = engine.create("create").await;
    engine.send(&id, "send", "Work").await.unwrap();
    let asked = engine
        .until(&id, "the question is stored", |value| {
            value.session.pending_question.is_some()
        })
        .await;
    let reply = SessionAnswerParams {
        app: None,
        session_id: id.clone(),
        run_id: asked.run_id.clone().unwrap(),
        request_id: RequestId("3".to_owned()),
        reply: QuestionReply::Answered {
            answers: [("q1".to_owned(), vec!["yes".to_owned()])].into(),
            custom: Default::default(),
            files: Default::default(),
        },
    };
    let params = serde_json::to_value(&reply).unwrap();
    let other = engine.create("create-other-question-session").await;
    for (index, patch, code) in [
        (
            0,
            json!({"requestId": "another-request"}),
            ErrorCode::Conflict,
        ),
        (1, json!({"sessionId": other}), ErrorCode::Conflict),
        (2, json!({"runId": "stale-run"}), ErrorCode::Conflict),
        (
            3,
            json!({"reply": {"kind": "answered", "answers": {"unknown": ["yes"]}}}),
            ErrorCode::BadRequest,
        ),
        (
            4,
            json!({"reply": {"kind": "answered", "answers": {"q1": ["unknown"]}}}),
            ErrorCode::BadRequest,
        ),
        (
            5,
            json!({"reply": {"kind": "answered", "answers": {}, "custom": {"unknown": "text"}}}),
            ErrorCode::BadRequest,
        ),
        (
            6,
            json!({"reply": {"kind": "answered", "answers": {}, "custom": {"q1": "not allowed"}}}),
            ErrorCode::BadRequest,
        ),
        (
            7,
            json!({"reply": {"kind": "answered", "answers": {}, "custom": {"q1": "a".repeat(10_001)}}}),
            ErrorCode::LimitExceeded,
        ),
        (
            8,
            json!({"reply": {"kind": "answered", "answers": {"q1": ["other"]}, "custom": {"q1": "Rust"}}}),
            ErrorCode::BadRequest,
        ),
        (
            9,
            json!({"reply": {"kind": "answered", "answers": {}, "files": {"q1": [answer_file()]}}}),
            ErrorCode::BadRequest,
        ),
        (
            10,
            json!({"reply": {"kind": "answered", "answers": {}, "files": {"q1": vec![answer_file(); 21]}}}),
            ErrorCode::LimitExceeded,
        ),
    ] {
        let mut invalid = params.clone();
        invalid
            .as_object_mut()
            .unwrap()
            .extend(patch.as_object().unwrap().clone());
        let error = engine
            .command(
                SessionsAnswer::NAME,
                &format!("invalid-question-{index}"),
                invalid,
            )
            .await
            .unwrap_err();
        assert_eq!(error.code, code, "{error:?}");
        assert_eq!(
            engine
                .fixture
                .find(&id)
                .await
                .unwrap()
                .session
                .pending_question,
            asked.session.pending_question
        );
    }
    engine
        .command(SessionsAnswer::NAME, "answer", params.clone())
        .await
        .unwrap();
    let answered = engine.fixture.find(&id).await.unwrap();
    assert_eq!(answered.session.pending_question, None);
    assert_eq!(
        conflict_reason(engine.command(SessionsAnswer::NAME, "other", params).await),
        (ErrorCode::Conflict, Some("already_resolved".to_owned()))
    );
    let calls = engine
        .calls_until("the harness gets the answer", |calls| {
            !responds(calls).is_empty()
        })
        .await;
    assert_eq!(
        responds(&calls),
        [&InteractionReply::Answer(UserQuestionReply::Answered {
            answers: [("q1".to_owned(), vec!["yes".to_owned()])].into(),
            custom: Default::default(),
        })]
    );
    engine.stop().await;
}

#[tokio::test]
async fn an_uploaded_answer_file_reaches_the_harness_as_its_path_and_stays_with_the_session() {
    use minicode_runtime::blobs::{BlobId, BlobLimit, BlobStore, NewBlob};
    let mut question = pending_test_question();
    let ScriptStep::Emit(HarnessSignal::Event(HarnessEvent::QuestionAsked { questions, .. })) =
        &mut question
    else {
        panic!("a question event");
    };
    questions[0].allow_custom = true;
    let engine = Engine::start(ScriptedHarness::new(vec![
        submit(),
        question,
        ScriptStep::Respond,
    ]))
    .await;
    let blobs = minicode_runtime::backend::blobs::Blobs::new(
        engine.fixture.store.clone(),
        engine.fixture.sandbox.root(),
        minicode_kernel::Clock::system(),
    );
    let blob = BlobId::new();
    let new = NewBlob {
        app: Some(AppId::MINICODE),
        id: blob.clone(),
        name: "shot.png".to_owned(),
        mime_type: "image/png".to_owned(),
        size: 3,
        limit: BlobLimit {
            name: "blob_upload_bytes",
            max: 20 * 1024 * 1024,
        },
    };
    blobs.write_chunk(&new, 0, b"png").await.unwrap();
    let id = engine.create("create").await;
    engine.send(&id, "send", "Work").await.unwrap();
    let asked = engine
        .until(&id, "the question", |value| {
            value.session.pending_question.is_some()
        })
        .await;
    let file = json!({ "blobId": blob.to_string(), "name": "shot.png", "mimeType": "image/png",
        "kind": "image", "size": 3 });
    engine
        .command(
            SessionsAnswer::NAME,
            "answer",
            json!({"sessionId": id, "runId": asked.run_id, "requestId": "3", "reply": {
                "kind": "answered", "answers": {"q1": ["other"]},
                "custom": {"q1": "Like this"}, "files": {"q1": [file]}}}),
        )
        .await
        .unwrap();
    let calls = engine
        .calls_until("the harness gets the answer", |calls| {
            !responds(calls).is_empty()
        })
        .await;
    let path = serde_json::Value::String(blobs.path(&blob).to_string_lossy().into_owned());
    assert_eq!(
        responds(&calls),
        [&InteractionReply::Answer(UserQuestionReply::Answered {
            answers: [("q1".into(), vec!["other".into()])].into(),
            custom: [(
                "q1".into(),
                format!("Like this\n\nAttached file (read from disk): {path}")
            )]
            .into(),
        })]
    );
    let owners = engine
        .fixture
        .rows(&format!(
            "SELECT owner_kind, owner_id FROM blob_refs WHERE blob_id = '{blob}'"
        ))
        .await;
    assert_eq!(owners.len(), 1);
    assert_eq!(owners[0][1].as_deref(), Some(id.as_str()));
    engine.stop().await;
}

#[tokio::test]
async fn repeated_question_choices_are_refused_without_resolving_the_question() {
    let mut question = pending_test_question();
    let ScriptStep::Emit(HarnessSignal::Event(HarnessEvent::QuestionAsked { questions, .. })) =
        &mut question
    else {
        panic!("a question event");
    };
    questions[0].multi_select = true;
    let engine = Engine::start(ScriptedHarness::new(vec![
        submit(),
        question,
        ScriptStep::Respond,
    ]))
    .await;
    let id = engine.create("create").await;
    engine.send(&id, "send", "Work").await.unwrap();
    let asked = engine
        .until(&id, "the question", |value| {
            value.session.pending_question.is_some()
        })
        .await;
    let params = json!({"sessionId": id, "runId": asked.run_id, "requestId": "3", "reply": {"kind": "answered", "answers": {"q1": ["yes", "yes"]}}});
    let error = engine
        .command(SessionsAnswer::NAME, "duplicate", params)
        .await
        .unwrap_err();
    assert_eq!(error.code, ErrorCode::BadRequest);
    assert_eq!(
        engine
            .fixture
            .find(&id)
            .await
            .unwrap()
            .session
            .pending_question,
        asked.session.pending_question
    );
    engine.command(SessionsAnswer::NAME, "valid", json!({"sessionId": id, "runId": asked.run_id, "requestId": "3", "reply": {"kind": "answered", "answers": {"q1": ["yes", "other"]}}})).await.unwrap();
    let calls = engine
        .calls_until("the distinct choices reach the harness", |calls| {
            !responds(calls).is_empty()
        })
        .await;
    assert_eq!(
        responds(&calls),
        [&InteractionReply::Answer(UserQuestionReply::Answered {
            answers: [("q1".into(), vec!["yes".into(), "other".into()])].into(),
            custom: Default::default(),
        })]
    );
    engine.stop().await;
}

#[tokio::test]
async fn questions_can_be_skipped_or_answered_empty_and_cancelled_questions_stay_resolved() {
    for (reply, native) in [
        (json!({"kind": "skipped"}), UserQuestionReply::Skipped),
        (
            json!({"kind": "answered", "answers": {}}),
            UserQuestionReply::Answered {
                answers: Default::default(),
                custom: Default::default(),
            },
        ),
    ] {
        let engine = Engine::start(ScriptedHarness::new(vec![
            submit(),
            pending_test_question(),
            ScriptStep::Respond,
        ]))
        .await;
        let id = engine.create("create").await;
        engine.send(&id, "send", "Work").await.unwrap();
        let asked = engine
            .until(&id, "the question", |value| {
                value.session.pending_question.is_some()
            })
            .await;
        engine
            .command(
                SessionsAnswer::NAME,
                "answer",
                json!({"sessionId": id, "runId": asked.run_id, "requestId": "3", "reply": reply}),
            )
            .await
            .unwrap();
        let calls = engine
            .calls_until("the harness receives the reply", |calls| {
                !responds(calls).is_empty()
            })
            .await;
        assert_eq!(responds(&calls), [&InteractionReply::Answer(native)]);
        assert!(
            engine
                .fixture
                .find(&id)
                .await
                .unwrap()
                .session
                .pending_question
                .is_none()
        );
        engine.stop().await;
    }
    let engine = Engine::start(ScriptedHarness::new(vec![
        submit(),
        pending_test_question(),
        ScriptStep::Interrupt,
        settle(TurnOutcome::Cancelled),
    ]))
    .await;
    let id = engine.create("create").await;
    engine.send(&id, "send", "Work").await.unwrap();
    let asked = engine
        .until(&id, "the question", |value| {
            value.session.pending_question.is_some()
        })
        .await;
    engine
        .command(
            SessionsCancel::NAME,
            "cancel",
            json!({"sessionId": id, "runId": asked.run_id}),
        )
        .await
        .unwrap();
    engine.until(&id, "cancelled", idle).await;
    let error = engine.command(SessionsAnswer::NAME, "stale-question", json!({"sessionId": id, "runId": asked.run_id, "requestId": "3", "reply": {"kind": "answered", "answers": {"q1": ["yes"]}}})).await.unwrap_err();
    assert_eq!(error.code, ErrorCode::Conflict);
    assert!(responds(&engine.harness.calls()).is_empty());
    engine.stop().await;
}
