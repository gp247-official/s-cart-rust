//! Storefront pieces every shop page shares: the common screen context, the registry other crates contribute to,
//! the home page and the language switch. Shop pages live in `gp247-shop` and call [`application::context`].
// @aidlc-unit storefront
// @aidlc-adr ADR-storefront-screen-context-contributors

pub mod application;
pub mod domain;
pub mod infrastructure;
