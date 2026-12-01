use gpui::Rgba;
use minicode_theme::Theme;

use super::OrbState;
use super::pen::Ink;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Inks {
    pub active: Rgba,
    pub needs: Rgba,
    pub failed: Rgba,
    pub done: Rgba,
    pub rest: Rgba,
    pub ground: Rgba,
}

impl Inks {
    pub fn from_theme(theme: &Theme) -> Self {
        Self {
            active: theme.text.to_rgb(),
            needs: theme.needs.to_rgb(),
            failed: theme.failed.to_rgb(),
            done: theme.done.to_rgb(),
            rest: theme.text_tertiary.to_rgb(),
            ground: theme.bg.to_rgb(),
        }
    }

    pub fn tinted(theme: &Theme) -> Self {
        Self {
            active: theme.working.to_rgb(),
            ..Self::from_theme(theme)
        }
    }

    pub fn for_theme(theme: &Theme, tinted: bool) -> Self {
        if tinted {
            Self::tinted(theme)
        } else {
            Self::from_theme(theme)
        }
    }

    pub fn pen(&self, state: OrbState) -> Ink {
        Ink {
            ink: self.of(state),
            ground: self.ground,
        }
    }

    pub fn of(&self, state: OrbState) -> Rgba {
        use OrbState as S;
        match state {
            S::Working
            | S::Sending
            | S::Background
            | S::BackgroundCommand
            | S::Thinking
            | S::Writing
            | S::Reading
            | S::Exploring
            | S::Editing
            | S::Running
            | S::Web
            | S::Tool
            | S::Agents
            | S::Compacting => self.active,
            S::Attention | S::Question | S::Limit | S::Retry => self.needs,
            S::Reconnect => dim(self.active, RECONNECT_DIM),
            S::Stopped | S::Interrupted => dim(self.active, HALTED_DIM),
            S::Error => self.failed,
            S::Done => self.done,
            S::Idle => self.rest,
        }
    }
}

const RECONNECT_DIM: f32 = 0.85;
const HALTED_DIM: f32 = 0.7;

fn dim(ink: Rgba, by: f32) -> Rgba {
    Rgba {
        a: ink.a * by,
        ..ink
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tinted_working_uses_the_pre_orbit_blue_while_mono_keeps_text() {
        let theme = minicode_theme::derive_theme(&minicode_theme::DEFAULT_APPEARANCE);
        assert_eq!(
            Inks::for_theme(&theme, false).of(OrbState::Working),
            theme.text.to_rgb()
        );
        assert_eq!(
            Inks::for_theme(&theme, true).of(OrbState::Working),
            theme.working.to_rgb()
        );
        assert_eq!(
            Inks::for_theme(&theme, true).of(OrbState::Idle),
            Inks::for_theme(&theme, false).of(OrbState::Idle)
        );
    }
}
