//! CMS admin of the front (Unit front-admin): banners and banner types, static pages and their duplicates, menu
//! links and link groups, layout blocks, and the choice and customization of the store's template, plugged into
//! the core admin shell through its registry (ADR-front-admin-admin-plugin-registration).
// @aidlc-unit front-admin
// @aidlc-story US-FADM-006

pub mod application;
pub mod domain;
pub mod infrastructure;
