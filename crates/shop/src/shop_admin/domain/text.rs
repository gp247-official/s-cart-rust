//! Text rules of the catalog screens, ported from S-Cart PHP and checked against shared vectors
//! (`tests/vectors/shop-admin_text.json`): the URL slug (`gp247_word_format_url`), the alias generated from a
//! name, the tag alias, the variant slug and the `-copy-N` suffix of a duplicated sku or alias.
// @aidlc-unit shop-admin
// @aidlc-story US-SADM-001
// @aidlc-story US-SADM-002
// @aidlc-story US-SADM-product-tag-input
// @aidlc-story US-SADM-product-attribute-slug
// @aidlc-story US-SADM-product-duplicate
// @aidlc-adr ADR-shop-admin-catalog-service-layer

/// Longest generated alias of a product, category, brand or supplier (display columns, as `Str::limit`).
pub const ALIAS_LIMIT: usize = 100;
/// Longest tag alias.
pub const TAG_ALIAS_LIMIT: usize = 120;

/// The URL slug and the display-width cut live in the core, shared with custom field codes.
pub use gp247_core::kernel::text::{limit_width, word_format_url};

/// Alias of a product, category, brand or supplier: the typed alias, or the name when it is empty, slugged and cut
/// to [`ALIAS_LIMIT`] columns (`CatalogWriter::alias`).
///
/// AI-DLC: unit shop-admin · story US-SADM-001
pub fn catalog_alias(alias: &str, fallback: &str) -> String {
    let source = if alias.is_empty() { fallback } else { alias };
    limit_width(&word_format_url(source), ALIAS_LIMIT)
}

/// Alias a tag name resolves to; `""` when the name has nothing slug-able (`ShopProductTag::normalizeAlias`).
///
/// AI-DLC: unit shop-admin · story US-SADM-product-tag-input
pub fn tag_alias(name: &str) -> String {
    let slug = word_format_url(trim_php(name));
    limit_width(slug.trim_matches('-'), TAG_ALIAS_LIMIT)
}

/// Slug of a variant: `_` folded to `-` first so it never holds the `__` cart separator, then slugged.
///
/// AI-DLC: unit shop-admin · story US-SADM-product-attribute-slug
pub fn variant_slug(slug: &str) -> String {
    word_format_url(&trim_php(slug).replace('_', "-"))
}

/// `base-copy` (`n = 1`) or `base-copy-n`, the base cut to fit `max` characters and its trailing dashes dropped
/// (`ProductDuplicator::suffixed`).
///
/// AI-DLC: unit shop-admin · story US-SADM-product-duplicate
pub fn copy_suffix(base: &str, n: u32, max: usize) -> String {
    let suffix = if n == 1 {
        "-copy".to_string()
    } else {
        format!("-copy-{n}")
    };
    let room = max.saturating_sub(suffix.chars().count());
    let head: String = base.chars().take(room).collect();
    format!("{}{suffix}", head.trim_end_matches('-'))
}

/// `text` without the characters PHP `trim` removes by default.
pub fn trim_php(text: &str) -> &str {
    text.trim_matches([' ', '\t', '\n', '\r', '\0', '\u{0B}'])
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::Value;

    #[test]
    fn every_text_rule_matches_the_php_vectors() {
        let doc: Value = serde_json::from_str(include_str!("../../../tests/vectors/shop-admin_text.json")).unwrap();
        let cases = doc["cases"].as_array().unwrap();
        assert!(cases.len() > 40);
        let failures: Vec<String> = cases
            .iter()
            .filter_map(|case| {
                let input = &case["input"];
                let text = || input["text"].as_str().unwrap();
                let got = match input["fn"].as_str().unwrap() {
                    "word_format_url" => word_format_url(text()),
                    "tag_alias" => tag_alias(text()),
                    "variant_slug" => variant_slug(text()),
                    "catalog_alias" => {
                        catalog_alias(input["alias"].as_str().unwrap(), input["fallback"].as_str().unwrap())
                    }
                    "copy_suffix" => copy_suffix(
                        input["base"].as_str().unwrap(),
                        u32::try_from(input["n"].as_u64().unwrap()).unwrap(),
                        usize::try_from(input["max"].as_u64().unwrap()).unwrap(),
                    ),
                    other => panic!("unknown fn {other}"),
                };
                let expected = case["expected"].as_str().unwrap();
                (got != expected).then(|| format!("{}: got {got:?}, PHP {expected:?}", case["name"]))
            })
            .collect();
        assert!(failures.is_empty(), "differs from PHP:\n{}", failures.join("\n"));
    }

    #[test]
    fn a_variant_slug_never_holds_the_cart_separator() {
        assert!(!variant_slug("a__b___c").contains("__"));
    }

    #[test]
    fn a_name_of_punctuation_only_has_no_tag_alias() {
        assert_eq!(tag_alias(" ### "), "");
    }
}
