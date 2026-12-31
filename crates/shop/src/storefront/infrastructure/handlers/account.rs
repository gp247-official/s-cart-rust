//! The customer's own pages: overview, orders, profile, password and address book (screens A01–A06). Every read and write
//! is about the signed-in customer; an address of anyone else is simply not there.
// @aidlc-unit storefront
// @aidlc-story US-LW-checkout-city-district
// @aidlc-story US-LW-password-change-revokes-api-sessions
// @aidlc-story US-storefront-jinja-rendering-contract
// @aidlc-adr ADR-storefront-customer-credentials

use std::collections::BTreeMap;

use gp247_core::admin_shell::application::translator::translator;
use gp247_core::kernel::StoreId;
use gp247_front::frontend_template_dev::domain::screen::ScreenId;
use gp247_front::storefront::application::context::{flash, page_locale};
use laravel::hash;
use laravel::http::Response;
use laravel::prelude::*;
use serde_json::{Map, Value, json};

use super::auth::{again, see};
use super::order::order_json;
use crate::shop_address::domain::field::Context;
use crate::shop_admin::application::context::WriteContext;
use crate::shop_admin::application::customer::{self, CustomerRecord, CustomerSave, field_set_for};
use crate::shop_admin::application::customer_address::{self, AddressRow, AddressSave};
use crate::shop_admin::application::order::queries::{StatusTable, statuses};
use crate::shop_admin::domain::customer_fields::{CustomerFieldSet, FieldState};
use crate::storefront::application::customer_auth::account::CustomerAccount;
use crate::storefront::application::customer_auth::sign_in::{guessed, may_guess};
use crate::storefront::application::customer_auth::{password_reset, session};
use crate::storefront::application::customer_orders::{ORDERS_PER_PAGE, orders_of, payability};
use crate::storefront::application::order_view::{address_line, order_view};
use crate::storefront::infrastructure::forms::{Posted, address_block, custom_field_views, profile_fields};
use crate::storefront::infrastructure::middleware::CurrentCustomer;
use crate::storefront::infrastructure::respond::{ScreenSpec, ShopPage, pager, prepare, private_screen};
use crate::storefront::infrastructure::routes;

/// The profile of the signed-in customer, whichever store of the site they visit.
async fn record_of(account: &CustomerAccount) -> laravel::Result<CustomerRecord> {
    customer::find(&account.id, &None)
        .await?
        .ok_or_else(|| laravel::abort(404))
}

/// Store whose rules the profile of `record` follows.
fn store_of(record: &CustomerRecord) -> StoreId {
    StoreId::parse(&record.store_id).unwrap_or_else(|_| StoreId::root())
}

/// `customer` of the account screens.
fn customer_view(account: &CustomerAccount, record: &CustomerRecord) -> Value {
    json!({
        "id": record.id,
        "name": account.name(),
        "first_name": record.first_name,
        "last_name": record.last_name,
        "email": record.email,
        "phone": record.phone,
        "company": record.company,
    })
}

/// Renders account screen `spec` with the variables `own`.
async fn screen(
    shop: ShopPage,
    spec: ScreenSpec<'_>,
    account: &CustomerAccount,
    record: &CustomerRecord,
    own: Vec<(&'static str, Value)>,
) -> laravel::Result<Response> {
    let mut variables = Map::from_iter([
        ("customer".to_string(), customer_view(account, record)),
        ("account_urls".to_string(), routes::account_urls()),
    ]);
    variables.extend(own.into_iter().map(|(name, value)| (name.to_string(), value)));
    private_screen(shop, spec, variables).await
}

/// The overview (A01).
///
/// # Errors
///
/// Database failures.
///
/// AI-DLC: unit storefront · story US-storefront-jinja-rendering-contract
pub async fn index(session: Session, customer: CurrentCustomer) -> laravel::Result<Response> {
    let account = customer.account()?;
    let record = record_of(&account).await?;
    let shop = prepare(ScreenId::AccountIndex, &session).await?;
    let spec = ScreenSpec {
        screen: ScreenId::AccountIndex,
        title: shop.t("customer.my_account").await,
        route: "customer.index",
        url: routes::account_route(),
        suffixed: false,
        trail: Vec::new(),
    };
    screen(shop, spec, &account, &record, Vec::new()).await
}

/// The profile form (A05).
///
/// # Errors
///
/// Database failures.
///
/// AI-DLC: unit storefront · story US-LW-checkout-city-district
pub async fn show_profile(session: Session, customer: CurrentCustomer) -> laravel::Result<Response> {
    let account = customer.account()?;
    let record = record_of(&account).await?;
    let shop = prepare(ScreenId::ChangeInformation, &session).await?;
    let texts = translator().await?;
    let store = store_of(&record);
    let form = shop.page.common.form.clone();
    let set = field_set_for(&store).await?.for_shopper(true);
    let text = |value: &Option<String>| value.clone().unwrap_or_default();
    let stored = BTreeMap::from([
        ("first_name", record.first_name.clone()),
        ("last_name", text(&record.last_name)),
        ("first_name_kana", text(&record.first_name_kana)),
        ("last_name_kana", text(&record.last_name_kana)),
        ("phone", text(&record.phone)),
        ("company", text(&record.company)),
        ("birthday", text(&record.birthday)),
        ("sex", record.sex.map(|code| code.to_string()).unwrap_or_default()),
    ]);
    let block = address_block(
        &store,
        &shop.page.locale,
        Context::CustomerEdit,
        &form,
        &record.address(),
        record.address_meta.as_deref(),
        "storefront-profile",
    )
    .await?;
    let custom = custom_field_views(Some(&record.id), &form, &texts).await?;
    let spec = ScreenSpec {
        screen: ScreenId::ChangeInformation,
        title: shop.t("customer.change_infomation").await,
        route: "customer.change_infomation",
        url: routes::profile_route(),
        suffixed: true,
        trail: Vec::new(),
    };
    let own = vec![
        ("fields", Value::Array(profile_fields(&set, &form, &stored, &texts))),
        ("countries", block["countries"].clone()),
        ("address_block", block),
        ("customFields", Value::Array(custom)),
    ];
    screen(shop, spec, &account, &record, own).await
}

/// Saves the profile. The address the customer signs in with, the group and the switch are not theirs to change.
///
/// # Errors
///
/// Database failures.
///
/// AI-DLC: unit storefront · story US-LW-checkout-city-district
pub async fn save_profile(session: Session, customer: CurrentCustomer, request: Request) -> laravel::Result<Response> {
    let account = customer.account()?;
    let posted = Posted::read(&request)?;
    let locale = page_locale(&session).await?;
    let record = record_of(&account).await?;
    let input = CustomerSave {
        profile: posted.profile(),
        address: posted.address(),
        custom_fields: posted.custom_fields(),
        password: None,
        password_confirmation: None,
        password_hash: None,
        locale,
    };
    let context = WriteContext::shopper(store_of(&record), Some(record.id.clone()));
    if let Err(problems) = customer::save(&context, Some(&record.id), &input).await? {
        let form = posted.refused(&problems).await?;
        return Ok(again(&session, &form, &routes::profile_url()));
    }
    flash(
        &session,
        "success",
        translator().await?.get("customer.update_success", &[]),
    );
    Ok(see(&routes::profile_url()))
}

/// The password form (A06).
///
/// # Errors
///
/// Database failures.
///
/// AI-DLC: unit storefront · story US-LW-password-change-revokes-api-sessions
pub async fn show_password(session: Session, customer: CurrentCustomer) -> laravel::Result<Response> {
    let account = customer.account()?;
    let record = record_of(&account).await?;
    let shop = prepare(ScreenId::ChangePassword, &session).await?;
    let spec = ScreenSpec {
        screen: ScreenId::ChangePassword,
        title: shop.t("customer.change_password").await,
        route: "customer.change_password",
        url: routes::password_route(),
        suffixed: true,
        trail: Vec::new(),
    };
    screen(shop, spec, &account, &record, Vec::new()).await
}

/// Changes the password of a customer who types the current one. This browser stays signed in; every other browser and
/// application is signed out.
///
/// # Errors
///
/// Database or session failures.
///
/// AI-DLC: unit storefront · story US-LW-password-change-revokes-api-sessions
pub async fn save_password(session: Session, customer: CurrentCustomer, request: Request) -> laravel::Result<Response> {
    let account = customer.account()?;
    let posted = Posted::read(&request)?;
    page_locale(&session).await?;
    let texts = translator().await?;
    let ip = request.ip().to_string();
    if let Err(seconds) = may_guess(&account.id, &ip).await? {
        let mut form = posted.typed().await?;
        form.refuse(
            "current_password",
            texts.get("customer.sign_in_throttled", &[("seconds", &seconds.to_string())]),
        );
        return Ok(again(&session, &form, &routes::password_url()));
    }
    let current = posted.password("current_password");
    let known = match &account.password {
        Some(stored) => hash::check(&current, stored).await,
        None => false,
    };
    if !known {
        let mut form = posted.typed().await?;
        let key = if current.as_str().is_empty() {
            "customer.password_old_required"
        } else {
            "customer.password_old_notcorrect"
        };
        form.refuse("current_password", texts.get(key, &[]));
        return Ok(again(&session, &form, &routes::password_url()));
    }
    let changed = password_reset::change(
        &account,
        &posted.password("password"),
        &posted.password("password_confirmation"),
        None,
    )
    .await?;
    match changed {
        Ok(account) => {
            guessed(&account.id, &ip).await?;
            session::open(&session, &account)?;
            flash(&session, "success", texts.get("customer.password_changed", &[]));
            Ok(see(&routes::password_url()))
        }
        Err(problems) => {
            let form = posted.refused(&problems).await?;
            Ok(again(&session, &form, &routes::password_url()))
        }
    }
}

/// An address as the list shows it.
fn address_view(row: &AddressRow, default: &str) -> Value {
    let address = row.address();
    json!({
        "id": row.id,
        "name": format!("{} {}", row.first_name, row.last_name.as_deref().unwrap_or_default()).trim(),
        "phone": row.phone,
        "text": address_line(|part| address.get(part).map(String::as_str)),
        "is_default": row.id == default,
        "edit_url": routes::address_url(&row.id),
    })
}

/// The address book (A04).
///
/// # Errors
///
/// Database failures.
///
/// AI-DLC: unit storefront · story US-LW-checkout-city-district
pub async fn addresses(session: Session, customer: CurrentCustomer) -> laravel::Result<Response> {
    let account = customer.account()?;
    let record = record_of(&account).await?;
    let shop = prepare(ScreenId::AddressList, &session).await?;
    let rows = customer_address::list(&record).await?;
    let views = rows.iter().map(|row| address_view(row, &record.address_id)).collect();
    let spec = ScreenSpec {
        screen: ScreenId::AddressList,
        title: shop.t("customer.address_list").await,
        route: "customer.address_list",
        url: routes::addresses_route(),
        suffixed: true,
        trail: Vec::new(),
    };
    let own = vec![
        ("addresses", Value::Array(views)),
        ("countries", json!([])),
        ("address_form", Value::Null),
    ];
    screen(shop, spec, &account, &record, own).await
}

/// The fields of the book besides the address block.
fn book_fields(set: CustomerFieldSet) -> CustomerFieldSet {
    let hidden = FieldState::default();
    CustomerFieldSet {
        email: hidden,
        company: hidden,
        birthday: hidden,
        sex: hidden,
        group: hidden,
        ..set
    }
}

/// The form adding an address, or changing `row`.
async fn address_form(
    session: Session,
    account: &CustomerAccount,
    record: &CustomerRecord,
    row: Option<AddressRow>,
) -> laravel::Result<Response> {
    let shop = prepare(ScreenId::AddressList, &session).await?;
    let texts = translator().await?;
    let store = store_of(record);
    let form = shop.page.common.form.clone();
    let set = book_fields(field_set_for(&store).await?);
    let text = |value: Option<&String>| value.cloned().unwrap_or_default();
    let stored = match &row {
        Some(row) => BTreeMap::from([
            ("first_name", row.first_name.clone()),
            ("last_name", text(row.last_name.as_ref())),
            ("first_name_kana", text(row.first_name_kana.as_ref())),
            ("last_name_kana", text(row.last_name_kana.as_ref())),
            ("phone", text(row.phone.as_ref())),
        ]),
        None => BTreeMap::from([
            ("first_name", record.first_name.clone()),
            ("last_name", text(record.last_name.as_ref())),
            ("first_name_kana", text(record.first_name_kana.as_ref())),
            ("last_name_kana", text(record.last_name_kana.as_ref())),
            ("phone", text(record.phone.as_ref())),
        ]),
    };
    let address = row.as_ref().map(AddressRow::address).unwrap_or_default();
    let block = address_block(
        &store,
        &shop.page.locale,
        Context::AddressBook,
        &form,
        &address,
        row.as_ref().and_then(|row| row.address_meta.as_deref()),
        "storefront-address",
    )
    .await?;
    let (title, action) = match &row {
        Some(row) => (shop.t("customer.address_detail").await, routes::address_url(&row.id)),
        None => (shop.t("customer.address_add").await, routes::new_address_post_url()),
    };
    let list_title = shop.t("customer.address_list").await;
    let list_url = routes::addresses_url();
    let spec = ScreenSpec {
        screen: ScreenId::AddressList,
        title,
        route: "customer.update_address",
        url: row
            .as_ref()
            .map_or_else(routes::new_address_route, |row| routes::address_route(&row.id)),
        suffixed: row.is_none(),
        trail: vec![(list_title.as_str(), list_url.as_str())],
    };
    let is_default = row.as_ref().is_some_and(|row| row.id == record.address_id);
    let own = vec![
        ("addresses", json!([])),
        (
            "address_form",
            json!({ "action": action, "is_default": is_default, "is_new": row.is_none() }),
        ),
        ("fields", Value::Array(profile_fields(&set, &form, &stored, &texts))),
        ("countries", block["countries"].clone()),
        ("address_block", block),
    ];
    screen(shop, spec, account, record, own).await
}

/// The form adding an address.
///
/// # Errors
///
/// Database failures.
///
/// AI-DLC: unit storefront · story US-LW-checkout-city-district
pub async fn new_address(session: Session, customer: CurrentCustomer) -> laravel::Result<Response> {
    let account = customer.account()?;
    let record = record_of(&account).await?;
    address_form(session, &account, &record, None).await
}

/// The form changing address `id`.
///
/// # Errors
///
/// `404` for an address of anyone else; database failures.
///
/// AI-DLC: unit storefront · story US-LW-checkout-city-district
pub async fn edit_address(
    session: Session,
    customer: CurrentCustomer,
    Params(id): Params<String>,
) -> laravel::Result<Response> {
    let account = customer.account()?;
    let record = record_of(&account).await?;
    let row = customer_address::find(&record, &id)
        .await?
        .ok_or_else(|| laravel::abort(404))?;
    address_form(session, &account, &record, Some(row)).await
}

/// Saves the posted address as a new one, or over address `id`.
async fn store_address(
    session: Session,
    account: &CustomerAccount,
    request: &Request,
    id: Option<&str>,
) -> laravel::Result<Response> {
    let posted = Posted::read(request)?;
    let locale = page_locale(&session).await?;
    let record = record_of(account).await?;
    if let Some(id) = id
        && customer_address::find(&record, id).await?.is_none()
    {
        return Err(laravel::abort(404));
    }
    let input = AddressSave {
        first_name: posted.text("first_name"),
        last_name: posted.text("last_name"),
        kana: Some((posted.text("first_name_kana"), posted.text("last_name_kana"))),
        phone: posted.text("phone"),
        by_shopper: true,
        address: posted.address(),
        locale,
    };
    match customer_address::save(&record, id, &input).await? {
        Ok(saved) => {
            if posted.ticked("is_default") {
                // WHY ignored: the only refusal is an address deleted meanwhile, which then is no default either.
                let _ = customer_address::set_default(&record, &saved).await?;
            }
            flash(
                &session,
                "success",
                translator().await?.get("customer.update_success", &[]),
            );
            Ok(see(&routes::addresses_url()))
        }
        Err(problems) => {
            let form = posted.refused(&problems).await?;
            let target = id.map_or_else(routes::new_address_url, routes::address_url);
            Ok(again(&session, &form, &target))
        }
    }
}

/// Adds an address.
///
/// # Errors
///
/// Database failures.
///
/// AI-DLC: unit storefront · story US-LW-checkout-city-district
pub async fn add_address(session: Session, customer: CurrentCustomer, request: Request) -> laravel::Result<Response> {
    let account = customer.account()?;
    store_address(session, &account, &request, None).await
}

/// Changes address `id`.
///
/// # Errors
///
/// `404` for an address of anyone else; database failures.
///
/// AI-DLC: unit storefront · story US-LW-checkout-city-district
pub async fn update_address(
    session: Session,
    customer: CurrentCustomer,
    Params(id): Params<String>,
    request: Request,
) -> laravel::Result<Response> {
    let account = customer.account()?;
    store_address(session, &account, &request, Some(&id)).await
}

/// Deletes an address: the default moves to another one, and the last address stays.
///
/// # Errors
///
/// `404` for an address of anyone else; database failures.
///
/// AI-DLC: unit storefront · story US-LW-checkout-city-district
pub async fn delete_address(
    session: Session,
    customer: CurrentCustomer,
    request: Request,
) -> laravel::Result<Response> {
    let account = customer.account()?;
    let posted = Posted::read(&request)?;
    page_locale(&session).await?;
    let texts = translator().await?;
    let record = record_of(&account).await?;
    let id = posted.text("id");
    if customer_address::find(&record, &id).await?.is_none() {
        return Err(laravel::abort(404));
    }
    match customer_address::delete(&record, &id).await? {
        Ok(()) => flash(&session, "success", texts.get("customer.delete_address_success", &[])),
        Err(_) => flash(&session, "error", texts.get("customer.address_last", &[])),
    }
    Ok(see(&routes::addresses_url()))
}

/// Query of the order history.
#[laravel::query]
pub struct OrdersQuery {
    /// Page of the list.
    page: Option<u64>,
}

/// Statuses of `table` as templates list them.
async fn status_list(table: StatusTable) -> laravel::Result<Value> {
    let list = statuses(table).await?;
    Ok(Value::Array(
        list.into_iter()
            .map(|(id, name)| json!({ "id": id, "name": name }))
            .collect(),
    ))
}

/// The orders of the customer (A02), newest first.
///
/// # Errors
///
/// Database failures.
///
/// AI-DLC: unit storefront · story US-LW-006
pub async fn orders(
    session: Session,
    customer: CurrentCustomer,
    Query(query): Query<OrdersQuery>,
) -> laravel::Result<Response> {
    let account = customer.account()?;
    let record = record_of(&account).await?;
    let shop = prepare(ScreenId::OrderList, &session).await?;
    let found = orders_of(&account.id, query.page.unwrap_or(1)).await?;
    let address = |page: u64| match page {
        0 | 1 => routes::orders_url(),
        page => format!("{}?page={page}", routes::orders_url()),
    };
    let (current, last) = (found.current, found.last);
    let items = found
        .rows
        .iter()
        .map(|row| {
            let mut view = serde_json::to_value(row)?;
            if let Value::Object(fields) = &mut view {
                fields.insert("url".into(), json!(routes::order_url(&row.id)));
            }
            Ok(view)
        })
        .collect::<laravel::Result<Vec<Value>>>()?;
    let previous = (current > 1).then(|| address(current - 1));
    let next = (current < last).then(|| address(current + 1));
    let own = vec![
        (
            "orders",
            json!({
                "items": items,
                "total": found.total,
                "per_page": ORDERS_PER_PAGE,
                "current_page": current,
                "last_page": last,
                "prev_url": previous,
                "next_url": next,
            }),
        ),
        (
            "pagination",
            json!({
                "current": current,
                "last": last,
                "pages": pager(current, last)
                    .into_iter()
                    .map(|page| json!({ "number": page, "url": address(page) }))
                    .collect::<Vec<_>>(),
                "previous_url": previous,
                "next_url": next,
            }),
        ),
        ("statusOrder", status_list(StatusTable::Order).await?),
    ];
    let spec = ScreenSpec {
        screen: ScreenId::OrderList,
        title: shop.t("customer.order_history").await,
        route: "customer.order_list",
        url: routes::orders_route(),
        suffixed: true,
        trail: Vec::new(),
    };
    screen(shop, spec, &account, &record, own).await
}

/// One order of the customer (A03).
///
/// # Errors
///
/// `404` for an order of anyone else; database failures.
///
/// AI-DLC: unit storefront · story US-LW-006
pub async fn order_detail(
    session: Session,
    customer: CurrentCustomer,
    Params(id): Params<String>,
) -> laravel::Result<Response> {
    let account = customer.account()?;
    let record = record_of(&account).await?;
    let shop = prepare(ScreenId::OrderDetail, &session).await?;
    let order = order_view(&id, &translator().await?)
        .await?
        .filter(|order| order.customer_id == account.id)
        .ok_or_else(|| laravel::abort(404))?;
    let pay = payability(&order).await?;
    let (title, list, list_url) = (
        format!("#{}", order.id),
        shop.t("customer.order_history").await,
        routes::orders_url(),
    );
    let own = vec![
        ("order", order_json(&order, pay)?),
        ("statusOrder", status_list(StatusTable::Order).await?),
        ("statusShipping", status_list(StatusTable::Shipping).await?),
        ("countries", json!([])),
        ("attributesGroup", json!({})),
    ];
    let spec = ScreenSpec {
        screen: ScreenId::OrderDetail,
        title,
        route: "customer.order_detail",
        url: routes::order_route(&order.id),
        suffixed: false,
        trail: vec![(list.as_str(), list_url.as_str())],
    };
    screen(shop, spec, &account, &record, own).await
}
