//! Feature-Test: an application renewing its tokens while the customer sets a new password in it, and two people changing one
//! password at once. These need real commits, so they run on the database for races.
// @aidlc-unit compat-foundation
// @aidlc-story US-CMP-api-customer-profile
// @aidlc-story US-CMP-api-refresh-token-rotation
// @aidlc-adr ADR-compat-foundation-api-token-model

mod support;

use gp247_core::compat_foundation::application::api::config::TokenLife;
use gp247_core::compat_foundation::application::api::sessions::{self, ApiAudience, ApiClient, ApiOwner};
use gp247_core::testing::ConcurrentDatabase;
use gp247_shop::storefront::application::customer_auth::account::{CustomerAccount, find_account};
use gp247_shop::storefront::application::customer_auth::password_reset::change;
use laravel::db;
use laravel::hash::{self, Password};
use laravel::testing::prelude::*;

const ID: &str = "CUS-api-race";
const LIFE: TokenLife = TokenLife {
    access: 3600,
    refresh: Some(86_400),
};
/// Times the race is run: who comes first differs.
const ROUNDS: usize = 6;

/// The shop on the database for tests that need real commits.
fn create() -> Application {
    gp247_core::testing::guarded_concurrent_application(support::storefront::builder(), env!("CARGO_MANIFEST_DIR"))
        .create()
}

/// Removes what a run left.
async fn clear() {
    for statement in [
        db::query!(
            "DELETE FROM gp247_api_access_token WHERE session_id IN (SELECT id FROM gp247_api_session WHERE tokenable_id = {ID})"
        ),
        db::query!(
            "DELETE FROM gp247_api_refresh_token WHERE session_id IN (SELECT id FROM gp247_api_session WHERE tokenable_id = {ID})"
        ),
        db::query!("DELETE FROM gp247_api_session WHERE tokenable_id = {ID}"),
        db::query!("DELETE FROM gp247_shop_customer WHERE id = {ID}"),
    ] {
        statement.delete().await.expect("remove what the run left");
    }
}

/// The customer of the race with password `password`.
async fn customer(password: &str) -> CustomerAccount {
    clear().await;
    let hash = hash::make(password).await.expect("hash").into_string();
    db::query!("INSERT INTO gp247_shop_customer (id, first_name, email, password, address_id, status, store_id) VALUES ({ID}, 'Ana', 'api-race@example.com', {hash}, '', 1, '1')").insert().await.expect("customer");
    account().await
}

/// The customer as stored now.
async fn account() -> CustomerAccount {
    find_account(ID).await.expect("account").expect("account")
}

/// Whether `token` opens the API for the customer as stored now.
async fn opens(token: &str) -> bool {
    let owner = ApiOwner::from(&account().await);
    let found = sessions::find(ApiAudience::Customer, token).await.expect("session");
    found.is_some_and(|session| session.accepts(&owner).expect("mark"))
}

/// Whoever comes first, the session that set the password goes on: with its old tokens, or with those it was just given.
#[laravel::test(app = create)]
async fn the_kept_session_survives_renewing_at_the_same_moment(app: Application) {
    let _turn = ConcurrentDatabase::ready(&app).await;
    let mut lost = Vec::new();
    for round in 0..ROUNDS {
        let before = customer("Correct-horse-9").await;
        let issued = sessions::open(&ApiOwner::from(&before), &ApiClient::default(), LIFE)
            .await
            .expect("open");
        let refresh = issued.refresh_token.clone().expect("a refresh token");
        let new = Password::from("Another-horse-77");
        let load = async |id: &str| Ok(find_account(id).await?.map(|account| ApiOwner::from(&account)));
        let (changed, renewed) = tokio::join!(
            change(&before, &new, &new, Some(&issued.session_id)),
            sessions::refresh(ApiAudience::Customer, &refresh, 3600, load),
        );
        let token = match renewed.expect("answered") {
            Ok(tokens) => tokens.access_token,
            Err(_) => issued.access_token,
        };
        if changed.expect("answered").is_err() || !opens(&token).await {
            lost.push(round);
        }
    }
    clear().await;
    assert!(lost.is_empty(), "rounds that signed the customer out: {lost:?}");
}

/// Of two people who both know the old password, one sets the new one; the other is refused.
#[laravel::test(app = create)]
async fn one_of_two_new_passwords_wins(app: Application) {
    let _turn = ConcurrentDatabase::ready(&app).await;
    let before = customer("Correct-horse-9").await;
    let (one, other) = (Password::from("Another-horse-77"), Password::from("Stolen-horse-88"));
    let (first, second) = tokio::join!(change(&before, &one, &one, None), change(&before, &other, &other, None));
    let (first, second) = (first.expect("answered"), second.expect("answered"));
    let stored = account().await.password.expect("a password");
    let winner = if first.is_ok() { &one } else { &other };
    let holds = hash::check(winner, &stored).await;
    clear().await;
    assert!(first.is_ok() != second.is_ok() && holds);
}
