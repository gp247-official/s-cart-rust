//! Title templates per content type (`seo.title_template.<type>` / `.default`): only `{title}` and `{site}` are
//! replaced, once (PHP `SeoContentMeta::applyTitleTemplate`, `strtr`).
// @aidlc-unit seo
// @aidlc-story US-SEO-title-template
// @aidlc-adr ADR-seo-head-resolution

/// Longest template, in characters.
pub const TEMPLATE_MAX: usize = 150;
/// Placeholder of the page's own title.
pub const TITLE_PLACEHOLDER: &str = "{title}";
/// Placeholder of the store name.
pub const SITE_PLACEHOLDER: &str = "{site}";

/// Whether a template may be saved: empty (no template) or at most 150 characters containing `{title}`.
///
/// AI-DLC: unit seo · story US-SEO-title-template
pub fn is_valid_template(template: &str) -> bool {
    template.is_empty() || (template.chars().count() <= TEMPLATE_MAX && template.contains(TITLE_PLACEHOLDER))
}

/// The page title: `title` wrapped in the type's template, else the default template; unwrapped when it already
/// is the store name or no template applies. Placeholders inside `title` or `site` are not replaced again.
///
/// AI-DLC: unit seo · story US-SEO-title-template
pub fn apply_template(title: &str, type_template: &str, default_template: &str, site: &str) -> String {
    if title == site {
        return title.to_string();
    }
    let template = [type_template, default_template]
        .into_iter()
        .map(str::trim)
        .find(|template| !template.is_empty());
    let Some(template) = template else {
        return title.to_string();
    };
    let mut out = String::with_capacity(template.len() + title.len() + site.len());
    let mut rest = template;
    while !rest.is_empty() {
        if let Some(tail) = rest.strip_prefix(TITLE_PLACEHOLDER) {
            out.push_str(title);
            rest = tail;
        } else if let Some(tail) = rest.strip_prefix(SITE_PLACEHOLDER) {
            out.push_str(site);
            rest = tail;
        } else {
            let mut chars = rest.chars();
            if let Some(c) = chars.next() {
                out.push(c);
            }
            rest = chars.as_str();
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn templates_wrap_generated_titles_as_in_php() {
        assert_eq!(
            apply_template("ZZ Template Product", "{title} | {site}", "", "S"),
            "ZZ Template Product | S"
        );
        assert_eq!(
            apply_template("ZZ Search results", "", "{title} - {site}", "S"),
            "ZZ Search results - S"
        );
        assert_eq!(apply_template("Plain", "", "", "S"), "Plain");
        assert_eq!(apply_template("S", "{title} | {site}", "", "S"), "S");
        assert_eq!(apply_template("A {site}", "{title} | {site}", "", "S"), "A {site} | S");
        assert_eq!(apply_template("T", "{title} {other} {site}", "", "S"), "T {other} S");
    }

    #[test]
    fn a_template_needs_the_title_placeholder_and_a_bounded_length() {
        assert!(is_valid_template(""));
        assert!(is_valid_template("{title} | {site}"));
        assert!(!is_valid_template("{site} only"));
        assert!(!is_valid_template(&format!("{{title}}{}", "x".repeat(144))));
        assert!(is_valid_template(&format!("{{title}}{}", "x".repeat(143))));
    }
}
