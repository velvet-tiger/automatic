//! Keys, reads and settings together, against a stand-in for Linear.

use std::fs;
use std::future::Future;
use std::path::{Path, PathBuf};
use std::time::Duration;

use serde_json::{json, Value};

use super::linear::test_server::{Answer, TestServer};
use super::linear::{
    add_api_key, list_key_accounts, remove_api_key, replace_api_key, LinearClient,
};
use super::*;
use crate::core::integrations::KeyAccount;
use crate::core::{get_automatic_dir, secret_store, temp_test_home, Project};

/// Never a real key. Any output that holds it leaks one.
const KEY: &str = "lin_api_MARKERkey0001";
const NEW_KEY: &str = "lin_api_MARKERkey0002";
const LINEAR_PROJECT: &str = "11111111-aaaa-4bbb-8ccc-000000000001";

fn run<T>(work: impl Future<Output = T>) -> T {
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .expect("runtime")
        .block_on(work)
}

// ── Answers ──────────────────────────────────────────────────────────────────

fn owner_of(workspace: &str, user: &str) -> Answer {
    let viewer = json!({
        "id": user, "displayName": user.to_uppercase(),
        "organization": { "id": workspace, "name": workspace.to_uppercase() },
    });
    Answer::json(200, json!({ "data": { "viewer": viewer } }))
}

fn owner() -> Answer {
    owner_of("acme", "sam")
}

fn failure(status: u16, code: &str) -> Answer {
    // The reply repeats the key, as a careless service could.
    let error = json!({ "message": format!("bad {KEY} {NEW_KEY}"), "extensions": { "code": code } });
    Answer::json(status, json!({ "errors": [error] }))
}

fn issue(key: &str, status: &str) -> Value {
    json!({
        "id": format!("id-{key}"), "identifier": key, "title": format!("Title of {key}"),
        "priority": 2, "url": format!("https://linear.app/acme/issue/{key}"),
        "updatedAt": "2026-12-30T01:02:03.000Z",
        "state": { "id": format!("s-{status}"), "name": format!("Our {status}"), "color": "#5E6AD2", "type": status },
        "assignee": { "id": "sam", "displayName": "Sam", "isMe": true },
        "cycle": { "id": "c14", "name": null, "number": 14, "isActive": true },
        "labels": { "nodes": [{ "name": "Backend" }] },
    })
}

fn tasks_data(open: Vec<Value>, more_open: bool, closed: Vec<Value>, more_closed: bool) -> Value {
    json!({
        "source": { "nodes": [{ "id": LINEAR_PROJECT }] },
        "open": { "nodes": open, "pageInfo": { "hasNextPage": more_open } },
        "closed": { "nodes": closed, "pageInfo": { "hasNextPage": more_closed } },
    })
}

fn no_tasks() -> Answer {
    Answer::json(200, json!({ "data": tasks_data(vec![], false, vec![], false) }))
}

// ── A project on this machine ────────────────────────────────────────────────

fn automatic_dir() -> PathBuf {
    get_automatic_dir().expect("dir")
}

fn add(client: &LinearClient) -> KeyAccount {
    run(add_api_key(client, KEY, None)).expect("add")
}

/// The accounts with a readable record.
fn accounts() -> Vec<KeyAccount> {
    list_key_accounts().expect("list").accounts
}

fn record_path(account: &str) -> PathBuf {
    automatic_dir().join(format!("connections/api-keys/{account}.json"))
}

fn secret_name(account: &str) -> String {
    format!("connection:{account}:api_key")
}

fn stored_key(account: &str) -> Option<String> {
    secret_store::load_secret_if_present(&secret_name(account)).expect("store")
}

fn tracker(account: &str) -> TaskTracker {
    let project = LinearProject { id: LINEAR_PROJECT.into(), name: "Storefront".into() };
    TaskTracker::Linear { account: account.into(), project }
}

fn save(project: &Project) {
    crate::core::save_project("app", &serde_json::to_string(project).expect("json")).expect("save");
}

fn reread() -> Project {
    serde_json::from_str(&crate::core::read_project("app").expect("read")).expect("parse")
}

/// Register the folder `dir` as the project `app`.
fn register(dir: &Path) {
    save(&Project {
        name: "app".into(),
        directory: dir.to_string_lossy().into_owned(),
        ..Default::default()
    });
}

fn pointer_path() -> PathBuf {
    crate::core::resolve_registry_entry("app").expect("resolve").expect("entry").path
}

fn pointer() -> Value {
    serde_json::from_str(&fs::read_to_string(pointer_path()).expect("read")).expect("json")
}

fn edit_pointer(edit: impl FnOnce(&mut Value)) {
    let mut value = pointer();
    edit(&mut value);
    fs::write(pointer_path(), value.to_string()).expect("write");
}

/// The text of every file under `dir`.
fn all_text(dir: &Path) -> String {
    let mut text = String::new();
    for entry in fs::read_dir(dir).expect("dir") {
        let path = entry.expect("entry").path();
        if path.is_dir() {
            text.push_str(&all_text(&path));
        } else {
            text.push_str(&String::from_utf8_lossy(&fs::read(&path).expect("read")));
        }
    }
    text
}

/// What a test that reads tasks needs: a home, a folder, and an account that
/// the project `app` uses.
struct Setup {
    _home: crate::core::TempTestHome,
    dir: tempfile::TempDir,
    server: TestServer,
    client: LinearClient,
    account: KeyAccount,
}

/// `answers` are the ones after the key check.
fn set_up(answers: Vec<Answer>) -> Setup {
    let home = temp_test_home();
    let dir = tempfile::tempdir().expect("tempdir");
    register(dir.path());
    let server = TestServer::start(std::iter::once(owner()).chain(answers).collect());
    let client = server.client();
    let account = add(&client);
    save_task_tracker("app", Some(&tracker(&account.id))).expect("save tracker");
    Setup { _home: home, dir, server, client, account }
}

impl Setup {
    fn list(&self) -> Result<TaskList, TaskError> {
        run(list_project_tasks(&self.client, "app"))
    }

    fn error(&self) -> TaskError {
        let error = self.list().expect_err("the read failed");
        assert_no_key(&error);
        error
    }
}

fn assert_no_key(shown: &(impl std::fmt::Debug + serde::Serialize)) {
    let text = format!("{:?} {}", shown, serde_json::to_string(shown).expect("json"));
    assert!(!text.contains("MARKER"), "{text}");
}

// ── 1. Keys ──────────────────────────────────────────────────────────────────

#[test]
fn a_key_linear_accepts_is_added_without_being_shown_or_written_down() {
    let _home = temp_test_home();
    let server = TestServer::start(vec![owner()]);
    let account = run(add_api_key(&server.client(), &format!("  {KEY}\n"), None)).expect("add");

    assert_eq!(account.label, "ACME");
    assert_eq!(account.user.name, "SAM");
    assert_eq!(accounts(), [account.clone()]);
    assert_eq!(stored_key(&account.id).as_deref(), Some(KEY));
    assert_no_key(&account);
    let written = all_text(&automatic_dir());
    assert!(written.contains("\"api_key\""), "the record is there");
    assert!(!written.contains("MARKER"));

    let [request] = server.requests().try_into().expect("one request");
    let request: String = request;
    assert!(request.to_lowercase().contains(&format!("\nauthorization: {}\r\n", KEY.to_lowercase())));
    assert_eq!(request.matches(KEY).count(), 1, "the key is in one header only");
}

#[test]
fn a_key_linear_refuses_is_not_saved() {
    for (answer, kind) in [
        (failure(401, "AUTHENTICATION_ERROR"), TaskErrorKind::KeyRefused),
        (failure(200, "AUTHENTICATION_ERROR"), TaskErrorKind::KeyRefused),
        (failure(200, "SOMETHING_ELSE"), TaskErrorKind::Failed),
        (failure(429, "RATELIMITED"), TaskErrorKind::RateLimited),
        (Answer::text(200, "{}"), TaskErrorKind::BadReply),
    ] {
        let _home = temp_test_home();
        let server = TestServer::start(vec![answer]);
        let key = "lin_api_MARKERrefused";
        let error = run(add_api_key(&server.client(), key, None)).expect_err("refused");
        assert_eq!(error.kind, kind);
        assert!(!secret_store::test_store_holds(key));
        assert_no_key(&error);
        assert_eq!(accounts(), []);
        assert!(!automatic_dir().join("connections").exists());
    }
}

#[test]
fn text_that_cannot_be_a_key_is_never_sent() {
    let _home = temp_test_home();
    let server = TestServer::start(vec![]);
    let long = "k".repeat(600);
    for text in ["", "  ", "two words", "line\nbreak", "Bearer lin_api_x", "clé", long.as_str()] {
        let error = run(add_api_key(&server.client(), text, None)).expect_err("refused");
        assert_eq!(error.kind, TaskErrorKind::InvalidKey, "{text:?}");
    }
    assert_eq!(server.requests().len(), 0);
}

#[test]
fn an_account_that_cannot_be_recorded_leaves_no_key() {
    let _home = temp_test_home();
    // A file where the records folder belongs.
    fs::create_dir_all(automatic_dir()).expect("mkdir");
    fs::write(automatic_dir().join("connections"), "").expect("write");
    let server = TestServer::start(vec![owner()]);
    let key = "lin_api_MARKERnowhere";
    run(add_api_key(&server.client(), key, None)).expect_err("cannot be recorded");
    assert!(!secret_store::test_store_holds(key));
}

#[test]
fn one_user_has_one_account_for_a_workspace_and_names_stay_apart() {
    let _home = temp_test_home();
    let server = TestServer::start(vec![
        owner(),
        owner(),
        owner_of("acme", "priya"),
        owner_of("other", "sam"),
    ]);
    let client = server.client();
    add(&client);
    let again = run(add_api_key(&client, NEW_KEY, None)).expect_err("the same user");
    assert_eq!(again.kind, TaskErrorKind::AlreadyAdded);
    let second = run(add_api_key(&client, NEW_KEY, None)).expect("another user");
    assert_eq!(second.label, "ACME (PRIYA)");
    let taken = run(add_api_key(&client, NEW_KEY, Some("acme"))).expect_err("the name is taken");
    assert!(taken.message.contains("already an account named"), "{}", taken.message);
}

#[test]
fn a_replaced_key_is_the_one_sent_from_then_on() {
    let setup = set_up(vec![no_tasks(), owner(), no_tasks()]);
    setup.list().expect("list");
    let account = run(replace_api_key(&setup.client, &setup.account.id, NEW_KEY)).expect("replace");
    assert_eq!(account, setup.account);
    setup.list().expect("list");
    assert_eq!(stored_key(&account.id).as_deref(), Some(NEW_KEY));
    let requests = setup.server.requests();
    assert!(requests[1].contains(KEY));
    assert!(requests[3].contains(NEW_KEY));
}

#[test]
fn a_failed_replacement_leaves_the_old_key_in_place() {
    for (answer, kind) in [
        (failure(401, "AUTHENTICATION_ERROR"), TaskErrorKind::KeyRefused),
        (owner_of("other", "sam"), TaskErrorKind::DifferentWorkspace),
        (Answer::text(502, "down"), TaskErrorKind::Failed),
    ] {
        let setup = set_up(vec![answer]);
        let id = &setup.account.id;
        let error = run(replace_api_key(&setup.client, id, NEW_KEY)).expect_err("refused");
        assert_eq!(error.kind, kind);
        assert_no_key(&error);
        assert_eq!(stored_key(id).as_deref(), Some(KEY));
        assert_eq!(accounts(), [setup.account.clone()]);
    }
}

#[cfg(unix)]
#[test]
fn a_replacement_that_cannot_be_recorded_puts_the_old_key_back() {
    use std::os::unix::fs::PermissionsExt;
    let setup = set_up(vec![owner_of("acme", "priya")]);
    let records = automatic_dir().join("connections/api-keys");
    let allow = |mode| fs::set_permissions(&records, fs::Permissions::from_mode(mode)).expect("mode");
    allow(0o500);
    let result = run(replace_api_key(&setup.client, &setup.account.id, NEW_KEY));
    allow(0o700);
    result.expect_err("cannot be recorded");
    assert_eq!(stored_key(&setup.account.id).as_deref(), Some(KEY));
}

#[test]
fn a_replacement_the_store_refuses_changes_nothing() {
    use secret_store::{set_test_fault, TestFault};
    let setup = set_up(vec![owner_of("acme", "priya")]);
    let id = &setup.account.id;
    set_test_fault(&secret_name(id), Some(TestFault::StoreRefused));
    let result = run(replace_api_key(&setup.client, id, NEW_KEY));
    set_test_fault(&secret_name(id), None);
    let error = result.expect_err("the store refused");
    assert_eq!(error.kind, TaskErrorKind::SecretStore);
    assert_no_key(&error);
    assert_eq!(stored_key(id).as_deref(), Some(KEY));
    assert_eq!(accounts(), [setup.account.clone()], "the record is put back");
}

#[test]
fn a_malformed_stored_key_asks_for_a_new_one_and_can_be_replaced() {
    let setup = set_up(vec![owner(), no_tasks()]);
    let id = &setup.account.id;
    secret_store::store_secret(&secret_name(id), "two words").expect("store");
    crate::core::integrations::forget_known_key(id);
    assert_eq!(setup.error().kind, TaskErrorKind::KeyRefused);
    run(replace_api_key(&setup.client, id, NEW_KEY)).expect("replace");
    setup.list().expect("list");
    assert_eq!(stored_key(id).as_deref(), Some(NEW_KEY));
}

#[test]
fn a_damaged_account_is_listed_and_can_be_removed() {
    let setup = set_up(vec![]);
    let id = &setup.account.id;
    fs::write(record_path(id), "{").expect("write");
    let listed = list_key_accounts().expect("list");
    assert_eq!(listed.accounts, []);
    assert_eq!(serde_json::to_value(&listed.damaged).expect("json"), json!([{ "id": id }]));

    let error = setup.error();
    assert_eq!(error.kind, TaskErrorKind::AccountDamaged);
    assert!(!error.message.contains(".json"), "{}", error.message);
    let replaced = run(replace_api_key(&setup.client, id, NEW_KEY)).expect_err("damaged");
    assert_eq!(replaced.kind, TaskErrorKind::AccountDamaged);

    assert_eq!(remove_api_key(id).expect("remove").projects, ["app"]);
    assert_eq!(stored_key(id), None);
    assert_eq!(list_key_accounts().expect("list").damaged, []);
}

#[test]
fn a_key_is_deleted_even_when_the_projects_cannot_be_listed() {
    let setup = set_up(vec![]);
    let id = &setup.account.id;
    let projects = pointer_path().parent().expect("folder").to_path_buf();
    fs::remove_dir_all(&projects).expect("remove");
    // A file where the folder belongs.
    fs::write(&projects, "").expect("write");
    let removed = remove_api_key(id).expect("remove");
    assert!(removed.projects.is_empty() && removed.warning.is_some(), "{removed:?}");
    assert_eq!(stored_key(id), None);
}

#[test]
fn removing_a_key_keeps_the_projects_settings_and_reads_say_it_is_missing() {
    let setup = set_up(vec![]);
    let id = &setup.account.id;
    assert_eq!(remove_api_key(id).expect("remove").projects, ["app"]);
    assert_eq!(stored_key(id), None);
    assert_eq!(accounts(), []);

    assert_eq!(read_task_tracker("app").expect("read"), Some(tracker(id)));
    assert_eq!(setup.error().kind, TaskErrorKind::AccountMissing);
    assert_eq!(setup.server.requests().len(), 1, "only the key check was sent");
    let again = remove_api_key(id).expect_err("already removed");
    assert_eq!(again.kind, TaskErrorKind::AccountMissing);
}

#[test]
fn a_key_the_store_will_not_delete_can_be_removed_later() {
    use secret_store::{set_test_fault, TestFault};
    let setup = set_up(vec![]);
    let id = &setup.account.id;
    let entry = secret_name(id);
    set_test_fault(&entry, Some(TestFault::Unreadable));
    let failed = remove_api_key(id);
    set_test_fault(&entry, None);
    assert_eq!(failed.expect_err("the store refused").kind, TaskErrorKind::SecretStore);
    assert_eq!(accounts().len(), 1);
    remove_api_key(id).expect("remove");
    assert_eq!(stored_key(id), None);
}

/// The account needs no connection to Linear to go away, so removing it takes
/// no client. This fails to compile when it needs one again.
#[test]
fn removing_a_key_needs_no_client() {
    let setup = set_up(vec![]);
    let id = setup.account.id.clone();
    let remove: fn(&str) -> Result<linear::RemovedKeyAccount, TaskError> = remove_api_key;
    remove(&id).expect("remove");
    assert_eq!(stored_key(&id), None);
    assert_eq!(setup.server.requests().len(), 1, "only the key check was sent");
}

#[cfg(unix)]
#[test]
fn an_account_in_a_folder_that_cannot_be_read_is_not_taken_for_removed() {
    use std::os::unix::fs::PermissionsExt;
    let setup = set_up(vec![]);
    let id = &setup.account.id;
    let folder = record_path(id).parent().expect("folder").to_path_buf();
    let set_mode = |mode| fs::set_permissions(&folder, fs::Permissions::from_mode(mode)).expect("chmod");
    set_mode(0o000);
    let failed = remove_api_key(id);
    set_mode(0o700);
    let error = failed.expect_err("the folder cannot be read");
    assert_eq!(error.kind, TaskErrorKind::Failed);
    assert_eq!(accounts().len(), 1);
    assert_eq!(stored_key(id).as_deref(), Some(KEY), "the key stays with its account");
}

#[test]
fn erasing_the_apps_data_deletes_every_key_even_with_a_damaged_record() {
    let _home = temp_test_home();
    let server = TestServer::start(vec![owner(), owner_of("other", "sam")]);
    let client = server.client();
    let good = add(&client);
    let damaged = add(&client);
    fs::write(record_path(&damaged.id), "not json").expect("write");
    crate::core::erase_app_data().expect("erase");
    assert_eq!(stored_key(&good.id), None);
    assert_eq!(stored_key(&damaged.id), None);
    assert_eq!(accounts(), []);
}

#[test]
fn erasing_deletes_the_keys_when_the_mcp_servers_cannot_be_listed() {
    let setup = set_up(vec![]);
    let servers = crate::core::get_mcp_servers_dir().expect("dir");
    if servers.exists() {
        fs::remove_dir_all(&servers).expect("remove");
    }
    // A file where the folder belongs.
    fs::create_dir_all(servers.parent().expect("folder")).expect("mkdir");
    fs::write(&servers, "").expect("write");
    let error = crate::core::erase_app_data().map(|_| ()).expect_err("reported");
    assert!(error.contains("some sign-ins could not be removed"), "{error}");
    assert_eq!(stored_key(&setup.account.id), None);
}

#[test]
fn a_key_account_is_not_an_mcp_account_and_blocks_no_server() {
    let setup = set_up(vec![]);
    let record = record_path(&setup.account.id);
    let config = json!({ "type": "http", "url": "https://mcp.linear.app/mcp" }).to_string();
    for damaged in [false, true] {
        if damaged {
            fs::write(&record, "not json").expect("write");
        }
        assert_eq!(crate::core::integrations::list_connections().expect("list"), []);
        crate::core::save_mcp_server_config("linear", &config).expect("save");
        crate::core::delete_mcp_server_config("linear").expect("nothing guards it");
    }
}

// ── 2. Tasks ─────────────────────────────────────────────────────────────────

#[test]
fn a_projects_tasks_come_back_in_the_shared_shape_from_one_request() {
    let open = ["triage", "backlog", "unstarted", "started", "brand-new"];
    let closed = ["completed", "canceled", "duplicate"];
    let issues = |types: &[&str]| types.iter().map(|kind| issue(kind, kind)).collect::<Vec<_>>();
    let data = tasks_data(issues(&open), false, issues(&closed), false);
    let setup = set_up(vec![Answer::json(200, json!({ "data": data }))]);
    let list = setup.list().expect("list");

    use TaskStatusKind::*;
    let kinds: Vec<_> =
        list.tasks.iter().map(|task| (task.status.kind, task.status.recognized)).collect();
    assert_eq!(
        kinds,
        [
            (Backlog, true),
            (Backlog, true),
            (ToDo, true),
            (Started, true),
            (Backlog, false),
            (Done, true),
            (Canceled, true),
            (Canceled, true),
        ]
    );
    assert_eq!(
        serde_json::to_value(&list.tasks[3]).expect("json"),
        json!({
            "id": "id-started", "key": "started", "title": "Title of started",
            "status": {
                "id": "s-started", "name": "Our started", "color": "#5E6AD2",
                "kind": "started", "recognized": true,
            },
            "priority": "high",
            "assignee": { "id": "sam", "name": "Sam", "is_me": true },
            "cycle": { "id": "c14", "name": null, "number": 14, "is_current": true },
            "labels": ["Backend"],
            "url": "https://linear.app/acme/issue/started",
            "updated_at": "2026-12-30T01:02:03Z",
        })
    );
    assert!(!list.more_open && !list.more_closed);
    let requests = setup.server.requests();
    assert_eq!(requests.len(), 2, "the key check and one read");
    assert!(requests[1].contains(LINEAR_PROJECT));
}

#[test]
fn a_task_can_have_no_assignee_cycle_labels_or_priority() {
    let mut bare = issue("SHOP-1", "backlog");
    bare["assignee"] = Value::Null;
    bare["cycle"] = Value::Null;
    bare["priority"] = json!(0);
    bare["labels"] = json!({ "nodes": [] });
    let data = tasks_data(vec![bare], false, vec![], false);
    let list = set_up(vec![Answer::json(200, json!({ "data": data }))]).list().expect("list");
    let task = &list.tasks[0];
    assert_eq!((&task.assignee, &task.cycle, task.priority), (&None, &None, TaskPriority::None));
    assert!(task.labels.is_empty());
}

#[test]
fn a_capped_list_says_that_more_exist() {
    for (more_open, more_closed) in [(true, false), (false, true)] {
        let data = tasks_data(
            vec![issue("SHOP-1", "started")],
            more_open,
            vec![issue("SHOP-2", "completed")],
            more_closed,
        );
        let list = set_up(vec![Answer::json(200, json!({ "data": data }))]).list().expect("list");
        assert_eq!((list.more_open, list.more_closed), (more_open, more_closed));
    }
}

#[test]
fn a_project_with_no_tasks_is_an_empty_list() {
    let list = set_up(vec![no_tasks()]).list().expect("list");
    assert!(list.tasks.is_empty());
}

#[test]
fn a_task_comes_with_its_description_and_comments_oldest_first() {
    let comment = |id: &str, author: Value| {
        let mut comment = json!({
            "id": id, "body": format!("Body {id}"), "createdAt": "2026-12-30T01:02:03.000Z",
            "parent": null, "user": null, "externalUser": null, "botActor": null,
        });
        for (field, value) in author.as_object().expect("author") {
            comment[field] = value.clone();
        }
        comment
    };
    let mut found = issue("SHOP-142", "started");
    found["description"] = json!("Retry **five** times.");
    found["comments"] = json!({
        "nodes": [
            comment("4", json!({})),
            comment("3", json!({ "botActor": { "name": "GitHub" } })),
            comment("2", json!({ "externalUser": { "displayName": "Lee" }, "parent": { "id": "1" } })),
            comment("1", json!({ "user": { "displayName": "Priya" } })),
        ],
        "pageInfo": { "hasNextPage": true },
    });
    let setup = set_up(vec![
        Answer::json(200, json!({ "data": { "found": { "nodes": [found] } } })),
        Answer::json(200, json!({ "data": { "found": { "nodes": [] } } })),
    ]);
    let read = || run(read_project_task(&setup.client, "app", "task-id"));
    let detail = read().expect("detail");
    assert_eq!(detail.task.key, "SHOP-142");
    assert_eq!(detail.description, "Retry **five** times.");
    assert!(detail.more_comments);
    let comments: Vec<_> = detail
        .comments
        .iter()
        .map(|comment| (comment.id.as_str(), comment.author.as_deref(), comment.parent_id.as_deref()))
        .collect();
    assert_eq!(
        comments,
        [
            ("1", Some("Priya"), None),
            ("2", Some("Lee"), Some("1")),
            ("3", Some("GitHub"), None),
            ("4", None, None),
        ]
    );
    assert_eq!(read().expect_err("gone").kind, TaskErrorKind::NotFound);
}

#[test]
fn the_setup_screen_can_list_and_search_projects() {
    let page = |more: bool| {
        let projects = json!({
            "nodes": [{ "id": LINEAR_PROJECT, "name": "Storefront" }],
            "pageInfo": { "hasNextPage": more },
        });
        Answer::json(200, json!({ "data": { "projects": projects } }))
    };
    let setup = set_up(vec![page(true), page(false)]);
    let list = |search| run(setup.client.list_projects(&setup.account.id, search)).expect("list");
    let all = list(Some("  "));
    assert_eq!(all.projects[0].name, "Storefront");
    assert!(all.more);
    assert!(!list(Some(" store ")).more);
    let requests = setup.server.requests();
    assert!(requests[1].contains(r#""filter":{}"#), "{}", requests[1]);
    assert!(requests[2].contains(r#"{"containsIgnoreCase":"store"}"#), "{}", requests[2]);
}

// ── 3. Failed reads ──────────────────────────────────────────────────────────

#[test]
fn every_failed_read_gives_its_own_reason_and_never_a_list() {
    let half = json!({
        "data": tasks_data(vec![issue("SHOP-1", "started")], false, vec![], false),
        "errors": [{ "message": KEY }],
    });
    let mut gone = tasks_data(vec![], false, vec![], false);
    gone["source"]["nodes"] = json!([]);
    let mut odd = issue("SHOP-1", "started");
    odd["title"] = Value::Null;
    let odd = json!({ "data": tasks_data(vec![odd], false, vec![], false) });
    let too_large = (16 * 1024 * 1024 + 1).to_string();
    use TaskErrorKind::*;
    for (what, answer, kind) in [
        ("errors with 200", failure(200, "INTERNAL"), Failed),
        ("errors beside data", Answer::json(200, half), Failed),
        ("a project that is gone", Answer::json(200, json!({ "data": gone })), SourceMissing),
        ("a refused key", failure(401, "AUTHENTICATION_ERROR"), KeyRefused),
        ("a 401 with no body", Answer::text(401, ""), KeyRefused),
        ("a key with no access", failure(403, "FORBIDDEN"), NoAccess),
        ("a bad request", failure(400, "GRAPHQL_VALIDATION_FAILED"), Failed),
        ("an outage", Answer::text(503, "<html>"), Failed),
        ("no data", Answer::json(200, json!({ "data": null })), BadReply),
        ("no data at all", Answer::text(200, "{}"), BadReply),
        ("not JSON", Answer::text(200, KEY), BadReply),
        ("an empty reply", Answer::text(200, ""), BadReply),
        ("a wrong field", Answer::json(200, odd), BadReply),
        ("too large", Answer::text(200, "").header("content-length", &too_large), BadReply),
    ] {
        let error = set_up(vec![answer]).error();
        assert_eq!(error.kind, kind, "{what}: {}", error.message);
        assert!(!error.message.is_empty() && error.retry_at.is_none(), "{what}");
    }
}

#[test]
fn a_reply_that_grows_too_large_without_saying_so_is_refused() {
    let body = "x".repeat(16 * 1024 * 1024 + 1);
    let chunked = format!("{:x}\r\n{body}\r\n0\r\n\r\n", body.len());
    let answer =
        Answer::text(200, &chunked).header("transfer-encoding", "chunked").without_length();
    assert_eq!(set_up(vec![answer]).error().kind, TaskErrorKind::BadReply);
}

#[test]
fn a_network_failure_says_so_and_shows_no_key() {
    let mut setup = set_up(vec![]);
    setup.client = LinearClient::for_test_server("http://127.0.0.1:1/", Duration::from_secs(30));
    assert_eq!(setup.error().kind, TaskErrorKind::Unreachable);
}

#[test]
fn an_answer_that_never_comes_times_out() {
    let mut setup = set_up(vec![Answer::silence()]);
    setup.client = LinearClient::for_test_server(&setup.server.url, Duration::from_millis(300));
    assert_eq!(setup.error().kind, TaskErrorKind::TimedOut);
}

#[test]
fn a_rate_limit_in_any_form_stops_requests_until_the_wait_ends() {
    for answer in [
        failure(429, "RATELIMITED").header("retry-after", "120"),
        Answer::text(429, "").header("retry-after", "120"),
        failure(400, "RATELIMITED").header("retry-after", "120"),
        failure(200, "RATELIMITED").header("retry-after", "120"),
    ] {
        let setup = set_up(vec![answer]);
        let first = setup.error();
        assert_eq!(first.kind, TaskErrorKind::RateLimited);
        let wait = first.retry_at.expect("a time") - chrono::Utc::now();
        assert!((100..=120).contains(&wait.num_seconds()), "{wait}");
        assert_eq!(setup.error(), first, "the wait does not move");
        assert_eq!(setup.server.requests().len(), 2, "nothing more was sent");
    }
}

#[test]
fn requests_start_again_when_the_wait_ends() {
    let setup = set_up(vec![Answer::text(429, "").header("retry-after", "1"), no_tasks()]);
    assert_eq!(setup.error().kind, TaskErrorKind::RateLimited);
    std::thread::sleep(Duration::from_millis(1100));
    setup.list().expect("list");
}

#[test]
fn a_wrong_header_blocks_an_account_for_an_hour_at_most() {
    for (header, longest) in [("604800", 3600), ("soon", 60)] {
        let error = set_up(vec![Answer::text(429, "").header("retry-after", header)]).error();
        let wait = error.retry_at.expect("a time") - chrono::Utc::now();
        assert!((longest - 20..=longest).contains(&wait.num_seconds()), "{header}: {wait}");
    }
}

#[test]
fn replacing_the_key_ends_the_wait_and_a_failed_replacement_does_not() {
    let setup = set_up(vec![
        Answer::text(429, "").header("retry-after", "900"),
        failure(401, "AUTHENTICATION_ERROR"),
        owner(),
        no_tasks(),
    ]);
    let id = &setup.account.id;
    assert_eq!(setup.error().kind, TaskErrorKind::RateLimited);
    run(replace_api_key(&setup.client, id, NEW_KEY)).expect_err("refused");
    assert_eq!(setup.error().kind, TaskErrorKind::RateLimited);
    run(replace_api_key(&setup.client, id, NEW_KEY)).expect("replace");
    setup.list().expect("the wait is over");
}

/// Start a read, run `change` while Linear holds the answer back, then let
/// the answer through and return what the read gave.
fn change_during_a_read(
    setup: &Setup,
    release: std::sync::mpsc::Sender<()>,
    change: impl Future<Output = ()>,
) -> Result<TaskList, TaskError> {
    let changes = async {
        while setup.server.requests().len() < 2 {
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
        change.await;
        release.send(()).expect("release");
    };
    run(async { tokio::join!(list_project_tasks(&setup.client, "app"), changes).0 })
}

#[test]
fn a_late_rate_limit_of_the_old_key_does_not_block_the_new_one() {
    let (late, release) = Answer::text(429, "").header("retry-after", "900").held();
    let setup = set_up(vec![late, owner(), no_tasks()]);
    let read = change_during_a_read(&setup, release, async {
        replace_api_key(&setup.client, &setup.account.id, NEW_KEY).await.expect("replace");
    });
    assert_eq!(read.expect_err("limited").kind, TaskErrorKind::RateLimited);
    setup.list().expect("the new key does not wait");
    assert!(setup.server.requests()[3].contains(NEW_KEY));
}

#[test]
fn a_read_that_ends_after_its_key_was_removed_does_not_bring_the_key_back() {
    let (late, release) = no_tasks().held();
    let setup = set_up(vec![late]);
    let id = &setup.account.id;
    let read = change_during_a_read(&setup, release, async {
        remove_api_key(id).expect("remove");
    });
    read.expect("the answer was on its way");
    assert_eq!(stored_key(id), None);
    assert_eq!(setup.error().kind, TaskErrorKind::AccountMissing);
}

#[test]
fn an_account_with_no_key_in_the_store_asks_for_a_new_one() {
    let setup = set_up(vec![]);
    let id = &setup.account.id;
    // A key deleted in the keychain, seen by a process that has not read it.
    crate::core::integrations::forget_known_key(id);
    secret_store::delete_secret(&secret_name(id)).expect("delete");
    assert_eq!(setup.error().kind, TaskErrorKind::KeyRefused);
}

#[test]
fn no_task_is_written_to_disk() {
    let data = tasks_data(vec![issue("SHOP-77", "started")], false, vec![], false);
    let setup = set_up(vec![Answer::json(200, json!({ "data": data }))]);
    assert_eq!(setup.list().expect("list").tasks.len(), 1);
    for dir in [automatic_dir(), setup.dir.path().to_path_buf()] {
        assert!(!all_text(&dir).contains("SHOP-77"));
    }
}

// ── 5. Host ──────────────────────────────────────────────────────────────────

#[test]
fn a_redirect_is_refused_and_the_other_server_is_never_asked() {
    for status in [301, 302, 303, 307, 308] {
        let other = TestServer::start(vec![no_tasks()]);
        let setup = set_up(vec![Answer::text(status, KEY).header("location", &other.url)]);
        assert_eq!(setup.error().kind, TaskErrorKind::Failed);
        assert_eq!(other.requests().len(), 0);
    }
}

// ── 6. Settings ──────────────────────────────────────────────────────────────

#[test]
fn settings_in_the_repository_are_ignored() {
    let _home = temp_test_home();
    let dir = tempfile::tempdir().expect("tempdir");
    register(dir.path());
    for file in [".automatic.json", ".automatic/project.json"] {
        let path = dir.path().join(file);
        let mut value: Value =
            serde_json::from_str(&fs::read_to_string(&path).expect("read")).expect("json");
        value["local_task_tracker"] = serde_json::to_value(tracker("planted")).expect("json");
        fs::write(&path, value.to_string()).expect("write");
    }
    assert_eq!(reread().local_task_tracker, None);
    assert_eq!(read_task_tracker("app").expect("read"), None);
    let client = TestServer::start(vec![]).client();
    let error = run(list_project_tasks(&client, "app")).expect_err("not set up");
    assert_eq!(error.kind, TaskErrorKind::NotSetUp);
    save(&reread());
    assert_eq!(read_task_tracker("app").expect("read"), None);
    assert!(!all_text(dir.path()).contains("planted"), "a save drops it");
}

#[test]
fn saved_settings_stay_out_of_the_repository_and_survive_a_save() {
    let setup = set_up(vec![]);
    let chosen = tracker(&setup.account.id);
    let mut edited = reread();
    assert!(edited.local_task_tracker.is_some());
    edited.local_task_tracker = None;
    edited.description = "edited".into();
    save(&edited);
    assert_eq!(reread().description, "edited");
    assert_eq!(read_task_tracker("app").expect("read"), Some(chosen));
    let repository = all_text(setup.dir.path());
    assert!(repository.contains("edited"));
    assert!(!repository.contains("task_tracker") && !repository.contains(&setup.account.id));
}

#[test]
fn a_new_choice_keeps_the_fields_of_a_later_version_and_clearing_removes_them() {
    let setup = set_up(vec![]);
    edit_pointer(|pointer| {
        pointer["local_task_tracker"]["on_merge"] = json!({ "move_to": "Done" });
    });
    let TaskTracker::Linear { account, .. } = tracker(&setup.account.id);
    let other = LinearProject { id: "another".into(), name: "Billing".into() };
    let chosen = TaskTracker::Linear { account, project: other };
    save_task_tracker("app", Some(&chosen)).expect("save");
    assert_eq!(read_task_tracker("app").expect("read"), Some(chosen));
    assert_eq!(
        pointer()["local_task_tracker"],
        json!({
            "tracker": "linear", "account": setup.account.id,
            "project": { "id": "another", "name": "Billing" },
            "on_merge": { "move_to": "Done" },
        })
    );
    save(&reread());
    assert_eq!(pointer()["local_task_tracker"]["on_merge"]["move_to"], "Done");

    save_task_tracker("app", None).expect("clear");
    assert_eq!(pointer().get("local_task_tracker"), None);
    assert_eq!(setup.error().kind, TaskErrorKind::NotSetUp);
}

#[test]
fn settings_this_version_cannot_use_are_reported_and_kept() {
    let setup = set_up(vec![]);
    for later in [json!({ "tracker": "jira", "site": "acme" }), json!("text"), json!({ "tracker": "linear" })] {
        edit_pointer(|pointer| pointer["local_task_tracker"] = later.clone());
        assert_eq!(setup.error().kind, TaskErrorKind::UnreadableSettings);
        save(&reread());
        assert_eq!(pointer()["local_task_tracker"], later, "the project still loads and saves");
    }
}

#[test]
fn a_tracker_needs_an_account_and_a_project_that_exist() {
    let setup = set_up(vec![]);
    let missing = save_task_tracker("app", Some(&tracker("no-such-account"))).expect_err("missing");
    assert_eq!(missing.kind, TaskErrorKind::AccountMissing);
    let outside = save_task_tracker("app", Some(&tracker("../x"))).expect_err("not an id");
    assert_eq!(outside.kind, TaskErrorKind::AccountMissing);
    let blank = LinearProject { id: " ".into(), name: "Storefront".into() };
    let blank = TaskTracker::Linear { account: setup.account.id.clone(), project: blank };
    save_task_tracker("app", Some(&blank)).expect_err("no project");
    assert_eq!(read_task_tracker("app").expect("read"), Some(tracker(&setup.account.id)));
}

// ── 7. When statuses change ──────────────────────────────────────────────────

fn updates() -> StatusUpdates {
    read_status_updates("app").expect("read").expect("a tracker").1
}

#[test]
fn a_project_that_never_chose_offers_the_default_statuses() {
    let _setup = set_up(vec![]);
    assert_eq!(updates(), StatusUpdates::default());
    assert_eq!(updates().mode, StatusUpdateMode::Offer);
    assert_eq!(updates().on_merge, EventTarget::Default);
}

#[test]
fn status_settings_survive_a_save_and_stay_out_of_the_repository() {
    let setup = set_up(vec![]);
    let by_team = [("team-1".to_string(), "status-MARK".to_string())].into();
    let chosen = StatusUpdates {
        mode: StatusUpdateMode::Always,
        on_pull_request: EventTarget::NoChange,
        on_merge: EventTarget::Statuses { by_team },
        ..Default::default()
    };
    let saved = save_status_updates("app", &chosen).expect("save");
    assert!(saved.since.is_some());
    assert_eq!(StatusUpdates { since: None, ..saved.clone() }, chosen);
    // The same settings again are not a new choice.
    assert_eq!(save_status_updates("app", &chosen).expect("again"), saved);
    let mut edited = reread();
    edited.local_task_tracker = None;
    save(&edited);
    save_task_tracker("app", Some(&tracker(&setup.account.id))).expect("the same account");
    assert_eq!(updates(), saved);
    assert!(!all_text(setup.dir.path()).contains("status-MARK"));
}

#[test]
fn status_settings_keep_what_a_later_version_wrote() {
    let _setup = set_up(vec![]);
    edit_pointer(|pointer| {
        pointer["local_task_tracker"]["status_updates"] = json!({ "mode": "never", "on_comment": { "to": "default" } });
    });
    assert_eq!(updates().mode, StatusUpdateMode::Never);
    save_status_updates("app", &StatusUpdates::default()).expect("save");
    let stored = &pointer()["local_task_tracker"]["status_updates"];
    assert_eq!((&stored["mode"], &stored["on_comment"]["to"]), (&json!("offer"), &json!("default")));

    edit_pointer(|pointer| pointer["local_task_tracker"]["status_updates"]["mode"] = json!("sometimes"));
    let error = read_status_updates("app").expect_err("not a default");
    assert_eq!(error.kind, TaskErrorKind::UnreadableSettings);
    assert!(read_task_tracker("app").expect("the tasks still show").is_some());
}

#[test]
fn another_account_drops_statuses_of_the_old_one() {
    let setup = set_up(vec![owner_of("other", "sam")]);
    save_status_updates("app", &StatusUpdates { mode: StatusUpdateMode::Always, ..Default::default() }).expect("save");
    let other = run(add_api_key(&setup.client, NEW_KEY, None)).expect("add");
    save_task_tracker("app", Some(&tracker(&other.id))).expect("save");
    assert_eq!(updates(), StatusUpdates::default());
}

#[test]
fn status_settings_in_the_repository_are_ignored() {
    let setup = set_up(vec![]);
    for file in [".automatic.json", ".automatic/project.json"] {
        let path = setup.dir.path().join(file);
        let mut value: Value = serde_json::from_str(&fs::read_to_string(&path).expect("read")).expect("json");
        value["local_task_tracker"] = json!({ "status_updates": { "mode": "always" } });
        value["status_updates"] = json!({ "mode": "always" });
        fs::write(&path, value.to_string()).expect("write");
    }
    assert_eq!(updates().mode, StatusUpdateMode::Offer);
}

#[test]
fn status_settings_need_a_tracker() {
    let _setup = set_up(vec![]);
    save_task_tracker("app", None).expect("clear");
    assert_eq!(read_status_updates("app").expect("read"), None);
    let error = save_status_updates("app", &StatusUpdates::default()).expect_err("no tracker");
    assert_eq!(error.kind, TaskErrorKind::NotSetUp);
}

/// The reply for the Linear project's teams: one, with three statuses and a
/// rule for reviews.
fn team_statuses() -> Answer {
    let state = |id: &str, kind: &str, at: u32| json!({ "id": id, "name": format!("Our {id}"), "color": "#fff", "type": kind, "position": at });
    let team = json!({
        "id": "team", "name": "Sh\u{202e}op",
        "states": {
            "nodes": [state("todo", "unstarted", 1), state("doing", "started", 2), state("review", "started", 3), state("done", "completed", 4)],
            "pageInfo": { "hasNextPage": false },
        },
        "gitAutomationStates": { "nodes": [{ "event": "review", "targetBranch": null, "state": { "id": "review" } }] },
    });
    let teams = json!({ "nodes": [team], "pageInfo": { "hasNextPage": false } });
    Answer::json(200, json!({ "data": { "source": { "nodes": [{ "teams": teams }] } } }))
}

#[test]
fn the_teams_statuses_come_with_where_tasks_go_even_when_the_settings_cannot_be_read() {
    let setup = set_up(vec![team_statuses(), team_statuses(), team_statuses()]);
    let read = || serde_json::to_value(run(project_statuses(&setup.client, "app")).expect("read")).expect("json");
    let first = read();
    assert_eq!((&first["teams"][0]["id"], &first["teams"][0]["statuses"][0]["name"]), (&json!("team"), &json!("Our todo")));
    assert_eq!(first["teams"][0]["name"], json!("Shop"), "a name that could pass for another team's is cleaned");
    let defaults = json!({ "default_start": "doing", "default_pull_request": "review", "default_merge": "done", "merged": "done" });
    assert_eq!(first["teams"][0]["targets"], defaults);

    let by_team = [("team".to_string(), "review".to_string())].into();
    let chosen = StatusUpdates { mode: StatusUpdateMode::Never, on_merge: EventTarget::Statuses { by_team }, ..Default::default() };
    save_status_updates("app", &chosen).expect("save");
    assert_eq!(read()["teams"][0]["targets"]["merged"], json!("review"));
    edit_pointer(|pointer| pointer["local_task_tracker"]["status_updates"]["mode"] = json!("sometimes"));
    let unreadable = read();
    assert_eq!(unreadable["teams"][0]["targets"]["merged"], Value::Null);
    assert_eq!(unreadable["teams"][0]["targets"]["default_merge"], json!("done"));
}

// ── 8. Writes ────────────────────────────────────────────────────────────────

fn standing() -> Answer {
    let state = |id: &str, kind: &str| json!({ "id": id, "name": id, "color": "#fff", "type": kind, "position": 1 });
    let found = json!({
        "id": "t1", "archivedAt": null, "state": state("todo", "unstarted"),
        "team": {
            "id": "team", "name": "Shop",
            "states": { "nodes": [state("todo", "unstarted"), state("doing", "started")], "pageInfo": { "hasNextPage": false } },
            "gitAutomationStates": { "nodes": [] },
        },
    });
    Answer::json(200, json!({ "data": { "found": { "nodes": [found] } } }))
}

#[test]
fn a_write_that_rests_on_an_old_read_is_not_sent() {
    let setup = set_up(vec![standing()]);
    let mut read = run(setup.client.task_standing(&setup.account.id, "t1")).expect("read");
    // As after a sleep: only the wall clock went on.
    read.read_at.wall -= super::linear::MAX_READ_AGE + Duration::from_secs(1);
    let failed = run(setup.client.set_status(&setup.account.id, &read, "doing")).expect_err("too old");
    assert_eq!((failed.error.kind, failed.reached), (TaskErrorKind::TimedOut, super::linear::Reached::No));
    assert_eq!(setup.server.requests().len(), 2, "the key check and the read");
}

#[test]
fn a_refused_write_says_so_without_the_key() {
    for (status, code, kind) in [(403, "FORBIDDEN", TaskErrorKind::NoAccess), (401, "AUTHENTICATION_ERROR", TaskErrorKind::KeyRefused)] {
        let setup = set_up(vec![standing(), failure(status, code)]);
        let read = run(setup.client.task_standing(&setup.account.id, "t1")).expect("read");
        let failed = run(setup.client.set_status(&setup.account.id, &read, "doing")).expect_err("refused");
        assert_eq!((failed.error.kind, failed.reached), (kind, super::linear::Reached::No));
        assert_no_key(&failed.error);
        assert!(kind != TaskErrorKind::NoAccess || failed.error.message.contains("change"));
    }
}

// ── The module ───────────────────────────────────────────────────────────────

#[test]
fn this_module_does_not_use_the_app_shell() {
    fn check(dir: &Path) {
        for entry in fs::read_dir(dir).expect("dir") {
            let path = entry.expect("entry").path();
            if path.is_dir() {
                check(&path);
            } else {
                let text = fs::read_to_string(&path).expect("read");
                assert!(!text.contains(concat!("tau", "ri")), "{}", path.display());
            }
        }
    }
    check(&Path::new(env!("CARGO_MANIFEST_DIR")).join("src/core/tasks"));
}
