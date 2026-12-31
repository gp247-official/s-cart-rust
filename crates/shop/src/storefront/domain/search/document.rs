//! Postings of one product: each term with its weight, per language, from the fields S-Cart PHP indexes
//! (`SearchDocument::postings`): name 10, SKU and alias 8, keyword 6, brand 4, category names 3, the first 64 words of
//! the description 1; a term found in several fields keeps its highest weight. The long `content` is never indexed.
// @aidlc-unit storefront
// @aidlc-story US-storefront-product-search-index
// @aidlc-adr ADR-storefront-product-search-index

use super::tokenizer::{compact, normalize, terms, words};

/// Weight of the product name.
pub const NAME_WEIGHT: i32 = 10;
/// Weight of the SKU, its compact form and the alias.
pub const CODE_WEIGHT: i32 = 8;
/// Weight of the keywords.
pub const KEYWORD_WEIGHT: i32 = 6;
/// Weight of the brand name.
pub const BRAND_WEIGHT: i32 = 4;
/// Weight of category names.
pub const CATEGORY_WEIGHT: i32 = 3;
/// Weight of the description.
pub const DESCRIPTION_WEIGHT: i32 = 1;
/// Words of the description that are indexed.
pub const DESCRIPTION_WORDS: usize = 64;
/// Language key of the language-neutral postings (SKU, alias, brand).
pub const NEUTRAL_LANG: &str = "";

/// Texts of a product in one language.
///
/// AI-DLC: unit storefront · story US-storefront-product-search-index
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct LanguageText {
    /// Language code.
    pub lang: String,
    /// Product name.
    pub name: String,
    /// Keywords.
    pub keyword: String,
    /// Description (HTML allowed; tags are removed).
    pub description: String,
    /// Names of the product's categories in this language.
    pub categories: Vec<String>,
}

/// What is indexed of a product.
///
/// AI-DLC: unit storefront · story US-storefront-product-search-index
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SearchDocument {
    /// SKU.
    pub sku: String,
    /// URL alias.
    pub alias: String,
    /// Brand name (empty when none).
    pub brand: String,
    /// One entry per description row, in row order.
    pub texts: Vec<LanguageText>,
}

/// Terms of one language with their weights, in first-seen order.
pub type Postings = Vec<(String, i32)>;

impl SearchDocument {
    /// Postings per language: each language with a description row, then the neutral row when SKU, alias or brand
    /// give any term.
    ///
    /// AI-DLC: unit storefront · story US-storefront-product-search-index
    pub fn postings(&self) -> Vec<(String, Postings)> {
        let mut common = Postings::new();
        add(&mut common, terms(&self.sku), CODE_WEIGHT);
        let code = compact(&self.sku);
        if !code.is_empty() {
            add(&mut common, vec![code], CODE_WEIGHT);
        }
        add(&mut common, terms(&self.alias), CODE_WEIGHT);
        add(&mut common, terms(&self.brand), BRAND_WEIGHT);
        let mut out: Vec<(String, Postings)> = self
            .texts
            .iter()
            .map(|text| {
                let mut postings = common.clone();
                add(&mut postings, terms(&text.name), NAME_WEIGHT);
                add(&mut postings, terms(&text.keyword), KEYWORD_WEIGHT);
                add(&mut postings, terms(&text.categories.join(" ")), CATEGORY_WEIGHT);
                add(
                    &mut postings,
                    terms(&first_words(&text.description)),
                    DESCRIPTION_WEIGHT,
                );
                (text.lang.clone(), postings)
            })
            .collect();
        if !common.is_empty() {
            out.push((NEUTRAL_LANG.to_string(), common));
        }
        out
    }
}

/// Adds `found` at `weight`; a term already there keeps its place and takes the higher weight.
fn add(postings: &mut Postings, found: Vec<String>, weight: i32) {
    for term in found {
        match postings.iter_mut().find(|(existing, _)| *existing == term) {
            Some(entry) if weight > entry.1 => entry.1 = weight,
            Some(_) => {}
            None => postings.push((term, weight)),
        }
    }
}

/// The first 64 words of a description, tags removed (entities kept as written, as PHP `strip_tags` does).
fn first_words(description: &str) -> String {
    words(&normalize(&strip_tags(description)))
        .into_iter()
        .take(DESCRIPTION_WORDS)
        .collect::<Vec<_>>()
        .join(" ")
}

/// Removes HTML tags and comments without adding spaces, like PHP `strip_tags` (quoted `>` inside a tag does not
/// end it).
///
/// AI-DLC: unit storefront · story US-storefront-product-search-index
pub fn strip_tags(html: &str) -> String {
    let mut out = String::with_capacity(html.len());
    let mut rest = html;
    while let Some(start) = rest.find('<') {
        out.push_str(&rest[..start]);
        let tag = &rest[start..];
        let end = if tag.starts_with("<!--") {
            tag.find("-->").map(|at| at + 3)
        } else {
            tag_end(tag)
        };
        match end {
            Some(end) => rest = &tag[end..],
            None => return out,
        }
    }
    out.push_str(rest);
    out
}

/// Byte just past the `>` closing the tag at the start of `tag`, skipping quoted values.
fn tag_end(tag: &str) -> Option<usize> {
    let mut quote: Option<char> = None;
    for (at, c) in tag.char_indices().skip(1) {
        match (quote, c) {
            (Some(open), _) if c == open => quote = None,
            (Some(_), _) => {}
            (None, '"' | '\'') => quote = Some(c),
            (None, '>') => return Some(at + 1),
            (None, _) => {}
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_term_in_several_fields_keeps_the_highest_weight_and_its_first_place() {
        let document = SearchDocument {
            sku: "A-1".into(),
            texts: vec![LanguageText {
                lang: "en".into(),
                name: "cotton shirt".into(),
                description: "<p>Cotton</p>".into(),
                ..LanguageText::default()
            }],
            ..SearchDocument::default()
        };
        let postings = document.postings();
        assert_eq!(postings[0].0, "en");
        assert!(postings[0].1.contains(&("cotton".to_string(), 10)));
        assert_eq!(postings.last().map(|(lang, _)| lang.as_str()), Some(NEUTRAL_LANG));
    }

    #[test]
    fn tags_and_comments_go_without_spaces() {
        assert_eq!(
            strip_tags("<p>alpha</p><p>beta</p><!-- x --> <a title='a>b'>c</a>"),
            "alphabeta c"
        );
        assert_eq!(strip_tags("open <b"), "open ");
    }

    #[test]
    fn nothing_to_index_gives_no_postings() {
        assert!(SearchDocument::default().postings().is_empty());
    }
}
