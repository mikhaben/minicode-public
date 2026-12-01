use gpui::{AnyElement, App, Context, FontWeight, Role, SharedString, Window, div, prelude::*, px};
use minicode_connection::link::MachineStatus;
use minicode_connection::minicode_desktop_service::{Order, ServiceStatus, State};
use minicode_theme::{RADIUS_DESKTOP, Theme};
use minicode_ui::a11y::Named;
use minicode_ui::focus::{self, TracksButton};
use minicode_ui::icon::{HugeIcon, Icon};
use minicode_ui::locator::{Target, locator};
use minicode_ui::tooltip::tooltip;
use minicode_ui::type_scale::{LEADING_TIGHT, PX_11, PX_12, TypeScaled};

use crate::workspace::Workspace;

#[derive(Debug, PartialEq, Eq)]
struct Lines {
    title: &'static str,
    line: &'static str,
}

fn lines(info: &ServiceStatus, refusal: Option<&str>) -> Option<Lines> {
    let candidate = info.installed_build.as_ref().and_then(|_| info.order());
    let (title, line) = if refusal == Some("app_outdated") || candidate == Some(Order::Older) {
        ("Update Minicode", "Its backend is newer")
    } else if info.state == State::Failed || info.update_failed().is_some() {
        return None;
    } else if candidate == Some(Order::Newer) && info.update_ready() {
        ("Update ready", "Waiting for running work")
    } else {
        match candidate {
            Some(Order::Newer) => ("Update ready", "Restart backend to update"),
            Some(Order::Unordered) => ("Update available", "Confirm to install"),
            _ => return None,
        }
    };
    Some(Lines { title, line })
}

fn backend_update(cx: &App) -> Option<Lines> {
    let services = cx.try_global::<crate::machine_services::MachineServices>()?;
    let info = services.local.read(cx).info.as_ref()?;
    let refusal = match services
        .machines
        .read(cx)
        .status(&minicode_connection::machines::MachineId::local())
    {
        Some(MachineStatus::Failed { reason, .. }) => Some(reason.as_str()),
        _ => None,
    };
    lines(info, refusal)
}

pub(crate) fn backend_update_label(cx: &App) -> Option<SharedString> {
    let lines = backend_update(cx)?;
    Some(format!("{}, {}", lines.title, lines.line.to_lowercase()).into())
}

impl Workspace {
    pub(crate) fn render_backend_update_notice(
        theme: &Theme,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let lines = backend_update(cx)?;
        let name: SharedString = format!("{}: {}", lines.title, lines.line).into();
        let stop = focus::tab_stop(SharedString::from("rail-backend-update"), window, cx);
        let ring = stop
            .is_focus_visible(window)
            .then(|| focus::ring(RADIUS_DESKTOP.md, px(0.), theme.accent));
        let target = locator(
            cx,
            Target::Press,
            Some("rail-backend-update".into()),
            name.clone(),
        );
        let hovered = theme.fill_hover;
        Some(
            div()
                .id("rail-backend-update")
                .named(Role::Button, name)
                .relative()
                .track_button(&stop)
                .rounded(RADIUS_DESKTOP.md)
                .bg(theme.fill_selected)
                .mb(px(6.))
                .p(px(8.))
                .flex()
                .items_start()
                .gap(px(8.))
                .cursor_pointer()
                .hover(move |style| style.bg(hovered))
                .child(
                    div()
                        .mt(px(2.))
                        .size(px(18.))
                        .flex()
                        .items_center()
                        .justify_center()
                        .child(Icon::new(HugeIcon::Download, px(16.), theme.text)),
                )
                .child(
                    div()
                        .min_w_0()
                        .flex_1()
                        .child(
                            div()
                                .truncate()
                                .text_step(PX_12.with_leading(LEADING_TIGHT))
                                .font_weight(FontWeight::MEDIUM)
                                .child(lines.title),
                        )
                        .child(
                            div()
                                .id("rail-backend-update-detail")
                                .mt(px(2.))
                                .truncate()
                                .tooltip(tooltip(lines.line))
                                .text_step(PX_11.with_leading(LEADING_TIGHT))
                                .text_color(theme.text_tertiary)
                                .child(lines.line),
                        ),
                )
                .children(ring)
                .children(target)
                .on_click(cx.listener(|workspace, _, window, cx| {
                    workspace.open_settings_page("machines", window, cx)
                }))
                .on_key_down(
                    cx.listener(|workspace, event: &gpui::KeyDownEvent, window, cx| {
                        if matches!(event.keystroke.key.as_str(), "enter" | "space") {
                            workspace.open_settings_page("machines", window, cx);
                        }
                    }),
                )
                .into_any_element(),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn status(value: serde_json::Value) -> ServiceStatus {
        serde_json::from_value(value).expect("a service status")
    }

    #[test]
    fn the_rail_never_offers_an_update_without_builds_or_after_a_failed_install() {
        let build =
            serde_json::json!({ "buildId": "installed", "version": "0.1.0", "protocol": 3 });
        let candidate = |order: &str| {
            serde_json::json!({
                "build": { "buildId": "bundled", "version": "0.2.0", "protocol": 3 },
                "order": order, "protocolDiffers": false
            })
        };
        let base = serde_json::json!({
            "namespace": "prod", "state": "running", "installed": true, "stopRequested": false,
            "candidate": candidate("newer"),
        });
        assert_eq!(
            lines(&status(base.clone()), None),
            None,
            "no installed build"
        );
        let mut info = base;
        info["installedBuild"] = build;
        assert_eq!(
            lines(&status(info.clone()), None)
                .expect("newer build")
                .line,
            "Restart backend to update"
        );
        info["runningWork"] = 2.into();
        assert_eq!(
            lines(&status(info.clone()), None),
            Some(Lines {
                title: "Update ready",
                line: "Waiting for running work",
            })
        );
        info["lastInstall"] = serde_json::json!({
            "buildId": "bundled", "at": 1, "outcome": "rolled_back", "message": "did not boot"
        });
        assert_eq!(lines(&status(info.clone()), None), None);
        info["lastInstall"] = serde_json::Value::Null;
        info["candidate"] = candidate("unordered");
        assert_eq!(
            lines(&status(info.clone()), None).expect("unordered").title,
            "Update available"
        );
        assert_eq!(
            lines(&status(info.clone()), Some("app_outdated"))
                .expect("app refusal")
                .title,
            "Update Minicode"
        );
        info["state"] = "failed".into();
        assert_eq!(lines(&status(info), None), None);
    }
}
