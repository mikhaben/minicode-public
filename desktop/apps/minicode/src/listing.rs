use std::collections::{HashMap, HashSet};
use std::rc::Rc;

use jiff::tz::TimeZone;
use minicode_app_client::rules::appearance::{folder_accent, resolve_project_appearance};
use minicode_app_client::rules::labels::session_display_title;
use minicode_app_client::rules::navigator::{
    NavigatorBucket, NavigatorCounts, NavigatorInput, NavigatorRow, PriorityFacts, SectionKind,
    SessionFolder, SessionSort, build_navigator_sections, navigator_counts, session_priority,
};
use minicode_app_client::rules::paths::path_key;
use minicode_app_client::rules::session_filters::{
    SessionSidebarFilters, StatusSets, keeps_archive, time_filter_start,
};
use minicode_app_client::rules::session_list::{
    OrderEntry, RowLabel, SessionPlaces, SessionRowStatus, flat_list_roots, is_unseen,
    order_sessions_by_priority, session_places, session_row_indicator, session_row_label,
    with_session_activity,
};
use minicode_app_client::rules::time::{ClockFormat, DateText, format_relative};
use minicode_connection::minicode_protocol::sessions::{HostSessionSummary, SessionAttentionKind};
use minicode_platform::date::system_clock;

use crate::rail::{self, Card, Section};
use crate::scope::MachineScope;
use crate::sessions::{Project, SessionList};

mod agent_status;
pub mod repositories;
#[cfg(test)]
mod repositories_tests;
use agent_status::{RowFacts, priority_facts};

pub type Priorities = HashMap<String, u8>;

pub struct Clock {
    pub tz: TimeZone,
    pub text: Rc<dyn DateText>,
    pub format: ClockFormat,
}

impl Clock {
    pub fn system() -> Clock {
        Clock::preferred("system")
    }

    pub fn preferred(clock: &str) -> Clock {
        Clock {
            tz: TimeZone::system(),
            text: system_dates(),
            format: clock_format(clock),
        }
    }
}

pub fn clock_format(clock: &str) -> ClockFormat {
    match clock {
        "12h" => ClockFormat::TwelveHour,
        "24h" => ClockFormat::TwentyFourHour,
        _ => system_clock(),
    }
}

pub(crate) fn preferred_clock(cx: &gpui::App) -> ClockFormat {
    let preference = cx.try_global::<crate::settings::appearance::Preferences>();
    crate::listing::clock_format(preference.map_or("system", |prefs| prefs.clock.as_str()))
}

pub use minicode_ui::dates::system_dates;

pub struct Listing {
    pub sections: Vec<Section>,
    pub order: HashMap<String, usize>,
    pub priorities: Priorities,
    pub counts: NavigatorCounts,
    pub places: SessionPlaces,
}

fn card(row: &NavigatorRow, facts: RowFacts, active: bool, now: i64, clock: &Clock) -> Card {
    let session = row.summary;
    let status = match facts.status {
        SessionRowStatus::Unseen if !facts.priority.done => SessionRowStatus::Idle,
        status => status,
    };
    let agents = facts.agents;
    let title = session_display_title(&session.title, &session.harness);
    let label = session_row_label(RowLabel {
        title,
        status,
        question: session
            .attention
            .as_ref()
            .is_some_and(|attention| attention.kind == SessionAttentionKind::Question),
        agents,
        pinned: row.pinned,
        draft: session.draft,
    });
    Card {
        id: session.id.clone(),
        title: title.to_owned(),
        label,
        time: format_relative(session.updated_at, now, &clock.tz, clock.text.as_ref()),
        updated_at: session.updated_at,
        pinned: row.pinned,
        archived: session.archived,
        indicator: session_row_indicator(status, agents, session.draft),
        agents,
        needs_approval: facts.priority.needs_approval,
        done: facts.priority.done,
        linked: session.linked_work_item.clone(),
        branch: session.branch.clone().filter(|branch| !branch.is_empty()),
        automation: session.automation_id.is_some(),
        draft: session.draft,
        cwd: session.cwd.clone(),
        unread_at: (!active
            && session.updated_at > session.seen_at.unwrap_or(0)
            && matches!(
                status,
                SessionRowStatus::Unseen | SessionRowStatus::Needs | SessionRowStatus::Failed
            ))
        .then_some(session.updated_at),
    }
}

pub(crate) fn order_key(id: &str) -> String {
    let (env, raw) = crate::scope::unscoped(id);
    serde_json::to_string(&(env.unwrap_or_default(), raw)).unwrap_or_else(|_| id.to_owned())
}

fn listed(list: &SessionList, machine: &MachineScope) -> Vec<HostSessionSummary> {
    let rows: Vec<_> = list
        .projects()
        .iter()
        .filter(|project| machine.shows(project.env.as_deref()))
        .flat_map(|project| {
            project.rows.iter().map(|session| HostSessionSummary {
                cwd: project.cwd.clone(),
                ..session.clone()
            })
        })
        .collect();
    with_session_activity(
        &rows.iter().collect::<Vec<_>>(),
        &list.active_sessions(machine),
    )
}

pub(crate) fn project_mark(project: &Project) -> rail::ProjectMark {
    resolve_project_appearance(&project.cwd, project.look.fields()).mark
}

fn shown_priorities<'s>(
    shown: &[&'s HostSessionSummary],
    tree: &[&'s HostSessionSummary],
    active: Option<&str>,
    extras: &HashMap<String, Vec<minicode_app_client::rules::agent_tree::AgentTreeRow>>,
    activity: &[minicode_connection::minicode_protocol::agent::ActiveSession],
) -> (HashMap<&'s str, RowFacts>, Priorities) {
    let facts = priority_facts(tree, active, extras, activity);
    let priorities = shown
        .iter()
        .map(|session| {
            let priority = session_priority(session, facts[session.id.as_str()].priority);
            (session.id.clone(), priority)
        })
        .collect();
    (facts, priorities)
}

pub fn live_priorities(list: &SessionList, active: Option<&str>) -> Priorities {
    let listed = listed(list, &MachineScope::All);
    let tree = listed.iter().collect::<Vec<_>>();
    let shown = flat_list_roots(&tree, &tree, |session| *session)
        .into_iter()
        .copied()
        .filter(|session| keeps_archive(session, false))
        .collect::<Vec<_>>();
    shown_priorities(
        &shown,
        &tree,
        active,
        &list.operator_extras,
        &list.active_sessions(&MachineScope::All),
    )
    .1
}

#[derive(Clone, Copy)]
pub struct Narrowing<'a> {
    pub filters: &'a SessionSidebarFilters,
    pub sort: SessionSort,
}

pub struct View<'a> {
    pub bucket: NavigatorBucket,
    pub narrow: Narrowing<'a>,
    pub project: Option<&'a str>,
    pub project_order: &'a [String],
    pub loading: &'a [String],
    pub machine: &'a MachineScope,
    pub active: Option<&'a str>,
    pub held: &'a Priorities,
    pub places: &'a SessionPlaces,
    pub now: i64,
    pub clock: &'a Clock,
}

pub fn listing(list: &SessionList, view: View) -> Listing {
    let View {
        bucket,
        narrow,
        project,
        project_order,
        loading,
        machine,
        active,
        held,
        places,
        now,
        clock,
    } = view;
    let listed = listed(list, machine);
    let tree = listed.iter().collect::<Vec<_>>();
    let activity = list.active_sessions(machine);
    let every = priority_facts(&tree, active, &list.operator_extras, &activity);
    let marked = |keep: fn(&PriorityFacts) -> bool| {
        every
            .iter()
            .filter(|(_, facts)| keep(&facts.priority))
            .map(|(id, _)| (*id).to_owned())
            .collect::<HashSet<_>>()
    };
    let (busy, approval, done) = (
        marked(|facts| facts.busy),
        marked(|facts| facts.needs_approval),
        marked(|facts| facts.done),
    );
    let sets = StatusSets {
        busy: &busy,
        approval: &approval,
        done: &done,
    };
    let start = time_filter_start(narrow.filters.time, now, &clock.tz);
    let shown = flat_list_roots(&tree, &tree, |session| *session)
        .into_iter()
        .copied()
        .filter(|session| narrow.filters.keeps(session, start, &sets))
        .collect::<Vec<_>>();
    let (facts, live) = shown_priorities(&shown, &tree, active, &list.operator_extras, &activity);
    let priorities = live
        .into_iter()
        .map(|(id, priority)| {
            let shown = held.get(&id).copied().unwrap_or(priority);
            (id, shown)
        })
        .collect::<HashMap<_, _>>();
    let keys = shown
        .iter()
        .map(|session| order_key(&session.id))
        .collect::<Vec<_>>();
    let entries = shown
        .iter()
        .zip(&keys)
        .map(|(session, key)| OrderEntry {
            key,
            pinned: list.is_pinned(&session.id),
            updated_at: session.updated_at,
            priority: priorities[&session.id],
        })
        .collect::<Vec<_>>();
    let order = order_sessions_by_priority(&entries, places, now);
    let places = session_places(order.iter().map(|&index| &entries[index]), places, now);
    let rows = order
        .iter()
        .map(|&index| NavigatorRow {
            summary: shown[index],
            pinned: entries[index].pinned,
        })
        .collect::<Vec<_>>();
    let folders_by_project = list
        .projects()
        .iter()
        .map(|project| {
            let folders = project
                .folders
                .iter()
                .map(|folder| SessionFolder {
                    id: folder.id.clone(),
                    name: folder.name.clone(),
                    session_ids: folder.session_ids.clone(),
                })
                .collect();
            (project.cwd.clone(), folders)
        })
        .collect::<HashMap<_, _>>();
    let mut projects = list
        .projects()
        .iter()
        .filter(|project| project.listed && machine.shows(project.env.as_deref()))
        .map(|project| project.cwd.clone())
        .collect::<Vec<_>>();
    projects.sort_by_key(|path| {
        project_order
            .iter()
            .position(|saved| path_key(saved) == path_key(path))
            .unwrap_or(usize::MAX)
    });
    let navigator = build_navigator_sections(&NavigatorInput {
        rows: &rows,
        sessions: &tree,
        priorities: &priorities,
        sort: narrow.sort,
        project,
        bucket,
        folders_by_project: &folders_by_project,
        reminder_ids: list.reminders(),
        projects: &projects,
        loading,
    });
    let counted = rows.clone();
    let collapsed = |project: &str, folder_id: &str| {
        list.projects()
            .iter()
            .filter(|owner| path_key(&owner.cwd) == project)
            .flat_map(|owner| &owner.folders)
            .any(|folder| folder.id == folder_id && folder.collapsed)
    };
    let sections = navigator
        .into_iter()
        .map(|section| {
            let kind = match (section.kind, &section.project, &section.folder_id) {
                (SectionKind::Reminders, ..) => rail::SectionKind::Reminders,
                (SectionKind::Pinned, ..) => rail::SectionKind::Pinned,
                (SectionKind::Project, Some(project), _) => rail::SectionKind::Project {
                    project: project.clone(),
                    mark: list
                        .projects()
                        .iter()
                        .find(|owner| path_key(&owner.cwd) == project)
                        .map(project_mark),
                },
                (SectionKind::Folder, Some(project), Some(folder_id)) => {
                    let owner = list
                        .projects()
                        .iter()
                        .find(|owner| path_key(&owner.cwd) == project);
                    let folder = owner.and_then(|owner| {
                        owner.folders.iter().find(|folder| &folder.id == folder_id)
                    });
                    rail::SectionKind::Folder {
                        project: project.clone(),
                        folder_id: folder_id.clone(),
                        collapsed: collapsed(project, folder_id),
                        mark: owner.map(project_mark),
                        tint: folder.and_then(|folder| {
                            folder_accent(
                                folder.color_index.map(i64::from),
                                folder.custom_color.as_deref(),
                            )
                        }),
                    }
                }
                _ => rail::SectionKind::Flat,
            };
            let cards = section
                .rows
                .iter()
                .map(|&index| {
                    let row = &rows[index];
                    card(
                        row,
                        facts[row.summary.id.as_str()],
                        active == Some(row.summary.id.as_str()),
                        now,
                        clock,
                    )
                })
                .collect();
            Section {
                kind,
                key: section.key,
                title: section
                    .project
                    .as_ref()
                    .and_then(|path| {
                        list.projects()
                            .iter()
                            .find(|owner| path_key(&owner.cwd) == path)
                    })
                    .filter(|_| section.kind == SectionKind::Project)
                    .map_or(section.title, |owner| {
                        resolve_project_appearance(&owner.cwd, owner.look.fields()).label
                    }),
                cards,
            }
        })
        .collect();
    Listing {
        sections,
        order: rows
            .iter()
            .enumerate()
            .map(|(index, row)| (row.summary.id.clone(), index))
            .collect(),
        counts: navigator_counts(&counted, &priorities, &tree),
        priorities,
        places,
    }
}

#[cfg(test)]
mod tests {
    mod roots;
    mod status_tests;
    use minicode_app_client::rules::navigator::StatusBucket;
    use minicode_app_client::rules::session_list::RowIndicatorKind;
    use minicode_connection::minicode_protocol::history::FoldersState;
    use minicode_connection::minicode_protocol::organization::PinsView;
    use serde_json::{Value, json};

    use super::*;
    use minicode_app_client::rules::appearance::{Paint, project_mascot};
    use minicode_connection::minicode_protocol::HarnessId;
    use minicode_platform::date::SystemDateText;

    use crate::sessions::{ProjectLook, ProjectRef};

    fn shown_at(
        list: &SessionList,
        bucket: NavigatorBucket,
        active: Option<&str>,
        now: i64,
    ) -> Listing {
        let filters = SessionSidebarFilters::default();
        narrowed(list, bucket, active, now, plain(&filters))
    }

    fn plain(filters: &SessionSidebarFilters) -> Narrowing<'_> {
        Narrowing {
            filters,
            sort: SessionSort::Priority,
        }
    }

    fn narrowed(
        list: &SessionList,
        bucket: NavigatorBucket,
        active: Option<&str>,
        now: i64,
        narrow: Narrowing,
    ) -> Listing {
        let clock = Clock {
            tz: TimeZone::UTC,
            text: Rc::new(SystemDateText::new(Some("en-US"))),
            format: ClockFormat::TwelveHour,
        };
        listing(
            list,
            View {
                bucket,
                narrow,
                project: None,
                project_order: &[],
                loading: &[],
                machine: &MachineScope::All,
                active,
                held: &Priorities::new(),
                places: &SessionPlaces::new(),
                now,
                clock: &clock,
            },
        )
    }

    fn summary(id: &str, updated_at: i64, extra: Value) -> Value {
        let mut summary = json!({
            "id": id, "projectId": "p", "revision": 1, "status": "idle", "createdAt": 0,
            "updatedAt": updated_at, "title": id, "harness": "claude", "cwd": "/work/p",
            "model": "", "runtimeMode": "supervised"
        });
        summary
            .as_object_mut()
            .expect("object")
            .extend(extra.as_object().expect("extra").clone());
        summary
    }

    fn finished(id: &str, updated_at: i64) -> Value {
        summary(
            id,
            updated_at,
            json!({ "latestTurn": { "runId": format!("{id}-run"), "state": "settled" } }),
        )
    }

    fn world(
        sessions: Vec<Value>,
        folder: &[&str],
        pins: &[&str],
        reminders: &[&str],
    ) -> SessionList {
        let mut list = SessionList::new(vec![ProjectRef {
            id: "p".into(),
            cwd: "/work/p".into(),
            listed: true,
            look: ProjectLook {
                mascot: Some("frog".into()),
                identity: Some(
                    minicode_connection::minicode_protocol::sessions::ProjectIdentity::Mascot,
                ),
                color_index: Some(2),
                ..ProjectLook::default()
            },
        }]);
        list.apply_snapshot(
            "p",
            serde_json::from_value(Value::Array(sessions)).expect("sessions"),
        )
        .expect("snapshot");
        let folders: FoldersState = serde_json::from_value(json!({
            "revision": 1,
            "folders": [{ "id": "f", "projectId": "p", "name": "Review", "collapsed": true, "sort": 0, "colorIndex": 4, "sessionIds": folder }]
        }))
        .expect("folders");
        list.apply_folders("p", folders).expect("folders");
        list.apply_pins(
            "p",
            PinsView {
                project_id: "p".into(),
                session_ids: pins.iter().map(|id| id.to_string()).collect(),
            },
        )
        .expect("pins");
        let reminders = reminders
            .iter()
            .map(|id| {
                serde_json::from_value(json!({
                    "sessionId": id, "dueAt": 1, "firedAt": null, "title": id, "harness": "claude", "cwd": "/work/p"
                }))
                .expect("reminder")
            })
            .collect();
        list.apply_reminders(reminders);
        list
    }

    fn shape(listing: &Listing) -> Vec<(String, Vec<String>)> {
        listing
            .sections
            .iter()
            .map(|section| {
                let ids = section.cards.iter().map(|card| card.id.clone()).collect();
                (section.key.clone(), ids)
            })
            .collect()
    }

    fn narrowing_world() -> SessionList {
        world(
            vec![
                summary("Plan the trip", 30, json!({})),
                summary("Trip notes", 20, json!({ "harness": "codex" })),
                summary("Weekly sync", 10, json!({})),
                summary("Old trip", 40, json!({ "archived": true })),
            ],
            &[],
            &[],
            &[],
        )
    }

    #[test]
    fn filters_keep_archived_rows_only_when_asked_and_hide_unchecked_providers() {
        let list = narrowing_world();
        let archived = SessionSidebarFilters {
            show_archived: true,
            ..SessionSidebarFilters::default()
        };
        let listing = narrowed(&list, NavigatorBucket::All, None, 100, plain(&archived));
        assert_eq!(shape(&listing)[0].1, ["Old trip"]);
        let no_codex = SessionSidebarFilters {
            hidden_harnesses: vec![HarnessId::new("codex")],
            ..SessionSidebarFilters::default()
        };
        let listing = narrowed(&list, NavigatorBucket::All, None, 100, plain(&no_codex));
        assert_eq!(shape(&listing)[0].1, ["Plan the trip", "Weekly sync"]);
    }

    #[test]
    fn equally_recent_rows_order_by_machine_then_id_as_the_sidebars_key_does() {
        let mut list = world(vec![summary("session-2", 10, json!({}))], &[], &[], &[]);
        let remote = r#"["studio","q"]"#;
        list.set_projects(
            Some("studio"),
            vec![ProjectRef {
                id: remote.into(),
                cwd: "remote://studio/work/q".into(),
                listed: true,
                look: ProjectLook::default(),
            }],
        );
        list.apply_snapshot(
            remote,
            serde_json::from_value(json!([summary(
                r#"["studio","session-2"]"#,
                10,
                json!({ "projectId": "q", "cwd": "remote://studio/work/q" })
            )]))
            .expect("remote sessions"),
        )
        .expect("remote snapshot");
        let listing = shown_at(&list, NavigatorBucket::All, None, 100);
        assert_eq!(
            shape(&listing)[0].1,
            ["session-2".to_string(), r#"["studio","session-2"]"#.into()],
            "this machine's row leads another machine's equally recent one"
        );
    }

    #[test]
    fn rows_needing_you_lead_the_list_and_counts_follow_the_buckets() {
        let list = world(
            vec![
                summary("idle-new", 30, json!({})),
                summary(
                    "asks",
                    10,
                    json!({ "needsInput": true, "attention": { "kind": "approval", "title": "Run it?" } }),
                ),
                summary("idle-old", 20, json!({})),
                summary("archived", 40, json!({ "archived": true })),
            ],
            &[],
            &[],
            &[],
        );
        let listing = shown_at(&list, NavigatorBucket::All, None, 100);
        assert_eq!(
            shape(&listing),
            [(
                "priority".to_string(),
                vec!["asks".to_string(), "idle-new".into(), "idle-old".into()]
            )]
        );
        let asks = &listing.sections[0].cards[0];
        assert!(asks.needs_approval);
        assert_eq!(asks.indicator.kind, RowIndicatorKind::Needs);
        assert_eq!(asks.indicator.label.as_deref(), Some("Need approval"));
        assert_eq!(listing.counts.get(StatusBucket::Needs), 1);
        assert_eq!(listing.counts.get(StatusBucket::Idle), 2);
    }

    #[test]
    fn rows_show_display_titles_and_relative_times() {
        const HOUR: i64 = 3_600_000;
        let now = 1_791_000_000_000;
        let list = world(
            vec![
                summary("recent", now - 2 * HOUR, json!({ "title": "claude" })),
                summary(
                    "older",
                    now - 10 * 24 * HOUR,
                    json!({ "title": "claude · Fix the rail" }),
                ),
            ],
            &[],
            &[],
            &[],
        );
        let listing = shown_at(&list, NavigatorBucket::All, None, now);
        let cards = &listing.sections[0].cards;
        let shown = cards
            .iter()
            .map(|card| (card.title.as_str(), card.time.as_str()))
            .collect::<Vec<_>>();
        assert_eq!(shown, [("New session", "2h"), ("Fix the rail", "Sep 23")]);
    }

    #[test]
    fn a_held_priority_keeps_a_row_in_its_shown_group() {
        let list = world(
            vec![
                summary(
                    "asks",
                    10,
                    json!({ "needsInput": true, "attention": { "kind": "approval", "title": "Run it?" } }),
                ),
                summary("idle", 20, json!({})),
            ],
            &[],
            &[],
            &[],
        );
        let live = live_priorities(&list, None);
        assert!(live["asks"] < live["idle"]);
        let held = Priorities::from([("asks".to_string(), live["idle"])]);
        let clock = Clock {
            tz: TimeZone::UTC,
            text: Rc::new(SystemDateText::new(Some("en-US"))),
            format: ClockFormat::TwelveHour,
        };
        let filters = SessionSidebarFilters::default();
        let listing = listing(
            &list,
            View {
                bucket: NavigatorBucket::All,
                narrow: plain(&filters),
                project: None,
                project_order: &[],
                loading: &[],
                machine: &MachineScope::All,
                active: None,
                held: &held,
                places: &SessionPlaces::new(),
                now: 100,
                clock: &clock,
            },
        );
        assert_eq!(shape(&listing)[0].1, ["idle", "asks"]);
    }

    #[test]
    fn the_open_session_is_not_counted_finished_and_shows_its_time() {
        let list = world(vec![finished("done", 10)], &[], &[], &[]);
        let elsewhere = shown_at(&list, NavigatorBucket::All, None, 100);
        assert_eq!(elsewhere.counts.get(StatusBucket::Done), 1);
        assert_eq!(
            elsewhere.sections[0].cards[0].indicator.kind,
            RowIndicatorKind::Unseen
        );
        let open = shown_at(&list, NavigatorBucket::All, Some("done"), 100);
        assert_eq!(open.counts.get(StatusBucket::Done), 0);
        assert_eq!(
            open.sections[0].cards[0].indicator.kind,
            RowIndicatorKind::Time
        );
    }

    #[test]
    fn groups_come_from_the_daemons_reminders_folders_and_pins_with_the_folders_fold() {
        let list = world(
            vec![
                summary("a", 1, json!({})),
                summary("b", 2, json!({})),
                summary("c", 3, json!({})),
                summary("d", 4, json!({})),
            ],
            &["b"],
            &["c"],
            &["a"],
        );
        let listing = shown_at(&list, NavigatorBucket::All, None, 100);
        assert_eq!(
            shape(&listing),
            [
                ("reminders".to_string(), vec!["a".to_string()]),
                ("pinned".to_string(), vec!["c".to_string()]),
                ("folder:/work/p:f".to_string(), vec!["b".to_string()]),
                ("priority".to_string(), vec!["d".to_string()]),
            ]
        );
        assert_eq!(
            listing.sections[2].kind,
            rail::SectionKind::Folder {
                project: "/work/p".into(),
                folder_id: "f".into(),
                collapsed: true,
                mark: Some(rail::ProjectMark::Mascot {
                    mascot: project_mascot("p", Some("frog")),
                    color: Paint::Palette(2),
                }),
                tint: Some(Paint::Palette(4)),
            }
        );
        assert!(listing.sections[1].cards[0].pinned);
    }

    #[test]
    fn a_status_bucket_lists_only_its_rows_flat() {
        let list = world(
            vec![
                summary("idle", 1, json!({})),
                summary(
                    "asks",
                    2,
                    json!({ "needsInput": true, "attention": { "kind": "question", "title": "Which?" } }),
                ),
            ],
            &["asks"],
            &[],
            &[],
        );
        let needs = shown_at(
            &list,
            NavigatorBucket::Status(StatusBucket::Needs),
            None,
            100,
        );
        assert_eq!(
            shape(&needs),
            [("bucket:needs".to_string(), vec!["asks".to_string()])]
        );
    }

    #[test]
    fn a_session_in_a_worktree_stays_in_its_projects_folder() {
        let list = world(
            vec![
                summary("in-worktree", 1, json!({ "cwd": "/work/p/.worktrees/fix" })),
                summary("plain", 2, json!({})),
            ],
            &["in-worktree"],
            &[],
            &[],
        );
        let listing = shown_at(&list, NavigatorBucket::All, None, 100);
        assert_eq!(
            shape(&listing),
            [
                (
                    "folder:/work/p:f".to_string(),
                    vec!["in-worktree".to_string()]
                ),
                ("priority".to_string(), vec!["plain".to_string()]),
            ]
        );
    }
}
