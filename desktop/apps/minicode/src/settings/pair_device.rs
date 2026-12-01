use crate::machine::Machine;
mod capture;
use gpui::{
    ClipboardItem, Context, Entity, EventEmitter, Render, Subscription, Task, Window, div,
    prelude::*, px,
};
use minicode_app_client::rules::pairing_qr::minted_at;
use minicode_connection::minicode_client::Step;
use minicode_connection::minicode_protocol::auth::{
    AuthDevicesTopic, AuthPairingCreate, DeviceView, PairingCreateParams, PairingCreated,
};
use minicode_connection::minicode_protocol::backend::NoParams;
use minicode_ui::modal::{Modal, Motion, Phase};
use minicode_ui::qr::{QrCode, QrLook};
use minicode_ui::step_dialog::{DialogLook, StepDialog};
use minicode_ui::type_scale::{LEADING_RELAXED, PX_12, PX_13, TypeScaled};
use minicode_ui::{Button, Field, FieldKind, theme};

pub struct Closed;
pub struct PairDevice {
    machine: Machine,
    hub_name: String,
    _name_changed: Option<Subscription>,
    pub code: Option<PairingCreated>,
    pub error: Option<String>,
    busy: bool,
    work: Option<Task<()>>,
    expiry: Option<Task<()>>,
    devices: Option<Task<()>>,
    known: Option<std::collections::HashSet<String>>,
    paired: Option<DeviceView>,
    expired: bool,
    base: Entity<Field>,
    copied_link: bool,
    copied_timer: Option<Task<()>>,
    selection: minicode_ui::text_selection::Selection,
    _base: Subscription,
    dialog_focus: minicode_ui::modal::ModalFocus,
}
impl EventEmitter<Closed> for PairDevice {}

impl PairDevice {
    pub fn new(machine: Machine, cx: &mut Context<Self>) -> Self {
        let base = cx.new(|cx| {
            let mut field = Field::new(FieldKind::SingleLine, cx);
            field.set_label("HTTPS address");
            field.set_placeholder("https://minicode.example.dev", cx);
            field
        });
        let base_changes = cx.observe(&base, |_, _, cx| cx.notify());
        let mut dialog = Self {
            machine,
            hub_name: "This Mac".into(),
            _name_changed: None,
            code: None,
            error: None,
            busy: false,
            work: None,
            expiry: None,
            devices: None,
            known: None,
            paired: None,
            expired: false,
            base,
            copied_link: false,
            copied_timer: None,
            selection: minicode_ui::text_selection::Selection::new(cx),
            _base: base_changes,
            dialog_focus: minicode_ui::modal::ModalFocus::new(cx),
        };
        let subscribed = dialog
            .machine
            .subscribe::<AuthDevicesTopic>(NoParams {}, cx);
        dialog.devices = Some(cx.spawn(async move |dialog, cx| {
            let mut feed = match subscribed {
                Ok(feed) => feed,
                Err(error) => {
                    let _ = dialog.update(cx, |dialog, cx| {
                        dialog.error = Some(error.to_string());
                        cx.notify();
                    });
                    return;
                }
            };
            while let Some(step) = feed.next().await {
                if dialog
                    .update(cx, |dialog, cx| {
                        match step {
                            Ok(Step::Snapshot { data, .. } | Step::Event { data, .. }) => {
                                if let (Some(code), Some(known)) = (&dialog.code, &dialog.known) {
                                    if !dialog.expired {
                                        dialog.paired = data
                                            .devices
                                            .iter()
                                            .find(|device| {
                                                !known.contains(&device.device_id)
                                                    && device.created_at
                                                        >= minted_at(code.expires_at)
                                            })
                                            .cloned();
                                    }
                                } else {
                                    dialog.known = Some(
                                        data.devices
                                            .iter()
                                            .map(|device| device.device_id.clone())
                                            .collect(),
                                    );
                                }
                            }
                            Err(error) => dialog.error = Some(error.to_string()),
                            Ok(_) => {
                                dialog.error =
                                    Some("Device updates ended; reopen pairing to reconnect".into())
                            }
                        }
                        cx.notify();
                    })
                    .is_err()
                {
                    return;
                }
            }
        }));
        dialog
    }

    pub fn create(&mut self, cx: &mut Context<Self>) {
        if self.busy {
            return;
        }
        let base = self.base.read(cx).text().trim().to_owned();
        if !base.starts_with("https://") {
            self.error = Some("Enter an HTTPS address".into());
            cx.notify();
            return;
        }
        self.busy = true;
        self.error = None;
        self.code = None;
        self.copied_link = false;
        self.copied_timer = None;
        self.selection.clear(cx);
        self.expiry = None;
        let params = PairingCreateParams {
            base: Some(base),
            tailscale: None,
        };
        let request = self.machine.request::<AuthPairingCreate>(params, cx);
        self.work = Some(cx.spawn(async move |dialog, cx| {
            let result = request.await;
            let _ = dialog.update(cx, |dialog, cx| {
                dialog.busy = false;
                match result {
                    Ok(code) => {
                        dialog.code = Some(code);
                        dialog.expired = false;
                        dialog.expiry = Some(cx.spawn(async move |dialog, cx| {
                            loop {
                                cx.background_executor()
                                    .timer(std::time::Duration::from_secs(1))
                                    .await;
                                let expired = dialog.update(cx, |dialog, cx| {
                                    dialog.expired = dialog.code.as_ref().is_none_or(|code| {
                                        Self::expired_at(
                                            code,
                                            jiff::Timestamp::now().as_millisecond(),
                                        )
                                    });
                                    cx.notify();
                                    dialog.expired
                                });
                                if expired.unwrap_or(true) {
                                    break;
                                }
                            }
                        }));
                    }
                    Err(error) => dialog.error = Some(error.to_string()),
                }
                cx.notify();
            });
        }));
        cx.notify();
    }

    pub fn expired_at(code: &PairingCreated, daemon_now_ms: i64) -> bool {
        daemon_now_ms >= code.expires_at
    }

    pub(crate) fn follow_hub(
        &mut self,
        page: &Entity<super::machines::MachinesPage>,
        cx: &mut Context<Self>,
    ) {
        self.hub_name = page.read(cx).hub_name();
        self._name_changed = Some(cx.observe(page, |dialog, page, cx| {
            let name = page.read(cx).hub_name();
            if name != dialog.hub_name {
                dialog.hub_name = name;
                cx.notify();
            }
        }));
    }

    fn copy(&mut self, cx: &mut Context<Self>) {
        if self.copied_link {
            return;
        }
        let Some(code) = &self.code else {
            return;
        };
        cx.write_to_clipboard(ClipboardItem::new_string(code.link.clone()));
        self.copied_link = true;
        self.copied_timer = Some(cx.spawn(async move |dialog, cx| {
            cx.background_executor()
                .timer(std::time::Duration::from_millis(1500))
                .await;
            let _ = dialog.update(cx, |dialog, cx| {
                dialog.copied_link = false;
                cx.notify();
            });
        }));
        cx.notify();
    }
}

impl Render for PairDevice {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let look = *theme(cx);
        let weak = cx.weak_entity();
        let mut dialog_look = DialogLook::minicode(&look, 0.85);
        dialog_look.top = Some(DialogLook::STEP_FLOW_TOP);
        if self.paired.is_none() && self.code.is_none() {
            dialog_look.gap = px(8.);
        }
        let mut dialog = StepDialog::new(
            "pair-device",
            if self.paired.is_some() {
                "Device paired"
            } else {
                "Pair a device"
            },
            Vec::new(),
            0,
            dialog_look,
            Modal {
                id: "pair-device".into(),
                scrim: look.scrim,
                ease: minicode_theme::MOTION.ease,
                blur: None,
                motion: Motion::Lift,
                phase: Phase::Entering,
                opening: 0,
            },
            &self.dialog_focus,
            move |_, cx| {
                let _ = weak.update(cx, |_, cx| cx.emit(Closed));
            },
        );
        if let Some(device) = &self.paired {
            dialog = dialog.child(format!("{} is paired", device.name)).next(
                Button::primary("pair-done", "Done")
                    .on_click(cx.listener(|_, _, _, cx| cx.emit(Closed))),
            );
        } else if let Some(code) = &self.code {
            let content = div()
                .flex()
                .items_start()
                .gap_4()
                .child(div().w(px(212.)).flex_shrink_0().children(
                    code.qr
                        .as_ref()
                        .map(|qr| QrCode::new(qr, QrLook::minicode(&look)).expired(self.expired)),
                ).when(code.qr.is_none(), |view| view.child(div().size(px(212.)).flex().items_center().justify_center().bg(look.fill_subtle).rounded(minicode_theme::RADIUS_DESKTOP.md).child(minicode_ui::icon::Icon::new(minicode_ui::icon::HugeIcon::QrCode, px(48.), look.text_tertiary)))))
                .child(div().flex_1().min_w_0().flex().flex_col().gap_3().child("Scan with Minicode on your iPhone, or open the pairing link on another device.")
                .child(div().text_step(PX_12).text_color(look.text_tertiary).child("Pairing link"))
                .child(div().flex().items_center().gap_2().rounded(minicode_theme::RADIUS_DESKTOP.md).border_1().border_color(look.stroke_control).px_3().py_2()
                        .child(div().flex_1().min_w_0().overflow_hidden().whitespace_nowrap().font_family(minicode_ui::font::mono_family(cx)).text_step(PX_12).child(minicode_ui::text_selection::selectable_text(Some(&self.selection), "pairing-selectable-link".into(), code.link.clone().into(), gpui::StyledText::new(code.link.clone()))))
                        .child(
                            minicode_ui::IconButton::new(
                                "copy-pair-link",
                                if self.copied_link { minicode_ui::HugeIcon::Check } else { minicode_ui::HugeIcon::Copy },
                                px(14.),
                                if self.copied_link {
                                    "Copied"
                                } else {
                                    "Copy link"
                                },
                            )
                            .disabled(self.copied_link)
                            .on_click(cx.listener(|dialog, _, _, cx| dialog.copy(cx))),
                        ),
                ).child(div().text_step(PX_12).text_color(look.text_tertiary).child(if self.expired { "Code expired. Create a new one.".into() } else { let seconds = ((code.expires_at - jiff::Timestamp::now().as_millisecond()).max(0) + 999) / 1000; format!("Expires in {}:{:02} · works once", seconds / 60, seconds % 60) })).child(div().text_step(PX_12).text_color(look.text_secondary).child(if self.expired { "" } else { "Waiting for a device to pair…" })));
            dialog = dialog
                .child(content)
                .child(div().text_step(PX_12).text_color(look.text_tertiary).child("Paired devices get full access to this machine’s backend. Only pair devices you own."))
                .back(Button::secondary("pair-back", "Back").on_click(cx.listener(
                    |dialog, _, _, cx| {
                        dialog.code = None;
                        dialog.expiry = None;
                        dialog.expired = false;
                        cx.notify();
                    },
                )))
                ;
            if self.expired {
                dialog = dialog.next(
                    Button::primary("new-pairing-code", "New code")
                        .disabled(self.busy)
                        .on_click(cx.listener(|dialog, _, _, cx| dialog.create(cx))),
                );
            }
        } else {
            dialog = dialog
                .child(
                    div()
                        .pb(px(12.))
                        .child(
                            div()
                                .text_step(PX_13.with_leading(LEADING_RELAXED))
                                .text_color(look.text_tertiary)
                                .child(format!(
                                    "Use the HTTPS address you set up for Minicode Public on {}.",
                                    self.hub_name
                                )),
                        )
                        .child(self.base.clone()),
                )
                .back(
                    Button::ghost("pair-cancel", "Cancel")
                        .on_click(cx.listener(|_, _, _, cx| cx.emit(Closed))),
                )
                .next(
                    Button::primary(
                        "create-pairing-code",
                        if self.busy {
                            "Creating code…"
                        } else {
                            "Show code"
                        },
                    )
                    .icon(minicode_ui::HugeIcon::QrCode)
                    .disabled(self.busy || self.base.read(cx).text().trim().is_empty())
                    .on_click(cx.listener(|dialog, _, _, cx| dialog.create(cx))),
                );
        }
        dialog.children(
            self.error
                .clone()
                .map(|error| div().text_step(PX_12).text_color(look.failed).child(error)),
        )
    }
}

#[cfg(test)]
mod control_tests;

#[cfg(test)]
mod motion_tests {
    use gpui::AppContext;
    #[gpui::test]
    fn the_pairing_modal_lift_settles_and_restarts(cx: &mut gpui::TestAppContext) {
        let fixture = crate::settings::flow_tests::Fixture::new(cx);
        let dialog = cx.new(|cx| super::PairDevice::new(fixture.machine.clone(), cx));
        crate::objective_editor::tests::assert_owner_lift(dialog, "pair-device", 0.85, cx);
    }
}
