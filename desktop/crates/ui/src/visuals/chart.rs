use gpui::{
    AnyElement, Bounds, FontWeight, Hsla, IntoElement, ParentElement, Pixels, Styled, Window,
    canvas, div, point, px, size,
};
use minicode_protocol::visuals::{ChartBlock, ChartType, ReferenceLine, VisualColor};
use minicode_theme::{VisualHue, VisualInk, series_hues, short_number};

use super::CHART_HEIGHT;
use super::frame;
use super::paint::{self, Anchor, Label};
use super::scale::{Scale, label_every, nice_scale};
use crate::type_scale::{PX_11, PX_11_5};

const LEFT: f32 = 40.;
const TOP: f32 = 14.;
const BOTTOM: f32 = 26.;
const LINE_RIGHT: f32 = 10.;
const REFERENCE_ROOM: f32 = 92.;
const BAR_MAX: f32 = 24.;
const GROUPED_MAX: f32 = 18.;
const MARK_GAP: f32 = 2.;
const BAR_RADIUS: f32 = 4.;
const LABEL_ROOM: f32 = 56.;
const END_LABEL_ROOM: f32 = LABEL_ROOM * 1.5;
const AREA_OPACITY: f32 = 0.12;

pub fn hue_of(color: Option<VisualColor>) -> Option<VisualHue> {
    match color? {
        VisualColor::Accent => Some(VisualHue::Accent),
        VisualColor::Blue => Some(VisualHue::Blue),
        VisualColor::Violet => Some(VisualHue::Violet),
        VisualColor::Pink => Some(VisualHue::Pink),
        VisualColor::Red => Some(VisualHue::Red),
        VisualColor::Amber => Some(VisualHue::Amber),
        VisualColor::Green => Some(VisualHue::Green),
        VisualColor::Unknown => None,
    }
}

pub fn series_colors(chart: &ChartBlock, ink: &VisualInk) -> Vec<Hsla> {
    let picked = chart
        .series
        .iter()
        .map(|series| hue_of(series.color))
        .collect::<Vec<_>>();
    series_hues(&picked)
        .into_iter()
        .map(|hue| ink.hue(hue))
        .collect()
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Shape {
    Bars { stacked: bool },
    Line { area: bool },
}

#[derive(Clone)]
struct Shown {
    values: Vec<f64>,
    color: Hsla,
}

#[derive(Clone)]
struct Plot {
    shape: Shape,
    labels: Vec<String>,
    series: Vec<Shown>,
    scale: Scale,
    reference: Option<(f64, String)>,
    ink: VisualInk,
}

fn right_room(shape: Shape, reference: bool) -> f32 {
    match shape {
        Shape::Bars { .. } if reference => REFERENCE_ROOM,
        Shape::Bars { .. } => 0.,
        Shape::Line { .. } => LINE_RIGHT,
    }
}

fn at_value(value: f64, max: f64, plot_height: f32) -> f32 {
    TOP + plot_height - (value.max(0.) / max) as f32 * plot_height
}

fn point_x(shape: Shape, index: usize, count: usize, width: f32, right: f32) -> f32 {
    match shape {
        Shape::Bars { .. } => {
            let band = (width - right - LEFT) / count.max(1) as f32;
            LEFT + band * index as f32 + band / 2.
        }
        Shape::Line { .. } if count < 2 => LEFT + (width - right - LEFT) / 2.,
        Shape::Line { .. } => LEFT + (width - right - LEFT) / (count - 1) as f32 * index as f32,
    }
}

fn label(text: &str, color: Hsla, anchor: Anchor) -> Label<'_> {
    Label {
        text,
        step: PX_11_5,
        color,
        weight: FontWeight::NORMAL,
        anchor,
    }
}

fn clear_of_ends(x: f32, first: f32, last: f32) -> bool {
    x - first >= END_LABEL_ROOM && last - x >= END_LABEL_ROOM
}

fn labelled(index: usize, count: usize, every: usize) -> bool {
    index.is_multiple_of(every) || (index + 1 == count && index % every >= every.div_ceil(2))
}

fn paint_axes(plot: &Plot, bounds: Bounds<Pixels>, window: &mut Window, cx: &mut gpui::App) {
    let origin = bounds.origin;
    let width = f32::from(bounds.size.width);
    let plot_height = CHART_HEIGHT - TOP - BOTTOM;
    let right = right_room(plot.shape, plot.reference.is_some());
    let at = |x: f32, y: f32| origin + point(px(x), px(y));
    for tick in &plot.scale.ticks {
        let y = at_value(*tick, plot.scale.max, plot_height);
        let color = if *tick == 0. {
            plot.ink.baseline
        } else {
            plot.ink.grid
        };
        paint::rule(at(LEFT, y), at(width - right, y), color, window);
        let text = short_number(*tick);
        paint::text(
            Label {
                step: PX_11,
                ..label(&text, plot.ink.text_faint, Anchor::End)
            },
            at(LEFT - 8., y + 3.5),
            window,
            cx,
        );
    }
    let count = plot.labels.len();
    let every = label_every(count, width - right - LEFT, LABEL_ROOM);
    let first = point_x(plot.shape, 0, count, width, right);
    let last = point_x(plot.shape, count.saturating_sub(1), count, width, right);
    for (index, text) in plot.labels.iter().enumerate() {
        if !labelled(index, count, every) {
            continue;
        }
        let x = point_x(plot.shape, index, count, width, right);
        let inner = index > 0 && index + 1 < count;
        if matches!(plot.shape, Shape::Line { .. }) && inner && !clear_of_ends(x, first, last) {
            continue;
        }
        let anchor = match plot.shape {
            Shape::Line { .. } if index == 0 && count > 1 => Anchor::Start,
            Shape::Line { .. } if index + 1 == count && count > 1 => Anchor::End,
            _ => Anchor::Middle,
        };
        paint::text(
            label(text, plot.ink.text_tertiary, anchor),
            at(x, CHART_HEIGHT - 8.),
            window,
            cx,
        );
    }
}

fn paint_bars(plot: &Plot, stacked: bool, bounds: Bounds<Pixels>, window: &mut Window) {
    let origin = bounds.origin;
    let width = f32::from(bounds.size.width);
    let plot_height = CHART_HEIGHT - TOP - BOTTOM;
    let right = right_room(plot.shape, plot.reference.is_some());
    let count = plot.labels.len();
    let band = (width - right - LEFT) / count.max(1) as f32;
    let y = |value: f64| at_value(value, plot.scale.max, plot_height);
    let rect = |x: f32, top: f32, w: f32, h: f32| {
        Bounds::new(origin + point(px(x), px(top)), size(px(w), px(h.max(0.))))
    };
    let shown = plot.series.len();
    for index in 0..count {
        let center = LEFT + band * index as f32 + band / 2.;
        if stacked && shown > 1 {
            let w = BAR_MAX.min(band * 0.56);
            let mut below = 0.;
            for (layer, series) in plot.series.iter().enumerate() {
                let value = series.values.get(index).copied().unwrap_or(0.).max(0.);
                let (top, bottom) = (y(below + value), y(below));
                let h = bottom - top - if layer > 0 { MARK_GAP } else { 0. };
                let radius = if layer + 1 == shown { BAR_RADIUS } else { 0. };
                paint::bar(
                    rect(center - w / 2., top, w, h),
                    radius,
                    series.color,
                    window,
                );
                below += value;
            }
        } else if shown > 1 {
            let w = GROUPED_MAX
                .min((band * 0.7 - (shown - 1) as f32 * MARK_GAP) / shown as f32)
                .max(1.);
            let group = shown as f32 * w + (shown - 1) as f32 * MARK_GAP;
            for (at, series) in plot.series.iter().enumerate() {
                let value = series.values.get(index).copied().unwrap_or(0.);
                let top = y(value);
                let x = center - group / 2. + at as f32 * (w + MARK_GAP);
                paint::bar(
                    rect(x, top, w, TOP + plot_height - top),
                    BAR_RADIUS,
                    series.color,
                    window,
                );
            }
        } else if let Some(series) = plot.series.first() {
            let w = BAR_MAX.min(band * 0.5);
            let value = series.values.get(index).copied().unwrap_or(0.);
            let top = y(value);
            paint::bar(
                rect(center - w / 2., top, w, TOP + plot_height - top),
                BAR_RADIUS,
                series.color,
                window,
            );
        }
    }
}

fn paint_lines(plot: &Plot, area: bool, bounds: Bounds<Pixels>, window: &mut Window) {
    let origin = bounds.origin;
    let width = f32::from(bounds.size.width);
    let plot_height = CHART_HEIGHT - TOP - BOTTOM;
    let count = plot.labels.len();
    let at = |index: usize, value: f64| {
        origin
            + point(
                px(point_x(plot.shape, index, count, width, LINE_RIGHT)),
                px(at_value(value, plot.scale.max, plot_height)),
            )
    };
    for series in &plot.series {
        let points = series
            .values
            .iter()
            .take(count)
            .enumerate()
            .map(|(index, value)| at(index, *value))
            .collect::<Vec<_>>();
        if area {
            paint::area(
                &points,
                origin.y + px(TOP + plot_height),
                series.color.opacity(AREA_OPACITY),
                window,
            );
        }
        paint::polyline(&points, 2., series.color, window);
        if let Some(last) = points.last() {
            paint::ringed_dot(*last, series.color, plot.ink.bg, window);
        }
    }
}

fn paint_reference(plot: &Plot, bounds: Bounds<Pixels>, window: &mut Window, cx: &mut gpui::App) {
    let Some((value, text)) = &plot.reference else {
        return;
    };
    let origin = bounds.origin;
    let width = f32::from(bounds.size.width);
    let plot_height = CHART_HEIGHT - TOP - BOTTOM;
    let y = at_value(*value, plot.scale.max, plot_height);
    let at = |x: f32, y: f32| origin + point(px(x), px(y));
    match plot.shape {
        Shape::Bars { .. } => {
            let end = width - REFERENCE_ROOM + 6.;
            paint::rule(at(LEFT, y), at(end, y), plot.ink.reference, window);
            paint::text(
                label(text, plot.ink.text_tertiary, Anchor::Start),
                at(end + 6., y + 4.),
                window,
                cx,
            );
        }
        Shape::Line { .. } => {
            paint::rule(
                at(LEFT, y),
                at(width - LINE_RIGHT, y),
                plot.ink.reference,
                window,
            );
            paint::text(
                label(text, plot.ink.text_tertiary, Anchor::Start),
                at(LEFT + 6., y - 6.),
                window,
                cx,
            );
        }
    }
}

fn scale_top(
    shape: Shape,
    series: &[Shown],
    count: usize,
    reference: Option<&ReferenceLine>,
) -> f64 {
    let top = match shape {
        Shape::Bars { stacked: true } => (0..count)
            .map(|index| {
                series
                    .iter()
                    .map(|series| series.values.get(index).copied().unwrap_or(0.).max(0.))
                    .sum::<f64>()
            })
            .fold(0., f64::max),
        _ => series
            .iter()
            .flat_map(|series| series.values.iter().copied())
            .fold(0., f64::max),
    };
    reference.map_or(top, |reference| top.max(reference.value))
}

pub fn legend(chart: &ChartBlock, colors: &[Hsla], ink: &VisualInk) -> Option<AnyElement> {
    (chart.series.len() >= 2).then(|| {
        frame::legend(
            chart
                .series
                .iter()
                .zip(colors)
                .map(|(series, color)| (series.name.clone(), *color))
                .collect(),
            ink,
        )
    })
}

pub fn axis_chart(chart: &ChartBlock, title: Option<&str>, ink: &VisualInk) -> AnyElement {
    let shape = match chart.chart {
        ChartType::Line => Shape::Line { area: false },
        ChartType::Area => Shape::Line { area: true },
        _ => Shape::Bars {
            stacked: chart.stacked.unwrap_or(false),
        },
    };
    let colors = series_colors(chart, ink);
    let series = chart
        .series
        .iter()
        .zip(&colors)
        .map(|(series, color)| Shown {
            values: series.values.clone(),
            color: *color,
        })
        .collect::<Vec<_>>();
    let empty =
        chart.labels.is_empty() || chart.series.iter().all(|series| series.values.is_empty());
    let count = chart.labels.len();
    let plot = Plot {
        shape,
        labels: if empty {
            Vec::new()
        } else {
            chart.labels.clone()
        },
        scale: if empty {
            Scale {
                max: 4.,
                ticks: Vec::new(),
            }
        } else {
            nice_scale(scale_top(shape, &series, count, chart.reference.as_ref()))
        },
        series,
        reference: chart
            .reference
            .as_ref()
            .filter(|_| !empty)
            .map(|reference| (reference.value, reference.label.clone())),
        ink: *ink,
    };
    let body = div()
        .relative()
        .w_full()
        .h(px(CHART_HEIGHT))
        .child(plot_element(plot))
        .children(empty.then(|| {
            div()
                .absolute()
                .inset_0()
                .child(frame::empty("No data to show", CHART_HEIGHT, ink))
        }));
    frame::frame(
        title,
        legend(chart, &colors, ink),
        frame::body().child(body),
        ink,
    )
    .into_any_element()
}

fn plot_element(plot: Plot) -> impl IntoElement {
    canvas(
        |_, _, _| {},
        move |bounds, _, window, cx| {
            paint_axes(&plot, bounds, window, cx);
            match plot.shape {
                Shape::Bars { stacked } => paint_bars(&plot, stacked, bounds, window),
                Shape::Line { area } => paint_lines(&plot, area, bounds, window),
            }
            paint_reference(&plot, bounds, window, cx);
        },
    )
    .size_full()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn shown(values: &[f64]) -> Shown {
        Shown {
            values: values.to_vec(),
            color: gpui::black(),
        }
    }

    #[test]
    fn the_scale_reaches_the_tallest_stack_or_value_and_the_reference_line() {
        let series = [shown(&[3., 1.]), shown(&[2., 6.])];
        assert_eq!(
            scale_top(Shape::Bars { stacked: true }, &series, 2, None),
            7.
        );
        assert_eq!(
            scale_top(Shape::Bars { stacked: false }, &series, 2, None),
            6.
        );
        let budget = ReferenceLine {
            value: 9.,
            label: "budget".into(),
        };
        assert_eq!(
            scale_top(Shape::Line { area: false }, &series, 2, Some(&budget)),
            9.
        );
    }

    #[test]
    fn a_line_label_too_close_to_an_end_label_gives_way() {
        assert!(clear_of_ends(200., 100., 300.));
        assert!(!clear_of_ends(150., 100., 300.));
        assert!(!clear_of_ends(260., 100., 300.));
    }

    #[test]
    fn thinned_labels_keep_the_first_and_a_last_far_enough_from_its_neighbour() {
        let shown = (0..7)
            .filter(|index| labelled(*index, 7, 4))
            .collect::<Vec<_>>();
        assert_eq!(shown, [0, 4, 6]);
        let shown = (0..6)
            .filter(|index| labelled(*index, 6, 4))
            .collect::<Vec<_>>();
        assert_eq!(shown, [0, 4]);
    }
}
