//! Checks a submitted product before anything is written (S-Cart PHP `ProductWriter::rules` and
//! `assertSameStoreRefs`, with the deviations of ADR-shop-admin-catalog-php-deviations): field rules, the
//! configuration switches (a switched-off field is neither checked nor written), unique sku and alias in the
//! owning store (L1), references from the reference store (L2, L3) and combo / group members (L4).
// @aidlc-unit shop-admin
// @aidlc-story US-SADM-001
// @aidlc-story US-SADM-product-field-config-scope
// @aidlc-story US-SADM-product-attribute-slug
// @aidlc-story US-SADM-product-content-optional
// @aidlc-story US-SADM-product-tax-resolution
// @aidlc-story US-SADM-store-single-owner
// @aidlc-adr ADR-shop-admin-product-field-gates
// @aidlc-adr ADR-shop-admin-catalog-store-integrity
// @aidlc-adr ADR-shop-admin-catalog-php-deviations

use laravel::db::{self, col};
use laravel::numeric::Decimal;

use super::{
    CONTENT_MAX, ComponentInput, DESCRIPTION_MAX, KEYWORD_MAX, LIST_MAX, NAME_MAX, PATH_MAX, ProductInput, ProductText,
    SKU_MAX, TABLE, TAGS_MAX, VARIANT_NAME_MAX,
};
use crate::shop_admin::application::context::WriteContext;
use crate::shop_admin::application::records::{Language, store_of};
use crate::shop_admin::domain::catalog_rules::{
    ComponentLine, ProductKind, TaxRef, form_kind, product_type, review_components,
};
use crate::shop_admin::domain::field_gates::{FieldGates, GatedField};
use crate::shop_admin::domain::problems::{
    CatalogProblem, CatalogRule, Problems, flag, optional_path, optional_text, required_text,
};
use crate::shop_admin::domain::product_numbers::{
    QuantityMode, component_quantity, measure, money, optional_day, optional_moment, promotion_period, sort_order,
    stock_quantity, surcharge,
};
use crate::shop_admin::domain::text::{catalog_alias, variant_slug};

/// A variant ready to store.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Variant {
    /// Row of the form the variant came from (for error placement).
    pub row: usize,
    /// Attribute group id.
    pub group_id: i32,
    /// Value.
    pub name: String,
    /// Price added.
    pub add_price: Decimal,
    /// Slug.
    pub slug: String,
    /// Sort position.
    pub sort: i32,
}

/// A promotion ready to store.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Promotion {
    /// Promotion price.
    pub price: Decimal,
    /// Start.
    pub date_start: Option<String>,
    /// End.
    pub date_end: Option<String>,
}

/// A product that passed every check. `None` on a switched field means "not on the form": the stored value stays
/// (a new product gets the column default).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Reviewed {
    /// Kind.
    pub kind: ProductKind,
    /// Sku.
    pub sku: String,
    /// Alias.
    pub alias: String,
    /// Main image.
    pub image: String,
    /// Tax reference.
    pub tax: TaxRef,
    /// Minimum order quantity.
    pub minimum: Decimal,
    /// Sort position.
    pub sort: i32,
    /// Switch.
    pub status: i16,
    /// Approval switch.
    pub approve: i16,
    /// Price.
    pub price: Option<Decimal>,
    /// Cost.
    pub cost: Option<Decimal>,
    /// Stock.
    pub stock: Option<Decimal>,
    /// Brand id (`"0"` none).
    pub brand_id: Option<String>,
    /// Supplier id (`"0"` none).
    pub supplier_id: Option<String>,
    /// Delivery type and the downloadable file.
    pub product_type: Option<(String, Option<String>)>,
    /// Weight unit and weight.
    pub weight: Option<(String, Decimal)>,
    /// Length unit, length, width, height.
    pub dimensions: Option<(String, Decimal, Decimal, Decimal)>,
    /// Day on sale.
    pub date_available: Option<Option<String>>,
    /// Texts of every active language.
    pub texts: Vec<ProductText>,
    /// Category ids.
    pub categories: Vec<String>,
    /// Further images.
    pub images: Vec<String>,
    /// Variants, `None` when variants are switched off.
    pub variants: Option<Vec<Variant>>,
    /// Components of a combo.
    pub build: Vec<(String, Decimal)>,
    /// Members of a group.
    pub group: Vec<String>,
    /// Promotion: `None` switched off, `Some(None)` none.
    pub promotion: Option<Option<Promotion>>,
    /// Tags text, `None` when tags are switched off.
    pub tags: Option<String>,
}

/// Field of a gated value: the value when the field is on the form, `None` otherwise.
fn gated<T>(
    problems: &mut Problems,
    gates: &FieldGates,
    field: GatedField,
    shown: bool,
    name: &str,
    check: impl FnOnce(bool) -> Result<T, CatalogRule>,
) -> Option<T> {
    if !shown || !gates.enabled(field) {
        return None;
    }
    problems.take(name, check(gates.required(field)))
}

/// Checks every field that needs no database.
///
/// AI-DLC: unit shop-admin · story US-SADM-product-field-config-scope
pub fn review_fields(
    input: &ProductInput,
    gates: &FieldGates,
    languages: &[Language],
    problems: &mut Problems,
) -> Option<Reviewed> {
    let kind = problems.take("kind", form_kind(&input.kind, gates.kinds_enabled()));
    let selling = !matches!(kind, Some(ProductKind::Group));
    let mode = QuantityMode::of(gates.decimal_quantities());
    let sku = problems.take("sku", required_text(&input.sku, SKU_MAX));
    let texts = review_texts(input, languages, problems);
    let fallback = texts.first().map(|text| text.name.clone()).unwrap_or_default();
    let alias = catalog_alias(input.alias.trim(), &fallback);
    let alias = if alias.is_empty() {
        problems.take::<String>("alias", Err(CatalogRule::Required))
    } else {
        Some(alias)
    };
    let image = problems.take("image", optional_path(&input.image, PATH_MAX));
    let minimum = problems.take("minimum", stock_quantity(&input.minimum, mode, false));
    let sort = problems.take("sort", sort_order(&input.sort));
    let price = gated(problems, gates, GatedField::Price, selling, "price", |req| {
        money(&input.price, req)
    });
    let cost = gated(problems, gates, GatedField::Cost, selling, "cost", |req| {
        money(&input.cost, req)
    });
    let stock = gated(problems, gates, GatedField::Stock, selling, "stock", |req| {
        stock_quantity(&input.stock, mode, req)
    });
    let brand_id = gated(problems, gates, GatedField::Brand, selling, "brand_id", |req| {
        reference(&input.brand_id, req)
    });
    let supplier_id = gated(problems, gates, GatedField::Supplier, selling, "supplier_id", |req| {
        reference(&input.supplier_id, req)
    });
    let product_type = gated(problems, gates, GatedField::ProductType, true, "product_type", |req| {
        let value = product_type(&input.product_type)?;
        if req && value.is_empty() {
            Err(CatalogRule::Required)
        } else {
            Ok(value)
        }
    })
    .and_then(|value| {
        let path = if value == "download" {
            match problems.take("download_path", optional_path(&input.download_path, PATH_MAX)) {
                Some(path) => (!path.is_empty()).then_some(path),
                None => return None,
            }
        } else {
            None
        };
        Some((value, path))
    });
    let weight = gated(problems, gates, GatedField::Weight, true, "weight", |req| {
        measure(&input.weight, req)
    })
    .and_then(|weight| {
        problems
            .take("weight_class", optional_text(&input.weight_class, PATH_MAX))
            .map(|c| (c, weight))
    });
    let dimensions = review_dimensions(input, gates, problems);
    let date_available = gated(problems, gates, GatedField::Available, true, "date_available", |req| {
        optional_day(&input.date_available, req)
    });
    let images = review_images(&input.images, problems);
    let categories = review_categories(&input.categories, problems);
    let variants = review_variants(input, gates, kind, problems);
    let build = review_build(input, kind, mode, problems);
    let group = review_group(input, kind, problems);
    let promotion = review_promotion(input, gates, selling, price.as_ref(), problems);
    let tags = gates.enabled(GatedField::Tags).then(|| input.tags.clone());
    if tags
        .as_deref()
        .is_some_and(|tags| tags.split(',').filter(|tag| !tag.trim().is_empty()).count() > TAGS_MAX)
    {
        problems.add("tags", CatalogRule::TooMany { max: TAGS_MAX });
    }
    if !problems.is_empty() {
        return None;
    }
    Some(Reviewed {
        kind: kind?,
        sku: sku?,
        alias: alias?,
        image: image?,
        tax: TaxRef::parse(&input.tax_id),
        minimum: minimum?,
        sort: sort?,
        status: flag(&input.status),
        approve: flag(&input.approve),
        price,
        cost,
        stock,
        brand_id,
        supplier_id,
        product_type,
        weight,
        dimensions,
        date_available,
        texts,
        categories,
        images,
        variants,
        build: build?,
        group: group?,
        promotion,
        tags,
    })
}

/// A brand or supplier reference: `"0"` for none.
fn reference(raw: &str, required: bool) -> Result<String, CatalogRule> {
    match raw.trim() {
        "" | "0" if required => Err(CatalogRule::Required),
        "" | "0" => Ok("0".to_string()),
        id => Ok(id.to_string()),
    }
}

/// Texts of every active language: name required (as PHP), content optional.
fn review_texts(input: &ProductInput, languages: &[Language], problems: &mut Problems) -> Vec<ProductText> {
    let mut texts = Vec::new();
    for language in languages {
        let typed = input.descriptions.get(&language.code).cloned().unwrap_or_default();
        let at = |field: &str| format!("descriptions.{}.{field}", language.code);
        let name = problems.take(at("name"), required_text(&typed.name, NAME_MAX));
        let keyword = problems.take(at("keyword"), optional_text(&typed.keyword, KEYWORD_MAX));
        let description = problems.take(at("description"), optional_text(&typed.description, DESCRIPTION_MAX));
        let content = if typed.content.chars().count() > CONTENT_MAX {
            problems.take::<String>(at("content"), Err(CatalogRule::TooLong { max: CONTENT_MAX }))
        } else {
            Some(typed.content.clone())
        };
        if let (Some(name), Some(keyword), Some(description), Some(content)) = (name, keyword, description, content) {
            texts.push(ProductText {
                lang: language.code.clone(),
                name,
                keyword,
                description,
                content,
            });
        }
    }
    texts
}

/// Length unit and the three dimensions, when the length switch is on.
fn review_dimensions(
    input: &ProductInput,
    gates: &FieldGates,
    problems: &mut Problems,
) -> Option<(String, Decimal, Decimal, Decimal)> {
    if !gates.enabled(GatedField::Length) {
        return None;
    }
    let required = gates.required(GatedField::Length);
    let class = problems.take("length_class", optional_text(&input.length_class, PATH_MAX));
    let length = problems.take("length", measure(&input.length, required));
    let width = problems.take("width", measure(&input.width, false));
    let height = problems.take("height", measure(&input.height, false));
    Some((class?, length?, width?, height?))
}

/// Further images: paths kept in order, empty ones dropped.
fn review_images(paths: &[String], problems: &mut Problems) -> Vec<String> {
    if paths.len() > LIST_MAX {
        problems.add("images", CatalogRule::TooLong { max: LIST_MAX });
        return Vec::new();
    }
    paths
        .iter()
        .enumerate()
        .filter_map(|(index, path)| problems.take(format!("images.{index}"), optional_path(path, PATH_MAX)))
        .filter(|path| !path.is_empty())
        .collect()
}

/// Categories: at least one, each once.
fn review_categories(ids: &[String], problems: &mut Problems) -> Vec<String> {
    let mut chosen: Vec<String> = Vec::new();
    for id in ids.iter().map(|id| id.trim()).filter(|id| !id.is_empty()) {
        if !chosen.iter().any(|known| known == id) {
            chosen.push(id.to_string());
        }
    }
    if chosen.is_empty() {
        problems.add("categories", CatalogRule::Required);
    } else if chosen.len() > LIST_MAX {
        problems.add("categories", CatalogRule::TooLong { max: LIST_MAX });
    }
    chosen
}

/// Variants of a single product (other kinds have none); rows without group or value are dropped (as PHP).
fn review_variants(
    input: &ProductInput,
    gates: &FieldGates,
    kind: Option<ProductKind>,
    problems: &mut Problems,
) -> Option<Vec<Variant>> {
    if !gates.enabled(GatedField::Attribute) {
        return None;
    }
    if kind != Some(ProductKind::Single) {
        return Some(Vec::new());
    }
    if input.variants.len() > LIST_MAX {
        problems.add("variants", CatalogRule::TooLong { max: LIST_MAX });
        return Some(Vec::new());
    }
    let mut variants = Vec::new();
    for (index, row) in input.variants.iter().enumerate() {
        let (group, name) = (row.attribute_group_id.trim(), row.name.trim());
        if group.is_empty() || group == "0" || name.is_empty() {
            continue;
        }
        let at = |field: &str| format!("variants.{index}.{field}");
        let group_id = problems.take(
            at("attribute_group_id"),
            group.parse::<i32>().map_err(|_| CatalogRule::Unknown),
        );
        let name = problems.take(at("name"), required_text(name, VARIANT_NAME_MAX));
        let add_price = problems.take(at("add_price"), surcharge(&row.add_price));
        let slug = variant_slug(&row.slug);
        let slug = if slug.chars().count() > PATH_MAX {
            problems.take::<String>(at("slug"), Err(CatalogRule::TooLong { max: PATH_MAX }))
        } else {
            Some(slug)
        };
        let sort = problems.take(at("sort"), sort_order(&row.sort));
        if let (Some(group_id), Some(name), Some(add_price), Some(slug), Some(sort)) =
            (group_id, name, add_price, slug, sort)
        {
            variants.push(Variant {
                row: index,
                group_id,
                name,
                add_price,
                slug,
                sort,
            });
        }
    }
    Some(variants)
}

/// Lines of a component list.
fn lines(rows: &[ComponentInput]) -> Vec<ComponentLine> {
    rows.iter()
        .map(|row| ComponentLine {
            product_id: row.product_id.trim().to_string(),
            quantity: Decimal::from(1),
        })
        .collect()
}

/// Components of a combo with their quantities (empty for other kinds).
fn review_build(
    input: &ProductInput,
    kind: Option<ProductKind>,
    mode: QuantityMode,
    problems: &mut Problems,
) -> Option<Vec<(String, Decimal)>> {
    if kind != Some(ProductKind::Build) {
        return Some(Vec::new());
    }
    let found = review_components("composition.build", None, &lines(&input.build));
    let failed = !found.is_empty();
    problems.extend(found);
    let mut rows = Vec::new();
    for (index, row) in input.build.iter().enumerate() {
        let quantity = problems.take(
            format!("composition.build.{index}.quantity"),
            component_quantity(&row.quantity, mode),
        );
        if let Some(quantity) = quantity {
            rows.push((row.product_id.trim().to_string(), quantity));
        }
    }
    (!failed && rows.len() == input.build.len()).then_some(rows)
}

/// Members of a group (empty for other kinds).
fn review_group(input: &ProductInput, kind: Option<ProductKind>, problems: &mut Problems) -> Option<Vec<String>> {
    if kind != Some(ProductKind::Group) {
        return Some(Vec::new());
    }
    let found = review_components("composition.group", None, &lines(&input.group));
    if !found.is_empty() {
        problems.extend(found);
        return None;
    }
    Some(
        input
            .group
            .iter()
            .map(|row| row.product_id.trim().to_string())
            .collect(),
    )
}

/// Whether product `id` has a promotion, running or to come, that is no reduction of `price`.
pub(super) async fn promoted_from(id: &str, price: &Decimal) -> laravel::Result<bool> {
    let found = db::query!(
        "SELECT 1 FROM gp247_shop_product_promotion
         WHERE product_id = {id} AND status_promotion = 1 AND price_promotion >= {price}
           AND (date_end IS NULL OR date_end >= (now() AT TIME ZONE 'UTC')::date) LIMIT 1"
    )
    .scalar::<i32>()
    .await?;
    Ok(found.is_some())
}

/// A promotion that is no reduction (S-Cart PHP `ProductWriter::promotionRules`).
pub(super) const PROMOTION_PRICE_INVALID: CatalogRule = CatalogRule::Explained {
    key: "admin.product.promotion_price_invalid",
    count: None,
};

/// Whether a promotion at `price` sells for something, and for less than `list_price` when that is known here.
fn is_reduction(price: &Decimal, list_price: Option<&Decimal>) -> bool {
    *price > Decimal::from(0) && list_price.is_none_or(|list| price < list)
}

/// The promotion of a single product or combo, when the promotion switch is on.
fn review_promotion(
    input: &ProductInput,
    gates: &FieldGates,
    selling: bool,
    list_price: Option<&Decimal>,
    problems: &mut Problems,
) -> Option<Option<Promotion>> {
    if !gates.enabled(GatedField::Promotion) {
        return None;
    }
    let Some(typed) = input.promotion.as_ref().filter(|_| selling) else {
        return Some(None);
    };
    let price = problems.take("promotion.price", money(&typed.price, true));
    let start = problems.take("promotion.date_start", optional_moment(&typed.date_start));
    let end = problems.take("promotion.date_end", optional_moment(&typed.date_end));
    let (price, date_start, date_end) = (price?, start?, end?);
    if !is_reduction(&price, list_price) {
        problems.add("promotion.price", PROMOTION_PRICE_INVALID);
        return Some(None);
    }
    if let Err(rule) = promotion_period(date_start.as_deref(), date_end.as_deref()) {
        problems.add("promotion.date_end", rule);
        return Some(None);
    }
    Some(Some(Promotion {
        price,
        date_start,
        date_end,
    }))
}

/// Checks what needs the database: sku and alias free in the owning store (L1), references in the reference store
/// (L2, L3: `0`/`auto` taxes are not looked up), combo / group members (L4).
///
/// # Errors
///
/// Database failures.
///
/// AI-DLC: unit shop-admin · story US-SADM-store-single-owner
pub async fn review_references(
    product: &Reviewed,
    context: &WriteContext,
    reference: &str,
    id: Option<&str>,
) -> laravel::Result<Vec<CatalogProblem>> {
    let mut problems = Problems::new();
    let owner = context.store.as_str();
    for (field, value) in [("sku", &product.sku), ("alias", &product.alias)] {
        let taken = db::table(TABLE)
            .filter(col(field).eq(value.clone()) & col("store_id").eq(owner.to_string()))
            .when_some(id.map(str::to_string), |rows, id| rows.filter(col("id").ne(id)))
            .exists()
            .await?;
        if taken {
            problems.add(field, CatalogRule::Taken);
        }
    }
    if let (Some(Some(promotion)), None) = (&product.promotion, &product.price) {
        // WHY here: a price switched off is not on the form; the promotion is held against the stored one.
        let stored = match id {
            Some(id) => db::query!("SELECT price FROM gp247_shop_product WHERE id = {id}")
                .scalar::<Decimal>()
                .await?
                .unwrap_or_default(),
            None => Decimal::from(0),
        };
        if !is_reduction(&promotion.price, Some(&stored)) {
            problems.add("promotion.price", PROMOTION_PRICE_INVALID);
        }
    }
    if let (None, Some(price), Some(id)) = (&product.promotion, &product.price, id) {
        // WHY: promotions switched off are not on the form but still sell; a lower price must not end up above them.
        if promoted_from(id, price).await? {
            problems.add("price", PROMOTION_PRICE_INVALID);
        }
    }
    let mut refs: Vec<(String, &'static str, String)> = Vec::new();
    for (field, table, value) in [
        ("brand_id", "gp247_shop_brand", &product.brand_id),
        ("supplier_id", "gp247_shop_supplier", &product.supplier_id),
    ] {
        if let Some(value) = value.as_ref().filter(|value| value.as_str() != "0") {
            refs.push((field.to_string(), table, value.clone()));
        }
    }
    if let TaxRef::Id(tax) = &product.tax {
        refs.push(("tax_id".into(), "gp247_shop_tax", tax.clone()));
    }
    for (index, category) in product.categories.iter().enumerate() {
        refs.push((format!("categories.{index}"), "gp247_shop_category", category.clone()));
    }
    for variant in product.variants.iter().flatten() {
        refs.push((
            format!("variants.{}.attribute_group_id", variant.row),
            "gp247_shop_attribute_group",
            variant.group_id.to_string(),
        ));
    }
    for (field, table, value) in refs {
        match store_of(table, &value).await? {
            None => problems.add(field, CatalogRule::Unknown),
            Some(store) if store != reference => problems.add(field, CatalogRule::OtherStore),
            Some(_) => {}
        }
    }
    let members = product
        .build
        .iter()
        .map(|(member, _)| ("composition.build", member))
        .chain(product.group.iter().map(|member| ("composition.group", member)));
    for (index, (field, member)) in members.enumerate() {
        let at = format!(
            "{field}.{}.product_id",
            if field == "composition.build" {
                index
            } else {
                index - product.build.len()
            }
        );
        if id == Some(member.as_str()) {
            problems.add(at, CatalogRule::SelfReference);
            continue;
        }
        let row = db::table(TABLE)
            .select(["store_id", "kind"])
            .filter(col("id").eq(member.clone()))
            .first::<MemberRow>()
            .await?;
        match row {
            None => problems.add(at, CatalogRule::Unknown),
            Some(row) if row.store_id != owner => problems.add(at, CatalogRule::OtherStore),
            Some(row) if row.kind == Some(2) => problems.add(at, CatalogRule::GroupChild),
            Some(_) => {}
        }
    }
    Ok(problems.into_vec())
}

/// Store and kind of a combo or group member.
#[derive(Debug, db::FromRow)]
struct MemberRow {
    store_id: String,
    kind: Option<i16>,
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::shop_admin::application::product::{PromotionInput, VariantInput};

    fn languages() -> Vec<Language> {
        vec![
            Language {
                code: "en".into(),
                name: "English".into(),
            },
            Language {
                code: "vi".into(),
                name: "Tiếng Việt".into(),
            },
        ]
    }

    fn named(sku: &str) -> ProductInput {
        let mut input = ProductInput {
            sku: sku.into(),
            categories: vec!["C1".into()],
            price: "10".into(),
            ..ProductInput::default()
        };
        for lang in ["en", "vi"] {
            input.descriptions.insert(
                lang.into(),
                ProductText {
                    name: format!("Áo {lang}"),
                    ..ProductText::default()
                },
            );
        }
        input
    }

    fn fields(input: &ProductInput, gates: &FieldGates) -> Result<Reviewed, Vec<CatalogProblem>> {
        let mut problems = Problems::new();
        review_fields(input, gates, &languages(), &mut problems).ok_or_else(|| problems.into_vec())
    }

    fn rules(result: Result<Reviewed, Vec<CatalogProblem>>) -> Vec<(String, CatalogRule)> {
        result.unwrap_err().into_iter().map(|p| (p.field, p.rule)).collect()
    }

    #[test]
    fn a_minimal_single_product_gets_its_alias_from_the_first_language() {
        let product = fields(&named("SKU-1"), &FieldGates::default()).unwrap();
        assert_eq!(product.alias, "ao-en");
        assert_eq!(product.kind, ProductKind::Single);
        assert_eq!(product.price, Some(Decimal::from(10)));
        assert_eq!(product.texts.len(), 2);
        assert_eq!(product.variants, Some(Vec::new()));
        assert_eq!(product.promotion, Some(None));
    }

    #[test]
    fn missing_sku_name_and_category_are_refused() {
        let mut input = named("");
        input.categories.clear();
        input.descriptions.remove("vi");
        let found = rules(fields(&input, &FieldGates::default()));
        assert!(found.contains(&("sku".into(), CatalogRule::Required)));
        assert!(found.contains(&("descriptions.vi.name".into(), CatalogRule::Required)));
        assert!(found.contains(&("categories".into(), CatalogRule::Required)));
    }

    #[test]
    fn switched_off_fields_are_neither_checked_nor_kept() {
        let mut input = named("S");
        input.stock = "-5".into();
        input.price = "abc".into();
        input.promotion = Some(PromotionInput {
            price: "x".into(),
            ..PromotionInput::default()
        });
        let gates = FieldGates::from_values([
            ("product_stock", "0"),
            ("product_price", "0"),
            ("product_promotion", "0"),
            ("product_attribute", "0"),
            ("product_tags", "0"),
        ]);
        let product = fields(&input, &gates).unwrap();
        assert_eq!(
            (
                product.stock,
                product.price,
                product.promotion,
                product.variants,
                product.tags
            ),
            (None, None, None, None, None)
        );
    }

    #[test]
    fn a_required_switch_needs_a_value() {
        let mut input = named("S");
        input.price.clear();
        input.cost.clear();
        let gates = FieldGates::from_values([("product_price_required", "1"), ("product_cost_required", "1")]);
        let found = rules(fields(&input, &gates));
        assert!(found.contains(&("price".into(), CatalogRule::Required)));
        assert!(found.contains(&("cost".into(), CatalogRule::Required)));
    }

    #[test]
    fn variants_are_kept_for_single_products_with_slugs_folded() {
        let mut input = named("S");
        input.variants = vec![
            VariantInput {
                attribute_group_id: "3".into(),
                name: "Red".into(),
                add_price: "2".into(),
                slug: "dark_red".into(),
                sort: "1".into(),
            },
            VariantInput {
                attribute_group_id: "".into(),
                name: "dropped".into(),
                ..VariantInput::default()
            },
        ];
        let product = fields(&input, &FieldGates::default()).unwrap();
        let variants = product.variants.unwrap();
        assert_eq!(variants.len(), 1);
        assert_eq!((variants[0].group_id, variants[0].slug.as_str()), (3, "dark-red"));
        input.kind = "1".into();
        input.build = vec![ComponentInput {
            product_id: "P2".into(),
            quantity: "2".into(),
        }];
        assert_eq!(
            fields(&input, &FieldGates::default()).unwrap().variants,
            Some(Vec::new()),
            "combos have no variants"
        );
    }

    #[test]
    fn too_many_tags_are_refused_and_variant_rows_keep_their_form_index() {
        let mut input = named("T");
        input.tags = (0..51).map(|n| format!("tag{n}")).collect::<Vec<_>>().join(",");
        let found = rules(fields(&input, &FieldGates::default()));
        assert_eq!(found, [("tags".into(), CatalogRule::TooMany { max: 50 })]);
        input.tags.clear();
        input.variants = vec![
            VariantInput::default(),
            VariantInput {
                attribute_group_id: "4".into(),
                name: "Blue".into(),
                ..VariantInput::default()
            },
        ];
        let variants = fields(&input, &FieldGates::default()).unwrap().variants.unwrap();
        assert_eq!(variants[0].row, 1);
    }

    #[test]
    fn a_combo_needs_members_listed_once_with_whole_quantities() {
        let mut input = named("S");
        input.kind = "1".into();
        let found = rules(fields(&input, &FieldGates::default()));
        assert!(found.contains(&("composition.build".into(), CatalogRule::Required)));
        input.build = vec![
            ComponentInput {
                product_id: "P2".into(),
                quantity: "1.5".into(),
            },
            ComponentInput {
                product_id: "P2".into(),
                quantity: "1".into(),
            },
        ];
        let found = rules(fields(&input, &FieldGates::default()));
        assert!(found.contains(&("composition.build.1.product_id".into(), CatalogRule::Duplicate)));
        assert!(found.contains(&("composition.build.0.quantity".into(), CatalogRule::NotInteger)));
    }

    #[test]
    fn a_group_lists_members_and_sells_nothing_itself() {
        let mut input = named("G");
        input.kind = "2".into();
        input.group = vec![ComponentInput {
            product_id: "P1".into(),
            ..ComponentInput::default()
        }];
        input.price = "not read".into();
        let product = fields(&input, &FieldGates::default()).unwrap();
        assert_eq!(product.group, ["P1"]);
        assert_eq!((product.price, product.stock, product.brand_id), (None, None, None));
    }

    #[test]
    fn kinds_switched_off_make_every_product_single() {
        let mut input = named("S");
        input.kind = "2".into();
        let product = fields(&input, &FieldGates::from_values([("product_kind", "0")])).unwrap();
        assert_eq!(product.kind, ProductKind::Single);
    }

    #[test]
    fn a_promotion_needs_a_price_and_cannot_end_before_it_starts() {
        let mut input = named("S");
        input.promotion = Some(PromotionInput {
            price: "".into(),
            date_start: "2026-02-01".into(),
            date_end: "2026-01-01".into(),
        });
        let found = rules(fields(&input, &FieldGates::default()));
        assert!(found.contains(&("promotion.price".into(), CatalogRule::Required)));
        input.promotion = Some(PromotionInput {
            price: "5".into(),
            date_start: "2026-02-01".into(),
            date_end: "2026-01-01".into(),
        });
        let found = rules(fields(&input, &FieldGates::default()));
        assert_eq!(found, [("promotion.date_end".into(), CatalogRule::EndsBeforeStart)]);
    }

    #[test]
    fn a_download_keeps_its_file_and_other_types_do_not() {
        let mut input = named("D");
        input.product_type = "download".into();
        input.download_path = "files/manual.pdf".into();
        assert_eq!(
            fields(&input, &FieldGates::default()).unwrap().product_type,
            Some(("download".into(), Some("files/manual.pdf".into())))
        );
        input.product_type = "physical".into();
        assert_eq!(
            fields(&input, &FieldGates::default()).unwrap().product_type,
            Some(("physical".into(), None))
        );
        input.product_type = "digital".into();
        assert_eq!(
            rules(fields(&input, &FieldGates::default())),
            [("product_type".into(), CatalogRule::NotAllowed)]
        );
    }

    #[test]
    fn content_may_stay_empty_and_images_drop_blanks() {
        let mut input = named("C");
        input.images = vec!["/a.png".into(), " ".into(), "javascript:x".into()];
        let found = rules(fields(&input, &FieldGates::default()));
        assert_eq!(found, [("images.2".into(), CatalogRule::NotPath)]);
        input.images.pop();
        let product = fields(&input, &FieldGates::default()).unwrap();
        assert_eq!(product.images, ["/a.png"]);
        assert!(product.texts.iter().all(|text| text.content.is_empty()));
    }
}
