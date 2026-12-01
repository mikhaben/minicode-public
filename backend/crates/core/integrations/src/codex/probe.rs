use tokio::io::DuplexStream;
use tokio::process::ChildStdout;
use tokio::sync::mpsc;

use super::session::PIPE_BYTES;
use minicode_harness::api::{HarnessError, SIGNAL_CHANNEL_CAPACITY};
use minicode_harness::shared::jsonrpc::{Incoming, RpcClient, RpcOptions};
use minicode_kernel::GuardConfig;
use minicode_platform::process::{CommandSpec, SupervisedChild};

type Pipes = (RpcClient, mpsc::Receiver<Incoming>, DuplexStream);

pub(super) fn start(
    spec: CommandSpec,
    guard: &GuardConfig,
    label: &'static str,
) -> Result<(SupervisedChild, Option<Pipes>), HarnessError> {
    let mut child = minicode_platform::process::spawn(spec, guard)
        .map_err(minicode_harness::shared::spawn_error)?;
    let pipes = child.stdin.take().map(|stdin| {
        let (pipe_tx, pipe_rx) = tokio::io::duplex(PIPE_BYTES);
        let (rpc, incoming) = RpcClient::start(
            stdin,
            pipe_rx,
            RpcOptions {
                header: false,
                label,
                incoming_capacity: SIGNAL_CHANNEL_CAPACITY,
            },
        );
        (rpc, incoming, pipe_tx)
    });
    Ok((child, pipes))
}

pub(super) async fn copy(stdout: &mut ChildStdout, mut pipe: DuplexStream) {
    let _ = tokio::io::copy(stdout, &mut pipe).await;
}
