use std::time::Duration;

use gpui::Role;
use gpui::{
    AnyElement, FontWeight, IntoElement, SharedString, Transformation, div, percentage, prelude::*,
    px, svg,
};
use minicode_app_client::rules::task_list::{shown_task_items, task_list_progress_label};
use minicode_connection::minicode_protocol::sessions::{TaskItem, TaskStatus, TasksBlock};
use minicode_theme::{RADIUS_DESKTOP, Theme};
use minicode_ui::a11y::Named;
use minicode_ui::icon::{Glyph, HugeIcon, Icon};
use minicode_ui::markdown::{FindMarks, find_marked};
use minicode_ui::motion::{Pose, Rate, looping};
use minicode_ui::type_scale::{PX_10, PX_11_5, PX_12, PX_12_5, TextStep, TypeScaled};

pub const TASKS_TITLE: &str = "Tasks";
pub const TASK_PROGRESS: &str = "Task progress";
const OUTER_PAD_X: f32 = 16.;
const OUTER_PAD_Y: f32 = 4.;
const CARD_BOTTOM: f32 = 8.;
const HEADER_GAP: f32 = 8.;
const HEADER_PAD_X: f32 = 10.;
const HEADER_PAD_Y: f32 = 8.;
const HEADER_ICON: f32 = 16.;
const HEADER_ICON_TOP: f32 = 2.;
const TITLE_GAP: f32 = 12.;
const TITLE_TEXT: TextStep = PX_12;
const PILL_PAD_X: f32 = 8.;
const PILL_PAD_Y: f32 = 2.;
const PILL_TEXT: TextStep = PX_10;
const EXPLANATION_TOP: f32 = 2.;
const EXPLANATION_TEXT: TextStep = PX_11_5;
const EXPLANATION_LINE: f32 = 16.;
const EXPLANATION_LINES: usize = 2;
const LIST_PAD_Y: f32 = 4.;
const ITEM_GAP: f32 = 10.;
const ITEM_PAD_X: f32 = 10.;
const ITEM_PAD_Y: f32 = 6.;
const ITEM_TEXT: TextStep = PX_12_5;
const ITEM_LINE: f32 = 18.;
const STATE_SIZE: f32 = 16.;
const STATE_TOP: f32 = 1.;
const STATE_MARK: f32 = 10.;
const CHECK_STROKE: f32 = 2.5;
const MARK_STROKE: f32 = 2.;
const DONE_FILL_ALPHA: f32 = 0.2;
const SPIN_PERIOD: Duration = Duration::from_secs(1);

fn spinner(id: String, theme: &Theme) -> AnyElement {
    let path = Glyph::from(HugeIcon::Loader).asset_path(MARK_STROKE);
    let ink = theme.working;
    looping(id, SPIN_PERIOD, Rate::Smooth, move |pose| {
        let icon = svg().path(path).size(px(STATE_SIZE)).text_color(ink);
        match pose {
            Pose::Moving(phase) => {
                icon.with_transformation(Transformation::rotate(percentage(phase)))
            }
            Pose::Still(_) => icon,
        }
    })
    .into_any_element()
}

fn state(id: &str, status: TaskStatus, theme: &Theme) -> AnyElement {
    let selector = format!("{id}-state");
    let label = match status {
        TaskStatus::Completed => "Completed",
        TaskStatus::InProgress => "In progress",
        TaskStatus::Cancelled => "Cancelled",
        TaskStatus::Pending | TaskStatus::Unknown => "Pending",
    };
    let mark = div()
        .id(SharedString::from(selector.clone()))
        .named(Role::Image, label)
        .debug_selector(move || selector.clone())
        .flex()
        .flex_none()
        .size(px(STATE_SIZE))
        .mt(px(STATE_TOP))
        .items_center()
        .justify_center();
    match status {
        TaskStatus::Completed => mark
            .rounded_full()
            .bg(theme.done.opacity(DONE_FILL_ALPHA))
            .child(Icon::new(HugeIcon::Check, px(STATE_MARK), theme.done).stroke(CHECK_STROKE)),
        TaskStatus::InProgress => mark.child(spinner(format!("{id}-spin"), theme)),
        TaskStatus::Cancelled => mark.rounded_full().bg(theme.fill_hover).child(
            Icon::new(HugeIcon::Minus, px(STATE_MARK), theme.text_faint).stroke(MARK_STROKE),
        ),
        TaskStatus::Pending | TaskStatus::Unknown => mark
            .rounded_full()
            .border_1()
            .border_color(theme.stroke_strong)
            .bg(theme.fill_subtle),
    }
    .into_any_element()
}

fn item(id: String, item: &TaskItem, theme: &Theme, marks: Option<&FindMarks>) -> AnyElement {
    let (ink, struck) = match item.status {
        TaskStatus::Completed | TaskStatus::Cancelled => (theme.text_faint, true),
        TaskStatus::InProgress => (theme.text_secondary, false),
        TaskStatus::Pending | TaskStatus::Unknown => (theme.text_tertiary, false),
    };
    div()
        .flex()
        .min_w_0()
        .items_start()
        .gap(px(ITEM_GAP))
        .px(px(ITEM_PAD_X))
        .py(px(ITEM_PAD_Y))
        .child(state(&id, item.status, theme))
        .child(
            div()
                .debug_selector(move || id.clone())
                .flex_1()
                .min_w_0()
                .text_step(ITEM_TEXT)
                .line_height(px(ITEM_LINE))
                .text_color(ink)
                .when(struck, |text| text.line_through())
                .child(find_marked(item.text.clone(), marks)),
        )
        .into_any_element()
}

pub fn task_card(
    tasks: &TasksBlock,
    theme: &Theme,
    marks: Option<&FindMarks>,
    mono: SharedString,
) -> Option<AnyElement> {
    let shown = shown_task_items(&tasks.items);
    if shown.is_empty() {
        return None;
    }
    let card_selector = format!("tasks-{}", tasks.id);
    let header = div()
        .flex()
        .items_start()
        .gap(px(HEADER_GAP))
        .px(px(HEADER_PAD_X))
        .py(px(HEADER_PAD_Y))
        .border_b_1()
        .border_color(theme.stroke_separator)
        .child(div().mt(px(HEADER_ICON_TOP)).child(Icon::new(
            HugeIcon::ListEnd,
            px(HEADER_ICON),
            theme.text_tertiary,
        )))
        .child(
            div()
                .flex_1()
                .min_w_0()
                .child(
                    div()
                        .flex()
                        .items_center()
                        .justify_between()
                        .gap(px(TITLE_GAP))
                        .font_family(mono)
                        .child(
                            div()
                                .text_step(TITLE_TEXT)
                                .font_weight(FontWeight::MEDIUM)
                                .text_color(theme.text_secondary)
                                .child(find_marked(TASKS_TITLE, marks)),
                        )
                        .child({
                            let selector = format!("tasks-{}-progress", tasks.id);
                            div()
                                .debug_selector(move || selector.clone())
                                .flex_none()
                                .rounded_full()
                                .bg(theme.fill_hover)
                                .px(px(PILL_PAD_X))
                                .py(px(PILL_PAD_Y))
                                .text_step(PILL_TEXT)
                                .text_color(theme.text_tertiary)
                                .child(task_list_progress_label(&tasks.items))
                        }),
                )
                .children(tasks.explanation.clone().map(|explanation| {
                    div()
                        .mt(px(EXPLANATION_TOP))
                        .text_step(EXPLANATION_TEXT)
                        .line_height(px(EXPLANATION_LINE))
                        .text_color(theme.text_tertiary)
                        .line_clamp(EXPLANATION_LINES)
                        .text_ellipsis()
                        .child(find_marked(explanation, marks))
                })),
        );
    let list = div().py(px(LIST_PAD_Y)).children(
        shown
            .into_iter()
            .enumerate()
            .map(|(index, task)| item(format!("tasks-{}-{index}", tasks.id), task, theme, marks)),
    );
    Some(
        div()
            .px(px(OUTER_PAD_X))
            .py(px(OUTER_PAD_Y))
            .child(
                div()
                    .id(SharedString::from(card_selector.clone()))
                    .named(Role::Region, TASK_PROGRESS)
                    .debug_selector(move || card_selector.clone())
                    .mb(px(CARD_BOTTOM))
                    .overflow_hidden()
                    .rounded(RADIUS_DESKTOP.md)
                    .border_1()
                    .border_color(theme.stroke_control)
                    .bg(theme.fill_subtle)
                    .child(header)
                    .child(list),
            )
            .into_any_element(),
    )
}

#[cfg(test)]
mod tests {
    use gpui::{Context, IntoElement, ParentElement, Render, TestAppContext, Window, div};
    use minicode_theme::{DEFAULT_APPEARANCE, derive_theme};

    use super::*;

    struct Busy(fn(&Theme) -> AnyElement);

    impl Render for Busy {
        fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
            div().child((self.0)(&derive_theme(&DEFAULT_APPEARANCE)))
        }
    }

    fn turns_under_reduced_motion(
        build: fn(&Theme) -> AnyElement,
        cx: &mut TestAppContext,
    ) -> bool {
        cx.update(|cx| cx.set_reduce_motion(true));
        let (_, cx) = cx.add_window_view(|_, _| Busy(build));
        cx.run_until_parked();
        cx.update(|_, cx| minicode_ui::motion::running(cx))
    }

    #[gpui::test]
    fn a_running_task_spinner_rests_under_reduced_motion(cx: &mut TestAppContext) {
        assert!(
            !turns_under_reduced_motion(|theme| spinner("task".into(), theme), cx),
            "React's task spinner is motion-safe:animate-spin, which stops under reduced motion"
        );
    }

    #[gpui::test]
    fn the_loading_spinner_turns_under_reduced_motion(cx: &mut TestAppContext) {
        assert!(
            turns_under_reduced_motion(
                |theme| crate::source_control::changes::spinner(
                    "loading",
                    14.,
                    theme.text_tertiary
                ),
                cx,
            ),
            "React's animate-spin keeps turning under reduced motion"
        );
    }
}
