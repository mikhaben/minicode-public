mod other;

use std::collections::{HashMap, HashSet};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use gpui::{
    AnyElement, App, Context, Entity, EventEmitter, FocusHandle, Focusable, FontWeight,
    KeyDownEvent, Pixels, Render, Role, ScrollHandle, SharedString, Subscription, Task, Window,
    div, prelude::*, px, relative,
};
use minicode_app_client::rules::questions::{
    QuestionAnswer, QuestionPageMove, QuestionPages, WRITTEN_ANSWER_MAX_CHARS,
    choose_question_option, continue_question_page, display_options, is_custom_selection,
    previous_question_page, question_page, skip_question_page, write_question_answer,
};
use minicode_app_client::rules::skills::SlashKind;
use minicode_connection::minicode_protocol::sessions::{PendingQuestion, UserQuestion};
use minicode_theme::{OPACITY, RADIUS_DESKTOP, Theme};
use minicode_ui::a11y::Named;
use minicode_ui::draft_files::DraftFile;
use minicode_ui::field::{Field, FieldEvent, FieldKind, Selection};
use minicode_ui::focus::{self, Reachable};
use minicode_ui::icon::{HugeIcon, Icon};
use minicode_ui::mask::{edge_fade, scroll_edges};
use minicode_ui::popover::AnchorSlot;
use minicode_ui::redraw::redraw_next_frame;
use minicode_ui::theme::theme;
use minicode_ui::tooltip::tooltip;
use minicode_ui::type_scale::{PX_11, PX_12, PX_13, TextStep, TypeScaled};

pub const QUESTION_FORM: &str = "question-form";
pub const QUESTION_SKIP: &str = "question-skip";
pub const QUESTION_BACK: &str = "question-back";
pub const QUESTION_CONTINUE: &str = "question-continue";
pub const QUESTION_TIMER: &str = "question-timer";
pub const OTHER_ANSWER: &str = "Other answer";
pub use other::{
    ATTACH_FILES, QUESTION_ATTACH, QUESTION_LIMIT, QUESTION_OTHER_FIELD, reply_without_files,
    upload_answer,
};
const FALLBACK_TITLE: &str = "Question";
const SKIP: &str = "Skip";
const BACK: &str = "Back";
const CONTINUE: &str = "Continue";
const SELECT_ALL: &str = "Select all that apply";
const PLACEHOLDER: &str = "Type your answer";
const OPTIONAL: &str = "Optional question";
const KEEP_OPEN_HINT: &str = "Interact to keep this question open.";
const PANE_SHARE: f32 = 0.8;
const MIN_CAP: f32 = 180.;
const OTHER_MAX_HEIGHT: f32 = 160.;
const LIST_FADE: f32 = 16.;
const OPTIONAL_AFTER_MS: i64 = 60_000;
const SHORTCUTS: usize = 9;
const SNUG: f32 = 1.375;
const OUTER_PAD: f32 = 6.;
const FROM_BELOW: f32 = 6.;
const CARD_PAD_X: f32 = 12.;
const CARD_PAD_Y: f32 = 10.;
const HEADER_GAP: f32 = 6.;
const HEADER_ICON: f32 = 14.;
const ICON_STROKE: f32 = 1.75;
const SMALL_TEXT: TextStep = PX_11;
const BUTTON_HEIGHT: f32 = 24.;
const SKIP_PAD: f32 = 6.;
const BACK_PAD: f32 = 8.;
const CONTINUE_PAD: f32 = 10.;
const FIELDS_TOP: f32 = 8.;
const PROMPT_TEXT: TextStep = PX_13;
const NOTE_TOP: f32 = 2.;
const LIST_TOP: f32 = 6.;
const LIST_GAP: f32 = 4.;
const OPTION_GAP: f32 = 8.;
const OPTION_PAD_X: f32 = 8.;
const OPTION_PAD_Y: f32 = 6.;
const LABEL_TEXT: TextStep = PX_12;
const MARK: f32 = 14.;
const MARK_TOP: f32 = 2.;
const CHECK: f32 = 10.;
const CHECK_STROKE: f32 = 2.5;
const KEPT_LINES: usize = 4;
const ANSWER_PAD: f32 = 8.;
const FOOTER_TOP: f32 = 10.;
const FOOTER_GAP: f32 = 8.;
const RING_OFFSET: f32 = 1.;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Reveal {
    Idle,
    Changed,
    Measure,
}

#[derive(Clone, Debug)]
pub enum QuestionFormEvent {
    Answer(QuestionAnswer<DraftFile>),
    KeepOpen,
    OpenPhoto(DraftFile),
}

pub struct QuestionForm {
    prompt: PendingQuestion,
    pages: QuestionPages<DraftFile>,
    file_notice: Option<String>,
    pub(crate) local_files: bool,
    file_drops_hosted: bool,
    slash_kinds: HashMap<String, SlashKind>,
    mention_labels: HashSet<String>,
    edges: (bool, bool),
    reveal: Reveal,
    pending: bool,
    disabled: bool,
    highlighted: usize,
    opened: bool,
    options: Vec<FocusHandle>,
    other: Entity<Field>,
    list: ScrollHandle,
    pane: AnchorSlot,
    dock: AnchorSlot,
    card: AnchorSlot,
    cap: Option<Pixels>,
    from: Option<RequestFrom>,
    _ticking: Option<Task<()>>,
    _other_events: Subscription,
}

impl EventEmitter<QuestionFormEvent> for QuestionForm {}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RequestFrom {
    pub label: String,
}

pub fn request_from(from: &RequestFrom, theme: &Theme) -> gpui::Div {
    div()
        .flex()
        .min_w_0()
        .items_center()
        .text_step(SMALL_TEXT)
        .text_color(theme.text_tertiary)
        .child(div().min_w_0().truncate().child(from.label.clone()))
}

impl Focusable for QuestionForm {
    fn focus_handle(&self, cx: &App) -> FocusHandle {
        self.other.focus_handle(cx)
    }
}

pub fn now_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |since| since.as_millis() as i64)
}

pub fn timer_words(auto_resolve_at: i64, now: i64) -> String {
    let left = auto_resolve_at - now;
    if left > OPTIONAL_AFTER_MS {
        return OPTIONAL.to_owned();
    }
    let seconds = (left.max(0) as f64 / 1000.).ceil() as i64;
    format!("Continues without an answer in {seconds}s")
}

pub fn limit_words(length: usize) -> String {
    format!(
        "{} of {} characters. Shorten it to continue.",
        grouped(length),
        grouped(WRITTEN_ANSWER_MAX_CHARS)
    )
}

fn grouped(value: usize) -> String {
    let digits = value.to_string();
    let mut out = String::new();
    for (index, digit) in digits.chars().enumerate() {
        if index > 0 && (digits.len() - index).is_multiple_of(3) {
            out.push(',');
        }
        out.push(digit);
    }
    out
}

pub fn pane_cap(pane: f32, below: f32) -> Option<f32> {
    let free = pane - below;
    (free > 0.).then(|| MIN_CAP.max((free * PANE_SHARE).floor()))
}

fn title(prompt: &PendingQuestion, question: &UserQuestion) -> String {
    [question.header.as_deref(), prompt.title.as_deref()]
        .into_iter()
        .flatten()
        .map(str::trim)
        .find(|text| !text.is_empty())
        .unwrap_or(FALLBACK_TITLE)
        .to_owned()
}

impl QuestionForm {
    pub fn new(
        prompt: PendingQuestion,
        pane: AnchorSlot,
        dock: AnchorSlot,
        cx: &mut Context<Self>,
    ) -> Self {
        let other = cx.new(|cx| {
            let mut field = Field::new(FieldKind::MultiLine, cx);
            field.set_label(OTHER_ANSWER);
            field.set_placeholder(PLACEHOLDER, cx);
            field.set_height_range(px(other::OTHER_LINE), px(OTHER_MAX_HEIGHT), cx);
            field
        });
        let other_events = cx.subscribe(&other, |form: &mut Self, field, event, cx| match event {
            FieldEvent::Changed => {
                let text = field.read(cx).text().to_owned();
                form.write(&text, cx);
            }
            FieldEvent::Submit => form.advance(true, cx),
            FieldEvent::SubmitSecondary => {}
        });
        let mut form = Self {
            prompt,
            pages: QuestionPages::default(),
            file_notice: None,
            local_files: false,
            file_drops_hosted: false,
            slash_kinds: HashMap::new(),
            mention_labels: HashSet::new(),
            edges: (false, false),
            reveal: Reveal::Idle,
            pending: false,
            disabled: false,
            highlighted: 0,
            opened: false,
            options: Vec::new(),
            other,
            list: ScrollHandle::new(),
            pane,
            dock,
            card: AnchorSlot::default(),
            cap: None,
            from: None,
            _ticking: None,
            _other_events: other_events,
        };
        form.start_page(cx);
        form.tick(cx);
        form
    }

    pub fn prompt(&self) -> &PendingQuestion {
        &self.prompt
    }

    pub fn pages(&self) -> &QuestionPages<DraftFile> {
        &self.pages
    }

    pub fn scroll_edges(&self) -> (bool, bool) {
        self.edges
    }

    pub fn file_notice(&self) -> Option<&str> {
        self.file_notice.as_deref()
    }

    pub fn other_answer(&self) -> &Entity<Field> {
        &self.other
    }

    pub fn set_prompt(&mut self, prompt: PendingQuestion, cx: &mut Context<Self>) {
        let fresh = prompt.request_id != self.prompt.request_id;
        let ticks = prompt.auto_resolve_at != self.prompt.auto_resolve_at;
        self.prompt = prompt;
        if fresh {
            self.pages = QuestionPages::default();
            self.start_page(cx);
        }
        if fresh || ticks {
            self.tick(cx);
        }
        cx.notify();
    }

    pub fn set_from(&mut self, from: Option<RequestFrom>, cx: &mut Context<Self>) {
        if self.from != from {
            self.from = from;
            cx.notify();
        }
    }

    pub fn set_pending(&mut self, pending: bool, cx: &mut Context<Self>) {
        self.pending = pending;
        cx.notify();
    }

    fn tick(&mut self, cx: &mut Context<Self>) {
        self._ticking = self.prompt.auto_resolve_at.map(|_| {
            cx.spawn(async move |form, cx| {
                loop {
                    cx.background_executor().timer(Duration::from_secs(1)).await;
                    if form.update(cx, |_, cx| cx.notify()).is_err() {
                        return;
                    }
                }
            })
        });
    }

    fn current(&self) -> Option<&UserQuestion> {
        question_page(&self.prompt.questions, &self.pages).question
    }

    fn start_page(&mut self, cx: &mut Context<Self>) {
        let Some(question) = self.current().cloned() else {
            return;
        };
        let options = display_options(&question);
        let chosen = self.pages.answers.get(&question.id);
        self.highlighted = options
            .iter()
            .position(|option| chosen.is_some_and(|chosen| chosen.contains(&option.id)))
            .unwrap_or(0);
        self.opened = false;
        self.file_notice = None;
        self.options = options.iter().map(|_| cx.focus_handle()).collect();
        let text = self
            .pages
            .custom
            .get(&question.id)
            .cloned()
            .unwrap_or_default();
        self.other.update(cx, |field, cx| field.set_text(text, cx));
        self.mark_tokens(cx);
    }

    fn write(&mut self, text: &str, cx: &mut Context<Self>) {
        if self.disabled {
            return;
        }
        let Some(question) = self.current().cloned() else {
            return;
        };
        if self.pages.custom.get(&question.id).map(String::as_str) == Some(text) {
            return;
        }
        self.pages = write_question_answer(&self.pages, &question, text);
        self.file_notice = None;
        self.mark_tokens(cx);
        self.reveal_other();
        self.interact(cx);
        cx.notify();
    }

    fn choose(&mut self, index: usize, window: &mut Window, cx: &mut Context<Self>) {
        if self.disabled {
            return;
        }
        let Some(question) = self.current().cloned() else {
            return;
        };
        let Some(option) = display_options(&question).into_iter().nth(index) else {
            return;
        };
        let chosen = self
            .pages
            .answers
            .get(&question.id)
            .is_some_and(|chosen| chosen.contains(&option.id));
        let opens = is_custom_selection(&question, &option.id) && !chosen;
        self.highlighted = index;
        self.pages = choose_question_option(&self.pages, &question, &option.id);
        self.discard_hidden_other_reads(&question);
        if opens {
            self.opened = true;
            self.reveal_other();
            let field = self.other.focus_handle(cx);
            window.focus(&field, cx);
            let end = self.other.read(cx).text().encode_utf16().count();
            self.other
                .update(cx, |field, cx| field.select(Selection::caret(end), cx));
        }
        cx.notify();
    }

    fn highlight(&mut self, index: usize, window: &mut Window, cx: &mut Context<Self>) {
        if self.disabled {
            return;
        }
        self.highlighted = index;
        self.list.scroll_to_item(index);
        if let Some(handle) = self.options.get(index) {
            window.focus(handle, cx);
        }
        cx.notify();
    }

    fn advance(&mut self, answered: bool, cx: &mut Context<Self>) {
        if self.disabled {
            return;
        }
        if answered && !self.ready() {
            return;
        }
        let questions = &self.prompt.questions;
        let moved = if answered {
            continue_question_page(questions, &self.pages)
        } else {
            skip_question_page(questions, &self.pages)
        };
        match moved {
            QuestionPageMove::Reply(reply) => {
                if !self.pending {
                    cx.emit(QuestionFormEvent::Answer(reply));
                }
            }
            QuestionPageMove::Pages(next) => {
                self.pages = next;
                self.start_page(cx);
            }
        }
        cx.notify();
    }

    fn back(&mut self, cx: &mut Context<Self>) {
        if self.disabled {
            return;
        }
        self.discard_other_reads();
        self.pages = previous_question_page(&self.prompt.questions, &self.pages);
        self.start_page(cx);
        cx.notify();
    }

    fn option_key(
        &mut self,
        index: usize,
        count: usize,
        event: &KeyDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let modifiers = event.keystroke.modifiers;
        if modifiers.alt || modifiers.control || modifiers.platform {
            return;
        }
        match event.keystroke.key.as_str() {
            "down" => self.highlight((index + 1) % count, window, cx),
            "up" => self.highlight((index + count - 1) % count, window, cx),
            "home" => self.highlight(0, window, cx),
            "end" => self.highlight(count - 1, window, cx),
            "enter" | "space" => self.choose(index, window, cx),
            key => {
                let Some(shortcut) = key
                    .parse::<usize>()
                    .ok()
                    .filter(|digit| (1..=count.min(SHORTCUTS)).contains(digit))
                else {
                    return;
                };
                self.highlight(shortcut - 1, window, cx);
                self.choose(shortcut - 1, window, cx);
            }
        }
        cx.stop_propagation();
    }

    fn follow_cap(&mut self, window: &Window) -> Option<Pixels> {
        let (pane, dock, card) = (
            self.pane.bounds()?,
            self.dock.bounds()?,
            self.card.bounds()?,
        );
        let below = (dock.bottom() - card.bottom()) + (pane.bottom() - dock.bottom()).max(px(0.));
        if let Some(cap) = pane_cap(f32::from(pane.size.height), f32::from(below)).map(px)
            && self.cap != Some(cap)
        {
            self.cap = Some(cap);
            redraw_next_frame(window);
        }
        self.cap
    }

    fn small_button(
        &self,
        id: &'static str,
        label: &'static str,
        pad: f32,
        theme: &Theme,
    ) -> gpui::Stateful<gpui::Div> {
        let (hover, hover_ink) = (theme.fill_control, theme.text);
        div()
            .id(id)
            .debug_selector(move || id.to_owned())
            .named(Role::Button, label)
            .flex()
            .flex_none()
            .items_center()
            .h(px(BUTTON_HEIGHT))
            .px(px(pad))
            .rounded(RADIUS_DESKTOP.sm)
            .text_step(SMALL_TEXT)
            .text_color(theme.text_tertiary)
            .when(!self.disabled, |button| {
                button
                    .cursor_pointer()
                    .reachable(focus::minicode_outline(theme))
                    .hover(move |button| button.bg(hover).text_color(hover_ink))
            })
            .child(label)
    }

    fn render_header(
        &self,
        question: &UserQuestion,
        theme: &Theme,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let page = question_page(&self.prompt.questions, &self.pages);
        div()
            .flex()
            .flex_none()
            .items_center()
            .gap(px(HEADER_GAP))
            .child(
                Icon::new(HugeIcon::MessageSquare, px(HEADER_ICON), theme.needs)
                    .stroke(ICON_STROKE),
            )
            .child(
                div()
                    .min_w_0()
                    .flex_1()
                    .truncate()
                    .text_step(SMALL_TEXT)
                    .text_color(theme.text_tertiary)
                    .child(title(&self.prompt, question)),
            )
            .children((page.total > 1).then(|| {
                div()
                    .flex_none()
                    .text_step(SMALL_TEXT)
                    .text_color(theme.text_faint)
                    .child(format!("{} of {}", page.index + 1, page.total))
            }))
            .child(
                self.small_button(QUESTION_SKIP, SKIP, SKIP_PAD, theme)
                    .when(!self.disabled, |button| {
                        button.on_click(cx.listener(|form, _, _, cx| form.advance(false, cx)))
                    }),
            )
    }

    fn render_options(
        &mut self,
        question: &UserQuestion,
        theme: &Theme,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let options = display_options(question);
        let count = options.len();
        let chosen = self
            .pages
            .answers
            .get(&question.id)
            .cloned()
            .unwrap_or_default();
        let custom = self
            .pages
            .custom
            .get(&question.id)
            .map(|text| text.trim().to_owned())
            .unwrap_or_default();
        let has_files = !self.current_files(question).is_empty();
        let rows = options.into_iter().enumerate().map(|(index, option)| {
            let is_custom = is_custom_selection(question, &option.id);
            let active = chosen.contains(&option.id);
            let kept = is_custom && !active && (!custom.is_empty() || has_files);
            let (border, fill, hover) = if active {
                (theme.stroke_strong, Some(theme.accent_soft), None)
            } else {
                (theme.stroke_control, None, Some(theme.fill_hover))
            };
            let roving = index == self.highlighted;
            let handle = self
                .options
                .get(index)
                .cloned()
                .map(|handle| handle.tab_stop(roving && !self.disabled));
            let ring = handle
                .as_ref()
                .filter(|handle| focus::is_focus_visible(handle, window))
                .map(|_| {
                    focus::ring(RADIUS_DESKTOP.sm, px(RING_OFFSET), theme.accent).into_any_element()
                });
            let mark = div()
                .mt(px(MARK_TOP))
                .flex()
                .flex_none()
                .items_center()
                .justify_center()
                .size(px(MARK))
                .border_1()
                .map(|mark| {
                    if question.multi_select {
                        mark.rounded(RADIUS_DESKTOP.xs)
                    } else {
                        mark.rounded_full()
                    }
                })
                .map(|mark| {
                    if active {
                        mark.border_color(theme.accent).bg(theme.accent).child(
                            Icon::new(HugeIcon::Check, px(CHECK), theme.on_accent)
                                .stroke(CHECK_STROKE),
                        )
                    } else {
                        mark.border_color(theme.stroke_strong)
                    }
                });
            let words = div()
                .min_w_0()
                .flex_1()
                .child(
                    div()
                        .text_step(LABEL_TEXT)
                        .line_height(relative(SNUG))
                        .text_color(theme.text)
                        .child(option.label.clone()),
                )
                .children(option.description.clone().map(|description| {
                    div()
                        .mt(px(NOTE_TOP))
                        .text_step(SMALL_TEXT)
                        .line_height(relative(SNUG))
                        .text_color(theme.text_tertiary)
                        .child(description)
                }))
                .children((kept && !custom.is_empty()).then(|| {
                    div()
                        .mt(px(NOTE_TOP))
                        .line_clamp(KEPT_LINES)
                        .text_step(SMALL_TEXT)
                        .line_height(relative(SNUG))
                        .text_color(theme.text_tertiary)
                        .child(custom.clone())
                }));
            let selector = format!("question-option-{}", option.id);
            let label = SharedString::from(option.label.clone());
            let button = div()
                .id(("question-option", index))
                .debug_selector(move || selector.clone())
                .named(Role::Button, label)
                .aria_toggled(if active {
                    gpui::accesskit::Toggled::True
                } else {
                    gpui::accesskit::Toggled::False
                })
                .relative()
                .flex()
                .w_full()
                .items_start()
                .gap(px(OPTION_GAP))
                .px(px(OPTION_PAD_X))
                .py(px(OPTION_PAD_Y))
                .rounded(RADIUS_DESKTOP.sm)
                .when(!self.disabled, |button| button.cursor_pointer())
                .when_some(handle, |button, handle| button.track_focus(&handle))
                .when(!is_custom, |button| {
                    button
                        .border_1()
                        .border_color(border)
                        .when_some(fill, |button, fill| button.bg(fill))
                        .when_some(hover, |button, hover| {
                            button.hover(move |row| row.bg(hover))
                        })
                })
                .when(!self.disabled, |button| {
                    button
                        .on_key_down(cx.listener(move |form, event, window, cx| {
                            form.option_key(index, count, event, window, cx)
                        }))
                        .on_click(
                            cx.listener(move |form, _, window, cx| form.choose(index, window, cx)),
                        )
                })
                .children(ring)
                .child(mark)
                .child(words);
            if !is_custom {
                return div().flex_none().child(button).into_any_element();
            }
            div()
                .flex_none()
                .rounded(RADIUS_DESKTOP.sm)
                .border_1()
                .border_color(border)
                .when_some(fill, |card, fill| card.bg(fill))
                .when_some(hover, |card, hover| card.hover(move |card| card.bg(hover)))
                .child(button)
                .children(active.then(|| {
                    div()
                        .px(px(ANSWER_PAD))
                        .pb(px(ANSWER_PAD))
                        .capture_key_down(cx.listener(
                            move |form, event: &KeyDownEvent, window, cx| {
                                if event.keystroke.key == "escape" {
                                    cx.stop_propagation();
                                    form.highlight(index, window, cx);
                                }
                            },
                        ))
                        .child(self.render_other(question, theme, cx))
                        .into_any_element()
                }))
                .children(
                    (kept && has_files)
                        .then(|| self.render_kept_files(question, theme, cx))
                        .flatten(),
                )
                .into_any_element()
        });
        let rows: Vec<AnyElement> = rows.collect();
        self.follow_reveal(question, window, cx);
        let edges = self.follow_edges(window);
        let fade = |shown: bool| px(if shown { LIST_FADE } else { 0. });
        let (top, bottom) = (fade(edges.0), fade(edges.1));
        div()
            .relative()
            .mt(px(LIST_TOP))
            .flex()
            .flex_col()
            .min_h_0()
            .child(edge_fade(true, top, bottom))
            .child(
                div()
                    .id("question-options")
                    .debug_selector(|| "question-options".to_owned())
                    .track_scroll(&self.list)
                    .flex()
                    .flex_col()
                    .min_h_0()
                    .gap(px(LIST_GAP))
                    .overflow_y_scroll()
                    .role(Role::Group)
                    .on_scroll_wheel(cx.listener(|_, _, _, cx| cx.notify()))
                    .children(rows),
            )
            .child(edge_fade(false, top, bottom))
            .into_any_element()
    }

    fn follow_edges(&mut self, window: &Window) -> (bool, bool) {
        let edges = scroll_edges(self.list.offset().y, self.list.max_offset().y);
        if edges != self.edges {
            self.edges = edges;
            redraw_next_frame(window);
        }
        self.edges
    }

    fn reveal_other(&mut self) {
        self.reveal = Reveal::Changed;
    }

    fn follow_reveal(&mut self, question: &UserQuestion, window: &Window, cx: &App) {
        match self.reveal {
            Reveal::Idle => {}
            Reveal::Changed => {
                self.reveal = Reveal::Measure;
                redraw_next_frame(window);
            }
            Reveal::Measure => {
                self.reveal = Reveal::Idle;
                let last = display_options(question).len().saturating_sub(1);
                let focused = self.other.focus_handle(cx).contains_focused(window, cx);
                let Some(card) = self.list.bounds_for_item(last).filter(|_| focused) else {
                    return;
                };
                let mut offset = self.list.offset();
                let below = card.bottom() + offset.y - self.list.bounds().bottom();
                if below > px(0.) {
                    offset.y -= below;
                    self.list.set_offset(offset);
                    redraw_next_frame(window);
                }
            }
        }
    }

    fn render_footer(&self, theme: &Theme, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let index = question_page(&self.prompt.questions, &self.pages).index;
        let ready = self.ready();
        let (accent, hover, ink) = (theme.accent, theme.accent_hover, theme.on_accent);
        let timer = self.prompt.auto_resolve_at.map(|at| {
            div()
                .id(QUESTION_TIMER)
                .debug_selector(|| QUESTION_TIMER.to_owned())
                .mr_auto()
                .text_step(SMALL_TEXT)
                .text_color(theme.text_faint)
                .tooltip(tooltip(KEEP_OPEN_HINT))
                .child(timer_words(at, now_ms()))
        });
        div()
            .mt(px(FOOTER_TOP))
            .flex()
            .flex_none()
            .items_center()
            .justify_end()
            .gap(px(FOOTER_GAP))
            .children(timer)
            .children((index > 0).then(|| {
                self.small_button(QUESTION_BACK, BACK, BACK_PAD, theme)
                    .when(!self.disabled, |button| {
                        button.on_click(cx.listener(|form, _, _, cx| form.back(cx)))
                    })
            }))
            .child(
                div()
                    .id(QUESTION_CONTINUE)
                    .debug_selector(|| QUESTION_CONTINUE.to_owned())
                    .named(Role::Button, CONTINUE)
                    .flex()
                    .items_center()
                    .h(px(BUTTON_HEIGHT))
                    .px(px(CONTINUE_PAD))
                    .rounded(RADIUS_DESKTOP.sm)
                    .bg(accent)
                    .text_step(SMALL_TEXT)
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(ink)
                    .child(CONTINUE)
                    .map(|button| {
                        if ready {
                            button
                                .cursor_pointer()
                                .reachable(focus::minicode_outline(theme))
                                .hover(move |button| button.bg(hover))
                                .on_click(cx.listener(|form, _, _, cx| form.advance(true, cx)))
                        } else {
                            button.opacity(OPACITY.disabled)
                        }
                    }),
            )
    }
}

impl Render for QuestionForm {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let Some(question) = self.current().cloned() else {
            return div().into_any_element();
        };
        let theme = *theme(cx);
        let cap = self.follow_cap(window);
        let fields = div()
            .id("question-fields")
            .mt(px(FIELDS_TOP))
            .flex()
            .flex_col()
            .min_h_0()
            .min_w_0()
            .named(
                Role::Group,
                question
                    .header
                    .clone()
                    .filter(|header| !header.is_empty())
                    .unwrap_or_else(|| question.prompt.clone()),
            )
            .child(
                div()
                    .flex_none()
                    .text_step(PROMPT_TEXT)
                    .font_weight(FontWeight::MEDIUM)
                    .line_height(relative(SNUG))
                    .text_color(theme.text)
                    .child(question.prompt.clone()),
            )
            .children(question.multi_select.then(|| {
                div()
                    .mt(px(NOTE_TOP))
                    .flex_none()
                    .text_step(SMALL_TEXT)
                    .text_color(theme.text_faint)
                    .child(SELECT_ALL)
            }))
            .child(if question.options.is_empty() && question.allow_custom {
                div()
                    .id("question-answer")
                    .mt(px(LIST_TOP))
                    .min_h_0()
                    .overflow_y_scroll()
                    .child(self.render_other(&question, &theme, cx))
                    .into_any_element()
            } else {
                self.render_options(&question, &theme, window, cx)
            });
        div()
            .id(QUESTION_FORM)
            .debug_selector(|| QUESTION_FORM.to_owned())
            .px(px(OUTER_PAD))
            .pb(px(OUTER_PAD))
            .capture_any_mouse_down(cx.listener(|form, _, _, cx| form.interact(cx)))
            .capture_key_down(cx.listener(|form, _: &KeyDownEvent, _, cx| form.interact(cx)))
            .child(
                div()
                    .relative()
                    .flex()
                    .flex_col()
                    .when_some(cap, |card, cap| card.max_h(cap))
                    .rounded(RADIUS_DESKTOP.sm)
                    .border_1()
                    .border_color(theme.needs_line)
                    .bg(theme.fill_subtle)
                    .px(px(CARD_PAD_X))
                    .py(px(CARD_PAD_Y))
                    .child(self.card.probe())
                    .children(
                        self.from
                            .as_ref()
                            .map(|from| request_from(from, &theme).flex_none().mb(px(FROM_BELOW))),
                    )
                    .child(self.render_header(&question, &theme, cx))
                    .child(fields)
                    .child(self.render_footer(&theme, cx)),
            )
            .into_any_element()
    }
}

#[cfg(test)]
#[path = "question_form/keyboard_tests.rs"]
mod keyboard_tests;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_timer_says_optional_past_a_minute_then_counts_whole_seconds_up() {
        assert_eq!(timer_words(1_000 + 60_001, 1_000), OPTIONAL);
        assert_eq!(
            timer_words(1_000 + 60_000, 1_000),
            "Continues without an answer in 60s"
        );
        assert_eq!(
            timer_words(1_000 + 4_200, 1_000),
            "Continues without an answer in 5s"
        );
        assert_eq!(
            timer_words(1_000, 9_000),
            "Continues without an answer in 0s",
            "a passed deadline never counts below zero"
        );
    }

    #[test]
    fn the_limit_line_groups_digits_as_en_us_does() {
        assert_eq!(
            limit_words(12_345),
            "12,345 of 10,000 characters. Shorten it to continue."
        );
        assert_eq!(grouped(999), "999");
        assert_eq!(grouped(1_000_000), "1,000,000");
    }

    #[test]
    fn the_card_takes_four_fifths_of_the_free_pane_and_never_less_than_its_floor() {
        assert_eq!(pane_cap(900., 100.), Some(640.));
        assert_eq!(pane_cap(300., 100.), Some(MIN_CAP));
        assert_eq!(
            pane_cap(100., 100.),
            None,
            "no free room keeps the last cap"
        );
    }
}
