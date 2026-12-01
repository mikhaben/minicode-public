use super::*;

impl SessionStore {
    pub(super) fn write_session(
        tx: &Transaction<'_>,
        value: &HostSession,
        previous: Option<&HostSession>,
        changed: &ChangedBlocks,
        turn: Option<&Turn>,
        objectives: Objectives<'_>,
    ) -> Result<Saved, SessionError> {
        let id = value.session.id.as_str();
        let blocks = &value.session.blocks;
        let delivered = match objectives {
            Objectives::Set(delivered) => delivered.map(str::to_owned),
            Objectives::Kept => tx.prepare_cached(
                "SELECT json_extract(body, '$.objectivesDelivered') FROM sessions WHERE id = ?1 AND harness = ?2 AND json_extract(body, '$.session.providerSessionId') IS ?3"
            )?.query_row(params![id, value.session.harness.as_str(), value.session.provider_session_id], |row| row.get::<_, Option<String>>(0)).optional()?.flatten(),
        };
        let reordered = previous.is_none_or(|previous| !same_ids(&previous.session.blocks, blocks));
        let order_revision: Option<i64> = tx
            .prepare_cached(
                "INSERT INTO sessions (id, project_id, status, revision, run_id, created_at, \
             updated_at, title, harness, archived, has_user_message, needs_input, \
             turn_block_id, turn_run_id, turn_state, body, linked_work_item, \
             turn_error, is_draft, inbox_ask, order_revision, attention, app) \
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16, ?17, \
             ?18, ?19, ?20, ?21, ?22, ?23) \
             ON CONFLICT (id) DO UPDATE SET project_id = excluded.project_id, \
             status = excluded.status, revision = excluded.revision, run_id = excluded.run_id, \
             created_at = excluded.created_at, updated_at = excluded.updated_at, \
             title = excluded.title, harness = excluded.harness, archived = excluded.archived, \
             has_user_message = excluded.has_user_message, \
             needs_input = excluded.needs_input, attention = excluded.attention, \
             turn_block_id = CASE WHEN excluded.run_id IS NULL THEN NULL \
             ELSE coalesce(excluded.turn_block_id, sessions.turn_block_id) END, \
             turn_run_id = CASE WHEN excluded.run_id IS NULL THEN NULL \
             ELSE coalesce(excluded.turn_run_id, sessions.turn_run_id) END, \
             turn_state = CASE WHEN excluded.run_id IS NULL THEN NULL \
             ELSE coalesce(excluded.turn_state, sessions.turn_state) END, \
             body = CASE WHEN excluded.status = 'running' AND excluded.run_id = sessions.run_id \
             THEN CASE WHEN CASE WHEN json_valid(sessions.body) \
             THEN json_extract(sessions.body, '$.userStopRunId') END = excluded.run_id \
             THEN json_set(excluded.body, '$.userStopRunId', excluded.run_id) \
             ELSE excluded.body END ELSE excluded.body END, \
             linked_work_item = excluded.linked_work_item, \
             turn_error = CASE WHEN excluded.run_id IS NULL THEN NULL \
             WHEN excluded.turn_state IS NULL THEN sessions.turn_error \
             ELSE excluded.turn_error END, \
             is_draft = excluded.is_draft, inbox_ask = excluded.inbox_ask, \
             order_revision = coalesce(excluded.order_revision, sessions.order_revision) \
             RETURNING order_revision",
            )?
            .query_row(
                params![
                    id,
                    value.project_id,
                    status_name(value.status),
                    int(value.revision),
                    value.run_id,
                    value.created_at,
                    value.updated_at,
                    value.session.title,
                    value.session.harness.as_str(),
                    value.archived,
                    blocks.iter().any(|block| matches!(**block, Block::User(_)))
                        || !value.session.sending.is_empty(),
                    session_needs_input(&value.session),
                    turn.as_ref().map(|turn| turn.block_id.as_str()),
                    turn.as_ref().map(|turn| turn.run_id.as_str()),
                    turn.as_ref().map(|turn| turn_state_name(turn.state)),
                    encode(
                        &StoredSessionBody {
                            value: &without_blocks(value),
                            objectives_delivered: delivered,
                            unarchived_at: Self::unarchived_at(tx, id)?,
                            auto_archive_kept: Self::auto_archive_kept(tx, id)?,
                            queued_deliveries: Self::queued_deliveries(tx, id)?
                                .into_iter()
                                .filter(|delivery| value
                                    .session
                                    .queued_messages
                                    .iter()
                                    .any(|message| message.id == delivery.queue_id))
                                .collect(),
                            pending_edit: Self::stored_pending_edit(tx, id)?,
                            idle_compaction: crate::core::idle_compaction::read_episode(tx, id)?,
                            stop_hold: crate::core::stop_all::read_hold(tx, id)?,
                            maintenance: idle_compaction::maintenance(value),
                            running_subagents: Some(running_subagents(
                                &value.session,
                                value.status == SessionStatus::Running,
                            ))
                            .filter(|count| *count > 0),
                            last_user_change: Self::kept_user_change(tx, id, turn)?,
                            turn_record: Self::turn_record(tx, id, blocks, turn)?,
                        },
                        || format!("session {id}")
                    )?,
                    value
                        .session
                        .linked_work_item
                        .as_ref()
                        .map(|item| encode(item, || format!(
                            "the linked work item of session {id}"
                        )))
                        .transpose()?,
                    turn.as_ref().and_then(|turn| turn.error.as_deref()),
                    blocks
                        .iter()
                        .any(|block| matches!(&**block, Block::User(user) if user.draft)),
                    value.session.inbox_ask.is_some(),
                    reordered.then(|| int(value.revision)),
                    session_attention(&value.session)
                        .map(|attention| encode(&attention, || format!(
                            "the attention of session {id}"
                        )))
                        .transpose()?,
                    value.app.as_str(),
                ],
                |row| row.get::<_, Option<i64>>(0),
            )?;
        if previous.is_none_or(|previous| previous.attributes != value.attributes) {
            attributes::mirror(tx, id, &value.attributes)?;
        }
        let mut saved = Saved {
            revision: value.revision,
            written: Vec::new(),
            order_revision: order_revision.map(|order| order as u64),
        };
        let mut write = |ord: usize, block: &Block| {
            saved.written.push(block.id().to_owned());
            write_block(tx, id, ord, value.revision, block)
        };

        let Some(previous) = previous else {
            tx.prepare_cached("DELETE FROM session_blocks WHERE session_id = ?1")?
                .execute([id])?;
            for (ord, block) in blocks.iter().enumerate() {
                write(ord, block)?;
            }
            return Ok(saved);
        };

        if !reordered {
            let named: HashSet<&str> = changed.ids.iter().map(String::as_str).collect();
            for (ord, block) in blocks.iter().enumerate() {
                if named.contains(block.id()) {
                    write(ord, block)?;
                }
            }
            return Ok(saved);
        }

        let positions: HashMap<&str, usize> = blocks
            .iter()
            .enumerate()
            .map(|(ord, block)| (block.id(), ord))
            .collect();
        for block in &previous.session.blocks {
            if !positions.contains_key(block.id()) {
                tx.prepare_cached(
                    "DELETE FROM session_blocks WHERE session_id = ?1 AND block_id = ?2",
                )?
                .execute([id, block.id()])?;
            }
        }
        let named: HashSet<&str> = changed.ids.iter().map(String::as_str).collect();
        let before: HashMap<&str, usize> = previous
            .session
            .blocks
            .iter()
            .enumerate()
            .map(|(ord, block)| (block.id(), ord))
            .collect();
        for (ord, block) in blocks.iter().enumerate() {
            if named.contains(block.id()) {
                continue;
            }
            match before.get(block.id()) {
                Some(&was) if was == ord => {}
                Some(_) => {
                    tx.prepare_cached(
                        "UPDATE session_blocks SET ord = ?3 \
                         WHERE session_id = ?1 AND block_id = ?2",
                    )?
                    .execute(params![id, block.id(), int(ord as u64)])?;
                }
                None => write(ord, block)?,
            }
        }
        for changed_id in &changed.ids {
            if let Some(&ord) = positions.get(changed_id.as_str()) {
                write(ord, &blocks[ord])?;
            }
        }
        Ok(saved)
    }
}

fn write_block(
    tx: &Transaction<'_>,
    session_id: &str,
    ord: usize,
    revision: u64,
    block: &Block,
) -> Result<(), SessionError> {
    let body = encode(block, || {
        format!("block {} of session {session_id}", block.id())
    })?;
    tx.prepare_cached(
        "INSERT INTO session_blocks (session_id, block_id, ord, revision, body, search_text) \
         VALUES (?1, ?2, ?3, ?4, ?5, ?6) \
         ON CONFLICT (session_id, block_id) DO UPDATE SET \
         ord = excluded.ord, revision = excluded.revision, body = excluded.body, \
         search_text = excluded.search_text",
    )?
    .execute(params![
        session_id,
        block.id(),
        int(ord as u64),
        int(revision),
        body,
        search_text(block)
    ])?;
    if matches!(block, Block::User(user) if user.accepted_at.is_some()) {
        SessionStore::delete_steer_envelope(tx, session_id, block.id())?;
    }
    Ok(())
}

fn same_ids(before: &[Arc<Block>], after: &[Arc<Block>]) -> bool {
    before.len() == after.len()
        && before
            .iter()
            .zip(after)
            .all(|(old, new)| old.id() == new.id())
}

fn without_blocks(value: &HostSession) -> HostSession {
    let mut row = value.clone();
    row.session.blocks = Vec::new();
    row
}
