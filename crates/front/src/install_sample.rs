//! Content a new site starts with, so its owner sees a finished home page and an "About us" page to edit (S-Cart PHP
//! `DataFrontDefaultSeeder` and `setupStore` of GP247Front), and what other crates need to add theirs.
// @aidlc-unit installer-deploy
// @aidlc-story US-CLI-003
// @aidlc-story US-DEP-install-default-product-name
// @aidlc-adr ADR-installer-deploy-sample-content

use gp247_core::compat_foundation::application::cache_version::CacheStoreVersion;
use gp247_core::installer_deploy::domain::product::Product;
use gp247_core::installer_deploy::{InstallContext, InstallStep, RefreshFuture, StepFuture, StepKind};
use gp247_core::kernel::StoreId;
use laravel::db;

use crate::FrontConfig;
use crate::frontend_template_dev::domain::escape::escape_html;
use crate::frontend_template_dev::domain::screen::ScreenId;
use crate::frontend_template_dev::infrastructure::provider::{BANNER_BLOCK, WELCOME_BLOCK};
use crate::seo::application::urls::localized_url;
use crate::seo::domain::url_scheme::split_origin;
use crate::storefront::application::cms::CONTENT_GROUP;
use crate::storefront::infrastructure::routes::page_url;

/// Alias of the sample "About us" page.
const ABOUT: &str = "about";
/// Main banners, embedded in this crate and served under `/vendor/front/`, so the address stored with a banner stays
/// the same when a new version is installed.
const BANNERS: [&str; 2] = [
    "/vendor/front/images/banner/front-hero-1.jpg",
    "/vendor/front/images/banner/front-hero-2.jpg",
];

/// A page in one language.
#[derive(Debug, Clone, PartialEq, Eq)]
struct PageText {
    lang: &'static str,
    name: &'static str,
    keyword: &'static str,
    description: &'static str,
    content: String,
}

/// The home page record of S-Cart PHP: it carries the welcome text and stays switched off, as the home page itself is
/// made of layout blocks.
fn home_texts(product: &Product) -> Vec<PageText> {
    let labels = [
        ("Home page", "home page", "Website homepage"),
        ("Trang chủ", "trang chu, home", "Trang chủ website"),
        ("ホーム", "ホーム, トップページ", "ウェブサイトのトップページ"),
    ];
    product
        .welcome()
        .into_iter()
        .zip(labels)
        .map(|((lang, welcome), (name, keyword, description))| PageText {
            lang,
            name,
            keyword,
            description,
            content: format!("<h3>{}</h3>", escape_html(&welcome)),
        })
        .collect()
}

/// A page about the store for the owner to rewrite. It is public at once, so it says nothing untrue about the store.
fn about_texts(product: &Product) -> Vec<PageText> {
    let name = escape_html(product.store_name());
    vec![
        PageText {
            lang: "en",
            name: "About us",
            keyword: "about us",
            description: "About our store",
            content: format!(
                "<p>Thank you for visiting {name}.</p>\n<p>This is a sample page. Tell your customers here who you are, what you \
                 sell and how to reach you.</p>"
            ),
        },
        PageText {
            lang: "vi",
            name: "Giới thiệu",
            keyword: "gioi thieu",
            description: "Giới thiệu về cửa hàng",
            content: format!(
                "<p>Cảm ơn bạn đã ghé thăm {name}.</p>\n<p>Đây là trang mẫu. Hãy viết ở đây bạn là ai, bán những gì và khách hàng \
                 liên hệ với bạn bằng cách nào.</p>"
            ),
        },
        PageText {
            lang: "ja",
            name: "会社概要",
            keyword: "会社概要",
            description: "当店について",
            content: format!(
                "<p>{name} をご覧いただきありがとうございます。</p>\n<p>これはサンプルページです。お店の紹介、取り扱い商品、お問い合わせ方法を\
                 ここに記入してください。</p>"
            ),
        },
    ]
}

/// Adds the page `alias` of the root store with its texts, unless the store has a page with that alias.
async fn add_page(alias: &str, active: bool, texts: Vec<PageText>) -> laravel::Result<u64> {
    let store = StoreId::ROOT;
    let id = laravel::str::uuid7().to_string();
    let status = i32::from(active);
    let mut added = db::query!(
        "INSERT INTO gp247_front_page (id, alias, status, store_id, created_at, updated_at)
         SELECT {id}, {alias}, {status}, {store}, now(), now()
         WHERE NOT EXISTS (SELECT 1 FROM gp247_front_page WHERE store_id = {store} AND alias = {alias})"
    )
    .update()
    .await?;
    if added == 0 {
        return Ok(0);
    }
    for text in texts {
        let (lang, name, keyword, description, content) =
            (text.lang, text.name, text.keyword, text.description, text.content);
        added += db::query!(
            "INSERT INTO gp247_front_page_description (page_id, lang, name, keyword, description, content)
             VALUES ({id}, {lang}, {name}, {keyword}, {description}, {content})"
        )
        .update()
        .await?;
    }
    Ok(added)
}

/// Adds the main banners, unless the root store has any banner: next to the owner's own ones they would be noise.
async fn add_banners(product: &Product) -> laravel::Result<u64> {
    let store = StoreId::ROOT;
    if db::table("gp247_front_banner")
        .filter(db::col("store_id").eq(store))
        .exists()
        .await?
    {
        return Ok(0);
    }
    let mut added = 0;
    for (sort, image) in (1_i32..).zip(BANNERS) {
        let id = laravel::str::uuid7().to_string();
        // WHY the store name: the title shows on the banner and is read aloud instead of the picture.
        let name = product.store_name();
        added += db::query!(
            "INSERT INTO gp247_front_banner (id, name, image, url, target, type, status, sort, store_id, created_at, updated_at)
             VALUES ({id}, {name}, {image}, '', '_self', 'banner', 1, {sort}, {store}, now(), now())"
        )
        .update()
        .await?;
    }
    Ok(added)
}

/// Adds a menu link of the root store named by the label `name` to the storefront route `url`, unless the menu has a
/// link to that address. The address is kept without its host, so the site may change its domain.
///
/// # Errors
///
/// Database failures.
///
/// AI-DLC: unit installer-deploy · story US-CLI-003
pub async fn add_menu_link(name: &str, url: &str, sort: i32) -> laravel::Result<u64> {
    let store = StoreId::ROOT;
    let id = laravel::str::uuid7().to_string();
    let (_, url) = split_origin(url);
    db::query!(
        r#"INSERT INTO gp247_front_link (id, name, url, target, "group", status, sort, store_id, created_at, updated_at)
           SELECT {id}, {name}, {url}, '_self', 'menu', 1, {sort}, {store}, now(), now()
           WHERE NOT EXISTS
               (SELECT 1 FROM gp247_front_link WHERE store_id = {store} AND "group" = 'menu' AND url = {url})"#
    )
    .update()
    .await
}

/// A block view on the home page of a new site.
///
/// AI-DLC: unit installer-deploy · story US-CLI-003
#[derive(Debug, Clone, Copy)]
pub struct HomeBlock {
    /// Block view (`blocks/<view>.html`).
    pub view: &'static str,
    /// Name in the admin list.
    pub name: &'static str,
    /// Position in the layout.
    pub position: &'static str,
    /// Order inside the position, highest first.
    pub sort: i32,
}

/// Places `block` on the home page of the root store for the template a new site uses, unless that template already
/// has the view on its home page.
///
/// # Errors
///
/// Database failures.
///
/// AI-DLC: unit installer-deploy · story US-CLI-003
pub async fn add_home_block(block: HomeBlock) -> laravel::Result<u64> {
    let store = StoreId::ROOT;
    let id = laravel::str::uuid7().to_string();
    let template = laravel::config().section::<FrontConfig>().theme_default.clone();
    let page = ScreenId::Home.layout_page().unwrap_or("front_home");
    let HomeBlock {
        view,
        name,
        position,
        sort,
    } = block;
    db::query!(
        r#"INSERT INTO gp247_front_layout_block
               (id, name, position, page, "type", text, status, sort, store_id, template, created_at, updated_at)
           SELECT {id}, {name}, {position}, {page}, 'view', {view}, 1, {sort}, {store}, {template}, now(), now()
           WHERE NOT EXISTS
               (SELECT 1 FROM gp247_front_layout_block
                WHERE store_id = {store} AND template = {template} AND "type" = 'view' AND text = {view}
                  AND (trim(page) = '*' OR {page} = ANY(string_to_array(replace(page, ' ', ''), ','))))"#
    )
    .update()
    .await
}

/// Makes storefronts read links, banners and pages again.
///
/// # Errors
///
/// Cache failures.
///
/// AI-DLC: unit installer-deploy · story US-CLI-003
pub async fn refresh_content() -> laravel::Result<()> {
    CacheStoreVersion.bump(CONTENT_GROUP).await?;
    Ok(())
}

/// Pages, the menu link to "About us", banners and the front's home page blocks. The owner may change or delete all of
/// it, so no update brings it back.
pub(crate) struct SampleContent;

impl InstallStep for SampleContent {
    fn name(&self) -> &'static str {
        "front.sample_content"
    }

    fn kind(&self) -> StepKind {
        StepKind::Initial
    }

    fn run<'a>(&'a self, context: &'a InstallContext) -> StepFuture<'a> {
        Box::pin(async move {
            if !context.sample_content {
                return Ok(0);
            }
            let store = StoreId::ROOT;
            let mut added = add_page("home", false, home_texts(&context.product)).await?;
            added += add_page(ABOUT, true, about_texts(&context.product)).await?;
            // WHY only a page that opens: a prepared database may keep its own page switched off.
            let opens = db::query!(
                "SELECT 1 FROM gp247_front_page WHERE store_id = {store} AND alias = {ABOUT} AND status = 1"
            )
            .scalar::<i32>()
            .await?
            .is_some();
            // WHY optional: an application may leave the front's pages out (`GP247_FRONT_ROUTES=false`).
            if let Some(url) = page_url(ABOUT).filter(|_| opens) {
                added += add_menu_link("front.about", &localized_url(&url, None, true), 2).await?;
            }
            added += add_banners(&context.product).await?;
            added += add_home_block(HomeBlock {
                view: BANNER_BLOCK,
                name: "Main banners",
                position: "top",
                sort: 10,
            })
            .await?;
            added += add_home_block(HomeBlock {
                view: WELCOME_BLOCK,
                name: "Welcome text",
                position: "bottom",
                sort: 25,
            })
            .await?;
            Ok(added)
        })
    }

    fn refresh(&self) -> RefreshFuture<'_> {
        Box::pin(refresh_content())
    }
}

#[cfg(test)]
mod tests {
    use gp247_core::installer_deploy::domain::product::LOCALES;

    use super::*;

    #[test]
    fn both_pages_are_written_in_every_language_of_a_new_site() {
        let product = Product::declared("My shop", "");
        for texts in [home_texts(&product), about_texts(&product)] {
            assert_eq!(texts.iter().map(|text| text.lang).collect::<Vec<_>>(), LOCALES);
            assert!(texts.iter().all(|text| text.content.contains("My shop")));
        }
    }

    #[test]
    fn a_product_name_never_becomes_markup() {
        let product = Product::declared("<script>alert(1)</script>", "");
        for text in home_texts(&product).into_iter().chain(about_texts(&product)) {
            assert!(!text.content.contains("<script"), "{}", text.content);
        }
    }
}
