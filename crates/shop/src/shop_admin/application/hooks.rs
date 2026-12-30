//! Extension points of the catalog for compiled plugins (ADR-shop-admin-catalog-extension-hooks): copying plugin
//! data when a product is duplicated, and choosing the store a product's references come from. Both are
//! registered in the configuration by a provider and are empty by default.
// @aidlc-unit shop-admin
// @aidlc-story US-SADM-product-duplicate-plugin-hook
// @aidlc-story US-SADM-store-content-assignment
// @aidlc-adr ADR-shop-admin-catalog-extension-hooks

use std::future::Future;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::pin::Pin;
use std::sync::Arc;
use std::task::{Context, Poll};

use gp247_core::kernel::StoreId;
use laravel::config::Config;

use super::context::WriteContext;

/// Future returned by a hook.
pub type HookFuture<'a, T> = Pin<Box<dyn Future<Output = Result<T, laravel::Error>> + Send + 'a>>;

/// Copies a plugin's own data from a product to its new copy, inside the duplicate transaction.
///
/// AI-DLC: unit shop-admin · story US-SADM-product-duplicate-plugin-hook
pub trait ProductDuplicateHook: Send + Sync + 'static {
    /// Stable key reported when the hook fails.
    fn key(&self) -> &str;

    /// Copies the data of `source` to `copy`; an error (or a panic) cancels the whole duplicate.
    fn duplicate<'a>(&'a self, source: &'a str, copy: &'a str, context: &'a WriteContext) -> HookFuture<'a, ()>;
}

/// Chooses the store whose categories, brands, suppliers, taxes and attribute groups a product of `owner` may use.
///
/// AI-DLC: unit shop-admin · story US-SADM-store-content-assignment
pub trait ReferenceStoreResolver: Send + Sync + 'static {
    /// `Some(store)` to decide, `None` to let the next resolver (or the owner) decide.
    fn resolve<'a>(&'a self, owner: &'a StoreId) -> HookFuture<'a, Option<StoreId>>;
}

/// Hooks registered by providers.
///
/// AI-DLC: unit shop-admin · story US-SADM-product-duplicate-plugin-hook
#[derive(Clone, Default)]
pub struct CatalogHooks {
    duplicators: Vec<Arc<dyn ProductDuplicateHook>>,
    resolvers: Vec<Arc<dyn ReferenceStoreResolver>>,
}

impl CatalogHooks {
    /// Adds a duplicate hook; hooks run in the order added.
    pub fn duplicator(&mut self, hook: Arc<dyn ProductDuplicateHook>) -> &mut Self {
        self.duplicators.push(hook);
        self
    }

    /// Adds a reference store resolver; the first that decides wins.
    pub fn resolver(&mut self, resolver: Arc<dyn ReferenceStoreResolver>) -> &mut Self {
        self.resolvers.push(resolver);
        self
    }

    /// Runs every duplicate hook in order.
    ///
    /// # Errors
    ///
    /// The key of the first hook that failed or panicked.
    pub async fn run_duplicators(&self, source: &str, copy: &str, context: &WriteContext) -> Result<(), String> {
        for hook in &self.duplicators {
            let failed = match catch_unwind(AssertUnwindSafe(|| hook.duplicate(source, copy, context))) {
                Ok(inner) => match (CatchPanic { inner }).await {
                    Ok(Ok(())) => None,
                    Ok(Err(error)) => Some(error.to_string()),
                    Err(()) => Some("panicked".to_string()),
                },
                Err(_) => Some("panicked".to_string()),
            };
            if let Some(error) = failed {
                laravel::report(laravel::Error::msg(format!(
                    "product duplicate hook `{}` failed on {source}: {error}; duplicate cancelled",
                    hook.key()
                )));
                return Err(hook.key().to_string());
            }
        }
        Ok(())
    }

    /// Store a product of `owner` takes its references from: the first resolver's answer, else `owner`. A failing
    /// resolver is skipped (logged).
    pub async fn reference_store(&self, owner: &StoreId) -> StoreId {
        for resolver in &self.resolvers {
            let failure = match catch_unwind(AssertUnwindSafe(|| resolver.resolve(owner))) {
                Ok(inner) => match (CatchPanic { inner }).await {
                    Ok(Ok(Some(store))) => return store,
                    Ok(Ok(None)) => None,
                    Ok(Err(error)) => Some(error.to_string()),
                    Err(()) => Some("panicked".to_string()),
                },
                Err(_) => Some("panicked".to_string()),
            };
            if let Some(error) = failure {
                laravel::report(laravel::Error::msg(format!(
                    "reference store resolver skipped for store {}: {error}",
                    owner.as_str()
                )));
            }
        }
        owner.clone()
    }
}

/// The hooks of `config`, created empty on first use; providers add theirs from `ServiceProvider::config`.
///
/// AI-DLC: unit shop-admin · story US-SADM-product-duplicate-plugin-hook
pub fn catalog_hooks(config: &mut Config) -> &mut CatalogHooks {
    if config.get::<CatalogHooks>().is_none() {
        config.set(CatalogHooks::default());
    }
    config
        .get_mut::<CatalogHooks>()
        .expect("catalog hooks were inserted just above")
}

/// The hooks registered in the running application.
///
/// # Errors
///
/// The container cannot resolve them.
pub async fn registered_hooks() -> laravel::Result<CatalogHooks> {
    Ok((*laravel::resolve::<CatalogHooks>().await?).clone())
}

/// Future that turns a panic while polling into an error.
struct CatchPanic<F> {
    inner: F,
}

impl<F: Future + Unpin> Future for CatchPanic<F> {
    type Output = Result<F::Output, ()>;

    fn poll(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<Self::Output> {
        // WHY: the hook's state is dropped right after a panic and never observed again, so unwind safety holds.
        match catch_unwind(AssertUnwindSafe(|| Pin::new(&mut self.inner).poll(cx))) {
            Ok(Poll::Ready(value)) => Poll::Ready(Ok(value)),
            Ok(Poll::Pending) => Poll::Pending,
            Err(_) => Poll::Ready(Err(())),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::task::Waker;

    struct Hook(&'static str, u8);

    impl ProductDuplicateHook for Hook {
        fn key(&self) -> &str {
            self.0
        }

        fn duplicate<'a>(&'a self, _: &'a str, _: &'a str, _: &'a WriteContext) -> HookFuture<'a, ()> {
            let mode = self.1;
            Box::pin(async move {
                match mode {
                    0 => Ok(()),
                    1 => Err(laravel::abort(500)),
                    _ => panic!("hook bug"),
                }
            })
        }
    }

    struct Resolver(u8);

    impl ReferenceStoreResolver for Resolver {
        fn resolve<'a>(&'a self, _: &'a StoreId) -> HookFuture<'a, Option<StoreId>> {
            let mode = self.0;
            Box::pin(async move {
                match mode {
                    0 => Ok(None),
                    1 => Err(laravel::abort(500)),
                    2 => panic!("resolver bug"),
                    _ => Ok(Some(StoreId::root())),
                }
            })
        }
    }

    fn block_on<F: Future>(future: F) -> F::Output {
        let mut future = Box::pin(future);
        let mut cx = Context::from_waker(Waker::noop());
        loop {
            if let Poll::Ready(value) = future.as_mut().poll(&mut cx) {
                return value;
            }
        }
    }

    fn context() -> WriteContext {
        WriteContext::import(StoreId::root())
    }

    #[test]
    fn without_hooks_a_duplicate_goes_through() {
        assert_eq!(
            block_on(CatalogHooks::default().run_duplicators("a", "b", &context())),
            Ok(())
        );
    }

    #[test]
    fn the_first_failing_or_panicking_hook_is_named() {
        let mut hooks = CatalogHooks::default();
        hooks
            .duplicator(Arc::new(Hook("ok", 0)))
            .duplicator(Arc::new(Hook("broken", 1)));
        assert_eq!(
            block_on(hooks.run_duplicators("a", "b", &context())),
            Err("broken".into())
        );
        let mut panicking = CatalogHooks::default();
        panicking.duplicator(Arc::new(Hook("panics", 2)));
        assert_eq!(
            block_on(panicking.run_duplicators("a", "b", &context())),
            Err("panics".into())
        );
    }

    #[test]
    fn failing_resolvers_are_skipped_and_the_owner_is_the_default() {
        let owner = StoreId::parse("STO-01J9ZQ7X8K3M4N5P6Q7R8S9T0V").unwrap();
        assert_eq!(block_on(CatalogHooks::default().reference_store(&owner)), owner);
        let mut hooks = CatalogHooks::default();
        hooks
            .resolver(Arc::new(Resolver(0)))
            .resolver(Arc::new(Resolver(1)))
            .resolver(Arc::new(Resolver(2)))
            .resolver(Arc::new(Resolver(3)));
        assert_eq!(block_on(hooks.reference_store(&owner)), StoreId::root());
    }
}
