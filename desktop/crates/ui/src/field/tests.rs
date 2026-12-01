use gpui::{TextRun, blue, red, white};

use super::element::styled_runs;
use super::*;

fn base(len: usize) -> TextRun {
    TextRun {
        len,
        font: gpui::font("Inter"),
        color: white(),
        background_color: None,
        underline: None,
        strikethrough: None,
    }
}

fn shape(runs: &[TextRun]) -> Vec<(usize, Hsla, bool)> {
    runs.iter()
        .map(|run| (run.len, run.color, run.underline.is_some()))
        .collect()
}

#[test]
fn highlights_colour_their_utf16_ranges_and_marked_text_is_underlined() {
    let mut text = FieldText::new("😀 /plan @a.rs".into(), Selection::caret(0));
    let highlights = [
        Highlight {
            range: 3..8,
            color: red(),
        },
        Highlight {
            range: 9..14,
            color: blue(),
        },
    ];
    let runs = styled_runs(&text, &highlights, base(text.text().len()));
    assert_eq!(
        shape(&runs),
        vec![
            (5, white(), false),
            (5, red(), false),
            (1, white(), false),
            (5, blue(), false)
        ]
    );
    text.set_selection(Selection::caret(14));
    text.replace_and_mark_text_in_range(None, "x", None);
    let runs = styled_runs(&text, &highlights, base(text.text().len()));
    assert_eq!(
        runs.last().map(|run| (run.len, run.underline.is_some())),
        Some((1, true))
    );
}

#[test]
fn a_stale_highlight_past_the_end_is_clamped() {
    let text = FieldText::new("ab".into(), Selection::caret(0));
    let runs = styled_runs(
        &text,
        &[Highlight {
            range: 1..40,
            color: red(),
        }],
        base(2),
    );
    assert_eq!(shape(&runs), vec![(1, white(), false), (1, red(), false)]);
}
