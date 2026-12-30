//! Shared kernel (ADR-compat-foundation-shared-kernel-types): value types used across GP247 crates.
//! May use the framework's value types (`laravel::numeric`, `laravel::str`, `laravel::time`); never its I/O
//! (ADR-compat-foundation-framework-first).
// @aidlc-unit compat-foundation
// @aidlc-story US-compat-foundation-domain-port-verified

pub mod error;
pub mod locale;
pub mod money;
pub mod network;
pub mod prefixed_id;
pub mod store_id;
pub mod text;

pub use error::DomainError;
pub use locale::Locale;
pub use money::{Currency, CurrencyCode, ExchangeRate, Money, ensure_single_base, format_number, round_half_away};
pub use prefixed_id::{PrefixedId, UlidIdGenerator};
pub use store_id::StoreId;
