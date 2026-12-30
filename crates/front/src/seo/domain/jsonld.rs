//! JSON-LD blocks (schema.org Organization, BreadcrumbList, Product / Offer, Article) built in one place (PHP
//! `SeoMeta::build*JsonLd`): fields only when they have a value; extensions add keys but never replace one.
//! Templates print each block with `tojson`, which escapes `<`, `>`, `&` and `'`.
// @aidlc-unit seo
// @aidlc-story US-SEO-005
// @aidlc-story US-SEO-jsonld-extenders
// @aidlc-adr ADR-seo-head-resolution

use serde_json::{Map, Value, json};

/// `@context` of every block.
pub const CONTEXT: &str = "https://schema.org";

/// One breadcrumb step.
///
/// AI-DLC: unit seo · story US-SEO-005
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Crumb {
    /// Label.
    pub name: String,
    /// Absolute URL; `None` for the current page.
    pub url: Option<String>,
}

/// Facts of a product page (prices are in the displayed currency, already formatted as decimal text).
///
/// AI-DLC: unit seo · story US-SEO-005
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ProductFacts {
    /// Name.
    pub name: String,
    /// Canonical URL.
    pub url: String,
    /// Price shown; blank when the shop hides its prices.
    pub price: String,
    /// Currency code of `price`.
    pub currency: String,
    /// Whether the product can be bought now.
    pub in_stock: bool,
    /// Absolute image URL.
    pub image: Option<String>,
    /// Plain description.
    pub description: Option<String>,
    /// Stock keeping unit.
    pub sku: Option<String>,
    /// Brand name.
    pub brand: Option<String>,
    /// UPC.
    pub upc: Option<String>,
    /// EAN, else JAN, as GTIN-13.
    pub ean: Option<String>,
    /// Manufacturer part number.
    pub mpn: Option<String>,
    /// `Y-m-d` end of the promotion when the price shown is the promotional one.
    pub price_valid_until: Option<String>,
}

/// An article (plugin content).
///
/// AI-DLC: unit seo · story US-SEO-005
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ArticleFacts {
    /// Headline.
    pub headline: String,
    /// Canonical URL.
    pub url: String,
    /// Description.
    pub description: Option<String>,
    /// Author's name; none → the publisher.
    pub author: Option<String>,
    /// Image URL.
    pub image: Option<String>,
    /// Publication date.
    pub date_published: Option<String>,
    /// Last change date.
    pub date_modified: Option<String>,
}

/// `value` trimmed, `None` when empty.
fn present(value: Option<&str>) -> Option<String> {
    value.map(str::trim).filter(|v| !v.is_empty()).map(str::to_string)
}

/// `Organization` of the store.
///
/// AI-DLC: unit seo · story US-SEO-005
pub fn organization(name: &str, url: &str, logo: Option<&str>) -> Map<String, Value> {
    let mut out = Map::new();
    out.insert("@context".into(), CONTEXT.into());
    out.insert("@type".into(), "Organization".into());
    out.insert("name".into(), name.into());
    out.insert("url".into(), url.into());
    if let Some(logo) = present(logo) {
        out.insert("logo".into(), logo.into());
    }
    out
}

/// `BreadcrumbList`; `None` without steps.
///
/// AI-DLC: unit seo · story US-SEO-005
pub fn breadcrumb(items: &[Crumb]) -> Option<Map<String, Value>> {
    if items.is_empty() {
        return None;
    }
    let list: Vec<Value> = items
        .iter()
        .enumerate()
        .map(|(index, crumb)| {
            let mut item = Map::new();
            item.insert("@type".into(), "ListItem".into());
            item.insert("position".into(), (index + 1).into());
            item.insert("name".into(), crumb.name.clone().into());
            if let Some(url) = present(crumb.url.as_deref()) {
                item.insert("item".into(), url.into());
            }
            Value::Object(item)
        })
        .collect();
    let mut out = Map::new();
    out.insert("@context".into(), CONTEXT.into());
    out.insert("@type".into(), "BreadcrumbList".into());
    out.insert("itemListElement".into(), list.into());
    Some(out)
}

/// GTIN of exactly `digits` digits.
fn gtin(value: Option<&str>, digits: usize) -> Option<String> {
    present(value).filter(|v| v.len() == digits && v.bytes().all(|b| b.is_ascii_digit()))
}

/// `Product` with its `Offer`.
///
/// AI-DLC: unit seo · story US-SEO-005
pub fn product(facts: &ProductFacts, rating: Option<Map<String, Value>>) -> Map<String, Value> {
    let mut offer = Map::new();
    offer.insert("@type".into(), "Offer".into());
    offer.insert("price".into(), facts.price.clone().into());
    offer.insert("priceCurrency".into(), facts.currency.clone().into());
    let availability = if facts.in_stock { "InStock" } else { "OutOfStock" };
    offer.insert("availability".into(), format!("{CONTEXT}/{availability}").into());
    offer.insert("url".into(), facts.url.clone().into());
    if let Some(until) = present(facts.price_valid_until.as_deref()).filter(|d| is_date(d)) {
        offer.insert("priceValidUntil".into(), until.into());
    }
    let mut out = Map::new();
    out.insert("@context".into(), CONTEXT.into());
    out.insert("@type".into(), "Product".into());
    out.insert("name".into(), facts.name.clone().into());
    out.insert("url".into(), facts.url.clone().into());
    if let Some(description) = present(facts.description.as_deref()) {
        out.insert("description".into(), description.into());
    }
    // WHY none without a price: the shop does not tell it, and an offer without one is an error to search engines.
    if !facts.price.is_empty() {
        out.insert("offers".into(), Value::Object(offer));
    }
    if let Some(image) = present(facts.image.as_deref()) {
        out.insert("image".into(), image.into());
    }
    if let Some(sku) = present(facts.sku.as_deref()) {
        out.insert("sku".into(), sku.into());
    }
    if let Some(brand) = present(facts.brand.as_deref()) {
        out.insert("brand".into(), json!({ "@type": "Brand", "name": brand }));
    }
    if let Some(upc) = gtin(facts.upc.as_deref(), 12) {
        out.insert("gtin12".into(), upc.into());
    }
    if let Some(ean) = gtin(facts.ean.as_deref(), 13) {
        out.insert("gtin13".into(), ean.into());
    }
    if let Some(mpn) = present(facts.mpn.as_deref()) {
        out.insert("mpn".into(), mpn.into());
    }
    if let Some(rating) = rating {
        out.insert("aggregateRating".into(), Value::Object(rating));
    }
    out
}

/// `Article`; the author defaults to the publisher.
///
/// AI-DLC: unit seo · story US-SEO-005
pub fn article(facts: &ArticleFacts, publisher: Map<String, Value>) -> Map<String, Value> {
    let mut out = Map::new();
    out.insert("@context".into(), CONTEXT.into());
    out.insert("@type".into(), "Article".into());
    out.insert("headline".into(), facts.headline.clone().into());
    out.insert("url".into(), facts.url.clone().into());
    if let Some(description) = present(facts.description.as_deref()) {
        out.insert("description".into(), description.into());
    }
    let publisher = publisher_of(publisher);
    let author = present(facts.author.as_deref()).map_or_else(
        || Value::Object(publisher.clone()),
        |name| json!({ "@type": "Person", "name": name }),
    );
    out.insert("author".into(), author);
    out.insert("publisher".into(), Value::Object(publisher));
    for (key, value) in [
        ("image", &facts.image),
        ("datePublished", &facts.date_published),
        ("dateModified", &facts.date_modified),
    ] {
        if let Some(value) = present(value.as_deref()) {
            out.insert(key.into(), value.into());
        }
    }
    out
}

/// The Organization without `@context`, as nested in an Article.
fn publisher_of(mut organization: Map<String, Value>) -> Map<String, Value> {
    organization.remove("@context");
    organization
}

/// `AggregateRating` from a resolver's answer: numeric value, at least one review.
///
/// AI-DLC: unit seo · story US-SEO-005
pub fn rating(value: f64, review_count: i64, best: Option<f64>) -> Option<Map<String, Value>> {
    if review_count < 1 || !value.is_finite() {
        return None;
    }
    let mut out = Map::new();
    out.insert("@type".into(), "AggregateRating".into());
    out.insert("ratingValue".into(), number(value));
    out.insert("reviewCount".into(), review_count.into());
    if let Some(best) = best.filter(|b| b.is_finite()) {
        out.insert("bestRating".into(), number(best));
    }
    Some(out)
}

/// `value` as a JSON integer when it has no fraction (`3` not `3.0`), else as a float.
fn number(value: f64) -> Value {
    if value.fract() == 0.0 && value.abs() < 9.0e15 {
        // WHY: the guard keeps the value inside the range i64 represents exactly.
        #[allow(clippy::cast_possible_truncation)]
        let whole = value as i64;
        Value::from(whole)
    } else {
        Value::from(value)
    }
}

/// Adds an extension's fields to `base`: only keys not already there, only JSON values without functions (any
/// JSON value qualifies; `Null` is kept as PHP did). Returns how many fields were added.
///
/// AI-DLC: unit seo · story US-SEO-jsonld-extenders
pub fn extend(base: &mut Map<String, Value>, extra: Map<String, Value>) -> usize {
    let mut added = 0;
    for (key, value) in extra {
        if key.trim().is_empty() || base.contains_key(&key) {
            continue;
        }
        base.insert(key, value);
        added += 1;
    }
    added
}

/// Whether `value` is `Y-m-d`.
fn is_date(value: &str) -> bool {
    value.len() == 10
        && value.bytes().enumerate().all(|(i, b)| {
            if i == 4 || i == 7 {
                b == b'-'
            } else {
                b.is_ascii_digit()
            }
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn product_fields_appear_only_when_valid() {
        let facts = ProductFacts {
            name: "ZZ".into(),
            url: "https://s/p.html".into(),
            price: "20.00".into(),
            currency: "USD".into(),
            in_stock: true,
            sku: Some("ZZ-SKU-1".into()),
            brand: Some("ZZ Brand".into()),
            upc: Some("012345678905".into()),
            ean: Some("4006381333931".into()),
            mpn: Some("ZZ-MPN-7".into()),
            price_valid_until: Some("2099-12-31".into()),
            ..ProductFacts::default()
        };
        let block = Value::Object(product(&facts, None));
        assert_eq!(block["brand"], json!({"@type": "Brand", "name": "ZZ Brand"}));
        assert_eq!(block["gtin12"], "012345678905");
        assert_eq!(block["gtin13"], "4006381333931");
        assert_eq!(block["offers"]["priceValidUntil"], "2099-12-31");
        assert_eq!(block["offers"]["availability"], "https://schema.org/InStock");
        assert!(block.get("description").is_none());

        let bad = ProductFacts {
            sku: Some(String::new()),
            brand: Some("  ".into()),
            upc: Some("ABC123".into()),
            ean: Some("123".into()),
            ..facts
        };
        let block = Value::Object(product(&bad, None));
        for key in ["sku", "brand", "gtin12", "gtin13"] {
            assert!(block.get(key).is_none(), "{key}");
        }
    }

    #[test]
    fn ratings_need_a_review_and_print_whole_numbers_plainly() {
        assert_eq!(
            Value::Object(rating(4.5, 12, Some(5.0)).unwrap()),
            json!({"@type": "AggregateRating", "ratingValue": 4.5, "reviewCount": 12, "bestRating": 5})
        );
        assert_eq!(rating(3.0, 0, None), None);
        assert_eq!(rating(f64::NAN, 3, None), None);
    }

    #[test]
    fn breadcrumbs_number_their_steps_and_skip_the_current_url() {
        let crumbs = [
            Crumb {
                name: "Home".into(),
                url: Some("https://s/".into()),
            },
            Crumb {
                name: "X".into(),
                url: None,
            },
        ];
        assert_eq!(
            Value::Object(breadcrumb(&crumbs).unwrap()),
            json!({"@context": CONTEXT, "@type": "BreadcrumbList", "itemListElement": [
                {"@type": "ListItem", "position": 1, "name": "Home", "item": "https://s/"},
                {"@type": "ListItem", "position": 2, "name": "X"}
            ]})
        );
        assert_eq!(breadcrumb(&[]), None);
    }

    #[test]
    fn extensions_never_replace_existing_fields() {
        let mut base = organization("S", "https://s", None);
        let mut first = Map::new();
        first.insert("name".into(), "evil".into());
        first.insert("slogan".into(), "first".into());
        assert_eq!(extend(&mut base, first), 1);
        let mut second = Map::new();
        second.insert("slogan".into(), "second".into());
        assert_eq!(extend(&mut base, second), 0);
        assert_eq!(base["name"], "S");
        assert_eq!(base["slogan"], "first");
    }

    #[test]
    fn articles_default_the_author_to_the_publisher() {
        let block = article(
            &ArticleFacts {
                headline: "H".into(),
                url: "u".into(),
                description: Some(" ".into()),
                ..ArticleFacts::default()
            },
            organization("S", "https://s", Some("https://s/logo.png")),
        );
        assert_eq!(block["author"]["@type"], "Organization");
        assert!(block["publisher"].get("@context").is_none());
        assert!(block.get("description").is_none());
    }
}
