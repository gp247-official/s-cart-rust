//! Public contract of address providers: a provider describes the address components of the countries it serves
//! (`schema`) and checks submitted components (`normalize`); listing options and resolving postcodes are optional
//! capabilities, each a trait of its own. Providers register against [`AddressCapability`] in the capability registry
//! of the core; the shop asks the registry which providers run for a store.
// @aidlc-unit shop-address
// @aidlc-story US-shop-address-provider-contract
// @aidlc-story US-shop-address-postcode-lookup
// @aidlc-adr ADR-shop-address-capability-provider-contract

use std::collections::BTreeMap;
use std::future::Future;
use std::pin::Pin;

use gp247_core::plugin_manager::application::capabilities::Capability;
use serde::{Deserialize, Serialize};

/// A provider answer computed later; `Err` carries a message for the log only.
pub type ProviderFuture<'a, T> = Pin<Box<dyn Future<Output = Result<T, ProviderError>> + Send + 'a>>;

/// Why a provider could not answer (logged, never shown to visitors). It must not carry submitted values (names,
/// postcodes) or upstream response bodies: they would reach the log.
///
/// AI-DLC: unit shop-address · story US-shop-address-free-text-fallback
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("{0}")]
pub struct ProviderError(pub String);

/// The `address` capability, version 1.
///
/// AI-DLC: unit shop-address · story US-shop-address-provider-contract
#[derive(Debug, Clone, Copy)]
pub struct AddressCapability;

impl Capability for AddressCapability {
    const NAME: &'static str = "address";
    const VERSION: u32 = 1;
    type Provider = dyn AddressProvider;
}

/// How the value of a component is entered.
///
/// AI-DLC: unit shop-address · story US-shop-address-provider-contract
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ComponentKind {
    /// Picked from a list (possibly under a parent component).
    List,
    /// A key to look up, such as a postcode.
    Lookup,
    /// Only known from a lookup result.
    Derived,
}

/// One level of the address data of a country (`province`, `ward`, `postcode`…).
///
/// AI-DLC: unit shop-address · story US-shop-address-provider-contract
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AddressComponent {
    /// Stable key, unique within the schema.
    pub key: String,
    /// Translation key of its label.
    pub label_key: String,
    /// Key of the parent component.
    pub parent: Option<String>,
    /// How it is entered.
    pub kind: ComponentKind,
}

impl AddressComponent {
    /// A component without parent.
    pub fn new(key: impl Into<String>, label_key: impl Into<String>, kind: ComponentKind) -> Self {
        Self {
            key: key.into(),
            label_key: label_key.into(),
            parent: None,
            kind,
        }
    }

    /// The same component under `parent`.
    #[must_use]
    pub fn under(mut self, parent: impl Into<String>) -> Self {
        self.parent = Some(parent.into());
        self
    }
}

/// The address data a provider offers for one country.
///
/// AI-DLC: unit shop-address · story US-shop-address-provider-contract
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AddressSchema {
    /// ISO 3166-1 alpha-2 code.
    pub country: String,
    /// Version of the provider's data (stored with every matched address).
    pub data_version: String,
    /// Components, parents first.
    pub components: Vec<AddressComponent>,
    /// Shop field => component key the provider suggests.
    pub default_mapping: BTreeMap<String, String>,
    /// Fields whose prefilled value the shopper may change by default.
    pub default_editable: Vec<String>,
}

impl AddressSchema {
    /// The component `key`.
    pub fn component(&self, key: &str) -> Option<&AddressComponent> {
        self.components.iter().find(|c| c.key == key)
    }
}

/// One choice of a list component.
///
/// AI-DLC: unit shop-address · story US-shop-address-dependent-select
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AddressOption {
    /// Code, stable across languages.
    pub code: String,
    /// Name in the requested language.
    pub name: String,
}

/// A component value found by a postcode lookup.
///
/// AI-DLC: unit shop-address · story US-shop-address-postcode-lookup
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SuggestedValue {
    /// Code, when the component has codes.
    pub code: Option<String>,
    /// Name.
    pub name: String,
}

/// One result of a postcode lookup.
///
/// AI-DLC: unit shop-address · story US-shop-address-postcode-lookup
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AddressSuggestion {
    /// Component key => value.
    pub components: BTreeMap<String, SuggestedValue>,
}

/// What the form submitted for one component.
///
/// AI-DLC: unit shop-address · story US-shop-address-server-normalize
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ComponentInput {
    /// Code picked from the list (already filtered to a safe shape).
    pub code: Option<String>,
    /// Name typed or picked (at most 100 characters).
    pub name: Option<String>,
}

/// A component the provider matched.
///
/// AI-DLC: unit shop-address · story US-shop-address-structured-meta
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MatchedComponent {
    /// Code.
    pub code: String,
    /// Official name.
    pub name: String,
}

/// Result of checking submitted components.
///
/// AI-DLC: unit shop-address · story US-shop-address-server-normalize
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct NormalizedAddress {
    /// Component key => match.
    pub components: BTreeMap<String, MatchedComponent>,
    /// Component key => translation key of why it is wrong (only when surely wrong, not merely unknown).
    pub errors: BTreeMap<String, String>,
}

impl NormalizedAddress {
    /// Whether `key` matched.
    pub fn has(&self, key: &str) -> bool {
        self.components.contains_key(key)
    }
}

/// A label a provider ships, seeded into the translations by `gp247:seed-shop-address`.
///
/// AI-DLC: unit shop-address · story US-shop-address-bundled-vn-provider
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ProviderTranslation {
    /// Translation key.
    pub key: &'static str,
    /// Text.
    pub text: &'static str,
    /// Locale (`vi`, `en`, `ja`…).
    pub locale: &'static str,
}

/// Lists the choices of list components (dependent selects). The answer must depend only on the country, the
/// component, the parent, the locale and the data version: lists are cached across stores and visitors.
///
/// AI-DLC: unit shop-address · story US-shop-address-dependent-select
pub trait ListsAddressOptions: Send + Sync {
    /// Choices of `component` under the parent choice `parent` (`None` for a root component).
    fn options<'a>(
        &'a self,
        country: &'a str,
        component: &'a str,
        parent: Option<&'a str>,
        locale: &'a str,
    ) -> ProviderFuture<'a, Vec<AddressOption>>;
}

/// Resolves a postcode into address components.
///
/// AI-DLC: unit shop-address · story US-shop-address-postcode-lookup
pub trait ResolvesPostcode: Send + Sync {
    /// Addresses matching `postcode` (as typed; the provider normalises full-width digits and dashes).
    fn lookup<'a>(
        &'a self,
        country: &'a str,
        postcode: &'a str,
        locale: &'a str,
    ) -> ProviderFuture<'a, Vec<AddressSuggestion>>;
}

/// A source of address data for one or more countries.
///
/// AI-DLC: unit shop-address · story US-shop-address-provider-contract
pub trait AddressProvider: Send + Sync {
    /// ISO-2 codes of the countries served.
    fn countries(&self) -> &[&'static str];

    /// Components of `country`.
    fn schema<'a>(&'a self, country: &'a str) -> ProviderFuture<'a, AddressSchema>;

    /// Checks `components` (key => submitted value) of `country` and returns official names and codes.
    fn normalize<'a>(
        &'a self,
        country: &'a str,
        components: &'a BTreeMap<String, ComponentInput>,
        locale: &'a str,
    ) -> ProviderFuture<'a, NormalizedAddress>;

    /// The option-listing capability, when implemented.
    fn options(&self) -> Option<&dyn ListsAddressOptions> {
        None
    }

    /// The postcode capability, when implemented.
    fn postcode(&self) -> Option<&dyn ResolvesPostcode> {
        None
    }

    /// Labels and messages the provider ships.
    fn translations(&self) -> &'static [ProviderTranslation] {
        &[]
    }
}
