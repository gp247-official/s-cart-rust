//! Feature-Test: what a write leaves behind when it is refused, when it breaks, and when it is asked for again.
// @aidlc-unit api-sync
// @aidlc-story US-api-sync-write-idempotency

mod support;

use gp247_core::api_sync::application::idempotency::{Answer, Granted, Wish, Work, once};
use laravel::db;
use laravel::testing::prelude::*;
use serde_json::{Map, json};
use support::create;

/// What an application asks for with the one key of these tests.
fn wish(path: &str) -> Wish {
    Wish::new("admin:AU-1", "key-00001", "POST", path, &Map::new())
}

/// Writes a setting, and then ends with `status` when that is no success.
fn work<'w>(name: &'static str, status: u16) -> Work<'w> {
    Box::pin(async move {
        db::query!(
            r#"INSERT INTO gp247_admin_config ("group", code, key, value, security, store_id, sort, detail)
               VALUES ('test', 'test', {name}, '1', 0, '0', 0, '')"#
        )
        .insert()
        .await?;
        if status == 200 {
            Ok(json!(name))
        } else {
            Err(laravel::abort(status))
        }
    })
}

/// The settings that were written.
async fn written() -> Vec<String> {
    db::query!("SELECT key FROM gp247_admin_config WHERE code = 'test' ORDER BY key")
        .select_as::<(String,)>()
        .await
        .expect("read")
        .into_iter()
        .map(|(key,)| key)
        .collect()
}

/// A write that breaks leaves nothing, not even its key: it may be sent again. A refusal undoes what was written and is the answer.
#[laravel::test(app = create)]
async fn a_key_is_used_up_by_an_answer_and_by_nothing_else(_app: Application) {
    let ask = wish("/a");
    assert!(once(Some(&ask), || work("broken", 500)).await.is_err());
    assert!(written().await.is_empty());
    let done = Answer {
        status: 200,
        body: json!({ "data": "one" }),
    };
    assert_eq!(
        once(Some(&ask), || work("one", 200)).await.expect("done"),
        Granted::Now(done.clone())
    );
    assert_eq!(
        once(Some(&ask), || work("two", 200)).await.expect("told"),
        Granted::Before(done)
    );
    assert_eq!(
        once(Some(&wish("/b")), || work("two", 200)).await.expect("told"),
        Granted::Reused
    );
    assert_eq!(written().await, ["one"]);

    let other = Wish::new("admin:AU-2", "key-00001", "POST", "/a", &Map::new());
    for turn in 0..2 {
        match once(Some(&other), || work("refused", 409)).await.expect("an answer") {
            Granted::Now(answer) if turn == 0 => assert_eq!(answer.status, 409),
            Granted::Before(answer) if turn == 1 => assert_eq!(answer.status, 409),
            other => panic!("{other:?}"),
        }
    }
    assert_eq!(written().await, ["one"]);
}
