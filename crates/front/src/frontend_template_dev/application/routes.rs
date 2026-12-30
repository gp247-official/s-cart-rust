//! Named storefront routes a template may link to with `route(name, ...)`.
// @aidlc-unit frontend-template-dev
// @aidlc-story US-frontend-template-dev-jinja-package-format
// @aidlc-adr ADR-frontend-template-dev-route-and-asset-helpers

use std::collections::BTreeMap;
use std::fmt;
use std::sync::Arc;

use crate::frontend_template_dev::domain::blocks::RegistryError;

/// Arguments of a `route()` call, as text: positional first, then keyword arguments in call order.
///
/// AI-DLC: unit frontend-template-dev · story US-frontend-template-dev-jinja-package-format
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct RouteArgs {
    /// Positional arguments.
    pub positional: Vec<String>,
    /// Keyword arguments.
    pub named: Vec<(String, String)>,
}

impl RouteArgs {
    /// The keyword argument `name`, else the positional argument at `index`.
    pub fn get(&self, name: &str, index: usize) -> Option<&str> {
        self.named
            .iter()
            .find(|(key, _)| key == name)
            .map(|(_, value)| value.as_str())
            .or_else(|| self.positional.get(index).map(String::as_str))
    }
}

/// Builds the URL of a route from the call arguments, usually with `laravel::url::route(handler, ...)`.
///
/// AI-DLC: unit frontend-template-dev · story US-frontend-template-dev-jinja-package-format
pub type RouteBuilder = Arc<dyn Fn(&RouteArgs) -> laravel::Result<String> + Send + Sync>;

/// Why `route()` failed.
///
/// AI-DLC: unit frontend-template-dev · story US-frontend-template-dev-jinja-package-format
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum RouteError {
    /// No crate registered this name.
    #[error("route `{0}` is not a published storefront route")]
    Unknown(String),
    /// The builder failed (missing parameter, route not mounted…).
    #[error("route `{name}` could not be built: {message}")]
    Build {
        /// The route name.
        name: String,
        /// What went wrong.
        message: String,
    },
}

/// Published storefront routes by stable name (the PHP route names, so templates of both platforms agree).
///
/// AI-DLC: unit frontend-template-dev · story US-frontend-template-dev-jinja-package-format
#[derive(Clone, Default)]
pub struct ThemeRoutes {
    routes: BTreeMap<String, (String, RouteBuilder)>,
}

impl fmt::Debug for ThemeRoutes {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_set().entries(self.routes.keys()).finish()
    }
}

impl ThemeRoutes {
    /// Publishes route `name` for templates.
    ///
    /// # Errors
    ///
    /// [`RegistryError`] when the name is malformed or already published.
    pub fn register(&mut self, name: &str, owner: &str, builder: RouteBuilder) -> Result<(), RegistryError> {
        if !valid_route_name(name) {
            return Err(RegistryError::InvalidName(name.to_string()));
        }
        if let Some((existing, _)) = self.routes.get(name) {
            return Err(RegistryError::Duplicate {
                kind: "route",
                name: name.to_string(),
                owner: existing.clone(),
            });
        }
        self.routes.insert(name.to_string(), (owner.to_string(), builder));
        Ok(())
    }

    /// Whether `name` is published.
    pub fn contains(&self, name: &str) -> bool {
        self.routes.contains_key(name)
    }

    /// Published names, sorted.
    pub fn names(&self) -> impl Iterator<Item = &str> {
        self.routes.keys().map(String::as_str)
    }

    /// The URL of route `name` for `args`.
    ///
    /// # Errors
    ///
    /// [`RouteError::Unknown`] for a name nobody published, [`RouteError::Build`] when the builder fails.
    pub fn url(&self, name: &str, args: &RouteArgs) -> Result<String, RouteError> {
        let (_, builder) = self
            .routes
            .get(name)
            .ok_or_else(|| RouteError::Unknown(name.to_string()))?;
        builder(args).map_err(|error| RouteError::Build {
            name: name.to_string(),
            message: error.to_string(),
        })
    }
}

/// Lowercase letters, digits, `.`, `_` and `-`, starting with a letter.
fn valid_route_name(name: &str) -> bool {
    let bytes = name.as_bytes();
    (1..=100).contains(&bytes.len())
        && bytes[0].is_ascii_lowercase()
        && bytes
            .iter()
            .all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit() || b"._-".contains(byte))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn builder() -> RouteBuilder {
        Arc::new(|args: &RouteArgs| Ok(format!("/product/{}", args.get("alias", 0).unwrap_or_default())))
    }

    #[test]
    fn builds_published_routes_with_named_or_positional_arguments() {
        let mut routes = ThemeRoutes::default();
        routes.register("product.detail", "shop", builder()).unwrap();
        let named = RouteArgs {
            positional: vec![],
            named: vec![("alias".into(), "tee".into())],
        };
        assert_eq!(routes.url("product.detail", &named).unwrap(), "/product/tee");
        let positional = RouteArgs {
            positional: vec!["cap".into()],
            named: vec![],
        };
        assert_eq!(routes.url("product.detail", &positional).unwrap(), "/product/cap");
        assert_eq!(routes.names().collect::<Vec<_>>(), ["product.detail"]);
        assert!(format!("{routes:?}").contains("product.detail"));
    }

    #[test]
    fn unknown_duplicate_and_malformed_names_fail() {
        let mut routes = ThemeRoutes::default();
        routes.register("front.home", "front", builder()).unwrap();
        assert!(matches!(
            routes.register("front.home", "x", builder()),
            Err(RegistryError::Duplicate { .. })
        ));
        assert!(routes.register("Admin/Home", "x", builder()).is_err());
        assert_eq!(
            routes.url("admin.home", &RouteArgs::default()),
            Err(RouteError::Unknown("admin.home".into()))
        );
    }

    #[test]
    fn builder_failures_name_the_route() {
        let mut routes = ThemeRoutes::default();
        let failing: RouteBuilder = Arc::new(|_: &RouteArgs| Err(laravel::Error::msg("missing alias")));
        routes.register("cart", "shop", failing).unwrap();
        let error = routes.url("cart", &RouteArgs::default()).unwrap_err();
        assert!(
            error.to_string().contains("cart") && error.to_string().contains("missing alias"),
            "{error}"
        );
    }
}
