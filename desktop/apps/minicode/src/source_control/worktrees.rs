use std::path::Path;

use gpui::{
    AnyElement, App, AppContext, ClickEvent, Context, Entity, FontWeight, InteractiveElement,
    IntoElement, ParentElement, Render, SharedString, StatefulInteractiveElement, Styled,
    Subscription, Task, Window, div, prelude::FluentBuilder, px,
};
use minicode_app_client::rules::paths::{project_name, trim_slash};
use minicode_app_client::rules::time::{AgoStyle, format_ago};
use minicode_connection::minicode_protocol::sessions::{ProjectsList, ProjectsListParams};
use minicode_connection::minicode_protocol::worktrees::{
    RemovalCheck, Worktree, WorktreeList, WorktreeRemoval, WorktreesCheckRemove, WorktreesList,
    WorktreesListParams, WorktreesProject, WorktreesProjectParams, WorktreesRemove,
    WorktreesRemoveParams,
};
use minicode_theme::{RADIUS_DESKTOP, Theme};
use minicode_ui::Button;
use minicode_ui::a11y::Named;
use minicode_ui::controls::{SettingsGroup, SettingsLook, Toggle, ToggleLook};
use minicode_ui::focus::{Reachable, minicode_outline};
use minicode_ui::icon::{HugeIcon, Icon};
use minicode_ui::modal::{Modal, Motion, Phase};
use minicode_ui::step_dialog::{DialogLook, StepDialog};
use minicode_ui::theme::theme;

use crate::machine::Machine;
use crate::project_picker::{PickerLook, PickerProject, ProjectPicker, ProjectPickerEvent};
use crate::source_control::create_worktree::{CreateWorktree, CreateWorktreeEvent};
use crate::source_control::problem;
use minicode_ui::type_scale::{PX_10, PX_11, PX_12, PX_12_5, PX_13, TypeScaled};

#[cfg(test)]
mod control_tests;
mod delete;

pub const SECTION_TITLE: &str = "Project worktrees";
pub const NO_WORKTREES: &str = "No additional worktrees";
pub const DELETE_TITLE: &str = "Delete worktree?";
pub const NO_PROJECT: &str = "Add a project to manage its worktrees.";

fn project_key(machine: &Machine, cwd: &str) -> String {
    crate::scope::Scope {
        env: (machine.id != minicode_connection::machines::MachineId::local())
            .then(|| machine.id.0.clone()),
    }
    .path(cwd)
}

pub fn first_project(cwd: &str, projects: &[PickerProject]) -> String {
    if !cwd.is_empty() && cwd != "~" {
        return cwd.to_owned();
    }
    projects
        .iter()
        .filter(|project| project.listed)
        .map(|project| project.path.clone())
        .find(|path| !path.is_empty() && path != "~")
        .unwrap_or_default()
}

pub fn refresh_title(load_error: Option<&str>) -> String {
    match load_error {
        Some(error) => format!("Refresh failed: {error}. Click to retry."),
        None => "Refresh worktrees".to_owned(),
    }
}

fn refusal(
    removed: bool,
    reason: Option<impl serde::Serialize>,
    detail: Option<String>,
) -> Result<(), String> {
    if removed {
        return Ok(());
    }
    Err(detail
        .or_else(|| {
            reason
                .and_then(|reason| serde_json::to_value(reason).ok())
                .and_then(|value| value.as_str().map(str::to_owned))
        })
        .unwrap_or_else(|| "unknown".to_owned()))
}

async fn project_id(machine: &Machine, cwd: String, cx: &gpui::AsyncApp) -> Result<String, String> {
    let task =
        cx.update(|cx| machine.request::<WorktreesProject>(WorktreesProjectParams { cwd }, cx));
    task.await
        .map(|project| project.project_id)
        .map_err(problem)
}

pub fn list(machine: Machine, cwd: String, cx: &App) -> Task<Result<WorktreeList, String>> {
    cx.spawn(async move |cx| {
        let project_id = project_id(&machine, cwd, cx).await?;
        let task = cx.update(|cx| {
            machine.request::<WorktreesList>(
                WorktreesListParams {
                    project_id,
                    app: None,
                },
                cx,
            )
        });
        task.await.map_err(problem)
    })
}

pub fn resource(
    machine: &Machine,
    cwd: &str,
    cx: &mut App,
) -> Entity<super::resource::Resource<WorktreeList>> {
    let (reader, path) = (machine.clone(), cwd.to_owned());
    super::resource::get(
        machine,
        cwd,
        "worktrees.list",
        move |cx| list(reader.clone(), path.clone(), cx),
        cx,
    )
}

pub fn check_remove(
    machine: Machine,
    cwd: String,
    path: String,
    force: bool,
    cx: &App,
) -> Task<Result<(), String>> {
    cx.spawn(async move |cx| {
        let project_id = project_id(&machine, cwd, cx).await?;
        let task = cx.update(|cx| {
            machine.request::<WorktreesCheckRemove>(
                WorktreesRemoveParams {
                    project_id,
                    path,
                    force: Some(force),
                    keep_sessions: None,
                    app: None,
                },
                cx,
            )
        });
        let RemovalCheck {
            removed,
            reason,
            detail,
        } = task.await.map_err(problem)?;
        refusal(removed, reason, detail)
    })
}

pub fn remove(
    machine: Machine,
    cwd: String,
    path: String,
    force: bool,
    keep_sessions: bool,
    cx: &App,
) -> Task<Result<WorktreeRemoval, String>> {
    cx.spawn(async move |cx| {
        let project_id = project_id(&machine, cwd.clone(), cx).await?;
        let task = cx.update(|cx| {
            machine.request::<WorktreesRemove>(
                WorktreesRemoveParams {
                    project_id,
                    path,
                    force: Some(force),
                    keep_sessions: Some(keep_sessions),
                    app: None,
                },
                cx,
            )
        });
        let removal = task.await.map_err(problem)?;
        refusal(removal.removed, removal.reason, removal.detail.clone())?;
        cx.update(|cx| super::resource::refresh(&machine, &cwd, false, cx));
        Ok(removal)
    })
}

pub fn delete_blocked(tree: &Worktree) -> Option<&'static str> {
    if tree.locked {
        Some("Unlock this worktree in Git first")
    } else if tree.branch.is_none() {
        Some("Create a branch before deleting this detached worktree")
    } else {
        None
    }
}

pub fn status_word(tree: &Worktree) -> &'static str {
    if tree.missing {
        "Missing folder"
    } else {
        match tree.dirty {
            None => "Status unavailable",
            Some(true) => "Uncommitted changes",
            Some(false) => "Clean",
        }
    }
}

fn plural(count: usize, one: &str, many: &str) -> String {
    format!("{count} {}", if count == 1 { one } else { many })
}

pub fn consequences(tree: &Worktree, delete_sessions: bool) -> Vec<String> {
    let mut lines = Vec::new();
    let count = tree.session_ids.len();
    if count > 0 {
        let verb = if count == 1 { "is" } else { "are" };
        let fate = if delete_sessions {
            "permanently deleted.".to_owned()
        } else {
            "kept. Select a branch or worktree to continue them.".to_owned()
        };
        lines.push(format!(
            "{} using this worktree {verb} {fate}",
            plural(count, "session", "sessions")
        ));
    }
    match tree.dirty {
        Some(true) => {
            lines.push("All uncommitted and untracked changes here are discarded.".into())
        }
        None => lines
            .push("Changes could not be checked. Anything uncommitted here is discarded.".into()),
        Some(false) => {}
    }
    lines.push(match &tree.branch {
        Some(branch) => format!("The {branch} branch and its commits are kept."),
        None => "The branch is kept.".into(),
    });
    if let Some(unpushed) = tree.unpushed.filter(|count| *count > 0) {
        let verb = if unpushed == 1 {
            "commit is"
        } else {
            "commits are"
        };
        lines.push(format!(
            "{unpushed} {verb} not on a remote. They stay on the branch."
        ));
    }
    lines
}

pub fn delete_label(tree: &Worktree, delete_sessions: bool) -> String {
    let count = tree.session_ids.len();
    if count > 0 && delete_sessions {
        format!(
            "Delete worktree and {}",
            if count == 1 { "session" } else { "sessions" }
        )
    } else {
        "Delete worktree".into()
    }
}

struct Deleting {
    tree: Worktree,
    delete_sessions: bool,
    busy: bool,
    error: Option<String>,
}

pub struct WorktreesPage {
    machine: Machine,
    project: String,
    local: bool,
    data: Option<WorktreeList>,
    load_error: Option<String>,
    error: Option<String>,
    deleting: Option<Deleting>,
    creating: Option<(Entity<CreateWorktree>, Subscription)>,
    picker: Entity<ProjectPicker>,
    project_sources: std::collections::HashMap<String, (Machine, String)>,
    focus: minicode_ui::modal::ModalFocus,
    _load: Option<super::resource::Binding<WorktreeList>>,
    _projects: Option<Task<()>>,
    _picked: Subscription,
}

impl WorktreesPage {
    pub fn new(machine: Machine, project: String, local: bool, cx: &mut Context<Self>) -> Self {
        let project = first_project(&project, &[]);
        let picker = cx.new(|cx| {
            let mut picker = ProjectPicker::new(project_key(&machine, &project), cx);
            picker.set_look(PickerLook::Filled, false);
            picker
        });
        let picked = cx.subscribe(&picker, |page, _, event, cx| {
            if let ProjectPickerEvent::Selected(path) = event {
                page.pick_project(path, cx);
            }
        });
        let mut page = Self {
            machine,
            project,
            local,
            data: None,
            load_error: None,
            error: None,
            deleting: None,
            creating: None,
            picker,
            project_sources: Default::default(),
            focus: minicode_ui::modal::ModalFocus::new(cx),
            _load: None,
            _projects: None,
            _picked: picked,
        };
        page.set_machines(vec![page.machine.clone()], cx);
        page.refresh(cx);
        page
    }

    pub fn set_machines(&mut self, machines: Vec<Machine>, cx: &mut Context<Self>) {
        let reads = machines
            .into_iter()
            .map(|machine| {
                let read = machine.request::<ProjectsList>(ProjectsListParams { app: None }, cx);
                (machine, read)
            })
            .collect::<Vec<_>>();
        self._projects = Some(cx.spawn(async move |page, cx| {
            let mut choices = Vec::new();
            let mut sources = std::collections::HashMap::new();
            let mut errors = Vec::new();
            for (machine, read) in reads {
                match read.await {
                    Ok(projects) => {
                        for project in projects {
                            let key = project_key(&machine, &project.cwd);
                            sources.insert(key.clone(), (machine.clone(), project.cwd.clone()));
                            let mut choice = PickerProject::of_host(&project);
                            choice.path = key;
                            choice.listed = !project.unlisted;
                            choices.push(choice);
                        }
                    }
                    Err(error) => errors.push(format!(
                        "Could not list projects on {}: {error}",
                        machine.id
                    )),
                }
            }
            let _ = page.update(cx, |page, cx| {
                page.project_sources = sources;
                page.picker
                    .update(cx, |picker, cx| picker.set_projects(choices.clone(), cx));
                if page.project.is_empty()
                    && let Some(first) = choices.iter().find(|choice| choice.listed)
                {
                    page.pick_project(&first.path, cx);
                }
                if !errors.is_empty() {
                    page.error = Some(errors.join("\n"));
                }
                cx.notify();
            });
        }));
    }

    pub fn machine(&self) -> &Machine {
        &self.machine
    }

    fn pick_project(&mut self, path: &str, cx: &mut Context<Self>) {
        if let Some((machine, cwd)) = self.project_sources.get(path).cloned() {
            self.machine = machine;
            self.local = self.machine.id == minicode_connection::machines::MachineId::local();
            self.select_project(cwd, cx);
        }
    }

    pub fn project(&self) -> &str {
        &self.project
    }

    pub fn load_error(&self) -> Option<&str> {
        self.load_error.as_deref()
    }

    pub fn select_project(&mut self, path: String, cx: &mut Context<Self>) {
        self.picker.update(cx, |picker, cx| {
            picker.set_cwd(project_key(&self.machine, &path), None, cx)
        });
        self.project = path;
        self.error = None;
        self.deleting = None;
        self.creating = None;
        self.data = None;
        self.load_error = None;
        self.refresh(cx);
    }

    pub fn data(&self) -> Option<&WorktreeList> {
        self.data.as_ref()
    }

    pub fn delete_error(&self) -> Option<&str> {
        self.deleting.as_ref()?.error.as_deref()
    }

    pub fn deleting(&self) -> Option<&Worktree> {
        self.deleting.as_ref().map(|deleting| &deleting.tree)
    }

    pub fn refresh(&mut self, cx: &mut Context<Self>) {
        if self.project.is_empty() {
            self._load = None;
            cx.notify();
            return;
        }
        let source = resource(&self.machine, &self.project, cx);
        let snapshot = source.read(cx).snapshot.clone();
        self.data = snapshot.data;
        self.load_error = snapshot.error;
        super::resource::follow(
            &mut self._load,
            source,
            |page, snapshot, cx| {
                page.data = snapshot.data.clone();
                page.load_error = snapshot.error.clone();
                cx.notify();
            },
            cx,
        );
    }

    pub fn create_dialog(&self) -> Option<Entity<CreateWorktree>> {
        self.creating.as_ref().map(|(dialog, _)| dialog.clone())
    }

    pub fn start_create(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(data) = &self.data else {
            return;
        };
        let (machine, project, root) = (
            self.machine.clone(),
            self.project.clone(),
            data.default_root.clone(),
        );
        let dialog =
            cx.new(|cx| CreateWorktree::new(machine, project.clone(), project, root, window, cx));
        let events = cx.subscribe(&dialog, |page, _, event: &CreateWorktreeEvent, cx| {
            page.creating = None;
            if let CreateWorktreeEvent::Created(_) = event {
                page.refresh(cx);
            }
            cx.notify();
        });
        self.creating = Some((dialog, events));
        cx.notify();
    }

    pub fn start_delete(&mut self, path: &str, cx: &mut Context<Self>) {
        let Some(tree) = self
            .data
            .as_ref()
            .and_then(|data| data.worktrees.iter().find(|tree| tree.path == path))
            .cloned()
        else {
            return;
        };
        self.error = None;
        self.deleting = Some(Deleting {
            tree,
            delete_sessions: false,
            busy: false,
            error: None,
        });
        cx.notify();
    }

    pub fn set_delete_sessions(&mut self, on: bool, cx: &mut Context<Self>) {
        if let Some(deleting) = &mut self.deleting {
            deleting.delete_sessions = on;
            cx.notify();
        }
    }

    pub fn cancel_delete(&mut self, cx: &mut Context<Self>) {
        if self
            .deleting
            .as_ref()
            .is_some_and(|deleting| !deleting.busy)
        {
            self.deleting = None;
            cx.notify();
        }
    }

    fn render_row(&self, tree: &Worktree, theme: &Theme, cx: &mut Context<Self>) -> AnyElement {
        let blocked = delete_blocked(tree);
        let count = tree.session_ids.len();
        let path = tree.path.clone();
        let reveal_path = tree.path.clone();
        let label = tree.branch.clone().unwrap_or_else(|| "worktree".into());
        let can_delete = blocked.is_none() && self.load_error.is_none();
        let selected = trim_slash(&tree.path) == trim_slash(&self.project);
        div()
            .flex()
            .items_start()
            .gap(px(12.))
            .p(px(16.))
            .child(Icon::new(
                HugeIcon::FolderTree,
                px(16.),
                theme.text_tertiary,
            ))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .child(
                        div()
                            .flex()
                            .flex_wrap()
                            .items_center()
                            .gap(px(8.))
                            .child(
                                div()
                                    .text_step(PX_13)
                                    .font_weight(FontWeight::MEDIUM)
                                    .child(project_name(&tree.path).to_owned()),
                            )
                            .when(selected, |row| {
                                row.child(
                                    div()
                                        .text_step(PX_10)
                                        .text_color(theme.text_faint)
                                        .child("Selected project folder"),
                                )
                            }),
                    )
                    .child(
                        div()
                            .mt(px(4.))
                            .text_step(PX_11)
                            .text_color(theme.text_faint)
                            .child(tree.path.clone()),
                    )
                    .child(
                        div()
                            .mt(px(8.))
                            .flex()
                            .items_center()
                            .gap(px(6.))
                            .text_step(PX_11)
                            .text_color(theme.text_tertiary)
                            .child(Icon::new(HugeIcon::GitBranch, px(12.), theme.text_tertiary))
                            .child(match &tree.branch {
                                Some(branch) => format!("Current branch: {branch}"),
                                None => format!(
                                    "Detached at {}",
                                    tree.head.chars().take(7).collect::<String>()
                                ),
                            }),
                    )
                    .child(
                        div()
                            .mt(px(8.))
                            .flex()
                            .flex_wrap()
                            .gap_x(px(12.))
                            .text_step(PX_11)
                            .text_color(theme.text_tertiary)
                            .child(format!(
                                "{} in this worktree",
                                plural(count, "session", "sessions")
                            ))
                            .child(
                                div()
                                    .when(tree.dirty == Some(true), |word| {
                                        word.text_color(theme.needs)
                                    })
                                    .child(status_word(tree)),
                            )
                            .children(tree.unpushed.filter(|count| *count > 0).map(|count| {
                                format!(
                                    "{count} unpublished {}",
                                    if count == 1 { "commit" } else { "commits" }
                                )
                            }))
                            .when(tree.locked, |row| row.child("Locked")),
                    ),
            )
            .children(tree.created_at.map(|created_at| {
                div()
                    .debug_selector(|| "worktree-created-time".to_owned())
                    .text_step(PX_11)
                    .text_color(theme.text_faint)
                    .child(format_ago(
                        created_at,
                        jiff::Timestamp::now().as_millisecond(),
                        AgoStyle::Compact,
                        &jiff::tz::TimeZone::system(),
                        &*crate::listing::system_dates(),
                    ))
            }))
            .when(self.local, |row| {
                row.child(
                    div()
                        .id(SharedString::from(format!("worktree-reveal-{}", tree.path)))
                        .named(gpui::Role::Button, format!("Reveal {label}"))
                        .tooltip(minicode_ui::tooltip::tooltip("Reveal folder"))
                        .p(px(6.))
                        .rounded(RADIUS_DESKTOP.sm)
                        .when(tree.missing, |button| button.opacity(0.3))
                        .when(!tree.missing, |button| {
                            button
                                .hover(|button| button.bg(theme.fill_hover))
                                .reachable(minicode_outline(theme))
                                .on_click(move |_: &ClickEvent, _, cx: &mut App| {
                                    cx.reveal_path(Path::new(&reveal_path))
                                })
                        })
                        .child(Icon::new(HugeIcon::FolderOpen, px(16.), theme.text_faint)),
                )
            })
            .child(
                div()
                    .id(SharedString::from(format!("worktree-delete-{}", tree.path)))
                    .named(gpui::Role::Button, format!("Delete {label}"))
                    .tooltip(minicode_ui::tooltip::tooltip(
                        blocked.unwrap_or("Delete worktree"),
                    ))
                    .debug_selector(move || format!("worktree-delete-{label}"))
                    .p(px(6.))
                    .rounded(RADIUS_DESKTOP.sm)
                    .when(!can_delete, |button| button.opacity(0.25))
                    .when(can_delete, |button| {
                        button
                            .hover(|button| button.bg(theme.failed_soft))
                            .reachable(minicode_outline(theme))
                    })
                    .on_click(cx.listener(move |page, _: &ClickEvent, _, cx| {
                        if page.load_error.is_none()
                            && page
                                .data
                                .as_ref()
                                .and_then(|data| {
                                    data.worktrees.iter().find(|tree| tree.path == path)
                                })
                                .is_some_and(|tree| delete_blocked(tree).is_none())
                        {
                            page.start_delete(&path, cx)
                        }
                    }))
                    .child(Icon::new(HugeIcon::Trash2, px(16.), theme.text_faint)),
            )
            .into_any_element()
    }

    fn render_dialog(&self, theme: &Theme, cx: &mut Context<Self>) -> Option<AnyElement> {
        let deleting = self.deleting.as_ref()?;
        let tree = &deleting.tree;
        let entity = cx.entity().downgrade();
        let dismiss = {
            let entity = entity.clone();
            move |_: &mut Window, cx: &mut App| {
                let _ = entity.update(cx, |page, cx| page.cancel_delete(cx));
            }
        };
        let modal = Modal {
            id: "delete-worktree".into(),
            scrim: theme.scrim,
            ease: minicode_theme::MOTION.ease,
            motion: Motion::Lift,
            blur: None,
            phase: Phase::Entering,
            opening: 0,
        };
        let count = tree.session_ids.len();
        let lines = consequences(tree, deleting.delete_sessions);
        let cancel = Button::ghost("delete-worktree-cancel", "Cancel")
            .disabled(deleting.busy)
            .on_click(cx.listener(|page, _: &ClickEvent, _, cx| page.cancel_delete(cx)));
        let confirm = Button::primary(
            "delete-worktree-confirm",
            delete_label(tree, deleting.delete_sessions),
        )
        .danger(true)
        .loading(deleting.busy)
        .on_click(cx.listener(|page, _: &ClickEvent, _, cx| page.confirm_delete(cx)));
        let content = StepDialog::new(
            "delete-worktree",
            DELETE_TITLE,
            Vec::new(),
            0,
            DialogLook::minicode(theme, 1.),
            modal,
            &self.focus,
            dismiss,
        )
        .back(cancel)
        .next(confirm)
        .child(
            div()
                .flex()
                .flex_col()
                .gap(px(14.))
                .text_step(PX_13)
                .line_height(px(19.5))
                .child(
                    div().text_color(theme.text_secondary).child(
                        "This permanently deletes the working copy and everything inside it.",
                    ),
                )
                .child(
                    div()
                        .rounded(RADIUS_DESKTOP.md)
                        .border_1()
                        .border_color(theme.stroke_control)
                        .bg(theme.fill_subtle)
                        .p(px(12.))
                        .child(
                            div()
                                .flex()
                                .gap(px(10.))
                                .text_step(PX_12)
                                .text_color(theme.text_tertiary)
                                .child(Icon::new(HugeIcon::Folder, px(14.), theme.text_faint))
                                .child(
                                    div()
                                        .font_family(minicode_ui::font::mono_family(cx))
                                        .child(tree.path.clone()),
                                ),
                        )
                        .child(
                            div()
                                .mt(px(10.))
                                .pt(px(10.))
                                .border_t_1()
                                .border_color(theme.stroke_separator)
                                .flex()
                                .flex_col()
                                .gap(px(8.))
                                .text_step(PX_12_5)
                                .text_color(theme.text_secondary)
                                .children(lines),
                        ),
                )
                .when(count > 0, |body| {
                    let on = deleting.delete_sessions;
                    let entity = entity.clone();
                    body.child(
                        div()
                            .rounded(RADIUS_DESKTOP.md)
                            .border_1()
                            .border_color(theme.stroke_control)
                            .p(px(12.))
                            .text_step(PX_12_5)
                            .text_color(theme.text_secondary)
                            .child(
                                Toggle::new(
                                    "delete-worktree-sessions",
                                    "Also delete associated sessions",
                                    on,
                                    ToggleLook::minicode(theme),
                                )
                                .disabled(deleting.busy)
                                .on_change(move |next, _, cx| {
                                    let _ = entity
                                        .update(cx, |page, cx| page.set_delete_sessions(next, cx));
                                }),
                            ),
                    )
                })
                .children(deleting.error.clone().map(|error| {
                    div()
                        .text_step(PX_12_5)
                        .text_color(theme.failed)
                        .child(error)
                })),
        );
        Some(content.into_any_element())
    }
}

impl Render for WorktreesPage {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = *theme(cx);
        let worktrees = self
            .data
            .as_ref()
            .map(|data| {
                data.worktrees
                    .iter()
                    .filter(|tree| !tree.is_main)
                    .cloned()
                    .collect::<Vec<_>>()
            })
            .unwrap_or_default();
        let start_create =
            cx.listener(|page, _: &ClickEvent, window, cx| page.start_create(window, cx));
        let refresh = cx.listener(|page, _: &ClickEvent, _, cx| page.refresh(cx));
        let actions = div()
            .flex()
            .items_center()
            .gap(px(8.))
            .child(div().flex_none().child(self.picker.clone()))
            .child(
                Button::secondary("worktrees-create", "Create worktree")
                    .icon(HugeIcon::Plus)
                    .disabled(self.data.is_none())
                    .on_click(start_create),
            )
            .child(
                Button::secondary("worktrees-refresh", "Refresh")
                    .name("Refresh worktrees")
                    .tooltip(refresh_title(self.load_error.as_deref()))
                    .disabled(self.project.is_empty())
                    .on_click(refresh),
            );
        let mut group = SettingsGroup::new(SettingsLook::minicode(&theme))
            .title(SECTION_TITLE)
            .action(actions);
        group = if self.project.is_empty() {
            group.empty(NO_PROJECT)
        } else if self.data.is_none() {
            match &self.load_error {
                Some(error) => group.child(failure(error.clone(), &theme)),
                None => group.empty("Loading worktrees…"),
            }
        } else if worktrees.is_empty() {
            group.empty(NO_WORKTREES)
        } else {
            group.children(worktrees.iter().enumerate().map(|(index, tree)| {
                div()
                    .when(index > 0, |row| {
                        row.border_t_1().border_color(theme.stroke_separator)
                    })
                    .child(self.render_row(tree, &theme, cx))
            }))
        };
        let dialog = self.render_dialog(&theme, cx);
        let create = self.create_dialog();
        div()
            .flex()
            .flex_col()
            .gap(px(8.))
            .child(group)
            .children(
                self.error
                    .clone()
                    .map(|error| div().text_step(PX_12).text_color(theme.failed).child(error)),
            )
            .children(dialog)
            .children(create)
    }
}

fn failure(error: String, theme: &Theme) -> impl IntoElement {
    div()
        .px(px(16.))
        .py(px(14.))
        .text_step(PX_12)
        .text_color(theme.failed)
        .child(error)
}
