use super::*;

#[tokio::test]
async fn every_case_holds() {
    let lab = Lab::new();
    let harness = minicode_integrations::claude::harness();
    let report = contract::run(harness.as_ref(), every_case(&lab))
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
        [
            (Case::Unacknowledged, Invariant::WriteIsNotAcceptance),
            (Case::Unacknowledged, Invariant::UnknownNotResent),
            (Case::Rewind, Invariant::RewindOnlyWhileIdle),
        ],
        "{:?}",
        report.skipped
    );
    for invariant in [
        Invariant::NoSettleOnResume,
        Invariant::LostResumeNotice,
        Invariant::ContinuityReported,
        Invariant::ReopenNotInPlace,
        Invariant::ImageSaved,
        Invariant::EnvScrubbed,
        Invariant::InPlaceKeepsProcess,
    ] {
        assert!(report.checked.contains(&invariant), "{invariant:?}");
    }
    let log = scenario::read_log(&lab.path("config.log")).expect("config log");
    let starts = started(&log);
    assert_eq!(starts.len(), 3, "{log:?}");
    let last = starts[2].1;
    assert!(
        scenario::args_contain(
            last,
            &["--append-system-prompt".into(), "Operator context".into()]
        ),
        "{last:?}"
    );
}
