use super::*;
use minicode_protocol::backend::NoParams;
use minicode_protocol::remote::{MachineConnection, MachinesTopic};

pub(super) async fn wait_until_online(link: &Link, env: &str) -> Result<(), CommandError> {
    let local = Link {
        env: None,
        ..link.clone()
    };
    let mut machines = local.subscribe::<MachinesTopic>(NoParams {})?;
    while let Some(step) = machines.next().await {
        match step? {
            Step::Snapshot { data, .. } | Step::Event { data, .. } => {
                if data.iter().any(|machine| {
                    machine.environment_id == env
                        && machine.connection == MachineConnection::Connected
                }) {
                    return Ok(());
                }
            }
            Step::End { reason, .. } => {
                return Err(CommandError::Failed {
                    reason: "environment_recovery_ended".into(),
                    message: format!("Cannot follow {env}: machine updates ended with {reason:?}"),
                });
            }
            _ => {}
        }
    }
    Err(CommandError::Failed {
        reason: "environment_recovery_closed".into(),
        message: format!("Cannot follow {env}: machine updates closed"),
    })
}

pub(super) async fn serving_build(link: &Link, client: &Client) -> Option<String> {
    let Some(env) = link.env.as_deref() else {
        return Some(client.welcome().build.clone());
    };
    let local = Link {
        env: None,
        ..link.clone()
    };
    let mut machines = local.subscribe::<MachinesTopic>(NoParams {}).ok()?;
    match machines.next().await? {
        Ok(Step::Snapshot { data, .. }) => connected_build(&data, env),
        _ => None,
    }
}

pub(super) fn connected_build(
    machines: &[minicode_protocol::remote::Machine],
    env: &str,
) -> Option<String> {
    machines
        .iter()
        .find(|machine| {
            machine.environment_id == env && machine.connection == MachineConnection::Connected
        })
        .and_then(|machine| machine.build.clone())
}
