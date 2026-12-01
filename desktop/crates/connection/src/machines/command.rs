use super::*;

pub struct PreparedCommand<R> {
    pub command_id: String,
    pub answer: Task<Result<R, CommandError>>,
}

impl Machines {
    #[cfg(feature = "testing")]
    pub fn hold_next_prepared_command(&self) -> tokio::sync::oneshot::Sender<()> {
        let (release, before) = tokio::sync::oneshot::channel();
        assert!(self.before_prepared_command.replace(Some(before)).is_none());
        release
    }

    pub fn prepare_command<M: Method>(
        &self,
        id: &MachineId,
        params: M::Params,
        verified: Option<u64>,
        cx: &App,
    ) -> PreparedCommand<M::Result> {
        assert!(M::ATTRS.command, "{} is not a command", M::NAME);
        let command_id = uuid::Uuid::new_v4().to_string();
        if verified.is_some() && self.open_generation(id) != verified {
            return PreparedCommand {
                command_id,
                answer: Task::ready(Err(CommandError::UnsentConnectionChanged)),
            };
        }
        let sent = command_id.clone();
        #[cfg(feature = "testing")]
        let before = self.before_prepared_command.take();
        let answer = self.on_runtime(id, cx, move |link| async move {
            #[cfg(feature = "testing")]
            if let Some(before) = before {
                before.await.map_err(|_| CommandError::RuntimeStopped)?;
            }
            link.request_command_on::<M>(sent, params, verified).await
        });
        PreparedCommand { command_id, answer }
    }
}
