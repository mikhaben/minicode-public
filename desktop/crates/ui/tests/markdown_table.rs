use std::rc::Rc;
use std::sync::Arc;

use gpui::{
    Bounds, Context, IntoElement, ParentElement, Pixels, Render, Styled, TestAppContext,
    VisualTestContext, Window, div, px,
};
use minicode_markdown::{Document, TopBlock};
use minicode_theme::{DEFAULT_APPEARANCE, derive_theme};
use minicode_ui::document::pieces;
use minicode_ui::markdown::{Markdown, MarkdownLook, Piece};

const LONG: &str = "Follow up on an agent by starting its next turn when it is idle or steering the turn it is running, and say what changed since it last reported";

struct Host {
    width: f32,
    parts: Vec<(Vec<Arc<TopBlock>>, Option<Piece>)>,
    look: Rc<MarkdownLook>,
}

impl Render for Host {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div()
            .w(px(self.width))
            .flex()
            .flex_col()
            .children(self.parts.iter().enumerate().map(|(at, (blocks, piece))| {
                Markdown::new(format!("table-{at}"), blocks.clone(), self.look.clone())
                    .piece(piece.clone())
            }))
    }
}

fn mount<'a>(text: &str, width: f32, cx: &'a mut TestAppContext) -> &'a mut VisualTestContext {
    let top = Document::with_hard_breaks(text).blocks()[0].clone();
    let parts = pieces(&top)
        .into_iter()
        .map(|(block, piece)| (vec![block], piece))
        .collect();
    let look = Rc::new(MarkdownLook::minicode(
        &derive_theme(&DEFAULT_APPEARANCE),
        "Menlo",
    ));
    let (_, cx) = cx.add_window_view(|_, _| Host { width, parts, look });
    cx.run_until_parked();
    cx
}

fn cell(cx: &mut VisualTestContext, row: usize, column: usize) -> Bounds<Pixels> {
    cx.debug_bounds(Box::leak(
        format!("table-cell-{row}:{column}").into_boxed_str(),
    ))
    .unwrap_or_else(|| panic!("cell {row}:{column} is drawn"))
}

fn commands(rows: &[(&str, &str)]) -> String {
    let body = rows
        .iter()
        .map(|(command, does)| format!("| `{command}` | {does} |"))
        .collect::<Vec<_>>()
        .join("\n");
    format!("| Command | What it does |\n| --- | --- |\n{body}")
}

#[gpui::test]
fn a_short_command_column_takes_its_content_width_and_the_description_the_rest(
    cx: &mut TestAppContext,
) {
    let text = commands(&[
        ("whoami", "Who"),
        ("sessions unarchive", "Bring them back"),
        ("sessions send", LONG),
    ]);
    let cx = mount(&text, 900., cx);
    let (command, does) = (cell(cx, 1, 0), cell(cx, 1, 1));
    assert!(
        command.size.width * 3. < does.size.width,
        "the commands column {command:?} leaves the descriptions {does:?} the room"
    );
    assert!(
        does.right() <= px(900.),
        "the descriptions {does:?} end inside the table"
    );
    for row in 0..=3 {
        assert_eq!(
            cell(cx, row, 0).size.width,
            command.size.width,
            "row {row} lines its column up"
        );
    }
    assert_eq!(
        cell(cx, 2, 0).size.height,
        cell(cx, 1, 0).size.height,
        "the longest command stays on one line"
    );
    assert!(
        cell(cx, 3, 1).size.height > cell(cx, 1, 1).size.height,
        "the long description wraps instead"
    );
}

#[gpui::test]
fn two_long_columns_share_the_width_and_neither_is_squeezed_out(cx: &mut TestAppContext) {
    let text = format!("| Before | After |\n| --- | --- |\n| {LONG} | {LONG} {LONG} |");
    let cx = mount(&text, 600., cx);
    let (before, after) = (cell(cx, 1, 0), cell(cx, 1, 1));
    let table = before.size.width + after.size.width;
    assert!(
        before.size.width > table * 0.25 && after.size.width > table * 0.25,
        "both long columns keep a fair share: {before:?} {after:?}"
    );
    assert!(
        after.size.width > before.size.width,
        "the longer column gets more"
    );
}

#[gpui::test]
fn every_piece_of_a_long_table_lines_its_columns_up_with_the_first(cx: &mut TestAppContext) {
    let mut rows: Vec<(&str, &str)> = vec![("whoami", "Who"); 24];
    rows.push(("sessions unarchive --all", "Bring them back"));
    let cx = mount(&commands(&rows), 900., cx);
    let first = cell(cx, 1, 0);
    let last = cell(cx, 25, 0);
    assert_eq!(
        last.size.width, first.size.width,
        "a command in the last piece widens the column in every piece"
    );
    assert_eq!(
        last.size.height, first.size.height,
        "and still fits on one line"
    );
}

#[gpui::test]
fn a_table_narrower_than_its_longest_words_keeps_every_column_visible(cx: &mut TestAppContext) {
    let text = commands(&[("sessions-unarchive-everything-now", LONG)]);
    let cx = mount(&text, 160., cx);
    for column in 0..2 {
        let drawn = cell(cx, 1, column);
        assert!(
            drawn.size.width >= px(47.5),
            "column {column} keeps a usable width: {drawn:?}"
        );
        assert!(
            drawn.right() <= px(160.),
            "column {column} is drawn inside the table: {drawn:?}"
        );
    }
}
