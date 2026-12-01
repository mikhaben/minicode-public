use gpui::{
    App, AppContext, Context, Entity, EventEmitter, FocusHandle, Focusable, Render, Subscription,
    Task, Window, div, prelude::*, px,
};
use minicode_app_client::rules::automation_mentions::readable_text;
use minicode_app_client::rules::file_ranking::fuzzy_match;
use minicode_app_client::rules::paths::trim_slash;
use minicode_app_client::rules::workspace_tabs::FilePaneTab;
use minicode_app_client::rules::{app_search as search, file_ranking};
use minicode_connection::minicode_client::Step;
use minicode_connection::minicode_protocol::history::{
    SearchHitKind, SessionSearchParams, SessionSearchResult, SessionsSearch,
};
use minicode_connection::minicode_protocol::search::{
    SearchOptions, SearchParams, SearchProject, SearchRef, SearchState, SearchTopic,
};
use minicode_connection::minicode_protocol::sessions::{HostProject, HostSessionSummary};
use minicode_connection::minicode_protocol::workspace::{
    FilesListProjectFiles, ProjectFilesParams,
};
use minicode_ui::palette::{
    Palette, PaletteEvent as KitEvent, PaletteGroup, PaletteIcon, PaletteLook, PaletteRow,
};
use minicode_ui::theme;

use crate::machine::Machine;
use crate::scope::host_path;

mod automations;
mod candidates;
mod scope_buttons;
pub use automations::AutomationEntry;
pub use candidates::recency_bonus;
use scope_buttons::{ScopeButtons, empty_status};

#[derive(Default)]
pub struct SearchMemory(pub std::collections::HashMap<String, Vec<String>>);
impl gpui::Global for SearchMemory {}

pub fn recents_key(env: Option<&str>, cwd: &str) -> String {
    crate::scope::Scope {
        env: env.map(str::to_owned),
    }
    .id(trim_slash(cwd))
}

pub fn recent_files(key: &str, cx: &App) -> Vec<String> {
    cx.try_global::<SearchMemory>()
        .and_then(|memory| memory.0.get(key))
        .cloned()
        .unwrap_or_default()
}

pub fn remember_opened(file: &FilePaneTab, cx: &mut App) {
    let (env, cwd) = host_path(&file.cwd);
    let (_, path) = host_path(&file.path);
    if !file.path.is_empty() {
        remember_file(&recents_key(env.as_deref(), &cwd), &path, cx);
    }
}

pub fn remember_file(key: &str, path: &str, cx: &mut gpui::App) {
    let files = cx
        .default_global::<SearchMemory>()
        .0
        .entry(key.into())
        .or_default();
    files.retain(|old| old != path);
    files.insert(0, path.into());
    files.truncate(file_ranking::MAX_RECENTS);
}

const COMMAND_PREFIX: &str = ">";
const PALETTE_TOP: f32 = 0.12;
const PALETTE_WIDTH: f32 = 560.;
const PALETTE_MARGIN: f32 = 24.;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    All,
    Files,
    Commands,
    Content,
}

pub enum PalettePicked {
    Picked(Picked),
    Dismiss,
}

pub struct PaletteView {
    pub palette: Entity<Palette>,
    header: Entity<ScopeButtons>,
    model: Entity<PaletteSearch>,
    mode: Mode,
    scope: search::SearchScope,
    rows: Vec<Row>,
    query: String,
    preference_error: Option<String>,
    _events: Subscription,
    _model: Subscription,
    _automations: Option<automations::AutomationFeed>,
}

impl EventEmitter<PalettePicked> for PaletteView {}
impl Focusable for PaletteView {
    fn focus_handle(&self, cx: &App) -> FocusHandle {
        self.palette.focus_handle(cx)
    }
}

impl PaletteView {
    pub fn new(model: Entity<PaletteSearch>, mode: Mode, cx: &mut Context<Self>) -> Self {
        let scope = if matches!(mode, Mode::Files | Mode::Content) {
            search::SearchScope::Files
        } else {
            cx.try_global::<crate::settings::runtime::SettingsRuntime>()
                .and_then(|runtime| {
                    runtime
                        .store
                        .borrow()
                        .get("minicode.searchScope.v1")
                        .map(str::to_owned)
                })
                .and_then(|raw| serde_json::from_value(serde_json::Value::String(raw)).ok())
                .unwrap_or(search::SearchScope::All)
        };
        let parent = cx.weak_entity();
        let header = cx.new(|_| ScopeButtons {
            scope,
            parent,
            notices: Vec::new(),
            errors: Vec::new(),
            commands: false,
            automations: false,
            empty: None,
        });
        let mut look = PaletteLook::minicode(theme(cx), 0.85, minicode_ui::font::mono_family(cx));
        look.shadow.clear();
        let placeholder = "Search everything (type > for commands)";
        let palette = cx.new(|cx| Palette::new("minicode-palette", placeholder, look, cx));
        let events = cx.subscribe(
            &palette,
            |view: &mut Self, _, event: &KitEvent, cx| match event {
                KitEvent::Query(query) => {
                    view.query = query.clone();
                    let commands = query.trim().starts_with(COMMAND_PREFIX);
                    view.model.update(cx, |model, cx| {
                        if !commands {
                            model.query_content(query.clone(), cx);
                        } else {
                            model.query_content(String::new(), cx);
                        }
                    });
                    view.refresh(cx);
                }
                KitEvent::Pick(key) => {
                    if let Ok(index) = key.parse::<usize>()
                        && let Some(row) = view.rows.get(index)
                    {
                        cx.emit(PalettePicked::Picked(row.target.clone()));
                    }
                }
                KitEvent::Dismiss => cx.emit(PalettePicked::Dismiss),
            },
        );
        let observed = cx.observe(&model, |view, _, cx| view.refresh(cx));
        let seeded = mode == Mode::Commands;
        let mut view = Self {
            palette,
            header,
            model,
            mode: if seeded { Mode::All } else { mode },
            scope,
            rows: Vec::new(),
            query: String::new(),
            preference_error: None,
            _events: events,
            _model: observed,
            _automations: None,
        };
        view._automations = Some(view.follow_automations(cx));
        if seeded {
            let field = view.palette.read(cx).field().clone();
            field.update(cx, |field, cx| field.set_text(COMMAND_PREFIX, cx));
            view.query = COMMAND_PREFIX.to_owned();
        }
        view.refresh(cx);
        view
    }

    fn refresh(&mut self, cx: &mut Context<Self>) {
        let commands = self.query.trim().starts_with(COMMAND_PREFIX);
        let query = self.query.trim().trim_start_matches(COMMAND_PREFIX).trim();
        let model = self.model.read(cx);
        let notices = model.limit_notices(self.scope);
        let want_files = matches!(
            self.scope,
            search::SearchScope::All | search::SearchScope::Files
        );
        let want_sessions = matches!(
            self.scope,
            search::SearchScope::All | search::SearchScope::Conversations
        );
        let errors = [
            self.preference_error.clone(),
            want_files.then(|| model.error.clone()).flatten(),
            want_files.then(|| model.content_error.clone()).flatten(),
            want_sessions.then(|| model.session_error.clone()).flatten(),
        ]
        .into_iter()
        .flatten()
        .collect();
        let mut ranked = model
            .candidates(commands)
            .into_iter()
            .filter_map(|row| {
                let allowed = match (&row.target, self.mode, commands) {
                    (Picked::Command(_), _, true) => true,
                    (Picked::Command(_), _, false) => false,
                    (Picked::File { line: None, .. }, Mode::Files | Mode::All, false) => true,
                    (Picked::File { line: Some(_), .. }, Mode::Content | Mode::All, false) => true,
                    (
                        Picked::Session { .. } | Picked::Message { .. } | Picked::Project(_),
                        Mode::All,
                        false,
                    ) => true,
                    _ => false,
                };
                if !allowed {
                    return None;
                }
                let hit =
                    fuzzy_match(query, &row.label).or_else(|| fuzzy_match(query, &row.detail))?;
                Some((hit.score, row))
            })
            .collect::<Vec<_>>();
        ranked.sort_by(|(a, _), (b, _)| b.cmp(a));
        self.rows = if commands {
            ranked.into_iter().map(|(_, row)| row).collect()
        } else {
            match model.search_rows(query, self.scope) {
                Ok(rows) => rows
                    .into_iter()
                    .filter(|row| {
                        self.mode != Mode::Content
                            || matches!(row.target, Picked::File { line: Some(_), .. })
                    })
                    .collect(),
                Err(error) => {
                    self.model.update(cx, |model, _| model.error = Some(error));
                    Vec::new()
                }
            }
        };
        let rows = self
            .rows
            .iter()
            .enumerate()
            .map(|(index, row)| {
                let mut result = PaletteRow::new(index.to_string(), row.label.clone());
                result.detail = (!row.detail.is_empty()).then(|| row.detail.clone().into());
                result.highlights = fuzzy_match(query, &row.label)
                    .map(|hit| utf16_highlights(&row.label, &hit.positions))
                    .unwrap_or_default();
                result.icon = Some(row.icon.clone());
                if matches!(&row.target, Picked::Command(command) if command == "View: Reload") {
                    result.keystroke = Some(crate::shortcuts::shortcut_label("cmd-shift-r").into());
                }
                result
            })
            .collect::<Vec<_>>();
        let empty = empty_status(
            commands,
            !self.model.read(cx).automations.is_empty(),
            rows.len(),
            self.model.read(cx).searching(want_files, want_sessions),
            query,
        );
        let groups = if rows.is_empty() {
            Vec::new()
        } else {
            vec![PaletteGroup { title: None, rows }]
        };
        self.header.update(cx, |header, cx| {
            header.notices = notices;
            header.errors = errors;
            header.commands = commands;
            header.empty = empty;
            cx.notify();
        });
        let header = (!commands || empty.is_some()).then(|| self.header.clone().into());
        self.palette.update(cx, |palette, cx| {
            if commands {
                palette.set_names("Command Palette", Some("Commands".into()), cx);
            } else {
                palette.set_names("Search", Some("Search results".into()), cx);
            }
            palette.set_header(header, cx);
            palette.set_groups(groups, cx);
        });
        cx.notify();
    }

    pub fn scope(&self) -> search::SearchScope {
        self.scope
    }

    pub fn model(&self) -> &Entity<PaletteSearch> {
        &self.model
    }

    pub fn set_scope(&mut self, scope: search::SearchScope, cx: &mut Context<Self>) {
        if self.mode == Mode::Content {
            self.mode = Mode::All;
        }
        self.scope = scope;
        self.header.update(cx, |header, cx| {
            header.scope = scope;
            cx.notify();
        });
        if let Some(runtime) = cx
            .try_global::<crate::settings::runtime::SettingsRuntime>()
            .cloned()
        {
            let value = serde_json::to_value(scope).expect("search scope serializes");
            if let Err(error) = runtime.store.borrow_mut().set(
                "minicode.searchScope.v1",
                value.as_str().expect("search scopes are strings"),
            ) {
                self.preference_error = Some(error.into());
            } else {
                self.preference_error = None;
            }
        }
        self.refresh(cx);
    }
}

pub fn utf16_highlights(label: &str, positions: &[usize]) -> Vec<std::ops::Range<usize>> {
    let mut units = 0;
    label
        .char_indices()
        .filter_map(|(byte, ch)| {
            let start = units;
            units += ch.len_utf16();
            positions
                .iter()
                .any(|position| (start..units).contains(position))
                .then_some(byte..byte + ch.len_utf8())
        })
        .collect()
}

impl Render for PaletteView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .key_context("Palette")
            .on_action(
                cx.listener(|view, action: &crate::shortcuts::Invoke, _, cx| {
                    let scope = match action.command.as_str() {
                        "Search: All" => search::SearchScope::All,
                        "Search: Conversations" => search::SearchScope::Conversations,
                        "Search: Files" => search::SearchScope::Files,
                        "Search: Projects" => search::SearchScope::Projects,
                        _ => {
                            cx.propagate();
                            return;
                        }
                    };
                    view.set_scope(scope, cx);
                }),
            )
            .absolute()
            .inset_0()
            .flex()
            .justify_center()
            .items_start()
            .pt(window.viewport_size().height * PALETTE_TOP)
            .occlude()
            .on_mouse_down(
                gpui::MouseButton::Left,
                cx.listener(|_, _, _, cx| cx.emit(PalettePicked::Dismiss)),
            )
            .child(
                div()
                    .w(px(PALETTE_WIDTH.min(
                        f32::from(window.viewport_size().width) - PALETTE_MARGIN,
                    )))
                    .on_mouse_down(gpui::MouseButton::Left, |_, _, cx| cx.stop_propagation())
                    .child(self.palette.clone()),
            )
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Picked {
    File {
        path: String,
        line: Option<u64>,
        column: Option<u64>,
    },
    Session {
        project_id: String,
        session_id: String,
    },
    Message {
        session_id: String,
        block_id: String,
    },
    Project(String),
    Automation(String),
    Command(String),
}

#[derive(Clone, Debug)]
pub struct Row {
    pub label: String,
    pub detail: String,
    pub target: Picked,
    pub icon: PaletteIcon,
}

pub struct PaletteSearch {
    machine: Machine,
    cwd: String,
    pub query: String,
    pub files: Vec<String>,
    pub recents: Vec<String>,
    pub sessions: Vec<HostSessionSummary>,
    pub projects: Vec<HostProject>,
    pub automations: Vec<AutomationEntry>,
    pub content: Option<SearchState>,
    pub messages: SessionSearchResult,
    pub truncated_files: bool,
    pub error: Option<String>,
    pub content_error: Option<String>,
    pub session_error: Option<String>,
    pub loading_files: bool,
    pub searching_messages: bool,
    pub searching_content: bool,
    search_id: String,
    generation: u64,
    index: Option<Task<()>>,
    search: Option<Task<()>>,
    session_search: Option<Task<()>>,
    results: Option<Task<()>>,
}

impl PaletteSearch {
    pub fn searching(&self, files: bool, sessions: bool) -> bool {
        (files && (self.loading_files || self.searching_content))
            || (sessions && self.searching_messages)
    }

    pub fn limit_notices(&self, scope: search::SearchScope) -> Vec<String> {
        let files = !self.cwd.is_empty()
            && matches!(scope, search::SearchScope::All | search::SearchScope::Files);
        let sessions = matches!(
            scope,
            search::SearchScope::All | search::SearchScope::Conversations
        );
        let mut notices = Vec::new();
        if files && self.truncated_files {
            notices.push(
                if self.files.len() == 20_000 {
                    "Showing the first 20,000 files"
                } else {
                    "File list incomplete"
                }
                .into(),
            );
        }
        if files && !self.query.trim().is_empty() {
            notices.push(format!("{}Text search: 500 matches, 4 MiB output; fallback: 20,000 files, 512 KiB per file.", if self.content.as_ref().is_some_and(|content| content.truncated) { "Results limited. " } else { "" }));
        }
        if sessions && self.messages.truncated {
            notices.push(
                if self.messages.hits.len() == 80 {
                    "Showing the first 80 conversation matches."
                } else {
                    "Conversation search incomplete."
                }
                .into(),
            );
        }
        notices
    }

    pub fn new(
        machine: Machine,
        cwd: String,
        sessions: Vec<HostSessionSummary>,
        projects: Vec<HostProject>,
        cx: &mut Context<Self>,
    ) -> Self {
        let mut search = Self {
            machine,
            cwd,
            query: String::new(),
            files: Vec::new(),
            recents: Vec::new(),
            sessions,
            projects,
            automations: Vec::new(),
            content: None,
            messages: SessionSearchResult::default(),
            truncated_files: false,
            error: None,
            content_error: None,
            session_error: None,
            loading_files: true,
            searching_messages: false,
            searching_content: false,
            search_id: uuid::Uuid::new_v4().to_string(),
            generation: 0,
            index: None,
            search: None,
            session_search: None,
            results: None,
        };
        if search.cwd.is_empty() {
            search.loading_files = false;
            return search;
        }
        let request = search.machine.request::<FilesListProjectFiles>(
            ProjectFilesParams {
                cwd: search.cwd.clone(),
            },
            cx,
        );
        search.index = Some(cx.spawn(async move |search, cx| {
            let result = request.await;
            let _ = search.update(cx, |search, cx| {
                search.loading_files = false;
                match result {
                    Ok(index) => {
                        search.cwd = index.root;
                        search.files = index.files;
                        search.truncated_files = index.truncated;
                    }
                    Err(error) => search.error = Some(error.to_string()),
                }
                cx.notify();
            });
        }));
        search
    }

    pub fn query_content(&mut self, query: String, cx: &mut Context<Self>) {
        self.generation += 1;
        let generation = self.generation;
        self.query = query;
        self.content = None;
        self.messages = SessionSearchResult::default();
        self.content_error = None;
        self.session_error = None;
        self.results = None;
        self.search = None;
        self.session_search = None;
        self.searching_messages = false;
        self.searching_content = false;
        if self.query.trim().is_empty() {
            cx.notify();
            return;
        }
        self.searching_messages = true;
        let machine = self.machine.clone();
        let query = self.query.clone();
        self.session_search = Some(cx.spawn(async move |search, cx| {
            cx.background_executor()
                .timer(std::time::Duration::from_millis(200))
                .await;
            let request = cx.update(|cx| {
                machine.request::<SessionsSearch>(
                    SessionSearchParams {
                        query,
                        project_id: None,
                        include_archived: false,
                        limit: 80,
                        app: None,
                    },
                    cx,
                )
            });
            let result = request.await;
            let _ = search.update(cx, |search, cx| {
                if generation != search.generation {
                    return;
                }
                search.searching_messages = false;
                match result {
                    Ok(result) => search.messages = result,
                    Err(error) => search.session_error = Some(error.to_string()),
                }
                cx.notify();
            });
        }));
        if self.cwd.is_empty() {
            cx.notify();
            return;
        }
        self.searching_content = true;
        self.search_id = uuid::Uuid::new_v4().to_string();
        let subscribed = self.machine.subscribe::<SearchTopic>(
            SearchRef {
                search_id: self.search_id.clone(),
            },
            cx,
        );
        self.results = Some(cx.spawn(async move |search, cx| {
            let mut feed = match subscribed {
                Ok(feed) => feed,
                Err(error) => {
                    let _ = search.update(cx, |search, cx| {
                        search.content_error = Some(error.to_string());
                        cx.notify();
                    });
                    return;
                }
            };
            while let Some(step) = feed.next().await {
                if search
                    .update(cx, |search, cx| {
                        if generation != search.generation {
                            return;
                        }
                        match step {
                            Ok(Step::Snapshot { data, .. } | Step::Event { data, .. }) => {
                                search.content_error = data.error.clone();
                                search.content = Some(data);
                            }
                            Err(error) => search.content_error = Some(error.to_string()),
                            Ok(_) => {
                                search.content_error =
                                    Some("Content search ended; search again to reconnect".into())
                            }
                        }
                        cx.notify();
                    })
                    .is_err()
                {
                    return;
                }
            }
        }));
        let machine = self.machine.clone();
        let params = SearchParams {
            search_id: self.search_id.clone(),
            root: self.cwd.clone(),
            query: self.query.clone(),
            options: SearchOptions::default(),
        };
        self.search = Some(cx.spawn(async move |search, cx| {
            cx.background_executor()
                .timer(std::time::Duration::from_millis(200))
                .await;
            let request = cx.update(|cx| machine.request::<SearchProject>(params, cx));
            let result = request.await;
            let _ = search.update(cx, |search, cx| {
                if generation != search.generation {
                    return;
                }
                search.searching_content = false;
                match result {
                    Ok(state) => {
                        search.content_error = state.error.clone();
                        search.content = Some(state);
                    }
                    Err(error) => search.content_error = Some(error.to_string()),
                }
                cx.notify();
            });
        }));
        cx.notify();
    }

    pub fn search_rows(&self, query: &str, scope: search::SearchScope) -> Result<Vec<Row>, String> {
        use search::{AppSearchHit, ContentHit, ConversationHit, FileHit, MessageHit, ProjectHit};
        let mut hits = Vec::new();
        let now = jiff::Timestamp::now().as_millisecond();
        let mut rows = std::collections::HashMap::new();
        for session in self
            .sessions
            .iter()
            .filter(|session| !session.archived && !query.is_empty())
        {
            let title = minicode_app_client::rules::labels::session_display_title(
                &session.title,
                &session.harness,
            );
            let Some(hit) =
                fuzzy_match(query, title).or_else(|| fuzzy_match(query, &session.title))
            else {
                continue;
            };
            let id = format!("conversation:{}", session.id);
            rows.insert(
                id.clone(),
                Row {
                    label: title.into(),
                    detail: session.cwd.clone(),
                    target: Picked::Session {
                        project_id: session.project_id.clone(),
                        session_id: session.id.clone(),
                    },
                    icon: PaletteIcon::Harness(session.harness),
                },
            );
            hits.push(AppSearchHit::Conversation(ConversationHit {
                id,
                session_id: session.id.clone(),
                cwd: session.cwd.clone(),
                harness: session.harness,
                title: title.into(),
                updated_at: session.updated_at,
                score: hit.score + recency_bonus(session.updated_at, now),
                positions: hit.positions,
            }));
        }
        let machine_scope = crate::scope::Scope {
            env: (self.machine.id != minicode_connection::machines::MachineId::local())
                .then(|| self.machine.id.0.clone()),
        };
        for hit in &self.messages.hits {
            let session_id = machine_scope.id(&hit.session_id);
            let title =
                minicode_app_client::rules::labels::session_display_title(&hit.title, &hit.harness)
                    .to_owned();
            let cwd = machine_scope.path(&hit.cwd);
            if hit.kind == SearchHitKind::Conversation {
                let id = format!("conversation:{session_id}");
                let row = Row {
                    label: title.clone(),
                    detail: cwd.clone(),
                    target: Picked::Session {
                        project_id: String::new(),
                        session_id: session_id.clone(),
                    },
                    icon: PaletteIcon::Harness(hit.harness),
                };
                rows.entry(id.clone()).or_insert(row);
                hits.push(AppSearchHit::Conversation(ConversationHit {
                    id,
                    session_id,
                    cwd,
                    harness: hit.harness,
                    title,
                    updated_at: hit.updated_at,
                    score: 10 + recency_bonus(hit.updated_at, now),
                    positions: Vec::new(),
                }));
            } else if let Some(block_id) = hit
                .block_id
                .as_ref()
                .filter(|_| hit.kind == SearchHitKind::Message)
            {
                let id = format!("message:{session_id}:{block_id}");
                rows.insert(
                    id.clone(),
                    Row {
                        label: readable_text(&hit.preview),
                        detail: title.clone(),
                        target: Picked::Message {
                            session_id: session_id.clone(),
                            block_id: block_id.clone(),
                        },
                        icon: PaletteIcon::Glyph(minicode_ui::icon::HugeIcon::MessageSquare.into()),
                    },
                );
                hits.push(AppSearchHit::Message(MessageHit {
                    id,
                    session_id,
                    cwd,
                    harness: hit.harness,
                    title,
                    updated_at: hit.updated_at,
                    block_id: block_id.clone(),
                    role: hit.role.clone().unwrap_or_else(|| "assistant".into()),
                    preview: readable_text(&hit.preview),
                    score: 16 + recency_bonus(hit.updated_at, now),
                }));
            }
        }
        let files = self
            .files
            .iter()
            .map(|relative| minicode_display::mentions::ProjectFile {
                name: relative.rsplit('/').next().unwrap_or(relative).into(),
                path: minicode_app_client::rules::paths::join_path(&self.cwd, relative),
                relative: relative.clone(),
                is_dir: false,
            })
            .collect::<Vec<_>>();
        for hit in file_ranking::rank_project_files(
            &files,
            query,
            &self.recents,
            file_ranking::MAX_RESULTS,
        ) {
            let file = hit.file;
            let id = format!("file:{}", file.path);
            rows.insert(
                id.clone(),
                Row {
                    label: file.name.clone(),
                    detail: file.relative.clone(),
                    target: Picked::File {
                        path: file.path.clone(),
                        line: None,
                        column: None,
                    },
                    icon: PaletteIcon::File(file.path.clone().into()),
                },
            );
            hits.push(AppSearchHit::File(FileHit {
                id,
                path: file.path,
                relative: file.relative,
                name: file.name,
                score: hit.score,
                positions: hit.positions,
            }));
        }
        for project in self
            .projects
            .iter()
            .filter(|project| !project.archived && !project.unlisted && !query.is_empty())
        {
            let name = project.label.as_ref().unwrap_or(&project.name);
            let name_hit = fuzzy_match(query, name);
            let boost = if name_hit.is_some() { 80 } else { 0 };
            let Some(hit) = name_hit.or_else(|| fuzzy_match(query, &project.cwd)) else {
                continue;
            };
            let id = format!("project:{}", project.id);
            rows.insert(
                id.clone(),
                Row {
                    label: name.clone(),
                    detail: project.cwd.clone(),
                    target: Picked::Project(project.id.clone()),
                    icon: PaletteIcon::Glyph(minicode_ui::icon::HugeIcon::Folder.into()),
                },
            );
            hits.push(AppSearchHit::Project(ProjectHit {
                id,
                path: project.cwd.clone(),
                name: name.clone(),
                score: hit.score + boost,
                positions: hit.positions,
            }));
        }
        self.automation_hits(query, &mut rows, &mut hits);
        if let Some(content) = &self.content {
            for hit in &content.matches {
                let id = format!("content:{}:{}:{}", hit.path, hit.line, hit.column);
                let line = u32::try_from(hit.line).map_err(|_| format!("Search line {} exceeds the shared search rule's 32-bit line limit. Narrow the search to another file.", hit.line))?;
                let column = u32::try_from(hit.column).map_err(|_| format!("Search column {} exceeds the shared search rule's 32-bit column limit. Narrow the search to another file.", hit.column))?;
                rows.insert(
                    id.clone(),
                    Row {
                        label: hit.preview.clone(),
                        detail: format!("{}:{}", hit.relative, hit.line),
                        target: Picked::File {
                            path: hit.path.clone(),
                            line: Some(hit.line),
                            column: Some(hit.column),
                        },
                        icon: PaletteIcon::File(hit.path.clone().into()),
                    },
                );
                hits.push(AppSearchHit::Content(ContentHit {
                    id,
                    path: hit.path.clone(),
                    relative: hit.relative.clone(),
                    name: hit
                        .relative
                        .rsplit('/')
                        .next()
                        .unwrap_or(&hit.relative)
                        .into(),
                    line,
                    column,
                    preview: hit.preview.clone(),
                }));
            }
        }
        let hits = search::merge_hits([hits]);
        Ok(search::flatten_grouped(search::group_hits(hits, scope))
            .into_iter()
            .filter_map(|hit| rows.remove(hit.id()))
            .collect())
    }
}

#[cfg(test)]
mod audit_tests;
#[cfg(test)]
mod automation_scope_tests;
#[cfg(test)]
mod icon_tests;
