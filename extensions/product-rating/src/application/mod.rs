//! Review services: settings of a store, reads of the storefront and the admin, the one write service, the data of
//! the product page's review box and the rating given to search engines.
// @aidlc-unit plugin-manager
// @aidlc-story US-product-rating-submit-review

pub mod hook_data;
pub mod queries;
pub mod seo_rating;
pub mod service;
pub mod settings;
