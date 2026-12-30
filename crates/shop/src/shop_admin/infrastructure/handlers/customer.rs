//! Customer screens (`shop::customer/Customers`, `shop::customer/CustomerForm`; paths `customer…` as in S-Cart
//! PHP): the list within the administrator's stores, a form page with the profile, the address block and the
//! custom fields, and — once the customer exists — the address book. A password is posted, never sent back.
// @aidlc-unit shop-admin
// @aidlc-story US-SADM-004
// @aidlc-story US-SADM-address-city-district
// @aidlc-story US-SADM-store-content-assignment
// @aidlc-adr ADR-shop-admin-customer-write-service
// @aidlc-adr ADR-shop-admin-catalog-screen-composition

use std::collections::BTreeMap;

use gp247_core::admin_shell::application::custom_fields;
use gp247_core::admin_shell::application::store_scoped::AdminStore;
use gp247_core::admin_shell::application::translator::translator;
use gp247_core::admin_shell::infrastructure::handlers::auth::STATUS_FLASH;
use gp247_core::admin_shell::infrastructure::models::AdminUser;
use gp247_core::compat_foundation::infrastructure::translations::current_locale;
use gp247_core::kernel::StoreId;
use gp247_core::rbac::infrastructure::handlers::common::{StateView, columns, search_texts};
use laravel::auth::Authenticated;
use laravel::hash::Password;
use laravel::inertia::{self, Page, props};
use laravel::prelude::*;
use laravel::validation::invalid;
use serde::Serialize;

use super::common::{
    CatalogDeletion, CatalogListQuery, create_context, field_errors, list_url, owner_context, posted_list,
    rule_message, store_choices, store_filter, submitted_custom_fields,
};
use crate::shop_address::application::context::AddressContext;
use crate::shop_address::application::service::field_set;
use crate::shop_address::domain::field::Context;
use crate::shop_address::domain::resolution::AddressMeta;
use crate::shop_address::infrastructure::block::{block_texts, endpoint_base, shop_countries};
use crate::shop_admin::application::customer::{self, CustomerRecord, CustomerSave, LIST, TABLE};
use crate::shop_admin::application::customer_address::{self, AddressSave};
use crate::shop_admin::domain::customer_fields::{CustomerInput, EMAIL_MAX, NAME_MAX};

/// A customer as the form posts it.
#[laravel::input]
#[validate(authenticated)]
pub struct CustomerForm {
    #[serde(default)]
    #[validate(max_length(500))]
    first_name: Option<String>,
    #[serde(default)]
    #[validate(max_length(500))]
    last_name: Option<String>,
    #[serde(default)]
    #[validate(max_length(500))]
    first_name_kana: Option<String>,
    #[serde(default)]
    #[validate(max_length(500))]
    last_name_kana: Option<String>,
    #[serde(default)]
    #[validate(max_length(500))]
    email: Option<String>,
    #[serde(default)]
    #[validate(max_length(50))]
    phone: Option<String>,
    #[serde(default)]
    #[validate(max_length(500))]
    company: Option<String>,
    #[serde(default)]
    #[validate(max_length(20))]
    birthday: Option<String>,
    #[serde(default)]
    #[validate(max_length(10))]
    sex: Option<String>,
    #[serde(default)]
    #[validate(max_length(10))]
    group: Option<String>,
    #[serde(default)]
    #[validate(max_length(10))]
    status: Option<String>,
    #[serde(default)]
    password: Option<Password>,
    #[serde(default)]
    password_confirmation: Option<Password>,
    #[serde(default)]
    #[validate(max_items(40), each(max_length(500)))]
    address: BTreeMap<String, Option<String>>,
    #[serde(default)]
    #[validate(max_items(100), each(max_length(70000)))]
    custom_fields: BTreeMap<String, Option<String>>,
    // WHY: checkbox fields post the ticked values as a list; the form engine has no "text or list" field type.
    #[serde(default)]
    #[validate(max_items(100))]
    custom_field_lists: BTreeMap<String, Vec<String>>,
    #[serde(default)]
    #[validate(max_length(36))]
    store_id: Option<String>,
}

/// Posted values with blanks as empty strings.
fn filled(values: BTreeMap<String, Option<String>>) -> BTreeMap<String, String> {
    values
        .into_iter()
        .map(|(key, value)| (key, value.unwrap_or_default()))
        .collect()
}

impl CustomerForm {
    /// The service input; the address checks word their messages in the administrator's language.
    fn into_save(self) -> CustomerSave {
        let text = |value: Option<String>| value.unwrap_or_default();
        CustomerSave {
            profile: CustomerInput {
                first_name: text(self.first_name),
                last_name: text(self.last_name),
                first_name_kana: text(self.first_name_kana),
                last_name_kana: text(self.last_name_kana),
                email: text(self.email),
                phone: text(self.phone),
                company: text(self.company),
                birthday: text(self.birthday),
                sex: text(self.sex),
                group: text(self.group),
                status: text(self.status),
            },
            address: filled(self.address),
            custom_fields: submitted_custom_fields(self.custom_fields, self.custom_field_lists),
            password: self.password,
            password_confirmation: self.password_confirmation,
            password_hash: None,
            locale: current_locale(),
        }
    }
}

/// An address of the book as its form posts it.
#[laravel::input]
#[validate(authenticated)]
pub struct AddressForm {
    #[serde(default)]
    #[validate(max_length(500))]
    first_name: Option<String>,
    #[serde(default)]
    #[validate(max_length(500))]
    last_name: Option<String>,
    #[serde(default)]
    #[validate(max_length(50))]
    phone: Option<String>,
    #[serde(default)]
    #[validate(max_items(40), each(max_length(500)))]
    address: BTreeMap<String, Option<String>>,
}

/// The store a new customer is being typed for, when the administrator picks one among several.
#[laravel::query]
pub struct CustomerCreateQuery {
    store: Option<String>,
}

/// Which address of the book the form page opens.
#[laravel::query]
pub struct CustomerFormQuery {
    address: Option<String>,
}

/// The address block of a form: the fields the store shows, the stored values with their provider codes, and what
/// the block needs to fetch lists.
async fn address_block(
    store: &StoreId,
    form: Context,
    values: BTreeMap<String, String>,
    meta: Option<&str>,
) -> laravel::Result<serde_json::Value> {
    let context = AddressContext::load(store, current_locale()).await?;
    let country = values.get("country").map(String::as_str).filter(|c| !c.is_empty());
    let set = field_set(&context, country, form).await?;
    let mut current = values;
    if let Some(meta) = meta.and_then(AddressMeta::from_json).filter(|meta| {
        set.provider.as_deref() == Some(meta.provider.as_str()) && set.country.as_deref() == Some(meta.country.as_str())
    }) {
        for field in set.mapped() {
            if let Some(code) = field
                .component
                .as_deref()
                .and_then(|component| meta.components.get(component))
                .map(|matched| matched.code.clone())
            {
                current.insert(format!("{}_code", field.name), code);
            }
        }
    }
    let countries = if set.field("country").is_some_and(|field| field.show) {
        shop_countries().await?
    } else {
        Vec::new()
    };
    Ok(serde_json::json!({
        "schema": set.public(),
        "values": current,
        "endpoint": endpoint_base(),
        "locale": context.locale().as_str(),
        "texts": block_texts(&context),
        "countries": countries,
    }))
}

/// What deleting the customer would remove.
#[derive(Debug, Serialize)]
struct DeletionView {
    orders: u64,
    addresses: u64,
    subscriptions: u64,
}

/// The list.
///
/// # Errors
///
/// Database or translation failures.
///
/// AI-DLC: unit shop-admin · story US-SADM-004
pub async fn index(Query(params): Query<CatalogListQuery>, scope: AdminStore) -> laravel::Result<Page> {
    let query = params.resolve(&LIST);
    let filter = store_filter(&scope);
    let labels = translator().await?;
    let rows = customer::list(&query, &filter).await?.with_query_string();
    let (search_hint, no_result) = search_texts(&LIST, &query, &labels);
    Ok(inertia::render(
        "shop::customer/Customers",
        props! {
            "rows" => rows,
            "list" => StateView::from(&query),
            "columns" => columns(&LIST, &labels),
            "searchHint" => search_hint,
            "noResult" => no_result,
            "fieldSet" => customer::field_set_for(scope.store()).await?,
            "showStore" => scope.picker_visible(),
        },
    ))
}

/// The form page of `record` (`None` = a new customer of `store`).
async fn form_page(
    scope: &AdminStore,
    store: &StoreId,
    record: Option<&CustomerRecord>,
    open_address: Option<&str>,
) -> laravel::Result<Page> {
    let labels = translator().await?;
    let block = address_block(
        store,
        Context::AdminCustomer,
        record.map(CustomerRecord::address).unwrap_or_default(),
        record.and_then(|record| record.address_meta.as_deref()),
    )
    .await?;
    let fields = custom_fields::form(TABLE, record.map(|record| record.id.as_str()), &labels).await?;
    let (addresses, editing_address, book_block, deletion) = match record {
        Some(record) => {
            let addresses = customer_address::list(record).await?;
            let editing = match open_address {
                Some(id) => customer_address::find(record, id).await?,
                None => None,
            };
            let book_block = address_block(
                store,
                Context::AddressBook,
                editing.as_ref().map(|row| row.address()).unwrap_or_default(),
                editing.as_ref().and_then(|row| row.address_meta.as_deref()),
            )
            .await?;
            let (orders, address_count, subscriptions) = customer::deletion_summary(record).await?;
            let deletion = DeletionView {
                orders,
                addresses: address_count,
                subscriptions,
            };
            (addresses, editing, Some(book_block), Some(deletion))
        }
        None => (Vec::new(), None, None, None),
    };
    Ok(inertia::render(
        "shop::customer/CustomerForm",
        props! {
            "record" => record,
            "fieldSet" => customer::field_set_for(store).await?,
            "addressBlock" => block,
            "customFields" => fields,
            "stores" => if record.is_none() { store_choices(scope).await? } else { None },
            "addresses" => addresses,
            "editingAddress" => editing_address,
            "addressBookBlock" => book_block,
            "deletion" => deletion,
            "limits" => props! { "name" => NAME_MAX, "email" => EMAIL_MAX },
        },
    ))
}

/// The form of a new customer.
///
/// # Errors
///
/// Database, container or translation failures.
///
/// AI-DLC: unit shop-admin · story US-SADM-004
pub async fn create(scope: AdminStore, Query(query): Query<CustomerCreateQuery>) -> laravel::Result<Page> {
    // WHY: the fields a customer needs are a setting of the store that will own it; the form reloads with the
    // store picked so it shows the fields the save will check. No valid pick yet: the administrator's own store.
    let store = scope
        .creation_store(query.store.as_deref())
        .unwrap_or_else(|_| scope.store().clone());
    form_page(&scope, &store, None, None).await
}

/// The form of customer `id`, with the address book.
///
/// # Errors
///
/// `404` for a customer outside the administrator's stores; database, container or translation failures.
///
/// AI-DLC: unit shop-admin · story US-SADM-004
pub async fn edit(
    Params(id): Params<String>,
    Query(query): Query<CustomerFormQuery>,
    scope: AdminStore,
) -> laravel::Result<Page> {
    let Some(record) = customer::find(&id, &store_filter(&scope)).await? else {
        return Err(laravel::abort(404));
    };
    let store = StoreId::parse(&record.store_id)?;
    let open = query.address.as_deref().map(str::trim).filter(|id| !id.is_empty());
    form_page(&scope, &store, Some(&record), open).await
}

/// Adds a customer and opens their form.
///
/// # Errors
///
/// Field errors; database or container failures.
///
/// AI-DLC: unit shop-admin · story US-SADM-004
pub async fn store(
    Authenticated(user): Authenticated<AdminUser>,
    scope: AdminStore,
    Valid(form): Valid<CustomerForm>,
) -> laravel::Result<Redirect> {
    let labels = translator().await?;
    let context = create_context(&user, &scope, form.store_id.as_deref(), &labels).await?;
    let id = match customer::save(&context, None, &form.into_save()).await? {
        Ok(id) => id,
        Err(problems) => return Err(field_errors(&problems, &labels).into()),
    };
    inertia::flash(STATUS_FLASH, labels.get("action.create_success", &[]))?;
    Ok(Redirect::to(route!(edit, id)?))
}

/// Saves customer `id`.
///
/// # Errors
///
/// `404` for a customer outside the administrator's stores; field errors; database or container failures.
///
/// AI-DLC: unit shop-admin · story US-SADM-004
pub async fn update(
    Params(id): Params<String>,
    Authenticated(user): Authenticated<AdminUser>,
    scope: AdminStore,
    Valid(form): Valid<CustomerForm>,
) -> laravel::Result<Redirect> {
    let labels = translator().await?;
    let Some(record) = customer::find(&id, &store_filter(&scope)).await? else {
        return Err(laravel::abort(404));
    };
    let context = owner_context(&user, &scope, &record.store_id);
    if let Err(problems) = customer::save(&context, Some(&id), &form.into_save()).await? {
        return Err(field_errors(&problems, &labels).into());
    }
    inertia::flash(STATUS_FLASH, labels.get("action.update_success", &[]))?;
    Ok(Redirect::to(route!(edit, id)?))
}

/// Deletes the selected customers with everything held about them; a customer with orders refuses the request
/// with the reason.
///
/// # Errors
///
/// An error on `ids` naming the orders; database failures.
///
/// AI-DLC: unit shop-admin · story US-SADM-004
pub async fn destroy(scope: AdminStore, Valid(form): Valid<CatalogDeletion>) -> laravel::Result<Redirect> {
    let labels = translator().await?;
    let deleted = match customer::delete(&form.ids, &store_filter(&scope)).await? {
        Ok(deleted) => deleted,
        Err(problems) => {
            let message = problems
                .first()
                .map(|problem| rule_message(&problem.rule, &labels))
                .unwrap_or_default();
            invalid!(ids => message)
        }
    };
    inertia::flash(
        STATUS_FLASH,
        labels.get("admin.config.deleted_rows", &[("count", &deleted.to_string())]),
    )?;
    let query = posted_list(&LIST, form.list.as_ref());
    Ok(Redirect::to(list_url(&route!(index)?, &query, None)))
}

/// The customer `id` an address operation works on, within the administrator's stores.
async fn owner_of_book(id: &str, scope: &AdminStore) -> laravel::Result<CustomerRecord> {
    customer::find(id, &store_filter(scope))
        .await?
        .ok_or_else(|| laravel::abort(404))
}

impl AddressForm {
    /// The service input.
    fn into_save(self) -> AddressSave {
        AddressSave {
            kana: None,
            by_shopper: false,
            first_name: self.first_name.unwrap_or_default(),
            last_name: self.last_name.unwrap_or_default(),
            phone: self.phone.unwrap_or_default(),
            address: filled(self.address),
            locale: current_locale(),
        }
    }
}

/// Adds an address to the book of customer `id`.
///
/// # Errors
///
/// `404` for a customer outside the administrator's stores; field errors; database or container failures.
///
/// AI-DLC: unit shop-admin · story US-SADM-004
pub async fn address_store(
    Params(id): Params<String>,
    scope: AdminStore,
    Valid(form): Valid<AddressForm>,
) -> laravel::Result<Redirect> {
    let labels = translator().await?;
    let record = owner_of_book(&id, &scope).await?;
    if let Err(problems) = customer_address::save(&record, None, &form.into_save()).await? {
        return Err(field_errors(&problems, &labels).into());
    }
    inertia::flash(STATUS_FLASH, labels.get("action.create_success", &[]))?;
    Ok(Redirect::to(route!(edit, id)?))
}

/// Saves address `address` of customer `id`.
///
/// # Errors
///
/// `404` for a customer outside the administrator's stores; field errors (an address of another customer on
/// `id`); database or container failures.
///
/// AI-DLC: unit shop-admin · story US-SADM-004
pub async fn address_update(
    Params((id, address)): Params<(String, String)>,
    scope: AdminStore,
    Valid(form): Valid<AddressForm>,
) -> laravel::Result<Redirect> {
    let labels = translator().await?;
    let record = owner_of_book(&id, &scope).await?;
    if let Err(problems) = customer_address::save(&record, Some(&address), &form.into_save()).await? {
        return Err(field_errors(&problems, &labels).into());
    }
    inertia::flash(STATUS_FLASH, labels.get("action.update_success", &[]))?;
    Ok(Redirect::to(route!(edit, id)?))
}

/// Makes address `address` the default of customer `id`.
///
/// # Errors
///
/// `404` for a customer outside the administrator's stores; an error on `id` for an address of another customer.
///
/// AI-DLC: unit shop-admin · story US-SADM-004
pub async fn address_default(
    Params((id, address)): Params<(String, String)>,
    scope: AdminStore,
) -> laravel::Result<Redirect> {
    let labels = translator().await?;
    let record = owner_of_book(&id, &scope).await?;
    if let Err(problems) = customer_address::set_default(&record, &address).await? {
        return Err(field_errors(&problems, &labels).into());
    }
    inertia::flash(STATUS_FLASH, labels.get("action.update_success", &[]))?;
    Ok(Redirect::to(route!(edit, id)?))
}

/// Deletes address `address` of customer `id`; the last address stays.
///
/// # Errors
///
/// `404` for a customer outside the administrator's stores; an error on `id` for the last address or an address
/// of another customer.
///
/// AI-DLC: unit shop-admin · story US-SADM-004
pub async fn address_destroy(
    Params((id, address)): Params<(String, String)>,
    scope: AdminStore,
) -> laravel::Result<Redirect> {
    let labels = translator().await?;
    let record = owner_of_book(&id, &scope).await?;
    if let Err(problems) = customer_address::delete(&record, &address).await? {
        return Err(field_errors(&problems, &labels).into());
    }
    inertia::flash(STATUS_FLASH, labels.get("action.delete_success", &[]))?;
    Ok(Redirect::to(route!(edit, id)?))
}
