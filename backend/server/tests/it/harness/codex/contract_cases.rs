use super::*;

fn every_case(lab: &Lab) -> ContractFixtures {
    let slot_fixture =
        |slot: Slot| lab.slot_fixture(slot, &scenario_path(slot.default()), Start::Fresh);
    let resume = lab.fixture("resume", &scenario_path("05-resume"), Start::Resume);
    let lost = lab.fixture("lost", &scenario_path("07-resume-not-found"), Start::Resume);
    let config = lab.fixture("config", &scenario_path("31-config-turns"), Start::Fresh);
    let sol = TurnConfig {
        model: Some("gpt-5.6-sol".into()),
        ..model_config()
    };
    let effort = TurnConfig {
        model_settings: [
            ("reasoningEffort".to_owned(), "high".to_owned()),
            ("serviceTier".to_owned(), "priority".to_owned()),
        ]
        .into(),
        ..sol.clone()
    };
    let edits = TurnConfig {
        runtime_mode: RuntimeMode::AutoAcceptEdits,
        ..effort.clone()
    };
    let standard = TurnConfig {
        model_settings: [
            ("reasoningEffort".to_owned(), "high".to_owned()),
            ("serviceTier".to_owned(), "default".to_owned()),
        ]
        .into(),
        ..edits.clone()
    };
    let turns = vec![
        (sol, None),
        (effort, None),
        (edits.clone(), None),
        (edits, Some("Operator context".to_owned())),
        (standard, Some("Operator context".to_owned())),
    ];
    let mut environment = lab.fixture("environment", &scenario_path("01-plain-turn"), Start::Fresh);
    let mut inherited = environment.request.env.clone();
    for (key, value) in [
        ("CODEX_THREAD_ID", "thr_parent"),
        ("CLAUDECODE", "1"),
        ("HERDR_ENV", "1"),
        ("HERDR_PANE_ID", "pane-1"),
        ("CODEX_HOME", "/elsewhere/.codex"),
        ("OPENAI_API_KEY", "sk-foreign"),
        ("CODEX_API_KEY", "foreign-codex-key"),
        ("CODEX_ACCESS_TOKEN", "foreign-token"),
    ] {
        inherited.0.insert(key.into(), value.into());
    }
    environment.request.env = child_environment(
        &inherited,
        &crate::support::native_place(),
        &environment.request.binary,
    );
    environment.request.grant = Some(agent_grant(lab));
    ContractFixtures {
        turn: slot_fixture(Slot::Turn),
        crash: lab.fixture("crash", &scenario_path("09-crash"), Start::Fresh),
        flood: lab.flood(),
        unacknowledged: Some(lab.fixture(
            "unacknowledged",
            &scenario_path("unacknowledged"),
            Start::Fresh,
        )),
        steer: Some(slot_fixture(Slot::Steer)),
        compact: Some(slot_fixture(Slot::Compact)),
        question: Some(slot_fixture(Slot::Question)),
        rewind: Some(slot_fixture(Slot::Rewind)),
        text_run: Some(lab.text_run(&scenario_path("20-text-run"))),
        park: Some(slot_fixture(Slot::Park)),
        resume: Some(resume),
        lost_resume: Some(lost),
        config: Some(ConfigFixture {
            fixture: config,
            turns,
        }),
        environment: Some(environment),
        timeout: TIMEOUT,
    }
}

#[tokio::test]
async fn every_case_holds() {
    let lab = Lab::new();
    let harness = Driven::new(&lab.path("none.log"), Action::Watch, CODEX_TIMINGS);
    let report = contract::run(&harness, every_case(&lab))
        .await
        .unwrap_or_else(|error| panic!("{error}"));
    assert_full_report(&report);
    let skipped: Vec<(Case, Invariant)> = report
        .skipped
        .iter()
        .map(|skip| (skip.case, skip.invariant))
        .collect();
    assert_eq!(
        skipped,
        [(Case::Config, Invariant::ReopenNotInPlace)],
        "{:?}",
        report.skipped
    );
    for invariant in [
        Invariant::NoSettleOnResume,
        Invariant::LostResumeNotice,
        Invariant::ContinuityReported,
        Invariant::InPlaceKeepsProcess,
        Invariant::ImageSaved,
        Invariant::EnvScrubbed,
    ] {
        assert!(report.checked.contains(&invariant), "{invariant:?}");
    }
    let log = scenario::read_log(&lab.path("config.log")).expect("config log");
    assert_eq!(started(&log).len(), 1, "{log:?}");
    assert_eq!(sent(&log, "turn/start").len(), 6, "{log:?}");
}
