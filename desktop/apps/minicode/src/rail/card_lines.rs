use gpui::{AnyElement, Context, Role, SharedString, div, prelude::*, px};
use minicode_theme::Theme;
use minicode_ui::a11y::Named;
use minicode_ui::icon::{HugeIcon, Icon};
use minicode_ui::type_scale::{PX_11, TypeScaled};

use super::{
    AUTOMATION_MARK, AUTOMATION_SLOT, Card, FOOTER_GAP, FOOTER_ICON_GAP, FOOTER_SPACE, META_ICON,
};
use crate::inbox::badges::work_item_badge;
use crate::workspace::Workspace;

pub(super) fn card_footer(card: &Card, theme: &Theme, cx: &mut Context<Workspace>) -> AnyElement {
    let workspace = cx.entity().downgrade();
    let session = card.id.clone();
    div()
        .w_full()
        .mt(px(FOOTER_GAP))
        .flex()
        .items_center()
        .gap(px(FOOTER_SPACE))
        .child(match &card.branch {
            Some(branch) => div()
                .id(SharedString::from(format!("session-branch-{}", card.id)))
                .tooltip(minicode_ui::tooltip::tooltip(branch.clone()))
                .flex_1()
                .min_w_0()
                .flex()
                .items_center()
                .gap(px(FOOTER_ICON_GAP))
                .text_step(PX_11)
                .text_color(theme.text_tertiary)
                .child(Icon::new(
                    HugeIcon::GitBranch,
                    px(META_ICON),
                    theme.text_tertiary,
                ))
                .child(
                    div()
                        .min_w_0()
                        .truncate()
                        .child(SharedString::from(branch.clone())),
                )
                .into_any_element(),
            None => div().flex_1().min_w_0().into_any_element(),
        })
        .child(
            div()
                .flex_none()
                .flex()
                .items_center()
                .gap(px(1.))
                .children(card.linked.as_ref().map(|linked| {
                    work_item_badge(&card.id, linked, theme, move |item, window, cx| {
                        let _ = workspace.update(cx, |workspace, cx| {
                            workspace.open_work_item(item, &session, window, cx)
                        });
                    })
                }))
                .children(card.automation.then(|| {
                    div()
                        .id(SharedString::from(format!(
                            "session-automation-{}",
                            card.id
                        )))
                        .named(Role::Image, AUTOMATION_MARK)
                        .tooltip(minicode_ui::tooltip::tooltip(AUTOMATION_MARK))
                        .size(px(AUTOMATION_SLOT))
                        .mr(px(-4.))
                        .flex()
                        .items_center()
                        .justify_center()
                        .child(Icon::new(
                            minicode_ui::icon::AUTOMATION_ICON,
                            px(META_ICON),
                            theme.text_faint,
                        ))
                })),
        )
        .into_any_element()
}
