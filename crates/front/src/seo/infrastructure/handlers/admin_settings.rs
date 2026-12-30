//! Admin screens "Meta & JSON-LD" (`seo_meta`: robots.txt, JSON-LD switch, verification codes, title templates,
//! IndexNow) and "Sitemap.xml" (`seo_sitemap`: sources, excluded aliases, rebuild) of the administrator's store.
// @aidlc-unit seo
// @aidlc-story US-SEO-004
// @aidlc-story US-SEO-site-verification
// @aidlc-story US-SEO-title-template
// @aidlc-story US-SEO-indexnow
// @aidlc-adr ADR-seo-admin-panel-integration

use gp247_core::admin_shell::AdminUser;
use gp247_core::admin_shell::application::store_scoped::AdminStore;
use gp247_core::admin_shell::application::translator::translator;
use gp247_core::admin_shell::domain::admin_path::AdminPath;
use gp247_core::admin_shell::infrastructure::handlers::auth::STATUS_FLASH;
use gp247_core::admin_shell::infrastructure::handlers::store_info::STORE_INFO_PATH;
use gp247_core::compat_foundation::infrastructure::provider::CoreConfig;
use gp247_core::compat_foundation::infrastructure::routes::normalize_prefix;
use gp247_core::rbac::application::access::AdminAccess;
use laravel::auth::Auth;
use laravel::inertia::{self, Page, props};
use laravel::prelude::*;
use laravel::validation::InvalidInput;
use serde::Serialize;

use crate::seo::application::config::{keys, settings};
use crate::seo::application::registry::registry;
use crate::seo::application::settings::save;
use crate::seo::application::{indexnow, sitemap};
use crate::seo::domain::robots_txt::{MAX_LEN, default_text};
use crate::seo::domain::title::{TEMPLATE_MAX, is_valid_template};
use crate::seo::domain::verification::{is_token, normalize_input};

/// Configuration code of the "Meta & JSON-LD" settings (as in S-Cart PHP).
const META_CODE: &str = "seo_meta_settings";
/// Configuration code of the "Sitemap.xml" settings.
const SITEMAP_CODE: &str = "seo_sitemap_settings";
/// Title template key of pages without a content type.
const DEFAULT_TEMPLATE: &str = "default";

/// A title template field of the screen.
#[derive(Debug, Serialize)]
struct TemplateField {
    kind: String,
    label: String,
    value: String,
}

/// The "Meta & JSON-LD" screen.
///
/// # Errors
///
/// Database or translation failures.
///
/// AI-DLC: unit seo · story US-SEO-site-verification
pub async fn meta(scope: AdminStore, auth: Auth<AdminUser>) -> laravel::Result<Page> {
    let store = scope.store();
    let current = settings(store).await;
    let admin_prefix = laravel::config().section::<CoreConfig>().admin_prefix.clone();
    let robots = current
        .get(keys::ROBOTS_TXT)
        .filter(|text| !text.trim().is_empty())
        .map_or_else(|| default_text(&admin_prefix), str::to_string);
    let mut templates: Vec<TemplateField> = registry()
        .await
        .content_types()
        .iter()
        .map(|kind| TemplateField {
            kind: kind.key.clone(),
            label: kind.label.clone(),
            value: current.title_template(&kind.key),
        })
        .collect();
    templates.push(TemplateField {
        kind: DEFAULT_TEMPLATE.to_string(),
        label: "admin.seo.title_template_default".to_string(),
        value: current.title_template(DEFAULT_TEMPLATE),
    });
    Ok(inertia::render(
        "front::seo/MetaSettings",
        props! {
            "robotsTxt" => robots,
            "jsonldEnabled" => current.on_unless_zero(keys::JSONLD_ENABLED),
            "verifyGoogle" => current.text(keys::VERIFY_GOOGLE),
            "verifyBing" => current.text(keys::VERIFY_BING),
            "titleTemplates" => templates,
            "indexNow" => props! {
                "enabled" => indexnow::enabled(store).await,
                "key" => indexnow::key(store).await,
            },
            "limits" => props! { "robots" => MAX_LEN, "template" => TEMPLATE_MAX },
            "storeInfoUrl" => store_info_url(&auth, &admin_prefix).await?,
        },
    ))
}

/// Address of the "Website information" screen, where the name, logo and share image the structured data shows are
/// edited; `None` for an administrator who may not open it.
async fn store_info_url(auth: &Auth<AdminUser>, admin_prefix: &str) -> laravel::Result<Option<String>> {
    let access = AdminAccess::for_user(auth.user().await?.as_ref()).await?;
    let allowed = AdminPath::parse(STORE_INFO_PATH).is_ok_and(|path| access.may_view(&path));
    Ok(allowed.then(|| format!("{}/{STORE_INFO_PATH}", normalize_prefix(admin_prefix))))
}

/// One title template as posted.
#[laravel::input]
pub struct TemplateForm {
    #[validate(max_length(50))]
    kind: String,
    #[serde(default)]
    #[validate(max_length(1000))]
    value: Option<String>,
}

/// The "Meta & JSON-LD" form.
#[laravel::input]
#[validate(authenticated)]
pub struct MetaForm {
    #[serde(default)]
    #[validate(max_length(5000))]
    robots_txt: Option<String>,
    #[serde(default)]
    jsonld_enabled: Option<bool>,
    #[serde(default)]
    #[validate(max_length(1000))]
    verify_google: Option<String>,
    #[serde(default)]
    #[validate(max_length(1000))]
    verify_bing: Option<String>,
    #[serde(default)]
    #[validate(max_items(100))]
    title_templates: Vec<TemplateForm>,
}

/// `value` without control characters (line breaks kept) and outer spaces.
fn plain(value: &str) -> String {
    value
        .chars()
        .filter(|c| !c.is_control() || *c == '\n')
        .collect::<String>()
        .trim()
        .to_string()
}

/// Saves the "Meta & JSON-LD" settings; nothing is saved when a field is refused.
///
/// # Errors
///
/// Field errors; database failures.
///
/// AI-DLC: unit seo · story US-SEO-title-template
pub async fn save_meta(scope: AdminStore, Valid(form): Valid<MetaForm>) -> laravel::Result<Redirect> {
    let labels = translator().await?;
    let mut errors = InvalidInput::new();
    let mut pairs: Vec<(String, String)> = Vec::new();
    let robots = plain(form.robots_txt.as_deref().unwrap_or_default());
    // WHY: the screen pre-fills the default text; saving it back unchanged must not freeze it as a custom value
    // (the default follows the admin prefix).
    let admin_prefix = laravel::config().section::<CoreConfig>().admin_prefix.clone();
    let robots = if robots.trim() == default_text(&admin_prefix).trim() {
        String::new()
    } else {
        robots
    };
    if robots.chars().count() > MAX_LEN {
        errors.add("robots_txt", labels.get("admin.seo.robots_txt_too_long", &[]));
    }
    pairs.push((keys::ROBOTS_TXT.to_string(), robots));
    let enabled = if form.jsonld_enabled.unwrap_or(true) { "1" } else { "0" };
    pairs.push((keys::JSONLD_ENABLED.to_string(), enabled.to_string()));
    for (field, key, raw) in [
        ("verify_google", keys::VERIFY_GOOGLE, &form.verify_google),
        ("verify_bing", keys::VERIFY_BING, &form.verify_bing),
    ] {
        let token = normalize_input(raw.as_deref().unwrap_or_default());
        if !token.is_empty() && !is_token(&token) {
            errors.add(field, labels.get("admin.seo.verify_invalid", &[]));
        }
        pairs.push((key.to_string(), token));
    }
    let seo = registry().await;
    for template in &form.title_templates {
        let known = template.kind == DEFAULT_TEMPLATE || seo.content_type(&template.kind).is_some();
        if !known {
            continue;
        }
        let value = plain(template.value.as_deref().unwrap_or_default());
        if !is_valid_template(&value) {
            errors.add(
                format!("title_templates.{}", template.kind),
                labels.get(
                    "admin.seo.title_template_invalid",
                    &[("max", &TEMPLATE_MAX.to_string())],
                ),
            );
        }
        pairs.push((format!("{}{}", keys::TITLE_TEMPLATE, template.kind), value));
    }
    if !errors.is_empty() {
        return Err(errors.into());
    }
    save(scope.store(), META_CODE, &pairs).await?;
    inertia::flash(STATUS_FLASH, labels.get("action.update_success", &[]))?;
    Ok(Redirect::to(route!(meta)?))
}

/// The IndexNow switch.
#[laravel::input]
#[validate(authenticated)]
pub struct IndexNowForm {
    #[serde(default)]
    enabled: Option<bool>,
    #[serde(default)]
    regenerate: Option<bool>,
}

/// Switches IndexNow on or off, or gives the store a new key.
///
/// # Errors
///
/// Database failures.
///
/// AI-DLC: unit seo · story US-SEO-indexnow
pub async fn save_indexnow(scope: AdminStore, Valid(form): Valid<IndexNowForm>) -> laravel::Result<Redirect> {
    let labels = translator().await?;
    indexnow::configure(
        scope.store(),
        form.enabled.unwrap_or(false),
        form.regenerate.unwrap_or(false),
    )
    .await?;
    inertia::flash(STATUS_FLASH, labels.get("action.update_success", &[]))?;
    Ok(Redirect::to(route!(meta)?))
}

/// A sitemap source of the screen.
#[derive(Debug, Serialize)]
struct SourceField {
    key: String,
    label: String,
    enabled: bool,
}

/// The "Sitemap.xml" screen.
///
/// # Errors
///
/// Database or translation failures.
///
/// AI-DLC: unit seo · story US-SEO-004
pub async fn sitemap_settings(scope: AdminStore) -> laravel::Result<Page> {
    let current = settings(scope.store()).await;
    let sources: Vec<SourceField> = registry()
        .await
        .sitemap_sources()
        .iter()
        .map(|source| SourceField {
            key: source.key.clone(),
            label: source.label.clone(),
            enabled: current.on_unless_zero(&source.toggle_key),
        })
        .collect();
    Ok(inertia::render(
        "front::seo/SitemapSettings",
        props! {
            "sources" => sources,
            "excludeAliases" => current.text(keys::SITEMAP_EXCLUDE),
            "sitemapUrl" => laravel::url::to("/sitemap.xml"),
            "limits" => props! { "exclude" => MAX_LEN },
        },
    ))
}

/// The "Sitemap.xml" form.
#[laravel::input]
#[validate(authenticated)]
pub struct SitemapForm {
    #[serde(default)]
    #[validate(max_items(200))]
    enabled_sources: Vec<String>,
    #[serde(default)]
    #[validate(max_length(5000))]
    exclude_aliases: Option<String>,
}

/// Saves the sitemap settings and refreshes the store's sitemap; only registered sources can be switched.
///
/// # Errors
///
/// Field errors; database failures.
///
/// AI-DLC: unit seo · story US-SEO-004
pub async fn save_sitemap(scope: AdminStore, Valid(form): Valid<SitemapForm>) -> laravel::Result<Redirect> {
    let labels = translator().await?;
    let exclude = plain(form.exclude_aliases.as_deref().unwrap_or_default());
    if exclude.chars().count() > MAX_LEN {
        let mut errors = InvalidInput::new();
        errors.add("exclude_aliases", labels.get("admin.seo.exclude_aliases_too_long", &[]));
        return Err(errors.into());
    }
    let mut pairs = vec![(keys::SITEMAP_EXCLUDE.to_string(), exclude)];
    for source in registry().await.sitemap_sources() {
        let on = form.enabled_sources.contains(&source.key);
        pairs.push((source.toggle_key.clone(), if on { "1" } else { "0" }.to_string()));
    }
    save(scope.store(), SITEMAP_CODE, &pairs).await?;
    sitemap::changed(scope.store()).await;
    inertia::flash(STATUS_FLASH, labels.get("action.update_success", &[]))?;
    Ok(Redirect::to(route!(sitemap_settings)?))
}

/// Empty body of the rebuild button.
#[laravel::input]
#[validate(authenticated)]
pub struct RebuildForm {}

/// Rebuilds the store's sitemap now.
///
/// # Errors
///
/// Translation failures.
///
/// AI-DLC: unit seo · story US-SEO-004
pub async fn rebuild_sitemap(scope: AdminStore, Valid(_form): Valid<RebuildForm>) -> laravel::Result<Redirect> {
    let labels = translator().await?;
    sitemap::changed(scope.store()).await;
    inertia::flash(STATUS_FLASH, labels.get("admin.seo.sitemap_rebuilt", &[]))?;
    Ok(Redirect::to(route!(sitemap_settings)?))
}
