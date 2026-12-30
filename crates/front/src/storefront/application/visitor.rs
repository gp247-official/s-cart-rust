//! Who visits the storefront. The front crate serves the home and content pages but knows no customers; the crate that
//! does (the shop) registers one [`VisitorLayer`], which every storefront route runs through — pages and script
//! endpoints alike — so a locked customer is signed out everywhere at once. Without one, every visitor is a guest
//! (ADR-storefront-customer-session-guard decision 1).
// @aidlc-unit storefront
// @aidlc-story US-LW-customer-locked-login-block
// @aidlc-story US-storefront-jinja-rendering-contract
// @aidlc-story US-DEP-005
// @aidlc-adr ADR-storefront-customer-session-guard
// @aidlc-adr ADR-storefront-maintenance-mode

use std::pin::Pin;
use std::sync::Arc;

use laravel::config::Config;
use laravel::container::Inject;
use laravel::context;
use laravel::http::{Next, Request, Response, middleware};
use serde::{Deserialize, Serialize};

use super::context::page_locale;
use super::maintenance::{self, Gate};

/// Context key of the signed-in visitor (hidden: it never reaches a log line).
const VISITOR_CONTEXT_KEY: &str = "gp247_storefront_visitor";

/// The signed-in customer as every page may show them.
///
/// AI-DLC: unit storefront · story US-storefront-jinja-rendering-contract
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Visitor {
    /// Full name.
    pub name: String,
    /// E-mail address.
    pub email: String,
}

impl std::fmt::Debug for Visitor {
    /// Prints no field: both are personal data.
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.debug_struct("Visitor").finish_non_exhaustive()
    }
}

/// Binds the signed-in visitor to the current request.
pub fn bind_visitor(visitor: &Visitor) {
    context::add_hidden(VISITOR_CONTEXT_KEY, visitor);
}

/// Forgets the visitor of the current request (they just signed out).
pub fn forget_visitor() {
    context::forget_hidden(VISITOR_CONTEXT_KEY);
}

/// The signed-in visitor of the current request; `None` for a guest.
///
/// AI-DLC: unit storefront · story US-storefront-jinja-rendering-contract
pub fn current_visitor() -> Option<Visitor> {
    context::get_hidden(VISITOR_CONTEXT_KEY)
}

/// Future of a [`VisitorLayer`].
pub type VisitorFuture<'a> = Pin<Box<dyn Future<Output = laravel::Result<Response>> + Send + 'a>>;

/// Recognizes the visitor of a storefront request, then lets it through.
///
/// AI-DLC: unit storefront · story US-LW-customer-locked-login-block
pub trait VisitorLayer: Send + Sync + 'static {
    /// Binds the visitor ([`bind_visitor`]) when there is one and runs `next`.
    fn handle(&self, request: Request, next: Next) -> VisitorFuture<'_>;
}

/// The layer declared so far.
#[derive(Clone, Default)]
pub struct DeclaredVisitorLayer(Option<Arc<dyn VisitorLayer>>);

/// Registers the layer of the crate that knows customers, from a provider's `config` hook; the first one wins and a
/// second is reported.
///
/// AI-DLC: unit storefront · story US-LW-customer-locked-login-block
pub fn register_visitor_layer(config: &mut Config, layer: Arc<dyn VisitorLayer>) {
    let declared = config.get::<DeclaredVisitorLayer>().cloned().unwrap_or_default();
    if declared.0.is_some() {
        tracing::error!("a storefront visitor layer is already registered; the second one is ignored");
        return;
    }
    config.set(DeclaredVisitorLayer(Some(layer)));
}

/// Runs the registered layer around every storefront route, unless the owner closed the store
/// (ADR-storefront-maintenance-mode): a storefront route outside this layer would stay open during maintenance.
///
/// # Errors
///
/// Those of the layer and of the route.
///
/// AI-DLC: unit storefront · story US-LW-customer-locked-login-block
#[middleware]
pub async fn recognize_visitor(
    layer: Inject<DeclaredVisitorLayer>,
    request: Request,
    next: Next,
) -> laravel::Result<Response> {
    admitted(&layer.0, request, next, false).await
}

/// Like [`recognize_visitor`] for the few pages a customer must still reach while the store is closed: the order they are
/// paying. Their route decides who may open it (ADR-storefront-maintenance-mode).
///
/// # Errors
///
/// Those of the layer and of the route.
///
/// AI-DLC: unit storefront · story US-DEP-005
#[middleware]
pub async fn recognize_visitor_always(
    layer: Inject<DeclaredVisitorLayer>,
    request: Request,
    next: Next,
) -> laravel::Result<Response> {
    admitted(&layer.0, request, next, true).await
}

/// Runs `next` for whoever may come in: everybody while the store is open or when the page is `always` open, else an
/// administrator, who is reminded that the store is closed.
async fn admitted(
    layer: &Option<Arc<dyn VisitorLayer>>,
    request: Request,
    next: Next,
    always: bool,
) -> laravel::Result<Response> {
    match maintenance::gate(&request).await? {
        Gate::Closed if !always => maintenance::closed_response(&request).await,
        Gate::Open | Gate::Closed => recognized(layer, request, next).await,
        Gate::Administrator => {
            let locale = page_locale(request.session()?).await?;
            let response = recognized(layer, request, next).await?;
            maintenance::with_reminder(response, &locale).await
        }
    }
}

/// Runs `next` inside the registered layer, when there is one.
async fn recognized(layer: &Option<Arc<dyn VisitorLayer>>, request: Request, next: Next) -> laravel::Result<Response> {
    let Some(layer) = layer else {
        return Ok(next.run(request).await);
    };
    let response = layer.handle(request, next).await?;
    // WHY: the shared header of every page names the customer, so no page they saw may be shown to the next person.
    if current_visitor().is_some() && !response.headers().contains_key("cache-control") {
        return Ok(response.with_header("cache-control", "no-store, private"));
    }
    Ok(response)
}
