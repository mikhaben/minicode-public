use std::collections::hash_map::DefaultHasher;
use std::collections::{HashMap, VecDeque};
use std::hash::{Hash, Hasher};
use std::sync::Arc;

use gpui::{
    AnyElement, ElementId, IntoElement, ParentElement, RenderImage, Styled, SvgRenderer, div,
    prelude::*, px,
};
use minicode_markdown::{DiagramLook, mermaid_svg};
use minicode_theme::{Theme, VISUAL_HUES, VisualInk, svg_color};

use crate::markdown::CodeLook;

pub const DIAGRAMS_KEPT: usize = 16;
const DIAGRAM_MARGIN_Y: f32 = 6.;

pub fn diagram_look(theme: &Theme) -> DiagramLook {
    let ink = VisualInk::of(theme);
    DiagramLook {
        font: crate::font::SVG_SANS.to_owned(),
        text: svg_color(ink.text),
        muted: svg_color(ink.text_tertiary),
        surface: svg_color(ink.bg),
        outline: svg_color(ink.outline),
        line: svg_color(ink.edge),
        lifeline: svg_color(ink.lifeline),
        group: svg_color(ink.frame),
        group_line: svg_color(ink.frame_ring),
        note: svg_color(ink.warn_tint),
        note_line: svg_color(ink.warn_line),
        activation: svg_color(ink.track),
        series: VISUAL_HUES.map(|hue| svg_color(ink.hue(hue))),
    }
}

#[derive(Clone)]
pub struct Diagram {
    image: Arc<RenderImage>,
    width: f32,
    height: f32,
}

impl Diagram {
    pub fn size(&self) -> (f32, f32) {
        (self.width, self.height)
    }
}

#[derive(Default)]
pub struct Diagrams {
    drawn: HashMap<u64, Option<Diagram>>,
    order: VecDeque<u64>,
}

fn rasterize(code: &str, look: &DiagramLook, svg: &SvgRenderer, scale: f32) -> Option<Diagram> {
    let page = mermaid_svg(code, look).ok()?;
    let decoded = crate::photos::drawn_svg(page.as_bytes(), svg, None, scale).ok()?;
    Some(Diagram {
        width: decoded.width,
        height: decoded.height,
        image: decoded.image,
    })
}

impl Diagrams {
    pub fn get(
        &mut self,
        code: &str,
        look: &DiagramLook,
        svg: &SvgRenderer,
        scale: f32,
    ) -> Option<Diagram> {
        let mut hasher = DefaultHasher::new();
        code.hash(&mut hasher);
        look.hash(&mut hasher);
        scale.to_bits().hash(&mut hasher);
        let key = hasher.finish();
        if let Some(drawn) = self.drawn.get(&key) {
            return drawn.clone();
        }
        let drawn = rasterize(code, look, svg, scale);
        if self.order.len() == DIAGRAMS_KEPT
            && let Some(oldest) = self.order.pop_front()
        {
            self.drawn.remove(&oldest);
        }
        self.order.push_back(key);
        self.drawn.insert(key, drawn.clone());
        drawn
    }

    pub fn len(&self) -> usize {
        self.drawn.len()
    }

    pub fn is_empty(&self) -> bool {
        self.drawn.is_empty()
    }
}

pub fn diagram_frame(id: ElementId, diagram: Diagram) -> AnyElement {
    let Diagram {
        image,
        width,
        height,
    } = diagram;
    div()
        .id(id)
        .debug_selector(|| "markdown-mermaid".into())
        .w_full()
        .overflow_x_scroll()
        .flex()
        .py(px(DIAGRAM_MARGIN_Y))
        .child(
            div()
                .flex_none()
                .mx_auto()
                .child(crate::photos::decoded_img(image).w(px(width)).h(px(height))),
        )
        .into_any_element()
}

pub struct Drawing {
    theme: Option<Theme>,
    svg: SvgRenderer,
}

impl Drawing {
    pub fn of(cx: &gpui::App) -> Drawing {
        Drawing {
            theme: cx.try_global::<Theme>().copied(),
            svg: cx.svg_renderer(),
        }
    }
}

pub fn diagram_of(
    look: &CodeLook,
    closed: bool,
    language: Option<&str>,
    code: &str,
    (drawing, scale): (&Drawing, f32),
    diagrams: &mut Diagrams,
) -> Option<Diagram> {
    let fence = minicode_markdown::CodeFence::parse(language, "");
    let theme = drawing.theme.as_ref()?;
    (look.diagrams && closed && minicode_markdown::is_mermaid(&fence.language))
        .then(|| diagrams.get(code, &diagram_look(theme), &drawing.svg, scale))
        .flatten()
}

pub fn shown_fence(
    look: &CodeLook,
    fence: minicode_markdown::CodeFence,
) -> minicode_markdown::CodeFence {
    if look.diagrams {
        minicode_markdown::diagram_code_fence(fence)
    } else {
        fence
    }
}
