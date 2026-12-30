//! Feature-Test: two requests renewing with one refresh token at the same moment, and a connection lost while signing in,
//! never leave two sets of tokens. These need real commits, so they run on the database for races.
// @aidlc-unit compat-foundation
// @aidlc-story US-CMP-api-refresh-token-rotation
// @aidlc-story US-CMP-api-token-lifetime
// @aidlc-adr ADR-compat-foundation-api-token-model

mod support;

use gp247_core::compat_foundation::application::api::config::TokenLife;
use gp247_core::compat_foundation::application::api::failure::ApiFailure;
use gp247_core::compat_foundation::application::api::sessions::{ApiAudience, ApiClient, ApiOwner, open, refresh};
use gp247_core::testing::ConcurrentDatabase;
use gp247_core::testing::lost_connection::lose_connection_on_insert;
use laravel::db;
use laravel::testing::prelude::*;

const LIFE: TokenLife = TokenLife {
    access: 3600,
    refresh: Some(86_400),
};

fn owner(id: &str) -> ApiOwner {
    ApiOwner {
        audience: ApiAudience::Admin,
        id: id.to_owned(),
        password_hash: "hash".to_owned(),
    }
}

/// Removes what a test left for `id`; returns how many sessions there were.
async fn clear(id: &str) -> u64 {
    for statement in [
        db::query!(
            "DELETE FROM gp247_api_access_token WHERE session_id IN (SELECT id FROM gp247_api_session WHERE tokenable_id = {id})"
        ),
        db::query!(
            "DELETE FROM gp247_api_refresh_token WHERE session_id IN (SELECT id FROM gp247_api_session WHERE tokenable_id = {id})"
        ),
    ] {
        statement.delete().await.expect("remove the tokens of the run");
    }
    db::query!("DELETE FROM gp247_api_session WHERE tokenable_id = {id}")
        .delete()
        .await
        .expect("remove the sessions of the run")
}

/// Ten requests with one token: one gets new tokens, the others are told that it is being used.
#[laravel::test(app = support::create_concurrent)]
async fn one_refresh_token_sent_ten_times_at_once_renews_once(app: Application) {
    let _turn = ConcurrentDatabase::ready(&app).await;
    let id = "AU-race-refresh";
    clear(id).await;
    let issued = open(&owner(id), &ApiClient::default(), LIFE).await.expect("open");
    let token = issued.refresh_token.expect("a refresh token");
    let renew = async || refresh(ApiAudience::Admin, &token, 3600, async |id: &str| Ok(Some(owner(id)))).await;
    let answers = tokio::join!(
        renew(),
        renew(),
        renew(),
        renew(),
        renew(),
        renew(),
        renew(),
        renew(),
        renew(),
        renew()
    );
    let answers = [
        answers.0, answers.1, answers.2, answers.3, answers.4, answers.5, answers.6, answers.7, answers.8, answers.9,
    ];
    let live = db::query!(
        "SELECT count(*) FROM gp247_api_access_token a JOIN gp247_api_session s ON s.id = a.session_id WHERE s.tokenable_id = {id}"
    )
    .scalar::<i64>()
    .await;
    clear(id).await;
    let (renewed, refused): (Vec<_>, Vec<_>) = answers
        .into_iter()
        .map(|a| a.expect("no failure"))
        .partition(Result::is_ok);
    assert_eq!((renewed.len(), refused.len()), (1, 9));
    for answer in refused {
        assert_eq!(answer.err(), Some(ApiFailure::REFRESH_IN_PROGRESS));
    }
    assert_eq!(live.expect("count"), Some(1));
}

/// A connection lost while the session is stored leaves nothing behind.
#[laravel::test(app = support::create_concurrent)]
async fn a_connection_lost_while_signing_in_leaves_no_session(app: Application) {
    let _turn = ConcurrentDatabase::ready(&app).await;
    let id = "AU-race-lost";
    clear(id).await;
    let lost = lose_connection_on_insert("gp247_api_access_token", async || {
        open(&owner(id), &ApiClient::default(), LIFE).await.map(|_| ())
    })
    .await;
    let left = clear(id).await;
    assert!(lost.answer.is_err(), "{lost:?}");
    assert_eq!((lost.attempts, left), (1, 0));
}
