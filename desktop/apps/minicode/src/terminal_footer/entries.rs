use super::*;
use gpui::{AnyElement, IntoElement, ParentElement, Role, Styled, div, prelude::*, px};
use minicode_ui::a11y::Named;
use minicode_ui::focus::TracksButton;
use minicode_ui::icon::{HugeIcon, Icon};
use minicode_ui::menu::{ActionMenu, MenuItem};
use minicode_ui::popover::{Align, Anchor, Dismiss};
use minicode_ui::theme;
use minicode_ui::tooltip::tooltip;

use crate::composer::footer::{PLAIN_GAP, PLAIN_PAD_X};
use crate::composer::{plain_button, plain_ink};

const ENTRY_ICON: f32 = 13.;
const RUNNING_MAX: f32 = 256.;
const RUNNING_MENU: f32 = 192.;
const TERMINAL: &str = "Terminal";
const RUNNING_LEAST: f32 = 2. * PLAIN_PAD_X + ENTRY_ICON + PLAIN_GAP;

impl TerminalFooter {
    pub(crate) fn footer_terminal_entry(
        &mut self,
        compact: bool,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let look = *theme(cx);
        let available = self.terminal_available;
        let ring = self.terminal_button.is_focus_visible(window).then(|| {
            minicode_ui::focus::ring(minicode_theme::RADIUS_DESKTOP.sm, px(0.), look.accent)
        });
        let entry = div()
            .id("footer-terminal-controls")
            .debug_selector(|| "footer-terminal-controls".into())
            .relative()
            .flex()
            .flex_none()
            .items_center();
        if !self.terminals.is_empty() {
            let title = self
                .terminals
                .iter()
                .map(|terminal| format!("\"{}\" in {}", terminal.process, terminal.label))
                .collect::<Vec<_>>()
                .join("\n");
            let least = if compact {
                2. * PLAIN_PAD_X + ENTRY_ICON
            } else {
                RUNNING_LEAST
            };
            let button = plain_button("footer-running-terminals", self.terminal_open, &look)
                .flex_shrink_1()
                .min_w(px(least))
                .children(ring)
                .named(Role::Button, "Running terminals")
                .children(minicode_ui::locator::locator(
                    cx,
                    minicode_ui::locator::Target::Press,
                    Some("footer-running-terminals".into()),
                    "Running terminals".into(),
                ))
                .tooltip(tooltip(if compact {
                    format!("Running terminals\n{title}")
                } else {
                    title
                }))
                .when(!available, |button| {
                    button.opacity(minicode_theme::OPACITY.disabled)
                })
                .when(available, |button| {
                    button
                        .track_button(&self.terminal_button)
                        .on_click(cx.listener(|footer, _, window, cx| {
                            if footer.terminal_open || footer.terminals.len() == 1 {
                                footer.terminal_menu = false;
                                if let Some(terminal) = footer.terminals.first() {
                                    (footer.dispatch)(
                                        Action::ToggleTerminal(Some(terminal.id.clone())),
                                        window,
                                        cx,
                                    );
                                }
                            } else {
                                footer.terminal_menu = !footer.terminal_menu;
                            }
                            cx.notify();
                        }))
                })
                .child(Icon::new(HugeIcon::Terminal, px(ENTRY_ICON), look.done))
                .when(!compact, |button| {
                    button.child(
                        div()
                            .debug_selector(|| "footer-terminal-label".into())
                            .min_w_0()
                            .max_w(px(RUNNING_MAX))
                            .truncate()
                            .child(minicode_app_client::rules::terminal_tabs::running_terminal_chip_label(
                                &self.terminals,
                            )),
                    )
                });
            let menu = (self.terminal_menu && self.terminals.len() > 1 && !self.terminal_open)
                .then(|| self.running_menu(cx));
            return entry
                .flex_shrink_1()
                .min_w(px(least))
                .child(self.terminal_anchor.probe())
                .child(button)
                .children(menu)
                .into_any_element();
        }
        let active = self.terminal_active;
        let dispatch = self.dispatch.clone();
        let hint = if active {
            TERMINAL.to_owned()
        } else {
            crate::shortcuts::with_shortcut(
                crate::terminal::dock::NEW_TERMINAL,
                "Terminal: New",
                cx,
            )
        };
        entry
            .child(
                plain_button("footer-new-terminal", self.terminal_open, &look)
                    .children(ring)
                    .named(Role::Button, hint.clone())
                    .children(minicode_ui::locator::locator(
                        cx,
                        minicode_ui::locator::Target::Press,
                        Some("footer-new-terminal".into()),
                        hint.clone().into(),
                    ))
                    .tooltip(tooltip(hint))
                    .when(!available, |button| {
                        button.opacity(minicode_theme::OPACITY.disabled)
                    })
                    .when(available, |button| {
                        button
                            .track_button(&self.terminal_button)
                            .on_click(move |_, window, cx| {
                                dispatch(
                                    if active {
                                        Action::ToggleTerminal(None)
                                    } else {
                                        Action::NewTerminal
                                    },
                                    window,
                                    cx,
                                )
                            })
                    })
                    .child(Icon::new(
                        HugeIcon::Terminal,
                        px(ENTRY_ICON),
                        if self.terminal_open {
                            look.text
                        } else {
                            plain_ink(&look)
                        },
                    ))
                    .when(!compact, |button| {
                        button.child(
                            div()
                                .debug_selector(|| "footer-terminal-label".into())
                                .child(TERMINAL),
                        )
                    }),
            )
            .into_any_element()
    }

    fn running_menu(&self, cx: &mut Context<Self>) -> AnyElement {
        let weak = cx.weak_entity();
        let menu = ActionMenu::new(
            "running-terminals-menu",
            Anchor::Slot(self.terminal_anchor.clone()),
            "Running terminals",
            move |reason, window, cx| {
                let _ = weak.update(cx, |footer, cx| {
                    footer.terminal_menu = false;
                    if reason == Dismiss::Escape {
                        footer.terminal_button.focus(window, cx);
                    }
                    cx.notify();
                });
            },
        )
        .align(Align::End)
        .width(px(RUNNING_MENU));
        self.terminals
            .iter()
            .fold(menu, |menu, terminal| {
                let id = terminal.id.clone();
                let dispatch = self.dispatch.clone();
                let weak = cx.weak_entity();
                menu.entry(
                    MenuItem::new(terminal.process.clone(), move |window, cx| {
                        let _ = weak.update(cx, |footer, cx| {
                            footer.terminal_menu = false;
                            cx.notify();
                        });
                        dispatch(Action::ToggleTerminal(Some(id.clone())), window, cx);
                    })
                    .icon(HugeIcon::Terminal)
                    .hint(terminal.label.clone()),
                )
            })
            .into_any_element()
    }
}
