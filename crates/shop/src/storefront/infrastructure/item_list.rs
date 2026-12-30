//! S10: a list of categories or brands.
// @aidlc-unit storefront
// @aidlc-story US-storefront-jinja-rendering-contract
// @aidlc-adr ADR-storefront-catalog-read-model
// @aidlc-unit seo
// @aidlc-story US-SEO-001

use gp247_front::frontend_template_dev::application::render::render_screen;
use gp247_front::frontend_template_dev::domain::common_context::CommonContext;
use gp247_front::frontend_template_dev::domain::screen::ScreenId;
use laravel::http::Response;
use serde::Serialize;
use serde_json::{Map, Value};

use gp247_front::seo::application::head::SeoPage;

use super::respond::{ShopPage, seo_head};

/// One listed category or brand.
///
/// AI-DLC: unit storefront · story US-storefront-jinja-rendering-contract
#[derive(Debug, Clone, Serialize)]
pub struct Item {
    /// Name.
    pub name: String,
    /// Page URL.
    pub url: String,
    /// Image path.
    pub image_url: String,
}

/// Context of S10.
#[derive(Debug, Serialize)]
struct ItemListContext {
    #[serde(flatten)]
    common: CommonContext,
    title: String,
    #[serde(rename = "itemsList")]
    items_list: Vec<Item>,
    keyword: String,
    description: String,
    layout_page: &'static str,
    breadcrumbs: Vec<Value>,
    block_data: Map<String, Value>,
    seo: Value,
}

/// Renders S10.
///
/// # Errors
///
/// Render failures of the engine.
///
/// AI-DLC: unit storefront · story US-storefront-jinja-rendering-contract
pub async fn item_list(
    shop: ShopPage,
    title: String,
    items: Vec<Item>,
    route: (&'static str, String),
) -> laravel::Result<Response> {
    let breadcrumbs = shop.breadcrumbs(&[(title.as_str(), "")]).await;
    let seo = seo_head(&shop, SeoPage::new(route.0, route.1, title.clone()), &breadcrumbs).await;
    let context = ItemListContext {
        seo: serde_json::to_value(&seo)?,
        title,
        items_list: items,
        keyword: String::new(),
        description: String::new(),
        layout_page: ScreenId::ItemList.layout_page().unwrap_or("shop_item_list"),
        breadcrumbs,
        block_data: shop.page.block_data,
        common: shop.page.common,
    };
    render_screen(ScreenId::ItemList, context, shop.page.render).await
}

#[cfg(test)]
mod tests {
    use gp247_front::frontend_template_dev::testing::assert_screen_context;

    use super::*;

    #[test]
    fn the_item_list_context_has_every_data_map_key() {
        let context = ItemListContext {
            seo: Value::Null,
            common: CommonContext::default(),
            title: "Brands".into(),
            items_list: vec![Item {
                name: "Acme".into(),
                url: "/brand/acme".into(),
                image_url: String::new(),
            }],
            keyword: String::new(),
            description: String::new(),
            layout_page: "shop_item_list",
            breadcrumbs: Vec::new(),
            block_data: Map::new(),
        };
        assert_screen_context(ScreenId::ItemList, &context, &[]);
    }
}
