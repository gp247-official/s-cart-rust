//! Products and categories.
// @aidlc-unit plugin-mcp-server
// @aidlc-story US-plugin-mcp-server-catalog-read

use gp247_shop::storefront::application::product_search::{KeywordMatch, SearchMode, members_condition, resolve};
use laravel::db::{self, col};
use laravel::numeric::Decimal;
use serde_json::{Value, json};

use super::{Told, number, paged};
use crate::plugin_mcp_server::application::caller::Caller;
use crate::plugin_mcp_server::application::plain::{LONG, plain};
use crate::plugin_mcp_server::domain::arguments::{Arguments, Refusal};

/// Columns products are ordered by.
pub const SORTS: [&str; 5] = ["created_at", "price", "stock", "sku", "sold"];
/// Most categories told.
const CATEGORIES: u64 = 1000;
const TABLE: &str = "gp247_shop_product";

/// A product of a list.
#[derive(Debug, db::FromRow)]
struct Product {
    id: String,
    sku: String,
    alias: String,
    name: Option<String>,
    price: Option<Decimal>,
    stock: Option<Decimal>,
    sold: Option<Decimal>,
    status: i16,
    kind: Option<i16>,
    store_id: String,
}

impl Product {
    fn told(self) -> Value {
        json!({
            "id": self.id,
            "sku": self.sku,
            "name": self.name.as_deref().unwrap_or(&self.alias),
            "alias": self.alias,
            "price": number(self.price.as_ref()),
            "stock": number(self.stock.as_ref()),
            "sold": number(self.sold.as_ref()),
            "status": self.status,
            "kind": self.kind.unwrap_or(0),
            "store_id": self.store_id,
        })
    }
}

/// The products of the caller's store, named in their language.
fn products(caller: &Caller) -> db::Builder {
    let locale = caller.locale.clone();
    let rows = db::table(TABLE)
        .select([
            "id", "sku", "alias", "price", "stock", "sold", "status", "kind", "store_id",
        ])
        .add_select([db::raw!(
            "(SELECT NULLIF(d.name, '') FROM gp247_shop_product_description d
              WHERE d.product_id = gp247_shop_product.id ORDER BY (d.lang = {locale}) DESC, d.lang LIMIT 1)"
        )
        .alias("name")]);
    match caller.only_store() {
        Some(store) => rows.filter(col("store_id").eq(store.as_str())),
        None => rows,
    }
}

/// Products matching what was asked.
///
/// # Errors
///
/// A parameter that cannot be meant; database failures.
///
/// AI-DLC: unit plugin-mcp-server · story US-plugin-mcp-server-catalog-read
pub async fn search(caller: &Caller, sent: &Arguments) -> Told {
    let (page, size) = sent.page()?;
    let sort = sent.choice("sort", &SORTS)?.unwrap_or("created_at");
    let rising = sent.choice("direction", &["asc", "desc"])? == Some("asc");
    let mut rows = products(caller);
    if let Some(keyword) = sent.text("keyword", 100)? {
        rows = match resolve(&keyword).await? {
            KeywordMatch::NoKeyword => rows,
            KeywordMatch::Nothing => rows.filter(db::raw!("1 = 0")),
            KeywordMatch::Terms(terms) => rows.filter(members_condition(&terms, SearchMode::Admin, &caller.locale)),
            KeywordMatch::Like(pattern) => rows.filter(db::raw!(
                "(sku ILIKE {pattern} ESCAPE '!' OR alias ILIKE {pattern} ESCAPE '!' OR EXISTS (
                      SELECT 1 FROM gp247_shop_product_description d
                      WHERE d.product_id = gp247_shop_product.id AND d.name ILIKE {pattern} ESCAPE '!'))"
            )),
        };
    }
    if let Some(category) = sent.text("category_id", 64)? {
        rows = rows.filter(db::raw!(
            "EXISTS (SELECT 1 FROM gp247_shop_product_category c
                     WHERE c.product_id = gp247_shop_product.id AND c.category_id = {category})"
        ));
    }
    if let Some(status) = sent.whole("status", 0, 1)? {
        rows = rows.filter(col("status").eq(status));
    }
    // WHY: a number nobody filled in is told as zero, so it is sorted as zero.
    let column = match sort {
        "price" => db::Expr::from(db::raw!("COALESCE(price, 0)")),
        "stock" => db::Expr::from(db::raw!("COALESCE(stock, 0)")),
        "sold" => db::Expr::from(db::raw!("COALESCE(sold, 0)")),
        column => col(column),
    };
    let order = if rising { column.asc() } else { column.desc() };
    let found = rows
        .order_by(order)
        .order_by(col("id").asc())
        .paginate::<Product>(size)
        .page(page)
        .await?;
    Ok(paged(found, Product::told))
}

/// Active products running low.
///
/// # Errors
///
/// A parameter that cannot be meant; database failures.
///
/// AI-DLC: unit plugin-mcp-server · story US-plugin-mcp-server-catalog-read
pub async fn low_stock(caller: &Caller, sent: &Arguments) -> Told {
    let (page, size) = sent.page()?;
    let threshold = sent
        .whole("threshold", 0, 1_000_000)?
        .unwrap_or_else(|| caller.settings.low_stock());
    let found = products(caller)
        .filter(db::raw!("COALESCE(stock, 0) <= {threshold}"))
        .filter(col("status").eq(1))
        .order_by(db::Expr::from(db::raw!("COALESCE(stock, 0)")).asc())
        .order_by(col("id").asc())
        .paginate::<Product>(size)
        .page(page)
        .await?;
    let mut told = paged(found, Product::told);
    told["threshold"] = json!(threshold);
    Ok(told)
}

/// What one product has besides what a list tells.
#[derive(Debug, db::FromRow)]
struct Details {
    minimum: Option<Decimal>,
    weight: Option<Decimal>,
    date_available: Option<String>,
    description: Option<String>,
    content: Option<String>,
    promotion: Option<Decimal>,
    promotion_start: Option<String>,
    promotion_end: Option<String>,
}

/// One product.
///
/// # Errors
///
/// It is not there for the account; database failures.
///
/// AI-DLC: unit plugin-mcp-server · story US-plugin-mcp-server-catalog-read
pub async fn get(caller: &Caller, sent: &Arguments) -> Told {
    let id = sent.needed("product_id", 64)?;
    let product: Option<Product> = products(caller).filter(col("id").eq(id.as_str())).first().await?;
    let Some(product) = product else {
        return Err(Refusal::not_found().into());
    };
    let locale = caller.locale.as_str();
    let details = db::query!(
        "SELECT p.minimum, p.weight, p.date_available::text AS date_available, d.description, d.content,
                o.price_promotion AS promotion, to_char(o.date_start, 'YYYY-MM-DD HH24:MI:SS') AS promotion_start,
                to_char(o.date_end, 'YYYY-MM-DD HH24:MI:SS') AS promotion_end
         FROM gp247_shop_product p
         LEFT JOIN LATERAL (SELECT description, content FROM gp247_shop_product_description
                            WHERE product_id = p.id ORDER BY (lang = {locale}) DESC, lang LIMIT 1) d ON true
         LEFT JOIN gp247_shop_product_promotion o ON o.product_id = p.id AND o.status_promotion = 1
         WHERE p.id = {id}"
    )
    .select_as::<Details>()
    .await?;
    let categories =
        db::query!("SELECT category_id FROM gp247_shop_product_category WHERE product_id = {id} ORDER BY category_id")
            .select_as::<String>()
            .await?;
    let mut told = product.told();
    told["category_ids"] = json!(categories);
    if let Some(details) = details.into_iter().next() {
        told["minimum"] = number(details.minimum.as_ref());
        told["weight"] = number(details.weight.as_ref());
        told["date_available"] = json!(details.date_available);
        told["promotion"] = match &details.promotion {
            Some(price) => json!({
                "price": number(Some(price)),
                "start": details.promotion_start,
                "end": details.promotion_end,
            }),
            None => Value::Null,
        };
        told["untrusted_text"] = json!({
            "description": plain(details.description.as_deref().unwrap_or_default(), LONG),
            "content": plain(details.content.as_deref().unwrap_or_default(), LONG),
        });
    }
    Ok(told)
}

/// A category.
#[derive(Debug, db::FromRow)]
struct Category {
    id: String,
    alias: String,
    name: Option<String>,
    parent: Option<String>,
    status: i16,
    sort: i32,
    store_id: String,
}

/// Every category, parents by parents.
///
/// # Errors
///
/// Database failures.
///
/// AI-DLC: unit plugin-mcp-server · story US-plugin-mcp-server-catalog-read
pub async fn categories(caller: &Caller) -> Told {
    let locale = caller.locale.clone();
    let mut rows = db::table("gp247_shop_category")
        .select(["id", "alias", "parent", "status", "sort", "store_id"])
        .add_select([db::raw!(
            "(SELECT NULLIF(d.name, '') FROM gp247_shop_category_description d
              WHERE d.category_id = gp247_shop_category.id ORDER BY (d.lang = {locale}) DESC, d.lang LIMIT 1)"
        )
        .alias("name")]);
    if let Some(store) = caller.only_store() {
        rows = rows.filter(col("store_id").eq(store.as_str()));
    }
    let found: Vec<Category> = rows
        .order_by(col("parent").asc())
        .order_by(col("sort").asc())
        .order_by(col("id").asc())
        .limit(CATEGORIES + 1)
        .get()
        .await?;
    let most = usize::try_from(CATEGORIES).unwrap_or(usize::MAX);
    let truncated = found.len() > most;
    let items: Vec<Value> = found
        .into_iter()
        .take(most)
        .map(|category| {
            json!({
                "id": category.id,
                "name": category.name.as_deref().unwrap_or(&category.alias),
                "alias": category.alias,
                "parent": category.parent.as_deref().unwrap_or("0"),
                "status": category.status,
                "sort": category.sort,
                "store_id": category.store_id,
            })
        })
        .collect();
    Ok(json!({ "items": items, "truncated": truncated }))
}
