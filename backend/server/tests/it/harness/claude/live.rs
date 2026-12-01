use super::*;

fn live_turn(text: &str) -> Vec<String> {
    let mut turn = turn_on(SESSION_ID, Vec::new());
    turn.drain(..2);
    turn[0] = json!({"expect_stdin":{"type":"user","message":{"role":"user","content":[{"type":"text","text":text}]}}}).to_string();
    turn
}

#[tokio::test]
async fn live_settings_reuse_the_process_and_normalize_noops() {
    let lab = Lab::new();
    let mut first = opening_on(SESSION_ID);
    first.truncate(2);
    first.extend(live_turn("before"));
    let changes = [
        json!({"subtype":"set_permission_mode","mode":"acceptEdits"}),
        json!({"subtype":"set_permission_mode","mode":"auto"}),
        json!({"subtype":"set_permission_mode","mode":"default"}),
        json!({"subtype":"apply_flag_settings","settings":{"effortLevel":"high","ultracode":false,"fastMode":true}}),
        json!({"subtype":"apply_flag_settings","settings":{"effortLevel":"xhigh","ultracode":true,"fastMode":false}}),
        json!({"subtype":"apply_flag_settings","settings":{"effortLevel":null,"ultracode":false,"fastMode":false}}),
    ];
    let texts = [
        "edits",
        "auto",
        "supervised",
        "high fast",
        "ultracode",
        "Ultrathink:\nultrathink",
    ];
    for (index, (request, text)) in changes.iter().zip(texts).enumerate() {
        first.extend(live_control(
            &format!("mc_{}", index + 2),
            request.clone(),
            true,
        ));
        first.extend(live_turn(text));
    }
    first.extend(live_turn("default"));
    first.extend(live_turn("noop"));
    let path = lab.scenario("live-settings", &first);
    let fixture = lab.fixture("turn", &path, &fake_harness(), Start::Fresh);
    let mut direct = Direct::open(fixture.request).await;
    let set = |effort: &str, fast: bool| TurnConfig {
        model_settings: [
            ("effort".into(), effort.into()),
            ("fast".into(), fast.to_string()),
        ]
        .into(),
        ..model_config()
    };
    let configs = [
        model_config(),
        TurnConfig {
            runtime_mode: RuntimeMode::AutoAcceptEdits,
            ..model_config()
        },
        TurnConfig {
            runtime_mode: RuntimeMode::Auto,
            ..model_config()
        },
        model_config(),
        set("high", true),
        set("ultracode", false),
        set("ultrathink", false),
        model_config(),
        TurnConfig {
            model_settings: [
                ("thinking".into(), "false".into()),
                ("fast".into(), "false".into()),
                ("context".into(), "200k".into()),
            ]
            .into(),
            ..model_config()
        },
    ];
    for (index, (config, text)) in configs
        .into_iter()
        .zip([
            "before",
            "edits",
            "auto",
            "supervised",
            "high fast",
            "ultracode",
            "ultrathink",
            "default",
            "noop",
        ])
        .enumerate()
    {
        assert_eq!(
            direct.session.submit(turn_with(text, config)).await,
            Admission::Accepted
        );
        direct
            .until(|signals| settled(signals).len() == index + 1)
            .await;
    }
    direct.close().await;
    let log = scenario::read_log(&lab.path("turn.log")).unwrap();
    assert_eq!(started(&log).len(), 1);
    let actual: Vec<_> = live_lines(&lab)
        .into_iter()
        .filter(|line| {
            line["type"] == "control_request" && line["request"]["subtype"] != "initialize"
        })
        .map(|line| line["request"].clone())
        .collect();
    assert_eq!(actual, changes);
}

#[tokio::test]
async fn live_spawn_only_changes_still_resume_in_new_processes() {
    let lab = Lab::new();
    let configs = [
        model_config(),
        full_access(),
        model_config(),
        TurnConfig {
            model_settings: [("effort".into(), "max".into())].into(),
            ..model_config()
        },
        TurnConfig {
            model_settings: [("context".into(), "1m".into())].into(),
            ..model_config()
        },
        TurnConfig {
            model_settings: [("thinking".into(), "true".into())].into(),
            ..model_config()
        },
        model_config(),
    ];
    let scripts: Vec<_> = configs
        .iter()
        .enumerate()
        .map(|(index, _)| {
            let mut lines = opening_on(SESSION_ID);
            lines.truncate(2);
            lines.extend(live_turn(&format!("turn {index}")));
            lines
        })
        .collect();
    let path = lab.scenarios("live-spawn-fields", &scripts);
    let fixture = lab.fixture("turn", &path, &fake_harness(), Start::Fresh);
    let mut direct = Direct::open(fixture.request).await;
    for (index, config) in configs.into_iter().enumerate() {
        assert_eq!(
            direct
                .session
                .submit(turn_with(&format!("turn {index}"), config))
                .await,
            Admission::Accepted
        );
        direct
            .until(|signals| settled(signals).len() == index + 1)
            .await;
    }
    direct.close().await;
    let log = scenario::read_log(&lab.path("turn.log")).unwrap();
    let starts = started(&log);
    assert_eq!(starts.len(), 7);
    assert!(
        starts[1]
            .1
            .iter()
            .any(|arg| arg == "--allow-dangerously-skip-permissions")
    );
    assert!(
        !starts[2]
            .1
            .iter()
            .any(|arg| arg == "--allow-dangerously-skip-permissions")
    );
    for (_, args) in &starts[1..] {
        assert!(scenario::args_contain(
            args,
            &["--resume".into(), SESSION_ID.into()]
        ));
    }
    let requests: Vec<_> = live_lines(&lab)
        .into_iter()
        .filter(|line| line["type"] == "control_request")
        .map(|line| line["request"].clone())
        .collect();
    assert_eq!(requests, vec![json!({"subtype":"initialize"}); 7]);
}

#[tokio::test]
async fn a_relaunch_inside_submit_never_starts_fresh() {
    let lab = Lab::new();
    let mut first = opening_on(SESSION_ID);
    first.truncate(2);
    first.extend(live_turn("turn 0"));
    let relaunched = vec![
        format!(r#"{{"expect_args_contain": ["--resume", "{SESSION_ID}"]}}"#),
        r#"{"expect_stdin": {"type": "control_request", "request": {"subtype": "initialize"}}}"#
            .to_owned(),
        format!(r#"{{"emit": "No conversation found with session ID: {SESSION_ID}"}}"#),
        r#"{"exit": 1}"#.to_owned(),
    ];
    let path = lab.scenarios("relaunch-lost", &[first, relaunched]);
    let fixture = lab.fixture("turn", &path, &fake_harness(), Start::Fresh);
    let mut direct = Direct::open(fixture.request).await;
    assert_eq!(
        direct
            .session
            .submit(turn_with("turn 0", model_config()))
            .await,
        Admission::Accepted
    );
    direct.until(|signals| settled(signals).len() == 1).await;
    let admission = direct
        .session
        .submit(turn_with("turn 1", full_access()))
        .await;
    assert!(
        matches!(
            &admission,
            Admission::Rejected { cause: Some(HarnessError::ConversationLost { message }), .. }
                if *message == format!("Claude Code has no conversation {SESSION_ID} to resume")
        ),
        "{admission:?}"
    );
    let log = scenario::read_log(&lab.path("turn.log")).unwrap();
    assert_eq!(started(&log).len(), 2, "{log:?}");
    let users = live_lines(&lab)
        .into_iter()
        .filter(|line| line["type"] == "user")
        .count();
    assert_eq!(users, 1);
    let signals = direct.signals.borrow().clone();
    assert!(
        !signals
            .iter()
            .any(|signal| matches!(signal, HarnessSignal::Exited { .. })),
        "{signals:?}"
    );
    direct.close().await;
}

#[tokio::test]
async fn live_control_error_and_timeout_respawn_and_run_the_same_owner_turn() {
    for failure in ["refused", "timeout", "exit"] {
        let timeout = failure == "timeout";
        let lab = Lab::new();
        let mut first = opening_on(SESSION_ID);
        first.truncate(2);
        first.extend(live_turn("before"));
        first.push(json!({"expect_stdin":{"type":"control_request","request_id":"mc_2","request":{"subtype":"set_permission_mode","mode":"acceptEdits"}}}).to_string());
        if timeout {
            first.push(json!({"pause":"claude.live.pending"}).to_string());
        } else if failure == "exit" {
            first.push(json!({"exit":3}).to_string());
        } else {
            first.push(json!({"emit":{"type":"control_response","response":{"subtype":"success","request_id":"unrelated","response":{}}}}).to_string());
            first.push(json!({"emit":{"type":"control_response","response":{"subtype":"error","request_id":"mc_2","error":"Unsupported live mode"}}}).to_string());
        }
        let mut second = opening_on(SESSION_ID);
        second.truncate(2);
        second.extend(live_turn("changed"));
        let path = lab.scenarios("live-fallback", &[first, second]);
        let mut fixture = lab.fixture("turn", &path, &fake_harness(), Start::Fresh);
        if timeout {
            fixture
                .request
                .env
                .0
                .insert("MINICODE_TEST_PAUSE".into(), "claude.live.pending".into());
        }
        let mut direct = Direct::open(fixture.request).await;
        assert_eq!(
            direct.session.submit(prompt("before")).await,
            Admission::Accepted
        );
        direct.until(|signals| settled(signals).len() == 1).await;
        let session = Arc::clone(&direct.session);
        let changed = tokio::spawn(async move {
            session
                .submit(turn_with(
                    "changed",
                    TurnConfig {
                        runtime_mode: RuntimeMode::AutoAcceptEdits,
                        ..model_config()
                    },
                ))
                .await
        });
        if timeout {
            let reached = lab.path("pause/claude.live.pending.reached");
            tokio::task::spawn_blocking(move || crate::support::daemon::wait_for_file(&reached))
                .await
                .unwrap();
            tokio::time::pause();
            tokio::time::advance(Duration::from_secs(8)).await;
            tokio::time::resume();
        }
        assert_eq!(changed.await.unwrap(), Admission::Accepted);
        let signals = direct.until(|signals| settled(signals).len() == 2).await;
        assert!(
            !signals
                .iter()
                .any(|signal| matches!(signal, HarnessSignal::Exited { .. })),
            "{failure}: {signals:?}"
        );
        direct.close().await;
        let log = scenario::read_log(&lab.path("turn.log")).unwrap();
        let starts = started(&log);
        assert_eq!(starts.len(), 2);
        assert!(scenario::args_contain(
            starts[1].1,
            &[
                "--permission-mode".into(),
                "acceptEdits".into(),
                "--resume".into(),
                SESSION_ID.into()
            ]
        ));
        let prompts: Vec<_> = live_lines(&lab)
            .into_iter()
            .filter(|line| line["type"] == "user")
            .map(|line| line["message"]["content"].clone())
            .collect();
        assert_eq!(
            prompts,
            vec![
                json!([{"type":"text","text":"before"}]),
                json!([{"type":"text","text":"changed"}])
            ]
        );
    }
}

#[tokio::test]
async fn a_live_change_that_fails_during_a_wake_still_ends_the_session() {
    for failure in ["exit", "refused"] {
        let lab = Lab::new();
        let mut lines = opening_on(SESSION_ID);
        lines.truncate(2);
        lines.extend(live_turn("before"));
        lines.push(json!({"emit":{"type":"system","subtype":"session_state_changed","state":"running","session_id":SESSION_ID}}).to_string());
        lines.push(json!({"expect_stdin":{"type":"control_request","request_id":"mc_2","request":{"subtype":"set_permission_mode","mode":"acceptEdits"}}}).to_string());
        if failure == "refused" {
            lines.push(json!({"emit":{"type":"control_response","response":{"subtype":"error","request_id":"mc_2","error":"Unsupported live mode"}}}).to_string());
        }
        lines.push(json!({"exit":3}).to_string());
        let path = lab.scenario("live-fails-during-wake", &lines);
        let fixture = lab.fixture("turn", &path, &fake_harness(), Start::Fresh);
        let mut direct = Direct::open(fixture.request).await;
        assert_eq!(
            direct.session.submit(prompt("before")).await,
            Admission::Accepted
        );
        direct.until(|signals| !wakes(signals).is_empty()).await;
        let changed = direct
            .session
            .submit(turn_with(
                "changed",
                TurnConfig {
                    runtime_mode: RuntimeMode::AutoAcceptEdits,
                    ..model_config()
                },
            ))
            .await;
        assert!(
            matches!(changed, Admission::Rejected { .. }),
            "{failure}: {changed:?}"
        );
        let signals = direct
            .until(|signals| {
                signals
                    .iter()
                    .any(|signal| matches!(signal, HarnessSignal::Exited { .. }))
            })
            .await;
        let outcomes = settled(&signals);
        assert_eq!(outcomes.len(), 2, "{failure}: {signals:#?}");
        assert!(
            matches!(outcomes[1], TurnOutcome::Failed { .. }),
            "{failure}: {signals:#?}"
        );
        assert!(
            matches!(signals.last(), Some(HarnessSignal::Exited { .. })),
            "{failure}: {signals:#?}"
        );
        direct.close().await;
        let log = scenario::read_log(&lab.path("turn.log")).unwrap();
        assert_eq!(started(&log).len(), 1, "{failure}");
    }
}
