//! Address book of a customer (US-SADM-004, S-Cart PHP `CustomerManager::{saveAddress, deleteAddress,
//! setDefaultAddress}`): every operation starts from a customer the caller may see, and only touches addresses of
//! that customer. One address is the default; it moves to the oldest remaining address when deleted and the last
//! address cannot be deleted.
// @aidlc-unit shop-admin
// @aidlc-story US-SADM-004
// @aidlc-story US-SADM-address-city-district
// @aidlc-adr ADR-shop-admin-customer-write-service

use std::collections::BTreeMap;

use gp247_core::kernel::{Locale, UlidIdGenerator};
use laravel::db::{self, col, values};
use serde::Serialize;

use super::context::WriteOutcome;
use super::customer::{
    ADDRESSES, CustomerRecord, CustomerUpdated, TABLE, checked_address, field_set_for, lock_customer, unknown_country,
};
use crate::shop_address::domain::field::Context;
use crate::shop_address::domain::resolution::{AddressInput, META_COLUMN};
use crate::shop_admin::domain::customer_fields::{NAME_MAX, is_phone};
use crate::shop_admin::domain::problems::{CatalogProblem, CatalogRule, Problems, optional_text, required_text};

/// An address of the book.
#[derive(Clone, PartialEq, Eq, Serialize, db::FromRow)]
#[serde(rename_all = "camelCase")]
pub struct AddressRow {
    /// Id.
    pub id: String,
    /// First name.
    pub first_name: String,
    /// Last name.
    pub last_name: Option<String>,
    /// Phonetic first name.
    pub first_name_kana: Option<String>,
    /// Phonetic last name.
    pub last_name_kana: Option<String>,
    /// Phone number.
    pub phone: Option<String>,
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

impl std::fmt::Debug for AddressRow {
    /// Names the address by id only: a log line must never carry personal data.
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("AddressRow")
            .field("id", &self.id)
            .finish_non_exhaustive()
    }
}

impl AddressRow {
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

/// Columns read for an address.
const SELECT: [&str; 15] = [
    "id",
    "first_name",
    "last_name",
    "first_name_kana",
    "last_name_kana",
    "phone",
    "postcode",
    "city",
    "district",
    "ward",
    "address1",
    "address2",
    "address3",
    "country",
    "address_meta",
];

/// The addresses of `customer`, oldest first (ids are time-ordered).
///
/// # Errors
///
/// Database failures.
pub async fn list(customer: &CustomerRecord) -> laravel::Result<Vec<AddressRow>> {
    db::table(ADDRESSES)
        .select(SELECT)
        .filter(col("customer_id").eq(customer.id.clone()))
        .order_by(col("id").asc())
        .get::<AddressRow>()
        .await
}

/// Address `id` of `customer`.
///
/// # Errors
///
/// Database failures.
pub async fn find(customer: &CustomerRecord, id: &str) -> laravel::Result<Option<AddressRow>> {
    db::table(ADDRESSES)
        .select(SELECT)
        .filter(col("customer_id").eq(customer.id.clone()) & col("id").eq(id.to_string()))
        .first::<AddressRow>()
        .await
}

/// An address as the book's form submits it.
///
/// AI-DLC: unit shop-admin · story US-SADM-004
#[derive(Clone)]
pub struct AddressSave {
    /// First name.
    pub first_name: String,
    /// Last name.
    pub last_name: String,
    /// Phonetic first and last name; `None` leaves the stored ones.
    pub kana: Option<(String, String)>,
    /// Phone number.
    pub phone: String,
    /// Whether the customer typed it (an administrator otherwise).
    pub by_shopper: bool,
    /// Address block: field => typed value, plus `<field>_code`.
    pub address: AddressInput,
    /// Language of the messages the address checks word.
    pub locale: Locale,
}

impl std::fmt::Debug for AddressSave {
    /// Prints no field: every one of them is personal data.
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.debug_struct("AddressSave").finish_non_exhaustive()
    }
}

/// Refusal when the customer was deleted while the request was on its way.
fn customer_gone() -> Vec<CatalogProblem> {
    vec![CatalogProblem::new("id", CatalogRule::Unknown)]
}

/// Most addresses a customer may add to their own book; those who have more keep and change them, and administrators are not
/// limited.
pub const BOOK_MAX: usize = 50;

/// Adds (`id` = `None`) or changes an address of `customer`, who was loaded within the caller's stores.
///
/// # Errors
///
/// Outer: database or container failures. Inner: every refused field; an address of another customer is refused
/// on `id`.
///
/// AI-DLC: unit shop-admin · story US-SADM-004
pub async fn save(
    customer: &CustomerRecord,
    id: Option<&str>,
    input: &AddressSave,
) -> laravel::Result<WriteOutcome<String>> {
    let stored = match id {
        Some(id) => match find(customer, id).await? {
            Some(row) => Some(row),
            None => return Ok(Err(vec![CatalogProblem::new("id", CatalogRule::Unknown)])),
        },
        None => None,
    };
    let store = gp247_core::kernel::StoreId::parse(&customer.store_id)?;
    let set = field_set_for(&store).await?;
    let mut problems = Problems::new();
    let first_name = problems.take("first_name", required_text(&input.first_name, NAME_MAX));
    let last_name = if set.last_name.show {
        let checked = if set.last_name.required {
            required_text(&input.last_name, NAME_MAX)
        } else {
            optional_text(&input.last_name, NAME_MAX)
        };
        problems.take("last_name", checked)
    } else {
        Some(
            stored
                .as_ref()
                .and_then(|row| row.last_name.clone())
                .unwrap_or_default(),
        )
    };
    let phone = if set.phone.show {
        let phone = input.phone.trim();
        let checked = if phone.is_empty() && set.phone.required {
            Err(CatalogRule::Required)
        } else if phone.is_empty() || is_phone(phone) {
            Ok(phone.to_string())
        } else {
            Err(CatalogRule::NotAllowed)
        };
        problems.take("phone", checked)
    } else {
        Some(stored.as_ref().and_then(|row| row.phone.clone()).unwrap_or_default())
    };
    let typed_kana = input.kana.as_ref().filter(|_| set.name_kana.show);
    let mut kana = |field: &'static str, pick: fn(&(String, String)) -> &String, old: Option<String>| match typed_kana {
        Some(typed) => problems.take(
            field,
            if set.name_kana.required {
                required_text(pick(typed), NAME_MAX)
            } else {
                optional_text(pick(typed), NAME_MAX)
            },
        ),
        None => Some(old.unwrap_or_default()),
    };
    let first_kana = kana(
        "first_name_kana",
        |typed| &typed.0,
        stored.as_ref().and_then(|row| row.first_name_kana.clone()),
    );
    let last_kana = kana(
        "last_name_kana",
        |typed| &typed.1,
        stored.as_ref().and_then(|row| row.last_name_kana.clone()),
    );
    let mut problems = problems.into_vec();
    let current = stored.as_ref().map(AddressRow::address);
    let address = checked_address(
        &store,
        &input.locale,
        Context::AddressBook,
        &input.address,
        current.as_ref(),
    )
    .await?
    .map_err(|found| problems.extend(found))
    .ok();
    let (Some(first_name), Some(last_name), Some(first_kana), Some(last_kana), Some(phone), Some(address), true) = (
        first_name,
        last_name,
        first_kana,
        last_kana,
        phone,
        address,
        problems.is_empty(),
    ) else {
        return Ok(Err(problems));
    };
    let mut columns: BTreeMap<String, Option<String>> = current
        .unwrap_or_default()
        .into_iter()
        .map(|(name, value)| (name, Some(value).filter(|value| !value.is_empty())))
        .collect();
    columns.insert(
        META_COLUMN.to_string(),
        stored.as_ref().and_then(|row| row.address_meta.clone()),
    );
    columns.extend(address);
    let column = |name: &str| columns.get(name).and_then(|value| value.as_deref());
    db::transaction(async |_| {
        // WHY: holding the customer's row makes this write and a deletion of the customer wait for each other, so
        // no address is ever added to a customer that is gone.
        if lock_customer(&customer.id).await?.is_none() {
            return Ok(Err(customer_gone()));
        }
        if stored.is_none() && input.by_shopper && book_size(&customer.id).await? >= BOOK_MAX {
            let full = CatalogRule::BookFull { max: BOOK_MAX };
            return Ok(Err(vec![CatalogProblem::new("first_name", full)]));
        }
        let now = laravel::now();
        let id = match &stored {
            Some(row) => {
                db::table(ADDRESSES)
                    .filter(col("id").eq(row.id.clone()) & col("customer_id").eq(customer.id.clone()))
                    .update(values! {
                        first_name: first_name.as_str(), last_name: blank_to_null(&last_name), phone: blank_to_null(&phone),
                        first_name_kana: blank_to_null(&first_kana), last_name_kana: blank_to_null(&last_kana),
                        postcode: column("postcode"), city: column("city"), district: column("district"),
                        ward: column("ward"), address1: column("address1"), address2: column("address2"),
                        address3: column("address3"), country: column("country"), address_meta: column(META_COLUMN),
                        updated_at: now,
                    })
                    .await?;
                row.id.clone()
            }
            None => {
                let id = String::from(UlidIdGenerator.next("CAD")?);
                db::table(ADDRESSES)
                    .insert(values! {
                        id: id.as_str(), customer_id: customer.id.as_str(), first_name: first_name.as_str(),
                        last_name: blank_to_null(&last_name), phone: blank_to_null(&phone),
                        first_name_kana: blank_to_null(&first_kana), last_name_kana: blank_to_null(&last_kana),
                        postcode: column("postcode"), city: column("city"), district: column("district"),
                        ward: column("ward"), address1: column("address1"), address2: column("address2"),
                        address3: column("address3"), country: column("country").or(unknown_country(input.by_shopper)),
                        address_meta: column(META_COLUMN), created_at: now.clone(), updated_at: now,
                    })
                    .await?;
                id
            }
        };
        Ok(Ok(id))
    })
    .await
}

/// Addresses customer `id` keeps.
async fn book_size(id: &str) -> laravel::Result<usize> {
    let kept = db::table(ADDRESSES).filter(col("customer_id").eq(id)).count().await?;
    Ok(usize::try_from(kept).unwrap_or(usize::MAX))
}

/// `text`, or `None` when it is blank (stored as `NULL`).
fn blank_to_null(text: &str) -> Option<&str> {
    Some(text).filter(|text| !text.is_empty())
}

/// Makes address `id` the default address of `customer`.
///
/// # Errors
///
/// Outer: database failures. Inner: an address of another customer is refused on `id`.
///
/// AI-DLC: unit shop-admin · story US-SADM-004
pub async fn set_default(customer: &CustomerRecord, id: &str) -> laravel::Result<WriteOutcome<()>> {
    db::transaction(async |_| {
        if lock_customer(&customer.id).await?.is_none() || find(customer, id).await?.is_none() {
            return Ok(Err(customer_gone()));
        }
        point_default_at(customer, id).await?;
        Ok(Ok(()))
    })
    .await
}

/// Stores `address` as the customer's default and tells listeners the field changed.
async fn point_default_at(customer: &CustomerRecord, address: &str) -> laravel::Result<()> {
    db::table(TABLE)
        .filter(col("id").eq(customer.id.clone()))
        .update(values! { address_id: address, updated_at: laravel::now() })
        .await?;
    CustomerUpdated {
        id: customer.id.clone(),
        fields: vec!["address_id".to_string()],
        status: customer.status,
    }
    .dispatch()
    .await
}

/// Deletes address `id` of `customer`. The last address is kept; deleting the default one makes the oldest
/// remaining address the default.
///
/// # Errors
///
/// Outer: database failures. Inner: the last address, or an address of another customer, refused on `id`.
///
/// AI-DLC: unit shop-admin · story US-SADM-004
pub async fn delete(customer: &CustomerRecord, id: &str) -> laravel::Result<WriteOutcome<()>> {
    let outcome = db::transaction(async |_| {
        let customer_id = customer.id.as_str();
        // WHY: the default is read under the lock, not from the copy loaded before the transaction.
        let Some(default_now) = lock_customer(customer_id).await? else {
            return Ok(Err(customer_gone()));
        };
        let ids: Vec<(String,)> = db::query!(
            "SELECT id FROM gp247_shop_customer_address WHERE customer_id = {customer_id}::text ORDER BY id FOR UPDATE"
        )
        .select_as()
        .await?;
        if !ids.iter().any(|row| row.0 == id) {
            return Ok(Err(vec![CatalogProblem::new("id", CatalogRule::Unknown)]));
        }
        if ids.len() <= 1 {
            return Ok(Err(vec![CatalogProblem::new(
                "id",
                CatalogRule::Explained {
                    key: "admin.customer.address_last",
                    count: None,
                },
            )]));
        }
        db::table(ADDRESSES)
            .filter(col("id").eq(id.to_string()) & col("customer_id").eq(customer.id.clone()))
            .delete()
            .await?;
        if default_now == id
            && let Some(next) = ids.iter().map(|row| row.0.as_str()).find(|other| *other != id)
        {
            point_default_at(customer, next).await?;
        }
        Ok(Ok(()))
    })
    .await?;
    Ok(outcome)
}
