use super::*;

impl SessionStore {
    pub fn summaries(
        conn: &Connection,
        app: AppId,
        project_id: &str,
        listed_only: bool,
    ) -> Result<Vec<HostSessionSummary>, SessionError> {
        read_summaries(
            conn,
            "SELECT id, body, needs_input, turn_run_id, turn_state, turn_error, is_draft, attention, \
             json_extract(body, '$.runningSubagents') \
             FROM sessions \
             WHERE app = ?3 AND project_id = ?1 AND inbox_ask = 0 \
             AND (?2 = 0 OR has_user_message = 1) \
             ORDER BY updated_at DESC, id",
            params![project_id, listed_only, app.as_str()],
        )
    }

    pub(crate) fn auto_archive_candidates(
        conn: &Connection,
        app: AppId,
        before: i64,
        children_only: bool,
    ) -> Result<Vec<(String, Option<String>)>, SessionError> {
        let mut statement = conn.prepare_cached(
            "SELECT id, json_extract(body, '$.session.parentSessionId') FROM sessions \
             WHERE app = ?1 AND updated_at < ?2 AND has_user_message = 1 AND inbox_ask = 0 \
             AND archived = 0 AND json_valid(body) \
             AND COALESCE(json_extract(body, '$.unarchivedAt'), 0) < ?2 \
             AND (?3 = 0 OR json_extract(body, '$.session.parentSessionId') IS NOT NULL) \
             ORDER BY updated_at",
        )?;
        let rows = statement.query_map(params![app.as_str(), before, children_only], |row| {
            Ok((row.get(0)?, row.get(1)?))
        })?;
        Ok(rows.collect::<Result<_, _>>()?)
    }

    pub fn filtered(
        conn: &Connection,
        app: AppId,
        project_id: &str,
        filter: &AttributeFilter,
    ) -> Result<Vec<HostSessionSummary>, SessionError> {
        let (kind, value) = attributes::bound(&filter.value);
        read_summaries(
            conn,
            "SELECT id, body, needs_input, turn_run_id, turn_state, turn_error, is_draft, attention, \
             json_extract(body, '$.runningSubagents') \
             FROM sessions \
             WHERE app = ?2 AND project_id = ?1 AND inbox_ask = 0 AND id IN \
             (SELECT session_id FROM session_attributes \
             WHERE namespace = ?3 AND key = ?4 AND kind = ?5 AND value = ?6) \
             ORDER BY updated_at DESC, id",
            params![
                project_id,
                app.as_str(),
                filter.namespace,
                filter.key,
                kind,
                value
            ],
        )
    }

    pub fn summaries_any_app(
        conn: &Connection,
        project_id: &str,
    ) -> Result<Vec<HostSessionSummary>, SessionError> {
        read_summaries(
            conn,
            "SELECT id, body, needs_input, turn_run_id, turn_state, turn_error, is_draft, attention, \
             json_extract(body, '$.runningSubagents') \
             FROM sessions WHERE project_id = ?1 AND inbox_ask = 0 ORDER BY updated_at DESC, id",
            [project_id],
        )
    }

    pub fn listed_summary(
        conn: &Connection,
        app: AppId,
        project_id: &str,
        id: &str,
        filter: Option<&AttributeFilter>,
    ) -> Result<Option<HostSessionSummary>, SessionError> {
        if let Some(filter) = filter
            && !attributes::matches(conn, id, filter)?
        {
            return Ok(None);
        }
        let summaries = read_summaries(
            conn,
            "SELECT id, body, needs_input, turn_run_id, turn_state, turn_error, is_draft, attention, \
             json_extract(body, '$.runningSubagents') \
             FROM sessions WHERE id = ?1 AND project_id = ?2 AND app = ?3 AND inbox_ask = 0",
            params![id, project_id, app.as_str()],
        )?;
        Ok(summaries.into_iter().next())
    }

    pub fn summary(
        conn: &Connection,
        id: &str,
    ) -> Result<Option<HostSessionSummary>, SessionError> {
        let summaries = read_summaries(
            conn,
            "SELECT id, body, needs_input, turn_run_id, turn_state, turn_error, is_draft, attention, \
             json_extract(body, '$.runningSubagents') \
             FROM sessions WHERE id = ?1",
            [id],
        )?;
        Ok(summaries.into_iter().next())
    }

    pub fn linked(
        conn: &Connection,
        app: AppId,
        item: Option<&LinkedWorkItem>,
    ) -> Result<Vec<HostSessionSummary>, SessionError> {
        let kind = item.map(|item| match item.kind {
            WorkItemKind::Issue => "issue",
            WorkItemKind::Pr => "pr",
            WorkItemKind::Unknown => "unknown",
        });
        read_summaries(
            conn,
            "SELECT id, body, needs_input, turn_run_id, turn_state, turn_error, is_draft, attention, \
             json_extract(body, '$.runningSubagents') \
             FROM sessions \
             WHERE app = ?4 AND inbox_ask = 0 AND linked_work_item IS NOT NULL AND (?1 IS NULL OR \
             (json_extract(linked_work_item, '$.kind') = ?1 \
              AND json_extract(linked_work_item, '$.repo') = ?2 \
              AND json_extract(linked_work_item, '$.number') = ?3)) \
             ORDER BY updated_at DESC, id",
            params![
                kind,
                item.map(|item| item.repo.as_str()),
                item.map(|item| item.number as i64),
                app.as_str()
            ],
        )
    }
}

fn read_summaries(
    conn: &Connection,
    sql: &str,
    params: impl rusqlite::Params,
) -> Result<Vec<HostSessionSummary>, SessionError> {
    let mut stmt = conn.prepare_cached(sql)?;
    let rows = stmt.query_map(params, |row| {
        Ok((
            row.get::<_, String>(0)?,
            row.get::<_, String>(1)?,
            row.get::<_, bool>(2)?,
            row.get::<_, Option<String>>(3)?,
            row.get::<_, Option<String>>(4)?,
            row.get::<_, Option<String>>(5)?,
            row.get::<_, bool>(6)?,
            row.get::<_, Option<String>>(7)?,
            row.get::<_, Option<u32>>(8)?,
        ))
    })?;
    let mut summaries = Vec::new();
    for row in rows {
        let (
            id,
            body,
            needs_input,
            turn_run_id,
            turn_state_name,
            turn_error,
            draft,
            attention,
            running_subagents,
        ) = row?;
        let SummaryBody {
            mut value,
            maintenance,
            last_user_change,
            turn_record,
        } = decode(&body, || format!("session {id}"))?;
        let attention = attention
            .map(|json| decode(&json, || format!("the attention of session {id}")))
            .transpose()?;
        let latest_turn = match (turn_run_id, turn_state_name) {
            (Some(run_id), Some(state)) => {
                let record = turn_record.filter(|record| record.run_id == run_id);
                Some(LatestTurn {
                    state: turn_state(state),
                    error: turn_error,
                    provenance: record.as_ref().and_then(|record| record.provenance.clone()),
                    stopped_by: record.as_ref().and_then(|record| record.stopped_by.clone()),
                    started_at: record.as_ref().and_then(|record| record.started_at),
                    ended_at: record.as_ref().and_then(|record| record.ended_at),
                    last_user_input_at: record
                        .as_ref()
                        .and_then(|record| record.last_user_input_at),
                    run_id,
                    ..LatestTurn::default()
                })
            }
            _ => None,
        };
        if maintenance {
            value.status = SessionStatus::Idle;
            value.run_id = latest_turn.as_ref().map(|turn| turn.run_id.clone());
        }
        summaries.push(summary(
            value,
            needs_input,
            attention,
            draft,
            latest_turn,
            running_subagents,
            last_user_change,
        ));
    }
    Ok(summaries)
}

pub(super) fn summary(
    value: HostSession,
    needs_input: bool,
    attention: Option<SessionAttention>,
    draft: bool,
    latest_turn: Option<LatestTurn>,
    running_subagents: Option<u32>,
    last_user_change: Option<LastUserChange>,
) -> HostSessionSummary {
    let session = value.session;
    let background_tasks = (!session.background_tasks.is_empty())
        .then(|| u32::try_from(session.background_tasks.len()).unwrap_or(u32::MAX));
    let background_agents = background_tasks
        .map(|tasks| session.background_agents.min(tasks))
        .filter(|agents| *agents > 0);
    let sending = session
        .sending
        .iter()
        .any(|message| message.refused.is_none());
    HostSessionSummary {
        id: session.id,
        project_id: value.project_id,
        revision: value.revision,
        run_id: value.run_id,
        status: value.status,
        created_at: value.created_at,
        updated_at: value.updated_at,
        archived: value.archived,
        archived_at: value.archived_at,
        archived_by: value.archived_by,
        title: session.title,
        harness: session.harness,
        cwd: session.cwd,
        model: session.model,
        model_settings: session.model_settings,
        runtime_mode: session.runtime_mode,
        provider_session_id: session.provider_session_id,
        linked_work_item: session.linked_work_item,
        needs_input,
        attention,
        draft,
        context: session.context,
        latest_turn,
        seen_at: value.seen_at,
        branch: session.branch,
        automation_id: session.automation_id,
        agent_mode: value.agent_mode,
        parent_session_id: session.parent_session_id,
        attributes: value.attributes,
        background_tasks,
        background_agents,
        running_subagents,
        sending,
        last_user_change,
    }
}
