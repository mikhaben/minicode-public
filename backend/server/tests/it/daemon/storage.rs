
use std::fs;
use std::path::Path;
use std::time::{Duration, SystemTime};

use minicode_client::{CallError, RawRequest};
use minicode_kernel::error::ErrorCode;
use minicode_protocol::storage::{
    CleanCategory, StorageCategory, StorageClean, StorageCleanParams, StorageCleaned,
    StorageReport, StorageUsage,
};
use rusqlite::Connection;
use serde_json::json;

use crate::support::daemon::{Daemon, DaemonOptions, TestClient};
use crate::support::logs::{of, read_folder};

const DAY: Duration = Duration::from_secs(24 * 60 * 60);

fn file(path: &Path, bytes: usize, age: Duration) {
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, vec![b'x'; bytes]).unwrap();
    dated(path, age);
}

fn dated(path: &Path, age: Duration) {
    let at = SystemTime::now() - age;
    fs::File::options()
        .write(true)
        .open(path)
        .or_else(|_| fs::File::open(path))
        .unwrap()
        .set_modified(at)
        .unwrap();
}

fn now_ms() -> i64 {
    jiff::Timestamp::now().as_millisecond()
}

fn db(daemon: &Daemon) -> Connection {
    let db = Connection::open(daemon.data("db/host.db")).unwrap();
    db.busy_timeout(Duration::from_secs(5)).unwrap();
    db
}

async fn clean(client: &TestClient, category: CleanCategory, items: &[&str]) -> StorageCleaned {
    client
        .call::<StorageClean>(StorageCleanParams {
            category,
            items: (!items.is_empty())
                .then(|| items.iter().map(|item| (*item).to_owned()).collect()),
        })
        .await
        .unwrap()
}

fn usage_of(
    report: &StorageReport,
    category: StorageCategory,
) -> &minicode_protocol::storage::CategoryUsage {
    report
        .categories
        .iter()
        .find(|usage| usage.category == category)
        .unwrap()
}

fn reason<'a>(report: &'a StorageReport, category: StorageCategory, id: &str) -> Option<&'a str> {
    usage_of(report, category)
        .items
        .iter()
        .find(|item| item.id == id)
        .and_then(|item| item.reason.as_deref())
}

#[tokio::test(flavor = "multi_thread")]
async fn cleanups_remove_only_their_category_and_report_what_went() {
    let mut daemon = Daemon::start(DaemonOptions::default());
    daemon.stop();
    let data = daemon.data_dir();

    let cache = data.join("payload-cache");
    for (set, age) in [
        ("dev", DAY * 30),
        ("b-prev", DAY),
        ("d-old", DAY * 10),
        ("e-young", DAY * 2),
    ] {
        file(
            &cache.join(set).join("darwin-arm64/minicode-public-host"),
            1000,
            age,
        );
        dated(&cache.join(set).join("darwin-arm64"), age);
        dated(&cache.join(set), age);
    }
    file(
        &cache.join("c-busy/darwin-arm64/minicode-public-host"),
        1000,
        DAY * 20,
    );
    fs::create_dir(cache.join("c-busy/darwin-arm64/.download-1")).unwrap();

    let runtime = data.join("runtime");
    file(&runtime.join("build-1/version.json"), 10, DAY);
    file(&runtime.join(".install-2/minicode-public-host"), 10, DAY);
    file(&runtime.join("junk/thing"), 10, DAY);

    let backups = data.join("db/backups");
    for (stamp, bytes) in [(1000, 111), (2000, 222), (3000, 333)] {
        file(
            &backups.join(format!("host-{stamp}-before-migration.db")),
            bytes,
            DAY,
        );
    }
    fs::write(data.join("outside"), "not a backup").unwrap();

    let (referenced, old, recent, partial) = (
        "11111111-1111-4111-8111-111111111111",
        "22222222-2222-4222-8222-222222222222",
        "33333333-3333-4333-8333-333333333333",
        "44444444-4444-4444-8444-444444444444",
    );
    {
        let db = db(&daemon);
        let ancient = now_ms() - 3 * DAY.as_millis() as i64;
        for (id, size, received, created) in [
            (referenced, 100, 100, ancient),
            (old, 200, 200, ancient),
            (recent, 300, 300, now_ms()),
            (partial, 400, 10, ancient),
        ] {
            db.execute(
                "INSERT INTO blobs (id, name, mime_type, size, received, created_at) \
                 VALUES (?1, 'n', 'text/plain', ?2, ?3, ?4)",
                rusqlite::params![id, size, received, created],
            )
            .unwrap();
            file(
                &data.join("blobs").join(id),
                received as usize,
                Duration::ZERO,
            );
        }
        db.execute(
            "INSERT INTO blob_refs (blob_id, owner_kind, owner_id) VALUES (?1, 'note', 'n1')",
            [referenced],
        )
        .unwrap();
        for (key, age) in [("gone-old", 100), ("gone-new", 10)] {
            db.execute(
                "INSERT INTO device_events (device_key, device_id, name, kind, event, at) \
                 VALUES (?1, ?1, 'phone', 'mobile', 'disconnected', ?2)",
                rusqlite::params![key, now_ms() - age * DAY.as_millis() as i64],
            )
            .unwrap();
            db.execute(
                "INSERT INTO machine_events (machine_id, environment_id, name, event, at) \
                 VALUES (?1, NULL, 'box', 'added', ?2)",
                rusqlite::params![key, now_ms() - age * DAY.as_millis() as i64],
            )
            .unwrap();
        }
        db.execute(
            "INSERT INTO receipts (command_id, signature, result_json, created_at) \
             VALUES ('cmd-1', 'sig', '{}', ?1)",
            [now_ms()],
        )
        .unwrap();
    }

    daemon.restart();
    let client = daemon.connect().await;
    let live = crate::transport::auth::daemon_pair(&daemon).await.device_id;

    crate::support::logs::wait_in_folder(&daemon.data("logs"), "storage.maintained", |_| true);
    assert!(!cache.join("d-old").exists());
    for kept in ["dev", "b-prev", "c-busy", "e-young"] {
        assert!(cache.join(kept).exists(), "{kept}");
    }
    let report = client
        .call::<StorageUsage>(minicode_protocol::backend::NoParams {})
        .await
        .unwrap();
    assert_eq!(
        reason(&report, StorageCategory::PayloadCache, "dev"),
        Some("current")
    );
    assert_eq!(
        reason(&report, StorageCategory::PayloadCache, "b-prev"),
        Some("previous")
    );
    assert_eq!(
        reason(&report, StorageCategory::PayloadCache, "c-busy"),
        Some("in_use")
    );
    assert_eq!(
        reason(&report, StorageCategory::PayloadCache, "e-young"),
        None
    );
    assert_eq!(
        reason(&report, StorageCategory::RuntimeBuilds, "build-1"),
        Some("previous")
    );
    assert_eq!(
        reason(&report, StorageCategory::RuntimeBuilds, ".install-2"),
        Some("interrupted")
    );
    assert_eq!(
        reason(&report, StorageCategory::RuntimeBuilds, "junk"),
        Some("unknown")
    );
    assert_eq!(
        usage_of(&report, StorageCategory::RuntimeBuilds).reclaimable_bytes,
        0
    );
    assert_eq!(
        reason(
            &report,
            StorageCategory::Backups,
            "host-3000-before-migration.db"
        ),
        Some("newest")
    );
    let uploads = usage_of(&report, StorageCategory::Uploads);
    assert_eq!(uploads.reclaimable_bytes, 200);
    assert_eq!(uploads.protected_bytes, 100 + 300 + 10);
    assert!(usage_of(&report, StorageCategory::Logs).used_bytes > 0);
    assert!(report.scanned_at > 0);

    let downloads = clean(&client, CleanCategory::Downloads, &[]).await;
    assert!(!cache.join("e-young").exists());
    assert_eq!(
        (downloads.removed_items, downloads.removed_bytes),
        (1, 1000)
    );
    assert_eq!(downloads.skipped.len(), 3);

    let removed = clean(
        &client,
        CleanCategory::Backups,
        &[
            "host-1000-before-migration.db",
            "host-3000-before-migration.db",
            "../outside",
        ],
    )
    .await;
    assert_eq!((removed.removed_items, removed.removed_bytes), (1, 111));
    assert!(!backups.join("host-1000-before-migration.db").exists());
    assert!(backups.join("host-3000-before-migration.db").exists());
    assert!(data.join("outside").exists());
    let reasons: Vec<&str> = removed
        .skipped
        .iter()
        .map(|skip| skip.reason.as_str())
        .collect();
    assert_eq!(reasons, ["newest", "unknown_item"]);

    let uploads = clean(&client, CleanCategory::Uploads, &[]).await;
    assert_eq!((uploads.removed_items, uploads.removed_bytes), (1, 200));
    assert!(!data.join("blobs").join(old).exists());
    for kept in [referenced, recent, partial] {
        assert!(data.join("blobs").join(kept).exists(), "{kept}");
    }

    let history = clean(&client, CleanCategory::History, &[]).await;
    assert_eq!(history.removed_items, 2);
    {
        let db = db(&daemon);
        let count = |sql: &str| db.query_row(sql, [], |row| row.get::<_, i64>(0)).unwrap();
        assert_eq!(
            count("SELECT COUNT(*) FROM device_events WHERE device_key LIKE 'gone-%'"),
            0
        );
        assert_eq!(count("SELECT COUNT(*) FROM machine_events"), 0);
        assert!(
            db.query_row(
                "SELECT COUNT(*) FROM device_events WHERE device_id = ?1",
                [&live],
                |row| row.get::<_, i64>(0)
            )
            .unwrap()
                > 0
        );
        assert_eq!(
            count("SELECT COUNT(*) FROM receipts WHERE command_id = 'cmd-1'"),
            1
        );
    }

    let log_bytes: u64 = ["host.log", "host.log.1", "host.log.2", "host.log.3"]
        .iter()
        .filter_map(|name| fs::metadata(daemon.data("logs").join(name)).ok())
        .map(|meta| meta.len())
        .sum();
    let diagnostics = clean(&client, CleanCategory::Diagnostics, &[]).await;
    assert!(
        diagnostics.removed_bytes >= log_bytes,
        "{diagnostics:?} < {log_bytes}"
    );
    assert!(diagnostics.failures.is_empty());
    let after =
        crate::support::logs::wait_in_folder(&daemon.data("logs"), "storage.cleaned", |record| {
            record["category"] == "diagnostics"
        });
    assert_eq!(after["removed_bytes"], diagnostics.removed_bytes);
    let records = read_folder(&daemon.data("logs"));
    assert!(
        of(&records, "daemon.serving").is_empty(),
        "history came back: {records:?}"
    );

    let missing = client
        .call::<StorageClean>(StorageCleanParams {
            category: CleanCategory::Backups,
            items: None,
        })
        .await
        .unwrap_err();
    let CallError::Server(missing) = missing else {
        panic!()
    };
    assert_eq!(missing.reason.as_deref(), Some("items_required"));
    let many: Vec<String> = (0..257).map(|n| n.to_string()).collect();
    let too_many = client
        .call::<StorageClean>(StorageCleanParams {
            category: CleanCategory::Undo,
            items: Some(many),
        })
        .await
        .unwrap_err();
    let CallError::Server(too_many) = too_many else {
        panic!()
    };
    assert_eq!(too_many.code, ErrorCode::LimitExceeded);
    assert!(
        too_many.message.ends_with("clean_items=256, asked for 257"),
        "{}",
        too_many.message
    );

    let unknown = client
        .request(RawRequest {
            method: "storage.clean".to_owned(),
            params: json!({"category": "everything"}),
            command_id: None,
            env: None,
        })
        .await
        .unwrap_err();
    let CallError::Server(unknown) = unknown else {
        panic!()
    };
    assert_eq!(unknown.reason.as_deref(), Some("unknown_category"));
    drop(client);
    daemon.stop();
}
