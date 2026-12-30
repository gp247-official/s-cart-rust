//! The single gateway storefront handlers render screens through: resolve the package, pre-render blocks and
//! hooks, render the screen, and fall back to the base screens or a static error page instead of failing.
// @aidlc-unit frontend-template-dev
// @aidlc-story US-TPL-template-vendor-resident
// @aidlc-story US-frontend-template-dev-jinja-package-format
// @aidlc-adr ADR-frontend-template-dev-screen-resolution-fallback
// @aidlc-adr ADR-frontend-template-dev-named-blocks-and-hooks
// @aidlc-story US-frontend-template-dev-render-process-isolation
// @aidlc-adr ADR-frontend-template-dev-render-process-isolation

use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

use gp247_core::compat_foundation::application::cache_version::VersionedMemo;
use gp247_core::compat_foundation::infrastructure::store_context::current_store;
use gp247_core::compat_foundation::infrastructure::translations::{CoreTranslations, current_locale};
use gp247_core::kernel::{Currency, Locale, StoreId};
use gp247_core::plugin_manager::application::active::ActiveExtensions;
use gp247_core::plugin_manager::application::records::EXTENSIONS_CACHE_GROUP;
use gp247_core::plugin_manager::application::sandbox::pool::{SandboxError, SandboxPool};
use gp247_core::plugin_manager::domain::sandbox::StrikeBook;
use gp247_core::plugin_manager::domain::tier::ExtensionGroup;
use laravel::embed::Embedded;
use laravel::http::{IntoResponse, Response, StatusCode};
use laravel::prelude::Session;
use laravel::view::Html;
use minijinja::Environment;
use serde::Serialize;

use super::bundled_template::{BundledTemplate, materialize};
use super::extensions::LockedExtensions;
use super::hook_data::{PlanRequest, plan_hooks};
use super::installer::check_shipped_package;
use super::layout_blocks::active_blocks;
use super::plugin_context::plugin_packages;
use super::render_pool::RenderPool;
use super::resolver::{InstalledIndex, TemplateSelection, scan_installed, scan_installed_selected, store_template_key};
use super::sandbox_tasks::{EngineSetup, render_in_sandbox};
use super::screen_job::{
    RegisteredPartial, STATIC_ERROR_PAGE, ScreenJob, ScreenOutcome, ScreenParts, add_partials, registered_partials,
};
use super::theme_engine::{
    EngineLimits, EngineServices, InstalledPackage, RenderError, RenderState, ThemeSource, build_environment,
};
use crate::frontend_template_dev::domain::screen::ScreenId;

/// Cache version group of installed templates; the installer bumps it.
pub const TEMPLATES_GROUP: &str = "front:templates";
/// How often a process checks the shared version of installed templates, in milliseconds.
const TEMPLATES_TICK_MS: u64 = 1000;

/// Base screens of the platform, embedded in the binary.
///
/// AI-DLC: unit frontend-template-dev · story US-TPL-template-vendor-resident
pub fn base_views() -> Embedded {
    laravel::embed!("resources/theme/base")
}

/// Public assets of the crate (`/vendor/front/...`), including the base screens' `theme/` files.
///
/// AI-DLC: unit frontend-template-dev · story US-TPL-template-vendor-resident
pub fn base_public() -> Embedded {
    laravel::embed!("public")
}

/// Settings of the theme engine, read from the front configuration.
///
/// AI-DLC: unit frontend-template-dev · story US-TPL-template-vendor-resident
#[derive(Debug, Clone)]
pub struct ThemeSettings {
    /// Directory of installed packages.
    pub storage: PathBuf,
    /// Template used when the store's template is empty or not installed.
    pub default_key: String,
    /// Render limits.
    pub limits: EngineLimits,
    /// Path prefix of the storefront, for package asset URLs.
    pub asset_prefix: String,
    /// `APP_DEBUG`.
    pub debug: bool,
    /// Render threads (`0` = one per CPU).
    pub workers: usize,
    /// Longest an extension may take to build the data of its hook partial.
    pub hook_data_timeout: std::time::Duration,
}

/// Request values a screen needs besides its data.
///
/// AI-DLC: unit frontend-template-dev · story US-frontend-template-dev-jinja-package-format
#[derive(Clone, Default)]
pub struct RenderRequest {
    csrf_token: Option<String>,
    locale: Option<Locale>,
    currency: Option<Currency>,
    session: Option<Session>,
    query: BTreeMap<String, String>,
}

impl std::fmt::Debug for RenderRequest {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        // WHY: the CSRF token and the session are secrets of the visitor; never print them.
        f.debug_struct("RenderRequest")
            .field("locale", &self.locale)
            .field("currency", &self.currency)
            .field("session", &self.session.is_some())
            .field("query", &self.query)
            .finish_non_exhaustive()
    }
}

impl RenderRequest {
    /// An empty request: no form token, the request's locale, no display currency.
    pub fn new() -> Self {
        Self::default()
    }

    /// The session's CSRF token, for `csrf_field()` (`session.token()` in the handler).
    #[must_use]
    pub fn with_csrf_token(mut self, token: impl Into<String>) -> Self {
        self.csrf_token = Some(token.into());
        self
    }

    /// Language of the page; defaults to the request's locale.
    #[must_use]
    pub fn with_locale(mut self, locale: Locale) -> Self {
        self.locale = Some(locale);
        self
    }

    /// Display currency, for `|money`.
    #[must_use]
    pub fn with_currency(mut self, currency: Currency) -> Self {
        self.currency = Some(currency);
        self
    }

    /// The visitor's session, for the data of extension hook partials (who is signed in, a refused form).
    ///
    /// AI-DLC: unit plugin-manager · story US-product-rating-storefront-hook
    #[must_use]
    pub fn with_session(mut self, session: Session) -> Self {
        self.session = Some(session);
        self
    }

    /// Query parameters of the page, for the data of extension hook partials (a page number).
    ///
    /// AI-DLC: unit plugin-manager · story US-product-rating-storefront-hook
    #[must_use]
    pub fn with_query(mut self, query: impl IntoIterator<Item = (String, String)>) -> Self {
        self.query = query.into_iter().collect();
        self
    }
}

type EnvironmentKey = Option<(String, String)>;
/// Built environments with the installed-templates version they were built for.
type EnvironmentCache = (Option<u64>, HashMap<EnvironmentKey, Arc<Environment<'static>>>);

/// Installed templates and the sandboxed environments built for them; one per application.
///
/// AI-DLC: unit frontend-template-dev · story US-TPL-template-vendor-resident
pub struct ThemeEngine {
    settings: ThemeSettings,
    services: Arc<EngineServices>,
    extensions: LockedExtensions,
    installed: VersionedMemo<Arc<InstalledIndex>>,
    environments: Mutex<EnvironmentCache>,
    /// Block and hook partials of the crates, compiled into every environment.
    partials: Vec<RegisteredPartial>,
    pool: RenderPool,
    active: Option<Arc<ActiveExtensions>>,
    /// Processes that render installed templates and plugin partials.
    sandbox: Option<Arc<SandboxPool>>,
    /// Pages of installed templates that keep breaking the limits.
    strikes: Mutex<StrikeBook>,
    /// The moment `strikes` counts from.
    started: Instant,
    /// Template versions the plugin manager ran when [`Self::installed`] last loaded.
    selection: Mutex<Option<TemplateSelection>>,
    /// Templates shipped in the binary, as declared.
    shipped: Vec<BundledTemplate>,
    /// The shipped templates once written and checked at start.
    bundled: tokio::sync::OnceCell<(Arc<[InstalledPackage]>, Vec<String>)>,
}

impl ThemeEngine {
    /// An engine reading packages from `settings.storage`.
    pub fn new(
        settings: ThemeSettings,
        extensions: LockedExtensions,
        translations: Option<Arc<CoreTranslations>>,
    ) -> Self {
        let services = Arc::new(EngineServices {
            translations,
            routes: extensions.routes.clone(),
            asset_prefix: settings.asset_prefix.clone(),
            base_public: Some(base_public()),
            extra_base: extensions.base_views.clone(),
            debug: settings.debug,
        });
        Self {
            pool: RenderPool::new(settings.workers),
            partials: registered_partials(&extensions),
            settings,
            services,
            extensions,
            installed: VersionedMemo::new(TEMPLATES_TICK_MS),
            environments: Mutex::new((None, HashMap::new())),
            active: None,
            sandbox: None,
            strikes: Mutex::default(),
            started: Instant::now(),
            selection: Mutex::new(None),
            shipped: Vec::new(),
            bundled: tokio::sync::OnceCell::new(),
        }
    }

    /// Serves `templates` shipped in the binary (prepared on first use, see [`Self::bundled_templates`]).
    ///
    /// AI-DLC: unit frontend-template-dev · story US-TPL-template-vendor-resident
    // @aidlc-adr ADR-frontend-template-dev-bundled-default-template
    #[must_use]
    pub fn with_bundled_templates(mut self, templates: Vec<BundledTemplate>) -> Self {
        self.shipped = templates;
        self
    }

    /// The shipped templates, written to the template storage and checked like an uploaded package the first time a
    /// screen, an asset or the admin needs them — never while a command starts the application, so a command run by
    /// another user (`gp247:env-init` as root or the host user) neither fails nor leaves files the server cannot
    /// replace. A template that cannot be written or fails the check is left out (the base screens serve) and
    /// reported by [`Self::bundled_problems`] and `gp247:doctor`.
    ///
    /// AI-DLC: unit frontend-template-dev · story US-TPL-template-vendor-resident
    // @aidlc-adr ADR-frontend-template-dev-bundled-default-template
    pub async fn bundled_templates(&self) -> Arc<[InstalledPackage]> {
        self.bundled_outcome().await.0.clone()
    }

    /// Number of templates shipped in the binary.
    pub fn shipped_count(&self) -> usize {
        self.shipped.len()
    }

    /// Problems of the shipped templates (empty when every one serves); prepares them first when needed.
    ///
    /// AI-DLC: unit frontend-template-dev · story US-TPL-template-vendor-resident
    pub async fn bundled_problems(&self) -> Vec<String> {
        self.bundled_outcome().await.1.clone()
    }

    /// The prepared shipped templates and the problems found, computed once.
    async fn bundled_outcome(&self) -> &(Arc<[InstalledPackage]>, Vec<String>) {
        self.bundled
            .get_or_init(|| async {
                let (packages, problems) = self.prepare_bundled(&self.settings.storage, self.settings.debug).await;
                for problem in &problems {
                    tracing::error!(%problem, "shipped template not served; the base screens stand in");
                }
                (Arc::from(packages), problems)
            })
            .await
    }

    /// Checks the shipped templates in a scratch copy, without touching the template storage (for `gp247:doctor`,
    /// which may run as another user than the server); returns the problems found.
    ///
    /// AI-DLC: unit frontend-template-dev · story US-TPL-template-vendor-resident
    pub async fn check_shipped(&self) -> Vec<String> {
        let scratch = std::env::temp_dir().join(format!("gp247-shipped-check-{}", laravel::str::random(12)));
        let (_, problems) = self.prepare_bundled(&scratch, false).await;
        let _cleanup = tokio::fs::remove_dir_all(&scratch).await;
        problems
    }

    /// Writes every shipped template under `storage` and checks it.
    async fn prepare_bundled(&self, storage: &Path, debug: bool) -> (Vec<InstalledPackage>, Vec<String>) {
        let mut packages = Vec::new();
        let mut problems = Vec::new();
        for template in &self.shipped {
            let (template, storage) = (*template, storage.to_path_buf());
            let dir = match tokio::task::spawn_blocking(move || materialize(&template, &storage, debug)).await {
                Ok(Ok(dir)) => dir,
                Ok(Err(problem)) => {
                    problems.push(problem);
                    continue;
                }
                Err(error) => {
                    problems.push(format!("shipped template could not be written: {error}"));
                    continue;
                }
            };
            match check_shipped_package(self, &dir).await {
                Ok(validated) => match InstalledPackage::from_manifest(&validated.manifest, dir) {
                    Some(package) => packages.push(package.shipped()),
                    None => problems.push(format!(
                        "shipped template {} has an invalid version",
                        validated.manifest.config_key
                    )),
                },
                Err(error) => problems.push(format!("shipped template in {}: {error}", dir.display())),
            }
        }
        (packages, problems)
    }

    /// Serves only the template versions the plugin manager activated (and the storefront partials of the
    /// declarative plugins running for the store) instead of the highest version on disk.
    ///
    /// AI-DLC: unit plugin-manager · story US-plugin-manager-extension-tiers
    #[must_use]
    pub fn with_active_extensions(mut self, active: Arc<ActiveExtensions>) -> Self {
        self.active = Some(active);
        self
    }

    /// Renders installed templates and plugin partials in the processes of `sandbox`; without it only what ships with
    /// the product is shown.
    ///
    /// AI-DLC: unit frontend-template-dev · story US-frontend-template-dev-render-process-isolation
    // @aidlc-adr ADR-frontend-template-dev-render-process-isolation
    #[must_use]
    pub fn with_sandbox(mut self, sandbox: Arc<SandboxPool>) -> Self {
        self.sandbox = Some(sandbox);
        self
    }

    /// The processes for installed packages, when present.
    pub fn sandbox(&self) -> Option<&SandboxPool> {
        self.sandbox.as_deref()
    }

    /// What a sandbox process needs to know about the engine.
    fn sandbox_setup(&self) -> EngineSetup {
        let version = self.installed.versioned_snapshot().map(|(_, version)| version);
        EngineSetup {
            stamp: format!("{version:?}"),
            limits: self.settings.limits,
            debug: self.settings.debug,
            partials: self.partials.clone(),
        }
    }

    /// The pages set aside, with the time to compare them to.
    fn strikes(&self) -> (std::sync::MutexGuard<'_, StrikeBook>, Duration) {
        let book = self.strikes.lock().unwrap_or_else(PoisonError::into_inner);
        (book, self.started.elapsed())
    }

    /// The plugin manager's running extensions, when present.
    pub fn active_extensions(&self) -> Option<&Arc<ActiveExtensions>> {
        self.active.as_ref()
    }

    /// Engine settings.
    pub fn settings(&self) -> &ThemeSettings {
        &self.settings
    }

    /// Directory of installed packages.
    pub fn storage(&self) -> &Path {
        &self.settings.storage
    }

    /// Services the sandbox functions use.
    pub fn services(&self) -> &Arc<EngineServices> {
        &self.services
    }

    /// Locked extension registries.
    pub fn extensions(&self) -> &LockedExtensions {
        &self.extensions
    }

    /// Threads renders and package checks run on.
    pub fn pool(&self) -> &RenderPool {
        &self.pool
    }

    /// Installed packages that are switched off, read from the storage each time: only the theme screen asks.
    pub async fn switched_off(&self) -> InstalledIndex {
        let Some(selection) = templates_switched(self.active.as_deref(), false).await else {
            return InstalledIndex::default();
        };
        let storage = self.settings.storage.clone();
        tokio::task::spawn_blocking(move || scan_installed_selected(&storage, &selection))
            .await
            .unwrap_or_default()
    }

    /// Installed packages, re-read when the shared version of [`TEMPLATES_GROUP`] (or, with the plugin
    /// manager, of its `extensions` group) moved.
    pub async fn installed(&self) -> Arc<InstalledIndex> {
        if let Some(active) = &self.active {
            let selection = selection_of(Some(active)).await;
            let mut last = self.selection.lock().unwrap_or_else(PoisonError::into_inner);
            if *last != selection {
                // WHY: the running versions changed (this process activated one, or the snapshot caught up with
                // another process); serve them now instead of after the shared-version check interval.
                self.installed.reset();
                *last = selection;
            }
        }
        let storage = self.settings.storage.clone();
        let active = self.active.clone();
        let bundled = self.bundled_templates().await;
        // WHY: with the plugin manager an activation bumps the `extensions` version, not the templates one.
        let group = if active.is_some() {
            EXTENSIONS_CACHE_GROUP
        } else {
            TEMPLATES_GROUP
        };
        let load = || async move {
            let selection = selection_of(active.as_deref()).await;
            tokio::task::spawn_blocking(move || {
                Arc::new(scan_with(&storage, selection.as_ref()).with_bundled(&bundled))
            })
            .await
            .map_err(|error| gp247_core::kernel::DomainError::invalid("templates", error.to_string()))
        };
        match self.installed.get(group, load).await {
            Ok(index) => index,
            Err(error) => {
                tracing::warn!(%error, "installed templates unavailable; using the base screens");
                Arc::new(InstalledIndex::default())
            }
        }
    }

    /// The package that renders `store`: its template when installed, else the default one; `None` when the platform
    /// base screens alone do.
    ///
    /// # Errors
    ///
    /// Database failures.
    ///
    /// AI-DLC: unit frontend-template-dev · story US-TPL-template-vendor-resident
    pub async fn package_of(&self, store: &StoreId) -> laravel::Result<Option<InstalledPackage>> {
        let key = store_template_key(store).await?;
        let index = self.installed().await;
        Ok(index.choose(key.as_deref(), &self.settings.default_key).cloned())
    }

    /// Makes the next [`Self::installed`] check the shared version at once (after this process installed).
    pub fn expire(&self) {
        self.installed.expire();
    }

    /// Scans the storage again and serves the result in this process without a shared version change; for an
    /// install the version store could not announce.
    pub async fn rescan(&self) {
        let storage = self.settings.storage.clone();
        if let Some(active) = &self.active {
            active.expire();
        }
        let selection = selection_of(self.active.as_deref()).await;
        let bundled = self.bundled_templates().await;
        match tokio::task::spawn_blocking(move || {
            Arc::new(scan_with(&storage, selection.as_ref()).with_bundled(&bundled))
        })
        .await
        {
            Ok(index) => self.installed.replace(index),
            Err(error) => tracing::warn!(%error, "installed templates could not be scanned again"),
        }
    }

    /// The environment of `package` (chain package → base), or of the base screens alone.
    pub fn environment(&self, package: Option<&InstalledPackage>) -> Arc<Environment<'static>> {
        let stamp = self.installed.versioned_snapshot().map(|(_, version)| version);
        let key = package.map(|p| (p.key.clone(), p.version.as_str().to_string()));
        let mut cache = self.environments.lock().unwrap_or_else(PoisonError::into_inner);
        if cache.0 != stamp {
            // WHY: a new install or removal may change which versions exist; environments are cheap to rebuild.
            *cache = (stamp, HashMap::new());
        }
        cache
            .1
            .entry(key)
            .or_insert_with(|| {
                let own = package.map(|package| ThemeSource::Package(package.clone()));
                let sources: Vec<_> = own.into_iter().chain([ThemeSource::Base]).collect();
                let mut env = build_environment(Arc::from(sources), &self.settings.limits, self.services.clone());
                add_partials(&mut env, &self.partials);
                Arc::new(env)
            })
            .clone()
    }
}

/// Renders `screen` with `context` for the current store and returns the page.
///
/// The store's template renders the screen; a screen it lacks comes from the platform base screens inside the
/// package layout; a screen that exists nowhere renders `screen/notfound` (404). In production a failing package
/// screen is rendered again from the base screens, and a failing base screen gives a static error page (500).
///
/// Whatever the product does not ship renders in a sandbox process; a page that uses too much memory or time there
/// ends the process and gives the static error page (ADR-frontend-template-dev-render-process-isolation).
///
/// # Errors
///
/// When the engine is not registered or `context` does not serialize to an object (programming errors).
///
/// AI-DLC: unit frontend-template-dev · story US-TPL-template-vendor-resident
pub async fn render_screen(
    screen: ScreenId,
    context: impl Serialize,
    request: RenderRequest,
) -> laravel::Result<Response> {
    let engine = laravel::resolve::<ThemeEngine>().await?;
    let data = serde_json::to_value(context)?;
    if !data.is_object() {
        return Err(laravel::Error::msg("a screen context must serialize to an object"));
    }
    let job = screen_job(&engine, screen, data, request).await;
    let (status, markup) = if job.is_shipped() {
        render_in_server(&engine, job).await
    } else {
        render_installed(engine.into(), job).await
    };
    Ok(Html::raw(markup).with_status(status))
}

/// Renders `job`, which shows something the product does not ship, and sees it through when the visitor leaves.
///
/// WHY a task of its own: a visitor who leaves would otherwise end a good process each time, and a page that breaks the
/// limits would not be counted.
async fn render_installed(engine: Arc<ThemeEngine>, job: ScreenJob) -> (StatusCode, String) {
    let work = laravel::task::spawn(async move { render_in_process(&engine, job).await });
    work.await.unwrap_or_else(|error| {
        tracing::error!(%error, "the render of an installed template stopped");
        (StatusCode::INTERNAL_SERVER_ERROR, STATIC_ERROR_PAGE.to_string())
    })
}

/// `job` without what broke the limits too often lately: first the parts of plugins go, then the installed template.
fn without_set_aside(engine: &ThemeEngine, job: ScreenJob) -> ScreenJob {
    let (strikes, now) = engine.strikes();
    if !strikes.is_set_aside(&job.culprits(), now) {
        return job;
    }
    if !job.has_plugin_parts() {
        return job.shipped_only();
    }
    let job = job.without_plugin_parts();
    if strikes.is_set_aside(&job.culprits(), now) {
        job.shipped_only()
    } else {
        job
    }
}

/// Renders `job` in a sandbox process. What broke the limits three times lately, or what no process can render, gives
/// way to what the product ships.
///
/// AI-DLC: unit frontend-template-dev · story US-frontend-template-dev-render-process-isolation
async fn render_in_process(engine: &ThemeEngine, job: ScreenJob) -> (StatusCode, String) {
    let job = without_set_aside(engine, job);
    let Some(sandbox) = engine.sandbox().filter(|_| !job.is_shipped()) else {
        return render_in_server(engine, job.shipped_only()).await;
    };
    let culprits = job.culprits();
    match render_in_sandbox(sandbox, &engine.services, &engine.sandbox_setup(), &job).await {
        Ok(outcome) => {
            outcome.log(job.screen, &job.package_label());
            page_of(outcome)
        }
        Err(SandboxError::Busy) => {
            tracing::error!(page = %culprits, "every sandbox process is busy; the page was not rendered");
            (StatusCode::SERVICE_UNAVAILABLE, STATIC_ERROR_PAGE.to_string())
        }
        Err(SandboxError::LimitExceeded(reason)) => {
            let set_aside = {
                let (mut strikes, now) = engine.strikes();
                strikes.strike(&culprits, now)
            };
            tracing::error!(page = %culprits, reason, set_aside, "a page of an installed template or plugin broke the limits");
            (StatusCode::INTERNAL_SERVER_ERROR, STATIC_ERROR_PAGE.to_string())
        }
        Err(SandboxError::Unavailable(reason)) => {
            tracing::error!(page = %culprits, reason, "no sandbox process for installed templates and plugins; showing what the product ships");
            render_in_server(engine, job.shipped_only()).await
        }
        Err(SandboxError::Failed(reason)) => {
            tracing::error!(page = %culprits, reason, "a sandbox process could not do its work; showing what the product ships");
            render_in_server(engine, job.shipped_only()).await
        }
    }
}

/// Renders `job`, made of what the product ships, on the server's render threads.
async fn render_in_server(engine: &ThemeEngine, job: ScreenJob) -> (StatusCode, String) {
    let env = engine.environment(job.package());
    let base = engine.environment(None);
    let (screen, package) = (job.screen, job.package_label());
    // WHY logged there: a page that comes too late still says what went wrong.
    let render = move || {
        let outcome = job.run(&env, &|| base.clone());
        outcome.log(screen, &package);
        Ok(outcome)
    };
    match engine
        .pool
        .run(screen.view(), engine.settings.limits.timeout, render)
        .await
    {
        Ok(outcome) => page_of(outcome),
        Err(error) => {
            tracing::error!(%error, screen = screen.code(), "theme render did not complete");
            let status = if matches!(error, RenderError::Busy(_)) {
                StatusCode::SERVICE_UNAVAILABLE
            } else {
                StatusCode::INTERNAL_SERVER_ERROR
            };
            (status, STATIC_ERROR_PAGE.to_string())
        }
    }
}

/// Status and markup of `outcome`.
fn page_of(outcome: ScreenOutcome) -> (StatusCode, String) {
    let status = StatusCode::from_u16(outcome.status).unwrap_or(StatusCode::INTERNAL_SERVER_ERROR);
    (status, outcome.html)
}

/// The template versions the plugin manager serves (`None` without a plugin manager: the highest version on disk).
async fn selection_of(active: Option<&ActiveExtensions>) -> Option<TemplateSelection> {
    templates_switched(active, true).await
}

/// The active template versions that are switched `on` or off (`None` without a plugin manager).
async fn templates_switched(active: Option<&ActiveExtensions>, on: bool) -> Option<TemplateSelection> {
    let snapshot = active?.current().await;
    Some(
        snapshot
            .all()
            .iter()
            .filter(|e| e.group == ExtensionGroup::Templates && e.enabled_globally == on)
            .map(|e| (e.key.clone(), e.version.as_str().to_string()))
            .collect(),
    )
}

/// Scans the storage, keeping only the selected versions when a selection is given.
fn scan_with(storage: &Path, selection: Option<&TemplateSelection>) -> InstalledIndex {
    match selection {
        Some(selection) => scan_installed_selected(storage, selection),
        None => scan_installed(storage),
    }
}

/// Everything the render of `screen` needs for the current store: its template, layout blocks and environments.
async fn screen_job(
    engine: &ThemeEngine,
    screen: ScreenId,
    data: serde_json::Value,
    request: RenderRequest,
) -> ScreenJob {
    let store = current_store();
    let store_key = match &store {
        Some(store) => store_template_key(store).await.unwrap_or_else(|error| {
            tracing::warn!(%error, "store template unavailable; using the default template");
            None
        }),
        None => None,
    };
    let index = engine.installed().await;
    let package = index
        .choose(store_key.as_deref(), &engine.settings.default_key)
        .cloned();
    let snapshot = match engine.active.as_ref() {
        Some(active) => Some(active.current().await),
        None => None,
    };
    let plugin_partials = match (&store, &snapshot) {
        (Some(store), Some(snapshot)) => snapshot.partials(store),
        _ => Vec::new(),
    };
    let locale = request.locale.clone().unwrap_or_else(current_locale);
    let hooks = plan_hooks(
        &engine.extensions,
        &data,
        PlanRequest {
            store: store.as_ref(),
            snapshot: snapshot.as_deref(),
            locale: &locale,
            session: request.session.as_ref(),
            query: &request.query,
            timeout: engine.settings.hook_data_timeout,
        },
    )
    .await;
    // WHY (front-admin, ADR-front-admin-theme-options-storage): the store's saved option values replace the defaults.
    let package = super::theme_options::with_store_options(store.as_ref(), package).await;
    let blocks = match (&store, &package) {
        (Some(store), Some(package)) => active_blocks(store, &package.key).await.unwrap_or_else(|error| {
            tracing::warn!(%error, "layout blocks unavailable; rendering without them");
            Vec::new()
        }),
        _ => Vec::new(),
    };
    let job = ScreenJob::new(
        screen,
        data,
        ScreenParts {
            state: RenderState {
                locale,
                csrf_token: request.csrf_token,
                currency: request.currency,
                package,
                plugin: None,
                dry_run: false,
            },
            blocks,
            plugin_partials,
            plan: hooks,
        },
        &engine.extensions,
        engine.settings.limits.max_output_bytes,
        engine.settings.debug,
    );
    match (&store, &snapshot) {
        // WHY only then: most pages show no part of a plugin, and need no settings of one.
        (Some(store), Some(snapshot)) if job.has_plugin_parts() => {
            let plugins = plugin_packages(job.plugin_parts(), snapshot, store).await;
            job.with_plugins(plugins)
        }
        _ => job,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn render_requests_carry_their_values() {
        let request = RenderRequest::new()
            .with_csrf_token("abc")
            .with_locale(Locale::fallback());
        assert_eq!(request.csrf_token.as_deref(), Some("abc"));
        assert!(request.currency.is_none());
    }
}
