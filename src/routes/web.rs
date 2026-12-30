use laravel::prelude::*;

/// Web routes of the application itself. The storefront (home page, CMS pages, not-found fallback) belongs to the
/// front crate; an application fallback here would replace the storefront's not-found page (ADR-seo-redirect-and-not-found).
pub fn routes(_route: &mut Router) {}
