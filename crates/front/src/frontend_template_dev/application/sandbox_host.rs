//! The application as a template sees it from inside a sandbox process: every question goes to the server, which
//! answers it in the request the page belongs to. Labels of a language and base views are kept between pages, URLs for
//! the page only.
// @aidlc-unit frontend-template-dev
// @aidlc-story US-frontend-template-dev-render-process-isolation
// @aidlc-adr ADR-frontend-template-dev-render-process-isolation
// @aidlc-adr ADR-frontend-template-dev-route-and-asset-helpers

use std::collections::{BTreeMap, HashMap};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use gp247_core::compat_foundation::application::translation::replace_placeholders;
use gp247_core::kernel::Locale;
use gp247_core::plugin_manager::application::sandbox::AskServer;
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};

use super::routes::RouteArgs;
use super::theme_host::{EngineServices, ThemeHost};

/// A question a template asks the server.
///
/// AI-DLC: unit frontend-template-dev · story US-frontend-template-dev-render-process-isolation
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Question {
    /// Every label of a language.
    Labels(Locale),
    /// URL of a route: name, positional and named arguments, dry run.
    Route(String, Vec<String>, Vec<(String, String)>, bool),
    /// URL of a package asset: key, version, path.
    PackageAsset(String, String, String),
    /// URL of a file of a declarative plugin: key, version, path.
    PluginAsset(String, String, String),
    /// URL of a base asset: path, dry run.
    BaseAsset(String, bool),
    /// Source of a base view.
    BaseView(String),
}

/// Name every question travels under.
const QUESTION: &str = "theme";

impl Question {
    /// Answers the question in `payload` from `services`, as JSON.
    ///
    /// # Errors
    ///
    /// The message for the template, as [`ThemeHost`] gives it.
    ///
    /// AI-DLC: unit frontend-template-dev · story US-frontend-template-dev-render-process-isolation
    pub fn answer(services: &EngineServices, name: &str, payload: &[u8]) -> Result<Vec<u8>, String> {
        if name != QUESTION {
            return Err(format!("unexpected question `{name}`"));
        }
        let question: Self = serde_json::from_slice(payload).map_err(|error| error.to_string())?;
        let json = match question {
            Self::Labels(locale) => {
                let labels = services
                    .translations
                    .as_ref()
                    .map(|store| store.snapshot().dictionary(&locale, &[""]));
                serde_json::to_vec(&labels.unwrap_or_default())
            }
            Self::Route(name, positional, named, dry_run) => {
                serde_json::to_vec(&services.route(&name, &RouteArgs { positional, named }, dry_run)?)
            }
            Self::PackageAsset(key, version, path) => {
                serde_json::to_vec(&services.package_asset(&key, &version, &path)?)
            }
            Self::PluginAsset(key, version, path) => serde_json::to_vec(&services.plugin_asset(&key, &version, &path)?),
            Self::BaseAsset(path, dry_run) => serde_json::to_vec(&services.base_asset(&path, dry_run)?),
            Self::BaseView(name) => serde_json::to_vec(&services.base_view(&name)?),
        };
        json.map_err(|error| error.to_string())
    }
}

/// Labels of one language, by key.
type Labels = Arc<BTreeMap<String, String>>;

/// What the host remembers.
#[derive(Default)]
struct Memory {
    /// The server of the current job.
    server: Option<Arc<dyn AskServer>>,
    /// Version of the labels the page asks for.
    labels_version: u64,
    /// Labels by language, with their version.
    labels: HashMap<Locale, (u64, Labels)>,
    /// URLs answered for the current page.
    urls: HashMap<Question, String>,
}

/// The server, asked from a sandbox process.
///
/// AI-DLC: unit frontend-template-dev · story US-frontend-template-dev-render-process-isolation
#[derive(Default)]
pub struct SandboxHost {
    debug: bool,
    memory: Mutex<Memory>,
}

impl SandboxHost {
    /// A host for pages rendered with `debug`.
    pub fn new(debug: bool) -> Self {
        Self {
            debug,
            memory: Mutex::default(),
        }
    }

    /// Starts a page: questions go to `server`, labels are the ones of `labels_version`.
    pub fn start_page(&self, server: Arc<dyn AskServer>, labels_version: u64) {
        let mut memory = self.memory();
        memory.server = Some(server);
        memory.labels_version = labels_version;
        memory.urls.clear();
    }

    fn memory(&self) -> MutexGuard<'_, Memory> {
        self.memory.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Asks the server `question`.
    fn ask<T: DeserializeOwned>(&self, question: &Question) -> Result<T, String> {
        let server = self.memory().server.clone().ok_or("no page is being rendered")?;
        let payload = serde_json::to_vec(question).map_err(|error| error.to_string())?;
        let answer = server.ask(QUESTION, &payload)?;
        serde_json::from_slice(&answer).map_err(|error| error.to_string())
    }

    /// The URL `question` asks for, asked once per page.
    fn url(&self, question: Question) -> Result<String, String> {
        if let Some(url) = self.memory().urls.get(&question) {
            return Ok(url.clone());
        }
        let url: String = self.ask(&question)?;
        self.memory().urls.insert(question, url.clone());
        Ok(url)
    }

    /// Labels of `locale`, asked again only when their version moved.
    fn labels(&self, locale: &Locale) -> Labels {
        {
            let memory = self.memory();
            if let Some((version, labels)) = memory.labels.get(locale)
                && *version == memory.labels_version
            {
                return labels.clone();
            }
        }
        // WHY an empty map on failure: `t()` then prints the key, as without translations; the page still renders.
        let labels: Labels = Arc::new(self.ask(&Question::Labels(locale.clone())).unwrap_or_default());
        let mut memory = self.memory();
        let version = memory.labels_version;
        memory.labels.insert(locale.clone(), (version, labels.clone()));
        labels
    }
}

impl ThemeHost for SandboxHost {
    fn debug(&self) -> bool {
        self.debug
    }

    fn translate(&self, locale: &Locale, key: &str, params: &[(&str, &str)]) -> String {
        match self.labels(locale).get(key) {
            Some(text) => replace_placeholders(text, params),
            None => key.to_string(),
        }
    }

    fn route(&self, name: &str, args: &RouteArgs, dry_run: bool) -> Result<String, String> {
        self.url(Question::Route(
            name.to_string(),
            args.positional.clone(),
            args.named.clone(),
            dry_run,
        ))
    }

    fn package_asset(&self, key: &str, version: &str, path: &str) -> Result<String, String> {
        self.url(Question::PackageAsset(
            key.to_string(),
            version.to_string(),
            path.to_string(),
        ))
    }

    fn plugin_asset(&self, key: &str, version: &str, path: &str) -> Result<String, String> {
        self.url(Question::PluginAsset(
            key.to_string(),
            version.to_string(),
            path.to_string(),
        ))
    }

    fn base_asset(&self, path: &str, dry_run: bool) -> Result<String, String> {
        self.url(Question::BaseAsset(path.to_string(), dry_run))
    }

    /// Not kept here: the engine keeps every view it compiled.
    fn base_view(&self, name: &str) -> Result<Option<String>, String> {
        self.ask(&Question::BaseView(name.to_string()))
    }
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::{AtomicUsize, Ordering};

    use super::*;
    use crate::frontend_template_dev::application::render::base_public;
    use crate::frontend_template_dev::application::routes::ThemeRoutes;

    /// A server answering from `services` in the same process, counting the questions.
    struct Direct {
        services: EngineServices,
        asked: AtomicUsize,
    }

    impl AskServer for Direct {
        fn ask(&self, question: &str, payload: &[u8]) -> Result<Vec<u8>, String> {
            self.asked.fetch_add(1, Ordering::Relaxed);
            Question::answer(&self.services, question, payload)
        }
    }

    fn server() -> Arc<Direct> {
        let mut routes = ThemeRoutes::default();
        routes
            .register("front.home", "test", Arc::new(|_| Ok("/".to_string())))
            .unwrap();
        Arc::new(Direct {
            services: EngineServices {
                routes: Arc::new(routes),
                base_public: Some(base_public()),
                ..EngineServices::default()
            },
            asked: AtomicUsize::new(0),
        })
    }

    #[test]
    fn answers_are_the_ones_the_server_gives_its_own_templates() {
        let server = server();
        let host = SandboxHost::new(false);
        host.start_page(server.clone(), 1);
        let args = RouteArgs::default();
        for (name, dry_run) in [("front.home", true), ("front.unknown", true), ("front.home", false)] {
            assert_eq!(
                host.route(name, &args, dry_run),
                server.services.route(name, &args, dry_run)
            );
        }
        for path in ["gp247-components.css", "missing.css"] {
            assert_eq!(host.base_asset(path, true), server.services.base_asset(path, true));
        }
        for view in ["layout.html", "screen/nowhere.html"] {
            assert_eq!(host.base_view(view), server.services.base_view(view));
        }
        assert_eq!(
            host.package_asset("Mini", "1.0", "a.css"),
            server.services.package_asset("Mini", "1.0", "a.css")
        );
        assert_eq!(
            host.plugin_asset("Promo", "1.0", "a.css"),
            server.services.plugin_asset("Promo", "1.0", "a.css")
        );
    }

    #[test]
    fn a_url_is_asked_once_per_page_and_labels_once_per_version() {
        let server = server();
        let host = SandboxHost::new(false);
        let asked = || server.asked.swap(0, Ordering::Relaxed);
        let page = |version| {
            host.start_page(server.clone(), version);
            for _ in 0..3 {
                host.route("front.home", &RouteArgs::default(), true).unwrap();
                assert_eq!(host.translate(&Locale::fallback(), "cart.add", &[]), "cart.add");
            }
        };
        page(1);
        assert_eq!(asked(), 2);
        page(1);
        assert_eq!(asked(), 1, "the labels are still known");
        page(2);
        assert_eq!(asked(), 2, "a new version of the labels is asked for");
    }

    #[test]
    fn nothing_is_answered_outside_a_page_or_to_a_stranger() {
        let host = SandboxHost::new(true);
        assert!(host.debug());
        assert!(host.base_view("layout.html").is_err());
        assert!(Question::answer(&server().services, "files", b"{}").is_err());
        assert!(Question::answer(&server().services, QUESTION, b"not json").is_err());
    }
}
