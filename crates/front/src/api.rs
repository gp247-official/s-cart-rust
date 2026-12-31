//! Reading routes of the site's content in REST API v2: what the site is, its banners and its pages.
// @aidlc-unit compat-foundation
// @aidlc-story US-CMP-api-v2-contract
// @aidlc-story US-CMP-api-public-field-allowlist
// @aidlc-story US-RBAC-api-route-permission
// @aidlc-adr ADR-compat-foundation-api-route-seam
// @aidlc-adr ADR-compat-foundation-api-resource-contract

use gp247_core::admin_shell::AdminRegistry;
use gp247_core::admin_shell::application::admin_locale::active_languages;
use gp247_core::compat_foundation::application::api::reading::{Matches, Reader, Record, contains};
use gp247_core::compat_foundation::application::api::resource::{Audience, Field, Filter, Resource, Test, Texts};
use gp247_core::compat_foundation::infrastructure::api::handlers::reading::{Readable, languages, read};
use gp247_core::compat_foundation::infrastructure::api::mount_api;
use gp247_core::compat_foundation::infrastructure::store_context::current_store;
use gp247_core::kernel::StoreId;
use gp247_core::rbac::domain::api_access::ApiRouteAccess;
use laravel::container::Registrar;
use laravel::db::{self, col};
use laravel::prelude::{Inject, Json};
use serde_json::{Value, json};

use crate::storefront::domain::rich_content::clean;

/// Version of the API these routes belong to.
const API_VERSION: &str = "2";

/// A banner.
pub static BANNER: Resource = Resource {
    kind: "banner",
    table: "gp247_front_banner",
    texts: None,
    fields: &[
        Field::text("id"),
        Field::text("name"),
        Field::text("image"),
        Field::text("url"),
        Field::text("target"),
        Field::text("html"),
        Field::text("type"),
        Field::integer("sort"),
        Field::integer("status"),
        Field::text("store_id"),
        Field::time("created_at"),
        Field::time("updated_at"),
        Field::integer("click").for_admin(),
    ],
    includes: &[],
    filters: &[Filter {
        name: "type",
        test: Test::TextIs("type"),
        audience: Audience::Everyone,
    }],
    sorts: &["sort", "created_at"],
};

/// A page the owner wrote.
pub static PAGE: Resource = Resource {
    kind: "page",
    table: "gp247_front_page",
    texts: Some(Texts {
        table: "gp247_front_page_description",
        key: "page_id",
    }),
    fields: &[
        Field::text("id"),
        Field::text("alias"),
        Field::text("image"),
        Field::words("name"),
        Field::words("keyword"),
        Field::words("description"),
        Field::words("content").on_detail(),
        Field::integer("status"),
        Field::text("store_id"),
        Field::time("created_at"),
        Field::time("updated_at"),
    ],
    includes: &[],
    filters: &[],
    sorts: &["created_at"],
};

/// Banners, found by name.
pub struct Banners;

impl Readable for Banners {
    const RESOURCE: &'static Resource = &BANNER;

    async fn search(_reader: &Reader, rows: db::Builder, term: &str) -> laravel::Result<Matches> {
        Ok(rows.filter(contains("name", term)).into())
    }

    async fn complete(reader: &Reader, records: &mut [Record]) -> laravel::Result<()> {
        clean_for_visitors(reader, records, "html");
        Ok(())
    }
}

/// Pages, found by title in any language. A visitor is told those with a text in the language of the store.
pub struct Pages;

impl Readable for Pages {
    const RESOURCE: &'static Resource = &PAGE;

    async fn rows(reader: &Reader) -> laravel::Result<db::Builder> {
        if reader.view.admin {
            return Ok(reader.scoped(&PAGE));
        }
        let written = db::table("gp247_front_page_description")
            .select(["page_id"])
            .filter(col("lang").eq(reader.site_locale.as_str()));
        Ok(reader.active(&PAGE).filter(col("id").is_in(written)))
    }

    async fn search(_reader: &Reader, rows: db::Builder, term: &str) -> laravel::Result<Matches> {
        let named = db::table("gp247_front_page_description")
            .select(["page_id"])
            .filter(contains("name", term));
        Ok(rows.filter(col("id").is_in(named)).into())
    }

    async fn complete(reader: &Reader, records: &mut [Record]) -> laravel::Result<()> {
        clean_for_visitors(reader, records, "content");
        Ok(())
    }
}

/// Cleans the HTML told as `name`. Applications print it as it is, like the site itself, which shows it cleaned; an
/// administrator is told what is stored.
fn clean_for_visitors(reader: &Reader, records: &mut [Record], name: &str) {
    if reader.view.admin {
        return;
    }
    for record in records {
        if let Some(html) = record.text(name).map(clean) {
            record.set(name, json!(html));
        }
    }
}

/// What the site offers: version of the API, parts installed, languages and store.
///
/// # Errors
///
/// Database failures.
///
/// AI-DLC: unit compat-foundation · story US-CMP-api-v2-contract
pub async fn meta(registry: Inject<AdminRegistry>) -> laravel::Result<Json<Value>> {
    let store = current_store().unwrap_or_else(StoreId::root);
    let (locale, _) = languages(&store, None).await?;
    let codes: Vec<String> = active_languages()
        .await?
        .into_iter()
        .map(|language| language.code)
        .collect();
    // WHY a slash: applications look for the names S-Cart PHP gives the same parts.
    let packages: Vec<String> = registry
        .packages()
        .iter()
        .map(|package| package.name.replacen("gp247-", "gp247/", 1))
        .collect();
    Ok(Json(json!({ "data": {
        "api_version": API_VERSION,
        "packages": packages,
        "languages": codes,
        "locale": locale.as_str(),
        "store_id": store.as_str(),
    } })))
}

/// Mounts the routes.
///
/// AI-DLC: unit compat-foundation · story US-CMP-api-package-route-registration
pub fn register(app: &mut Registrar) {
    mount_api(app, |api| {
        api.front(|route| {
            route.get("/meta", meta);
        });
        api.public(|route| {
            read::<Banners, false>(route, "banner");
            read::<Pages, false>(route, "page");
        });
        api.admin(ApiRouteAccess::read("banner"), |route| {
            read::<Banners, true>(route, "banner")
        });
        api.admin(ApiRouteAccess::read("page"), |route| read::<Pages, true>(route, "page"));
    });
}
