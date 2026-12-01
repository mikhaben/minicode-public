use std::collections::{HashMap, HashSet};
use std::rc::Rc;
use std::time::Duration;

use gpui::{
    App, Context, Hsla, IntoElement, ParentElement, SharedString, Styled, Subscription, Task,
    Window, div, px,
};
use minicode_app_client::rules::machine_states::{MachineGraces, ssh_open, ssh_state};
use minicode_app_client::rules::machine_status::{
    BannerAction, BannerContext, Clock as StatusClock, ConnectionLine, ConnectionState,
    ConnectionTone, connection_line, connection_tone,
};
use minicode_connection::minicode_protocol::remote::{MachineIdParams, MachinesConnect};
use minicode_theme::Theme;
use minicode_ui::icon::{HugeIcon, Icon};
use minicode_ui::menu::{MenuItem, MenuStatus, RowAction};
use minicode_ui::status_dot::status_dot;

use super::Workspace;
use crate::notice;

#[path = "machine_states_identity.rs"]
pub(crate) mod identities;
#[path = "machine_states_routes.rs"]
mod routes;
#[path = "machine_states_storage.rs"]
pub(crate) mod storage;
#[path = "machine_states_notice.rs"]
pub(crate) mod update_notice;

const CONNECTIONS_PAGE: &str = "machines";

#[derive(Default)]
pub(super) struct MachineStates {
    identities: identities::Identities,
    disks: storage::Disks,
    graces: MachineGraces,
    shown: HashMap<String, ConnectionState>,
    open: HashSet<String>,
    wake: Option<(i64, Task<()>)>,
    _peers_changed: Option<Subscription>,
    _service_changed: Option<Subscription>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MachineChoice {
    pub env: Option<String>,
    pub name: String,
    pub state: ConnectionState,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MachineStatusLine {
    pub word: &'static str,
    pub detail: Option<String>,
    pub failed: bool,
    pub action: Option<BannerAction>,
}

impl MachineStatusLine {
    fn of(line: ConnectionLine, state: &ConnectionState) -> MachineStatusLine {
        MachineStatusLine {
            word: line.word,
            detail: line.detail,
            failed: connection_tone(state) == ConnectionTone::Failed,
            action: line.action,
        }
    }

    pub fn text(&self) -> String {
        match &self.detail {
            Some(detail) => format!("{} · {detail}", self.word),
            None => self.word.to_owned(),
        }
    }
}

pub fn dot_tone(state: &ConnectionState) -> ConnectionTone {
    match state {
        ConnectionState::Connecting { progress: None } => ConnectionTone::On,
        state => connection_tone(state),
    }
}

pub fn pulses(tone: ConnectionTone) -> bool {
    tone == ConnectionTone::Pending
}

const MACHINE_ICON: f32 = 14.;

pub fn status_icon(
    selector: SharedString,
    glyph: HugeIcon,
    tone: ConnectionTone,
    theme: &Theme,
) -> impl IntoElement + use<> {
    div()
        .relative()
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .child(Icon::new(glyph, px(MACHINE_ICON), theme.text_tertiary))
        .child(status_dot(
            selector,
            dot_ink(tone, theme),
            theme.bg,
            pulses(tone),
        ))
}

impl Workspace {
    pub(super) fn sync_machine_states(&mut self, cx: &mut Context<Self>) {
        let now = self.connection_clock.now_ms(cx);
        let local = self.shown_connection.clone();
        let local_open = self.link_open();
        let peers = self.peers(cx);
        let machines = self
            .machine
            .as_ref()
            .map(|machine| machine.machines.clone());
        let graces = &mut self.machine_states.graces;
        let mut states: HashMap<_, _> = self
            .machine_rows
            .iter()
            .map(|row| {
                let state = ssh_state(row, &local, notice::THIS_COMPUTER, |link| {
                    graces.state(&row.environment_id, link, now)
                });
                (row.environment_id.clone(), state)
            })
            .collect();
        let mut open: HashSet<_> = self
            .machine_rows
            .iter()
            .filter(|row| ssh_open(row, local_open))
            .map(|row| row.environment_id.clone())
            .collect();
        for peer in &peers {
            open.remove(&peer.environment_id);
            let state = if !peer.paired() {
                if cx
                    .try_global::<crate::machine_services::MachineServices>()
                    .is_some_and(|services| {
                        services
                            .peers
                            .read(cx)
                            .disconnected_here(&peer.environment_id)
                    })
                {
                    ConnectionState::Disconnected
                } else {
                    ConnectionState::Unpaired
                }
            } else if let Some((status, checking)) = machines
                .as_ref()
                .map(|machines| machines.read(cx))
                .and_then(|machines| {
                    let id = peer.machine();
                    Some((machines.status(&id)?, machines.checking(&id)))
                })
            {
                let link = super::link_state(status);
                if link == minicode_app_client::rules::machine_status::LinkState::Open {
                    open.insert(peer.environment_id.clone());
                }
                graces.peer_state(&peer.environment_id, link, checking, now)
            } else {
                graces.state(
                    &peer.environment_id,
                    minicode_app_client::rules::machine_status::LinkState::Connecting,
                    now,
                )
            };
            states.insert(peer.environment_id.clone(), state);
        }
        let mut listed = self
            .machine_rows
            .iter()
            .map(|row| row.environment_id.as_str())
            .collect::<Vec<_>>();
        listed.extend(peers.iter().map(|peer| peer.environment_id.as_str()));
        graces.keep(&listed);
        self.machine_states.shown = states;
        self.machine_states.open = open;
        self.sync_machine_identities(cx);
        self.wake_machine_states(cx);
        self.sync_machine_choices(cx);
        cx.notify();
    }

    fn wake_machine_states(&mut self, cx: &mut Context<Self>) {
        let Some(at) = self.machine_states.graces.next_deadline_ms() else {
            self.machine_states.wake = None;
            return;
        };
        if self
            .machine_states
            .wake
            .as_ref()
            .is_some_and(|(due, _)| *due == at)
        {
            return;
        }
        let wait = Duration::from_millis((at - self.connection_clock.now_ms(cx)).max(0) as u64);
        let task = cx.spawn(async move |workspace, cx| {
            cx.background_executor().timer(wait).await;
            let _ = workspace.update(cx, |workspace, cx| {
                workspace.machine_states.wake = None;
                let now = workspace.connection_clock.now_ms(cx);
                workspace.machine_states.graces.advance(now);
                workspace.sync_machine_states(cx);
            });
        });
        self.machine_states.wake = Some((at, task));
    }

    pub(super) fn machine_choices_with_states(&self, cx: &App) -> Vec<MachineChoice> {
        let peers = self.peers(cx);
        if self.machine_rows.is_empty() && peers.is_empty() {
            return Vec::new();
        }
        let local = MachineChoice {
            env: None,
            name: self.local_name(),
            state: self.shown_connection.clone(),
        };
        std::iter::once(local)
            .chain(
                self.machine_rows
                    .iter()
                    .filter(|row| {
                        !peers
                            .iter()
                            .any(|peer| peer.environment_id == row.environment_id)
                    })
                    .map(|row| {
                        let state = self.shown_machine_state(&row.environment_id);
                        MachineChoice {
                            env: Some(row.environment_id.clone()),
                            name: self.identity_name(Some(&row.environment_id), &row.name, false),
                            state,
                        }
                    }),
            )
            .chain(peers.iter().map(|peer| {
                let state = self.shown_machine_state(&peer.environment_id);
                MachineChoice {
                    env: Some(peer.environment_id.clone()),
                    name: self.identity_name(Some(&peer.environment_id), &peer.name, true),
                    state,
                }
            }))
            .collect()
    }

    pub(super) fn shown_machine_state(&self, env: &str) -> ConnectionState {
        self.machine_states
            .shown
            .get(env)
            .cloned()
            .unwrap_or(ConnectionState::Connecting { progress: None })
    }

    pub(super) fn machine_open(&self, env: &str) -> bool {
        self.machine_states.open.contains(env)
    }

    pub(super) fn lists_machine(&self, env: &str) -> bool {
        self.machine_states.shown.contains_key(env)
    }

    pub(super) fn machine_line(
        &self,
        state: &ConnectionState,
        cx: &gpui::App,
    ) -> Option<MachineStatusLine> {
        let context = BannerContext {
            clock: StatusClock {
                now_ms: self.connection_clock.now_ms(cx),
                tz: &self.clock.tz,
                text: self.clock.text.as_ref(),
            },
            device: notice::DEVICE_WORD,
            saved_at_ms: None,
        };
        connection_line(state, &context).map(|line| MachineStatusLine::of(line, state))
    }

    pub fn run_machine_action(
        &mut self,
        env: Option<&str>,
        action: BannerAction,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if env.is_some_and(|env| self.peers(cx).iter().any(|peer| peer.environment_id == env)) {
            if action != BannerAction::Retry
                || !env.is_some_and(|env| self.retry_paired_machine(env, cx))
            {
                self.open_settings_page(CONNECTIONS_PAGE, window, cx);
            }
            return;
        }
        let ssh = env.and_then(|env| {
            self.machine_rows
                .iter()
                .find(|row| row.environment_id == env)
                .map(|row| row.id.clone())
        });
        match (action, env, ssh) {
            (BannerAction::Retry, None, _) => self.retry_machine(cx),
            (BannerAction::Retry | BannerAction::Connect, Some(env), Some(id)) => {
                if action == BannerAction::Retry {
                    let now = self.connection_clock.now_ms(cx);
                    self.machine_states.graces.restart(env, now);
                    self.sync_machine_states(cx);
                }
                self.connect_machine(id, cx);
            }
            _ => self.open_settings_page(CONNECTIONS_PAGE, window, cx),
        }
    }

    pub(in crate::workspace) fn retry_paired_machine(
        &mut self,
        env: &str,
        cx: &mut Context<Self>,
    ) -> bool {
        if !self
            .peers(cx)
            .iter()
            .any(|peer| peer.environment_id == env && peer.paired())
        {
            return false;
        }
        let now = self.connection_clock.now_ms(cx);
        self.machine_states.graces.restart(env, now);
        if let Some(machine) = self.machine.as_ref() {
            machine
                .machines
                .read(cx)
                .reconnect(&minicode_connection::machines::MachineId(env.to_owned()));
        }
        self.sync_machine_states(cx);
        true
    }

    fn connect_machine(&mut self, id: String, cx: &mut Context<Self>) {
        let Some(local) = self.machine.clone() else {
            return;
        };
        let request = local.request::<MachinesConnect>(MachineIdParams { id }, cx);
        cx.spawn(async move |workspace, cx| {
            if let Err(error) = request.await {
                let _ = workspace.update(cx, |workspace, cx| {
                    workspace.report(format!("Connecting the machine failed: {error}"));
                    cx.notify();
                });
            }
        })
        .detach();
    }
}

pub fn dot_ink(tone: ConnectionTone, theme: &Theme) -> Hsla {
    match tone {
        ConnectionTone::On => theme.done,
        ConnectionTone::Pending => theme.text_tertiary,
        ConnectionTone::Failed => theme.failed,
        ConnectionTone::Off => theme.text_faint,
    }
}

pub struct ActionInk {
    pub fill: Hsla,
    pub hovered: Hsla,
    pub text: Hsla,
}

pub fn action_ink(action: BannerAction, theme: &Theme) -> ActionInk {
    if action == BannerAction::Retry {
        ActionInk {
            fill: theme.needs_tint,
            hovered: theme.needs_soft,
            text: theme.needs,
        }
    } else {
        ActionInk {
            fill: theme.fill_hover,
            hovered: theme.fill_selected,
            text: theme.text,
        }
    }
}

pub fn status_item(
    item: MenuItem,
    choice: &MachineChoice,
    line: Option<MachineStatusLine>,
    theme: &Theme,
    run: impl Fn(Option<&str>, BannerAction, &mut Window, &mut App) + 'static,
) -> MenuItem {
    let tone = dot_tone(&choice.state);
    let item = item.icon_dot(dot_ink(tone, theme), pulses(tone));
    let Some(line) = line else {
        return item;
    };
    let item = item.status(MenuStatus {
        word: line.word.into(),
        alert: line.failed,
        detail: line.detail.clone().map(Into::into),
    });
    let Some(action) = line.action else {
        return item;
    };
    let env = choice.env.clone();
    item.row_action(RowAction {
        label: action.label().into(),
        name: format!("{} {}", action.label(), choice.name).into(),
        alert: action == BannerAction::Retry,
        on_press: Rc::new(move |window, cx| run(env.as_deref(), action, window, cx)),
    })
}

pub fn pickable(state: &ConnectionState) -> bool {
    matches!(
        state,
        ConnectionState::Connected | ConnectionState::Connecting { .. }
    )
}

#[cfg(test)]
mod tests {
    use minicode_app_client::rules::machine_status::{Offline, Progress};

    use super::*;

    #[test]
    fn only_a_machine_that_is_connecting_pulses_its_dot() {
        let pulsing = |state: ConnectionState| pulses(dot_tone(&state));
        for progress in [
            Progress::Connecting,
            Progress::Reconnecting,
            Progress::Updating,
        ] {
            assert!(pulsing(ConnectionState::Connecting {
                progress: Some(progress)
            }));
        }
        assert!(!pulsing(ConnectionState::Connecting { progress: None }));
        assert!(!pulsing(ConnectionState::Connected));
        assert!(!pulsing(ConnectionState::Disconnected));
        assert!(!pulsing(ConnectionState::NeedsSignIn));
        assert!(!pulsing(ConnectionState::Offline(Offline::default())));
    }

    #[gpui::test]
    fn a_remote_machines_shown_notice_stays_two_seconds_though_its_link_opens_sooner(
        cx: &mut gpui::TestAppContext,
    ) {
        use gpui::AppContext;
        use minicode_app_client::rules::machine_status::connection_shown;

        let root = tempfile::tempdir().expect("isolated preferences");
        cx.update(|cx| crate::settings::runtime::init(root.path(), cx));
        let workspace = cx.new(|cx| {
            let mut workspace = Workspace::new(
                None,
                crate::device::DeviceSettings::load(root.path()),
                None,
                None,
                false,
                cx,
            );
            workspace.shown_connection = ConnectionState::Connected;
            workspace
        });
        let row = |connection: &str| -> super::super::RemoteMachine {
            serde_json::from_value(serde_json::json!({
                "id": "machine-far", "name": "Far", "ssh": { "target": "demo@far" },
                "environmentId": "far", "target": "linux-x64", "createdAt": 0,
                "connection": connection, "build": "b1"
            }))
            .expect("a machine row")
        };
        let set = |connection: &str, cx: &mut gpui::TestAppContext| {
            workspace.update(cx, |workspace, cx| {
                workspace.set_machines(vec![row(connection)], cx)
            });
        };
        let shown_at = |ms: u64, cx: &mut gpui::TestAppContext| {
            cx.executor().advance_clock(Duration::from_millis(ms));
            cx.run_until_parked();
            workspace.read_with(cx, |workspace, cx| {
                workspace
                    .machine_choices_with_states(cx)
                    .iter()
                    .find(|choice| choice.env.as_deref() == Some("far"))
                    .is_some_and(|choice| connection_shown(&choice.state))
            })
        };
        set("offline", cx);
        assert!(!shown_at(1_999, cx), "a dial stays quiet for two seconds");
        assert!(shown_at(1, cx), "the notice shows at 2,000 ms");
        cx.executor().advance_clock(Duration::from_millis(200));
        set("connected", cx);
        assert!(
            shown_at(1_700, cx),
            "at 3,900 ms the notice that showed at 2,000 ms is still up though the link opened at 2,200 ms"
        );
        assert!(!shown_at(200, cx), "at 4,100 ms the notice is gone");
    }
}
