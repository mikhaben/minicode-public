use std::collections::HashSet;

use minicode_harness::api::{HarnessEvent, HarnessSignal};

#[derive(Default)]
pub(crate) struct Execution {
    calls: HashSet<String>,
    jobs: Vec<String>,
    unknown: bool,
    known: bool,
}

impl Execution {
    pub(crate) fn observe(&mut self, signal: &HarnessSignal) {
        match signal {
            HarnessSignal::ExecutionState { running, known, .. } => {
                self.jobs.clone_from(running);
                self.known = *known;
                self.unknown = !known;
            }
            HarnessSignal::Event(HarnessEvent::ToolStarted {
                call_id, status, ..
            }) => {
                if !terminal(status.as_deref()) {
                    self.calls.insert(call_id.clone());
                }
            }
            HarnessSignal::Event(HarnessEvent::ToolUpdated {
                call_id, status, ..
            }) => {
                if terminal(status.as_deref()) {
                    self.calls.remove(call_id);
                } else if matches!(
                    status.as_deref(),
                    Some("pending" | "running" | "in_progress")
                ) {
                    self.calls.insert(call_id.clone());
                }
            }
            HarnessSignal::Exited { .. } => self.lost(),
            _ => {}
        }
    }
    pub(crate) fn lost(&mut self) {
        self.known = false;
        self.unknown = true;
    }

    pub(crate) fn repeats(&self, signal: &HarnessSignal) -> bool {
        matches!(signal, HarnessSignal::ExecutionState { running, known, .. }
            if *running == self.jobs && *known == self.known)
    }

    pub(crate) fn native_activity(&self, signal: &HarnessSignal) -> bool {
        matches!(signal, HarnessSignal::ExecutionState { running, .. }
            if *running != self.jobs && (!running.is_empty() || !self.jobs.is_empty()))
    }

    pub(crate) fn quiescent(&self) -> bool {
        self.known && !self.blocked()
    }

    fn blocked(&self) -> bool {
        self.unknown || !self.calls.is_empty() || !self.jobs.is_empty()
    }
}

fn terminal(status: Option<&str>) -> bool {
    matches!(
        status,
        Some("completed" | "failed" | "cancelled" | "canceled" | "done" | "error")
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tool(id: &str) -> HarnessSignal {
        HarnessSignal::Event(HarnessEvent::ToolStarted {
            call_id: id.into(),
            title: "test tool".into(),
            kind: None,
            status: Some("in_progress".into()),
            background: false,
            preview: None,
            paths: Vec::new(),
            agent_model: None,
        })
    }
    #[test]
    fn idle_compaction_requires_known_execution() {
        let mut execution = Execution::default();
        assert!(!execution.quiescent());
        execution.observe(&HarnessSignal::ExecutionState {
            running: Vec::new(),
            agents: Vec::new(),
            known: true,
        });
        assert!(execution.quiescent());
        execution.observe(&HarnessSignal::ExecutionState {
            running: Vec::new(),
            agents: Vec::new(),
            known: false,
        });
        assert!(!execution.quiescent());
    }

    #[test]
    fn display_background_emptiness_never_ends_execution() {
        let mut execution = Execution::default();
        execution.observe(&tool("call"));
        execution.observe(&HarnessSignal::ExecutionState {
            running: vec!["child".into()],
            agents: Vec::new(),
            known: true,
        });
        execution.observe(&HarnessSignal::Event(HarnessEvent::BackgroundUpdated {
            tasks: Vec::new(),
            agents: 0,
        }));
        assert!(execution.blocked());
        execution.observe(&HarnessSignal::Event(HarnessEvent::ToolUpdated {
            call_id: "call".into(),
            title: None,
            kind: None,
            status: Some("completed".into()),
            detail: None,
            preview: None,
            paths: Vec::new(),
            agent_model: None,
        }));
        assert!(execution.blocked(), "child still runs");
        execution.observe(&HarnessSignal::ExecutionState {
            running: Vec::new(),
            agents: Vec::new(),
            known: false,
        });
        assert!(execution.blocked(), "unknown state is not an empty ledger");
        execution.observe(&HarnessSignal::ExecutionState {
            running: Vec::new(),
            agents: Vec::new(),
            known: true,
        });
        assert!(!execution.blocked());
        execution.observe(&HarnessSignal::Exited {
            code: Some(1),
            signal: None,
        });
        assert!(execution.blocked(), "unexpected exit remains unknown");
    }
    #[test]
    fn update_first_calls_need_explicit_active_status_and_terminal_completion() {
        let update = |status: Option<&str>| {
            HarnessSignal::Event(HarnessEvent::ToolUpdated {
                call_id: "call".into(),
                title: None,
                kind: None,
                status: status.map(str::to_owned),
                detail: None,
                preview: None,
                paths: Vec::new(),
                agent_model: None,
            })
        };
        for status in ["pending", "running", "in_progress"] {
            for terminal in [
                "completed",
                "failed",
                "cancelled",
                "canceled",
                "done",
                "error",
            ] {
                let mut execution = Execution::default();
                execution.observe(&update(None));
                assert!(!execution.blocked(), "metadata alone is not execution");
                execution.observe(&update(Some(status)));
                execution.observe(&update(None));
                assert!(execution.blocked(), "metadata cannot finish {status}");
                execution.observe(&update(Some(terminal)));
                execution.observe(&update(None));
                assert!(!execution.blocked(), "{terminal} must finish {status}");
            }
        }
    }
}
