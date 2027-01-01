//! Texts of the order history (S-Cart PHP `ShopOrder`, `OrderManager`, `HasOrderItems`; ADR
//! `shop-admin_order-history-tombstone`): append-only lines whose user-typed parts are escaped before they are stored;
//! the screen renders only `<b>` from them.
// @aidlc-unit shop-admin
// @aidlc-story US-SADM-order-audit-trail
// @aidlc-adr ADR-shop-admin-order-lifecycle-guards

use crate::shop_shipping::domain::tracking::escape_html;

/// First line of an order created on the admin screen.
pub const NEW_ORDER: &str = "New order";
/// Line written just before an order is deleted (kept as a tombstone).
pub const ORDER_DELETED: &str = "Order deleted";
/// History text of money that reached an order after it was canceled.
pub const PAID_AFTER_CANCEL: &str = "Payment received after the order was canceled: refund it, or reopen the order";

/// Line written when an administrator sends the message about an order again.
pub const MAIL_RESENT: &str = "Order e-mail sent to the customer again";

/// `Change <b>field</b> from 'old' to 'new'` — `field` is a fixed column name, the values are escaped.
///
/// AI-DLC: unit shop-admin · story US-SADM-order-audit-trail
pub fn field_change(field: &str, old: &str, new: &str) -> String {
    format!(
        "Change <b>{}</b> from '{}' to '{}'",
        escape_html(field),
        escape_html(old),
        escape_html(new)
    )
}

/// `line` of a change made through `source`, blank for the screens, with what was said about it.
///
/// AI-DLC: unit api-admin-write · story US-api-admin-write-order-status
pub fn through(mut line: String, source: &str, remark: &str) -> String {
    if !source.is_empty() {
        line.push_str(&format!(" ({})", escape_html(source)));
    }
    if !remark.is_empty() {
        line.push_str(&format!(" — {}", escape_html(remark)));
    }
    line
}

/// A note, shown as it was typed, with where it came from.
///
/// AI-DLC: unit api-admin-write · story US-api-admin-write-order-note
pub fn note(text: &str, source: &str) -> String {
    let text = escape_html(text).replace('\n', "<br>\n");
    if source.is_empty() {
        text
    } else {
        format!("[{}] {text}", escape_html(source))
    }
}

/// One changed property of a line: label, old value, new value.
pub type LineChange<'a> = (&'a str, String, String);

/// `<prefix> #<detail>: qty 2→3, price 50→60` with only the changed properties, or `None` when nothing changed.
///
/// AI-DLC: unit shop-admin · story US-SADM-order-audit-trail
pub fn line_edited(prefix: &str, detail_id: &str, changes: &[LineChange<'_>]) -> Option<String> {
    let parts: Vec<String> = changes
        .iter()
        .filter(|(_, old, new)| old != new)
        .map(|(label, old, new)| format!("{label} {}→{}", escape_html(old), escape_html(new)))
        .collect();
    (!parts.is_empty()).then(|| {
        format!(
            "{} #{}: {}",
            escape_html(prefix),
            escape_html(detail_id),
            parts.join(", ")
        )
    })
}

/// `<prefix>: <name>` for a line added on the detail screen.
pub fn line_added(prefix: &str, name: &str) -> String {
    format!("{}: {}", escape_html(prefix), escape_html(name))
}

/// `Remove item pID#<product> (qty <q> @ <price>)`.
pub fn line_removed(product_id: &str, qty: &str, price: &str) -> String {
    format!(
        "Remove item pID#{} (qty {} @ {})",
        escape_html(product_id),
        escape_html(qty),
        escape_html(price)
    )
}

/// `Payment recorded: <amount> (<paid at>)`.
pub fn payment_recorded(amount: &str, paid_at: &str) -> String {
    format!("Payment recorded: {} ({})", escape_html(amount), escape_html(paid_at))
}

/// `Refund recorded: <amount> (<paid at>)`.
pub fn refund_recorded(amount: &str, paid_at: &str) -> String {
    format!("Refund recorded: {} ({})", escape_html(amount), escape_html(paid_at))
}

/// Rust only: `COD of <carrier>: <excess> <currency> above what the order owed, not recorded`.
pub fn cod_excess(carrier: &str, excess: &str, currency: &str) -> String {
    format!(
        "COD of {}: {} {} above what the order owed, not recorded",
        escape_html(carrier),
        escape_html(excess),
        escape_html(currency)
    )
}

/// `Payment request #<id> created (<purpose>, <amount> <currency>)`.
pub fn payment_request_created(id: i64, purpose: &str, amount: &str, currency: &str) -> String {
    format!(
        "Payment request #{id} created ({}, {} {})",
        escape_html(purpose),
        escape_html(amount),
        escape_html(currency)
    )
}

/// `Payment request #<id>` — money of a payment request reached the ledger.
pub fn payment_request_settled(id: i64) -> String {
    format!("Payment request #{id}")
}

/// Rust only: the side effects of a status change failed after their retries (hook keys listed).
pub fn side_effects_failed(hooks: &[String]) -> String {
    let keys: Vec<String> = hooks.iter().map(|h| escape_html(h)).collect();
    format!("Side effects failed: {}", keys.join(", "))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn typed_values_are_escaped_in_history() {
        assert_eq!(
            field_change("phone", "<1>", "a'b"),
            "Change <b>phone</b> from '&lt;1&gt;' to 'a&#039;b'"
        );
        assert_eq!(line_added("Add product", "<script>"), "Add product: &lt;script&gt;");
    }

    #[test]
    fn a_line_edit_lists_only_what_changed() {
        let changes = [
            ("qty", "2".to_string(), "3".to_string()),
            ("price", "50".to_string(), "50".to_string()),
            ("tax", "1".to_string(), "2".to_string()),
        ];
        assert_eq!(
            line_edited("Edit product", "17", &changes).as_deref(),
            Some("Edit product #17: qty 2→3, tax 1→2")
        );
        let same = [("qty", "2".to_string(), "2".to_string())];
        assert_eq!(line_edited("Edit product", "17", &same), None);
    }

    #[test]
    fn money_and_removal_lines_follow_php() {
        assert_eq!(
            line_removed("PRD1", "2", "50.00"),
            "Remove item pID#PRD1 (qty 2 @ 50.00)"
        );
        assert_eq!(
            payment_recorded("10.00", "2026-12-10 10:00"),
            "Payment recorded: 10.00 (2026-12-10 10:00)"
        );
        assert_eq!(refund_recorded("5", "x"), "Refund recorded: 5 (x)");
        assert_eq!(
            payment_request_created(9, "order.balance", "5.00", "USD"),
            "Payment request #9 created (order.balance, 5.00 USD)"
        );
        assert_eq!(payment_request_settled(9), "Payment request #9");
        assert_eq!(side_effects_failed(&["crm".into()]), "Side effects failed: crm");
    }
}
