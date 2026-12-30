//! What a new site is called and looks like, from the `GP247_INSTALL_*` settings (rules of S-Cart PHP
//! `InstallDefaults`, `InstallWelcome` and `DataDefaultSeeder::installImage`).
// @aidlc-unit installer-deploy
// @aidlc-story US-DEP-install-default-product-name
// @aidlc-story US-DEP-install-default-logo
// @aidlc-adr ADR-installer-deploy-fresh-install-defaults

/// Longest product name kept, in characters.
pub const NAME_MAX: usize = 100;
/// Longest product web address kept, in characters: what `gp247_front_link.url` holds (S-Cart PHP accepts 255 and the
/// column then refuses it).
pub const URL_MAX: usize = 100;
/// Store name when no product is declared.
const PLATFORM_STORE_NAME: &str = "Demo GP247 CMS";
/// Languages a new site has.
pub const LOCALES: [&str; 3] = ["en", "vi", "ja"];

/// Name and address of the product being installed.
///
/// AI-DLC: unit installer-deploy · story US-DEP-install-default-product-name
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Product {
    name: Option<String>,
    url: Option<String>,
}

impl Product {
    /// Product declared by `name` and `url`: the name is trimmed and cut to [`NAME_MAX`] characters, the address
    /// kept only when it is an `http(s)` one; anything else counts as not declared.
    pub fn declared(name: &str, url: &str) -> Self {
        let name: String = name.trim().chars().take(NAME_MAX).collect();
        Self {
            name: (!name.is_empty()).then_some(name),
            url: web_address(url),
        }
    }

    /// Name of the root store.
    pub fn store_name(&self) -> &str {
        self.name.as_deref().unwrap_or(PLATFORM_STORE_NAME)
    }

    /// `ADMIN_NAME`.
    pub fn admin_name(&self) -> &str {
        self.name.as_deref().unwrap_or("GP247 System")
    }

    /// `ADMIN_TITLE`.
    pub fn admin_title(&self) -> String {
        self.name
            .as_ref()
            .map_or_else(|| "GP247 Admin".to_string(), |name| format!("{name} Admin"))
    }

    /// Welcome text per language, `(locale, text)`.
    pub fn welcome(&self) -> [(&'static str, String); 3] {
        let [en, vi, ja] = LOCALES;
        match &self.name {
            Some(name) => [
                (en, format!("Welcome to {name}")),
                (vi, format!("Chào mừng bạn đến với {name}")),
                (ja, format!("{name} へようこそ")),
            ],
            None => [
                (en, "Welcome to CMS created by GP247 system".into()),
                (vi, "Chào mừng đến với CMS được tạo bởi hệ thống GP247".into()),
                (ja, "GP247 システムで作成された CMS へようこそ".into()),
            ],
        }
    }

    /// Name and address of the first menu link, when both were declared.
    pub fn menu_link(&self) -> Option<(&str, &str)> {
        Some((self.name.as_deref()?, self.url.as_deref()?))
    }
}

/// `value` when it is an `http(s)` address with a host, without spaces or control characters.
fn web_address(value: &str) -> Option<String> {
    let url = value.trim();
    // WHY a scheme allowlist: the address becomes a menu link every visitor clicks.
    let (scheme, rest) = url.split_once("://")?;
    let known = scheme.eq_ignore_ascii_case("http") || scheme.eq_ignore_ascii_case("https");
    let host = rest.split(['/', '?', '#']).next().unwrap_or_default();
    let clean = !url
        .chars()
        .any(|c| c.is_whitespace() || c.is_control() || matches!(c, '"' | '<' | '>'));
    (known && !host.is_empty() && clean && url.chars().count() <= URL_MAX).then(|| url.to_string())
}

/// Path of a declared image relative to `public/`, with a leading slash; `None` when nothing usable is declared or the
/// path would leave `public/`. Whether the file exists is for the caller to check.
///
/// AI-DLC: unit installer-deploy · story US-DEP-install-default-logo
pub fn image_path(declared: &str) -> Option<String> {
    let path = declared.trim().replace('\\', "/");
    let path = path.trim_start_matches('/');
    let inside = path
        .split('/')
        .all(|part| !part.is_empty() && part != "." && part != ".." && !part.contains(':'));
    inside.then(|| format!("/{path}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_declared_name_reaches_every_text() {
        let product = Product::declared("  S-Cart ", "https://gp247.net");
        assert_eq!(product.store_name(), "S-Cart");
        assert_eq!(product.admin_name(), "S-Cart");
        assert_eq!(product.admin_title(), "S-Cart Admin");
        assert_eq!(product.welcome()[0].1, "Welcome to S-Cart");
        assert_eq!(product.welcome()[1].1, "Chào mừng bạn đến với S-Cart");
        assert_eq!(product.welcome()[2].1, "S-Cart へようこそ");
        assert_eq!(product.menu_link(), Some(("S-Cart", "https://gp247.net")));
    }

    #[test]
    fn without_a_name_the_platform_texts_stay_and_no_link_is_made() {
        let product = Product::declared("   ", "https://gp247.net");
        assert_eq!(product.store_name(), "Demo GP247 CMS");
        assert_eq!(product.admin_name(), "GP247 System");
        assert_eq!(product.admin_title(), "GP247 Admin");
        assert_eq!(product.welcome()[0].1, "Welcome to CMS created by GP247 system");
        assert_eq!(product.menu_link(), None);
    }

    #[test]
    fn a_long_name_is_cut_by_characters() {
        let product = Product::declared(&"ế".repeat(150), "");
        assert_eq!(product.store_name().chars().count(), NAME_MAX);
    }

    #[test]
    fn only_web_addresses_become_links() {
        for bad in [
            "javascript:alert(1)",
            "ftp://x.test",
            "https://",
            "x.test",
            "https://a b.test",
            "https://x\"y",
        ] {
            assert_eq!(Product::declared("A", bad).menu_link(), None, "{bad}");
        }
        let long = format!("https://x.test/{}", "a".repeat(URL_MAX));
        assert_eq!(Product::declared("A", &long).menu_link(), None);
        assert!(Product::declared("A", "HTTP://x.test/p?q=1").menu_link().is_some());
    }

    #[test]
    fn an_image_path_stays_inside_public() {
        assert_eq!(image_path("s-cart\\logo.png").as_deref(), Some("/s-cart/logo.png"));
        assert_eq!(image_path(" /s-cart/logo.png ").as_deref(), Some("/s-cart/logo.png"));
        for bad in [
            "",
            "/",
            "../.env",
            "a/../../.env",
            "https://x.test/a.png",
            "C:/x.png",
            "a//b.png",
        ] {
            assert_eq!(image_path(bad), None, "{bad}");
        }
    }
}
