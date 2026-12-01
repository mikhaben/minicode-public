use super::*;
use minicode_app_client::rules::agent_tree::{AgentTreeRow, RowAgentStatus, RowStatusTree};
use minicode_connection::minicode_protocol::agent::ActiveSession;

#[derive(Clone, Copy)]
pub(super) struct RowFacts {
    pub priority: PriorityFacts,
    pub status: SessionRowStatus,
    pub agents: u32,
}

pub(super) fn priority_facts<'a>(
    sessions: &[&'a HostSessionSummary],
    active: Option<&str>,
    extras: &HashMap<String, Vec<AgentTreeRow>>,
    activity: &[ActiveSession],
) -> HashMap<&'a str, RowFacts> {
    let agents = RowStatusTree::new(sessions, activity, extras);
    sessions
        .iter()
        .map(|session| {
            let RowAgentStatus { status, running } = agents.row_status(session);
            (
                session.id.as_str(),
                RowFacts {
                    status,
                    agents: running,
                    priority: PriorityFacts {
                        needs_approval: status == SessionRowStatus::Needs,
                        busy: matches!(
                            status,
                            SessionRowStatus::Working
                                | SessionRowStatus::Sending
                                | SessionRowStatus::Background
                        ),
                        done: is_unseen(session) && active != Some(session.id.as_str()),
                    },
                },
            )
        })
        .collect()
}
