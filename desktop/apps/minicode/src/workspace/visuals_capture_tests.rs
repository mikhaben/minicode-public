use std::path::PathBuf;

use minicode_launch::parity::parse_actions;

use super::feed_send_capture_tests::{STEP, open_served};
use crate::support;

const SETTLE_FRAMES: usize = 6;

const CLEAR_TOASTS: &str = r#"[{"click_label":"Dismiss harness updates"},{"click_label":"Hide: Polish the session sidebar"}]"#;

const CHARTS: [&str; 9] = [
    "visual-stats",
    "visual-meters",
    "visual-bar",
    "visual-grouped",
    "visual-stacked",
    "visual-horizontal",
    "visual-line",
    "visual-area",
    "visual-donut",
];

const OTHERS: [&str; 9] = [
    "visual-callouts",
    "visual-svg",
    "visual-row",
    "visual-unknown",
    "visual-empty",
    "visual-many",
    "mermaid-flowchart",
    "mermaid-sequence",
    "mermaid-state",
];

fn capture(sessions: &[&str]) {
    let out = PathBuf::from(std::env::var("VISUALS_CAPTURE_OUT").expect("capture output"));
    std::fs::create_dir_all(&out).expect("the proof directory");
    let mut strip = open_served(&out, support::serve_fixture("demo", "visuals"));
    let workspace = strip.workspace.clone();
    let window = strip.window;
    strip
        .capture
        .replay(
            "clear toasts",
            parse_actions(CLEAR_TOASTS).expect("toast actions"),
        )
        .expect("the demo toasts dismiss");
    for session in sessions {
        strip
            .capture
            .app()
            .update_window(window, |_, window, cx| {
                workspace.update(cx, |workspace, cx| workspace.open_id(session, window, cx));
            })
            .expect("the capture window is open");
        for _ in 0..SETTLE_FRAMES {
            strip.frame(STEP);
        }
        strip.save(session);
    }
}

#[test]
#[ignore = "off-screen frames of every visual chart block from the mock server's visuals fixture; set VISUALS_CAPTURE_OUT to a scratch directory"]
fn capture_visual_numbers_and_charts() {
    capture(&CHARTS);
}

#[test]
#[ignore = "off-screen frames of the other visual blocks and every Mermaid kind from the mock server's visuals fixture; set VISUALS_CAPTURE_OUT to a scratch directory"]
fn capture_visual_callouts_drawings_rows_and_mermaid_kinds() {
    capture(&OTHERS);
}

const UNREACHABLE: &str = "mock-remote";
const SETTLE_LIMIT: usize = 200;

fn settle_until(
    strip: &mut super::feed_send_capture_tests::Strip,
    label: &str,
    ready: impl Fn(&super::Workspace) -> bool,
) {
    let workspace = strip.workspace.clone();
    let window = strip.window;
    for _ in 0..SETTLE_LIMIT {
        let done = strip
            .capture
            .app()
            .update_window(window, |_, _, cx| ready(workspace.read(cx)))
            .expect("the capture window is open");
        if done {
            return;
        }
        strip.frame(STEP);
    }
    panic!("{label} did not happen within {SETTLE_LIMIT} frames");
}

#[test]
#[ignore = "off-screen frame of the rail holding an unreachable machine's dimmed rows after its link drops; set VISUALS_CAPTURE_OUT to a scratch directory"]
fn capture_an_unreachable_machines_rows_dimmed_in_the_rail() {
    use minicode_connection::minicode_protocol::remote::{MachineIdParams, MachinesDisconnect};
    let out = PathBuf::from(std::env::var("VISUALS_CAPTURE_OUT").expect("capture output"));
    std::fs::create_dir_all(&out).expect("the proof directory");
    let server = support::serve("demo");
    let runtime = minicode_connection::runtime().expect("a control runtime");
    let control = support::mock_fault::FaultControl::open(runtime.handle(), &server);
    let mut strip = open_served(&out, server);
    strip
        .capture
        .replay(
            "clear toasts",
            parse_actions(CLEAR_TOASTS).expect("toast actions"),
        )
        .expect("the demo toasts dismiss");
    let shows_remote = |workspace: &super::Workspace| {
        workspace
            .sessions
            .rows()
            .any(|row| crate::scope::unscoped(&row.id).0.as_deref() == Some(UNREACHABLE))
    };
    settle_until(
        &mut strip,
        "the remote machine's rows arrive",
        |workspace| shows_remote(workspace) && workspace.remotes.contains_key(UNREACHABLE),
    );
    let workspace = strip.workspace.clone();
    strip
        .capture
        .app()
        .update_window(strip.window, |_, _, cx| {
            workspace.update(cx, |workspace, cx| {
                workspace.pick_scope(
                    crate::scope::MachineScope::One(Some(UNREACHABLE.into())),
                    cx,
                )
            })
        })
        .expect("the capture window is open");
    for _ in 0..SETTLE_FRAMES {
        strip.frame(STEP);
    }
    strip.save("reachable-machine-rail");
    control.call::<MachinesDisconnect>(MachineIdParams {
        id: "machine-gateway".into(),
    });
    settle_until(&mut strip, "the machine becomes unreachable", |workspace| {
        shows_remote(workspace) && workspace.machine_unreachable(Some(UNREACHABLE))
    });
    for _ in 0..SETTLE_FRAMES {
        strip.frame(STEP);
    }
    strip.save("unreachable-machine-rail");
}

#[test]
#[ignore = "off-screen multi-machine presentation; set VISUALS_CAPTURE_OUT to a scratch directory"]
fn capture_multi_machine_repository_groups_and_new_chat() {
    use crate::rail::{Item, SectionKind};
    use minicode_app_client::rules::navigator::SessionSort;
    let out = PathBuf::from(std::env::var("VISUALS_CAPTURE_OUT").expect("capture output"));
    std::fs::create_dir_all(&out).expect("proof directory");
    let mut strip = open_served(&out, support::serve("demo"));
    strip
        .capture
        .replay(
            "clear toasts",
            parse_actions(CLEAR_TOASTS).expect("actions"),
        )
        .expect("toasts dismiss");
    settle_until(&mut strip, "both machines have sessions", |workspace| {
        [None, Some(UNREACHABLE)].iter().all(|env| {
            workspace
                .sessions
                .projects()
                .iter()
                .any(|project| project.env.as_deref() == *env && !project.rows.is_empty())
        })
    });
    let workspace = strip.workspace.clone();
    let (local, remote, remote_session) = strip
        .capture
        .app()
        .update_window(strip.window, |_, _, cx| {
            workspace.update(cx, |workspace, cx| {
                let members = [None, Some(UNREACHABLE)].map(|env| {
                    let project = workspace
                        .sessions
                        .projects()
                        .iter()
                        .find(|project| project.env.as_deref() == env && !project.rows.is_empty())
                        .expect("fixture project");
                    (project.cwd.clone(), project.rows[0].id.clone())
                });
                for (path, _) in &members {
                    workspace
                        .sessions
                        .repository_keys
                        .insert(path.clone(), "synthetic.invalid/owner/shared".into());
                }
                workspace.set_session_sort(SessionSort::Project, cx);
                (
                    members[0].0.clone(),
                    members[1].0.clone(),
                    members[1].1.clone(),
                )
            })
        })
        .expect("capture window");
    for _ in 0..SETTLE_FRAMES {
        strip.frame(STEP);
    }
    strip.capture.app().update_window(strip.window, |_, _, cx| {
        let workspace = workspace.read(cx);
        let headers = workspace.rail_items.iter().filter(|item| matches!(&item.item, Item::Header { kind: SectionKind::Project { project, .. }, .. } if project == &local || project == &remote)).count();
        assert_eq!(headers, 1, "one repository header with merging enabled");
    }).expect("capture window");
    strip.save("merged-machine-project");
    strip
        .capture
        .app()
        .update_window(strip.window, |_, window, cx| {
            workspace.update(cx, |workspace, cx| {
                workspace.open_id(&remote_session, window, cx)
            });
        })
        .expect("capture window");
    for _ in 0..SETTLE_FRAMES {
        strip.frame(STEP);
    }
    strip.save("remote-machine-tab");
    strip
        .capture
        .app()
        .update_window(strip.window, |_, window, cx| {
            workspace.update(cx, |workspace, cx| {
                workspace
                    .settings
                    .set(crate::listing::repositories::GROUP_ACROSS_MACHINES, "false")
                    .expect("device preference");
                workspace.refresh_rail(cx);
                workspace.new_session(None, window, cx);
            });
        })
        .expect("capture window");
    for _ in 0..SETTLE_FRAMES {
        strip.frame(STEP);
    }
    strip.capture.app().update_window(strip.window, |_, _, cx| {
        let workspace = workspace.read(cx);
        let headers = workspace.rail_items.iter().filter(|item| matches!(&item.item, Item::Header { kind: SectionKind::Project { project, .. }, .. } if project == &local || project == &remote)).count();
        assert_eq!(headers, 2, "the stored toggle restores physical headers");
    }).expect("capture window");
    strip.save("separate-machines-new-chat");
}

#[test]
#[ignore = "off-screen frames of the local machine's low and full disk notices; set VISUALS_CAPTURE_OUT to a scratch directory"]
fn capture_low_and_full_disk_notices() {
    use minicode_connection::minicode_protocol::backend::{MachineStorage, StorageLevel};
    const GIB: u64 = 1 << 30;
    let out = PathBuf::from(std::env::var("VISUALS_CAPTURE_OUT").expect("capture output"));
    std::fs::create_dir_all(&out).expect("proof directory");
    let mut strip = open_served(&out, support::serve("demo"));
    strip
        .capture
        .replay(
            "clear toasts",
            parse_actions(CLEAR_TOASTS).expect("actions"),
        )
        .expect("toasts dismiss");
    settle_until(&mut strip, "the local machine is identified", |workspace| {
        workspace.environment_id.is_some()
    });
    let workspace = strip.workspace.clone();
    for (name, level, available) in [
        ("disk-low", StorageLevel::Low, 18 * GIB),
        ("disk-full", StorageLevel::Critical, GIB + 4 * GIB / 10),
    ] {
        strip
            .capture
            .app()
            .update_window(strip.window, |_, _, cx| {
                workspace.update(cx, |workspace, cx| {
                    let machine = workspace.environment_id.clone().expect("identified");
                    let storage = MachineStorage {
                        level,
                        available_bytes: available,
                        total_bytes: 926 * GIB,
                        low_bytes: 25 * GIB,
                        critical_bytes: 2 * GIB,
                    };
                    workspace.note_storage(&machine, "capture-boot".into(), Some(storage), cx);
                })
            })
            .expect("capture window");
        for _ in 0..SETTLE_FRAMES {
            strip.frame(STEP);
        }
        strip.save(name);
    }
}

#[test]
#[ignore = "off-screen frame of a hovered idle rail row whose Archive button sits on the row's vertical centre; set VISUALS_CAPTURE_OUT to a scratch directory"]
fn capture_a_hovered_rows_archive_button_on_its_centre() {
    use crate::rail::Item;
    use gpui::{Modifiers, MouseMoveEvent, PlatformInput, px};
    use minicode_app_client::rules::session_list::RowIndicatorKind;
    use minicode_ui::locator::{Find, find};
    let out = PathBuf::from(std::env::var("VISUALS_CAPTURE_OUT").expect("capture output"));
    std::fs::create_dir_all(&out).expect("proof directory");
    let mut strip = open_served(&out, support::serve("demo"));
    strip
        .capture
        .replay(
            "clear toasts",
            parse_actions(CLEAR_TOASTS).expect("actions"),
        )
        .expect("toasts dismiss");
    let single_line_idle = |item: &crate::rail::RailItem| match &item.item {
        Item::Session(card)
            if card.indicator.kind == RowIndicatorKind::Time
                && card.linked.is_none()
                && card.branch.is_none()
                && !card.automation =>
        {
            Some((
                crate::rail::selector(&item.key),
                card.label.clone(),
                format!("Archive {}", card.title),
            ))
        }
        _ => None,
    };
    settle_until(&mut strip, "an idle row is listed", |workspace| {
        workspace
            .rail_items
            .iter()
            .any(|item| single_line_idle(item).is_some())
    });
    for _ in 0..SETTLE_FRAMES {
        strip.frame(STEP);
    }
    let workspace = strip.workspace.clone();
    let window = strip.window;
    let rows = strip
        .capture
        .app()
        .update_window(window, |_, _, cx| {
            workspace
                .read(cx)
                .rail_items
                .iter()
                .filter_map(single_line_idle)
                .collect::<Vec<_>>()
        })
        .expect("capture window");
    strip
        .capture
        .app()
        .update(minicode_ui::locator::start_locating);
    let located = strip
        .capture
        .app()
        .update_window(window, |_, window, cx| {
            minicode_ui::locator::fresh_frame(window, cx)
        })
        .expect("capture window");
    let (row_label, archive_label, archive) = rows
        .into_iter()
        .find_map(|(selector, row, archive)| {
            find(&located, &Find::Id(format!("{selector}-archive")), None)
                .map(|found| (row, archive, found.bounds))
        })
        .expect("a drawn idle row has an Archive button");
    strip
        .capture
        .app()
        .update_window(window, |_, window, cx| {
            window.dispatch_event(
                PlatformInput::MouseMove(MouseMoveEvent {
                    position: archive.center(),
                    pressed_button: None,
                    modifiers: Modifiers::none(),
                }),
                cx,
            );
        })
        .expect("capture window");
    for _ in 0..SETTLE_FRAMES {
        strip.frame(STEP);
    }
    let row = strip
        .capture
        .app()
        .update_window(window, |_, window, cx| {
            let hover = minicode_ui::theme(cx).fill_subtle;
            let scale = window.scale_factor();
            window
                .painted_quads()
                .iter()
                .filter(|quad| quad.background.as_solid() == Some(hover))
                .map(|quad| quad.bounds.map(|edge| px(edge.0 / scale)))
                .find(|bounds| bounds.contains(&archive.center()))
        })
        .expect("capture window")
        .expect("the hovered row paints its fill under Archive");
    let offset = archive.center().y - row.center().y;
    eprintln!(
        "{row_label}: row {row:?} centre {:?}, {archive_label} {archive:?} centre {:?}, offset {offset:?}",
        row.center().y,
        archive.center().y
    );
    assert!(
        offset.abs() <= px(0.5),
        "{archive_label} must sit on its row's vertical centre, off by {offset:?}"
    );
    strip.save("hovered-row-archive");
}
