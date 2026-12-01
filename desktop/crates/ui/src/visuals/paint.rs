use std::f32::consts::{FRAC_PI_2, PI, TAU};

use gpui::{
    App, Bounds, FontWeight, Hsla, PathBuilder, PathStyle, Pixels, Point, SharedString,
    StrokeOptions, TextAlign, Window, fill, point, px, size,
};
use lyon::tessellation::{LineCap, LineJoin};

use crate::text::tabular_nums;
use crate::type_scale::TextStep;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Anchor {
    Start,
    Middle,
    End,
}

pub struct Label<'a> {
    pub text: &'a str,
    pub step: TextStep,
    pub color: Hsla,
    pub weight: FontWeight,
    pub anchor: Anchor,
}

fn shaped(label: &Label, window: &mut Window) -> gpui::ShapedLine {
    let mut style = window.text_style();
    style.color = label.color;
    style.font_weight = label.weight;
    style.font_features = tabular_nums();
    let text = SharedString::from(label.text.to_owned());
    let runs = [style.to_run(text.len())];
    window
        .text_system()
        .shape_line(text, label.step.px(), &runs, None)
}

pub fn text(label: Label, baseline: Point<Pixels>, window: &mut Window, cx: &mut App) {
    if label.text.is_empty() {
        return;
    }
    let line = shaped(&label, window);
    let x = match label.anchor {
        Anchor::Start => baseline.x,
        Anchor::Middle => baseline.x - line.width / 2.,
        Anchor::End => baseline.x - line.width,
    };
    let height = label.step.px() * 1.2;
    let top = baseline.y - label.step.px() * 0.85;
    let _ = line.paint(point(x, top), height, TextAlign::Left, None, window, cx);
}

pub fn rule(from: Point<Pixels>, to: Point<Pixels>, color: Hsla, window: &mut Window) {
    let horizontal = (to.y - from.y).abs() < px(0.5);
    let bounds = if horizontal {
        Bounds::new(
            point(from.x.min(to.x), from.y.floor()),
            size((to.x - from.x).abs(), px(1.)),
        )
    } else {
        Bounds::new(
            point(from.x.floor(), from.y.min(to.y)),
            size(px(1.), (to.y - from.y).abs()),
        )
    };
    window.paint_quad(fill(bounds, color));
}

pub fn bar(bounds: Bounds<Pixels>, radius: f32, color: Hsla, window: &mut Window) {
    let (x, y) = (f32::from(bounds.origin.x), f32::from(bounds.origin.y));
    let (w, h) = (f32::from(bounds.size.width), f32::from(bounds.size.height));
    if h <= 0. || w <= 0. {
        return;
    }
    let r = radius.min(h).min(w / 2.);
    let at = |x: f32, y: f32| point(px(x), px(y));
    let mut path = PathBuilder::fill();
    path.move_to(at(x, y + h));
    path.line_to(at(x, y + r));
    path.curve_to(at(x + r, y), at(x, y));
    path.line_to(at(x + w - r, y));
    path.curve_to(at(x + w, y + r), at(x + w, y));
    path.line_to(at(x + w, y + h));
    path.close();
    if let Ok(path) = path.build() {
        window.paint_path(path, color);
    }
}

pub fn dot(center: Point<Pixels>, radius: f32, color: Hsla, window: &mut Window) {
    let r = px(radius);
    window.paint_quad(
        fill(
            Bounds::new(center - point(r, r), size(r * 2., r * 2.)),
            color,
        )
        .corner_radii(r),
    );
}

pub fn ringed_dot(center: Point<Pixels>, color: Hsla, ring: Hsla, window: &mut Window) {
    dot(center, 5., ring, window);
    dot(center, 3., color, window);
}

fn round_stroke(width: f32) -> PathBuilder {
    PathBuilder::stroke(px(width)).with_style(PathStyle::Stroke(
        StrokeOptions::default()
            .with_line_width(width)
            .with_line_cap(LineCap::Round)
            .with_line_join(LineJoin::Round),
    ))
}

pub fn polyline(points: &[Point<Pixels>], width: f32, color: Hsla, window: &mut Window) {
    let Some((first, rest)) = points.split_first() else {
        return;
    };
    let mut path = round_stroke(width);
    path.move_to(*first);
    for at in rest {
        path.line_to(*at);
    }
    if let Ok(path) = path.build() {
        window.paint_path(path, color);
    }
}

pub fn area(points: &[Point<Pixels>], base: Pixels, color: Hsla, window: &mut Window) {
    let (Some(first), Some(last)) = (points.first(), points.last()) else {
        return;
    };
    let mut path = PathBuilder::fill();
    path.move_to(point(first.x, base));
    for at in points {
        path.line_to(*at);
    }
    path.line_to(point(last.x, base));
    path.close();
    if let Ok(path) = path.build() {
        window.paint_path(path, color);
    }
}

pub struct Ring {
    pub center: Point<Pixels>,
    pub outer: f32,
    pub inner: f32,
}

pub fn slice(ring: &Ring, start: f32, sweep: f32, gap: bool, color: Hsla, window: &mut Window) {
    if sweep <= 0. {
        return;
    }
    let at = |radius: f32, angle: f32| {
        ring.center + point(px(radius * angle.cos()), px(radius * angle.sin()))
    };
    let (outer_gap, inner_gap) = if gap {
        (2. / ring.outer, 2. / ring.inner)
    } else {
        (0., 0.)
    };
    let (a0, a1) = (start + outer_gap / 2., start + sweep - outer_gap / 2.);
    let (b0, b1) = (start + inner_gap / 2., start + sweep - inner_gap / 2.);
    if a1 <= a0 {
        return;
    }
    let mut path = PathBuilder::fill();
    let outer = point(px(ring.outer), px(ring.outer));
    let inner = point(px(ring.inner), px(ring.inner));
    let halves = if sweep >= TAU - 1e-3 { 2 } else { 1 };
    path.move_to(at(ring.outer, a0));
    for half in 1..=halves {
        let to = a0 + (a1 - a0) * half as f32 / halves as f32;
        path.arc_to(
            outer,
            px(0.),
            (a1 - a0) / halves as f32 > PI,
            true,
            at(ring.outer, to),
        );
    }
    path.line_to(at(ring.inner, b1));
    for half in (0..halves).rev() {
        let to = b0 + (b1 - b0) * half as f32 / halves as f32;
        path.arc_to(
            inner,
            px(0.),
            (b1 - b0) / halves as f32 > PI,
            false,
            at(ring.inner, to),
        );
    }
    path.close();
    if let Ok(path) = path.build() {
        window.paint_path(path, color);
    }
}

pub const DONUT_START: f32 = -FRAC_PI_2;
