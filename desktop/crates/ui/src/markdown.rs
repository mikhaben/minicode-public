use crate::type_scale::{TextStep, TypeScaled};
use std::cell::RefCell;
use std::rc::Rc;
use std::sync::Arc;
use std::time::Instant;

use gpui::{
    AnyElement, App, Bounds, ElementId, Font, FontStyle, FontWeight, Global, Hsla,
    InteractiveElement, IntoElement, ParentElement, Pixels, RenderOnce, Rgba, Role, SharedString,
    StatefulInteractiveElement, StrikethroughStyle, Styled, StyledText, TextGap, TextLayout,
    TextRun, TextSize, UnderlineStyle, Window, WrappedLineLayout, canvas, div, fill, point,
    prelude::FluentBuilder, px, relative, size,
};
use minicode_markdown::{Alert, Block, CodeFence, Inline, ListItem, TopBlock, split_alert};
use minicode_syntax::{CodeHighlighter, Rgb};
use minicode_theme::{MiniTokens, RADIUS_DESKTOP, Theme};

use crate::a11y::Named;
use crate::code_block::{
    COPIED_FOR, CodeChrome, CodePath, CopyButton, CopyButtonLook, GutterLook, line_numbers,
};
use crate::file_icon::file_type_icon;
use crate::icon::{Icon, LucideIcon};
use crate::locator::{Target, locator};
use crate::scrollbar::ScrollbarColors;
use crate::text_selection::{Fragments, Selection, wrap};

mod blocks;
mod code_scroll;
pub use code_scroll::CodeScrolls;
mod find;
mod link_controls;
mod link_status;
use find::{ColoredMarks, InlineFind};
pub use link_controls::{TextLinkSpan, text_links, web_text_links};
pub use link_status::{LinkReferences, LinkStatus, LinkTone};
pub mod images;
mod links;
pub use links::linked_prose;
mod looks;
mod pieces;
mod table;
pub use pieces::Piece;
#[cfg(any(test, feature = "testing"))]
mod paint_probe;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Spacing {
    pub top: Pixels,
    pub bottom: Pixels,
}

impl Spacing {
    pub const fn new(top: f32, bottom: f32) -> Self {
        Self {
            top: px(top),
            bottom: px(bottom),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct HeadingLook {
    pub size: TextStep,
    pub line_height: Pixels,
    pub spacing: Spacing,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CopyLook {
    pub height: Pixels,
    pub padding_x: Pixels,
    pub gap: Pixels,
    pub fill: Hsla,
    pub hover_fill: Hsla,
    pub ink: Hsla,
    pub text_size: TextStep,
    pub weight: FontWeight,
    pub glyph: Pixels,
    pub row_padding: Pixels,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum CodeFrame {
    Pill(CopyLook),
    Chrome(CodeChrome),
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CodeLook {
    pub fill: Hsla,
    pub ring: Hsla,
    pub radius: Pixels,
    pub padding_left: Pixels,
    pub padding_right: Pixels,
    pub padding_top: Pixels,
    pub padding_bottom: Pixels,
    pub text_size: TextStep,
    pub line_height: Pixels,
    pub spacing: Spacing,
    pub frame: CodeFrame,
    pub plain_fence_grammar: Option<&'static str>,
    pub diagrams: bool,
    pub bar: ScrollbarColors,
}

const PLAIN_FENCES: [&str; 4] = ["text", "plaintext", "txt", ""];

#[derive(Default)]
struct CodeHighlights(CodeHighlighter, crate::mermaid::Diagrams);

impl Global for CodeHighlights {}

fn code_runs(
    look: &CodeLook,
    highlighter: &mut CodeHighlighter,
    font: Font,
    language: Option<&str>,
    code: &str,
) -> Vec<TextRun> {
    let fence = language.unwrap_or("");
    let grammar = match look.plain_fence_grammar {
        Some(grammar) if PLAIN_FENCES.contains(&fence.to_lowercase().as_str()) => grammar,
        _ => fence,
    };
    #[cfg(any(test, feature = "testing"))]
    let started = std::time::Instant::now();
    let highlighted = highlighter.highlight(grammar, code);
    #[cfg(any(test, feature = "testing"))]
    {
        gpui::frame_stats::count("highlight lookups");
        gpui::frame_stats::add("highlight input bytes", code.len() as u32);
        gpui::frame_stats::add("highlight spans", highlighted.spans().len() as u32);
        gpui::frame_stats::add("highlight lookup us", started.elapsed().as_micros() as u32);
    }
    highlighted
        .github_dark_runs()
        .iter()
        .map(|run| {
            let color = shiki_color(run.style.color);
            let mut font = font.clone();
            if run.style.bold {
                font.weight = FontWeight::BOLD;
            }
            if run.style.italic {
                font.style = FontStyle::Italic;
            }
            TextRun {
                len: run.range.len(),
                font,
                color,
                background_color: None,
                underline: run.style.underline.then_some(UnderlineStyle {
                    thickness: px(1.),
                    color: Some(color),
                    wavy: false,
                }),
                strikethrough: run.style.strikethrough.then_some(StrikethroughStyle {
                    thickness: px(1.),
                    color: Some(color),
                }),
            }
        })
        .collect()
}

fn shiki_color(color: Rgb) -> Hsla {
    Rgba {
        r: f32::from(color.r) / 255.,
        g: f32::from(color.g) / 255.,
        b: f32::from(color.b) / 255.,
        a: 1.,
    }
    .into()
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TableLook {
    pub ring: Hsla,
    pub rule: Hsla,
    pub radius: Pixels,
    pub fill: Option<Hsla>,
    pub cell_padding_x: Pixels,
    pub cell_padding_y: Pixels,
    pub text_size: TextStep,
    pub line_height: Pixels,
    pub header_size: TextStep,
    pub header_ink: Hsla,
    pub header_weight: FontWeight,
    pub header_fill: Option<Hsla>,
    pub spacing: Spacing,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct QuoteLook {
    pub bar: Hsla,
    pub bar_width: Pixels,
    pub padding_left: Pixels,
    pub ink: Hsla,
    pub italic: bool,
    pub spacing: Spacing,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CheckLook {
    pub fill: Hsla,
    pub ring: Hsla,
    pub checked_fill: Hsla,
    pub check_ink: Hsla,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct AlertLook {
    pub note: Hsla,
    pub tip: Hsla,
    pub important: Hsla,
    pub warning: Hsla,
    pub caution: Hsla,
    pub surface: Hsla,
    pub radius: Pixels,
    pub padding: Pixels,
    pub title_gap: Pixels,
    pub icon_size: Pixels,
    pub spacing: Spacing,
}

fn alert_glyph(alert: Alert) -> LucideIcon {
    match alert {
        Alert::Note => LucideIcon::Info,
        Alert::Tip => LucideIcon::Sparkles,
        Alert::Important => LucideIcon::CircleAlert,
        Alert::Warning => LucideIcon::TriangleAlert,
        Alert::Caution => LucideIcon::OctagonAlert,
    }
}

impl AlertLook {
    fn color(&self, alert: Alert) -> Hsla {
        match alert {
            Alert::Note => self.note,
            Alert::Tip => self.tip,
            Alert::Important => self.important,
            Alert::Warning => self.warning,
            Alert::Caution => self.caution,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum InlineCodeHeight {
    Box(Pixels),
    Glyphs { pad_y: Pixels },
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct InlineCodeLook {
    pub em: f32,
    pub atomic: bool,
    pub fill: Hsla,
    pub pad_x: Pixels,
    pub radius: Pixels,
    pub height: InlineCodeHeight,
}

#[derive(Clone, Debug, PartialEq)]
pub struct MarkdownLook {
    pub text_size: TextStep,
    pub line_height: Pixels,
    pub ink: Hsla,
    pub strong_weight: FontWeight,
    pub link: Hsla,
    pub link_underline: bool,
    pub mono_family: SharedString,
    pub inline_code: InlineCodeLook,
    pub paragraph: Spacing,
    pub headings: [HeadingLook; 6],
    pub heading_weight: FontWeight,
    pub heading_ink: Hsla,
    pub list_indent: Pixels,
    pub list: Spacing,
    pub item_padding_y: Pixels,
    pub marker_ink: Hsla,
    pub quote: QuoteLook,
    pub rule: Hsla,
    pub rule_spacing: Spacing,
    pub code: CodeLook,
    pub table: TableLook,
    pub check: CheckLook,
    pub alerts: Option<AlertLook>,
}

pub fn inline_code_rects(
    layout: &TextLayout,
    range: &std::ops::Range<usize>,
    chip: &InlineCodeLook,
    code: GlyphMetrics,
) -> Vec<Bounds<Pixels>> {
    let line_height = layout.line_height();
    let bounds = layout.bounds();
    let mut line_top = bounds.top();
    let mut line_start = 0;
    for line in layout.line_layouts() {
        let line_end = line_start + line.len();
        if range.start <= line_end {
            let local = range.start - line_start..range.end.min(line_end) - line_start;
            return chip_rows(
                &line,
                local,
                line_top,
                bounds.left(),
                line_height,
                chip,
                code,
            );
        }
        line_top += line_height * (line.wrap_boundaries.len() + 1);
        line_start = line_end + 1;
    }
    Vec::new()
}

fn chip_rows(
    line: &WrappedLineLayout,
    range: std::ops::Range<usize>,
    line_top: Pixels,
    left: Pixels,
    line_height: Pixels,
    chip: &InlineCodeLook,
    code: GlyphMetrics,
) -> Vec<Bounds<Pixels>> {
    let glyphs = &line.unwrapped_layout;
    let (start, end) = (
        glyphs.x_for_index(range.start) - chip.pad_x,
        glyphs.x_for_index(range.end),
    );
    let edges: Vec<Pixels> = line
        .wrap_boundaries
        .iter()
        .map(|boundary| {
            glyphs.runs[boundary.run_ix].glyphs[boundary.glyph_ix]
                .position
                .x
        })
        .collect();
    let row_starts = std::iter::once(Pixels::ZERO).chain(edges.iter().copied());
    let row_ends = edges.iter().copied().chain(std::iter::once(glyphs.width));
    let baseline = (line_height - glyphs.ascent - glyphs.descent) / 2. + glyphs.ascent;
    let height = match chip.height {
        InlineCodeHeight::Box(height) => height,
        InlineCodeHeight::Glyphs { pad_y } => code.ascent + code.descent + pad_y * 2.,
    };
    let top = baseline - code.ascent - (height - code.ascent - code.descent) / 2.;
    row_starts
        .zip(row_ends)
        .enumerate()
        .filter_map(|(row, (row_start, row_end))| {
            let (from, to) = (start.max(row_start), end.min(row_end));
            (to > from).then(|| {
                Bounds::new(
                    point(left + from - row_start, line_top + line_height * row + top),
                    size(to - from, height),
                )
            })
        })
        .collect()
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct GlyphMetrics {
    pub ascent: Pixels,
    pub descent: Pixels,
}

impl GlyphMetrics {
    pub fn of(font: &Font, size: Pixels, window: &Window) -> Self {
        let system = window.text_system();
        let id = system.resolve_font(font);
        Self {
            ascent: system.ascent(id, size),
            descent: system.descent(id, size).abs(),
        }
    }
}

pub(crate) fn mix(color: Hsla, share: f32, base: Hsla) -> Hsla {
    let (color, base) = (color.to_rgb(), base.to_rgb());
    let channel = |a: f32, b: f32| a * share + b * (1. - share);
    gpui::Rgba {
        r: channel(color.r, base.r),
        g: channel(color.g, base.g),
        b: channel(color.b, base.b),
        a: channel(color.a, base.a),
    }
    .into()
}

type LinkHandler = Rc<dyn Fn(&str, &mut Window, &mut App)>;
type PathHandler = Rc<dyn Fn(&CodePath, &mut Window, &mut App)>;
type PathMenuHandler = Rc<dyn Fn(&CodePath, gpui::Point<Pixels>, &mut Window, &mut App)>;
type LinkMenuHandler = Rc<dyn Fn(&str, gpui::Point<Pixels>, &mut Window, &mut App)>;
type ImageHandler = Rc<dyn Fn(&Inline, Pixels) -> ImageContent>;

pub enum ImageContent {
    Element(AnyElement),
    Alt { title: Option<String> },
}

#[derive(Clone, Default)]
struct Handlers {
    link: Option<LinkHandler>,
    path_menu: Option<PathMenuHandler>,
    link_menu: Option<LinkMenuHandler>,
    web_context_menu: bool,
    copy: Option<LinkHandler>,
    code_path: Option<PathHandler>,
    inline_code_path: Option<PathHandler>,
    file_root: links::LinkRoot,
    image: Option<ImageHandler>,
    references: Option<Rc<dyn LinkReferences>>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct FindMarks {
    pub query: String,
    pub matched: Hsla,
    pub current: Option<(Hsla, Rc<std::cell::Cell<bool>>)>,
}

impl FindMarks {
    pub fn colored(&self, text: &str) -> Vec<(std::ops::Range<usize>, Hsla)> {
        find_ranges(text, &self.query)
            .into_iter()
            .map(|range| {
                let color = match &self.current {
                    Some((current, unclaimed)) if unclaimed.get() => {
                        unclaimed.set(false);
                        *current
                    }
                    _ => self.matched,
                };
                (range, color)
            })
            .collect()
    }
}

pub fn find_marked(text: impl Into<SharedString>, marks: Option<&FindMarks>) -> StyledText {
    let text = text.into();
    let highlights = marks
        .map(|marks| marks.colored(&text))
        .unwrap_or_default()
        .into_iter()
        .map(|(range, color)| {
            (
                range,
                gpui::HighlightStyle {
                    background_color: Some(color),
                    ..Default::default()
                },
            )
        })
        .collect::<Vec<_>>();
    StyledText::new(text).with_highlights(highlights)
}

pub type FindMatcher = Rc<dyn Fn(&str) -> Vec<std::ops::Range<usize>>>;

pub fn marked_texts(block: &Block, look: &MarkdownLook) -> Vec<String> {
    marked_texts_with_image_policy(block, look, None)
}

pub fn marked_texts_with_images(
    block: &Block,
    look: &MarkdownLook,
    visible_alt: &dyn Fn(&Inline) -> bool,
) -> Vec<String> {
    marked_texts_with_image_policy(block, look, Some(visible_alt))
}

fn shown_inline_text(inlines: &[Inline], visible_alt: impl Fn(usize) -> bool) -> String {
    let mut text = String::new();
    for (index, inline) in inlines.iter().enumerate() {
        if inline.image.is_none() {
            text.push_str(&inline.text);
        } else if visible_alt(index) {
            text.push_str(inline.text.trim());
        }
    }
    text
}

fn marked_texts_with_image_policy(
    block: &Block,
    look: &MarkdownLook,
    visible_alt: Option<&dyn Fn(&Inline) -> bool>,
) -> Vec<String> {
    fn inline_text(
        inlines: &[Inline],
        visible_alt: Option<&dyn Fn(&Inline) -> bool>,
    ) -> Vec<String> {
        let Some(visible_alt) = visible_alt else {
            return vec![inlines.iter().map(|inline| inline.text.as_str()).collect()];
        };
        vec![shown_inline_text(inlines, |index| {
            visible_alt(&inlines[index])
        })]
    }
    fn walk(
        block: &Block,
        look: &MarkdownLook,
        visible_alt: Option<&dyn Fn(&Inline) -> bool>,
        texts: &mut Vec<String>,
    ) {
        let blocks = |blocks: &[Block], texts: &mut Vec<String>| {
            for block in blocks {
                walk(block, look, visible_alt, texts);
            }
        };
        match block {
            Block::Paragraph(inlines) | Block::Heading { inlines, .. } => {
                texts.extend(inline_text(inlines, visible_alt))
            }
            Block::Quote(quoted) => match (&look.alerts, split_alert(quoted)) {
                (Some(_), Some((_, rest))) => blocks(&rest, texts),
                _ => blocks(quoted, texts),
            },
            Block::List { items, .. } => {
                for item in items {
                    blocks(&item.blocks, texts);
                }
            }
            Block::Table { header, rows, .. } => {
                let columns = header
                    .len()
                    .max(rows.iter().map(Vec::len).max().unwrap_or(0));
                for cells in std::iter::once(header).chain(rows) {
                    for column in 0..columns {
                        texts.extend(
                            cells
                                .get(column)
                                .map(|cell| inline_text(cell, visible_alt))
                                .unwrap_or_else(|| vec![String::new()]),
                        );
                    }
                }
            }
            Block::Footnote { blocks: inner, .. } => blocks(inner, texts),
            Block::Code { .. } | Block::Rule | Block::Html(_) | Block::Math(_) => {}
        }
    }
    let mut texts = Vec::new();
    walk(block, look, visible_alt, &mut texts);
    texts
}

pub fn find_ranges(text: &str, query: &str) -> Vec<std::ops::Range<usize>> {
    let needle = query.trim().to_lowercase();
    if needle.is_empty() {
        return Vec::new();
    }
    let lower = text.to_lowercase();
    if lower.len() != text.len() {
        return text
            .match_indices(query.trim())
            .map(|(at, found)| at..at + found.len())
            .collect();
    }
    lower
        .match_indices(&needle)
        .map(|(at, found)| at..at + found.len())
        .collect()
}

pub fn mark_runs(runs: Vec<TextRun>, marks: &[(std::ops::Range<usize>, Hsla)]) -> Vec<TextRun> {
    if marks.is_empty() {
        return runs;
    }
    let mut cuts: Vec<usize> = marks
        .iter()
        .flat_map(|(range, _)| [range.start, range.end])
        .collect();
    cuts.sort_unstable();
    cuts.dedup();
    let mut marked = Vec::with_capacity(runs.len() + cuts.len());
    let mut start = 0;
    for run in runs {
        let end = start + run.len;
        let mut piece = start;
        for cut in cuts
            .iter()
            .copied()
            .filter(|cut| *cut > start && *cut < end)
            .chain([end])
        {
            let background = marks
                .iter()
                .find(|(range, _)| range.start <= piece && cut <= range.end)
                .map(|(_, color)| *color);
            marked.push(TextRun {
                len: cut - piece,
                background_color: background.or(run.background_color),
                ..run.clone()
            });
            piece = cut;
        }
        start = end;
    }
    marked
}

#[derive(IntoElement)]
pub struct Markdown {
    id: ElementId,
    blocks: Vec<Arc<TopBlock>>,
    look: Rc<MarkdownLook>,
    handlers: Handlers,
    links: links::LinkRoot,
    marks: Option<FindMarks>,
    matcher: Option<FindMatcher>,
    current_match: usize,
    selection: Option<(Selection, SharedString)>,
    piece: Option<Piece>,
    code_scrolls: Option<CodeScrolls>,
}

impl Markdown {
    pub fn on_image(mut self, handler: impl Fn(&Inline, Pixels) -> ImageContent + 'static) -> Self {
        self.handlers.image = Some(Rc::new(handler));
        self
    }

    pub fn new(
        id: impl Into<ElementId>,
        blocks: Vec<Arc<TopBlock>>,
        look: Rc<MarkdownLook>,
    ) -> Self {
        Self {
            id: id.into(),
            blocks,
            look,
            handlers: Handlers::default(),
            links: links::LinkRoot::default(),
            marks: None,
            matcher: None,
            current_match: 0,
            selection: None,
            piece: None,
            code_scrolls: None,
        }
    }

    pub fn piece(mut self, piece: Option<Piece>) -> Self {
        self.piece = piece;
        self
    }

    pub fn selectable(mut self, selection: Selection, scope: impl Into<SharedString>) -> Self {
        self.selection = Some((selection, scope.into()));
        self
    }

    pub fn find_with(mut self, matcher: FindMatcher) -> Self {
        self.matcher = Some(matcher);
        self
    }

    pub fn current_match(mut self, index: usize) -> Self {
        self.current_match = index;
        self
    }

    pub fn find(mut self, marks: Option<FindMarks>) -> Self {
        self.marks = marks;
        self
    }

    pub fn link_root(mut self, cwd: Option<&str>, home: Option<&str>) -> Self {
        self.links = links::LinkRoot {
            cwd: cwd.map(str::to_owned),
            home: home.map(str::to_owned),
        };
        self
    }

    pub fn link_references(mut self, references: Rc<dyn LinkReferences>) -> Self {
        self.handlers.references = Some(references);
        self
    }

    pub fn on_link(mut self, handler: impl Fn(&str, &mut Window, &mut App) + 'static) -> Self {
        self.handlers.link = Some(Rc::new(handler));
        self
    }

    pub fn on_copy(mut self, handler: impl Fn(&str, &mut Window, &mut App) + 'static) -> Self {
        self.handlers.copy = Some(Rc::new(handler));
        self
    }

    pub fn on_code_path(
        mut self,
        handler: impl Fn(&CodePath, &mut Window, &mut App) + 'static,
    ) -> Self {
        self.handlers.code_path = Some(Rc::new(handler));
        self
    }

    pub fn on_path_menu(
        mut self,
        handler: impl Fn(&CodePath, gpui::Point<Pixels>, &mut Window, &mut App) + 'static,
    ) -> Self {
        self.handlers.path_menu = Some(Rc::new(handler));
        self
    }

    pub fn on_inline_code_path(
        mut self,
        handler: impl Fn(&CodePath, &mut Window, &mut App) + 'static,
    ) -> Self {
        self.handlers.inline_code_path = Some(Rc::new(handler));
        self
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum CopyResult {
    Copied,
    Failed,
}

#[derive(Default)]
struct CopyPillState {
    result: Option<(CopyResult, Instant)>,
}

#[derive(IntoElement)]
struct CopyPill {
    id: ElementId,
    code: String,
    language: Option<SharedString>,
    look: CopyLook,
    handler: Option<LinkHandler>,
}

fn landed_on_clipboard(code: &str, cx: &App) -> bool {
    cx.read_from_clipboard()
        .and_then(|item| item.text())
        .is_some_and(|text| text == code)
}

impl RenderOnce for CopyPill {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let state = window.use_keyed_state(self.id.clone(), cx, |_, _| CopyPillState::default());
        let now = cx.background_executor().now();
        let result = state
            .read(cx)
            .result
            .filter(|(_, until)| now < *until)
            .map(|(result, _)| result);
        let label: SharedString = match result {
            Some(CopyResult::Copied) => "Copied".into(),
            Some(CopyResult::Failed) => "Copy failed".into(),
            None => self.language.unwrap_or_else(|| "Copy".into()),
        };
        let selector = match result {
            Some(CopyResult::Copied) => "markdown-copy-copied",
            Some(CopyResult::Failed) => "markdown-copy-failed",
            None => "markdown-copy",
        };
        let spoken: SharedString = if result.is_none() {
            "Copy code".into()
        } else {
            label.clone()
        };
        let look = self.look;
        let glyph = if result == Some(CopyResult::Copied) {
            LucideIcon::Check
        } else {
            LucideIcon::Copy
        };
        let (code, handler) = (self.code, self.handler);
        div()
            .id(self.id.clone())
            .debug_selector(move || selector.into())
            .named(Role::Button, spoken.clone())
            .children(locator(
                cx,
                Target::Press,
                Some(self.id.to_string().into()),
                spoken,
            ))
            .flex()
            .items_center()
            .gap(look.gap)
            .h(look.height)
            .px(look.padding_x)
            .rounded_full()
            .bg(look.fill)
            .hover(move |pill| pill.bg(look.hover_fill))
            .text_color(look.ink)
            .text_step(look.text_size)
            .font_weight(look.weight)
            .child(label)
            .child(Icon::new(glyph, look.glyph, look.ink))
            .when_some(handler, |pill, handler| {
                pill.cursor_pointer().on_click(move |_, window, cx| {
                    handler(&code, window, cx);
                    let result = if landed_on_clipboard(&code, cx) {
                        CopyResult::Copied
                    } else {
                        CopyResult::Failed
                    };
                    let until = cx.background_executor().now() + COPIED_FOR;
                    state.update(cx, |state, cx| {
                        state.result = Some((result, until));
                        cx.notify();
                    });
                    let restore = state.clone();
                    cx.spawn(async move |cx| {
                        cx.background_executor().timer(COPIED_FOR).await;
                        restore.update(cx, |_, cx| cx.notify());
                    })
                    .detach();
                })
            })
    }
}

pub fn collapsed_gaps(spacings: &[Spacing]) -> Vec<Pixels> {
    spacings
        .iter()
        .enumerate()
        .map(|(index, spacing)| match index.checked_sub(1) {
            None => Pixels::ZERO,
            Some(before) => spacings[before].bottom.max(spacing.top),
        })
        .collect()
}

struct Context<'a> {
    look: &'a MarkdownLook,
    handlers: &'a Handlers,
    window: &'a Window,
    drawing: crate::mermaid::Drawing,
    highlights: RefCell<&'a mut CodeHighlights>,
    marks: Option<&'a FindMarks>,
    matcher: Option<&'a FindMatcher>,
    current_in: std::cell::Cell<Option<usize>>,
    inline_find: RefCell<Option<InlineFind>>,
    fragments: Option<Fragments>,
    piece: std::cell::Cell<Option<Piece>>,
    markdown_id: ElementId,
    scrolls: CodeScrolls,
    fences: std::cell::Cell<usize>,
}

impl RenderOnce for Markdown {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let look = self.look.clone();
        let handlers = self.handlers.followed(&self.links);
        let scrolls = self.code_scrolls.clone().unwrap_or_else(|| {
            let key = ElementId::NamedChild(Arc::new(self.id.clone()), "code-scrolls".into());
            window
                .use_keyed_state(key, cx, |_, _| CodeScrolls::default())
                .read(cx)
                .clone()
        });
        let context = Context {
            look: &look,
            handlers: &handlers,
            window,
            drawing: crate::mermaid::Drawing::of(cx),
            highlights: RefCell::new(cx.default_global::<CodeHighlights>()),
            marks: self.marks.as_ref(),
            matcher: self.matcher.as_ref(),
            current_in: std::cell::Cell::new(
                self.marks
                    .as_ref()
                    .and_then(|marks| marks.current.as_ref())
                    .map(|_| self.current_match),
            ),
            inline_find: RefCell::new(None),
            fragments: self
                .selection
                .as_ref()
                .map(|(selection, scope)| Fragments::new(selection, scope.clone())),
            piece: std::cell::Cell::new(self.piece.clone()),
            markdown_id: self.id.clone(),
            scrolls,
            fences: std::cell::Cell::new(0),
        };
        let spacings: Vec<Spacing> = self
            .blocks
            .iter()
            .map(|top| look.spacing(&top.block))
            .collect();
        let mut gaps = collapsed_gaps(&spacings);
        if self
            .blocks
            .first()
            .is_some_and(|top| matches!(top.block, Block::Heading { .. }))
        {
            gaps[0] = spacings[0].top;
        }
        div()
            .id(self.id.clone())
            .flex()
            .flex_col()
            .min_w_0()
            .text_step(look.text_size)
            .line_height(look.line_height)
            .text_color(look.ink)
            .map(|root| match &self.selection {
                Some((selection, scope)) => selection.root(root, scope.clone()),
                None => root,
            })
            .children(
                self.blocks
                    .iter()
                    .zip(gaps)
                    .enumerate()
                    .map(|(index, (top, gap))| {
                        let id = ElementId::NamedInteger("markdown-block".into(), top.id.0);
                        div()
                            .debug_selector(move || format!("markdown-block-{index}"))
                            .mt(gap)
                            .child(context.block(id, &top.block))
                    }),
            )
    }
}

#[cfg(test)]
mod tests {
    use gpui::{Font, Hsla, font};
    use minicode_syntax::{CodeHighlighter, CodeTheme, highlight};
    use minicode_theme::{DEFAULT_APPEARANCE, MiniMode, derive_theme, minibot_tokens};

    use super::{CodeLook, MarkdownLook, code_runs, shiki_color};

    fn minicode() -> CodeLook {
        MarkdownLook::minicode(&derive_theme(&DEFAULT_APPEARANCE), "Mono").code
    }

    fn minibot() -> CodeLook {
        MarkdownLook::minibot(&minibot_tokens(MiniMode::Night)).code
    }

    fn mono() -> Font {
        font("Mono")
    }

    fn colors(look: &CodeLook, language: Option<&str>, code: &str) -> Vec<(usize, Hsla)> {
        let mut highlighter = CodeHighlighter::default();
        code_runs(look, &mut highlighter, mono(), language, code)
            .into_iter()
            .map(|run| (run.len, run.color))
            .collect()
    }

    fn plain() -> Hsla {
        shiki_color(CodeTheme::github_dark().plain().color)
    }

    #[test]
    fn runs_cover_the_code_with_github_dark_colors() {
        let code = "fn main() {\n    let s = \"hi\";\n}";
        let runs = colors(&minicode(), Some("rust"), code);
        assert_eq!(runs.iter().map(|(len, _)| len).sum::<usize>(), code.len());
        let shiki: Vec<(usize, Hsla)> = CodeTheme::github_dark()
            .runs(&highlight("rust", code))
            .into_iter()
            .map(|run| (run.range.len(), shiki_color(run.style.color)))
            .collect();
        assert_eq!(runs, shiki);
        assert!(runs.iter().any(|(_, color)| *color != plain()));
    }

    #[test]
    fn minicode_colors_a_plain_or_untagged_fence_as_javascript() {
        let code = "let total = 42 // \"done\"";
        let javascript = colors(&minicode(), Some("js"), code);
        assert!(javascript.len() > 1);
        for fence in [None, Some(""), Some("text"), Some("TXT"), Some("plaintext")] {
            assert_eq!(colors(&minicode(), fence, code), javascript, "{fence:?}");
        }
    }

    #[test]
    fn minibot_leaves_a_plain_or_untagged_fence_plain() {
        let code = "let total = 42 // \"done\"";
        for fence in [None, Some("text")] {
            assert_eq!(
                colors(&minibot(), fence, code),
                [(code.len(), plain())],
                "{fence:?}"
            );
        }
    }
}
