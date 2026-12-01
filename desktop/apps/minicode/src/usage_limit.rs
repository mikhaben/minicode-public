use std::rc::Rc;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use gpui::{
    AnyElement, App, IntoElement, ParentElement, Role, SharedString, Styled, Window, div,
    prelude::*, px,
};
use minicode_app_client::rules::usage_limits::format_usage_limit_reset;
use minicode_connection::minicode_protocol::sessions::UsageLimit;
use minicode_theme::{RADIUS_DESKTOP, Theme};
use minicode_ui::a11y::Named;
use minicode_ui::icon::{HugeIcon, Icon};

use crate::listing::Clock;
use minicode_ui::type_scale::{PX_12, TextStep, TypeScaled};

pub const LIMIT_REACHED: &str = "Usage limit reached";
pub const ACCOUNT_BLOCKED: &str = "Account blocked";
pub const LIMIT_RESET: &str = "Limit has reset";
pub const RESUME: &str = "Resume";
pub const DISMISS: &str = "Dismiss usage limit notice";
pub const TICK: Duration = Duration::from_secs(30);

const OUTER_PAD: f32 = crate::composer::PILL_RADIUS;
const INNER_PAD: f32 = 8.;
const ROW_HEIGHT: f32 = 32.;
const GAP: f32 = 8.;
const TEXT: TextStep = PX_12;
const ICON: f32 = 14.;
const BUTTON_HEIGHT: f32 = 24.;
const BUTTON_PAD: f32 = 6.;
const BUTTON_GAP: f32 = 6.;

pub type Run = Rc<dyn Fn(&mut Window, &mut App)>;

pub struct LimitActions {
    pub resume: Run,
    pub dismiss: Run,
}

pub fn unix_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |elapsed| elapsed.as_millis() as i64)
}

pub fn waiting(limit: &UsageLimit, now: i64) -> bool {
    limit.account_block.is_none() && limit.resets_at.is_some_and(|at| at > now)
}

fn reset_text(limit: &UsageLimit, now: i64, clock: &Clock) -> String {
    if limit.account_block.is_some() {
        return String::new();
    }
    match limit.resets_at {
        None => "Reset time unknown".into(),
        Some(at) if at > now => format!(
            "Resets {}",
            format_usage_limit_reset(at, now, clock.format, &clock.tz, clock.text.as_ref())
        ),
        Some(_) => String::new(),
    }
}

fn button(
    theme: &Theme,
    id: &'static str,
    icon: HugeIcon,
    label: Option<&'static str>,
    name: &'static str,
    ink: gpui::Hsla,
    run: Run,
) -> impl IntoElement {
    let hover = theme.fill_control;
    let strong = theme.text;
    div()
        .id(id)
        .debug_selector(move || id.to_owned())
        .named(Role::Button, name)
        .flex()
        .flex_shrink_0()
        .items_center()
        .justify_center()
        .gap(px(BUTTON_GAP))
        .h(px(BUTTON_HEIGHT))
        .when(label.is_some(), |button| button.px(px(BUTTON_PAD)))
        .when(label.is_none(), |button| button.w(px(BUTTON_HEIGHT)))
        .rounded(RADIUS_DESKTOP.sm)
        .text_color(ink)
        .cursor_pointer()
        .hover(move |style| style.bg(hover).text_color(strong))
        .on_click(move |_, window, cx| run(window, cx))
        .child(Icon::new(icon, px(ICON), ink))
        .children(label)
}

pub fn usage_limit_notice(
    theme: &Theme,
    limit: &UsageLimit,
    now: i64,
    clock: &Clock,
    actions: LimitActions,
) -> AnyElement {
    div()
        .id("usage-limit")
        .debug_selector(|| "usage-limit".to_owned())
        .px(px(OUTER_PAD))
        .text_color(theme.text_tertiary)
        .child(
            div()
                .rounded_t(RADIUS_DESKTOP.md)
                .border_1()
                .border_b_0()
                .border_color(theme.needs_line)
                .bg(theme.needs_tint)
                .px(px(INNER_PAD))
                .text_step(TEXT)
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(GAP))
                        .h(px(ROW_HEIGHT))
                        .child(Icon::new(HugeIcon::Gauge, px(ICON), theme.needs))
                        .child(
                            div()
                                .flex_shrink_0()
                                .text_color(theme.text_secondary)
                                .child(if limit.account_block.is_some() {
                                    ACCOUNT_BLOCKED
                                } else if limit.resets_at.is_some_and(|at| at <= now) {
                                    LIMIT_RESET
                                } else {
                                    LIMIT_REACHED
                                }),
                        )
                        .child(
                            div()
                                .min_w_0()
                                .flex_1()
                                .truncate()
                                .child(SharedString::from(reset_text(limit, now, clock))),
                        )
                        .children((!waiting(limit, now)).then(|| {
                            button(
                                theme,
                                "usage-limit-resume",
                                HugeIcon::Play,
                                Some(RESUME),
                                RESUME,
                                theme.text_tertiary,
                                actions.resume,
                            )
                        }))
                        .child(button(
                            theme,
                            "usage-limit-dismiss",
                            HugeIcon::X,
                            None,
                            DISMISS,
                            theme.text_tertiary,
                            actions.dismiss,
                        )),
                ),
        )
        .into_any_element()
}
