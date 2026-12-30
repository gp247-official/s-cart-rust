//! Structural rules of the catalog that S-Cart PHP left open (ADR-shop-admin-catalog-php-deviations): a combo or
//! group lists each product once, never itself nor a group (L4); a category never sits under itself or a
//! descendant (L6); `tax_id` `0` and `auto` are not record ids (L3).
// @aidlc-unit shop-admin
// @aidlc-story US-SADM-001
// @aidlc-story US-SADM-002
// @aidlc-story US-SADM-product-tax-resolution
// @aidlc-adr ADR-shop-admin-catalog-php-deviations

use std::collections::{BTreeMap, BTreeSet};

use laravel::numeric::Decimal;

pub use crate::compat_foundation::domain::stock_policy::ProductKind;

use super::problems::{CatalogProblem, CatalogRule};

/// Kind chosen on the form: `kind` as posted, forced to a single product when kinds are switched off.
///
/// AI-DLC: unit shop-admin · story US-SADM-001
pub fn form_kind(raw: &str, kinds_enabled: bool) -> Result<ProductKind, CatalogRule> {
    if !kinds_enabled {
        return Ok(ProductKind::Single);
    }
    match raw.trim() {
        "" | "0" => Ok(ProductKind::Single),
        "1" => Ok(ProductKind::Build),
        "2" => Ok(ProductKind::Group),
        _ => Err(CatalogRule::NotAllowed),
    }
}

/// Stored number of a kind.
pub const fn kind_number(kind: ProductKind) -> i16 {
    match kind {
        ProductKind::Single => 0,
        ProductKind::Build => 1,
        ProductKind::Group => 2,
    }
}

/// Delivery types the form offers (S-Cart PHP lists `physical` and `download`; `""` keeps none).
pub const PRODUCT_TYPES: [&str; 3] = ["", "physical", "download"];

/// The delivery type as stored.
///
/// # Errors
///
/// [`CatalogRule::NotAllowed`] for a value the form does not offer.
pub fn product_type(raw: &str) -> Result<String, CatalogRule> {
    let value = raw.trim();
    if PRODUCT_TYPES.contains(&value) {
        Ok(value.to_string())
    } else {
        Err(CatalogRule::NotAllowed)
    }
}

/// A component line of a combo, or a member of a group (quantity `1`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ComponentLine {
    /// Product id.
    pub product_id: String,
    /// Units of it in one combo.
    pub quantity: Decimal,
}

/// Problems of a combo or group list before the products are looked up: the list is not empty, holds no blank or
/// repeated product and not the product being saved (`field` is `composition.build` or `composition.group`).
///
/// AI-DLC: unit shop-admin · story US-SADM-001
pub fn review_components(field: &str, owner: Option<&str>, lines: &[ComponentLine]) -> Vec<CatalogProblem> {
    if lines.is_empty() {
        return vec![CatalogProblem::new(field, CatalogRule::Required)];
    }
    let mut seen = BTreeSet::new();
    let mut problems = Vec::new();
    for (index, line) in lines.iter().enumerate() {
        let at = format!("{field}.{index}.product_id");
        let id = line.product_id.trim();
        if id.is_empty() {
            problems.push(CatalogProblem::new(at, CatalogRule::Required));
        } else if owner == Some(id) {
            problems.push(CatalogProblem::new(at, CatalogRule::SelfReference));
        } else if !seen.insert(id) {
            problems.push(CatalogProblem::new(at, CatalogRule::Duplicate));
        }
    }
    problems
}

/// Whether `category` may sit under `parent`, given every category's current parent (`id → parent`): not under
/// itself, not under one of its descendants. A broken chain (an old loop) stops the walk instead of looping.
///
/// AI-DLC: unit shop-admin · story US-SADM-002
pub fn parent_allowed(category: &str, parent: &str, parents: &BTreeMap<String, String>) -> bool {
    let mut seen = BTreeSet::new();
    let mut current = parent;
    loop {
        if current == category {
            return false;
        }
        if !seen.insert(current) {
            return true;
        }
        match parents.get(current) {
            Some(next) if !next.is_empty() => current = next,
            _ => return true,
        }
    }
}

/// What a product's `tax_id` refers to.
///
/// AI-DLC: unit shop-admin · story US-SADM-product-tax-resolution
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TaxRef {
    /// `0` (or nothing): no tax.
    Exempt,
    /// `auto`: the shop's default tax.
    Auto,
    /// A tax record.
    Id(String),
}

impl TaxRef {
    /// Reference of a stored or posted value.
    pub fn parse(raw: &str) -> Self {
        match raw.trim() {
            "" | "0" => Self::Exempt,
            "auto" => Self::Auto,
            id => Self::Id(id.to_string()),
        }
    }

    /// Value stored in `tax_id`.
    pub fn stored(&self) -> &str {
        match self {
            Self::Exempt => "0",
            Self::Auto => "auto",
            Self::Id(id) => id,
        }
    }

    /// The rate that applies: the referenced rate, the default rate for `auto`, `0` for no tax or for a tax record
    /// that no longer exists (`found` = `None`).
    pub fn rate(&self, default_rate: Option<&Decimal>, found: Option<&Decimal>) -> Decimal {
        let zero = Decimal::from(0);
        match self {
            Self::Exempt => zero,
            Self::Auto => default_rate.cloned().unwrap_or(zero),
            Self::Id(_) => found.cloned().unwrap_or(zero),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn line(id: &str) -> ComponentLine {
        ComponentLine {
            product_id: id.into(),
            quantity: Decimal::from(1),
        }
    }

    #[test]
    fn kinds_follow_the_switch() {
        assert_eq!(form_kind("1", true).unwrap(), ProductKind::Build);
        assert_eq!(form_kind("2", true).unwrap(), ProductKind::Group);
        assert_eq!(form_kind("", true).unwrap(), ProductKind::Single);
        assert_eq!(form_kind("2", false).unwrap(), ProductKind::Single);
        assert_eq!(form_kind("9", true), Err(CatalogRule::NotAllowed));
        assert_eq!(kind_number(ProductKind::Group), 2);
    }

    #[test]
    fn only_offered_delivery_types_are_kept() {
        assert_eq!(product_type(" download ").unwrap(), "download");
        assert_eq!(product_type("").unwrap(), "");
        assert_eq!(product_type("digital"), Err(CatalogRule::NotAllowed));
    }

    #[test]
    fn a_combo_lists_each_product_once_and_never_itself() {
        assert_eq!(
            review_components("composition.build", None, &[]),
            vec![CatalogProblem::new("composition.build", CatalogRule::Required)]
        );
        let problems = review_components(
            "composition.build",
            Some("P1"),
            &[line("P2"), line("P1"), line("P2"), line(" ")],
        );
        assert_eq!(
            problems,
            vec![
                CatalogProblem::new("composition.build.1.product_id", CatalogRule::SelfReference),
                CatalogProblem::new("composition.build.2.product_id", CatalogRule::Duplicate),
                CatalogProblem::new("composition.build.3.product_id", CatalogRule::Required),
            ]
        );
        assert!(review_components("composition.group", None, &[line("A"), line("B")]).is_empty());
    }

    #[test]
    fn a_category_never_sits_under_itself_or_a_descendant() {
        let parents: BTreeMap<String, String> = [("B", "A"), ("C", "B"), ("X", "Y"), ("Y", "X")]
            .map(|(k, v)| (k.to_string(), v.to_string()))
            .into();
        assert!(!parent_allowed("A", "A", &parents));
        assert!(!parent_allowed("A", "C", &parents), "C is a grandchild of A");
        assert!(parent_allowed("C", "A", &parents));
        assert!(parent_allowed("D", "X", &parents), "an old loop does not hang the walk");
        assert!(parent_allowed("A", "unknown", &parents));
    }

    #[test]
    fn tax_zero_and_auto_are_not_record_ids() {
        assert_eq!(TaxRef::parse(""), TaxRef::Exempt);
        assert_eq!(TaxRef::parse("0").stored(), "0");
        assert_eq!(TaxRef::parse("auto"), TaxRef::Auto);
        assert_eq!(TaxRef::parse(" 7 ").stored(), "7");
    }

    #[test]
    fn a_deleted_tax_counts_as_no_tax() {
        let ten = Decimal::from(10);
        let five = Decimal::from(5);
        assert_eq!(TaxRef::Id("7".into()).rate(Some(&five), Some(&ten)), ten);
        assert_eq!(TaxRef::Id("7".into()).rate(Some(&five), None), Decimal::from(0));
        assert_eq!(TaxRef::Auto.rate(Some(&five), None), five);
        assert_eq!(TaxRef::Auto.rate(None, None), Decimal::from(0));
        assert_eq!(TaxRef::Exempt.rate(Some(&five), Some(&ten)), Decimal::from(0));
    }
}
