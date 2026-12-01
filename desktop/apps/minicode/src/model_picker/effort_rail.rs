use gpui::Hsla;
pub use minicode_app_client::rules::model_choice::EffortTier;
use minicode_theme::{SHADOW_FLOAT, Theme};
pub use minicode_ui::effort_rail::EffortRail;
use minicode_ui::effort_rail::EffortRailLook;

const DOT_REACHED: f32 = 0.8;

pub trait TierInk {
    fn ink(self, theme: &Theme) -> Option<Hsla>;
}

impl TierInk for EffortTier {
    fn ink(self, theme: &Theme) -> Option<Hsla> {
        match self {
            Self::Plain => None,
            Self::Extra => Some(theme.command),
            Self::Ultracode => Some(theme.heading),
            Self::Ultrathink => Some(theme.failed),
        }
    }
}

pub fn rail_look(tier: EffortTier, theme: &Theme) -> EffortRailLook {
    EffortRailLook {
        start: theme.accent,
        end: tier.ink(theme).unwrap_or(theme.accent),
        thumb: theme.on_accent,
        reached: theme.on_accent.opacity(DOT_REACHED),
        ahead: theme.text_faint,
        track: theme.fill_control,
        border: theme.stroke_control,
        ring: theme.accent,
        shadow: vec![SHADOW_FLOAT],
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn extra_high_and_max_glow_violet_and_the_ultra_levels_run_on_into_red() {
        let theme = minicode_theme::derive_theme(&minicode_theme::DEFAULT_APPEARANCE);
        let ink = |value: &str, label: &str| EffortTier::of(value, label).ink(&theme);
        assert_eq!(ink("xhigh", "Extra High"), Some(theme.command));
        assert_eq!(ink("max", "Max"), Some(theme.command));
        assert_eq!(ink("ultracode", "Ultracode"), Some(theme.heading));
        assert_eq!(ink("ultrathink", "Ultrathink"), Some(theme.failed));
        assert_eq!(ink("high", "High"), None);
        assert_eq!(ink("medium", "Medium"), None);
    }
}
