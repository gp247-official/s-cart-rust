//! One request of an application about a cart: who calls, in which store, language and currency, with what they keep.
// @aidlc-unit api-commerce
// @aidlc-story US-api-commerce-cart-view
// @aidlc-story US-api-commerce-guest-cart-token
// @aidlc-story US-api-commerce-multi-store-checkout

use gp247_core::compat_foundation::application::api::failure::ApiFailure;
use gp247_core::kernel::{Currency, Locale, StoreId};
use gp247_front::storefront::application::cms::store_content;
use laravel::http::{IntoResponse, Response};
use laravel::prelude::*;
use laravel::validation::InvalidInput;
use serde_json::{Value, json};

use super::gates::pace;
use crate::api_commerce::application::kept::ApiVisit;
use crate::api_commerce::application::owner::CartOwner;
use crate::compat_foundation::infrastructure::api::told::speak;
use crate::storefront::application::customer_auth::account::CustomerAccount;
use crate::storefront::application::display_currency::{active_currencies, choose, fallback_currency};
use crate::storefront::application::settings::{StorefrontSettings, storefront_settings};
use crate::storefront::infrastructure::middleware::{CurrentCustomer, guests_may_order};
use crate::storefront::infrastructure::routes;

/// Header with the token of a guest's cart, sent and, once, told.
pub const CART_TOKEN: &str = "x-cart-token";

/// Nobody is signed in where the store sells to customers only.
pub const LOGIN_REQUIRED: ApiFailure = ApiFailure::new(401, "login_required", "Sign in to use the cart");
/// Another request changed the cart.
pub const CONFLICT: ApiFailure = ApiFailure::new(
    409,
    "cart_conflict",
    "The cart changed in the meantime; read it again and retry",
);

/// A request about a cart.
///
/// AI-DLC: unit api-commerce · story US-api-commerce-cart-view
pub struct Work {
    /// Store of the domain.
    pub store: StoreId,
    /// Language of the texts.
    pub locale: Locale,
    /// Currency of the prices.
    pub currency: Currency,
    /// Sale rules of the store.
    pub settings: StorefrontSettings,
    /// Who is signed in.
    pub customer: Option<CustomerAccount>,
    /// The customer, or the guest of the token sent, whether their cart is there or not.
    pub sender: Option<CartOwner>,
    /// What they keep.
    pub visit: ApiVisit,
}

/// The refusal of field `name`.
pub fn invalid(name: &str, message: &str) -> laravel::Error {
    let mut invalid = InvalidInput::new();
    invalid.add(name, message);
    invalid.into()
}

/// The currency prices of `store` are told in: that of the store, as for a visitor who chose none.
async fn currency_of(store: &StoreId, locale: &Locale) -> laravel::Result<Currency> {
    let default = store_content(store, locale).await?.profile.currency;
    let currencies = active_currencies().await?;
    Ok(choose(&currencies, None, &default).unwrap_or_else(|| fallback_currency(&default)))
}

impl Work {
    /// Reads who sent `request` and what they keep.
    ///
    /// # Errors
    ///
    /// `401 unauthenticated` for a token nobody has (never answered as a guest), `401 login_required` where guests may not order,
    /// `429`; database failures.
    ///
    /// AI-DLC: unit api-commerce · story US-api-commerce-cart-view
    pub async fn open(request: &Request) -> laravel::Result<Self> {
        let store = routes::store();
        let locale = speak(request).await?;
        let customer = request
            .extension::<CurrentCustomer>()
            .and_then(|current| current.0.clone());
        let sender = match &customer {
            Some(account) => Some(CartOwner::Customer(account.id.clone())),
            None if request.header("authorization").is_some() => {
                return Err(ApiFailure::UNAUTHENTICATED.into_error());
            }
            None if !guests_may_order(&store).await? => return Err(LOGIN_REQUIRED.into_error()),
            None => request.header(CART_TOKEN).and_then(CartOwner::guest),
        };
        let visit = ApiVisit::open(sender.clone(), &store).await?;
        pace(request, visit.owner()).await?;
        Ok(Self {
            currency: currency_of(&store, &locale).await?,
            settings: storefront_settings(&store).await?,
            visit,
            store,
            locale,
            customer,
            sender,
        })
    }

    /// Reads what is kept again, as another request may have changed it.
    ///
    /// # Errors
    ///
    /// Database failures.
    pub async fn read_again(&mut self) -> laravel::Result<()> {
        self.visit = ApiVisit::open(self.sender.clone(), &self.store).await?;
        Ok(())
    }

    /// Keeps what changed and answers `data`.
    ///
    /// # Errors
    ///
    /// `409 cart_conflict`; database failures.
    ///
    /// AI-DLC: unit api-commerce · story US-api-commerce-cart-items
    pub async fn done(mut self, status: u16, data: Value) -> laravel::Result<Response> {
        let token = match self.visit.save().await? {
            Ok(token) => token,
            Err(_) => return Err(CONFLICT.into_error()),
        };
        let response = Json(json!({ "data": data })).into_response().with_status(status);
        Ok(match token {
            Some(token) => response
                .with_header(CART_TOKEN, token)
                .with_header("cache-control", "private, no-store"),
            None => response,
        })
    }

    /// Answers `data` to a request that only reads. What a service noted is kept when nobody else wrote meanwhile; reading never
    /// fails for it.
    ///
    /// # Errors
    ///
    /// Database failures.
    ///
    /// AI-DLC: unit api-commerce · story US-api-commerce-cart-view
    pub async fn read(mut self, data: Value) -> laravel::Result<Response> {
        let _conflict = self.visit.note().await?;
        Ok(Json(json!({ "data": data })).into_response())
    }
}
