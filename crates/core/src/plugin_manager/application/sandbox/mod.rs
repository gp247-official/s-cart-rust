//! Work on views of installed packages, done in sandbox processes: what a task is, the pool that runs tasks, and the
//! task of this crate (do the partials of a declarative plugin compile?). `gp247-front` adds the tasks that render
//! screens and check template packages.
// @aidlc-unit plugin-manager
// @aidlc-story US-frontend-template-dev-render-process-isolation
// @aidlc-adr ADR-frontend-template-dev-render-process-isolation

use std::sync::Arc;

use laravel::config::{Config, Section};

mod idle;
pub mod partials;
pub mod pool;

/// The server as a running task sees it.
///
/// AI-DLC: unit plugin-manager · story US-frontend-template-dev-render-process-isolation
pub trait AskServer: Send + Sync {
    /// Asks the server `question` with `payload` and waits for the answer.
    ///
    /// # Errors
    ///
    /// The server's reason, or that it cannot be reached.
    fn ask(&self, question: &str, payload: &[u8]) -> Result<Vec<u8>, String>;
}

/// One kind of work a sandbox process does. It receives bytes and returns bytes; whatever else it needs it asks the
/// server for.
///
/// AI-DLC: unit plugin-manager · story US-frontend-template-dev-render-process-isolation
pub trait SandboxTask: Send + Sync {
    /// Name the server calls it by.
    fn name(&self) -> &'static str;

    /// Does the work on `payload`.
    ///
    /// # Errors
    ///
    /// Why the payload could not be worked on. A view that fails is a result, not an error.
    fn run(&self, payload: &[u8], server: &Arc<dyn AskServer>) -> Result<Vec<u8>, String>;
}

/// The tasks an application knows.
#[derive(Clone, Default)]
pub struct SandboxTasks(Vec<Arc<dyn SandboxTask>>);

impl SandboxTasks {
    /// The tasks of this crate followed by `more`.
    pub fn with(more: impl IntoIterator<Item = Arc<dyn SandboxTask>>) -> Self {
        let own: Arc<dyn SandboxTask> = Arc::new(partials::CompilePartials);
        Self(std::iter::once(own).chain(more).collect())
    }

    /// Runs task `name` on `payload`.
    ///
    /// # Errors
    ///
    /// An unknown task, or the task's own error.
    pub fn run(&self, name: &str, payload: &[u8], server: &Arc<dyn AskServer>) -> Result<Vec<u8>, String> {
        self.0
            .iter()
            .find(|task| task.name() == name)
            .ok_or_else(|| format!("there is no sandbox task `{name}`"))?
            .run(payload, server)
    }
}

/// Declares the tasks of the application, from a provider's `config` hook.
///
/// AI-DLC: unit plugin-manager · story US-frontend-template-dev-render-process-isolation
pub fn declare_sandbox_tasks(config: &mut Config, tasks: SandboxTasks) {
    config.set(tasks);
}

/// Settings of the sandbox processes, read from the application environment.
///
/// AI-DLC: unit plugin-manager · story US-frontend-template-dev-render-process-isolation
#[derive(Debug, Clone, Section)]
pub struct SandboxConfig {
    /// Memory one process may use, in MB (64 to 4096).
    #[env("GP247_THEME_MEMORY_MB", default = 128)]
    pub memory_mb: u64,
    /// Processes that render pages (`0` = one per CPU); they start when a page first needs one.
    #[env("GP247_THEME_WORKERS", default = 0)]
    pub workers: usize,
}

/// Program tests start as sandbox process; without it the tasks run inside the test process.
#[cfg(feature = "testing")]
#[derive(Debug, Clone, Section)]
pub struct SandboxTestConfig {
    /// Path of an application binary.
    #[env("GP247_SANDBOX_PROGRAM", default = "")]
    pub program: String,
}
