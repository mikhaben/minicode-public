use std::collections::HashMap;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use tokio::sync::mpsc;
use tokio_util::sync::CancellationToken;

use super::core::CoreMsg;
use super::core::configure::AppliedConfig;
use super::core::steer::Steers;
use minicode_harness::api::{HarnessSession, HarnessSignal, TurnConfig, TurnInput};
use minicode_protocol::HarnessId;
use minicode_protocol::sessions::{Block, Wake};
use minicode_runtime::WorkLease;

pub const HARNESS_IDLE_PARK: Duration = Duration::from_secs(30 * 60);

pub const BACKGROUND_PARK_CAP: Duration = Duration::from_secs(4 * 60 * 60);

pub const WAKE_GRACE: Duration = HARNESS_IDLE_PARK;

pub const BACKGROUND_BANNER_HOLD: Duration = Duration::from_secs(10 * 60);

pub const BACKGROUND_WAKE_GRACE: Duration = Duration::from_secs(30);

#[derive(Default)]
pub(crate) struct Runtime {
    pub execution: crate::core::execution::Execution,
    pub process: Option<Process>,
    pub lease: Option<WorkLease>,
    pub flush_due: bool,
    pub published_at: Option<tokio::time::Instant>,
    pub park_timer: Option<u64>,
    pub wake_timer: Option<u64>,
    pub kickoff: Option<Kickoff>,
    pub settle_retry: bool,
    pub steers: Steers,
    pub context: Option<crate::core::agents::TurnContext>,
    pub prepared: Option<TurnInput>,
    pub relaunched: Option<String>,
}

impl Runtime {
    pub fn idle(&self) -> bool {
        self.process.is_none()
            && self.lease.is_none()
            && !self.flush_due
            && self.kickoff.is_none()
            && !self.settle_retry
            && self.steers.idle()
    }

    pub fn open(&self) -> Option<(u64, Arc<dyn HarnessSession>)> {
        match &self.process {
            Some(Process {
                id,
                state: ProcessState::Open(harness),
                ..
            }) => Some((*id, Arc::clone(harness))),
            _ => None,
        }
    }
}

pub(crate) enum Kickoff {
    Submit(TurnInput),
    Compact(TurnConfig),
    Rewind {
        provider_turn_id: Option<String>,
        input: TurnInput,
        original: Vec<Arc<Block>>,
    },
}

pub(crate) struct Process {
    pub id: u64,
    pub last_signal: Option<tokio::time::Instant>,
    pub harness: HarnessId,
    pub applied: Option<AppliedConfig>,
    pub run_id: String,
    pub state: ProcessState,
    pub ended: CancellationToken,
    pub parked: Option<CancellationToken>,
    pub foreign: Option<Foreign>,
    pub native: crate::native::Bindings,
}

pub(crate) struct Foreign {
    pub wake: Wake,
    pub signals: Vec<HarnessSignal>,
    pub settled: bool,
}

#[derive(Clone, Default)]
pub(crate) struct Unwritten(Arc<Mutex<HashMap<String, HarnessId>>>);

impl Unwritten {
    pub fn parked(&self, session_id: &str, harness: HarnessId, empty: bool) {
        let mut parked = self.lock();
        if empty {
            parked.insert(session_id.to_owned(), harness);
        } else {
            parked.remove(session_id);
        }
    }

    pub(crate) fn is_unwritten(&self, session_id: &str, harness: HarnessId) -> bool {
        self.lock().get(session_id) == Some(&harness)
    }

    pub fn take(&self, session_id: &str, harness: HarnessId) -> bool {
        let mut parked = self.lock();
        let unwritten = parked.get(session_id) == Some(&harness);
        if unwritten {
            parked.remove(session_id);
        }
        unwritten
    }

    pub fn forget(&self, session_id: &str) {
        self.lock().remove(session_id);
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, HashMap<String, HarnessId>> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

pub(crate) enum ProcessState {
    Opening { park: bool },
    Open(Arc<dyn HarnessSession>),
    Parking,
}

pub(crate) fn after(delay: Duration, outbox: mpsc::Sender<CoreMsg>, message: CoreMsg) {
    let due = tokio::time::Instant::now() + delay;
    tokio::spawn(async move {
        tokio::time::sleep_until(due).await;
        let _ = outbox.send(message).await;
    });
}
