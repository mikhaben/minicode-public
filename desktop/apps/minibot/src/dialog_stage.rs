use std::rc::Rc;

use gpui::{
    AnyView, AppContext, Context, Entity, IntoElement, ParentElement, Render, Styled, Window, div,
};
use jiff::tz::TimeZone;
use minicode_app_client::rules::machine_status::LinkState;
use minicode_connection::machines::MachineId;
use minicode_connection::minicode_protocol::auth::PairingCreated;
use minicode_platform::date::SystemDateText;
use serde_json::json;

use crate::background::{BackgroundStops, StopAnswer};
use crate::machine_choice::{MachinePicker, MachineRow};
use crate::machine_dialogs::{ConfirmDialog, Confirmed, MachineDialog};
use crate::machines::{MachineTile, MachinesPage};

const NOW: i64 = 1_800_000_000_000;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Stage {
    MachineConfirm,
    MachineIdentity,
    PairMachine,
    PairDevice,
    PairDeviceCode,
    PairDeviceRemote,
    BackgroundStop,
    BackgroundRefused,
    MachinePicker,
}

impl Stage {
    pub const ALL: [Stage; 9] = [
        Stage::MachineConfirm,
        Stage::MachineIdentity,
        Stage::PairMachine,
        Stage::PairDevice,
        Stage::PairDeviceCode,
        Stage::PairDeviceRemote,
        Stage::BackgroundStop,
        Stage::BackgroundRefused,
        Stage::MachinePicker,
    ];

    pub fn name(self) -> &'static str {
        match self {
            Stage::MachineConfirm => "machine-confirm",
            Stage::MachineIdentity => "machine-identity",
            Stage::PairMachine => "pair-machine",
            Stage::PairDevice => "pair-device",
            Stage::PairDeviceCode => "pair-device-code",
            Stage::PairDeviceRemote => "pair-device-remote",
            Stage::BackgroundStop => "background-stop",
            Stage::BackgroundRefused => "background-refused",
            Stage::MachinePicker => "machine-picker",
        }
    }
}

pub struct Host(AnyView);

impl Render for Host {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let tokens = cx.global::<minicode_theme::MiniTokens>();
        div()
            .size_full()
            .bg(tokens.panel)
            .font_family(tokens.font_ui)
            .text_color(tokens.ink)
            .child(self.0.clone())
    }
}

fn tile(local: bool) -> MachineTile {
    MachineTile {
        id: if local {
            MachineId::local()
        } else {
            MachineId("boreal".into())
        },
        name: if local { "Studio" } else { "Boreal" }.into(),
        address: if local { "This Mac" } else { "boreal.example" }.into(),
        local,
        connect_again: None,
        own: None,
    }
}

fn machines(stage: Stage, window: &mut Window, cx: &mut Context<Host>) -> Entity<MachinesPage> {
    let page = cx.new(|_| {
        MachinesPage::new(
            Rc::new(|| NOW),
            Box::new(SystemDateText::new(Some("en-US"))),
            TimeZone::UTC,
        )
    });
    page.update(cx, |page, cx| {
        page.set_tiles(vec![tile(true), tile(false)], cx);
        page.update_panel(&MachineId::local(), |panel| panel.online = true, cx);
        match stage {
            Stage::MachineConfirm => {
                page.dialog = Some(MachineDialog::Confirm(ConfirmDialog {
                    title: "Remove Boreal?".into(),
                    body: "This Mac forgets Boreal. Pair it again to bring it back.".into(),
                    label: "Remove",
                    danger: true,
                    then: Confirmed::Disconnect(MachineId("boreal".into())),
                }))
            }
            Stage::MachineIdentity => page.edit_machine(&tile(true), window, cx),
            Stage::PairMachine => page.open_pair_machine(
                "Add a machine",
                "https://boreal.example/pair-public#code=SYNTHETIC",
                window,
                cx,
            ),
            Stage::PairDevice => page.open_pair_device(&tile(true), window, cx),
            Stage::PairDeviceCode => {
                page.open_pair_device(&tile(true), window, cx);
                page.pairing_created(
                    Ok(PairingCreated {
                        code: "ABCD".into(),
                        expires_at: NOW + 300_000,
                        link: "https://studio.example/pair-public#code=ABCD-SYNTHETIC".into(),
                        qr: None,
                    }),
                    cx,
                );
            }
            Stage::PairDeviceRemote => page.open_pair_device(&tile(false), window, cx),
            _ => unreachable!("{stage:?} is not a machine dialog"),
        }
    });
    page
}

fn background(stage: Stage, cx: &mut Context<Host>) -> Entity<BackgroundStops> {
    let home = serde_json::from_value(json!({
        "projectId": "p", "app": "minibot", "revision": 1, "createdAt": 0, "updatedAt": 0, "status": "idle",
        "session": { "id": "root", "title": "Mini", "cwd": "/synthetic", "harness": "claude",
            "model": "claude:opus", "modelSettings": {}, "runtimeMode": "supervised", "blocks": [],
            "backgroundTasks": ["pnpm dev"] }
    }))
    .expect("a synthetic home session");
    let stops = cx.new(|_| {
        let mut stops = BackgroundStops::new("root", true);
        stops.session(Some(&home));
        stops.projects(vec!["p".into()]);
        stops.agents(Vec::new());
        stops.active(Vec::new());
        stops
    });
    stops.update(cx, |stops, cx| {
        stops.ask(cx);
        if stage == Stage::BackgroundRefused {
            stops.confirm(cx);
            let id = stops.command_id().expect("a stop was sent");
            stops.answer(
                &id,
                StopAnswer::Refused("The machine refused to stop pnpm dev.".into()),
                cx,
            );
        }
    });
    stops
}

fn picker(cx: &mut Context<Host>) -> Entity<MachinePicker> {
    let picker = cx.new(|_| MachinePicker::default());
    picker.update(cx, |picker, cx| {
        picker.show(
            vec![
                MachineRow {
                    id: MachineId::local(),
                    name: "Studio".into(),
                    status: LinkState::Open,
                },
                MachineRow {
                    id: MachineId("boreal".into()),
                    name: "Boreal".into(),
                    status: LinkState::Connecting,
                },
            ],
            Some(MachineId::local()),
            cx,
        )
    });
    picker
}

pub fn stage(stage: Stage, window: &mut Window, cx: &mut Context<Host>) -> Host {
    Host(match stage {
        Stage::MachineConfirm
        | Stage::MachineIdentity
        | Stage::PairMachine
        | Stage::PairDevice
        | Stage::PairDeviceCode
        | Stage::PairDeviceRemote => machines(stage, window, cx).into(),
        Stage::BackgroundStop | Stage::BackgroundRefused => background(stage, cx).into(),
        Stage::MachinePicker => picker(cx).into(),
    })
}
