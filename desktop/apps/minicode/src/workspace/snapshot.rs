use minicode_app_client::rules::workspace_tabs::{
    DockSide, ProjectReturnMemory, ProjectTerminalDock, SnapshotDefaults, StubBackend, TabSession,
    WorkspaceSessionStub, WorkspaceSnapshot, collect_workspace_snapshot, parse_workspace_snapshot,
};
use minicode_connection::minicode_protocol::HarnessId;
use minicode_connection::minicode_protocol::sessions::HostSessionSummary;
use serde_json::Value;
use std::collections::HashMap;

use crate::device::{DeviceSettings, WriteFailure};
use crate::workspace::decks::Decks;
use crate::workspace::tabs::SavedTab;

pub const KEY: &str = "workspace-snapshot";

pub fn tab_session(row: &HostSessionSummary) -> TabSession {
    TabSession {
        id: row.id.clone(),
        cwd: row.cwd.clone(),
        worktree_cwd: None,
    }
}

pub fn tab_sessions(rows: &[&HostSessionSummary]) -> Vec<TabSession> {
    let by_id: HashMap<&str, &HostSessionSummary> =
        rows.iter().map(|row| (row.id.as_str(), *row)).collect();
    rows.iter()
        .map(|row| TabSession {
            cwd: attached_root(row, &by_id).cwd.clone(),
            ..tab_session(row)
        })
        .collect()
}

fn attached_root<'a>(
    row: &'a HostSessionSummary,
    rows: &HashMap<&str, &'a HostSessionSummary>,
) -> &'a HostSessionSummary {
    let scope = crate::scope::Scope::of(&row.id);
    let mut root = row;
    for _ in 0..rows.len() {
        match root
            .parent_session_id
            .as_deref()
            .and_then(|parent| rows.get(scope.id(parent).as_str()))
        {
            Some(parent) => root = parent,
            None => break,
        }
    }
    root
}

pub fn stub(row: &HostSessionSummary) -> WorkspaceSessionStub {
    WorkspaceSessionStub {
        id: row.id.clone(),
        pending_model_choice: false,
        backend: Some(StubBackend {
            session_id: row.id.clone(),
            project_id: Some(row.project_id.clone()),
            run_id: row.run_id.clone(),
        }),
        cwd: row.cwd.clone(),
        harness: row.harness,
        model: row.model.clone(),
        model_settings: row.model_settings.clone(),
        runtime_mode: row.runtime_mode,
        title: row.title.clone(),
        inbox_ask: None,
        provider_session_id: row.provider_session_id.clone(),
        branch: row.branch.clone(),
        worktree_cwd: None,
        worktree_removed: false,
    }
}

pub struct Docks<'a> {
    pub terminals: &'a [ProjectTerminalDock],
    pub last_side: Option<DockSide>,
}

pub fn collect(
    decks: &Decks,
    docks: Docks,
    rows: &[WorkspaceSessionStub],
    project_cwd: &str,
    memory: &ProjectReturnMemory,
) -> Option<Value> {
    let active = decks.active_id()?.to_owned();
    let shown = decks.shown_sessions();
    let sessions = rows
        .iter()
        .filter(|row| shown.contains(row.id.as_str()))
        .cloned()
        .collect();
    let live = WorkspaceSnapshot {
        tabs: decks.tabs().to_vec(),
        sessions,
        active_tab_id: active,
        project_cwd: project_cwd.to_owned(),
        project_terminals: docks.terminals.to_vec(),
        project_return_targets: Vec::new(),
        last_dock_side: docks.last_side,
    };
    Some(collect_workspace_snapshot(live, memory, |_| true))
}

pub fn save(
    decks: &Decks,
    docks: Docks,
    rows: &[WorkspaceSessionStub],
    project_cwd: &str,
    memory: &ProjectReturnMemory,
    settings: &mut DeviceSettings,
) -> Result<(), WriteFailure> {
    let Some(value) = collect(decks, docks, rows, project_cwd, memory) else {
        return settings.set(KEY, "null");
    };
    settings.set(KEY, &value.to_string())
}

pub fn parse(text: &str) -> Option<WorkspaceSnapshot> {
    let raw = serde_json::from_str::<Value>(text).ok()?;
    let harness = || HarnessId::new("claude");
    let model = |_: &HarnessId, saved: Option<&str>| saved.unwrap_or_default().to_owned();
    parse_workspace_snapshot(
        &raw,
        &SnapshotDefaults {
            harness: &harness,
            model: &model,
        },
    )
}

pub fn saved_stubs(settings: &DeviceSettings) -> Vec<WorkspaceSessionStub> {
    settings
        .get(KEY)
        .and_then(parse)
        .map(|saved| saved.sessions)
        .unwrap_or_default()
}

pub fn restore(settings: &DeviceSettings) -> Option<Decks> {
    let snapshot = parse(settings.get(KEY)?)?;
    Some(Decks::restored(snapshot.tabs, Some(snapshot.active_tab_id)))
}

pub fn saved_tabs(settings: &DeviceSettings) -> HashMap<String, SavedTab> {
    settings
        .get(KEY)
        .and_then(parse)
        .map(|snapshot| {
            snapshot
                .sessions
                .into_iter()
                .map(|stub| {
                    let saved = SavedTab {
                        title: stub.title,
                        harness: stub.harness,
                        cwd: stub.cwd,
                    };
                    (stub.id, saved)
                })
                .collect()
        })
        .unwrap_or_default()
}

pub fn restored_stub(settings: &DeviceSettings, id: &str) -> Option<WorkspaceSessionStub> {
    parse(settings.get(KEY)?)?
        .sessions
        .into_iter()
        .find(|stub| stub.id == id && stub.backend.is_some())
}

pub fn restore_docks(settings: &DeviceSettings) -> (Vec<ProjectTerminalDock>, Option<DockSide>) {
    settings
        .get(KEY)
        .and_then(parse)
        .map(|snapshot| (snapshot.project_terminals, snapshot.last_dock_side))
        .unwrap_or_default()
}

pub fn restore_project_return(settings: &DeviceSettings) -> ProjectReturnMemory {
    settings
        .get(KEY)
        .and_then(parse)
        .map(|snapshot| {
            snapshot
                .project_return_targets
                .into_iter()
                .filter_map(|target| Some((target.project_path, target.tab_id?)))
                .collect()
        })
        .unwrap_or_default()
}
