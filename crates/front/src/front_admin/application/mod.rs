//! Application layer of front-admin: one write service per record kind, reading and writing through the
//! framework's query builder in the admin's store scope.
// @aidlc-unit front-admin
// @aidlc-story US-FADM-006

pub mod banners;
pub mod code_groups;
pub mod layout_blocks;
pub mod layout_pages;
pub mod links;
pub mod media;
pub mod page_duplicator;
pub mod pages;
pub mod records;
pub mod themes;
