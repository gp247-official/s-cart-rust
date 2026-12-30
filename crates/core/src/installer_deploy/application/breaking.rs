//! Migrations the version before cannot live with: they lose data, or that version stops working on what they leave.
//! A crate declares them, and `gp247:update` asks for a backup before it runs one.
// @aidlc-unit installer-deploy
// @aidlc-story US-installer-deploy-zero-downtime-upgrade
// @aidlc-story US-CLI-upgrade-migration-delivery
// @aidlc-adr ADR-installer-deploy-destructive-migration-gate

use std::collections::BTreeSet;
use std::sync::Arc;

use laravel::config::Config;
use serde::Serialize;

/// A declared migration (`data.breaking[]`).
///
/// AI-DLC: unit installer-deploy · story US-installer-deploy-zero-downtime-upgrade
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct BreakingMigration {
    /// File name of the migration without `.rs`.
    pub name: &'static str,
    /// What the owner loses, or what the version before can no longer do; shown to the person who updates.
    pub loses: &'static str,
}

/// Declarations so far, kept in the application's configuration until the core locks them.
#[derive(Clone, Default)]
struct BreakingMigrationSlots(BreakingMigrationBuilder);

/// Collects declarations before the application starts.
///
/// AI-DLC: unit installer-deploy · story US-installer-deploy-zero-downtime-upgrade
#[derive(Clone, Default)]
pub struct BreakingMigrationBuilder {
    declared: Vec<BreakingMigration>,
}

impl BreakingMigrationBuilder {
    /// Declares migration `name`; `loses` says in plain words what is lost. A name declared twice, or one no crate has,
    /// stops the application at start.
    ///
    /// ```ignore
    /// fn config(&self, config: &mut Config, _env: &Env) {
    ///     breaking_migrations(config).add("2027_02_01_000000_drop_old_price_column", "the prices kept before 1.1");
    /// }
    /// ```
    pub fn add(&mut self, name: &'static str, loses: &'static str) -> &mut Self {
        self.declared.push(BreakingMigration { name, loses });
        self
    }
}

/// Builder of the declarations of the application being configured; call it from a provider's `config` hook.
///
/// AI-DLC: unit installer-deploy · story US-installer-deploy-zero-downtime-upgrade
pub fn breaking_migrations(config: &mut Config) -> &mut BreakingMigrationBuilder {
    if config.get::<BreakingMigrationSlots>().is_none() {
        config.set(BreakingMigrationSlots::default());
    }
    &mut config
        .get_mut::<BreakingMigrationSlots>()
        .expect("breaking migration slots were inserted just above")
        .0
}

/// The declared migrations, registered as an instance by the core provider.
///
/// AI-DLC: unit installer-deploy · story US-installer-deploy-zero-downtime-upgrade
#[derive(Debug, Clone, Default)]
pub struct BreakingMigrations(Arc<Vec<BreakingMigration>>);

impl BreakingMigrations {
    /// The declarations in `config`.
    pub fn declared(config: &Config) -> Self {
        Self(Arc::new(
            config
                .get::<BreakingMigrationSlots>()
                .map(|slots| slots.0.declared.clone())
                .unwrap_or_default(),
        ))
    }

    /// The declared ones among `pending`, in the order they run.
    pub fn among(&self, pending: &[String]) -> Vec<BreakingMigration> {
        pending
            .iter()
            .filter_map(|name| self.0.iter().find(|declared| declared.name == name))
            .cloned()
            .collect()
    }

    /// Names declared twice, or that are not in `known`: a typing mistake would let the migration run without a backup.
    pub fn mistakes(&self, known: &BTreeSet<&str>) -> Vec<&'static str> {
        let mut seen = BTreeSet::new();
        self.0
            .iter()
            .map(|declared| declared.name)
            .filter(|name| !seen.insert(*name) || !known.contains(name))
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn declared(names: &[&'static str]) -> BreakingMigrations {
        let one = |name: &&'static str| BreakingMigration { name, loses: "prices" };
        BreakingMigrations(Arc::new(names.iter().map(one).collect()))
    }

    #[test]
    fn only_pending_ones_count_in_the_order_they_run() {
        let pending = ["a".to_string(), "b".to_string(), "c".to_string()];
        let found = declared(&["c", "z", "a"]).among(&pending);
        assert_eq!(found.iter().map(|m| m.name).collect::<Vec<_>>(), ["a", "c"]);
        assert!(declared(&["c"]).among(&[]).is_empty());
    }

    #[test]
    fn a_name_nobody_has_or_written_twice_is_a_mistake() {
        let known = BTreeSet::from(["a", "b"]);
        assert!(declared(&["a", "b"]).mistakes(&known).is_empty());
        assert_eq!(declared(&["a", "a", "typo"]).mistakes(&known), ["a", "typo"]);
    }
}
