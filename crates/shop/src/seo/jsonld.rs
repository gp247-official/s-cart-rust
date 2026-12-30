//! Facts of a product page for its JSON-LD Product block (built by the front's SEO): the price and currency the
//! shopper sees (PHP mixed a base price with the session currency — Logical Design seo §21 #12), stock, identifiers
//! of exactly the right length and the end of a promotion that is setting the price.
// @aidlc-unit seo
// @aidlc-story US-SEO-005
// @aidlc-adr ADR-seo-head-resolution

use gp247_front::seo::application::head::absolute;
use gp247_front::seo::domain::jsonld::ProductFacts;
use laravel::db;

use crate::storefront::application::catalog_read::ProductCard;

/// Identifiers and promotion end of a product.
#[derive(Debug, Default, db::FromRow)]
struct Identifiers {
    upc: String,
    ean: String,
    jan: String,
    mpn: String,
    until: String,
}

/// The facts of `card` shown in `currency` (one query for identifiers and the promotion end).
///
/// # Errors
///
/// Database failures.
///
/// AI-DLC: unit seo · story US-SEO-005
pub async fn product_facts(card: &ProductCard, images: &[String], currency: &str) -> laravel::Result<ProductFacts> {
    let id = card.id.as_str();
    let ids = db::query!(
        "SELECT COALESCE(p.upc, '') AS upc, COALESCE(p.ean, '') AS ean, COALESCE(p.jan, '') AS jan,
                COALESCE(p.mpn, '') AS mpn, COALESCE(to_char(pr.date_end, 'YYYY-MM-DD'), '') AS until
         FROM gp247_shop_product p
         LEFT JOIN gp247_shop_product_promotion pr ON pr.product_id = p.id AND pr.status_promotion = 1
         WHERE p.id = {id}
         LIMIT 1"
    )
    .select_as::<Identifiers>()
    .await?
    .into_iter()
    .next()
    .unwrap_or_default();
    let image = images
        .first()
        .map(String::as_str)
        .or(Some(card.image_url.as_str()))
        .and_then(absolute);
    Ok(ProductFacts {
        name: card.name.clone(),
        url: String::new(),
        price: card.price_final.clone(),
        currency: currency.to_string(),
        in_stock: card.allow_sale,
        image,
        description: Some(card.description.clone()),
        sku: Some(card.sku.clone()),
        brand: card.brand.as_ref().map(|brand| brand.name.clone()),
        upc: Some(ids.upc),
        ean: Some(if ids.ean.trim().is_empty() { ids.jan } else { ids.ean }),
        mpn: Some(ids.mpn),
        price_valid_until: card
            .price_old
            .as_ref()
            .map(|_| ids.until)
            .filter(|until| !until.is_empty()),
    })
}
