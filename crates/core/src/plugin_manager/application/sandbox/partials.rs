//! The sandbox task that compiles the storefront partials of a declarative plugin before it is installed.
//!
//! WHY in a process of its own: the template engine works out constant expressions while it compiles, before any
//! limit of the engine applies, so a tiny file can use all memory or never finish.
// @aidlc-unit plugin-manager
// @aidlc-story US-frontend-template-dev-render-process-isolation
// @aidlc-story US-plugin-manager-extension-tiers
// @aidlc-adr ADR-frontend-template-dev-render-process-isolation

use std::collections::BTreeMap;
use std::sync::Arc;
use std::time::Duration;

use laravel::view::minijinja::Environment;

use super::pool::{SandboxError, SandboxJob, SandboxPool};
use super::{AskServer, SandboxTask};

/// Name of the task.
const TASK: &str = "compile-partials";
/// Longest the partials of one plugin may take to compile.
const COMPILE_TIMEOUT: Duration = Duration::from_secs(20);

/// Compiles partials: package-relative file name and source in, the reason of each one that fails out.
///
/// AI-DLC: unit plugin-manager · story US-frontend-template-dev-render-process-isolation
pub struct CompilePartials;

impl SandboxTask for CompilePartials {
    fn name(&self) -> &'static str {
        TASK
    }

    fn run(&self, payload: &[u8], _server: &Arc<dyn AskServer>) -> Result<Vec<u8>, String> {
        let partials: BTreeMap<String, String> = serde_json::from_slice(payload).map_err(|error| error.to_string())?;
        serde_json::to_vec(&failures(&partials)).map_err(|error| error.to_string())
    }
}

/// The partials that do not compile, with the reason.
fn failures(partials: &BTreeMap<String, String>) -> BTreeMap<String, String> {
    partials
        .iter()
        .filter_map(|(file, source)| {
            let error = Environment::new().template_from_str(source).err()?;
            Some((file.clone(), error.kind().to_string()))
        })
        .collect()
}

/// Compiles `partials` (file name → source) in a sandbox process and returns the ones that fail, with the reason.
///
/// # Errors
///
/// [`SandboxError`] when they broke the limits of the process or none could be started.
///
/// AI-DLC: unit plugin-manager · story US-frontend-template-dev-render-process-isolation
pub async fn compile_partials(
    pool: &SandboxPool,
    partials: &BTreeMap<String, String>,
) -> Result<BTreeMap<String, String>, SandboxError> {
    let payload = serde_json::to_vec(partials).map_err(|error| SandboxError::Failed(error.to_string()))?;
    let job = SandboxJob::check(TASK, &payload, COMPILE_TIMEOUT);
    let answer = pool
        .run(job, &mut |question, _| Err(format!("unexpected question `{question}`")))
        .await?;
    serde_json::from_slice(&answer).map_err(|error| SandboxError::Failed(error.to_string()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_broken_partials_are_reported() {
        let partials = BTreeMap::from([
            (
                "views/hooks/good.html".to_string(),
                "<b>{{ product.name }}</b>".to_string(),
            ),
            ("views/hooks/bad.html".to_string(), "{% if %}".to_string()),
        ]);
        let failed = failures(&partials);
        assert_eq!(failed.keys().collect::<Vec<_>>(), ["views/hooks/bad.html"]);
        assert_eq!(failed["views/hooks/bad.html"], "syntax error");
    }
}
