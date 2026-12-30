//! Tells administrators of an order a shopper placed (S-Cart PHP `gp247_listen_order_success`). An order an administrator
//! makes tells nobody: whoever made it knows.
// @aidlc-unit shop-admin
// @aidlc-story US-SADM-003
// @aidlc-story US-admin-shell-realtime-notifications
// @aidlc-adr ADR-admin-shell-realtime-notifications

use gp247_core::admin_shell::application::notices::{Notice, NoticeKind, notify};
use gp247_core::admin_shell::domain::notice::NoticeText;
use laravel::db::{self, col};
use laravel::event::{Event, listener};

use crate::shop_admin::application::order::events::{ORDER_NOTICE, OrderCreated};

/// The kind: a notice leads to the order, as long as it is there.
pub fn order_kind() -> NoticeKind {
    NoticeKind {
        key: ORDER_NOTICE,
        label: "admin.menu_titles.order",
        path: "order/detail/{id}",
        found: |id| Box::pin(async move { db::table("gp247_shop_order").filter(col("id").eq(id)).exists().await }),
    }
}

/// After an order was committed.
///
/// AI-DLC: unit shop-admin · story US-admin-shell-realtime-notifications
#[listener]
pub async fn tell_new_order(event: Event<OrderCreated>) {
    if event.from_storefront {
        notify(Notice {
            kind: ORDER_NOTICE.to_string(),
            id: event.id.clone(),
            text: NoticeText::new("admin.notice.new_order").with("id", &event.id),
            author: None,
        });
    }
}
