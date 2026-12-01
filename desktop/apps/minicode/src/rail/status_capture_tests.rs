use std::cell::RefCell;
use std::rc::Rc;

use gpui::frame_stats;
use minicode_app_client::rules::session_list::{SessionRowStatus, session_row_indicator};
use minicode_launch::headless::Capture;

use super::indicator::status_ink;
use super::*;

const ROW: f32 = 28.;
const COLUMN: f32 = 160.;
const INSET: f32 = 8.;
const ROWS: [(SessionRowStatus, u32); 7] = [
    (SessionRowStatus::Working, 0),
    (SessionRowStatus::Working, 3),
    (SessionRowStatus::Sending, 0),
    (SessionRowStatus::Background, 0),
    (SessionRowStatus::Unseen, 0),
    (SessionRowStatus::Failed, 0),
    (SessionRowStatus::Needs, 0),
];

fn cell(column: usize, row: usize) -> gpui::Bounds<Pixels> {
    gpui::Bounds::new(
        gpui::point(
            px(INSET + column as f32 * COLUMN),
            px(INSET + row as f32 * ROW),
        ),
        gpui::size(px(COLUMN), px(ROW)),
    )
}

fn row_card(row: usize) -> Card {
    let (status, agents) = ROWS[row];
    Card {
        id: format!("r{row}"),
        title: "Row".into(),
        label: "Row".into(),
        time: "2h".into(),
        updated_at: 0,
        pinned: false,
        archived: false,
        indicator: session_row_indicator(status, agents, false),
        agents,
        needs_approval: status == SessionRowStatus::Needs,
        done: false,
        linked: None,
        branch: None,
        automation: false,
        draft: false,
        cwd: "/synthetic".into(),
        unread_at: None,
    }
}

struct StatusSheet;

impl gpui::Render for StatusSheet {
    fn render(&mut self, _: &mut Window, cx: &mut gpui::Context<Self>) -> impl IntoElement {
        let theme = *minicode_ui::theme(cx);
        let cells = OrbFamily::ALL
            .into_iter()
            .enumerate()
            .flat_map(|(column, family)| (0..ROWS.len()).map(move |row| (column, family, row)));
        div()
            .size_full()
            .relative()
            .bg(theme.bg)
            .children(cells.map(|(column, family, row)| {
                let at = cell(column, row);
                div()
                    .absolute()
                    .left(at.left())
                    .top(at.top())
                    .h(at.size.height)
                    .flex()
                    .items_center()
                    .child(indicator(
                        format!("{column}-{row}"),
                        &row_card(row),
                        false,
                        family,
                        &theme,
                    ))
            }))
            .children(
                [false, true]
                    .into_iter()
                    .enumerate()
                    .map(|(column, vivid)| {
                        let place = cell(column, ROWS.len());
                        div().absolute().left(place.left()).top(place.top()).child(
                            super::header::project_counts(
                                &format!("counts-{column}"),
                                ProjectCounts {
                                    needs: 2,
                                    working: 2,
                                    failed: 1,
                                    done: 1,
                                    latest: RowIndicatorKind::Needs,
                                },
                                &theme,
                                vivid,
                            ),
                        )
                    }),
            )
    }
}

#[test]
fn vivid_status_words_draw_flat_in_their_status_ink_in_every_family() {
    let root = tempfile::tempdir().expect("isolated settings");
    let glyphs = Rc::new(RefCell::new(Vec::new()));
    frame_stats::enable();
    frame_stats::observe_draws({
        let glyphs = glyphs.clone();
        move |scene, _, scale, _, _| {
            *glyphs.borrow_mut() = scene
                .monochrome_sprites
                .iter()
                .filter(|sprite| !frame_stats::is_svg_tile(sprite.tile))
                .map(|sprite| {
                    let center = sprite.bounds.center();
                    (
                        gpui::point(px(center.x.0 / scale), px(center.y.0 / scale)),
                        sprite.color,
                    )
                })
                .collect::<Vec<_>>();
        }
    });
    let mut capture = Capture::new(minicode_ui::IconAssets);
    capture.app().update(|cx| {
        crate::settings::runtime::init(root.path(), cx);
        minicode_ui::screenshot::enter_capture_mode(cx);
        let mut prefs = cx
            .try_global::<crate::settings::appearance::Preferences>()
            .cloned()
            .unwrap_or_default();
        prefs.vivid_status = true;
        prefs.apply(cx);
    });
    capture.open(gpui::WindowAppearance::Dark, |_, _| StatusSheet);
    capture.settle("vivid status words");
    frame_stats::stop_observing_draws();
    if let Some(out) = std::env::var_os("RAIL_STATUS_OUT") {
        let out = std::path::PathBuf::from(out);
        std::fs::create_dir_all(&out).expect("capture directory");
        capture.save_png(&out.join("rail-status-words.png"));
    }
    let theme = capture.app().update(|cx| *minicode_ui::theme(cx));
    let glyphs = glyphs.borrow();
    let mut wrong = Vec::new();
    for (column, family) in OrbFamily::ALL.into_iter().enumerate() {
        for (row, (status, agents)) in ROWS.into_iter().enumerate() {
            let bounds = cell(column, row);
            let inks: Vec<gpui::Hsla> = glyphs
                .iter()
                .filter(|(center, _)| bounds.contains(center))
                .map(|(_, ink)| *ink)
                .collect();
            let expected = match status {
                SessionRowStatus::Working
                | SessionRowStatus::Sending
                | SessionRowStatus::Background => theme.working,
                SessionRowStatus::Unseen => theme.done,
                SessionRowStatus::Failed => theme.failed,
                SessionRowStatus::Needs => theme.needs,
                _ => panic!("the status sheet lists active status words"),
            };
            if inks.is_empty() || inks.iter().any(|ink| *ink != expected) {
                wrong.push(format!(
                    "{family:?} {status:?} with {agents} agents: expected {expected:?}, drew {inks:?}"
                ));
            }
        }
    }
    assert_eq!(
        status_ink(RowIndicatorKind::Working, &theme, true),
        status_ink(RowIndicatorKind::Sending, &theme, true),
        "Working and Sending share one blue"
    );
    assert!(
        wrong.is_empty(),
        "status words must draw in one flat status ink:\n{}",
        wrong.join("\n")
    );
}
