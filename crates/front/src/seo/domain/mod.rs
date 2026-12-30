//! Pure SEO rules (no I/O), checked against S-Cart PHP vectors.
// @aidlc-unit seo
// @aidlc-story US-SEO-001

pub mod alias_change;
pub mod audit;
pub mod canonical;
pub mod glob;
pub mod indexnow;
pub mod jsonld;
pub mod legacy_path;
pub mod not_found_filter;
pub mod og;
pub mod path;
pub mod public_file;
pub mod robots;
pub mod robots_txt;
pub mod route_pattern;
pub mod sitemap_plan;
pub mod title;
pub mod url_scheme;
pub mod verification;
pub mod xml;
