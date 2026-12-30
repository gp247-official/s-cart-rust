//! The one gateway that turns a product line into a [`ShippingItem`], shared by quoting and booking (S-Cart PHP
//! `ShippingItemFactory::fromProduct`): units converted, digital goods dropped, bundles weighed from their parts,
//! identification filled, then the item resolvers plugins registered get a chance to add carrier data.
// @aidlc-unit shop-shipping
// @aidlc-story US-shop-shipping-product-profile
// @aidlc-adr ADR-shop-shipping-capability-provider-contract

use std::collections::BTreeMap;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::Arc;

use gp247_core::kernel::money::round_half_away;
use laravel::config::Config;
use laravel::db;
use laravel::numeric::Decimal;

use crate::shop_shipping::contract::{Money, ShippingItem};
use crate::shop_shipping::domain::item::{
    KIND_BUILD, barcode, bundle_weight, is_shipped, parse_options, part_quantity, unit_weight, variant,
};
use crate::shop_shipping::domain::tracking::log_text;
use crate::shop_shipping::domain::units::{to_cm, to_grams};

/// Facts of a product a resolver may read.
///
/// AI-DLC: unit shop-shipping · story US-shop-shipping-product-profile
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProductFacts {
    /// Id.
    pub id: String,
    /// SKU.
    pub sku: String,
    /// Kind (0 single, 1 bundle, 2 group).
    pub kind: i32,
    /// Product type (`physical`, `download`…).
    pub product_type: String,
}

/// Adds carrier data to a shipping item (S-Cart PHP `shipping_item_resolvers`). Registered from a crate's `config`
/// hook with [`register_item_resolver`]; a failing or panicking resolver is skipped and the item goes on unchanged.
///
/// AI-DLC: unit shop-shipping · story US-shop-shipping-product-profile
pub trait ShippingItemResolver: Send + Sync {
    /// The item with extra data.
    ///
    /// # Errors
    ///
    /// Any failure: the item is kept as it was.
    fn resolve(&self, item: ShippingItem, product: &ProductFacts) -> Result<ShippingItem, String>;
}

/// The resolvers registered at boot, in order.
///
/// AI-DLC: unit shop-shipping · story US-shop-shipping-product-profile
#[derive(Clone, Default)]
pub struct ItemResolvers(pub Vec<Arc<dyn ShippingItemResolver>>);

/// Registers `resolver` (from a crate's `config` hook).
///
/// AI-DLC: unit shop-shipping · story US-shop-shipping-product-profile
pub fn register_item_resolver(config: &mut Config, resolver: Arc<dyn ShippingItemResolver>) {
    if config.get::<ItemResolvers>().is_none() {
        config.set(ItemResolvers::default());
    }
    if let Some(resolvers) = config.get_mut::<ItemResolvers>() {
        resolvers.0.push(resolver);
    }
}

/// `item` passed through every resolver; a failure or a panic is logged and skipped.
fn resolve(item: ShippingItem, product: &ProductFacts, resolvers: &ItemResolvers) -> ShippingItem {
    resolvers.0.iter().fold(item, |current, resolver| {
        let attempt = catch_unwind(AssertUnwindSafe(|| resolver.resolve(current.clone(), product)));
        match attempt {
            Ok(Ok(resolved)) => resolved,
            Ok(Err(error)) => {
                let error = log_text(&error);
                tracing::warn!(product = %product.id, error = error.as_str(), "shipping item resolver failed; item kept");
                current
            }
            Err(_) => {
                tracing::warn!(product = %product.id, "shipping item resolver panicked; item kept");
                current
            }
        }
    })
}

/// A product row with the fields the shipping profile reads.
#[derive(Debug, Clone, db::FromRow)]
struct ProductRow {
    id: String,
    sku: String,
    upc: Option<String>,
    ean: Option<String>,
    jan: Option<String>,
    isbn: Option<String>,
    mpn: Option<String>,
    image: Option<String>,
    brand_id: Option<String>,
    weight_class: Option<String>,
    weight: Option<Decimal>,
    length_class: Option<String>,
    length: Option<Decimal>,
    width: Option<Decimal>,
    height: Option<Decimal>,
    kind: Option<i16>,
    product_type: Option<String>,
}

/// One line to ship: product, quantity, chosen options (JSON), value of one unit, display name.
///
/// AI-DLC: unit shop-shipping · story US-shop-shipping-product-profile
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProductLine {
    /// Product id.
    pub product_id: String,
    /// Quantity; a fraction (2.5 kg of rice) ships as one piece weighing and worth the whole line.
    pub qty: Decimal,
    /// Chosen options, `{"group id": "label__price"}`.
    pub options: String,
    /// Value of one unit.
    pub unit_value: Money,
    /// Name on the line (blank = product name).
    pub name: String,
}

/// Text of a decimal column, empty when null.
fn text(value: Option<&Decimal>) -> String {
    value.map(ToString::to_string).unwrap_or_default()
}

/// Image path as a URL: absolute URLs as they are, stored paths under the site root.
fn image_url(path: Option<&str>) -> String {
    let path = path.map(str::trim).unwrap_or_default();
    if path.is_empty() || path.starts_with("http://") || path.starts_with("https://") || path.starts_with('/') {
        path.to_string()
    } else {
        format!("/{path}")
    }
}

/// The shipping item of `line`, `None` for a product that does not exist or does not ship.
///
/// # Errors
///
/// Database or container failures.
///
/// AI-DLC: unit shop-shipping · story US-shop-shipping-product-profile
pub async fn from_product(
    line: &ProductLine,
    locale: &str,
    default_grams: u32,
) -> laravel::Result<Option<ShippingItem>> {
    let id = line.product_id.as_str();
    let rows: Vec<ProductRow> = db::query!(
        "SELECT id, sku, upc, ean, jan, isbn, mpn, image, brand_id, weight_class, weight, length_class, length, width, height, kind, product_type FROM gp247_shop_product WHERE id = {id}"
    )
    .select_as()
    .await?;
    let Some(product) = rows.into_iter().next() else {
        return Ok(None);
    };
    let product_type = product.product_type.clone().unwrap_or_default();
    if !is_shipped(&product_type) {
        return Ok(None);
    }
    let kind = i32::from(product.kind.unwrap_or(0));
    let own = to_grams(
        &text(product.weight.as_ref()),
        product.weight_class.as_deref().unwrap_or_default(),
    );
    let bundle = if own == 0 && kind == KIND_BUILD {
        Some(bundle_grams(id, default_grams).await?)
    } else {
        None
    };
    let length_class = product.length_class.as_deref().unwrap_or_default();
    let name = if line.name.trim().is_empty() {
        product_name(id, locale).await?.unwrap_or_else(|| product.sku.clone())
    } else {
        line.name.clone()
    };
    let pieces = pieces_of(&line.qty, unit_weight(own, bundle, default_grams), &line.unit_value);
    let item = ShippingItem {
        name,
        qty: pieces.0,
        weight_grams: pieces.1,
        unit_value: pieces.2,
        sku: product.sku.clone(),
        length_cm: to_cm(&text(product.length.as_ref()), length_class),
        width_cm: to_cm(&text(product.width.as_ref()), length_class),
        height_cm: to_cm(&text(product.height.as_ref()), length_class),
        product_id: product.id.clone(),
        variant: variant(&parse_options(&line.options), &group_names().await?),
        barcode: barcode(
            product.ean.as_deref().unwrap_or_default(),
            product.upc.as_deref().unwrap_or_default(),
            product.jan.as_deref().unwrap_or_default(),
            product.isbn.as_deref().unwrap_or_default(),
        ),
        mpn: product.mpn.clone().unwrap_or_default(),
        brand: brand_name(product.brand_id.as_deref()).await?,
        category: category_name(id, locale).await?,
        image_url: image_url(product.image.as_deref()),
        meta: Default::default(),
    };
    let facts = ProductFacts {
        id: product.id,
        sku: product.sku,
        kind,
        product_type,
    };
    let resolvers = laravel::resolve::<ItemResolvers>()
        .await
        .map(|r| (*r).clone())
        .unwrap_or_default();
    Ok(Some(resolve(item, &facts, &resolvers)))
}

/// Pieces, grams and value of one piece of a line of `qty` units: whole quantities as they are, a fraction as one piece.
pub(super) fn pieces_of(qty: &Decimal, grams: u32, value: &Money) -> (u32, u32, Money) {
    let whole = qty.normalized();
    if whole.is_integer() {
        let count = whole.to_i64().and_then(|count| u32::try_from(count).ok()).unwrap_or(1);
        return (count.max(1), grams, value.clone());
    }
    let weight = round_half_away(&(Decimal::from(grams) * qty), 0);
    let weight = weight
        .to_i64()
        .and_then(|grams| u32::try_from(grams).ok())
        .unwrap_or(u32::MAX);
    let worth = round_half_away(&(value.amount.clone() * qty), 2).normalized();
    (1, weight, Money::new(worth, &value.currency))
}

/// Weight of one bundle from its parts (a part without weight counts the store default).
async fn bundle_grams(build_id: &str, default_grams: u32) -> laravel::Result<u32> {
    let parts: Vec<(Option<String>, Option<Decimal>, Decimal)> = db::query!(
        "SELECT p.weight_class, p.weight, b.quantity FROM gp247_shop_product_build b JOIN gp247_shop_product p ON p.id = b.product_id WHERE b.build_id = {build_id} ORDER BY b.product_id"
    )
    .select_as()
    .await?;
    let weighed: Vec<(u32, u32)> = parts
        .iter()
        .map(|(class, weight, qty)| {
            (
                to_grams(&text(weight.as_ref()), class.as_deref().unwrap_or_default()),
                part_quantity(qty),
            )
        })
        .collect();
    Ok(bundle_weight(&weighed, default_grams))
}

/// Name of the product in `locale`, else any language.
async fn product_name(id: &str, locale: &str) -> laravel::Result<Option<String>> {
    let names: Vec<String> = db::query!(
        "SELECT name FROM gp247_shop_product_description WHERE product_id = {id} AND name <> '' ORDER BY (lang = {locale}::text) DESC, lang LIMIT 1"
    )
    .select_as()
    .await?;
    Ok(names.into_iter().next())
}

/// Name of the first category of the product in `locale`.
async fn category_name(id: &str, locale: &str) -> laravel::Result<String> {
    let names: Vec<String> = db::query!(
        "SELECT d.name FROM gp247_shop_product_category pc JOIN gp247_shop_category_description d ON d.category_id = pc.category_id WHERE pc.product_id = {id} ORDER BY pc.category_id, (d.lang = {locale}::text) DESC, d.lang LIMIT 1"
    )
    .select_as()
    .await?;
    Ok(names.into_iter().next().unwrap_or_default())
}

/// Name of the brand, empty when none.
async fn brand_name(brand_id: Option<&str>) -> laravel::Result<String> {
    let Some(brand_id) = brand_id.filter(|b| !b.is_empty() && *b != "0") else {
        return Ok(String::new());
    };
    let names: Vec<String> = db::query!("SELECT name FROM gp247_shop_brand WHERE id = {brand_id}")
        .select_as()
        .await?;
    Ok(names.into_iter().next().unwrap_or_default())
}

/// Attribute group names by id.
async fn group_names() -> laravel::Result<BTreeMap<String, String>> {
    let rows: Vec<(i32, String)> = db::query!("SELECT id, name FROM gp247_shop_attribute_group")
        .select_as()
        .await?;
    Ok(rows.into_iter().map(|(id, name)| (id.to_string(), name)).collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Tag;

    impl ShippingItemResolver for Tag {
        fn resolve(&self, mut item: ShippingItem, product: &ProductFacts) -> Result<ShippingItem, String> {
            item.meta
                .insert("hs".into(), serde_json::Value::String(product.sku.clone()));
            Ok(item)
        }
    }

    struct Refusing;

    impl ShippingItemResolver for Refusing {
        fn resolve(&self, _item: ShippingItem, _product: &ProductFacts) -> Result<ShippingItem, String> {
            Err("no code for this product".into())
        }
    }

    struct Broken;

    impl ShippingItemResolver for Broken {
        fn resolve(&self, _item: ShippingItem, _product: &ProductFacts) -> Result<ShippingItem, String> {
            panic!("broken resolver")
        }
    }

    fn item() -> ShippingItem {
        ShippingItem {
            name: "x".into(),
            qty: 1,
            weight_grams: 1,
            unit_value: Money::parse("1", "VND"),
            sku: "S".into(),
            length_cm: 0,
            width_cm: 0,
            height_cm: 0,
            product_id: "P".into(),
            variant: String::new(),
            barcode: String::new(),
            mpn: String::new(),
            brand: String::new(),
            category: String::new(),
            image_url: String::new(),
            meta: Default::default(),
        }
    }

    #[test]
    fn a_broken_resolver_is_skipped_and_the_next_runs() {
        let facts = ProductFacts {
            id: "P".into(),
            sku: "S".into(),
            kind: 0,
            product_type: "physical".into(),
        };
        let resolvers = ItemResolvers(vec![Arc::new(Refusing), Arc::new(Broken), Arc::new(Tag)]);
        let resolved = resolve(item(), &facts, &resolvers);
        assert_eq!(resolved.meta["hs"], "S");
    }

    #[test]
    fn a_fraction_ships_as_one_piece_with_the_weight_and_value_of_the_line() {
        let price = Money::parse("20000", "VND");
        assert_eq!(
            pieces_of(&"2.5".parse().unwrap(), 1000, &price),
            (1, 2500, Money::parse("50000", "VND"))
        );
        assert_eq!(
            pieces_of(&"3.00".parse().unwrap(), 200, &price),
            (3, 200, price.clone())
        );
    }

    #[test]
    fn image_paths_become_urls() {
        assert_eq!(image_url(Some("data/p.jpg")), "/data/p.jpg");
        assert_eq!(image_url(Some("https://cdn.test/p.jpg")), "https://cdn.test/p.jpg");
        assert_eq!(image_url(None), "");
    }
}
