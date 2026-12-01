mod binaries;
mod captures;
mod claude;
mod codex;
mod contract;
mod golden;
mod http_sse;
mod jsonrpc;
mod opencode;
mod opencode_stop;
mod pi;

use std::future::Future;
use std::path::Path;
use std::time::Duration;

use minicode_harness::api::{
    HarnessError, HarnessEvent, HarnessSignal, SIGNAL_CHANNEL_CAPACITY, TextRunSignal, TurnConfig,
    TurnInput, TurnOutcome,
};
use minicode_testkit::contract::{Case, ContractReport, Invariant, process_alive};
use minicode_testkit::scenario::{self, FakeLogRecord};
use tokio::sync::mpsc;

pub(super) async fn all_gone(log: &Path, timeout: Duration) {
    let records = scenario::read_log(log).unwrap_or_default();
    let pids = scenario::logged_pids(&records);
    let deadline = tokio::time::Instant::now() + timeout;
    for pid in pids {
        while process_alive(pid).await.expect("ps") {
            assert!(
                tokio::time::Instant::now() < deadline,
                "pid {pid} outlived the text run"
            );
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    }
}

pub(super) async fn text_outcome<F>(
    run: impl FnOnce(mpsc::Sender<TextRunSignal>) -> F,
) -> (Result<String, HarnessError>, Vec<TextRunSignal>)
where
    F: Future<Output = Result<String, HarnessError>>,
{
    let (signals, mut received) = mpsc::channel(SIGNAL_CHANNEL_CAPACITY);
    let collect = async move {
        let mut seen = Vec::new();
        while let Some(signal) = received.recv().await {
            seen.push(signal);
        }
        seen
    };
    tokio::join!(run(signals), collect)
}

pub(super) fn started(log: &[FakeLogRecord]) -> Vec<(u32, &[String])> {
    log.iter()
        .filter_map(|record| match record {
            FakeLogRecord::Started { pid, args, .. } => Some((*pid, args.as_slice())),
            _ => None,
        })
        .collect()
}

pub(super) fn position(signals: &[HarnessSignal], wanted: &HarnessSignal) -> usize {
    signals
        .iter()
        .position(|signal| signal == wanted)
        .unwrap_or_else(|| panic!("no {wanted:?} in {signals:#?}"))
}

pub(super) fn position_of(
    signals: &[HarnessSignal],
    wanted: impl Fn(&HarnessSignal) -> bool,
) -> usize {
    signals
        .iter()
        .position(wanted)
        .unwrap_or_else(|| panic!("no match in {signals:#?}"))
}

pub(super) fn settled(signals: &[HarnessSignal]) -> Vec<&TurnOutcome> {
    signals
        .iter()
        .filter_map(|signal| match signal {
            HarnessSignal::TurnSettled { outcome } => Some(outcome),
            _ => None,
        })
        .collect()
}

pub(super) fn assert_full_report(report: &ContractReport) {
    for invariant in [
        Invariant::BoundFirst,
        Invariant::NoSettleOnOpen,
        Invariant::TurnSettlesOnce,
        Invariant::ExitedLast,
        Invariant::DeathFailsTurn,
        Invariant::WriteIsNotAcceptance,
        Invariant::UnknownNotResent,
        Invariant::TerminateWhileFull,
        Invariant::CloseLeavesNoDescendant,
        Invariant::SteerAddsNoTurn,
        Invariant::RequestsSettle,
        Invariant::SubagentParentKnown,
        Invariant::CompactIsOneTurn,
        Invariant::TurnStartedOncePerTurn,
        Invariant::DeadlineOnlyForOpenQuestion,
        Invariant::RewindOnlyWhileIdle,
        Invariant::TextRunEnds,
        Invariant::ParkLeavesNoDescendant,
        Invariant::AccessEnforced,
        Invariant::ImageSaved,
    ] {
        assert!(
            report.checked.contains(&invariant),
            "{invariant:?} wasn't checked: {report:?}"
        );
    }
    assert!(
        report.skipped.iter().all(|skip| matches!(
            skip.case,
            Case::Resume | Case::LostResume | Case::Config | Case::Environment
        )),
        "{:?}",
        report.skipped
    );
}

pub(super) fn events(signals: &[HarnessSignal]) -> Vec<&HarnessEvent> {
    signals
        .iter()
        .filter_map(|signal| match signal {
            HarnessSignal::Event(event) => Some(event),
            _ => None,
        })
        .collect()
}

pub(super) fn model_config(model: &str) -> TurnConfig {
    TurnConfig {
        model: Some(model.into()),
        ..TurnConfig::default()
    }
}

pub(super) fn prompt(text: &str, config: TurnConfig) -> TurnInput {
    TurnInput {
        run_id: format!("run-{text}"),
        text: text.into(),
        attachments: Vec::new(),
        config,
        instructions: None,
        objectives: None,
    }
}
