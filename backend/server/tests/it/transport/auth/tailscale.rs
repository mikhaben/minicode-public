use super::*;

fn fake_tailscale(
    config: serde_json::Value,
) -> (
    crate::support::daemon::Daemon,
    crate::support::sandbox::Sandbox,
) {
    use crate::support::daemon::{Daemon, DaemonOptions};
    let binaries = crate::support::sandbox::Sandbox::new();
    let binary = binaries.root().join("tailscale");
    std::os::unix::fs::symlink(crate::support::FAKE, &binary).unwrap();
    let daemon = Daemon::start(DaemonOptions {
        env: vec![
            ("MINICODE_LOG".into(), "minicode_host=trace".into()),
            (
                "MINICODE_TAILSCALE_BINARY".into(),
                binary.to_string_lossy().into_owned(),
            ),
            ("MINICODE_FAKE_TAILSCALE".into(), config.to_string()),
        ],
    });
    (daemon, binaries)
}

#[tokio::test]
async fn public_pairing_refuses_automatic_tailscale_without_running_it() {
    use minicode_protocol::auth::{AuthPairingCreate, PairingCreateParams};
    let (daemon, _binaries) = fake_tailscale(json!({
        "status":{"Self":{"DNSName":"host.tail.ts.net."}},
        "serveStatus":{},
    }));
    let error = daemon
        .connect()
        .await
        .call::<AuthPairingCreate>(PairingCreateParams {
            base: None,
            tailscale: Some(true),
        })
        .await
        .unwrap_err();
    let CallError::Server(error) = error else {
        panic!("expected server rejection");
    };
    assert_eq!(error.reason.as_deref(), Some("pairing_base_required"));
    assert!(
        !daemon
            .sandbox()
            .root()
            .join("tailscale-calls.jsonl")
            .exists()
    );
}
