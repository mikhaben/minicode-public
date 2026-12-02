use gpui::{App, Entity};
use minicode_ui::drop_light::DropLight;

use super::{Reading, SessionView};
use crate::composer::Composer;
use crate::composer::file_drop::DropHost;
use crate::question_form::QuestionForm;

impl DropHost for SessionView {
    fn drop_light(&self) -> &Entity<DropLight> {
        &self.drop_light
    }

    fn drop_composer(&self) -> &Entity<Composer> {
        &self.composer
    }

    fn drop_answer(&self, cx: &App) -> Option<Entity<QuestionForm>> {
        self.question_forms()
            .into_iter()
            .find(|form| form.read(cx).takes_file_drop())
    }

    fn takes_files(&self, cx: &App) -> bool {
        self.drop_answer(cx).is_some()
            || (!self.is_run_session()
                && self.reading != Reading::Gone
                && self.composer.read(cx).takes_file_drop(cx))
    }
}
