use std::fs;
use std::path::Path;
use std::time::{Duration, SystemTime};

use rusqlite::Connection;

use crate::support::daemon::{Daemon, DaemonOptions};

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

#[tokio::test(flavor = "multi_thread")]
async fn maintenance_evicts_old_downloads_and_orphan_history_only() {
    let mut daemon = Daemon::start(DaemonOptions::default());
    let client = daemon.connect().await;
    let live = crate::transport::auth::daemon_pair(&daemon).await.device_id;
    drop(client);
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

    let backup = data.join("db/backups/host-1000-before-migration.db");
    file(&backup, 111, DAY * 200);
    let unrelated = data.join("accounts/sentinel");
    file(&unrelated, 111, DAY * 200);
    let upload = "22222222-2222-4222-8222-222222222222";
    {
        let db = db(&daemon);
        let ancient = now_ms() - 3 * DAY.as_millis() as i64;
        db.execute(
            "INSERT INTO blobs (id, name, mime_type, size, received, created_at) \
             VALUES (?1, 'n', 'text/plain', 200, 200, ?2)",
            rusqlite::params![upload, ancient],
        )
        .unwrap();
        file(&data.join("blobs").join(upload), 200, Duration::ZERO);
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
            "UPDATE device_events SET at = ?1 WHERE device_id = ?2",
            rusqlite::params![now_ms() - 200 * DAY.as_millis() as i64, live],
        )
        .unwrap();
        db.execute(
            "INSERT INTO receipts (command_id, signature, result_json, created_at) \
             VALUES ('cmd-1', 'sig', '{}', ?1)",
            [now_ms()],
        )
        .unwrap();
    }

    daemon.restart();
    let boot = daemon.connect().await.welcome().boot_id.clone();
    let maintained = crate::support::logs::wait_in_folder(
        &daemon.data("logs"),
        "storage.maintained",
        |record| record["boot_id"] == boot.as_str(),
    );
    assert_eq!(maintained["outcome"], "ok", "{maintained}");
    assert_eq!(maintained["downloads_removed"], 1);
    assert_eq!(maintained["downloads_bytes"], 1000);
    assert_eq!(maintained["history_rows"], 2);
    assert!(!cache.join("d-old").exists());
    for kept in ["dev", "b-prev", "c-busy", "e-young"] {
        assert!(cache.join(kept).exists(), "{kept}");
    }
    assert!(backup.exists());
    assert_eq!(fs::read(unrelated).unwrap(), vec![b'x'; 111]);
    assert!(data.join("blobs").join(upload).exists());
    {
        let db = db(&daemon);
        let count = |sql: &str| db.query_row(sql, [], |row| row.get::<_, i64>(0)).unwrap();
        assert_eq!(
            count("SELECT COUNT(*) FROM device_events WHERE device_key = 'gone-old'"),
            0
        );
        assert_eq!(
            count("SELECT COUNT(*) FROM device_events WHERE device_key = 'gone-new'"),
            1
        );
        assert_eq!(
            count("SELECT COUNT(*) FROM machine_events WHERE machine_id = 'gone-old'"),
            0
        );
        assert_eq!(
            count("SELECT COUNT(*) FROM machine_events WHERE machine_id = 'gone-new'"),
            1
        );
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
        assert_eq!(
            count(&format!("SELECT COUNT(*) FROM blobs WHERE id = '{upload}'")),
            1
        );
    }
    daemon.stop();
}
