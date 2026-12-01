use minicode_client::Step;
use minicode_protocol::sessions::{
    HostSession, KnownSession, SessionsListParams, SessionsListResume, SessionsListSnapshot,
    SessionsListTopic,
};
use minicode_sessions::store::SaveEvent;

use super::topics::step;
use super::{Host, fields, next};
use crate::client::SchemaCheck;

#[tokio::test]
async fn sessions_list_reopen_with_known_rows_sends_only_changed_and_removed_rows() {
    let host = Host::start().await;
    let check = SchemaCheck::default();
    let client = host.client("known", &check).await;
    let rows: Vec<HostSession> = ["kept", "edited", "deleted"]
        .into_iter()
        .map(|id| host.fixture.session(id, vec![]))
        .collect();
    for row in &rows {
        host.fixture
            .save(row, None, fields(), SaveEvent::Changed)
            .await;
    }
    let params = SessionsListParams {
        project_id: host.fixture.project.id.clone(),
        ..Default::default()
    };
    let mut list = client
        .subscribe::<SessionsListTopic>(params.clone(), None)
        .await
        .unwrap();
    let Step::Snapshot {
        data: SessionsListSnapshot::List(held),
        ..
    } = step(&mut list).await
    else {
        panic!("a list opened without known rows sends them all");
    };
    assert_eq!(held.len(), 3);
    drop(list);
    let known: Vec<KnownSession> = held
        .iter()
        .map(|row| KnownSession {
            id: row.id.clone(),
            revision: row.revision,
        })
        .collect();
    let edited = next(&rows[1], |row| row.session.title = "edited".to_owned());
    host.fixture
        .save(&edited, Some(&rows[1]), fields(), SaveEvent::Changed)
        .await;
    host.fixture
        .sql("DELETE FROM sessions WHERE id = 'deleted'")
        .await;
    let mut resumed = client
        .subscribe::<SessionsListTopic>(
            SessionsListParams {
                known: Some(known),
                ..params
            },
            None,
        )
        .await
        .unwrap();
    let Step::Snapshot {
        data: SessionsListSnapshot::Resume(SessionsListResume::Changed { sessions, removed }),
        ..
    } = step(&mut resumed).await
    else {
        panic!("a reopen with known rows answers changed");
    };
    let sent: Vec<(&str, &str)> = sessions
        .iter()
        .map(|row| (row.id.as_str(), row.title.as_str()))
        .collect();
    assert_eq!(sent, [("edited", "edited")]);
    assert_eq!(removed, ["deleted"]);
    check.assert_clean();
}
