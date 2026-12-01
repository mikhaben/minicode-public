use super::*;

impl<'t> AgentStore<'t> {
    pub(crate) fn claim(
        &mut self,
        watcher: &str,
        ids: &[String],
    ) -> Result<Vec<ClaimedReport>, rusqlite::Error> {
        let mut claimed = Vec::new();
        for id in ids {
            let taken = self
                .conn
                .prepare_cached(concat!(
                    "UPDATE agent_batches SET state = 'claimed', updated_at = ",
                    now_ms!(),
                    " WHERE delivery_id = ?1 \
                     AND watcher_id = ?2 AND state = 'pending'"
                ))?
                .execute(params![id, watcher])?;
            if taken > 0 {
                claimed.push(id.clone());
            }
        }
        let all = self.batches(&[BatchState::Claimed])?;
        Ok(all
            .into_iter()
            .filter(|batch| claimed.contains(&batch.delivery_id))
            .map(|batch| ClaimedReport {
                delivery_id: batch.delivery_id,
                messages: batch.messages,
            })
            .collect())
    }

    pub(crate) fn unclaim(&mut self, ids: &[String]) -> Result<bool, rusqlite::Error> {
        let mut changed = false;
        for id in ids {
            changed |= self
                .conn
                .prepare_cached(concat!(
                    "UPDATE agent_batches SET state = 'pending', updated_at = ",
                    now_ms!(),
                    " WHERE delivery_id = ?1 \
                     AND state = 'claimed'"
                ))?
                .execute([id])?
                > 0;
        }
        changed |= self.reevaluate()?;
        Ok(changed)
    }

    pub(crate) fn returned(&mut self, ids: &[String]) -> Result<bool, rusqlite::Error> {
        let mut changed = false;
        for id in ids {
            changed |= self
                .conn
                .prepare_cached(concat!(
                    "UPDATE agent_batches SET state = 'pending', updated_at = ",
                    now_ms!(),
                    " WHERE delivery_id = ?1 AND policy = 'passive' \
                     AND state IN ('claimed', 'accepted')"
                ))?
                .execute([id])?
                > 0;
        }
        changed |= self.reevaluate()?;
        Ok(changed)
    }

    pub(crate) fn set_state(
        &mut self,
        ids: &[String],
        state: BatchState,
    ) -> Result<bool, rusqlite::Error> {
        let mut changed = false;
        for id in ids {
            changed |= self
                .conn
                .prepare_cached(concat!(
                    "UPDATE agent_batches SET state = ?2, updated_at = ",
                    now_ms!(),
                    " WHERE delivery_id = ?1"
                ))?
                .execute(params![id, state.as_str()])?
                > 0;
        }
        changed |= self.reevaluate()?;
        Ok(changed)
    }

    pub(crate) fn deliverable(
        &self,
        watcher: &str,
        retiring: &dyn Fn(&str) -> bool,
    ) -> Result<Vec<PendingReport>, rusqlite::Error> {
        let mut found = Vec::new();
        for batch in self.batches(&[BatchState::Pending])? {
            if batch.watcher_id == watcher
                && (batch.route == Route::Deleted || !retiring(&batch.target_id))
                && self.routes(&batch)?
            {
                found.push(PendingReport {
                    passive: batch.passive,
                    delivery_id: batch.delivery_id,
                });
            }
        }
        Ok(found)
    }

    pub(crate) fn pending_watchers(&self) -> Result<Vec<String>, rusqlite::Error> {
        let mut watchers: Vec<String> = Vec::new();
        for batch in self.batches(&[BatchState::Pending])? {
            if !watchers.contains(&batch.watcher_id) {
                watchers.push(batch.watcher_id);
            }
        }
        Ok(watchers)
    }

    pub(crate) fn refresh_attention(
        &mut self,
        target: &HostSession,
        live: Option<(&str, &PendingInteraction)>,
    ) -> Result<bool, rusqlite::Error> {
        let id = target.session.id.as_str();
        let active = live.map(|(key, _)| format!("{id}:attention:{key}"));
        let mut changed = self
            .conn
            .prepare_cached(
                "DELETE FROM agent_batches WHERE target_id = ?1 AND kind = 'attention' \
                 AND state = 'pending' AND (?2 IS NULL OR delivery_id <> ?2 || ':' || watcher_id)",
            )?
            .execute(params![id, active])?
            > 0;
        if let Some((key, pending)) = live {
            let attention = attention_message(target, key, pending);
            changed |= self.enqueue_attention(id, &attention)?;
        } else {
            changed |= self.reevaluate()?;
        }
        Ok(changed)
    }

    pub(crate) fn reevaluate(&mut self) -> Result<bool, rusqlite::Error> {
        let mut any = false;
        loop {
            let mut changed = false;
            for batch in self.batches(&[BatchState::Held, BatchState::Pending])? {
                if batch.kind != BatchKind::Outcome {
                    continue;
                }
                let state = if batch.passive || batch.interim() {
                    BatchState::Pending
                } else if batch.wake {
                    BatchState::Held
                } else if self.subtree_settled(&batch.target_id)? {
                    BatchState::Pending
                } else {
                    BatchState::Held
                };
                if state != batch.state {
                    self.conn
                        .prepare_cached(concat!(
                            "UPDATE agent_batches SET state = ?2, updated_at = ",
                            now_ms!(),
                            " WHERE delivery_id = ?1"
                        ))?
                        .execute(params![batch.delivery_id, state.as_str()])?;
                    changed = true;
                }
            }
            if !changed {
                return Ok(any);
            }
            any = true;
        }
    }

    pub(crate) fn set_watch(
        &mut self,
        watcher: &str,
        target: &str,
        creation: bool,
    ) -> Result<bool, rusqlite::Error> {
        let turn = self.latest_turn(target)?;
        let finished = turn.as_ref().filter(|turn| is_terminal(turn.state));
        let historical = match finished {
            Some(_) => self.subtree_settled(target)?,
            None => false,
        };
        let revision = SessionStore::revision(self.conn, target)
            .map_err(engine_failed)?
            .ok_or(rusqlite::Error::QueryReturnedNoRows)?;
        let skip = finished
            .filter(|_| historical)
            .map(|turn| turn.anchor.clone());
        let mut changed = self
            .conn
            .prepare_cached(
                "INSERT INTO agent_watches (watcher_id, session_id, creation, revision, \
                 skip_anchor) VALUES (?1, ?2, ?3, ?4, ?5) ON CONFLICT (watcher_id, session_id) \
                 DO UPDATE SET creation = MAX(creation, excluded.creation)",
            )?
            .execute(params![watcher, target, creation, revision as i64, skip])?
            > 0;
        if let Some(turn) = finished.filter(|_| !historical) {
            let saved = SessionStore::find(self.conn, target)
                .map_err(engine_failed)?
                .ok_or(rusqlite::Error::QueryReturnedNoRows)?;
            let outcome = outcome_message(&saved, &turn.anchor, turn.state);
            changed |= self.enqueue_outcome(target, &outcome, &turn.anchor, false)?;
        }
        changed |= self.reevaluate()?;
        Ok(changed)
    }

    pub(crate) fn unwatch(&mut self, watcher: &str, target: &str) -> Result<bool, rusqlite::Error> {
        let mut changed = self
            .conn
            .prepare_cached("DELETE FROM agent_watches WHERE watcher_id = ?1 AND session_id = ?2")?
            .execute(params![watcher, target])?
            > 0;
        changed |= self
            .conn
            .prepare_cached(
                "DELETE FROM agent_batches WHERE watcher_id = ?1 AND target_id = ?2 \
                 AND state IN ('held', 'pending', 'claimed')",
            )?
            .execute(params![watcher, target])?
            > 0;
        changed |= self.reevaluate()?;
        Ok(changed)
    }

    pub(crate) fn reconcile_boot(&mut self) -> Result<(), rusqlite::Error> {
        for batch in self.batches(&[BatchState::Claimed])? {
            let delivered =
                SessionStore::delivers_report(self.conn, &batch.watcher_id, &batch.delivery_id)
                    .map_err(engine_failed)?;
            let state = if delivered {
                BatchState::Accepted
            } else {
                BatchState::Pending
            };
            self.conn
                .prepare_cached(concat!(
                    "UPDATE agent_batches SET state = ?2, updated_at = ",
                    now_ms!(),
                    " WHERE delivery_id = ?1"
                ))?
                .execute(params![batch.delivery_id, state.as_str()])?;
        }
        self.conn.execute(
            "DELETE FROM agent_batches WHERE kind = 'attention' AND state IN ('pending', 'held')",
            [],
        )?;
        self.reevaluate()?;
        Ok(())
    }
}
