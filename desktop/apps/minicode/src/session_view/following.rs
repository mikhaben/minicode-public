#[cfg(all(test, target_os = "macos"))]
use super::feed_perf_tests::stress::PreparationTimings;
use super::*;
use minicode_connection::minicode_protocol::sessions::{SessionStatus, SessionSync};

#[derive(Default)]
pub(super) struct ConnectionHold {
    held: bool,
    seen: Option<(Option<String>, SessionStatus)>,
    verified_generation: Option<u64>,
}

impl SessionView {
    fn connection_generation(&self, cx: &App) -> Option<u64> {
        self.machine
            .machines
            .read(cx)
            .open_generation(&self.machine.id)
    }

    pub(super) fn connection_changed(&mut self, cx: &mut Context<Self>) {
        let generation = self.connection_generation(cx);
        if generation.is_none() {
            self.connection_hold.verified_generation = None;
        }
        if generation.is_none()
            || generation != self.connection_hold.verified_generation
            || self.machine.checking(cx)
        {
            self.hold_connection(cx);
        } else if let Some(generation) = generation.filter(|_| self.connection_hold.held) {
            self.release_connection_hold(generation, cx);
        }
    }

    fn hold_connection(&mut self, cx: &mut Context<Self>) {
        if !self.connection_hold.held && self.reading == Reading::Loaded {
            self.connection_hold.held = true;
            self.connection_hold.seen = self
                .live
                .value()
                .map(|host| (host.run_id.clone(), host.status));
            self.composer
                .update(cx, |composer, cx| composer.await_connection(cx));
        }
    }

    fn release_connection_hold(&mut self, generation: u64, cx: &mut Context<Self>) {
        self.connection_hold.held = false;
        let seen = self.connection_hold.seen.take();
        let writable = self.live.value().is_some_and(|host| {
            !host.archived
                && !host.session.worktree_removed
                && seen
                    .as_ref()
                    .is_none_or(|(run, status)| *run == host.run_id && *status == host.status)
        });
        self.composer.update(cx, |composer, cx| {
            composer.session_loaded(writable, Some(generation), cx)
        });
    }

    fn session_answered(&mut self, generation: u64, writable: bool, cx: &mut Context<Self>) {
        self.connection_hold.verified_generation = Some(generation);
        if self.connection_generation(cx) != Some(generation) || self.machine.checking(cx) {
            self.hold_connection(cx);
        } else if self.connection_hold.held {
            self.release_connection_hold(generation, cx);
        } else {
            self.composer.update(cx, |composer, cx| {
                composer.session_loaded(writable, Some(generation), cx)
            });
        }
    }

    fn feed_stopped(&mut self, reading: Reading, cx: &mut Context<Self>) {
        self.connection_hold = ConnectionHold::default();
        self.composer
            .update(cx, |composer, cx| composer.session_failed(cx));
        if self.reading != Reading::Gone {
            self.reading = reading;
        }
        cx.notify();
    }

    pub fn read_again(&mut self, cx: &mut Context<Self>) {
        let machine = self.machine.clone();
        self.agent_feeds
            .follow_again(&machine, &self.key.session_id, cx);
        self.refresh_agents(cx);
        if !matches!(self.reading, Reading::Failed(_)) {
            return;
        }
        self.reading = if self.live.value().is_some() {
            Reading::Loaded
        } else {
            Reading::Loading
        };
        if self.reading == Reading::Loading {
            self.composer
                .update(cx, |composer, cx| composer.await_session(cx));
        }
        self.connection_changed(cx);
        self._follow = Self::follow(self.key.session_id.clone(), cx);
        cx.notify();
    }

    pub(super) fn follow(session_id: String, cx: &mut Context<Self>) -> Task<()> {
        let params = SessionTopicParams {
            session_id,
            view: TopicView::Chat,
            app: None,
            window: None,
        };
        cx.spawn(async move |view, cx| {
            loop {
                let subscribed = view.update(cx, |view, cx| {
                    view.machine.subscribe::<SessionTopic>(params.clone(), cx)
                });
                let mut subscription = match subscribed {
                    Ok(Ok(subscription)) => subscription,
                    Ok(Err(error)) => {
                        let _ = view.update(cx, |view, cx| {
                            view.feed_stopped(Reading::Failed(error.to_string()), cx)
                        });
                        return;
                    }
                    Err(_) => return,
                };
                let mut resubscribe = false;
                while let Some((generation, step)) = subscription.next_with_generation().await {
                    match view.update(cx, |view, cx| {
                        if matches!(&step, Ok(Step::Snapshot { .. } | Step::Event { .. }))
                            && generation != view.connection_generation(cx)
                        {
                            return Followed::Continue;
                        }
                        view.step_at(step, generation, cx)
                    }) {
                        Ok(Followed::Continue) => {}
                        Ok(Followed::Resubscribe) => {
                            resubscribe = true;
                            break;
                        }
                        Ok(Followed::Stop) | Err(_) => return,
                    }
                }
                if !resubscribe {
                    let _ = view.update(cx, |view, cx| {
                        view.feed_stopped(Reading::Failed(FEED_CLOSED.to_owned()), cx)
                    });
                    return;
                }
            }
        })
    }

    pub fn seed_cached(
        &mut self,
        snapshot: minicode_connection::minicode_protocol::sessions::HostSession,
        cx: &mut Context<Self>,
    ) {
        self.live = LiveSession::seeded(snapshot);
        self.reading = Reading::Loaded;
        self.connection_hold.verified_generation = None;
        self.connection_changed(cx);
        self.adopt_live(None, cx);
    }

    #[cfg(test)]
    pub fn seed(
        &mut self,
        snapshot: minicode_connection::minicode_protocol::sessions::HostSession,
        cx: &mut Context<Self>,
    ) {
        let writable = !snapshot.archived && !snapshot.session.worktree_removed;
        self.live = LiveSession::seeded(snapshot);
        self.reading = Reading::Loaded;
        self.adopt_live(None, cx);
        self.composer.update(cx, |composer, cx| {
            composer.session_loaded(writable, None, cx)
        });
    }

    fn adopt_live(&mut self, generation: Option<u64>, cx: &mut Context<Self>) {
        self.append_preparation_pending = false;
        #[cfg(all(test, target_os = "macos"))]
        let mut timings = PreparationTimings::default();
        #[cfg(test)]
        gpui::frame_stats::count("session preparations");
        self.builtin_runs = self
            .live
            .value()
            .map(minicode_app_client::rules::builtin_runs::builtin_runs_of)
            .unwrap_or_default();
        #[cfg(all(test, target_os = "macos"))]
        timings.record("prepare builtin us");
        if !self.admit_worktree(cx) {
            return;
        }
        let writable = self
            .live
            .value()
            .map(|host| !host.archived && !host.session.worktree_removed);
        if let Some(host) = self.live.value() {
            self.empty_project.sync(&host.session.cwd, cx);
            self.composer.update(cx, |composer, cx| {
                composer.follow_session(host, cx);
                composer.follow_backend_queue(host, cx);
                if self.preparing_workspace.is_some() {
                    composer.set_loading(true, cx);
                }
            });
            self.review.update(cx, |review, cx| review.sync(host, cx));
        }
        if let (Some(generation), Some(writable)) = (generation, writable) {
            self.session_answered(generation, writable, cx);
        }
        #[cfg(all(test, target_os = "macos"))]
        timings.record("prepare controls us");
        self.sync_delivery(cx);
        #[cfg(all(test, target_os = "macos"))]
        timings.record("prepare transcript us");
        self.sync_prompts();
        #[cfg(all(test, target_os = "macos"))]
        timings.record("prepare prompts us");
        self.refresh_agents(cx);
        self.refind(cx);
        #[cfg(all(test, target_os = "macos"))]
        timings.record("prepare agents anchor find us");
        self.load_images(cx);
        self.load_links(cx);
        #[cfg(all(test, target_os = "macos"))]
        timings.record("prepare media discovery us");
        self.tick_statuses(cx);
        self.wake_for_limit(cx);
        self.read_permissions_for_a_start_timeout(cx);
        #[cfg(all(test, target_os = "macos"))]
        timings.record("prepare timers us");
    }

    fn prepare_append(&mut self, cx: &mut Context<Self>) {
        if self.append_preparation_pending {
            return;
        }
        self.append_preparation_pending = true;
        let view = cx.weak_entity();
        cx.defer(move |cx| {
            let _ = view.update(cx, |view, cx| {
                if view.append_preparation_pending {
                    view.adopt_live(None, cx);
                }
            });
        });
    }

    #[cfg(test)]
    pub(super) fn step(
        &mut self,
        step: Result<Step<SessionTopic>, CommandError>,
        cx: &mut Context<Self>,
    ) -> Followed {
        self.step_at(step, self.connection_generation(cx), cx)
    }

    fn step_at(
        &mut self,
        step: Result<Step<SessionTopic>, CommandError>,
        generation: Option<u64>,
        cx: &mut Context<Self>,
    ) -> Followed {
        let followed = match step {
            Ok(Step::Snapshot { data, .. } | Step::Event { data, .. }) => {
                let append_only = match &data {
                    SessionSync::Delta {
                        value,
                        block_ids: None,
                        blocks,
                        appends,
                        ..
                    } if blocks.is_empty()
                        && !appends.is_empty()
                        && generation == self.connection_hold.verified_generation
                        && self.delivery.can_defer_preparation() =>
                    {
                        self.live.value().is_some_and(|known| {
                            known.status == value.status
                                && known.run_id == value.run_id
                                && known.session.busy == value.session.busy
                                && known.session.pending_question == value.session.pending_question
                        })
                    }
                    _ => false,
                };
                #[cfg(all(test, target_os = "macos"))]
                let mut protocol = PreparationTimings::default();
                match self.live.apply(data) {
                    Synced::Applied => {
                        #[cfg(all(test, target_os = "macos"))]
                        protocol.record("prepare protocol us");
                        if minicode_launch::marks::mark_once(
                            minicode_launch::marks::SESSION_SNAPSHOT,
                        ) {
                            cx.defer(mark_first_session_frame);
                        }
                        self.reading = Reading::Loaded;
                        if append_only {
                            self.prepare_append(cx);
                        } else {
                            self.adopt_live(generation, cx);
                        }
                        Followed::Continue
                    }
                    Synced::Resubscribe => Followed::Resubscribe,
                }
            }
            Ok(Step::End { reason, .. }) => {
                self.reading = match reason {
                    EndReason::NotFound => Reading::Gone,
                    reason => Reading::Failed(end_reason(reason)),
                };
                Followed::Stop
            }
            Ok(Step::Bytes { .. } | Step::Replay { .. }) => {
                self.reading = Reading::Failed(TERMINAL_BYTES.to_owned());
                Followed::Stop
            }
            Err(CommandError::Server(error)) if error.reason.as_deref() == Some(NOT_FOUND) => {
                self.reading = Reading::Gone;
                Followed::Stop
            }
            Err(error) => {
                self.reading = Reading::Failed(error.to_string());
                Followed::Stop
            }
        };
        if matches!(followed, Followed::Stop) {
            self.connection_hold = ConnectionHold::default();
            self.composer
                .update(cx, |composer, cx| composer.session_failed(cx));
        }
        cx.notify();
        followed
    }
}

fn mark_first_session_frame(cx: &mut App) {
    for window in cx.windows() {
        let _ = window.update(cx, |_, window, _| {
            window.on_next_frame(|_, _| {
                minicode_launch::marks::mark_once(minicode_launch::marks::SESSION_FIRST_FRAME);
            })
        });
    }
}
