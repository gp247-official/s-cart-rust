//! What an outside system (an ERP, a stock tool) needs to follow the shop: a log of what happened, read through the REST API,
//! and webhooks that send each event as it happens. Lists read by the time of change live with the other lists of the API
//! (`compat_foundation::application::api::changes`).
// @aidlc-unit api-sync

pub mod application;
pub mod domain;
pub mod infrastructure;
