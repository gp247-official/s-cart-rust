//! Customers.
// @aidlc-unit plugin-mcp-server
// @aidlc-story US-plugin-mcp-server-customer-read

use gp247_shop::shop_admin::domain::order::status::DONE;
use laravel::db::{self, col};
use laravel::numeric::Decimal;
use serde_json::{Value, json};

use super::{Told, number, paged};
use crate::plugin_mcp_server::application::caller::Caller;
use crate::plugin_mcp_server::application::plain::plain;
use crate::plugin_mcp_server::domain::arguments::{Arguments, Refusal};
use crate::plugin_mcp_server::domain::mask::Mask;

/// A customer.
#[derive(Debug, db::FromRow)]
struct Customer {
    id: String,
    first_name: String,
    last_name: Option<String>,
    email: Option<String>,
    phone: Option<String>,
    address1: Option<String>,
    address2: Option<String>,
    address3: Option<String>,
    postcode: Option<String>,
    ward: Option<String>,
    city: Option<String>,
    district: Option<String>,
    country: Option<String>,
    company: Option<String>,
    status: i16,
    store_id: String,
    created: Option<String>,
}

impl Customer {
    fn told(&self, mask: Mask) -> Value {
        let name = format!("{} {}", self.first_name, self.last_name.as_deref().unwrap_or_default());
        json!({
            "id": self.id,
            "name": name.trim(),
            "email": mask.email(self.email.as_deref()),
            "status": self.status,
            "store_id": self.store_id,
            "created_at": self.created,
        })
    }
}

/// The customers of the caller's store.
fn customers(caller: &Caller) -> db::Builder {
    let rows = db::table("gp247_shop_customer")
        .select([
            "id",
            "first_name",
            "last_name",
            "email",
            "phone",
            "address1",
            "address2",
            "address3",
            "postcode",
            "ward",
            "city",
            "district",
            "country",
            "company",
            "status",
            "store_id",
        ])
        .add_select([db::raw!("to_char(created_at, 'YYYY-MM-DD HH24:MI:SS')").alias("created")]);
    match caller.only_store() {
        Some(store) => rows.filter(col("store_id").eq(store.as_str())),
        None => rows,
    }
}

/// Customers by name, or by their whole e-mail address or phone number.
///
/// # Errors
///
/// A parameter that cannot be meant; database failures.
///
/// AI-DLC: unit plugin-mcp-server · story US-plugin-mcp-server-customer-read
pub async fn search(caller: &Caller, sent: &Arguments) -> Told {
    let (page, size) = sent.page()?;
    let mut rows = customers(caller);
    if let Some(keyword) = sent.text("keyword", 150)? {
        // WHY the whole address or number: a part of it that matches would tell an agent what was hidden from it.
        rows = rows.filter(
            db::Expr::from(db::raw!("lower(email)")).eq(keyword.to_lowercase())
                | col("phone").eq(keyword.as_str())
                | col("first_name").contains(&keyword)
                | col("last_name").contains(&keyword)
                | db::Expr::from(db::raw!("concat_ws(' ', first_name, last_name)")).contains(&keyword),
        );
    }
    let found = rows
        .order_by(col("created_at").desc())
        .order_by(col("id").asc())
        .paginate::<Customer>(size)
        .page(page)
        .await?;
    let mask = caller.mask();
    Ok(paged(found, |customer| customer.told(mask)))
}

/// One customer, with what they ordered.
///
/// # Errors
///
/// They are not there for the account; database failures.
///
/// AI-DLC: unit plugin-mcp-server · story US-plugin-mcp-server-customer-read
pub async fn get(caller: &Caller, sent: &Arguments) -> Told {
    let id = sent.needed("customer_id", 64)?;
    let customer: Option<Customer> = customers(caller).filter(col("id").eq(id.as_str())).first().await?;
    let Some(customer) = customer else {
        return Err(Refusal::not_found().into());
    };
    let store = caller.only_store();
    let store = store.as_ref().map(|store| store.as_str());
    let orders = db::query!(
        "SELECT COUNT(*) FROM gp247_shop_order
         WHERE customer_id = {id} AND ({store}::text IS NULL OR store_id = {store}::text)"
    )
    .scalar::<i64>()
    .await?;
    let spent = db::query!(
        "SELECT currency, SUM(COALESCE(total, 0)) FROM gp247_shop_order
         WHERE customer_id = {id} AND status = {DONE} AND ({store}::text IS NULL OR store_id = {store}::text)
         GROUP BY currency ORDER BY currency"
    )
    .select_as::<(String, Decimal)>()
    .await?;
    let mask = caller.mask();
    let mut told = customer.told(mask);
    told["phone"] = json!(mask.phone(customer.phone.as_deref()));
    told["address1"] = json!(mask.address(customer.address1.as_deref()));
    told["address2"] = json!(mask.address(customer.address2.as_deref()));
    told["address3"] = json!(mask.address(customer.address3.as_deref()));
    told["postcode"] = json!(mask.address(customer.postcode.as_deref()));
    told["ward"] = json!(customer.ward.unwrap_or_default());
    told["city"] = json!(customer.city.unwrap_or_default());
    told["district"] = json!(customer.district.unwrap_or_default());
    told["country"] = json!(customer.country.unwrap_or_default());
    told["company"] = json!(plain(customer.company.as_deref().unwrap_or_default(), 200));
    told["order_count"] = json!(orders.unwrap_or(0));
    told["spent_done_orders"] = spent
        .iter()
        .map(|(currency, amount)| json!({ "currency": currency, "amount": number(Some(amount)) }))
        .collect();
    Ok(told)
}
