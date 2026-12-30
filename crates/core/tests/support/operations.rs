//! Operation log and failed sign-ins: reading the rows a request left.
// @aidlc-unit admin-shell
// @aidlc-story US-admin-shell-livewire-operation-log
// @aidlc-story US-admin-shell-login-failure-log

use gp247_core::admin_shell::AdminUser;
use gp247_core::testing::assert_test_database;
use laravel::db;
use serde_json::Value;

use super::{grant_role, staff};

/// Path of the operation log.
pub const LOG: &str = "/gp247_admin/log";
/// Path of the failed sign-ins.
pub const LOGIN_FAILURES: &str = "/gp247_admin/login_failures";

/// A row of the operation log.
#[derive(Debug, Clone, db::FromRow)]
pub struct Row {
    pub id: i64,
    pub user_id: String,
    pub method: String,
    pub path: String,
    pub ip: String,
    pub user_agent: Option<String>,
    pub input: String,
}

impl Row {
    /// The content, parsed.
    pub fn content(&self) -> Value {
        serde_json::from_str(&self.input).expect("JSON content")
    }

    /// How the write ended.
    pub fn result(&self) -> String {
        self.content()["result"].as_str().unwrap_or_default().to_string()
    }
}

/// Every row, oldest first.
pub async fn rows() -> Vec<Row> {
    db::query!("SELECT id, user_id, method, path, ip, user_agent, input FROM gp247_admin_log ORDER BY id")
        .select_as::<Row>()
        .await
        .expect("read the operation log")
}

/// The only row there is.
pub async fn only_row() -> Row {
    let rows = rows().await;
    assert_eq!(rows.len(), 1, "{rows:#?}");
    rows[0].clone()
}

/// An administrator named `username` holding the administrator role.
pub async fn administrator(username: &str) -> AdminUser {
    assert_test_database().await;
    let admin = staff(username).await;
    grant_role(&admin, "administrator").await;
    admin
}

/// Inserts a row of the operation log written `days` days ago; its id.
pub async fn old_row(user: &str, path: &str, days: i32) -> i64 {
    db::query!(
        r#"INSERT INTO gp247_admin_log (user_id, path, method, ip, input, created_at)
           VALUES ({user}, {path}, 'POST', '10.0.0.1', '{{"result":"done","data":{{"title":"Lamp"}}}}',
                   (now() AT TIME ZONE 'UTC') - make_interval(days => {days})) RETURNING id"#
    )
    .scalar::<i64>()
    .await
    .expect("insert a row")
    .expect("id")
}

/// A failed sign-in: group, name typed, account, reason and browser.
#[derive(Debug, Clone, db::FromRow)]
pub struct Failure {
    pub audience: String,
    pub channel: String,
    pub identity: Option<String>,
    pub account_id: Option<String>,
    pub reason: String,
    pub ip: Option<String>,
    pub user_agent: Option<String>,
}

/// Every failed sign-in, oldest first.
pub async fn failures() -> Vec<Failure> {
    db::query!(
        "SELECT audience, channel, identity, account_id, reason, ip, user_agent
         FROM gp247_admin_login_failure ORDER BY id"
    )
    .select_as::<Failure>()
    .await
    .expect("read the failed sign-ins")
}

/// Moves `table` away inside the test's transaction, so writing to it fails.
pub async fn break_table(table: &'static str) {
    let statement = match table {
        "gp247_admin_log" => db::query!("ALTER TABLE gp247_admin_log RENAME TO gp247_admin_log_gone"),
        "gp247_admin_login_failure" => {
            db::query!("ALTER TABLE gp247_admin_login_failure RENAME TO gp247_admin_login_failure_gone")
        }
        other => panic!("unknown table {other}"),
    };
    statement.update().await.expect("rename the table");
}
