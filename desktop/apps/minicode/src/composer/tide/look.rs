use gpui::{
    AnyElement, BoxShadow, Div, FontWeight, Hsla, IntoElement, ParentElement, SharedString, Styled,
    div, linear_color_stop, linear_gradient, point, prelude::*, px, relative,
};
use minicode_app_client::rules::attachments::{MAX_ATTACHMENT_BYTES, format_file_size};
use minicode_theme::{RADIUS_DESKTOP, SHADOW_DIALOG, Theme};
use minicode_ui::backdrop::{Backdrop, backdrop};
use minicode_ui::icon::{HugeIcon, Icon};
use minicode_ui::type_scale::{PX_13, PX_15, TypeScaled};

use super::{Frame, Payload, Tide};
use crate::composer::pill::PILL_RADIUS;
use crate::session_view::{COLUMN_WIDTH, COMPOSER_INSET};

pub(crate) const DROP_TO_ATTACH: &str = "Drop to attach";
const FROST: Backdrop = Backdrop {
    blur: px(12.),
    saturation: 1.,
};
const FROST_TOP: f32 = 0.62;
const FROST_DEEP: f32 = 0.79;
const FROST_DEEP_AT: f32 = 0.7;
const HALO_ROOM: f32 = 16.;
const LINE: f32 = 1.;
const LINE_FLASH: f32 = 2.;
const LINE_EDGE: f32 = 0.22;
const LINE_EDGE_ARMED: f32 = 0.18;
const LINE_IDLE: f32 = 0.4;
const LINE_FLASH_LIGHTEN: f32 = 0.6;
const HALO: f32 = 0.55;
const HALO_BLUR: f32 = 14.;
const HALO_SPREAD: f32 = 1.;
const GLOW: f32 = 0.18;
const GLOW_IDLE: f32 = 0.55;
const GLOW_ARMED: f32 = 0.26;
const GLOW_WIDTH: f32 = 0.6;
const GLOW_WIDTH_ARMED: f32 = 0.7;
const GLOW_HEIGHT: f32 = 0.75;
const GLOW_HEIGHT_ARMED: f32 = 0.9;
const GLOW_BODY: f32 = 0.27;
const GLOW_FALLOFF: f32 = 0.22;
const GLOW_SPAN: f32 = 0.8;
const GLOW_SEED: f32 = 1.;
const INPUT_HEIGHT: f32 = 152.;
const INPUT_LIFT: f32 = 32.;
const RIM_INSET: f32 = 8.;
const RIM_RADIUS: f32 = PILL_RADIUS - RIM_INSET;
const RIM: f32 = 0.24;
const RIM_ARMED: f32 = 0.85;
const FILL_ARMED: f32 = 0.08;
const EDGE_ARMED: f32 = 0.5;
const RING_ARMED: f32 = 0.11;
const RING: f32 = 4.;
const LIFT_ARMED: f32 = 0.4;
const LIFT_Y: f32 = 28.;
const LIFT_BLUR: f32 = 35.;
const LIFT_SPREAD: f32 = -30.;
const DISC: f32 = 44.;
const DISC_ICON: f32 = 20.;
const DISC_GAP: f32 = 9.;
const DISC_ARMED: f32 = 0.18;
const DISC_REFUSED: f32 = 0.16;
const FACE_GAP: f32 = 3.;
const FACE_PAD_X: f32 = 24.;
const TITLE_LINE: f32 = 20.;
const DETAIL_LINE: f32 = 18.;

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct TideColors {
    pub line: Hsla,
    pub line_armed: Hsla,
    pub halo: Hsla,
    pub glow: Hsla,
    pub glow_armed: Hsla,
    pub rim: Hsla,
    pub rim_armed: Hsla,
    pub fill_armed: Hsla,
    pub edge_armed: Hsla,
    pub ring_armed: Hsla,
    pub lift_armed: Hsla,
    pub disc_armed: Hsla,
    pub ink_armed: Hsla,
}

pub(crate) fn colors(theme: &Theme, refused: bool) -> TideColors {
    let tide = if refused { theme.failed } else { theme.accent };
    TideColors {
        line: tide.opacity(LINE_IDLE),
        line_armed: tide,
        halo: tide.opacity(HALO),
        glow: tide.opacity(GLOW * GLOW_IDLE),
        glow_armed: tide.opacity(GLOW_ARMED),
        rim: theme.text.opacity(RIM),
        rim_armed: tide.opacity(RIM_ARMED),
        fill_armed: tide.opacity(FILL_ARMED),
        edge_armed: tide.opacity(EDGE_ARMED),
        ring_armed: tide.opacity(RING_ARMED),
        lift_armed: tide.opacity(LIFT_ARMED),
        disc_armed: tide.opacity(if refused { DISC_REFUSED } else { DISC_ARMED }),
        ink_armed: tide,
    }
}

fn lighten(color: Hsla, share: f32) -> Hsla {
    Hsla {
        l: color.l + (1. - color.l) * LINE_FLASH_LIGHTEN * share,
        ..color
    }
}

pub(super) fn layer(theme: &Theme, frame: &Frame, tide: &Tide) -> AnyElement {
    let refused = tide.payload.refused.is_some();
    let colors = colors(theme, refused);
    let height = tide.layer_height();
    let field = div()
        .absolute()
        .left_0()
        .right_0()
        .top(px(HALO_ROOM) + height * frame.sink)
        .h(height)
        .opacity(frame.opacity)
        .child(backdrop(
            frost(frame.opacity),
            theme.bg.opacity(FROST_TOP),
            px(0.),
        ))
        .child(div().absolute().inset_0().bg(linear_gradient(
            180.,
            linear_color_stop(theme.bg.opacity(0.), 0.),
            linear_color_stop(theme.bg.opacity(FROST_DEEP), FROST_DEEP_AT),
        )))
        .child(glow(&colors, frame.armed, tide.layer_size()))
        .child(horizon(&colors, frame))
        .child(input(theme, &colors, frame, &tide.payload));
    div()
        .id("drop-tide")
        .debug_selector(|| "drop-tide".to_owned())
        .absolute()
        .left_0()
        .right_0()
        .bottom_0()
        .h(height + px(HALO_ROOM))
        .overflow_hidden()
        .child(minicode_ui::orb::occluding(field))
        .into_any_element()
}

pub(super) fn frost(opacity: f32) -> Backdrop {
    Backdrop {
        blur: FROST.blur * opacity,
        ..FROST
    }
}

fn glow(colors: &TideColors, armed: bool, field: gpui::Size<gpui::Pixels>) -> Div {
    let (width, reach, color) = if armed {
        (GLOW_WIDTH_ARMED, GLOW_HEIGHT_ARMED, colors.glow_armed)
    } else {
        (GLOW_WIDTH, GLOW_HEIGHT, colors.glow)
    };
    let body = field.height * reach * GLOW_BODY;
    let seed = (field.width * width * GLOW_SPAN - body * 2.).max(px(1.));
    div()
        .absolute()
        .left((field.width - seed) / 2.)
        .w(seed)
        .bottom(-px(GLOW_SEED))
        .h(px(GLOW_SEED))
        .rounded(RADIUS_DESKTOP.pill)
        .shadow(vec![BoxShadow {
            color,
            offset: point(px(0.), px(0.)),
            blur_radius: field.height * reach * GLOW_FALLOFF,
            spread_radius: body,
            inset: false,
        }])
}

fn horizon(colors: &TideColors, frame: &Frame) -> Div {
    let (color, edge) = if frame.armed {
        (colors.line_armed, LINE_EDGE_ARMED)
    } else {
        (colors.line, LINE_EDGE)
    };
    let color = lighten(color, frame.flash);
    let inset = relative((1. - frame.horizon) / 2.);
    let fade = |angle: f32| {
        linear_gradient(
            angle,
            linear_color_stop(color.opacity(0.), 0.),
            linear_color_stop(color, 1.),
        )
    };
    div()
        .debug_selector(|| "drop-tide-horizon".to_owned())
        .absolute()
        .top(px(-LINE_FLASH * frame.flash / 2.))
        .left(inset)
        .right(inset)
        .h(px(LINE + LINE_FLASH * frame.flash))
        .flex()
        .child(div().h_full().w(relative(edge)).bg(fade(90.)))
        .child(div().h_full().flex_1().bg(color).when(frame.armed, |line| {
            line.shadow(vec![BoxShadow {
                color: colors.halo,
                offset: point(px(0.), px(0.)),
                blur_radius: px(HALO_BLUR / 2.),
                spread_radius: px(HALO_SPREAD),
                inset: false,
            }])
        }))
        .child(div().h_full().w(relative(edge)).bg(fade(270.)))
}

fn input(theme: &Theme, colors: &TideColors, frame: &Frame, payload: &Payload) -> Div {
    let capsule = div()
        .id("drop-tide-input")
        .debug_selector(|| "drop-tide-input".to_owned())
        .absolute()
        .left_0()
        .right_0()
        .top_0()
        .h(px(INPUT_HEIGHT))
        .overflow_hidden()
        .flex()
        .items_center()
        .justify_center()
        .rounded(px(PILL_RADIUS))
        .bg(theme.surface_raise)
        .border_1()
        .border_color(if frame.armed {
            colors.edge_armed
        } else {
            theme.stroke_separator
        })
        .shadow(if frame.armed {
            vec![
                BoxShadow {
                    color: colors.ring_armed,
                    offset: point(px(0.), px(0.)),
                    blur_radius: px(0.),
                    spread_radius: px(RING),
                    inset: false,
                },
                BoxShadow {
                    color: colors.lift_armed,
                    offset: point(px(0.), px(LIFT_Y)),
                    blur_radius: px(LIFT_BLUR),
                    spread_radius: px(LIFT_SPREAD),
                    inset: false,
                },
            ]
        } else {
            vec![SHADOW_DIALOG]
        })
        .when(frame.armed, |capsule| {
            capsule.child(
                div()
                    .absolute()
                    .inset_0()
                    .rounded(px(PILL_RADIUS))
                    .bg(colors.fill_armed),
            )
        })
        .child(
            div()
                .absolute()
                .top(px(RIM_INSET))
                .left(px(RIM_INSET))
                .right(px(RIM_INSET))
                .bottom(px(RIM_INSET))
                .rounded(px(RIM_RADIUS))
                .border_1()
                .border_dashed()
                .border_color(if frame.armed {
                    colors.rim_armed
                } else {
                    colors.rim
                }),
        )
        .child(face(theme, colors, frame, payload));
    div()
        .absolute()
        .left_0()
        .right_0()
        .bottom(px(COMPOSER_INSET + INPUT_LIFT))
        .child(
            div()
                .mx_auto()
                .w_full()
                .max_w(px(COLUMN_WIDTH))
                .px(px(COMPOSER_INSET))
                .child(div().relative().h(px(INPUT_HEIGHT)).child(capsule)),
        )
}

pub(crate) fn limit_line() -> String {
    format!("Limit {} MB per file", MAX_ATTACHMENT_BYTES / (1024 * 1024))
}

fn face(theme: &Theme, colors: &TideColors, frame: &Frame, payload: &Payload) -> Div {
    let refused = payload.refused.as_ref();
    let (title, detail): (SharedString, SharedString) = match refused {
        Some((name, size)) => (
            format!("{name} is {}", format_file_size(*size)).into(),
            limit_line().into(),
        ),
        None => (
            DROP_TO_ATTACH.into(),
            payload.single.clone().unwrap_or_else(|| {
                let plural = if payload.count == 1 { "" } else { "s" };
                format!("{} file{plural}", payload.count).into()
            }),
        ),
    };
    let (disc, ink, glyph) = match (refused.is_some(), frame.armed) {
        (true, _) => (colors.disc_armed, colors.ink_armed, HugeIcon::AlertCircle),
        (false, true) => (colors.disc_armed, colors.ink_armed, HugeIcon::Download),
        (false, false) => (theme.fill_control, theme.text_secondary, HugeIcon::Download),
    };
    let swell = DISC * frame.gulp;
    let selector = if refused.is_some() {
        "drop-tide-refused"
    } else {
        "drop-tide-face"
    };
    div()
        .debug_selector(move || selector.to_owned())
        .relative()
        .flex()
        .flex_col()
        .items_center()
        .gap(px(FACE_GAP))
        .max_w_full()
        .px(px(FACE_PAD_X))
        .child(
            div().relative().size(px(DISC)).mb(px(DISC_GAP)).child(
                div()
                    .absolute()
                    .left(px((DISC - swell) / 2.))
                    .top(px((DISC - swell) / 2.))
                    .size(px(swell))
                    .flex()
                    .items_center()
                    .justify_center()
                    .rounded(RADIUS_DESKTOP.pill)
                    .bg(disc)
                    .child(Icon::new(glyph, px(DISC_ICON), ink)),
            ),
        )
        .child(
            div()
                .text_step(PX_15)
                .line_height(px(TITLE_LINE))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(theme.text)
                .child(title),
        )
        .child(
            div()
                .max_w_full()
                .truncate()
                .text_step(PX_13)
                .line_height(px(DETAIL_LINE))
                .text_color(if refused.is_some() {
                    colors.ink_armed
                } else {
                    theme.text_tertiary
                })
                .child(detail),
        )
}
