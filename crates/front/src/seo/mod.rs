//! SEO of the storefront (Unit seo): head tags and JSON-LD decided before rendering, storefront URL scheme, sitemap
//! and robots.txt, redirects and the 404 log, per-content SEO, URL lifecycle, IndexNow and the SEO audit.
//! Decisions: the `ADR-seo-*` records named in each module.
// @aidlc-unit seo
// @aidlc-story US-SEO-001
// @aidlc-adr ADR-seo-head-resolution

pub mod application;
pub mod domain;
pub mod infrastructure;
