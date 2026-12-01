use super::*;

#[cfg(test)]
#[path = "side_panel_layout_tests.rs"]
mod layout_tests;

impl Workspace {
    pub(super) fn sync_sidebar_mode(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let in_rail = self.sessions_in_rail(cx);
        let left_rail = self.sidebar_in_rail && !in_rail;
        self.sidebar_in_rail = in_rail;
        if left_rail {
            self.sidebar = Sidebar::Sessions;
        } else if in_rail && self.sidebar == Sidebar::Sessions {
            self.sidebar = Sidebar::Explorer;
            self.ensure_tree(window, cx);
        }
    }

    pub(super) fn show_panel(
        &mut self,
        sidebar: Sidebar,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.column_open(cx) {
            self.toggle_session_sidebar(cx);
        }
        self.show_sidebar(sidebar, window, cx);
    }

    pub(super) fn load_failure_lines(&self, theme: &minicode_theme::Theme) -> Vec<AnyElement> {
        self.load_failures
            .lines(self.sessions.projects())
            .into_iter()
            .enumerate()
            .map(|(index, line)| {
                div()
                    .debug_selector(move || format!("rail-load-failure-{index}"))
                    .px(px(12.))
                    .py(px(4.))
                    .text_step(STATUS_TEXT)
                    .text_color(theme.text_tertiary)
                    .child(SharedString::from(line))
                    .into_any_element()
            })
            .collect()
    }

    pub(super) fn listed_bucket(&self, cx: &gpui::App) -> NavigatorBucket {
        if self.sessions_in_rail(cx) || !self.layout.rail_open {
            NavigatorBucket::All
        } else {
            self.bucket
        }
    }

    pub(super) fn shown_sidebar(&self, cx: &gpui::App) -> Sidebar {
        match self.sidebar {
            Sidebar::Sessions if self.sessions_in_rail(cx) => Sidebar::Explorer,
            sidebar => sidebar,
        }
    }

    pub(super) fn session_rows(
        &mut self,
        theme: &minicode_theme::Theme,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let chrome = self.chrome_in_rail_list(cx);
        let empty = (self.sessions.is_loaded() && self.rail_items.is_empty()).then(|| {
            match self.narrow.empty_message().or(self.empty_message(cx)) {
                Some(message) => rail::narrowed_empty(message, theme).into_any_element(),
                None => rail::empty_sessions(theme).into_any_element(),
            }
        });
        if chrome && self.rail_items.is_empty() {
            return div()
                .flex()
                .flex_col()
                .flex_1()
                .min_h_0()
                .child(self.rail_chrome(theme, window, cx))
                .children(empty)
                .into_any_element();
        }
        if let Some(empty) = empty {
            return empty;
        }
        if self.dragging.is_lifting() && !cx.has_active_drag() {
            self.cancel_lift(cx);
        }
        let lifting = self.dragging.is_lifting();
        div()
            .flex()
            .flex_col()
            .flex_1()
            .min_h_0()
            .debug_selector(|| "rail-session-list".to_owned())
            .relative()
            .overflow_hidden()
            .capture_any_mouse_down(cx.listener(|workspace, _, _, cx| workspace.press_list(cx)))
            .on_drag_move(cx.listener(|workspace, event, _, cx| workspace.lift_moved(event, cx)))
            .on_modifiers_changed(cx.listener(
                |workspace, event: &gpui::ModifiersChangedEvent, _, cx| {
                    workspace.lift_modifiers(event.modifiers, cx)
                },
            ))
            .children(lifting.then(|| drag::release(cx)))
            .on_scroll_wheel(
                cx.listener(|workspace, event: &gpui::ScrollWheelEvent, _, cx| {
                    if !touch_without_scroll(event) && workspace.close_list_menus() {
                        cx.notify();
                    }
                }),
            )
            .child(
                div().flex().flex_1().min_h_0().child(
                    list(
                        self.rail.state().clone(),
                        cx.processor(|workspace, index, window, cx| {
                            let row = workspace.render_rail_item(index, window, cx);
                            if index > 0 || !workspace.chrome_in_rail_list(cx) {
                                return row;
                            }
                            let theme = *minicode_ui::theme(cx);
                            div()
                                .flex()
                                .flex_col()
                                .w_full()
                                .child(workspace.rail_chrome(&theme, window, cx))
                                .child(row)
                                .into_any_element()
                        }),
                    )
                    .pt(rail::list_pad_top(chrome))
                    .flex_1()
                    .min_w_0()
                    .h_full(),
                ),
            )
            .children(self.sticky_rail_header(window, cx))
            .child(self.rail.scrollbar())
            .into_any_element()
    }

    pub(super) fn panel_rows(
        &mut self,
        sidebar: Sidebar,
        theme: &minicode_theme::Theme,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        if sidebar == Sidebar::Sessions {
            return self.session_rows(theme, window, cx);
        }
        let in_project = self.tree_root(cx).is_some_and(|root| {
            minicode_display::paths::looks_like_project(&crate::scope::host_path(&root).1)
        });
        if !in_project {
            return rail::no_project_folder(theme).into_any_element();
        }
        let view: Option<AnyView> = match sidebar {
            Sidebar::Explorer => self.tree.as_ref().map(|tree| tree.view.clone().into()),
            Sidebar::Changes => self
                .changes
                .as_ref()
                .map(|changes| changes.view.clone().into()),
            Sidebar::History => self
                .changes
                .as_ref()
                .map(|changes| changes.graph.clone().into()),
            Sidebar::Sessions => None,
        };
        div()
            .flex()
            .flex_col()
            .flex_1()
            .min_h_0()
            .children(view.map(|view| view.cached(super::panes::pane().min_h_0())))
            .into_any_element()
    }
}
