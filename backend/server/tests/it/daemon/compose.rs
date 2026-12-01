use std::path::PathBuf;

use minicode_client::RawRequest;
use minicode_host::internals::compose::{composed_module_ids, module_ids};
use minicode_kernel::error::ErrorCode;
use serde_json::json;

use crate::support::pause;
use crate::support::{
    daemon::{Daemon, DaemonOptions},
    server_error,
};

const PROBE: &str = "MINICODE_COMPOSE_PROBE";

const ORDER: [&str; 24] = [
    "backend",
    "settings",
    "organization",
    "sessions",
    "remote",
    "workspace",
    "git",
    "forges",
    "naming",
    "terminals",
    "monitor",
    "inbox",
    "context",
    "harness_updates",
    "checkpoints",
    "automations",
    "artifacts",
    "agents",
    "notifications",
    "push",
    "plugins",
    "minibot",
    "lifecycle",
    "auth",
];

#[test]
fn the_modules_are_built_in_module_order() {
    if std::env::var_os(PROBE).is_none() {
        return pause::run_alone_with(
            module_path!(),
            PROBE,
            "the_modules_are_built_in_module_order",
            &[],
        );
    }
    let root = PathBuf::from(std::env::var_os("MINICODE_TEST_ROOT").unwrap());
    let data = root.join("data");
    std::fs::create_dir(&data).unwrap();
    let built = tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()
        .unwrap()
        .block_on(composed_module_ids(&data))
        .unwrap();
    assert_eq!(module_ids(), ORDER);
    assert_eq!(built, ORDER);
}

#[tokio::test(flavor = "multi_thread")]
async fn public_boot_does_not_register_or_initialize_account_custody() {
    let mut daemon = Daemon::start(DaemonOptions::default());
    let client = daemon.connect_admin(&[], None).await;
    assert!(!client.welcome().capabilities.iter().any(|name| {
        matches!(
            name.as_str(),
            "account-signin-v1" | "opencode-keys-v1" | "served-usage-v1"
        )
    }));
    assert!(
        !client
            .welcome()
            .topics
            .iter()
            .any(|name| { matches!(name.as_str(), "accounts" | "accounts.signin" | "usage") })
    );
    for method in [
        "accounts.addToken",
        "accounts.activate",
        "accounts.rotation.set",
        "usage.get",
        "usage.codex.consumeResetCredit",
    ] {
        let error = server_error(
            client
                .request(RawRequest {
                    method: method.to_owned(),
                    params: json!({}),
                    command_id: None,
                    env: None,
                })
                .await,
        );
        assert_eq!(error.code, ErrorCode::NotFound, "{method}: {error}");
    }
    daemon.stop();
    let db = rusqlite::Connection::open(daemon.data("db/host.db")).unwrap();
    for table in [
        "account_records",
        "account_operations",
        "account_usage",
        "account_reset_credits",
    ] {
        assert!(
            !db.query_row(
                "SELECT EXISTS (SELECT 1 FROM sqlite_schema WHERE name = ?1)",
                [table],
                |row| row.get::<_, bool>(0)
            )
            .unwrap(),
            "{table}"
        );
    }
    assert!(!daemon.data("accounts").exists());
    assert!(
        !daemon
            .sandbox()
            .home()
            .join(minicode_platform::payload::HOME_ROOT)
            .join("credentials.lock")
            .exists()
    );
}
