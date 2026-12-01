mod chart;
mod donut;
mod drawing;
mod frame;
mod numbers;
mod paint;
mod ranks;
mod scale;

use std::sync::Arc;

use gpui::{
    AnyElement, App, InteractiveElement, IntoElement, ParentElement, RenderOnce, Styled, Window,
    div, px,
};
use minicode_protocol::sessions::Block;
use minicode_protocol::visuals::{ChartType, Component, RowBlock, VisualBlock};
use minicode_theme::VisualInk;

pub const CHART_HEIGHT: f32 = 210.;
const BLOCK_GAP: f32 = 8.;
const ROW_GAP: f32 = 12.;

fn component(
    block: &Component,
    title: Option<&str>,
    ink: &VisualInk,
    window: &Window,
    cx: &mut App,
) -> AnyElement {
    match block {
        Component::Stats(stats) => numbers::stats(stats, ink),
        Component::Meters(meters) => {
            numbers::meters(meters, meters.title.as_deref().or(title), ink)
        }
        Component::Callout(callout) => numbers::callout(callout, ink),
        Component::Chart(chart) => {
            let title = chart.title.as_deref().or(title);
            match chart.chart {
                ChartType::Bar | ChartType::Line | ChartType::Area => {
                    chart::axis_chart(chart, title, ink)
                }
                ChartType::HorizontalBar => ranks::ranks(chart, title, ink, cx),
                ChartType::Donut => donut::donut(chart, title, ink),
                ChartType::Unknown => frame::plain_line("chart", ink),
            }
        }
        Component::Svg(svg) => {
            drawing::drawing(svg, svg.title.as_deref().or(title), ink, window, cx)
        }
        Component::Row(row) => self::row(row, ink, window, cx),
        Component::Unknown(unknown) => frame::plain_line(&unknown.kind, ink),
    }
}

fn row(row: &RowBlock, ink: &VisualInk, window: &Window, cx: &mut App) -> AnyElement {
    let cells = row
        .blocks
        .iter()
        .map(|block| {
            div()
                .min_w_0()
                .child(component(block, None, ink, window, cx))
                .into_any_element()
        })
        .collect::<Vec<_>>();
    div()
        .grid()
        .grid_cols(row.blocks.len().clamp(1, 2) as u16)
        .gap(px(ROW_GAP))
        .children(cells)
        .into_any_element()
}

#[derive(IntoElement)]
pub struct Visual {
    block: Arc<Block>,
    ink: VisualInk,
}

impl Visual {
    pub fn of(block: &Arc<Block>, ink: VisualInk) -> Option<Visual> {
        matches!(block.as_ref(), Block::Visual(_)).then(|| Visual {
            block: block.clone(),
            ink,
        })
    }
}

impl RenderOnce for Visual {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        match self.block.as_ref() {
            Block::Visual(shown) => visual(shown, &self.ink, window, cx),
            _ => div().into_any_element(),
        }
    }
}

fn visual(visual: &VisualBlock, ink: &VisualInk, window: &Window, cx: &mut App) -> AnyElement {
    let titled = (visual.blocks.len() == 1).then_some(visual.title.as_str());
    let children = visual
        .blocks
        .iter()
        .map(|block| component(block, titled, ink, window, cx))
        .collect::<Vec<_>>();
    let selector = format!("visual-{}", visual.id);
    div()
        .debug_selector(move || selector)
        .w_full()
        .min_w_0()
        .flex()
        .flex_col()
        .gap(px(BLOCK_GAP))
        .children(children)
        .into_any_element()
}
