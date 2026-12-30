//! Public shape of storefront URLs (S-Cart PHP `GP247_SEO_LANG`, `GP247_SUFFIX_URL`): an optional language
//! segment first and a suffix (`.html`) on content pages. Routes are declared without either; incoming paths lose
//! them before routing ([`strip`]) and generated URLs gain them ([`decorate`]).
// @aidlc-unit seo
// @aidlc-story US-SEO-002
// @aidlc-story US-SEO-003
// @aidlc-adr ADR-seo-url-scheme

/// What an incoming path carried besides the route path.
///
/// AI-DLC: unit seo · story US-SEO-003
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Stripped {
    /// Path the router sees.
    pub path: String,
    /// Language segment removed, when it named an active language.
    pub lang: Option<String>,
    /// Whether the suffix was removed.
    pub suffixed: bool,
}

/// Removes a leading active-language segment (when `with_lang`) and a trailing `suffix` from `path`.
///
/// AI-DLC: unit seo · story US-SEO-003
pub fn strip(path: &str, with_lang: bool, languages: &[String], suffix: &str) -> Stripped {
    let mut rest = path.to_string();
    let mut lang = None;
    if with_lang {
        let trimmed = rest.trim_start_matches('/');
        let (first, tail) = trimmed.split_once('/').unwrap_or((trimmed, ""));
        if !first.is_empty() && languages.iter().any(|code| code == first) {
            lang = Some(first.to_string());
            rest = format!("/{tail}");
        }
    }
    let mut suffixed = false;
    if !suffix.is_empty() && rest.len() > suffix.len() + 1 && rest.ends_with(suffix) {
        let cut = rest.len() - suffix.len();
        let before = &rest[..cut];
        if !before.ends_with('/') {
            rest.truncate(cut);
            suffixed = true;
        }
    }
    Stripped {
        path: rest,
        lang,
        suffixed,
    }
}

/// `url` (absolute or a path, possibly with a query) with `/{lang}` inserted before its path and `suffix` added to
/// its path when `suffixed` and the path is not the root.
///
/// AI-DLC: unit seo · story US-SEO-002
pub fn decorate(url: &str, lang: Option<&str>, suffix: &str, suffixed: bool) -> String {
    let (origin, rest) = split_origin(url);
    let (path, tail) = match rest.find(['?', '#']) {
        Some(index) => rest.split_at(index),
        None => (rest, ""),
    };
    let path = if path.is_empty() { "/" } else { path };
    let mut out = String::with_capacity(url.len() + 8);
    out.push_str(origin);
    if let Some(lang) = lang.filter(|code| !code.is_empty()) {
        out.push('/');
        out.push_str(lang);
    }
    if lang.is_some() && path == "/" {
        out.push('/');
    } else {
        out.push_str(path);
    }
    if suffixed && !suffix.is_empty() && path != "/" && !path.ends_with('/') && !path.ends_with(suffix) {
        out.push_str(suffix);
    }
    out.push_str(tail);
    out
}

/// `path` (with query) moved to language `lang`: its leading active-language segment replaced, or `lang` added;
/// the home page (`/`) stays as it is (it carries no language).
///
/// AI-DLC: unit seo · story US-SEO-003
pub fn switch_language(path: &str, languages: &[String], lang: &str) -> String {
    let (route_path, tail) = match path.find(['?', '#']) {
        Some(index) => path.split_at(index),
        None => (path, ""),
    };
    let stripped = strip(route_path, true, languages, "");
    if stripped.path == "/" {
        return format!("/{tail}");
    }
    format!("/{lang}{}{tail}", stripped.path)
}

/// Query pairs of a raw query string (`a=1&b=x+y` → `[(a, 1), (b, x y)]`), percent-decoded; invalid UTF-8 is
/// replaced. Keys without `=` get an empty value.
///
/// AI-DLC: unit seo · story US-SEO-robots-meta
pub fn parse_query(query: &str) -> Vec<(String, String)> {
    let decode = |part: &str| {
        let spaced = part.replace('+', " ");
        String::from_utf8_lossy(&super::path::decode(&spaced)).into_owned()
    };
    query
        .split('&')
        .filter(|pair| !pair.is_empty())
        .map(|pair| match pair.split_once('=') {
            Some((key, value)) => (decode(key), decode(value)),
            None => (decode(pair), String::new()),
        })
        .collect()
}

/// `url` split into `scheme://authority` and the rest (the rest of a path-only URL is the whole value).
pub fn split_origin(url: &str) -> (&str, &str) {
    match url.find("://") {
        Some(scheme_end) => {
            let after = scheme_end + 3;
            match url[after..].find(['/', '?', '#']) {
                Some(index) => url.split_at(after + index),
                None => (url, ""),
            }
        }
        None => ("", url),
    }
}

/// First path segments that never belong to storefront pages.
const NON_STOREFRONT: [&str; 8] = [
    "api",
    "vendor",
    "theme-assets",
    "plugin-assets",
    "build",
    "storage",
    "_debugbar",
    "up",
];

/// Whether `path` is a storefront path (not the admin area, the API nor static files).
///
/// AI-DLC: unit seo · story US-SEO-002
pub fn is_storefront_path(path: &str, admin_prefix: &str) -> bool {
    let first = path.trim_start_matches('/').split('/').next().unwrap_or_default();
    let admin = admin_prefix.trim_matches('/');
    !(first.eq_ignore_ascii_case(admin) && !admin.is_empty()) && !NON_STOREFRONT.contains(&first)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn langs() -> Vec<String> {
        vec!["vi".into(), "en".into(), "pt-BR".into()]
    }

    #[test]
    fn incoming_paths_lose_language_and_suffix() {
        assert_eq!(
            strip("/vi/product/ao-thun.html", true, &langs(), ".html"),
            Stripped {
                path: "/product/ao-thun".into(),
                lang: Some("vi".into()),
                suffixed: true
            }
        );
        assert_eq!(strip("/about.html", false, &langs(), ".html").path, "/about");
        assert_eq!(strip("/vi", true, &langs(), ".html").path, "/");
        assert_eq!(strip("/fr/x", true, &langs(), ".html").path, "/fr/x");
        assert_eq!(strip("/vi/x", false, &langs(), ".html").lang, None);
        assert_eq!(strip("/.html", false, &langs(), ".html").path, "/.html");
        assert_eq!(strip("/dir/.html", false, &langs(), ".html").path, "/dir/.html");
        assert_eq!(strip("/sitemap.xml", false, &langs(), ".html").path, "/sitemap.xml");
        assert_eq!(strip("/a.html", false, &langs(), "").path, "/a.html");
    }

    #[test]
    fn generated_urls_gain_language_and_suffix() {
        assert_eq!(
            decorate("https://s.test/product/ao-thun?page=2", Some("vi"), ".html", true),
            "https://s.test/vi/product/ao-thun.html?page=2"
        );
        assert_eq!(
            decorate("https://s.test/search", None, ".html", true),
            "https://s.test/search.html"
        );
        assert_eq!(
            decorate("https://s.test/product", Some("en"), ".html", false),
            "https://s.test/en/product"
        );
        assert_eq!(
            decorate("https://s.test", Some("en"), ".html", true),
            "https://s.test/en/"
        );
        assert_eq!(decorate("https://s.test/", None, ".html", true), "https://s.test/");
        assert_eq!(decorate("/cart", None, ".html", true), "/cart.html");
        assert_eq!(decorate("/a.html", None, ".html", true), "/a.html");
    }

    #[test]
    fn switching_language_keeps_the_page() {
        assert_eq!(
            switch_language("/vi/product/a.html?page=2", &langs(), "en"),
            "/en/product/a.html?page=2"
        );
        assert_eq!(switch_language("/product/a.html", &langs(), "vi"), "/vi/product/a.html");
        assert_eq!(switch_language("/", &langs(), "vi"), "/");
        assert_eq!(switch_language("/en", &langs(), "vi"), "/");
    }

    #[test]
    fn query_strings_are_decoded_into_pairs() {
        assert_eq!(
            parse_query("keyword=a+b&brand%5B%5D=x&flag&&page=2"),
            [
                ("keyword".to_string(), "a b".to_string()),
                ("brand[]".to_string(), "x".to_string()),
                ("flag".to_string(), String::new()),
                ("page".to_string(), "2".to_string())
            ]
        );
    }

    #[test]
    fn origins_split_before_the_path() {
        assert_eq!(split_origin("https://h:8080/x?y"), ("https://h:8080", "/x?y"));
        assert_eq!(split_origin("https://h"), ("https://h", ""));
        assert_eq!(split_origin("/x"), ("", "/x"));
    }
}
