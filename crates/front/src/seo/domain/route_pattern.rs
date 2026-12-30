//! Route-name patterns of the SEO registries (noindex routes, `og:type`): an exact name, or a prefix when the
//! pattern ends with `*` (PHP `SeoMeta::routeMatchesAny`). A pattern made only of `*` would match every page and is
//! refused.
// @aidlc-unit seo
// @aidlc-story US-SEO-robots-meta
// @aidlc-adr ADR-seo-extension-registries

/// A route-name pattern.
///
/// AI-DLC: unit seo · story US-SEO-robots-meta
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RoutePattern {
    /// The route name itself.
    Exact(String),
    /// Every name starting with this text (`checkout*` matches `checkout`, `checkout.confirm`).
    Prefix(String),
}

/// Why a pattern was refused.
///
/// AI-DLC: unit seo · story US-SEO-robots-meta
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum PatternError {
    /// Empty after trimming.
    #[error("the route pattern is empty")]
    Empty,
    /// Only `*`: it would match every route.
    #[error("the route pattern `{0}` matches every route")]
    MatchesEverything(String),
}

impl RoutePattern {
    /// Reads a pattern, trimmed.
    ///
    /// # Errors
    ///
    /// [`PatternError`] for an empty pattern or one made only of `*`.
    ///
    /// AI-DLC: unit seo · story US-SEO-robots-meta
    pub fn parse(raw: &str) -> Result<Self, PatternError> {
        let pattern = raw.trim();
        if pattern.is_empty() {
            return Err(PatternError::Empty);
        }
        if pattern.trim_matches('*').is_empty() {
            return Err(PatternError::MatchesEverything(pattern.to_string()));
        }
        Ok(match pattern.strip_suffix('*') {
            Some(prefix) => Self::Prefix(prefix.trim_end_matches('*').to_string()),
            None => Self::Exact(pattern.to_string()),
        })
    }

    /// Whether `name` matches.
    ///
    /// AI-DLC: unit seo · story US-SEO-robots-meta
    pub fn matches(&self, name: &str) -> bool {
        match self {
            Self::Exact(exact) => exact == name,
            Self::Prefix(prefix) => name.starts_with(prefix.as_str()),
        }
    }
}

/// Whether `name` matches one of `patterns`.
///
/// AI-DLC: unit seo · story US-SEO-robots-meta
pub fn matches_any(name: &str, patterns: &[RoutePattern]) -> bool {
    patterns.iter().any(|pattern| pattern.matches(name))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn exact_and_prefix_patterns_match_as_in_php() {
        let patterns: Vec<RoutePattern> = ["front.search", "cart.*", "checkout*"]
            .iter()
            .map(|raw| RoutePattern::parse(raw).unwrap())
            .collect();
        for name in ["front.search", "cart.add", "checkout", "checkout.confirm", "checkoutX"] {
            assert!(matches_any(name, &patterns), "{name}");
        }
        for name in ["cart", "product.detail", "front.search2"] {
            assert!(!matches_any(name, &patterns), "{name}");
        }
    }

    #[test]
    fn a_pattern_of_only_stars_or_blank_is_refused() {
        assert_eq!(
            RoutePattern::parse("*"),
            Err(PatternError::MatchesEverything("*".into()))
        );
        assert_eq!(
            RoutePattern::parse(" ** "),
            Err(PatternError::MatchesEverything("**".into()))
        );
        assert_eq!(RoutePattern::parse("  "), Err(PatternError::Empty));
        assert_eq!(RoutePattern::parse(" cart "), Ok(RoutePattern::Exact("cart".into())));
    }
}
