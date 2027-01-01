//! Customers (US-SADM-004, S-Cart PHP `CustomerWriter`): the one write path of a customer profile for the admin
//! screens, imports and the API (ADR-shop-admin-customer-write-service). The fields shown and required come from
//! the settings of the store owning the customer; the address block goes through the shop's address form; custom
//! fields, the default address and the events are written in the same transaction. Customer data is personal
//! data: nothing here logs a value, events carry field names only, and a password never leaves this module.
// @aidlc-unit shop-admin
// @aidlc-story US-SADM-004
// @aidlc-story US-SADM-catalog-write-service
// @aidlc-story US-SADM-address-city-district
// @aidlc-story US-SADM-store-content-assignment
// @aidlc-adr ADR-shop-admin-customer-write-service

use std::collections::BTreeMap;

use gp247_core::admin_shell::application::custom_fields;
use gp247_core::admin_shell::application::list_search::keyword_filter;
use gp247_core::admin_shell::application::password_policy::password_rule_for;
use gp247_core::admin_shell::domain::custom_field::Submitted;
use gp247_core::admin_shell::domain::list_query::{ListColumn, ListQuery, ListSpec, SortDir};
use gp247_core::kernel::{Locale, UlidIdGenerator};
use laravel::db::{self, col, values};
use laravel::event::Event;
use laravel::hash::{self, Password};
use laravel::pagination::Paginator;
use laravel::validation::{Rule, Rules, ValidationError};
use serde::Serialize;

use super::context::{Actor, WriteContext, WriteOutcome, custom_field_problems};
use super::records::{StoreFilter, ordered, scoped};
use super::settings::effective;
use crate::shop_address::application::context::AddressContext;
use crate::shop_address::application::service::{apply_to, field_set};
use crate::shop_address::domain::field::{AddressFieldSet, Context, RuleViolation};
use crate::shop_address::domain::resolution::{AddressData, AddressInput, META_COLUMN};
use crate::shop_admin::domain::customer_fields::{CustomerFieldSet, CustomerFields, CustomerInput, review};
use crate::shop_admin::domain::problems::{CatalogProblem, CatalogRule};

/// Table of customers; also the entity name of their custom fields.
pub const TABLE: &str = "gp247_shop_customer";
/// Table of the address book.
pub const ADDRESSES: &str = "gp247_shop_customer_address";
/// Password audience of customers (settings `customer_password_*`).
pub const PASSWORD_AUDIENCE: &str = "customer";
/// Address columns of a customer row and of an address book row.
pub const ADDRESS_COLUMNS: [&str; 8] = [
    "postcode", "city", "district", "ward", "address1", "address2", "address3", "country",
];

/// Columns of the list.
const COLUMNS: &[ListColumn] = &[
    ListColumn {
        key: "email",
        label: "customer.email",
        sortable: true,
        searchable: true,
    },
    ListColumn {
        key: "first_name",
        label: "customer.first_name",
        sortable: true,
        searchable: true,
    },
    ListColumn {
        key: "last_name",
        label: "customer.last_name",
        sortable: true,
        searchable: true,
    },
    ListColumn {
        key: "address1",
        label: "customer.address1",
        sortable: false,
        searchable: false,
    },
    ListColumn {
        key: "status",
        label: "customer.status",
        sortable: false,
        searchable: false,
    },
    ListColumn {
        key: "created_at",
        label: "admin.created_at",
        sortable: true,
        searchable: false,
    },
];

/// What the list allows; newest customers first.
///
/// AI-DLC: unit shop-admin · story US-SADM-004
pub const LIST: ListSpec = ListSpec {
    columns: COLUMNS,
    default_sort: "created_at",
    default_dir: SortDir::Desc,
};

/// A customer as the list shows it (only the columns the list needs).
#[derive(Clone, PartialEq, Eq, Serialize, db::FromRow)]
#[serde(rename_all = "camelCase")]
pub struct CustomerRow {
    /// Id.
    pub id: String,
    /// First name.
    pub first_name: String,
    /// Last name.
    pub last_name: Option<String>,
    /// E-mail address.
    pub email: Option<String>,
    /// First address line.
    pub address1: Option<String>,
    /// `1` active.
    pub status: i16,
    /// Owning store.
    pub store_id: String,
}

impl std::fmt::Debug for CustomerRow {
    /// Names the customer by id and store only: a log line must never carry personal data.
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("CustomerRow")
            .field("id", &self.id)
            .field("store_id", &self.store_id)
            .finish_non_exhaustive()
    }
}

/// Columns read for the list.
const LIST_SELECT: [&str; 7] = [
    "id",
    "first_name",
    "last_name",
    "email",
    "address1",
    "status",
    "store_id",
];

/// A customer as the form shows it. The password hash is never read into it.
#[derive(Clone, PartialEq, Eq, Serialize, db::FromRow)]
#[serde(rename_all = "camelCase")]
pub struct CustomerRecord {
    /// Id.
    pub id: String,
    /// First name.
    pub first_name: String,
    /// Last name.
    pub last_name: Option<String>,
    /// First name in kana.
    pub first_name_kana: Option<String>,
    /// Last name in kana.
    pub last_name_kana: Option<String>,
    /// E-mail address.
    pub email: Option<String>,
    /// Phone number.
    pub phone: Option<String>,
    /// Company.
    pub company: Option<String>,
    /// Birthday `YYYY-MM-DD`.
    pub birthday: Option<String>,
    /// Sex code.
    pub sex: Option<i16>,
    /// Group code.
    pub group: i16,
    /// `1` active.
    pub status: i16,
    /// Owning store.
    pub store_id: String,
    /// Default address of the address book.
    pub address_id: String,
    /// Postcode.
    pub postcode: Option<String>,
    /// Province / city.
    pub city: Option<String>,
    /// District.
    pub district: Option<String>,
    /// Ward.
    pub ward: Option<String>,
    /// Address line 1.
    pub address1: Option<String>,
    /// Address line 2.
    pub address2: Option<String>,
    /// Address line 3.
    pub address3: Option<String>,
    /// Country code.
    pub country: Option<String>,
    /// Provider codes of the address (JSON).
    pub address_meta: Option<String>,
}

impl std::fmt::Debug for CustomerRecord {
    /// Names the customer by id and store only: a log line must never carry personal data.
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("CustomerRecord")
            .field("id", &self.id)
            .field("store_id", &self.store_id)
            .finish_non_exhaustive()
    }
}

impl CustomerRecord {
    /// The stored address block, field => value (blank for `NULL`).
    pub fn address(&self) -> BTreeMap<String, String> {
        [
            ("postcode", &self.postcode),
            ("city", &self.city),
            ("district", &self.district),
            ("ward", &self.ward),
            ("address1", &self.address1),
            ("address2", &self.address2),
            ("address3", &self.address3),
            ("country", &self.country),
        ]
        .into_iter()
        .map(|(name, value)| (name.to_string(), value.clone().unwrap_or_default()))
        .collect()
    }
}

/// A customer was created (dispatched inside the write; listeners run after commit). No personal data.
///
/// AI-DLC: unit shop-admin · story US-SADM-catalog-write-service
#[derive(Debug, Clone, Event)]
pub struct CustomerCreated {
    /// Customer id.
    pub id: String,
    /// `1` active.
    pub status: i16,
}

/// A customer changed: the names of the changed fields, never their values.
///
/// AI-DLC: unit shop-admin · story US-SADM-catalog-write-service
#[derive(Debug, Clone, Event)]
pub struct CustomerUpdated {
    /// Customer id.
    pub id: String,
    /// Columns whose value changed (`password` is never listed).
    pub fields: Vec<String>,
    /// `1` active.
    pub status: i16,
}

/// The password of a customer was replaced (by an administrator, an import, the API or the customer): who did it,
/// never the password.
///
/// AI-DLC: unit shop-admin · story US-SADM-004
#[derive(Debug, Clone, Event)]
pub struct CustomerPasswordChanged {
    /// Customer id.
    pub id: String,
    /// Author of the change.
    pub by: Actor,
}

/// A customer was deleted with everything held about them.
///
/// AI-DLC: unit shop-admin · story US-SADM-004
#[derive(Debug, Clone, Event)]
pub struct CustomerDeleted {
    /// Customer id.
    pub id: String,
}

/// Customers matching the list state within `filter`.
fn matching(query: &ListQuery, filter: &StoreFilter) -> db::Builder {
    scoped(db::table(TABLE).select(LIST_SELECT), "store_id", filter).filter(keyword_filter(&LIST, query))
}

/// A page of customers.
///
/// # Errors
///
/// Database failures.
pub async fn list(query: &ListQuery, filter: &StoreFilter) -> laravel::Result<Paginator<CustomerRow>> {
    ordered(matching(query, filter), query, "id")
        .paginate::<CustomerRow>(query.per_page)
        .page(query.page)
        .await
}

/// Customer `id`, when the administrator may see it.
///
/// # Errors
///
/// Database failures.
pub async fn find(id: &str, filter: &StoreFilter) -> laravel::Result<Option<CustomerRecord>> {
    let store = filter.as_ref().map(|store| store.as_str().to_string());
    let rows: Vec<CustomerRecord> = db::query!(
        "SELECT id, first_name, last_name, first_name_kana, last_name_kana, email, phone, company,
                birthday::text AS birthday, sex, \"group\", status, store_id, address_id, postcode, city, district,
                ward, address1, address2, address3, country, address_meta
         FROM gp247_shop_customer
         WHERE id = {id}::text AND ({store}::text IS NULL OR store_id = {store}::text)"
    )
    .select_as()
    .await?;
    Ok(rows.into_iter().next())
}

/// The profile fields the settings of `store` show and require.
///
/// # Errors
///
/// Container or database failures.
///
/// AI-DLC: unit shop-admin · story US-SADM-004
pub async fn field_set_for(store: &gp247_core::kernel::StoreId) -> laravel::Result<CustomerFieldSet> {
    Ok(CustomerFieldSet::from_values(&effective(store).await?))
}

/// A customer as a form, an import or the API submits it.
///
/// AI-DLC: unit shop-admin · story US-SADM-catalog-write-service
#[derive(Clone)]
pub struct CustomerSave {
    /// Profile fields.
    pub profile: CustomerInput,
    /// Address block: field => typed value, plus `<field>_code` picked from a provider's list.
    pub address: AddressInput,
    /// Custom field values by code.
    pub custom_fields: BTreeMap<String, Submitted>,
    /// New password; `None` or blank keeps the stored one (none for a new customer).
    pub password: Option<Password>,
    /// The password typed a second time.
    pub password_confirmation: Option<Password>,
    /// A bcrypt hash brought by an import instead of a password.
    pub password_hash: Option<String>,
    /// Language of the messages the address checks word.
    pub locale: Locale,
}

impl std::fmt::Debug for CustomerSave {
    /// Prints no field: every one of them is personal data or a secret.
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.debug_struct("CustomerSave").finish_non_exhaustive()
    }
}

/// Message of a refused address field rule.
fn address_rule(violation: &RuleViolation) -> CatalogRule {
    match violation {
        RuleViolation::Required => CatalogRule::Required,
        RuleViolation::TooLong { max } => CatalogRule::TooLong { max: *max },
        RuleViolation::TooShort { .. } => CatalogRule::NotAllowed,
        RuleViolation::NotAccepted => CatalogRule::Unknown,
    }
}

/// Checks the address block against the rules of `set` and returns the columns to write (blank = `NULL`).
pub(super) fn review_address(set: &AddressFieldSet, input: &AddressInput) -> Result<AddressData, Vec<CatalogProblem>> {
    let mut problems = Vec::new();
    let mut data = AddressData::new();
    for field in set.visible() {
        let value = input.get(&field.name).map(|value| value.trim().to_string());
        if let Some(Err(violation)) = set.rule(&field.name).map(|rule| rule.check(value.as_deref())) {
            problems.push(CatalogProblem::new(
                format!("address.{}", field.name),
                address_rule(&violation),
            ));
        }
        data.insert(field.name.clone(), value.filter(|value| !value.is_empty()));
    }
    if problems.is_empty() { Ok(data) } else { Err(problems) }
}

/// The checked address block ready to write: field rules, then the provider's verdict (official names, codes).
pub(crate) async fn checked_address(
    store: &gp247_core::kernel::StoreId,
    locale: &Locale,
    form: Context,
    input: &AddressInput,
    current: Option<&BTreeMap<String, String>>,
) -> laravel::Result<Result<AddressData, Vec<CatalogProblem>>> {
    let context = AddressContext::load(store, locale.clone()).await?;
    let country = input
        .get("country")
        .map(String::as_str)
        .or_else(|| current.and_then(|c| c.get("country").map(String::as_str)))
        .filter(|country| !country.trim().is_empty());
    let set = field_set(&context, country, form).await?;
    let mut data = match review_address(&set, input) {
        Ok(data) => data,
        Err(problems) => return Ok(Err(problems)),
    };
    if current.is_some() {
        // WHY: an optional field that was not sent was not cleared by anybody; its value stays.
        data.retain(|field, _| input.contains_key(field));
    }
    Ok(apply_to(&context, &set, input, data, current).await.map_err(|errors| {
        errors
            .into_iter()
            .map(|(field, message)| CatalogProblem::new(format!("address.{field}"), CatalogRule::Worded { message }))
            .collect()
    }))
}

/// Messages of the customers' password policy that `password` breaks.
async fn password_problems(password: &Password) -> laravel::Result<Vec<String>> {
    let rules = Rules::new().field("password", [Rule::from(password_rule_for(PASSWORD_AUDIENCE).await?)]);
    let mut input = serde_json::Map::new();
    input.insert("password".into(), password.as_str().into());
    match rules.validate(&input).await {
        Ok(()) => Ok(Vec::new()),
        Err(ValidationError::Invalid(found)) => Ok(found
            .errors()
            .iter()
            .flat_map(|(_, messages)| messages.iter().cloned())
            .collect()),
        Err(ValidationError::Failed(error)) => Err(error),
    }
}

/// Lowest bcrypt cost of an imported hash (PHP's `password_hash` default).
const MIN_BCRYPT_COST: u8 = 10;

/// Whether `hash` is a bcrypt hash an import may bring: `$2a$` / `$2b$` / `$2y$`, a cost of at least
/// [`MIN_BCRYPT_COST`], then 53 characters of the bcrypt alphabet.
pub fn accepts_hash(hash: &str) -> bool {
    let bytes = hash.as_bytes();
    if bytes.len() != 60 || !["$2a$", "$2b$", "$2y$"].iter().any(|prefix| hash.starts_with(prefix)) {
        return false;
    }
    let cost = hash.get(4..6).and_then(|cost| cost.parse::<u8>().ok());
    let salt_and_digest = hash.get(7..).unwrap_or_default();
    bytes.get(6) == Some(&b'$')
        && cost.is_some_and(|cost| (MIN_BCRYPT_COST..=31).contains(&cost))
        && salt_and_digest
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'.' || b == b'/')
}

/// The hash to store for the submitted password, `None` to leave the stored one.
async fn password_to_store(
    context: &WriteContext,
    save: &CustomerSave,
    problems: &mut Vec<CatalogProblem>,
) -> laravel::Result<Option<String>> {
    if let Some(given) = save.password_hash.as_deref().filter(|hash| !hash.is_empty()) {
        // WHY: only an import brings a ready hash; a form posting one would bypass the password policy.
        if context.actor != Actor::Import || !accepts_hash(given) {
            problems.push(CatalogProblem::new("password_hash", CatalogRule::NotAllowed));
            return Ok(None);
        }
        return Ok(Some(given.to_string()));
    }
    let Some(password) = save.password.as_ref().filter(|password| !password.as_str().is_empty()) else {
        return Ok(None);
    };
    let confirmed = save
        .password_confirmation
        .as_ref()
        .is_some_and(|again| again.as_str() == password.as_str());
    if !confirmed {
        problems.push(mismatch());
    }
    let broken = password_problems(password).await?;
    problems.extend(
        broken
            .into_iter()
            .map(|message| CatalogProblem::new("password", CatalogRule::Worded { message })),
    );
    if !confirmed || problems.iter().any(|problem| problem.field == "password") {
        return Ok(None);
    }
    Ok(Some(hash::make(password).await?.0))
}

/// Stores `hash` as the password of customer `id` inside the caller's transaction — the only place that writes an
/// existing customer's password. Whoever signed in with the old one is signed out: remembered browsers through the
/// cleared token, browser sessions through their fingerprint, applications through their revoked API sessions.
///
/// # Errors
///
/// Database failures.
///
/// AI-DLC: unit shop-admin · story US-LW-password-change-revokes-api-sessions
pub async fn store_password(id: &str, hash: &str, by: Actor, keep: Option<&str>) -> laravel::Result<()> {
    let keep = keep.unwrap_or_default();
    db::table(TABLE)
        .filter(col("id").eq(id.to_string()))
        .update(values! { password: hash, remember_token: Option::<&str>::None, updated_at: laravel::now() })
        .await?;
    // WHY by id only: customer ids are unique across every kind of token owner (`CUS-…`).
    db::query!(
        "UPDATE gp247_api_session SET revoked_at = (now() AT TIME ZONE 'UTC')::timestamp(0),
                updated_at = (now() AT TIME ZONE 'UTC')::timestamp(0)
         WHERE tokenable_id = {id}::text AND revoked_at IS NULL AND id <> {keep}::text"
    )
    .update()
    .await?;
    // WHY: a link asked for before the change would still replace the new password.
    db::query!(
        "DELETE FROM gp247_shop_password_resets
         WHERE lower(email) = (SELECT lower(email) FROM gp247_shop_customer WHERE id = {id}::text)"
    )
    .delete()
    .await?;
    CustomerPasswordChanged { id: id.to_string(), by }.dispatch().await
}

/// The hash of a password a customer chose, or the messages to show under `password` / `password_confirmation`.
///
/// # Errors
///
/// Outer: database failures. Inner: every refused field.
///
/// AI-DLC: unit shop-admin · story US-LW-password-change-revokes-api-sessions
pub async fn chosen_password(
    password: &Password,
    confirmation: &Password,
) -> laravel::Result<Result<String, Vec<CatalogProblem>>> {
    if password.as_str().is_empty() {
        return Ok(Err(vec![CatalogProblem::new("password", CatalogRule::Required)]));
    }
    let mut problems: Vec<CatalogProblem> = password_problems(password)
        .await?
        .into_iter()
        .map(|message| CatalogProblem::new("password", CatalogRule::Worded { message }))
        .collect();
    if confirmation.as_str() != password.as_str() {
        problems.push(mismatch());
    }
    if problems.is_empty() {
        Ok(Ok(hash::make(password).await?.0))
    } else {
        Ok(Err(problems))
    }
}

/// The second typing of a password differs from the first.
fn mismatch() -> CatalogProblem {
    CatalogProblem::new(
        "password_confirmation",
        CatalogRule::Explained {
            key: "admin.customer.password_mismatch",
            count: None,
        },
    )
}

/// Locks the row of customer `id` for the rest of the transaction; `false` when the customer no longer exists.
pub(super) async fn lock_customer(id: &str) -> laravel::Result<Option<String>> {
    let rows: Vec<(String,)> =
        db::query!("SELECT address_id FROM gp247_shop_customer WHERE id = {id}::text FOR UPDATE")
            .select_as()
            .await?;
    Ok(rows.into_iter().next().map(|row| row.0))
}

/// Whether another customer already uses `email` (any letter case).
async fn email_taken(email: &str, except: Option<&str>) -> laravel::Result<bool> {
    let except = except.unwrap_or_default();
    Ok(db::query!(
        "SELECT EXISTS (SELECT 1 FROM gp247_shop_customer
                        WHERE lower(email) = lower({email}::text) AND id <> {except}::text)"
    )
    .scalar::<bool>()
    .await?
    .unwrap_or(false))
}

/// The value to write for an optional profile column: the checked one when the field is shown, else the stored one.
fn kept<T: Clone>(checked: &Option<Option<T>>, stored: Option<T>) -> Option<T> {
    match checked {
        Some(value) => value.clone(),
        None => stored,
    }
}

/// Final column values of a customer row.
struct Row {
    first_name: String,
    last_name: Option<String>,
    first_name_kana: Option<String>,
    last_name_kana: Option<String>,
    email: Option<String>,
    phone: Option<String>,
    company: Option<String>,
    birthday: Option<String>,
    sex: Option<i16>,
    group: i16,
    status: i16,
    address: BTreeMap<String, Option<String>>,
}

impl Row {
    /// Column values from the checked profile and address, falling back to `stored` for switched-off fields.
    fn build(fields: &CustomerFields, address: &AddressData, stored: Option<&CustomerRecord>) -> Self {
        let old_address = stored.map(CustomerRecord::address).unwrap_or_default();
        let mut columns: BTreeMap<String, Option<String>> = ADDRESS_COLUMNS
            .iter()
            .map(|name| {
                let old = old_address.get(*name).filter(|value| !value.is_empty()).cloned();
                ((*name).to_string(), old)
            })
            .collect();
        columns.insert(
            META_COLUMN.to_string(),
            stored.and_then(|record| record.address_meta.clone()),
        );
        for (name, value) in address {
            columns.insert(name.clone(), value.clone());
        }
        Self {
            first_name: fields.first_name.clone(),
            last_name: kept(&fields.last_name, stored.and_then(|r| r.last_name.clone())),
            first_name_kana: kept(&fields.first_name_kana, stored.and_then(|r| r.first_name_kana.clone())),
            last_name_kana: kept(&fields.last_name_kana, stored.and_then(|r| r.last_name_kana.clone())),
            email: kept(&fields.email, stored.and_then(|r| r.email.clone())),
            phone: kept(&fields.phone, stored.and_then(|r| r.phone.clone())),
            company: kept(&fields.company, stored.and_then(|r| r.company.clone())),
            birthday: kept(&fields.birthday, stored.and_then(|r| r.birthday.clone())),
            sex: kept(&fields.sex, stored.and_then(|r| r.sex)),
            group: kept(&fields.group, stored.map(|r| r.group)).unwrap_or(1),
            status: fields.status,
            address: columns,
        }
    }

    /// An address column.
    fn address(&self, name: &str) -> Option<&str> {
        self.address.get(name).and_then(|value| value.as_deref())
    }

    /// Names of the columns whose value differs from `stored`.
    fn changed(&self, stored: &CustomerRecord) -> Vec<String> {
        let mut changed = Vec::new();
        let mut note = |name: &str, differs: bool| {
            if differs {
                changed.push(name.to_string());
            }
        };
        note("first_name", self.first_name != stored.first_name);
        note("last_name", self.last_name != stored.last_name);
        note("first_name_kana", self.first_name_kana != stored.first_name_kana);
        note("last_name_kana", self.last_name_kana != stored.last_name_kana);
        note("email", self.email != stored.email);
        note("phone", self.phone != stored.phone);
        note("company", self.company != stored.company);
        note("birthday", self.birthday != stored.birthday);
        note("sex", self.sex != stored.sex);
        note("group", self.group != stored.group);
        note("status", self.status != stored.status);
        let old = stored.address();
        for name in ADDRESS_COLUMNS {
            let before = old.get(name).map(String::as_str).filter(|value| !value.is_empty());
            note(name, self.address(name) != before);
        }
        changed
    }
}

/// Creates (`id` = `None`) or changes a customer of `context.store`.
///
/// # Errors
///
/// Outer: database or container failures. Inner: every refused field (nothing written); a customer of another
/// store is refused on `store_id`.
///
/// AI-DLC: unit shop-admin · story US-SADM-catalog-write-service
pub async fn save(
    context: &WriteContext,
    id: Option<&str>,
    input: &CustomerSave,
) -> laravel::Result<WriteOutcome<String>> {
    let stored = match id {
        Some(id) => match find(id, &Some(context.store.clone())).await? {
            Some(record) => Some(record),
            None => return Ok(Err(vec![CatalogProblem::new("store_id", CatalogRule::Unknown)])),
        },
        None => None,
    };
    let shopper = matches!(context.actor, Actor::Shopper(_));
    let set = if shopper {
        field_set_for(&context.store).await?.for_shopper(stored.is_some())
    } else {
        field_set_for(&context.store).await?
    };
    let mut problems = Vec::new();
    let fields = review(&set, &input.profile)
        .map_err(|found| problems.extend(found))
        .ok();
    // WHY: checked on the typed address even when another field is wrong, so one submission reports every problem — but
    // never for somebody registering: a half-filled form would tell which addresses have an account, without a trace.
    let typed_email = input.profile.email.trim();
    let registering = shopper && stored.is_none();
    if set.email.show
        && !registering
        && !typed_email.is_empty()
        && !problems.iter().any(|problem| problem.field == "email")
        && email_taken(typed_email, id).await?
    {
        problems.push(CatalogProblem::new("email", CatalogRule::Taken));
    }
    let current_address = stored.as_ref().map(CustomerRecord::address);
    let address = checked_address(
        &context.store,
        &input.locale,
        match (shopper, &stored) {
            (false, _) => Context::AdminCustomer,
            (true, None) => Context::CustomerInsert,
            (true, Some(_)) => Context::CustomerEdit,
        },
        &input.address,
        current_address.as_ref(),
    )
    .await?
    .map_err(|found| problems.extend(found))
    .ok();
    let custom = match custom_fields::validate(TABLE, &input.custom_fields, id).await? {
        Ok(custom) => Some(custom),
        Err(found) => {
            problems.extend(custom_field_problems(found).await?);
            None
        }
    };
    let password = password_to_store(context, input, &mut problems).await?;
    if shopper && stored.is_none() && password.is_none() && !problems.iter().any(|p| p.field.starts_with("password")) {
        problems.push(CatalogProblem::new("password", CatalogRule::Required));
    }
    let (Some(fields), Some(address), Some(custom), true) = (fields, address, custom, problems.is_empty()) else {
        return Ok(Err(problems));
    };
    let mut row = Row::build(&fields, &address, stored.as_ref());
    if shopper {
        // WHY: a customer never decides whether their account is active nor which group it is in.
        row.status = stored.as_ref().map_or(1, |record| record.status);
        row.group = stored.as_ref().map_or(1, |record| record.group);
    }
    let store = context.store.as_str().to_string();
    db::transaction(async |_| {
        // WHY: the unique index compares letter case; taking a lock on the folded address and checking again here
        // closes the gap in which two requests could both pass the check above.
        if let Some(email) = row.email.as_deref() {
            db::query!("SELECT pg_advisory_xact_lock(hashtextextended(lower({email}::text), 0))")
                .select()
                .await?;
            if email_taken(email, id).await? {
                return Ok(Err(vec![CatalogProblem::new("email", CatalogRule::Taken)]));
            }
        }
        let id = match &stored {
            Some(record) => {
                let record_id = record.id.as_str();
                let store_id = store.as_str();
                let still_there: Vec<(String,)> = db::query!(
                    "SELECT id FROM gp247_shop_customer WHERE id = {record_id}::text AND store_id = {store_id}::text
                     FOR UPDATE"
                )
                .select_as()
                .await?;
                if still_there.is_empty() {
                    // WHY: deleted since it was loaded; writing its custom fields now would leave data behind.
                    return Ok(Err(vec![CatalogProblem::new("store_id", CatalogRule::Unknown)]));
                }
                update_row(&record.id, &store, &row, !shopper).await?;
                if let Some(hash) = password.as_deref() {
                    store_password(&record.id, hash, context.actor.clone(), None).await?;
                }
                let changed = row.changed(record);
                if !changed.is_empty() {
                    CustomerUpdated {
                        id: record.id.clone(),
                        fields: changed,
                        status: row.status,
                    }
                    .dispatch()
                    .await?;
                }
                record.id.clone()
            }
            None => {
                let id = insert_row(&store, &row, password.as_deref(), unknown_country(shopper)).await?;
                CustomerCreated {
                    id: id.clone(),
                    status: row.status,
                }
                .dispatch()
                .await?;
                id
            }
        };
        custom_fields::write(&id, &custom).await?;
        Ok(Ok(id))
    })
    .await
}

/// Locks customer `id` of `context.store`, or lets them in again. A locked customer is out at once: every page and every token asks.
///
/// # Errors
///
/// `404` for a customer not in the store; database failures.
///
/// AI-DLC: unit api-admin-write · story US-api-admin-write-customer-status
pub async fn set_status(context: &WriteContext, id: &str, active: bool) -> laravel::Result<()> {
    let (store, status) = (context.store.as_str(), i16::from(active));
    db::transaction(async |_| {
        let current = db::query!(
            "SELECT COALESCE(status, 0) FROM gp247_shop_customer WHERE id = {id} AND store_id = {store} FOR UPDATE"
        )
        .scalar::<i16>()
        .await?
        .ok_or_else(|| laravel::abort(404))?;
        if current == status {
            return Ok(());
        }
        let now = laravel::now();
        db::table(TABLE)
            .filter(col("id").eq(id.to_owned()))
            .update(values! { status: status, updated_at: now })
            .await?;
        CustomerUpdated {
            id: id.to_owned(),
            fields: vec!["status".to_owned()],
            status,
        }
        .dispatch()
        .await
    })
    .await
}

/// Country written when none is known: S-Cart's `VN` on the administrators' screens, nothing for what a shopper typed —
/// a store has no country of its own, and a made-up one would price their deliveries.
pub(super) fn unknown_country(shopper: bool) -> Option<&'static str> {
    (!shopper).then_some("VN")
}

/// Inserts the customer and its first address book entry, the default address.
async fn insert_row(store: &str, row: &Row, password: Option<&str>, country: Option<&str>) -> laravel::Result<String> {
    let id = String::from(UlidIdGenerator.next("CUS")?);
    let address_id = String::from(UlidIdGenerator.next("CAD")?);
    let now = laravel::now();
    db::table(TABLE)
        .insert(values! {
            id: id.as_str(), first_name: row.first_name.as_str(), last_name: row.last_name.as_deref(),
            first_name_kana: row.first_name_kana.as_deref(), last_name_kana: row.last_name_kana.as_deref(),
            email: row.email.as_deref(), phone: row.phone.as_deref(), company: row.company.as_deref(),
            sex: row.sex, group: row.group, status: row.status, password: password, address_id: address_id.as_str(),
            postcode: row.address("postcode"), city: row.address("city"), district: row.address("district"),
            ward: row.address("ward"), address1: row.address("address1"), address2: row.address("address2"),
            address3: row.address("address3"), country: row.address("country").or(country),
            address_meta: row.address(META_COLUMN), store_id: store, created_at: now.clone(), updated_at: now.clone(),
        })
        .await?;
    set_birthday(&id, row.birthday.as_deref()).await?;
    db::table(ADDRESSES)
        .insert(values! {
            id: address_id.as_str(), customer_id: id.as_str(), first_name: row.first_name.as_str(),
            last_name: row.last_name.as_deref(), first_name_kana: row.first_name_kana.as_deref(),
            last_name_kana: row.last_name_kana.as_deref(), phone: row.phone.as_deref(),
            postcode: row.address("postcode"), city: row.address("city"), district: row.address("district"),
            ward: row.address("ward"), address1: row.address("address1"), address2: row.address("address2"),
            address3: row.address("address3"), country: row.address("country").or(country),
            address_meta: row.address(META_COLUMN), created_at: now.clone(), updated_at: now,
        })
        .await?;
    Ok(id)
}

/// Writes the birthday (a `date` column) from its checked `YYYY-MM-DD` text, or clears it.
async fn set_birthday(id: &str, day: Option<&str>) -> laravel::Result<()> {
    db::query!("UPDATE gp247_shop_customer SET birthday = {day}::text::date WHERE id = {id}::text")
        .update()
        .await?;
    Ok(())
}

/// Changes customer `id` of `store`; the store never changes. The e-mail address, the group and the switch are written
/// only with `privileged`: a customer saving their own profile must not put back an account an administrator locked
/// after the form was read.
async fn update_row(id: &str, store: &str, row: &Row, privileged: bool) -> laravel::Result<()> {
    db::table(TABLE)
        .filter(col("id").eq(id.to_string()) & col("store_id").eq(store.to_string()))
        .update(values! {
            first_name: row.first_name.as_str(), last_name: row.last_name.as_deref(),
            first_name_kana: row.first_name_kana.as_deref(), last_name_kana: row.last_name_kana.as_deref(),
            phone: row.phone.as_deref(), company: row.company.as_deref(), sex: row.sex,
            postcode: row.address("postcode"), city: row.address("city"), district: row.address("district"),
            ward: row.address("ward"), address1: row.address("address1"), address2: row.address("address2"),
            address3: row.address("address3"), country: row.address("country"),
            address_meta: row.address(META_COLUMN), updated_at: laravel::now(),
        })
        .await?;
    if privileged {
        // WHY: the confirmation is of the address, not of the customer.
        let email = row.email.as_deref();
        db::query!(
            "UPDATE gp247_shop_customer SET email_verified_at = NULL
             WHERE id = {id}::text AND email_verified_at IS NOT NULL
               AND lower(email) IS DISTINCT FROM lower({email}::text)"
        )
        .update()
        .await?;
        db::table(TABLE)
            .filter(col("id").eq(id.to_string()) & col("store_id").eq(store.to_string()))
            .update(values! { email: row.email.as_deref(), group: row.group, status: row.status })
            .await?;
    }
    set_birthday(id, row.birthday.as_deref()).await
}

/// Deletes the customers among `ids` the caller may see, each with everything held about them — address book,
/// custom field values, newsletter subscriptions of the same e-mail in the same store — in one transaction, all
/// or none. A customer with orders refuses the whole request: orders keep personal data and are anonymised by
/// the privacy erasure, which this build does not have yet (ADR-shop-admin-customer-write-service decision 7).
/// Returns how many customers were deleted.
///
/// # Errors
///
/// Outer: database failures. Inner: the refusal naming how many orders hold a customer (nothing deleted).
///
/// AI-DLC: unit shop-admin · story US-SADM-004
pub async fn delete(ids: &[String], filter: &StoreFilter) -> laravel::Result<WriteOutcome<u64>> {
    // WHY: each customer once, locked in one fixed order, so two overlapping requests never wait on each other.
    let distinct: std::collections::BTreeSet<&String> = ids.iter().collect();
    let mut records = Vec::new();
    for id in distinct {
        if let Some(record) = find(id, filter).await? {
            records.push(record);
        }
    }
    if records.is_empty() {
        return Ok(Ok(0));
    }
    db::transaction(async |_| {
        let mut locked = Vec::new();
        for record in &records {
            let id = record.id.as_str();
            let row: Vec<(String, Option<String>)> =
                db::query!("SELECT id, email FROM gp247_shop_customer WHERE id = {id}::text FOR UPDATE")
                    .select_as()
                    .await?;
            // WHY: read again under the lock — a customer deleted or re-addressed meanwhile is erased as it is now.
            let Some((_, email)) = row.into_iter().next() else {
                continue;
            };
            let orders = db::query!("SELECT COUNT(*) FROM gp247_shop_order WHERE customer_id = {id}::text")
                .scalar::<i64>()
                .await?
                .unwrap_or(0);
            if orders > 0 {
                return Ok(Err(vec![CatalogProblem::new(
                    "ids",
                    CatalogRule::Explained {
                        key: "admin.customer.delete_blocked_orders",
                        count: u64::try_from(orders).ok(),
                    },
                )]));
            }
            locked.push((record, email));
        }
        for (record, email) in &locked {
            erase(record, email.as_deref()).await?;
        }
        Ok(Ok(locked.len() as u64))
    })
    .await
}

/// Removes everything held about `record`; runs inside the deletion's transaction.
async fn erase(record: &CustomerRecord, email: Option<&str>) -> laravel::Result<()> {
    custom_fields::delete_for(TABLE, std::slice::from_ref(&record.id)).await?;
    db::table("gp247_shop_shoppingcart")
        .filter(col("identifier").eq(record.id.clone()))
        .delete()
        .await?;
    db::table(ADDRESSES)
        .filter(col("customer_id").eq(record.id.clone()))
        .delete()
        .await?;
    if let Some(email) = email {
        let store = record.store_id.as_str();
        db::query!("DELETE FROM gp247_shop_password_resets WHERE lower(email) = lower({email}::text)")
            .delete()
            .await?;
        db::query!(
            "DELETE FROM gp247_front_subscribe WHERE lower(email) = lower({email}::text) AND store_id = {store}::text"
        )
        .delete()
        .await?;
    }
    db::table(TABLE)
        .filter(col("id").eq(record.id.clone()))
        .delete()
        .await?;
    CustomerDeleted { id: record.id.clone() }.dispatch().await
}

/// What deleting customer `id` would remove, for the confirmation: `(orders, addresses, subscriptions)`.
///
/// # Errors
///
/// Database failures.
///
/// AI-DLC: unit shop-admin · story US-SADM-004
pub async fn deletion_summary(record: &CustomerRecord) -> laravel::Result<(u64, u64, u64)> {
    let id = record.id.as_str();
    let count = |value: Option<i64>| u64::try_from(value.unwrap_or(0)).unwrap_or(0);
    let orders = db::query!("SELECT COUNT(*) FROM gp247_shop_order WHERE customer_id = {id}::text")
        .scalar::<i64>()
        .await?;
    let addresses = db::query!("SELECT COUNT(*) FROM gp247_shop_customer_address WHERE customer_id = {id}::text")
        .scalar::<i64>()
        .await?;
    let subscriptions = match record.email.as_deref() {
        Some(email) => {
            let store = record.store_id.as_str();
            db::query!(
                "SELECT COUNT(*) FROM gp247_front_subscribe WHERE lower(email) = lower({email}::text) AND store_id = {store}::text"
            )
            .scalar::<i64>()
            .await?
        }
        None => None,
    };
    Ok((count(orders), count(addresses), count(subscriptions)))
}
