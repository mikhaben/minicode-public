use std::rc::Rc;

use gpui::{App, Context, Window};
use minicode_ui::popover::AnchorSlot;

pub use minicode_app_client::rules::terminal_tabs::RunningTerminal;

mod entries;

pub enum Action {
    NewTerminal,
    ToggleTerminal(Option<String>),
}

pub type Dispatch = Rc<dyn Fn(Action, &mut Window, &mut App)>;

pub struct TerminalFooter {
    terminals: Vec<RunningTerminal>,
    terminal_open: bool,
    terminal_available: bool,
    terminal_active: bool,
    terminal_menu: bool,
    terminal_anchor: AnchorSlot,
    terminal_button: minicode_ui::focus::ButtonFocus,
    dispatch: Dispatch,
}

impl TerminalFooter {
    pub fn new(dispatch: Dispatch, cx: &mut Context<Self>) -> Self {
        Self {
            terminals: Vec::new(),
            terminal_open: false,
            terminal_available: false,
            terminal_active: false,
            terminal_menu: false,
            terminal_anchor: AnchorSlot::default(),
            terminal_button: minicode_ui::focus::ButtonFocus::new(cx),
            dispatch,
        }
    }

    pub fn set_terminals(
        &mut self,
        terminals: Vec<RunningTerminal>,
        open: bool,
        active: bool,
        available: bool,
        cx: &mut Context<Self>,
    ) {
        if self.terminals == terminals
            && self.terminal_open == open
            && self.terminal_active == active
            && self.terminal_available == available
        {
            return;
        }
        self.terminals = terminals;
        self.terminal_open = open;
        self.terminal_active = active;
        self.terminal_available = available;
        cx.notify();
    }
}
