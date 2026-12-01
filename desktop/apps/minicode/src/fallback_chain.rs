use crate::machine::Machine;
use crate::model_picker::{ModelPicker, ModelPickerEvent};
use gpui::{
    AnyElement, AppContext, Bounds, Context, DispatchPhase, Entity, EventEmitter, IntoElement,
    MouseButton, MouseMoveEvent, MouseUpEvent, ParentElement, Pixels, Render, SharedString, Styled,
    Subscription, Window, canvas, deferred, div, prelude::*, px,
};
use minicode_app_client::rules::models;
use minicode_connection::minicode_protocol::HarnessId;
use minicode_connection::minicode_protocol::sessions::AgentModel;
use minicode_connection::minicode_protocol::settings::FallbackModel;
use minicode_ui::Button;
use minicode_ui::popover::Side;
use minicode_ui::reorder::Span;
use minicode_ui::reorder::drag::{Drop, ListDrag};
use minicode_ui::type_scale::{PX_12, TypeScaled};
use minicode_ui::{IconButton, LucideIcon};
use std::cell::RefCell;
use std::collections::BTreeMap;
use std::collections::HashMap;
use std::rc::Rc;

const CHAIN_PAD: f32 = 10.;
const CHAIN_GAP: f32 = 6.;
const ARROW: f32 = 14.;
const REMOVE_ICON: f32 = 14.;
const ORDER_WIDTH: f32 = 14.;

#[derive(Default)]
struct ChainDrag {
    list: ListDrag<usize>,
    pressed: Option<usize>,
    measured: Rc<RefCell<HashMap<usize, Bounds<Pixels>>>>,
}

fn dropped(list: &[FallbackModel], drop: &Drop<usize>) -> Vec<FallbackModel> {
    let from = drop.key;
    let to = match drop.before {
        Some(before) if before > from => before - 1,
        Some(before) => before,
        None => list.len().saturating_sub(1),
    };
    models::move_fallback(list, from, to as isize - from as isize)
}

pub struct FallbackChanged(pub Vec<FallbackModel>);

pub struct FallbackChain {
    machine: Machine,
    name: &'static str,
    list: Vec<FallbackModel>,
    offered: Vec<AgentModel>,
    disabled: bool,
    pickers: Vec<Entity<ModelPicker>>,
    chain: ChainDrag,
    _pickers: Vec<Subscription>,
}

impl EventEmitter<FallbackChanged> for FallbackChain {}

pub fn add_fallback_control(
    id: &'static str,
    list: &[FallbackModel],
    candidates: &[FallbackModel],
    primary: Option<&FallbackModel>,
    disabled: bool,
    on_add: impl Fn(Vec<FallbackModel>, &mut Window, &mut gpui::App) + 'static,
) -> gpui::Div {
    let next = models::next_fallback_candidate(list, candidates, primary).cloned();
    let blocked = disabled || next.is_none() || !models::can_add_fallback(list);
    let current = list.to_vec();
    div()
        .flex()
        .items_center()
        .gap_2()
        .children(models::fallback_limit_text(list).map(|text| div().text_step(PX_12).child(text)))
        .child(
            Button::secondary(id, "Add")
                .icon(minicode_ui::HugeIcon::Plus)
                .disabled(blocked)
                .on_click(move |_, window, cx| {
                    if let Some(candidate) = &next {
                        on_add(
                            models::add_fallback(&current, candidate.clone()),
                            window,
                            cx,
                        );
                    }
                }),
        )
}

impl FallbackChain {
    pub fn new(machine: Machine, name: &'static str) -> Self {
        Self {
            machine,
            name,
            list: Vec::new(),
            offered: Vec::new(),
            disabled: false,
            pickers: Vec::new(),
            chain: ChainDrag::default(),
            _pickers: Vec::new(),
        }
    }

    pub fn list(&self) -> &[FallbackModel] {
        &self.list
    }

    pub fn sync(
        &mut self,
        list: Vec<FallbackModel>,
        offered: Vec<AgentModel>,
        disabled: bool,
        cx: &mut Context<Self>,
    ) {
        while self.pickers.len() < list.len() {
            let index = self.pickers.len();
            let (machine, name) = (self.machine.clone(), format!("{}-{index}", self.name));
            let picker = cx.new(|cx| {
                let mut picker =
                    ModelPicker::new(machine, None, HarnessId::new("claude"), String::new(), cx);
                picker.name_card(name, Side::Bottom);
                picker
            });
            self._pickers.push(
                cx.subscribe(&picker, move |chain, _, event: &ModelPickerEvent, cx| {
                    chain.picked(index, event, cx)
                }),
            );
            self.pickers.push(picker);
        }
        self.pickers.truncate(list.len());
        self._pickers.truncate(list.len());
        for (picker, model) in self.pickers.iter().zip(&list) {
            let model = model.clone();
            picker.update(cx, |picker, cx| {
                picker.set_choice(model.harness, model.model, model.model_settings, cx);
                picker.set_enabled(!disabled, cx);
            });
        }
        self.list = list;
        self.offered = offered;
        self.disabled = disabled;
        cx.notify();
    }

    fn set(&self, list: Vec<FallbackModel>, cx: &mut Context<Self>) {
        cx.emit(FallbackChanged(list));
    }

    fn picked(&mut self, index: usize, event: &ModelPickerEvent, cx: &mut Context<Self>) {
        let Some(current) = self.list.get(index).cloned() else {
            return;
        };
        let next = match event {
            ModelPickerEvent::Model { harness, model } => FallbackModel {
                harness: *harness,
                model: model.clone(),
                model_settings: self
                    .offered
                    .iter()
                    .find(|offered| offered.harness == *harness && offered.id == *model)
                    .map(|offered| {
                        models::project_model_settings(&offered.settings, &current.model_settings)
                    })
                    .unwrap_or_else(BTreeMap::new),
            },
            ModelPickerEvent::Settings(values) => FallbackModel {
                model_settings: values.clone(),
                ..current
            },
        };
        self.set(models::replace_fallback(&self.list, index, next), cx);
    }

    fn chips(&self) -> Vec<(usize, Span)> {
        let measured = self.chain.measured.borrow();
        (0..self.pickers.len())
            .filter_map(|index| {
                let bounds = measured.get(&index)?;
                Some((
                    index,
                    Span {
                        top: f32::from(bounds.left()),
                        bottom: f32::from(bounds.right()) + CHAIN_GAP,
                    },
                ))
            })
            .collect()
    }

    fn press_chip(&mut self, index: usize, x: Pixels, cx: &mut Context<Self>) {
        let chips = self.chips();
        if chips.len() < 2 {
            return;
        }
        self.chain.list.press(index, x, &chips);
        self.chain.pressed = Some(index);
        cx.notify();
    }

    fn chip_moved(&mut self, x: Pixels, cx: &mut Context<Self>) {
        if self.chain.pressed.is_some() && self.chain.list.moved(x, cx.background_executor().now())
        {
            cx.notify();
        }
    }

    fn chip_released(&mut self, cx: &mut Context<Self>) -> bool {
        if self.chain.pressed.take().is_none() {
            return false;
        }
        let lifted = self.chain.list.lifted().is_some();
        if let Some(drop) = self.chain.list.release(cx.background_executor().now()) {
            let next = dropped(&self.list, &drop);
            if next != self.list {
                self.set(next, cx);
            }
        }
        cx.notify();
        lifted
    }

    fn chain_listeners(&self, cx: &Context<Self>) -> Option<AnyElement> {
        self.chain.pressed?;
        let page = cx.entity().downgrade();
        Some(
            canvas(
                |_, _, _| {},
                move |_, _, window, _| {
                    let moved = page.clone();
                    window.on_mouse_event(move |event: &MouseMoveEvent, phase, _, cx| {
                        if phase != DispatchPhase::Capture {
                            return;
                        }
                        let _ = moved.update(cx, |page, cx| {
                            if event.pressed_button == Some(MouseButton::Left) {
                                page.chip_moved(event.position.x, cx);
                            } else {
                                page.chip_released(cx);
                            }
                        });
                    });
                    let released = page.clone();
                    window.on_mouse_event(move |event: &MouseUpEvent, phase, _, cx| {
                        if phase != DispatchPhase::Capture || event.button != MouseButton::Left {
                            return;
                        }
                        let lifted = released
                            .update(cx, |page, cx| page.chip_released(cx))
                            .unwrap_or(false);
                        if lifted {
                            cx.stop_propagation();
                        }
                    });
                },
            )
            .absolute()
            .size_0()
            .into_any_element(),
        )
    }

    fn chip_unit(
        &self,
        index: usize,
        chip: AnyElement,
        window: &mut Window,
        cx: &Context<Self>,
    ) -> AnyElement {
        let now = cx.background_executor().now();
        let lifted = self.chain.list.lifted() == Some(&index);
        let shift = if lifted {
            self.chain.list.held().unwrap_or(px(0.))
        } else {
            self.chain.list.offset(&index, now)
        };
        if self.chain.list.moving(&index, now) {
            window.request_animation_frame();
        }
        let shifted = div().relative().left(shift).child(chip);
        let shifted = if lifted {
            deferred(shifted.child(minicode_ui::reorder::grabbing_cursor()))
                .with_priority(1)
                .into_any_element()
        } else {
            shifted.into_any_element()
        };
        let measured = self.chain.measured.clone();
        div()
            .relative()
            .flex_none()
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |page, event: &gpui::MouseDownEvent, _, cx| {
                    page.press_chip(index, event.position.x, cx)
                }),
            )
            .child(shifted)
            .child(
                canvas(
                    move |bounds, _, _| {
                        measured.borrow_mut().insert(index, bounds);
                    },
                    |_, _, _, _| {},
                )
                .absolute()
                .inset_0(),
            )
            .into_any_element()
    }

    fn render_chain(&mut self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let (list, disabled) = (self.list.clone(), self.disabled);
        let chain_id = format!("{}-chain", self.name);
        if minicode_ui::motion::still(cx).is_some() {
            self.chain.list.land();
        }
        self.chain.list.settle(cx.background_executor().now());
        let theme = *minicode_ui::theme(cx);
        let mut chain = div()
            .id(SharedString::from(chain_id.clone()))
            .debug_selector(move || chain_id.clone())
            .relative()
            .flex()
            .items_center()
            .gap(px(CHAIN_GAP))
            .p(px(CHAIN_PAD))
            .children(self.chain_listeners(cx));
        let pickers = self.pickers.clone();
        for (index, picker) in pickers.iter().enumerate() {
            if index > 0 {
                chain = chain.child(minicode_ui::Icon::new(
                    minicode_ui::HugeIcon::ChevronRight,
                    px(ARROW),
                    theme.text_faint,
                ));
            }
            let order = div()
                .w(px(ORDER_WIDTH))
                .flex_none()
                .text_step(PX_12)
                .text_color(theme.text_faint)
                .font_features(minicode_ui::text::tabular_nums())
                .child(SharedString::from((index + 1).to_string()));
            let shown = list.to_vec();
            let group = picker.read(cx).chip_group();
            let remove = div()
                .flex_none()
                .opacity(0.)
                .group_hover(group, |style| style.opacity(1.))
                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                .child(
                    IconButton::new(
                        format!("{}-{index}-remove", self.name),
                        LucideIcon::Trash2,
                        px(REMOVE_ICON),
                        "Remove",
                    )
                    .disabled(disabled)
                    .on_click(cx.listener(move |page, _, _, cx| {
                        cx.stop_propagation();
                        page.set(models::remove_fallback(&shown, index), cx);
                    })),
                );
            let (chip, card) = picker.update(cx, |picker, cx| {
                (
                    picker.render_model_chip(
                        order.into_any_element(),
                        remove.into_any_element(),
                        &theme,
                        window,
                        cx,
                    ),
                    picker.render_model_card(&theme, window, cx),
                )
            });
            chain = chain
                .child(self.chip_unit(index, chip, window, cx))
                .child(picker.clone())
                .children(card);
        }
        chain.into_any_element()
    }
}

impl Render for FallbackChain {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.render_chain(window, cx)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use minicode_connection::minicode_protocol::HarnessId;

    fn list() -> Vec<FallbackModel> {
        ["a", "b", "c"]
            .into_iter()
            .map(|model| FallbackModel {
                harness: HarnessId::new("claude"),
                model: model.into(),
                model_settings: Default::default(),
            })
            .collect()
    }

    fn order(list: &[FallbackModel]) -> String {
        list.iter().map(|model| model.model.as_str()).collect()
    }

    #[test]
    fn a_dropped_chip_lands_in_front_of_the_chip_it_was_dropped_before_or_at_the_end() {
        let drop = |key, before| Drop { key, before };
        assert_eq!(order(&dropped(&list(), &drop(0, Some(2)))), "bac");
        assert_eq!(order(&dropped(&list(), &drop(0, None))), "bca");
        assert_eq!(order(&dropped(&list(), &drop(2, Some(0)))), "cab");
        assert_eq!(order(&dropped(&list(), &drop(1, Some(2)))), "abc");
    }
}
