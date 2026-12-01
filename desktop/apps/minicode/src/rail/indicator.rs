use super::*;

pub(crate) fn indicator(
    id: String,
    card: &Card,
    selected: bool,
    family: OrbFamily,
    theme: &Theme,
) -> impl IntoElement + use<> {
    HeldIndicator {
        id,
        card: card.clone(),
        selected,
        family,
        theme: *theme,
    }
}

pub(super) fn status_ink(kind: RowIndicatorKind, theme: &Theme, colored: bool) -> gpui::Hsla {
    use RowIndicatorKind as Kind;
    match kind {
        Kind::Needs => theme.needs,
        Kind::Working | Kind::Sending | Kind::Background => {
            minicode_ui::orb::Inks::for_theme(theme, colored)
                .active
                .into()
        }
        Kind::Failed => theme.failed,
        Kind::Unseen => theme.done,
        Kind::Draft | Kind::Time => theme.text_tertiary,
    }
}

pub(super) fn without_trailing_dots(word: &str) -> String {
    word.trim_end_matches(['.', '\u{2026}']).to_owned()
}

#[derive(IntoElement)]
struct HeldIndicator {
    id: String,
    card: Card,
    selected: bool,
    family: OrbFamily,
    theme: Theme,
}

impl gpui::RenderOnce for HeldIndicator {
    fn render(mut self, window: &mut Window, cx: &mut gpui::App) -> impl IntoElement {
        let id = self.id;
        let selected = self.selected;
        let family = self.family;
        let theme = &self.theme;
        let card = &mut self.card;
        let asks = card.label.contains("Needs input: question");
        let state = match card.indicator.kind {
            RowIndicatorKind::Needs if asks => OrbState::Question,
            RowIndicatorKind::Needs => OrbState::Attention,
            RowIndicatorKind::Failed => OrbState::Error,
            RowIndicatorKind::Unseen => OrbState::Done,
            RowIndicatorKind::Sending => OrbState::Sending,
            RowIndicatorKind::Background => OrbState::Background,
            RowIndicatorKind::Working => OrbState::Working,
            RowIndicatorKind::Draft | RowIndicatorKind::Time => OrbState::Idle,
        };
        let question;
        (card.indicator, card.agents, question) = minicode_ui::orb::hold::status(
            format!("{id}-held-indicator"),
            state,
            (card.indicator.clone(), card.agents, asks),
            window,
            cx,
        );
        use RowIndicatorKind as Kind;
        let indicator = &card.indicator;
        let vivid = vivid_status(cx);
        let ink = status_ink(indicator.kind, theme, vivid);
        let state = match indicator.kind {
            Kind::Needs if question => Some(OrbState::Question),
            Kind::Needs => Some(OrbState::Attention),
            Kind::Failed => Some(OrbState::Error),
            Kind::Unseen => Some(OrbState::Done),
            Kind::Background => Some(OrbState::Background),
            Kind::Working => Some(OrbState::Working),
            Kind::Sending => Some(OrbState::Sending),
            Kind::Draft | Kind::Time => None,
        };
        let label = SharedString::from(match indicator.kind {
            Kind::Working | Kind::Sending | Kind::Background | Kind::Failed | Kind::Unseen
                if vivid =>
            {
                without_trailing_dots(indicator.label.as_deref().unwrap_or_default())
            }
            Kind::Working if card.agents > 0 => card.agents.to_string(),
            Kind::Needs if !vivid => String::new(),
            Kind::Needs if question => "Question".to_owned(),
            Kind::Needs => "Approval".to_owned(),
            Kind::Working | Kind::Sending | Kind::Background | Kind::Failed | Kind::Unseen => {
                String::new()
            }
            Kind::Draft | Kind::Time => {
                indicator.label.clone().unwrap_or_else(|| card.time.clone())
            }
        });
        div()
            .id(SharedString::from(format!("{id}-status")))
            .named(Role::Status, label.clone())
            .flex()
            .flex_none()
            .items_center()
            .gap(px(STATUS_GAP))
            .text_step(META_TEXT)
            .font_features(tabular_nums())
            .text_color(ink)
            .when(
                !vivid && indicator.kind == Kind::Working && card.agents > 0,
                |row| row.font_weight(FontWeight::BOLD),
            )
            .children(
                (indicator.kind == Kind::Draft)
                    .then(|| Icon::new(HugeIcon::CircleDashed, px(META_ICON), ink)),
            )
            .child(RowOrb {
                id,
                state,
                selected,
                draft: indicator.kind == Kind::Draft,
                family,
            })
            .when(!label.is_empty(), |row| row.child(label))
    }
}
