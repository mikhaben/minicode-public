use gpui::{App, Entity};

use super::SessionView;
use crate::composer::Composer;
use crate::composer::tide::{Tide, TideHost};
use crate::question_form::QuestionForm;

impl TideHost for SessionView {
    fn tide(&mut self) -> &mut Tide {
        &mut self.tide
    }

    fn tide_composer(&self) -> &Entity<Composer> {
        &self.composer
    }

    fn tide_answer(&self, cx: &App) -> Option<Entity<QuestionForm>> {
        self.question_forms()
            .into_iter()
            .find(|form| form.read(cx).takes_tide_drop())
    }
}
