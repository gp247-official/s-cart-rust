//! The theme work of a sandbox process — render a screen, check a package — with the server's side of both.
// @aidlc-unit frontend-template-dev
// @aidlc-story US-frontend-template-dev-render-process-isolation
// @aidlc-story US-frontend-template-dev-jinja-package-format
// @aidlc-adr ADR-frontend-template-dev-render-process-isolation

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use gp247_core::plugin_manager::application::sandbox::pool::{SandboxError, SandboxJob, SandboxPool};
use gp247_core::plugin_manager::application::sandbox::{AskServer, SandboxTask, SandboxTasks};
use minijinja::Environment;
use serde::{Deserialize, Serialize};

use super::sandbox_host::{Question, SandboxHost};
use super::screen_job::{RegisteredPartial, ScreenJob, ScreenOutcome, add_partials};
use super::theme_engine::{EngineLimits, EngineServices, InstalledPackage, ThemeHost, ThemeSource, build_environment};
use super::validator::{ValidatedPackage, validate_package};

/// Name of the task that renders a screen.
const RENDER: &str = "render-screen";
/// Name of the task that checks a template package.
const CHECK: &str = "check-template";
/// Longest problem of a package that is reported, in characters.
const MAX_PROBLEM_CHARS: usize = 1000;
/// Environments one process keeps; a site rarely uses more templates at once, and their memory counts.
const MAX_ENVIRONMENTS: usize = 4;

/// Every sandbox task of an application with a storefront.
///
/// AI-DLC: unit frontend-template-dev · story US-frontend-template-dev-render-process-isolation
pub fn sandbox_tasks() -> SandboxTasks {
    SandboxTasks::with([
        Arc::new(RenderScreen::default()) as Arc<dyn SandboxTask>,
        Arc::new(CheckTemplate),
    ])
}

/// What the server tells a process about the engine, the same for every page until something is installed.
///
/// AI-DLC: unit frontend-template-dev · story US-frontend-template-dev-render-process-isolation
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct EngineSetup {
    /// Changes when the environments must be built again.
    pub stamp: String,
    /// Limits of the engine.
    pub limits: EngineLimits,
    /// `APP_DEBUG`.
    pub debug: bool,
    /// Block and hook partials of the crates.
    pub partials: Vec<RegisteredPartial>,
}

/// A page to render.
#[derive(Serialize, Deserialize)]
struct PageOrder<J, S> {
    setup: S,
    labels_version: u64,
    job: J,
}

/// Environments by package key and version (`None`: the base screens alone).
type Environments = HashMap<Option<(String, String)>, Arc<Environment<'static>>>;

/// The engine a process keeps between pages.
struct Engine {
    stamp: String,
    host: Arc<SandboxHost>,
    environments: Environments,
}

impl Engine {
    fn new(setup: &EngineSetup) -> Self {
        Self {
            stamp: setup.stamp.clone(),
            host: Arc::new(SandboxHost::new(setup.debug)),
            environments: HashMap::new(),
        }
    }

    /// The environment of `package`, else of the base screens alone.
    fn environment(&mut self, setup: &EngineSetup, package: Option<&InstalledPackage>) -> Arc<Environment<'static>> {
        let key = package.map(|p| (p.key.clone(), p.version.as_str().to_string()));
        if self.environments.len() >= MAX_ENVIRONMENTS && !self.environments.contains_key(&key) {
            self.environments.clear();
        }
        let host: Arc<dyn ThemeHost> = self.host.clone();
        self.environments
            .entry(key)
            .or_insert_with(|| {
                let own = package.map(|package| ThemeSource::Package(package.clone()));
                let sources: Vec<_> = own.into_iter().chain([ThemeSource::Base]).collect();
                let mut env = build_environment(Arc::from(sources), &setup.limits, host);
                add_partials(&mut env, &setup.partials);
                Arc::new(env)
            })
            .clone()
    }
}

/// Renders screens; keeps the compiled views between pages.
#[derive(Default)]
struct RenderScreen {
    engine: Mutex<Option<Engine>>,
}

impl SandboxTask for RenderScreen {
    fn name(&self) -> &'static str {
        RENDER
    }

    fn run(&self, payload: &[u8], server: &Arc<dyn AskServer>) -> Result<Vec<u8>, String> {
        let order: PageOrder<ScreenJob, EngineSetup> =
            serde_json::from_slice(payload).map_err(|error| error.to_string())?;
        let mut kept = self.engine.lock().unwrap_or_else(PoisonError::into_inner);
        if kept.as_ref().is_none_or(|engine| engine.stamp != order.setup.stamp) {
            *kept = Some(Engine::new(&order.setup));
        }
        let Some(engine) = kept.as_mut() else {
            return Err("the engine was not built".to_string());
        };
        engine.host.start_page(server.clone(), order.labels_version);
        // WHY both now: the base environment is cheap until one of its views is used, and building it inside the
        // render would need the engine a second time.
        let base = engine.environment(&order.setup, None);
        let env = engine.environment(&order.setup, order.job.package());
        let outcome = order.job.run(&env, &|| base.clone());
        serde_json::to_vec(&outcome).map_err(|error| error.to_string())
    }
}

/// Renders `job` in a sandbox process; `services` answer what its templates ask, in the current request.
///
/// # Errors
///
/// [`SandboxError`].
///
/// AI-DLC: unit frontend-template-dev · story US-frontend-template-dev-render-process-isolation
pub async fn render_in_sandbox(
    pool: &SandboxPool,
    services: &EngineServices,
    setup: &EngineSetup,
    job: &ScreenJob,
) -> Result<ScreenOutcome, SandboxError> {
    let labels_version = services
        .translations
        .as_ref()
        .map_or(0, |store| store.versioned_snapshot().1);
    let order = PageOrder {
        setup,
        labels_version,
        job,
    };
    let payload = encode(&order)?;
    let owner = job.owner();
    let page = SandboxJob::page(&owner, RENDER, &payload, setup.limits.timeout);
    let answer = pool
        .run(page, &mut |name, payload| Question::answer(services, name, payload))
        .await?;
    decode(&answer)
}

/// A package to check.
#[derive(Serialize, Deserialize)]
struct CheckOrder {
    dir: PathBuf,
    limits: EngineLimits,
    debug: bool,
}

/// Checks a template package: compiles every view and renders every screen with sample data.
struct CheckTemplate;

impl SandboxTask for CheckTemplate {
    fn name(&self) -> &'static str {
        CHECK
    }

    fn run(&self, payload: &[u8], server: &Arc<dyn AskServer>) -> Result<Vec<u8>, String> {
        let order: CheckOrder = serde_json::from_slice(payload).map_err(|error| error.to_string())?;
        let host = Arc::new(SandboxHost::new(order.debug));
        host.start_page(server.clone(), 0);
        serde_json::to_vec(&validate_package(&order.dir, host, &order.limits)).map_err(|error| error.to_string())
    }
}

/// Checks the package in `dir` in a sandbox process, within `timeout`.
///
/// # Errors
///
/// [`SandboxError`]; the inner error lists the problems of the package.
///
/// AI-DLC: unit frontend-template-dev · story US-frontend-template-dev-render-process-isolation
pub async fn check_in_sandbox(
    pool: &SandboxPool,
    services: &EngineServices,
    dir: &Path,
    limits: &EngineLimits,
    timeout: Duration,
) -> Result<Result<ValidatedPackage, Vec<String>>, SandboxError> {
    let payload = encode(&CheckOrder {
        dir: dir.to_path_buf(),
        limits: *limits,
        debug: services.debug,
    })?;
    let answer = pool
        .run(SandboxJob::check(CHECK, &payload, timeout), &mut |name, payload| {
            Question::answer(services, name, payload)
        })
        .await?;
    let checked: Result<ValidatedPackage, Vec<String>> = decode(&answer)?;
    Ok(checked.map_err(|problems| problems.iter().map(|problem| shorten(problem)).collect()))
}

/// `problem` without what a package may add to it at will: it is shown to the administrator and kept in the log.
fn shorten(problem: &str) -> String {
    if problem.chars().count() <= MAX_PROBLEM_CHARS {
        return problem.to_string();
    }
    let start: String = problem.chars().take(MAX_PROBLEM_CHARS).collect();
    format!("{start}…")
}

/// `value` as JSON.
fn encode(value: &impl Serialize) -> Result<Vec<u8>, SandboxError> {
    serde_json::to_vec(value).map_err(|error| SandboxError::Failed(error.to_string()))
}

/// The value in the JSON `bytes`.
fn decode<T: serde::de::DeserializeOwned>(bytes: &[u8]) -> Result<T, SandboxError> {
    serde_json::from_slice(bytes).map_err(|error| SandboxError::Failed(error.to_string()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn long_problems_are_cut_at_a_whole_character() {
        assert_eq!(shorten("views/a.html: bad"), "views/a.html: bad");
        let long = shorten(&"é".repeat(MAX_PROBLEM_CHARS * 3));
        assert_eq!(long.chars().count(), MAX_PROBLEM_CHARS + 1);
        assert!(long.ends_with('…'));
    }
}
