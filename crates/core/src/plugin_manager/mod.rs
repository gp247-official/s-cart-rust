//! `plugin-manager`: the shared extension manifest, signed packages, the four extension tiers, the active
//! version pointer, declared permissions and their approval, the declarative plugin surfaces, the capability
//! registry and the single lifecycle service used by the admin screens and the CLI.
//!
//! No code is ever loaded from a package: templates are Jinja views rendered in the sandbox of `gp247-front`,
//! declarative plugins are data translated into existing extension points.
// @aidlc-unit plugin-manager
// @aidlc-story US-plugin-manager-extension-tiers
// @aidlc-adr ADR-plugin-manager-extension-tier-model

pub mod application;
pub mod domain;
pub mod infrastructure;
