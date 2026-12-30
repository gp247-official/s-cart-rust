//! What every shop storefront handler shares: the prepared page (common context, display currency, settings,
//! taxonomy), product listing pages with search, pagination links and breadcrumbs.
// @aidlc-unit storefront
// @aidlc-story US-storefront-jinja-rendering-contract
// @aidlc-story US-storefront-catalog-listing-scales
// @aidlc-story US-LW-005
// @aidlc-story US-storefront-product-search-index
// @aidlc-adr ADR-storefront-catalog-read-model
// @aidlc-adr ADR-storefront-screen-context-contributors

use gp247_core::compat_foundation::infrastructure::translations::CoreTranslations;
use gp247_core::kernel::{Currency, CurrencyCode, ExchangeRate};
use gp247_core::rbac::infrastructure::handlers::common::with_query;
use gp247_front::frontend_template_dev::application::render::render_screen;
use gp247_front::frontend_template_dev::domain::common_context::CommonContext;
use gp247_front::frontend_template_dev::domain::screen::ScreenId;
use gp247_front::seo::application::head::{SeoHead, SeoPage, head};
use gp247_front::seo::application::urls::storefront_url;
use gp247_front::seo::domain::jsonld::Crumb;
use gp247_front::storefront::application::context::{PreparedPage, prepare_page};
use laravel::http::Response;
use laravel::prelude::*;
use laravel::time::civil::DateTime;
use serde::Serialize;
use serde_json::{Map, Value, json};

use super::routes::RouteUrls;
use crate::storefront::application::catalog_read::{CardContext, ProductCard, cards, catalog_now};
use crate::storefront::application::display_currency::display_currency;
use crate::storefront::application::listing::{ListingFilter, keep_matching, page};
use crate::storefront::application::product_lists::{ListMarks, marks};
use crate::storefront::application::product_search::{KeywordMatch, SearchMode, ranked, resolve};
use crate::storefront::application::settings::{StorefrontSettings, storefront_settings};
use crate::storefront::application::taxonomy::{Taxonomy, taxonomy};
use crate::storefront::domain::listing::{PriceRange, SortKey};
use crate::storefront::domain::search::ranking::{RELEVANCE_WINDOW, SearchShape, order_window};

/// Ranked search results read before filtering (storefront).
const SEARCH_CANDIDATES: usize = 5000;
/// Brands one listing filters by at most.
pub const MAX_BRANDS: usize = 50;
/// Longest brand alias there is.
const ALIAS_MAX: usize = 120;
/// Highest page number accepted.
const MAX_PAGE: u64 = 10_000;

/// Query string of listing pages (lenient: a bad value is dropped).
///
/// AI-DLC: unit storefront · story US-LW-005
#[laravel::query]
pub struct ListingQuery {
    /// Page number.
    #[default = 1]
    #[validate(min_value(1))]
    pub page: u64,
    /// Sort choice (`price_asc` …).
    pub filter_sort: Option<String>,
    /// Price range `min__max` in the display currency.
    pub price: Option<String>,
    /// Brand aliases, comma separated (the first [`MAX_BRANDS`] are used).
    pub brand: Option<String>,
    /// Search keyword (cut to its first 100 characters, as in PHP; a longer one is never dropped).
    pub keyword: Option<String>,
}

/// A prepared shop page.
///
/// AI-DLC: unit storefront · story US-storefront-jinja-rendering-contract
pub struct ShopPage {
    /// Front's common part.
    pub page: PreparedPage,
    /// Display currency.
    pub currency: Currency,
    /// Settings of the store.
    pub settings: StorefrontSettings,
    /// Categories, brands, tags.
    pub taxonomy: Taxonomy,
    /// Current time of the catalog.
    pub now: DateTime,
    /// Products in the shopper's lists (read again after a list changes).
    pub marks: ListMarks,
}

impl ShopPage {
    /// Card building context of the page.
    pub fn cards(&self) -> CardContext<'_> {
        CardContext {
            store: &self.page.store,
            locale: &self.page.locale,
            currency: &self.currency,
            settings: &self.settings,
            urls: &RouteUrls,
            now: self.now,
            marks: &self.marks,
        }
    }

    /// Text of `key` in the page language.
    pub async fn t(&self, key: &str) -> String {
        match laravel::resolve::<CoreTranslations>().await {
            Ok(store) => store.snapshot().translate(&self.page.locale, key, None, &[]),
            Err(_) => key.to_string(),
        }
    }

    /// Breadcrumbs: home, then `trail` (the last item without a link).
    pub async fn breadcrumbs(&self, trail: &[(&str, &str)]) -> Vec<Value> {
        let mut items = vec![json!({ "title": self.t("front.home").await, "url": home_url() })];
        items.extend(trail.iter().map(|(title, url)| json!({ "title": title, "url": url })));
        items
    }
}

/// URL of the home page.
fn home_url() -> String {
    laravel::url::route(gp247_front::storefront::infrastructure::handlers::home::show, ())
        .unwrap_or_else(|_| "/".into())
}

/// Prepares a shop page of `screen`.
///
/// # Errors
///
/// Database failures of the store's content.
///
/// AI-DLC: unit storefront · story US-storefront-jinja-rendering-contract
pub async fn prepare(screen: ScreenId, session: &Session) -> laravel::Result<ShopPage> {
    let page = prepare_page(screen, session).await?;
    let default_currency = page.content.profile.currency.clone();
    let currency = match display_currency(session, &default_currency).await? {
        Some((currency, _)) => currency,
        None => fallback_currency(&default_currency),
    };
    let settings = storefront_settings(&page.store).await?;
    let taxonomy = taxonomy(&page.store, &page.locale).await?;
    let marks = marks(session, &page.store);
    Ok(ShopPage {
        page,
        currency,
        settings,
        taxonomy,
        now: catalog_now(),
        marks,
    })
}

/// A currency to format with when the shop has no active currency (amounts as stored, two decimals).
fn fallback_currency(code: &str) -> Currency {
    Currency {
        code: CurrencyCode::parse(code)
            .or_else(|_| CurrencyCode::parse("USD"))
            .expect("USD is a valid code"),
        name: code.to_string(),
        symbol: String::new(),
        precision: 2,
        symbol_first: false,
        thousands: ",".into(),
        exchange_rate: ExchangeRate::one(),
        is_base: true,
    }
}

/// Context of a listing screen (S01, S03).
///
/// AI-DLC: unit storefront · story US-storefront-jinja-rendering-contract
#[derive(Debug, Serialize)]
pub struct ListingContext {
    /// Common variables.
    #[serde(flatten)]
    pub common: CommonContext,
    /// Page title.
    pub title: String,
    /// Meta keywords.
    pub keyword: String,
    /// Meta description.
    pub description: String,
    /// Products of the page with paging facts.
    pub products: Value,
    /// Pager of the base screens.
    pub pagination: Value,
    /// Chosen sort and filters.
    pub filter_sort: Value,
    /// Layout page.
    pub layout_page: &'static str,
    /// Breadcrumbs.
    pub breadcrumbs: Vec<Value>,
    /// Category of a category page.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub category: Option<Value>,
    /// Brand of a brand page.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub brand: Option<Value>,
    /// Tag of a tag page.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tag: Option<Value>,
    /// Search keyword.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub search_keyword: Option<String>,
    /// Brands offered by the filter bar.
    pub filter_brands: Vec<Value>,
    /// Sort choices offered by the filter bar.
    pub sort_choices: Vec<Value>,
    /// Robots meta of the page (search pages are not indexed).
    pub seo: Value,
    /// Storefront script of the base screens.
    pub shop_script_url: String,
    /// Data of the blocks on the page.
    pub block_data: Map<String, Value>,
}

/// What a listing page is about besides the shopper's filters.
///
/// AI-DLC: unit storefront · story US-LW-005
pub struct ListingSpec {
    /// Screen (S01 or S03).
    pub screen: ScreenId,
    /// Title.
    pub title: String,
    /// Meta keywords.
    pub keyword: String,
    /// Meta description.
    pub description: String,
    /// Breadcrumb trail after home.
    pub trail: Vec<(String, String)>,
    /// Filter the page pins (category, tag, brand page).
    pub pinned: ListingFilter,
    /// `category` / `brand` / `tag` of the data map.
    pub subject: Option<(&'static str, Value)>,
    /// What the page head is computed from (route name, route URL, SEO content).
    pub seo: SeoPage,
}

/// What a listing page tells the head: its route name, route URL, whether the public URL has the suffix, and
/// the content shown (`(type, id)`).
///
/// AI-DLC: unit seo · story US-SEO-002
pub fn listing_seo(route: &'static str, url: String, suffixed: bool, content: Option<(&str, &str)>) -> SeoPage {
    SeoPage {
        suffixed,
        subject: content.map(|(kind, id)| (kind.to_string(), id.to_string())),
        ..SeoPage::new(route, url, String::new())
    }
}

/// The head of a shop page: `page` with the screen's breadcrumbs (`{title, url}` values) as JSON-LD steps.
///
/// AI-DLC: unit seo · story US-SEO-005
pub async fn seo_head(shop: &ShopPage, mut page: SeoPage, breadcrumbs: &[Value]) -> SeoHead {
    if page.breadcrumbs.is_empty() {
        page.breadcrumbs = breadcrumbs
            .iter()
            .map(|item| Crumb {
                name: item["title"].as_str().unwrap_or_default().to_string(),
                url: item["url"].as_str().filter(|url| !url.is_empty()).map(str::to_string),
            })
            .collect();
    }
    head(&shop.page, page).await
}

/// A screen of the shop other than a listing: what its head and frame say.
///
/// AI-DLC: unit storefront · story US-storefront-jinja-rendering-contract
pub struct ScreenSpec<'a> {
    /// Screen.
    pub screen: ScreenId,
    /// Title, already translated.
    pub title: String,
    /// Route name, as the search engine rules know it (`customer.login`…).
    pub route: &'static str,
    /// URL of the page.
    pub url: String,
    /// Whether its published address carries the suffix of the store's pages.
    pub suffixed: bool,
    /// Breadcrumbs between home and the title.
    pub trail: Vec<(&'a str, &'a str)>,
}

/// Renders `spec` with the variables `own` on top of the common ones; a page about a customer or a checkout is never
/// kept by a cache.
///
/// # Errors
///
/// Rendering failures.
///
/// AI-DLC: unit storefront · story US-storefront-jinja-rendering-contract
pub async fn private_screen(
    shop: ShopPage,
    spec: ScreenSpec<'_>,
    own: Map<String, Value>,
) -> laravel::Result<Response> {
    let mut trail = spec.trail.clone();
    trail.push((spec.title.as_str(), ""));
    let breadcrumbs = shop.breadcrumbs(&trail).await;
    let page = SeoPage {
        suffixed: spec.suffixed,
        ..SeoPage::new(spec.route, spec.url, spec.title.clone())
    };
    let seo = seo_head(&shop, page, &breadcrumbs).await;
    let Value::Object(mut context) = serde_json::to_value(&shop.page.common)? else {
        return Err(laravel::Error::msg("the common context must serialize to an object"));
    };
    context.insert("title".into(), json!(spec.title));
    context.insert(
        "layout_page".into(),
        json!(spec.screen.layout_page().unwrap_or_default()),
    );
    context.insert("breadcrumbs".into(), json!(breadcrumbs));
    context.insert("seo".into(), serde_json::to_value(&seo)?);
    context.insert(
        "shop_script_url".into(),
        json!(crate::storefront::infrastructure::routes::script_url()),
    );
    context.insert("block_data".into(), Value::Object(shop.page.block_data));
    context.extend(own);
    let response = render_screen(spec.screen, context, shop.page.render).await?;
    Ok(response.with_header("cache-control", "no-store, private"))
}

/// Addresses of a listing page with other choices. They repeat only what the shop reads from an address: with many brands,
/// whatever else a visitor put there would come back many times over.
struct ListingLinks {
    /// Address without its query string.
    base: String,
    /// The shopper's choices, as the shop understood them.
    kept: Vec<(&'static str, String)>,
}

impl ListingLinks {
    /// Links from the page `request` asked for with `query`; `sort` and `range` are what was read from it.
    fn new(request: &Request, query: &ListingQuery, sort: SortKey, range: PriceRange) -> Self {
        let brands = query.brand.as_deref().unwrap_or_default().split(',').take(MAX_BRANDS);
        let brands: Vec<&str> = brands
            .map(str::trim)
            .filter(|alias| alias.chars().count() <= ALIAS_MAX)
            .collect();
        let keyword = query
            .keyword
            .as_deref()
            .map(crate::storefront::domain::search::tokenizer::keyword);
        let kept = [
            ("keyword", keyword.unwrap_or_default()),
            ("filter_sort", sort.token().to_string()),
            ("price", range.token()),
            ("brand", brands.join(",")),
        ];
        Self {
            base: request.url().to_string(),
            kept: kept.into_iter().filter(|(_, value)| !value.is_empty()).collect(),
        }
    }

    /// The page with `changes` in place of what was chosen; an empty value stays, as "none of them".
    fn with(&self, changes: &[(&'static str, String)]) -> String {
        let mut query: Vec<_> = self
            .kept
            .iter()
            .filter(|(name, _)| changes.iter().all(|(changed, _)| changed != name))
            .cloned()
            .collect();
        query.extend(changes.iter().cloned());
        with_query(&self.base, &query)
    }
}

/// Renders a listing page.
///
/// # Errors
///
/// Database failures.
///
/// AI-DLC: unit storefront · story US-storefront-catalog-listing-scales
pub async fn listing(
    shop: ShopPage,
    request: &Request,
    query: ListingQuery,
    spec: ListingSpec,
) -> laravel::Result<Response> {
    // WHY neither with hidden prices: the order of the products, or which of them a range keeps, would tell them.
    let priced = shop.settings.sale.show_price;
    let sort = Some(SortKey::parse(query.filter_sort.as_deref()))
        .filter(|sort| priced || !sort.by_price())
        .unwrap_or_default();
    let range = PriceRange::parse(query.price.as_deref().filter(|_| priced));
    let (price_min, price_max) = range.in_base(shop.currency.exchange_rate.value());
    let mut filter = ListingFilter {
        price_min,
        price_max,
        sort,
        in_stock_only: !shop.settings.list_out_of_stock && shop.settings.sale.manage_stock,
        ..spec.pinned.clone()
    };
    if let Some(aliases) = query.brand.as_deref().filter(|value| !value.trim().is_empty()) {
        // WHY: an unknown alias matches nothing instead of dropping the filter (Logical Design §11 #10).
        let ids: std::collections::BTreeSet<String> = aliases
            .split(',')
            .take(MAX_BRANDS)
            .filter_map(|alias| shop.taxonomy.brand(alias.trim()))
            .map(|b| b.id.clone())
            .collect();
        filter.brands = Some(ids.into_iter().collect());
    }
    let keyword = query
        .keyword
        .as_deref()
        .map(crate::storefront::domain::search::tokenizer::keyword)
        .filter(|value| !value.trim().is_empty());
    let store = shop.page.store.as_str().to_string();
    let lang = shop.page.locale.as_str().to_string();
    let per_page = shop.settings.page_size;
    let current = query.page.min(MAX_PAGE);
    let (ids, total) = match keyword.as_deref() {
        None => {
            let found = page(&store, &lang, &filter, current, per_page, shop.now).await?;
            (found.ids, found.total)
        }
        Some(raw) => match resolve(raw).await? {
            KeywordMatch::NoKeyword => {
                let found = page(&store, &lang, &filter, current, per_page, shop.now).await?;
                (found.ids, found.total)
            }
            KeywordMatch::Nothing => (Vec::new(), 0),
            KeywordMatch::Like(pattern) => {
                filter.like = Some(pattern);
                let found = page(&store, &lang, &filter, current, per_page, shop.now).await?;
                (found.ids, found.total)
            }
            KeywordMatch::Terms(terms) => {
                let hits = ranked(&terms, SearchMode::Storefront, &store, &lang, SEARCH_CANDIDATES).await?;
                let candidates: Vec<String> = hits.iter().map(|hit| hit.id.clone()).collect();
                if sort != SortKey::Default {
                    filter.ids = Some(candidates);
                    let found = page(&store, &lang, &filter, current, per_page, shop.now).await?;
                    (found.ids, found.total)
                } else {
                    // WHY: `ranked` already keeps active products of the store with a text in the language; only other
                    // filters need the listing query (a long `IN` list is costly).
                    let plain = ListingFilter {
                        sort: filter.sort,
                        ..ListingFilter::default()
                    };
                    let kept: std::collections::HashSet<String> = if filter == plain {
                        candidates.into_iter().collect()
                    } else {
                        keep_matching(&store, &lang, &filter, &candidates)
                            .await?
                            .into_iter()
                            .collect()
                    };
                    let shape = SearchShape {
                        sorted: false,
                        filtered: filter != plain,
                        multi_store: false,
                    };
                    // WHY: score first, then shop sort, then newest — inside the relevance window as everywhere else
                    // (ADR PHP product-search-db-index; Logical Design §5.7).
                    let mut ordered = order_window(hits.into_iter().filter(|hit| kept.contains(&hit.id)).collect());
                    if shape.uses_window() {
                        ordered.truncate(RELEVANCE_WINDOW);
                    }
                    let total = u64::try_from(ordered.len()).unwrap_or(u64::MAX);
                    let skip =
                        usize::try_from(current.saturating_sub(1).saturating_mul(per_page)).unwrap_or(usize::MAX);
                    let take = usize::try_from(per_page).unwrap_or(usize::MAX);
                    (ordered.into_iter().skip(skip).take(take).collect(), total)
                }
            }
        },
    };
    let items = cards(&shop.cards(), &ids).await?;
    let last = total.div_ceil(per_page.max(1)).max(1);
    let suffixed = spec.seo.suffixed;
    // WHY: the request path lost its language and suffix in the SEO middleware; page links use the public form.
    let links = ListingLinks::new(request, &query, sort, range);
    let page_url = |number: u64| storefront_url(&links.with(&[("page", number.to_string())]), suffixed);
    // Following a chosen brand again takes it off; either way the list starts from its first page.
    let chosen_brands: Vec<&str> = query
        .brand
        .as_deref()
        .unwrap_or_default()
        .split(',')
        .take(MAX_BRANDS)
        .map(str::trim)
        .collect();
    let brand_url = |alias: &str| {
        let brand = if chosen_brands.contains(&alias) { "" } else { alias };
        storefront_url(
            &links.with(&[("brand", brand.to_string()), ("page", "1".to_string())]),
            suffixed,
        )
    };
    let (sort_name, order) = sort.sort_and_order();
    let trail: Vec<(&str, &str)> = spec
        .trail
        .iter()
        .map(|(title, url)| (title.as_str(), url.as_str()))
        .collect();
    let breadcrumbs = shop.breadcrumbs(&trail).await;
    let sort_choices = sort_choices(&shop, &links, sort).await;
    let seo_page = SeoPage {
        title: spec.title,
        description: Some(spec.description),
        keyword: Some(spec.keyword),
        ..spec.seo
    };
    let seo = seo_head(&shop, seo_page, &breadcrumbs).await;
    let context = ListingContext {
        title: seo.title.clone(),
        keyword: seo.keywords.clone().unwrap_or_default(),
        description: seo.description.clone().unwrap_or_default(),
        products: json!({
            "items": items,
            "total": total,
            "per_page": per_page,
            "current_page": current,
            "last_page": last,
            "prev_url": (current > 1).then(|| page_url(current - 1)),
            "next_url": (current < last).then(|| page_url(current + 1)),
        }),
        pagination: json!({
            "current": current,
            "last": last,
            "pages": pager(current, last).into_iter().map(|n| json!({ "number": n, "url": page_url(n) })).collect::<Vec<_>>(),
            "previous_url": (current > 1).then(|| page_url(current - 1)),
            "next_url": (current < last).then(|| page_url(current + 1)),
        }),
        filter_sort: json!({
            "value": sort.token(),
            "sort": sort_name,
            "order": order,
            "per_page": per_page,
            "price": range.token(),
            "price_min": range.min.map(|v| v.to_string()).unwrap_or_default(),
            "price_max": range.max.map(|v| v.to_string()).unwrap_or_default(),
            "brand": query.brand.clone().unwrap_or_default(),
        }),
        layout_page: spec.screen.layout_page().unwrap_or("shop_product_list"),
        breadcrumbs,
        category: spec
            .subject
            .as_ref()
            .filter(|(key, _)| *key == "category")
            .map(|(_, value)| value.clone()),
        brand: spec
            .subject
            .as_ref()
            .filter(|(key, _)| *key == "brand")
            .map(|(_, value)| value.clone()),
        tag: spec
            .subject
            .as_ref()
            .filter(|(key, _)| *key == "tag")
            .map(|(_, value)| value.clone()),
        search_keyword: keyword.clone(),
        filter_brands: shop
            .taxonomy
            .brands
            .iter()
            .map(|brand| {
                json!({
                    "name": brand.name,
                    "alias": brand.alias,
                    "url": brand_url(&brand.alias),
                    "selected": chosen_brands.contains(&brand.alias.as_str()),
                })
            })
            .collect(),
        sort_choices,
        seo: serde_json::to_value(&seo)?,
        shop_script_url: crate::storefront::infrastructure::routes::script_url(),
        block_data: shop.page.block_data,
        common: shop.page.common,
    };
    render_screen(spec.screen, context, shop.page.render).await
}

/// Sort choices of the filter bar, with their labels and whether chosen.
async fn sort_choices(shop: &ShopPage, links: &ListingLinks, chosen: SortKey) -> Vec<Value> {
    let mut choices = Vec::with_capacity(SortKey::CHOICES.len());
    for choice in SortKey::CHOICES {
        if choice.by_price() && !shop.settings.sale.show_price {
            continue;
        }
        choices.push(json!({
            "value": choice.token(),
            "label": shop.t(sort_label(choice)).await,
            "selected": choice == chosen,
            "url": links.with(&[("filter_sort", choice.token().to_string()), ("page", "1".to_string())]),
        }));
    }
    choices
}

/// Translation key of a sort choice (S-Cart PHP's `filter_sort.*` labels).
fn sort_label(choice: SortKey) -> &'static str {
    match choice {
        SortKey::Default => "filter_sort.sort",
        SortKey::IdDesc => "filter_sort.id_desc",
        SortKey::IdAsc => "filter_sort.id_asc",
        SortKey::SoldDesc => "filter_sort.best_selling",
        SortKey::PriceAsc => "filter_sort.price_asc",
        SortKey::PriceDesc => "filter_sort.price_desc",
        SortKey::NameAsc => "filter_sort.name_asc",
    }
}

/// Page numbers around `current` (at most 7).
pub(super) fn pager(current: u64, last: u64) -> Vec<u64> {
    let start = current.saturating_sub(3).max(1);
    let end = (start + 6).min(last);
    (start..=end).collect()
}

/// Cards for `ids` on a prepared page (home blocks, related products).
///
/// # Errors
///
/// Database failures.
pub async fn page_cards(shop: &ShopPage, ids: &[String]) -> laravel::Result<Vec<ProductCard>> {
    cards(&shop.cards(), ids).await
}

#[cfg(test)]
mod tests {
    use gp247_front::frontend_template_dev::testing::assert_screen_context;

    use super::*;

    fn listing(screen: ScreenId, category: Option<Value>, brand: Option<Value>) -> ListingContext {
        ListingContext {
            common: CommonContext::default(),
            title: "All".into(),
            keyword: String::new(),
            description: String::new(),
            products: json!({ "items": [], "total": 0, "per_page": 20, "current_page": 1, "last_page": 1, "prev_url": null, "next_url": null }),
            pagination: json!({}),
            filter_sort: json!({ "sort": "", "order": "", "per_page": 20, "price_min": "", "price_max": "" }),
            layout_page: "shop_product_list",
            breadcrumbs: Vec::new(),
            category,
            brand,
            tag: None,
            search_keyword: None,
            filter_brands: Vec::new(),
            sort_choices: Vec::new(),
            seo: json!({}),
            shop_script_url: String::new(),
            block_data: Map::new(),
        }
        .with_screen(screen)
    }

    impl ListingContext {
        fn with_screen(mut self, screen: ScreenId) -> Self {
            self.layout_page = screen.layout_page().unwrap_or("shop_product_list");
            self
        }
    }

    #[test]
    fn listing_contexts_have_every_data_map_key() {
        assert_screen_context(ScreenId::ProductList, &listing(ScreenId::ProductList, None, None), &[]);
        let category = Some(json!({ "id": "c", "name": "C", "url": "/category/c", "image_url": "" }));
        assert_screen_context(
            ScreenId::ProductList,
            &listing(ScreenId::ProductList, category, None),
            &["category"],
        );
        let brand = Some(json!({ "id": "b", "name": "B", "url": "/brand/b", "image_url": "" }));
        assert_screen_context(
            ScreenId::ProductList,
            &listing(ScreenId::ProductList, None, brand),
            &["brand"],
        );
        assert_screen_context(ScreenId::ShopSearch, &listing(ScreenId::ShopSearch, None, None), &[]);
        let searched = ListingContext {
            search_keyword: Some("shirt".into()),
            ..listing(ScreenId::ShopSearch, None, None)
        };
        assert_screen_context(ScreenId::ShopSearch, &searched, &["keyword"]);
    }

    #[test]
    fn the_pager_shows_seven_pages_around_the_current_one() {
        assert_eq!(pager(1, 3), [1, 2, 3]);
        assert_eq!(pager(10, 20), [7, 8, 9, 10, 11, 12, 13]);
        assert_eq!(pager(1, 1), [1]);
    }
}
