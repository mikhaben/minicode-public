use super::*;
use crate::composer::SendingRow;
use crate::drafts::Draft;
use crate::transcript::Sent;
use minicode_app_client::rules::follow_up::SentPlace;
use minicode_app_client::rules::session_turns::{
    UserTurnView, held_messages, held_place, is_compacting_session, sent_turn, session_sent_place,
};
use minicode_connection::minicode_protocol::sessions::SessionStatus;
use minicode_ui::draft_files::DraftFile;
use std::collections::HashSet;
use std::sync::Arc;

mod stop;

pub(super) enum SendOrigin {
    Live,
    Draft(String),
    Replay(u64),
}

impl SendOrigin {
    pub(super) fn verified(&self) -> Option<u64> {
        match self {
            Self::Replay(generation) => Some(*generation),
            Self::Draft(_) | Self::Live => None,
        }
    }
}

#[derive(Default)]
pub(super) struct DeliveryState {
    pending: HashMap<u64, Pending>,
    next_draft: Option<Draft>,
    pub(super) next_app_written: bool,
    sending: bool,
    deferred_stop: bool,
    leave_wake: Option<Task<()>>,
}

impl DeliveryState {
    pub(super) fn can_defer_preparation(&self) -> bool {
        self.pending.is_empty() && !self.deferred_stop
    }
}

struct Pending {
    command_id: String,
    prompt: Arc<UserTurnView>,
    row: SendingRow,
    editing: bool,
    promoted_draft: Option<String>,
    revision: Option<u64>,
    held: bool,
}

impl SessionView {
    pub(super) fn capture_delivery_draft(&mut self, cx: &App) {
        self.delivery.next_draft = self.composer.read(cx).draft(cx);
    }

    pub(super) fn restore_refused_delivery(
        &self,
        local: u64,
        failed: &Outgoing,
        cx: &mut Context<Self>,
    ) {
        let id = self
            .delivery
            .pending
            .get(&local)
            .map(|pending| pending.command_id.as_str());
        self.composer.update(cx, |input, cx| {
            input.restore_refused_delivery(id, &failed.text, &failed.attachments, cx);
        });
    }

    pub(super) fn return_unsent_delivery(
        &mut self,
        local: u64,
        failed: &Outgoing,
        cx: &mut Context<Self>,
    ) {
        let id = self
            .delivery
            .pending
            .remove(&local)
            .map(|pending| pending.command_id);
        self.composer.update(cx, |input, cx| {
            input.return_unsent_delivery(id.as_deref(), &failed.text, cx);
        });
    }

    pub(super) fn dispatch_prepared(
        &mut self,
        raw: String,
        attachments: Vec<Attachment>,
        follow_up: FollowUpBehavior,
        method: FollowUpMethod,
        origin: SendOrigin,
        cx: &mut Context<Self>,
    ) {
        let local = self.next_local;
        self.next_local += 1;
        let text = raw.trim().to_owned();
        let mut draft = self.delivery.next_draft.take();
        if let Some(draft) = &mut draft {
            draft.files = attachments
                .iter()
                .cloned()
                .map(DraftFile::from_attachment)
                .collect();
        }
        let verified = origin.verified();
        let draft_block_id = match origin {
            SendOrigin::Draft(id) => Some(id),
            _ => None,
        };
        let promoted_draft = draft_block_id.clone();
        let session_id = self.key.session_id.clone();
        let app_written = std::mem::take(&mut self.delivery.next_app_written);
        let undo_ms = (self.undo_send && !app_written).then_some(UNDO_SEND_DELAY_MS);
        let prepared = match method {
            FollowUpMethod::Steer => self.machine.prepare_command::<SessionsSteer>(
                SessionSteerParams {
                    session_id,
                    text: text.clone(),
                    attachments: attachments.clone(),
                    presentation: None,
                    undo_ms,
                    app: None,
                },
                verified,
                cx,
            ),
            FollowUpMethod::Queue => self.machine.prepare_command::<SessionsQueue>(
                SessionQueueParams {
                    session_id,
                    text: text.clone(),
                    attachments: attachments.clone(),
                    presentation: None,
                    follow_up: Some(follow_up),
                    undo_ms,
                    app: None,
                },
                verified,
                cx,
            ),
            FollowUpMethod::EditLastTurn => self.machine.prepare_command::<SessionsEditLastTurn>(
                SessionEditLastTurnParams {
                    session_id,
                    text: text.clone(),
                    attachments: attachments.clone(),
                    presentation: None,
                    undo_ms,
                    app: None,
                },
                verified,
                cx,
            ),
            FollowUpMethod::Send => self.machine.prepare_command::<SessionsSend>(
                SessionSendParams {
                    session_id,
                    text: text.clone(),
                    attachments: attachments.clone(),
                    follow_up: Some(follow_up),
                    draft_block_id,
                    undo_ms,
                    ..SessionSendParams::default()
                },
                verified,
                cx,
            ),
        };
        let user_started = self.live.value().is_none_or(|host| {
            host.session.parent_session_id.is_none() && host.session.automation_id.is_none()
        });
        let granted = match user_started {
            true => {
                crate::automations::grant_mentioned(&self.machine, &self.key.session_id, &text, cx)
            }
            false => Task::ready(Ok(())),
        };
        cx.spawn(async move |view, cx| {
            if let Err(problem) = granted.await {
                let _gone = view.update(cx, |view, cx| view.problem(problem, cx));
            }
        })
        .detach();
        let busy = self.composer.read(cx).is_busy();
        let editing = method == FollowUpMethod::EditLastTurn;
        let place = self.live.value().map_or(SentPlace::Transcript, |host| {
            session_sent_place(host, busy, Some(follow_up), editing)
        });
        if place == SentPlace::Transcript {
            self.history.pinned = None;
            self.transcript.feed().jump_to_end();
        }
        let id = prepared.command_id;
        let draft_text = draft.as_ref().map_or(raw, |draft| draft.text.clone());
        self.composer.update(cx, |input, cx| {
            input.remember_delivery(id.clone(), draft, cx)
        });
        self.delivery.pending.insert(
            local,
            Pending {
                command_id: id.clone(),
                prompt: Arc::new(sent_turn(&id, &text, attachments.clone(), None)),
                row: SendingRow {
                    id,
                    text: text.clone(),
                    attachments: attachments.clone(),
                    place,
                },
                editing,
                promoted_draft,
                revision: None,
                held: undo_ms.is_some(),
            },
        );
        self.outgoing.push(Outgoing {
            local,
            text: draft_text,
            attachments,
            method,
            delivery: Delivery::Sending,
        });
        self.sync_delivery(cx);
        cx.spawn(async move |view, cx| {
            let answer = prepared.answer.await;
            let _ = view.update(cx, |view, cx| view.delivered(local, answer, cx));
        })
        .detach();
        cx.notify();
    }

    pub(super) fn delivery_answer(
        &mut self,
        local: u64,
        answer: &Result<CommandReceipt, CommandError>,
        cx: &mut Context<Self>,
    ) {
        if let Ok(receipt) = answer {
            if let Some(pending) = self.delivery.pending.get_mut(&local) {
                pending.revision = Some(receipt.revision);
            }
            cx.emit(SessionEvent::Continued(self.row_id().to_owned()));
        }
    }

    pub fn is_sending(&self) -> bool {
        if self.preparing_workspace.is_some() {
            return true;
        }
        if self
            .live
            .value()
            .is_some_and(|host| host.status == SessionStatus::Running)
        {
            return false;
        }
        let held = self.live.value().is_some_and(|host| {
            host.session
                .sending
                .iter()
                .any(|message| message.refused.is_none())
        });
        held || self.delivery.pending.iter().any(|(local, pending)| {
            pending.revision.is_some()
                || self.outgoing.iter().any(|entry| {
                    entry.local == *local && !matches!(entry.delivery, Delivery::Uncertain { .. })
                })
        })
    }

    pub(super) fn sync_delivery(&mut self, cx: &mut Context<Self>) {
        self.read_shell_history(cx);
        let Some(host) = self.live.value() else {
            return;
        };
        let accepted: HashSet<_> = if self.delivery.pending.is_empty() {
            HashSet::new()
        } else {
            host.session
                .blocks
                .iter()
                .map(|block| {
                    #[cfg(test)]
                    gpui::frame_stats::count("delivery block IDs visited");
                    block.id()
                })
                .chain(
                    host.session
                        .sending
                        .iter()
                        .map(|message| message.id.as_str()),
                )
                .chain(
                    host.session
                        .queued_messages
                        .iter()
                        .map(|message| message.id.as_str()),
                )
                .collect()
        };
        let settled: Vec<_> = self
            .delivery
            .pending
            .iter()
            .filter_map(|(local, pending)| {
                (accepted.contains(pending.command_id.as_str())
                    || pending
                        .revision
                        .is_some_and(|revision| host.revision >= revision))
                .then_some(*local)
            })
            .collect();
        self.outgoing
            .retain(|entry| !settled.contains(&entry.local));
        for local in settled {
            self.delivery.pending.remove(&local);
        }
        self.delivery.pending.retain(|local, pending| {
            pending.revision.is_some() || self.outgoing.iter().any(|entry| entry.local == *local)
        });
        let mut prompts = Vec::new();
        let mut held_ids = HashSet::new();
        let mut promoted = HashSet::new();
        let mut rows = Vec::new();
        let mut pending: Vec<_> = self.delivery.pending.iter().collect();
        pending.sort_by_key(|(local, _)| **local);
        let compacting = is_compacting_session(host);
        for (local, pending) in pending {
            let showing = pending.revision.is_some()
                || self.outgoing.iter().any(|entry| {
                    entry.local == *local && !matches!(entry.delivery, Delivery::Uncertain { .. })
                });
            if !showing || pending.editing {
                continue;
            }
            if let Some(id) = &pending.promoted_draft {
                promoted.insert(id.clone());
            }
            if pending.row.place == SentPlace::Transcript {
                if compacting {
                    rows.push(SendingRow {
                        place: SentPlace::QueueLast,
                        ..pending.row.clone()
                    });
                    continue;
                }
                if pending.held {
                    held_ids.insert(pending.prompt.id.clone());
                }
                prompts.push(pending.prompt.clone());
            } else {
                rows.push(pending.row.clone());
            }
        }
        for held in held_messages(&host.session) {
            if let Some(id) = &held.draft_block_id {
                promoted.insert(id.clone());
            }
            if held.method
                != minicode_connection::minicode_protocol::sessions::SendingMethod::EditLastTurn
                && held_place(held, host) == SentPlace::Transcript
            {
                let prompt = Arc::new(sent_turn(
                    &held.id,
                    &held.text,
                    held.attachments.clone(),
                    None,
                ));
                held_ids.insert(prompt.id.clone());
                prompts.push(prompt);
            }
        }
        let retained: HashSet<_> = self
            .delivery
            .pending
            .values()
            .map(|pending| pending.command_id.clone())
            .chain(host.session.sending.iter().map(|held| held.id.clone()))
            .collect();
        let enriched = self.shell_history.apply(&self.machine.id.0, host);
        let now = cx.background_executor().now();
        self.transcript.sync_sent(
            &enriched,
            Sent {
                prompts,
                held: held_ids,
                promoted,
                now: minicode_ui::motion::still(cx).is_none().then_some(now),
            },
        );
        self.delivery.leave_wake = self.transcript.leaves_by().map(|by| {
            let wait = by.saturating_duration_since(now);
            cx.spawn(async move |view, cx| {
                cx.background_executor().timer(wait).await;
                let _ = view.update(cx, |view, cx| view.sync_delivery(cx));
            })
        });
        let busy = host.status == SessionStatus::Running || self.unconfirmed_busy();
        let awaiting_hold = self.delivery.pending.iter().any(|(local, pending)| {
            pending.held
                && pending.revision.is_none()
                && self.outgoing.iter().any(|entry| {
                    entry.local == *local && matches!(entry.delivery, Delivery::Sending)
                })
        });
        self.composer.update(cx, |input, cx| {
            input.set_busy(busy, cx);
            input.set_awaiting_hold(awaiting_hold, cx);
            input.prune_delivery(&retained);
            input.present_delivery(rows, cx);
        });
        self.sync_anchor(cx);
        self.history_synced(cx);
        self.settle_deferred_stop(cx);
        let sending = self.is_sending();
        if sending != self.delivery.sending {
            self.delivery.sending = sending;
            cx.emit(SessionEvent::DeliveryChanged);
        }
        cx.notify();
    }

    pub(super) fn workspace_failed(
        &mut self,
        error: String,
        attachments: &[Attachment],
        cx: &mut Context<Self>,
    ) {
        self.delivery.next_app_written = false;
        if let Some(draft) = self.delivery.next_draft.take() {
            self.composer.update(cx, |composer, cx| {
                if composer.is_empty(cx) {
                    composer.restore_snapshot(draft, attachments, cx);
                } else {
                    composer.append_insert(&draft.text, cx);
                    composer.add(draft.files, cx);
                }
            });
        }
        self.problem(format!("Preparing worktree failed: {error}"), cx);
    }
}
