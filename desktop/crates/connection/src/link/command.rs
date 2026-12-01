use super::*;
use minicode_client::RawRequest;
use minicode_kernel::CommandId;

impl Link {
    pub async fn request_raw(
        &self,
        method: &str,
        params: Value,
        command_id: Option<String>,
    ) -> Result<Value, CommandError> {
        self.request_on(method, params, command_id, None).await
    }

    async fn request_on(
        &self,
        method: &str,
        params: Value,
        command_id: Option<String>,
        verified: Option<u64>,
    ) -> Result<Value, CommandError> {
        let mut generation = None;
        loop {
            let (current, client) = if let Some(verified) = verified {
                let state = self.shared.state.borrow();
                let client = state
                    .client
                    .as_ref()
                    .filter(|_| state.generation == verified && !self.shared.closed.is_cancelled())
                    .cloned()
                    .ok_or(CommandError::UnsentConnectionChanged)?;
                (verified, client)
            } else {
                self.client_after(generation, false).await?
            };
            generation = Some(current);
            let answer = client
                .request(RawRequest {
                    method: method.to_owned(),
                    params: params.clone(),
                    command_id: command_id.clone().map(CommandId),
                    env: self.env.clone(),
                })
                .await;
            match answer {
                Err(CallError::Disconnected { uncertain: false }) if verified.is_some() => {
                    return Err(CommandError::UnsentConnectionChanged);
                }
                Err(CallError::Disconnected { uncertain: false }) => continue,
                Err(CallError::Disconnected { uncertain: true })
                | Err(CallError::Server(WireError {
                    uncertain: true, ..
                })) if command_id.is_some() => {
                    let command_id = command_id.expect("an uncertain command has its captured id");
                    self.uncertain_map().insert(
                        command_id.clone(),
                        UncertainCommand {
                            command_id: command_id.clone(),
                            method: method.to_owned(),
                            params,
                            env: self.env.clone(),
                        },
                    );
                    return Err(CommandError::Uncertain { command_id });
                }
                Err(CallError::Disconnected { uncertain: true }) => {
                    return Err(CommandError::Failed {
                        reason: "disconnected".into(),
                        message: "The request disconnected before its answer arrived".into(),
                    });
                }
                Err(CallError::Server(error)) => {
                    if let Some(id) = &command_id {
                        self.uncertain_map().remove(id);
                    }
                    return Err(CommandError::Server(error));
                }
                Err(CallError::Protocol(message)) => return Err(CommandError::Protocol(message)),
                Ok(value) => {
                    if let Some(id) = &command_id {
                        self.uncertain_map().remove(id);
                    }
                    return Ok(value);
                }
            }
        }
    }

    pub async fn request_command<M: Method>(
        &self,
        command_id: String,
        params: M::Params,
    ) -> Result<M::Result, CommandError> {
        self.request_command_on::<M>(command_id, params, None).await
    }

    pub(crate) async fn request_command_on<M: Method>(
        &self,
        command_id: String,
        params: M::Params,
        verified: Option<u64>,
    ) -> Result<M::Result, CommandError> {
        assert!(M::ATTRS.command, "{} is not a command", M::NAME);
        decode::<M>(
            self.request_on(M::NAME, encode::<M>(params)?, Some(command_id), verified)
                .await?,
        )
    }
}
