//! Registry of install steps: every crate adds the data a site needs from its provider's `config` hook, and
//! `gp247:install` / `gp247:update` run them in provider order.
// @aidlc-unit installer-deploy
// @aidlc-story US-CLI-003
// @aidlc-story US-CLI-upgrade-migration-delivery
// @aidlc-adr ADR-installer-deploy-install-step-registry
// @aidlc-adr ADR-installer-deploy-sample-content

use std::collections::BTreeSet;
use std::future::Future;
use std::pin::Pin;
use std::sync::Arc;

use laravel::config::Config;
use serde::Serialize;

use crate::installer_deploy::domain::product::Product;

/// When a step runs.
///
/// AI-DLC: unit installer-deploy · story US-CLI-003
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StepKind {
    /// Only when the site is installed: anything the owner may delete or replace later.
    Initial,
    /// When the site is installed and at every update: labels, settings and permissions a new version brings.
    Converge,
}

/// What the steps know about the site being installed.
///
/// AI-DLC: unit installer-deploy · story US-CLI-003
#[derive(Debug, Clone, Default)]
pub struct InstallContext {
    /// Product the installation is branded with.
    pub product: Product,
    /// Host of `APP_URL`, when it has one.
    pub domain: Option<String>,
    /// Logo under `public/` that really exists.
    pub logo: Option<String>,
    /// Icon under `public/` that really exists.
    pub icon: Option<String>,
    /// Admin URL prefix without slashes.
    pub admin_prefix: String,
    /// Whether to add content to look at (pages, links, banners, layout blocks). Off unless the installer asks, so a
    /// step never adds any by accident.
    pub sample_content: bool,
}

/// Number of rows a step added.
pub type StepFuture<'a> = Pin<Box<dyn Future<Output = laravel::Result<u64>> + Send + 'a>>;
/// Outcome of refreshing caches after a step.
pub type RefreshFuture<'a> = Pin<Box<dyn Future<Output = laravel::Result<()>> + Send + 'a>>;

/// Data a site needs, added when it is missing.
///
/// A step only inserts: it never updates or deletes a row, calls the network or spawns a task (a query of another
/// task cannot join the install's transaction). Data an administrator can delete is [`StepKind::Initial`], or an
/// update would bring it back.
///
/// ```ignore
/// struct GiftLabels;
///
/// impl InstallStep for GiftLabels {
///     fn name(&self) -> &'static str { "gift.labels" }
///     fn kind(&self) -> StepKind { StepKind::Converge }
///     fn run<'a>(&'a self, _: &'a InstallContext) -> StepFuture<'a> { Box::pin(seed_gift_labels()) }
/// }
///
/// fn config(&self, config: &mut Config, _env: &Env) {
///     install_steps(config).add(Arc::new(GiftLabels));
/// }
/// ```
///
/// AI-DLC: unit installer-deploy · story US-CLI-003
pub trait InstallStep: Send + Sync + 'static {
    /// Unique name, `<crate>.<what>`.
    fn name(&self) -> &'static str;

    /// When the step runs.
    fn kind(&self) -> StepKind;

    /// Inserts what is missing and returns how many rows were added.
    fn run<'a>(&'a self, context: &'a InstallContext) -> StepFuture<'a>;

    /// Tells other processes to reload what the step wrote; runs after the rows are committed. Labels, settings of the
    /// root store and the global store, and permissions are refreshed by the core already.
    fn refresh(&self) -> RefreshFuture<'_> {
        Box::pin(async { Ok(()) })
    }
}

/// Steps declared so far, kept in the application's configuration until the core locks them.
#[derive(Clone, Default)]
struct InstallStepSlots(InstallStepBuilder);

/// Collects steps before the application starts.
///
/// AI-DLC: unit installer-deploy · story US-CLI-003
#[derive(Clone, Default)]
pub struct InstallStepBuilder {
    steps: Vec<Arc<dyn InstallStep>>,
}

impl InstallStepBuilder {
    /// Adds `step` after those already declared; a name used twice stops the application at start.
    pub fn add(&mut self, step: Arc<dyn InstallStep>) -> &mut Self {
        self.steps.push(step);
        self
    }
}

/// Builder of the install steps of the application being configured; call it from a provider's `config` hook.
///
/// AI-DLC: unit installer-deploy · story US-CLI-003
pub fn install_steps(config: &mut Config) -> &mut InstallStepBuilder {
    if config.get::<InstallStepSlots>().is_none() {
        config.set(InstallStepSlots::default());
    }
    &mut config
        .get_mut::<InstallStepSlots>()
        .expect("install step slots were inserted just above")
        .0
}

/// Locks the steps declared in `config`.
///
/// # Errors
///
/// Names registered more than once.
pub fn lock_install_steps(config: &Config) -> Result<InstallSteps, Vec<String>> {
    let steps = config
        .get::<InstallStepSlots>()
        .map(|slots| slots.0.steps.clone())
        .unwrap_or_default();
    let mut seen = BTreeSet::new();
    let duplicates: BTreeSet<String> = steps
        .iter()
        .map(|step| step.name())
        .filter(|name| !seen.insert(*name))
        .map(str::to_string)
        .collect();
    if duplicates.is_empty() {
        Ok(InstallSteps(Arc::new(steps)))
    } else {
        Err(duplicates.into_iter().collect())
    }
}

/// What a step did (`data.steps[]`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct StepReport {
    /// Step name.
    pub name: &'static str,
    /// Rows added.
    pub added: u64,
}

/// A step that could not finish.
#[derive(Debug)]
pub struct StepFailed {
    /// Step name.
    pub name: &'static str,
    /// Cause, for the log only.
    pub cause: laravel::Error,
}

/// Locked steps, registered as an instance by the core provider.
///
/// AI-DLC: unit installer-deploy · story US-CLI-003
#[derive(Clone, Default)]
pub struct InstallSteps(Arc<Vec<Arc<dyn InstallStep>>>);

impl InstallSteps {
    /// Steps of an install (`converge_only` false) or an update (true), in provider order.
    fn selected(&self, converge_only: bool) -> impl Iterator<Item = &Arc<dyn InstallStep>> {
        self.0
            .iter()
            .filter(move |step| !converge_only || step.kind() == StepKind::Converge)
    }

    /// Runs the steps one after the other and stops at the first failure.
    ///
    /// # Errors
    ///
    /// [`StepFailed`] naming the step.
    pub async fn run(&self, context: &InstallContext, converge_only: bool) -> Result<Vec<StepReport>, StepFailed> {
        let mut reports = Vec::new();
        for step in self.selected(converge_only) {
            let name = step.name();
            let added = step.run(context).await.map_err(|cause| StepFailed { name, cause })?;
            reports.push(StepReport { name, added });
        }
        Ok(reports)
    }

    /// Refreshes what the steps wrote; a failure is logged, the rows are already in place.
    pub async fn refresh(&self, converge_only: bool) {
        for step in self.selected(converge_only) {
            if let Err(error) = step.refresh().await {
                tracing::warn!(step = step.name(), error = %format!("{error:#}"), "caches not refreshed after a step");
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Named(&'static str, StepKind);

    impl InstallStep for Named {
        fn name(&self) -> &'static str {
            self.0
        }

        fn kind(&self) -> StepKind {
            self.1
        }

        fn run<'a>(&'a self, _: &'a InstallContext) -> StepFuture<'a> {
            Box::pin(async { Ok(1) })
        }
    }

    fn names(steps: &InstallSteps, converge_only: bool) -> Vec<&'static str> {
        steps.selected(converge_only).map(|step| step.name()).collect()
    }

    #[test]
    fn steps_keep_their_order_and_an_update_runs_only_the_converging_ones() {
        let mut config = Config::default();
        install_steps(&mut config)
            .add(Arc::new(Named("b", StepKind::Initial)))
            .add(Arc::new(Named("a", StepKind::Converge)));
        install_steps(&mut config).add(Arc::new(Named("c", StepKind::Converge)));
        let steps = lock_install_steps(&config).unwrap_or_default();
        assert_eq!(names(&steps, false), ["b", "a", "c"]);
        assert_eq!(names(&steps, true), ["a", "c"]);
    }

    #[test]
    fn a_name_registered_twice_is_refused() {
        let mut config = Config::default();
        install_steps(&mut config)
            .add(Arc::new(Named("dup", StepKind::Initial)))
            .add(Arc::new(Named("dup", StepKind::Converge)));
        assert_eq!(lock_install_steps(&config).err(), Some(vec!["dup".to_string()]));
    }

    #[test]
    fn no_registration_gives_no_step() {
        let steps = lock_install_steps(&Config::default()).unwrap_or_default();
        assert!(names(&steps, false).is_empty());
    }
}
