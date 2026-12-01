use super::*;

async fn upsert(client: &Client, folder: SessionFolder) -> Result<FoldersState, CallError> {
    client
        .call::<FoldersUpsert>(FoldersUpsertParams { folder, app: None })
        .await
}

async fn delete(client: &Client, project: &HostProject, id: &str) -> FoldersState {
    client
        .call::<FoldersDelete>(FoldersDeleteParams {
            app: None,
            project_id: project.id.clone(),
            folder_id: id.to_owned(),
        })
        .await
        .unwrap()
}

fn layout(state: &FoldersState) -> Vec<(String, Vec<String>)> {
    state
        .folders
        .iter()
        .map(|folder| (folder.id.clone(), folder.session_ids.clone()))
        .collect()
}

fn owned(rows: &[(&str, &[&str])]) -> Vec<(String, Vec<String>)> {
    rows.iter()
        .map(|(id, members)| {
            (
                (*id).to_owned(),
                members.iter().map(|member| (*member).to_owned()).collect(),
            )
        })
        .collect()
}

#[tokio::test]
async fn folders_are_project_scoped_ordered_and_exclusive() {
    let host = Host::start().await;
    let check = SchemaCheck::default();
    let client = host.client("a", &check).await;
    let fixture = &host.fixture;
    let (a, b) = (fixture.project.clone(), add_project(fixture, "b").await);
    save(
        fixture,
        &session_of(fixture, &a, "a", "A", 100, vec![user("u", "a")]),
    )
    .await;
    save(
        fixture,
        &session_of(fixture, &b, "b", "B", 100, vec![user("u", "b")]),
    )
    .await;

    let red = SessionFolder {
        name: " Red ".to_owned(),
        custom_color: Some("#AA0000".to_owned()),
        collapsed: true,
        ..folder("red", &a, 2, &["a", "blank", "blank"])
    };
    let state = upsert(&client, red).await.unwrap();
    assert_eq!(state.revision, 1);
    assert_eq!(
        state.folders,
        [SessionFolder {
            name: "Red".to_owned(),
            custom_color: Some("#aa0000".to_owned()),
            collapsed: true,
            ..folder("red", &a, 2, &["a", "blank"])
        }]
    );
    let blue = SessionFolder {
        color_index: Some(1),
        ..folder("blue", &b, 0, &["b"])
    };
    let saved = upsert(&client, blue.clone()).await.unwrap();
    assert_eq!(saved.folders, std::slice::from_ref(&blue));

    let folders = host.organization.folders();
    let foreign = folders
        .assign(AppId::MINICODE, &a.id, "b", Some("red"), None)
        .await;
    let error = foreign.unwrap_err();
    assert_eq!(
        (error.code, error.reason.as_deref()),
        (ErrorCode::BadRequest, Some("session_in_other_project"))
    );
    let stolen = SessionFolder {
        id: "red".to_owned(),
        ..blue
    };
    assert_eq!(
        refusal(upsert(&client, stolen).await),
        (
            ErrorCode::BadRequest,
            Some("folder_in_other_project".to_owned())
        )
    );
    let missing = folders
        .assign(AppId::MINICODE, &a.id, "a", Some("missing"), None)
        .await;
    assert_eq!(missing.unwrap_err().code, ErrorCode::NotFound);

    let state = upsert(&client, folder("top", &a, 0, &["a"])).await.unwrap();
    assert_eq!(
        layout(&state),
        owned(&[("top", &["a"]), ("red", &["blank"])])
    );
    folders
        .assign(AppId::MINICODE, &a.id, "blank", None, None)
        .await
        .unwrap();
    assert_eq!(
        layout(&FoldersState {
            revision: 0,
            folders: folders.list(AppId::MINICODE, &a.id).await.unwrap()
        }),
        owned(&[("top", &["a"])])
    );
    let state = delete(&client, &a, "top").await;
    assert!(state.folders.is_empty());
    assert!(fixture.find("a").await.is_some());
    let blank_name = SessionFolder {
        name: " ".to_owned(),
        ..folder("x", &a, 0, &["a"])
    };
    assert_eq!(
        refusal(upsert(&client, blank_name).await).0,
        ErrorCode::BadRequest
    );
    let unknown = folder(
        "x",
        &HostProject {
            id: "missing".to_owned(),
            cwd: "/".to_owned(),
            name: "missing".to_owned(),
            ..HostProject::default()
        },
        0,
        &[],
    );
    assert_eq!(
        refusal(upsert(&client, unknown).await).0,
        ErrorCode::NotFound
    );
    check.assert_clean();
}

#[tokio::test]
async fn the_folders_topic_sends_each_change_once() {
    let host = Host::start().await;
    let check = SchemaCheck::default();
    let client = host.client("a", &check).await;
    let project = host.fixture.project.clone();
    let mut topic = client
        .subscribe::<FoldersTopic>(
            FoldersTopicParams {
                app: None,
                project_id: project.id.clone(),
            },
            None,
        )
        .await
        .unwrap();
    let first = next_folders(&mut topic).await;
    assert_eq!(first, FoldersState::default());

    let saved = upsert(&client, folder("f", &project, 0, &["s"]))
        .await
        .unwrap();
    assert_eq!(next_folders(&mut topic).await, saved);
    assert_eq!(delete(&client, &project, "missing").await, saved);
    let folders = host.organization.folders();
    folders
        .assign(AppId::MINICODE, &project.id, "s", Some("f"), None)
        .await
        .unwrap();
    let deleted = delete(&client, &project, "f").await;
    assert_eq!(deleted.revision, saved.revision + 1);
    assert_eq!(next_folders(&mut topic).await, deleted);

    let mut unknown = client
        .subscribe::<FoldersTopic>(
            FoldersTopicParams {
                app: None,
                project_id: "missing".to_owned(),
            },
            None,
        )
        .await
        .unwrap();
    match unknown.next().await.unwrap().unwrap() {
        Step::End { reason, .. } => assert_eq!(reason, EndReason::NotFound),
        other => panic!("an unknown project's folders opened with {other:?}"),
    }
    check.assert_clean();
}

#[tokio::test]
async fn deleting_a_folder_member_bumps_the_folders_revision() {
    let host = Host::start().await;
    let check = SchemaCheck::default();
    let client = host.client("a", &check).await;
    let project = host.fixture.project.clone();
    let kept = create(&client, "create-kept", &project).await.unwrap();
    let gone = create(&client, "create-gone", &project).await.unwrap();
    let saved = upsert(&client, folder("f", &project, 0, &[&kept, &gone]))
        .await
        .unwrap();
    let mut topic = client
        .subscribe::<FoldersTopic>(
            FoldersTopicParams {
                app: None,
                project_id: project.id.clone(),
            },
            None,
        )
        .await
        .unwrap();
    assert_eq!(next_folders(&mut topic).await, saved);

    client
        .request(minicode_client::RawRequest {
            method: SessionsDelete::NAME.to_owned(),
            params: json!({ "projectId": project.id, "sessionId": gone }),
            command_id: Some(CommandId("delete-gone".to_owned())),
            env: None,
        })
        .await
        .unwrap();
    let after = next_folders(&mut topic).await;
    assert_eq!(after.revision, saved.revision + 1);
    assert_eq!(layout(&after), owned(&[("f", &[kept.as_str()])]));
    check.assert_clean();
}

async fn next_folders(topic: &mut minicode_client::Subscription<FoldersTopic>) -> FoldersState {
    let step = tokio::time::timeout(WAIT, topic.next())
        .await
        .expect("the folders topic went quiet")
        .expect("the folders topic closed")
        .unwrap();
    match step {
        Step::Snapshot { data, cursor } | Step::Event { data, cursor } => {
            assert!(cursor.ends_with(&format!(".{}", data.revision)), "{cursor}");
            data
        }
        other => panic!("the folders topic sent {other:?}"),
    }
}
