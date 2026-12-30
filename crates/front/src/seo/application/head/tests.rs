use std::sync::Arc;

use super::*;
use crate::seo::application::registry::{JsonLdExtender, SeoExtensions};

fn store() -> StoreFacts {
    StoreFacts {
        id: StoreId::root(),
        name: "S".into(),
        home_url: "https://s.test".into(),
        logo: None,
        og_image: Some("https://s.test/og.png".into()),
        default_language: "en".into(),
    }
}

fn registry() -> SeoRegistry {
    let mut extensions = SeoExtensions::default();
    extensions
        .noindex_route("front.search")
        .noindex_route("cart*")
        .noindex_param("brand")
        .noindex_param("keyword");
    extensions.lock().expect("valid")
}

fn inputs(page: SeoPage) -> HeadInputs {
    HeadInputs {
        page,
        locale: "en".into(),
        languages: vec!["en".into(), "vi".into()],
        store: store(),
        registry: registry(),
        scheme: FrontSeoConfig {
            suffix: ".html".into(),
            lang_in_url: false,
            sitemap_storage: String::new(),
        },
        ..HeadInputs::default()
    }
}

fn product_page() -> SeoPage {
    SeoPage {
        suffixed: true,
        description: Some("A shirt".into()),
        image: Some("https://s.test/data/p.jpg".into()),
        subject: Some(("product".into(), "p1".into())),
        ..SeoPage::new("product.detail", "https://s.test/product/shirt", "Shirt")
    }
}

#[test]
fn a_plain_product_page_is_indexable_and_points_at_itself() {
    let head = compose(&inputs(product_page()));
    assert_eq!(head.title, "Shirt");
    assert_eq!(head.robots, None);
    assert_eq!(head.canonical, "https://s.test/product/shirt.html");
    assert_eq!(head.og.url, head.canonical);
    assert_eq!(head.og.kind, "website");
    assert_eq!(head.og.image.as_deref(), Some("https://s.test/data/p.jpg"));
    assert_eq!(head.twitter.image.as_deref(), Some("https://s.test/data/p.jpg"));
    assert_eq!(head.description.as_deref(), Some("A shirt"));
}

#[test]
fn own_seo_values_win_and_are_not_wrapped_in_the_template() {
    let mut inputs = inputs(product_page());
    inputs.settings = SeoSettings::from_pairs([("seo.title_template.product", "{title} | {site}")]);
    assert_eq!(compose(&inputs).title, "Shirt | S");
    inputs.content = Some(ContentSeo {
        title: Some("Typed Title".into()),
        description: Some("Typed description".into()),
        og_image: Some("https://cdn.test/share.png".into()),
        ..ContentSeo::default()
    });
    let head = compose(&inputs);
    assert_eq!(head.title, "Typed Title");
    assert_eq!(head.description.as_deref(), Some("Typed description"));
    assert_eq!(head.og.image.as_deref(), Some("https://cdn.test/share.png"));
}

#[test]
fn pages_without_description_or_image_print_none_and_share_the_store_image() {
    let page = SeoPage {
        description: Some("   ".into()),
        image: Some("x/GP247/Core/images/no-image.jpg".into()),
        ..product_page()
    };
    let head = compose(&inputs(page));
    assert_eq!(head.description, None);
    assert_eq!(head.og.image.as_deref(), Some("https://s.test/og.png"));
    assert_eq!(head.twitter.image, None);
}

#[test]
fn filtered_and_search_pages_are_noindex_and_canonical_to_the_plain_listing() {
    let mut search = inputs(SeoPage::new("front.search", "https://s.test/search", "Search"));
    search.request.query = vec![("keyword".into(), "x".into())];
    assert_eq!(compose(&search).robots.as_deref(), Some("noindex, follow"));

    let mut listing = inputs(SeoPage {
        suffixed: false,
        ..SeoPage::new("product.all", "https://s.test/product", "All")
    });
    listing.request.query = vec![
        ("brand".into(), "b".into()),
        ("page".into(), "3".into()),
        ("utm".into(), "z".into()),
    ];
    let head = compose(&listing);
    assert_eq!(head.robots.as_deref(), Some("noindex, follow"));
    assert_eq!(head.canonical, "https://s.test/product?page=3");
}

#[test]
fn content_flags_add_restrictions_and_the_own_canonical_applies_on_the_first_page_only() {
    let mut inputs = inputs(product_page());
    inputs.content = Some(ContentSeo {
        nofollow: true,
        canonical: Some("https://other.test/x".into()),
        ..ContentSeo::default()
    });
    let head = compose(&inputs);
    assert_eq!(head.robots.as_deref(), Some("index, nofollow"));
    assert_eq!(head.canonical, "https://other.test/x");
    inputs.request.query = vec![("page".into(), "2".into())];
    assert_eq!(compose(&inputs).canonical, "https://s.test/product/shirt.html?page=2");
}

#[test]
fn hreflang_lists_every_language_and_the_store_default_unless_noindex() {
    let mut inputs = inputs(product_page());
    inputs.scheme.lang_in_url = true;
    inputs.store.default_language = "vi".into();
    let head = compose(&inputs);
    let hreflangs: Vec<(&str, &str)> = head
        .alternates
        .iter()
        .map(|a| (a.hreflang.as_str(), a.href.as_str()))
        .collect();
    assert_eq!(
        hreflangs,
        [
            ("en", "https://s.test/en/product/shirt.html"),
            ("vi", "https://s.test/vi/product/shirt.html"),
            ("x-default", "https://s.test/vi/product/shirt.html")
        ]
    );
    assert_eq!(head.canonical, "https://s.test/en/product/shirt.html");
    inputs.page.robots = Some("noindex, nofollow".into());
    assert!(compose(&inputs).alternates.is_empty());
    inputs.page.robots = None;
    inputs.page.localized = false;
    assert!(compose(&inputs).alternates.is_empty());
}

#[test]
fn verification_tokens_print_only_when_valid() {
    let mut inputs = inputs(product_page());
    inputs.settings = SeoSettings::from_pairs([
        ("seo.verify_google", "ZZgoogle-Code_123"),
        ("seo.verify_bing", "bad value"),
    ]);
    let head = compose(&inputs);
    assert_eq!(head.verification.google.as_deref(), Some("ZZgoogle-Code_123"));
    assert_eq!(head.verification.bing, None);
}

/// Extension adding a slogan, or failing.
struct Slogan(bool);

impl JsonLdExtender for Slogan {
    fn fields(&self, _context: &JsonLdContext) -> laravel::Result<Map<String, Value>> {
        if self.0 {
            return Err(laravel::Error::msg("broken plugin"));
        }
        let mut fields = Map::new();
        fields.insert("slogan".into(), "</script><script>alert(1)</script>".into());
        fields.insert("name".into(), "evil".into());
        Ok(fields)
    }
}

#[test]
fn json_ld_has_the_organization_and_product_and_extensions_never_replace_fields() {
    let mut extensions = SeoExtensions::default();
    extensions
        .jsonld_extender(JsonLdScope::Organization, Arc::new(Slogan(true)))
        .jsonld_extender(JsonLdScope::Organization, Arc::new(Slogan(false)));
    let mut inputs = inputs(SeoPage {
        product: Some((
            "p1".into(),
            ProductFacts {
                name: "Shirt".into(),
                price: "20.00".into(),
                currency: "USD".into(),
                in_stock: true,
                ..ProductFacts::default()
            },
        )),
        breadcrumbs: vec![Crumb {
            name: "Home".into(),
            url: Some("https://s.test/".into()),
        }],
        ..product_page()
    });
    inputs.registry = extensions.lock().expect("valid");
    let head = compose(&inputs);
    assert_eq!(head.jsonld.len(), 3);
    assert_eq!(head.jsonld[0]["name"], "S");
    assert_eq!(head.jsonld[0]["slogan"], "</script><script>alert(1)</script>");
    assert_eq!(head.jsonld[1]["@type"], "Product");
    assert_eq!(head.jsonld[1]["url"], "https://s.test/product/shirt.html");
    assert_eq!(head.jsonld[2]["@type"], "BreadcrumbList");

    inputs.settings = SeoSettings::from_pairs([("seo.jsonld_enabled", "0")]);
    assert!(compose(&inputs).jsonld.is_empty());
}

#[test]
fn a_blank_page_title_falls_back_to_the_store_name() {
    let head = compose(&inputs(SeoPage::new("front.home", "https://s.test/", "  ")));
    assert_eq!(head.title, "S");
}
