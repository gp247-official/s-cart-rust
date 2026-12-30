//! How tracking events move a shipment (S-Cart PHP `ShipmentService::applyEvents`; vector `shop-shipping_tracking`):
//! one dedupe key per event, events in time order, never back in time, a cancelled shipment is never revived,
//! informational events only join the timeline. An event at time 0 means "now" — also when ordering (the PHP
//! domain model; the PHP code sorts the raw value, ADR-shop-shipping-shipment-tracking-channels §1).
// @aidlc-unit shop-shipping
// @aidlc-story US-shop-shipping-tracking-webhook
// @aidlc-story US-shop-shipping-shipment-lifecycle
// @aidlc-adr ADR-shop-shipping-shipment-tracking-channels

use std::str::FromStr;

use laravel::numeric::Decimal;

use crate::shop_shipping::contract::{Money, ShipmentStatus, TrackingEvent};

/// Longest dedupe key in bytes (column `dedupe_key`).
pub const DEDUPE_KEY_MAX_BYTES: usize = 190;
/// Longest stored carrier status, in characters.
pub const PROVIDER_STATUS_MAX: usize = 50;
/// Longest stored event message, in characters.
pub const MESSAGE_MAX: usize = 500;

/// Key that makes an event idempotent: `plugin:tracking:provider_status:occurred_at` (raw time) cut to 190 bytes.
///
/// AI-DLC: unit shop-shipping · story US-shop-shipping-tracking-webhook
pub fn dedupe_key(plugin_key: &str, tracking_number: &str, provider_status: &str, occurred_at: i64) -> String {
    let full = format!("{plugin_key}:{tracking_number}:{provider_status}:{occurred_at}");
    cut_bytes(&full, DEDUPE_KEY_MAX_BYTES).to_string()
}

/// How far ahead of now an event time is believed (clock skew); later times count as now.
pub const FUTURE_SKEW_SECONDS: i64 = 86_400;
/// Largest amount a `numeric(15,2)` column holds.
const MAX_AMOUNT: &str = "9999999999999.99";

/// Whether the shop can store `amount`: not negative, not above `numeric(15,2)`.
///
/// AI-DLC: unit shop-shipping · story US-shop-shipping-provider-contract
pub(crate) fn is_storable(amount: &Decimal) -> bool {
    *amount >= Decimal::from(0) && Decimal::from_str(MAX_AMOUNT).is_ok_and(|max| *amount <= max)
}

/// `money` when the shop can store it, else nothing.
///
/// AI-DLC: unit shop-shipping · story US-shop-shipping-provider-contract
pub(crate) fn storable(money: Option<Money>) -> Option<Money> {
    money.filter(|m| is_storable(&m.amount))
}

/// `event` made safe to apply: a time in the future (beyond a day of clock skew) or negative counts as now (0), so
/// a bad clock or a value in milliseconds cannot freeze the shipment; amounts the shop cannot store are dropped;
/// texts are cut to their columns.
///
/// AI-DLC: unit shop-shipping · story US-shop-shipping-tracking-webhook
pub fn sanitize(event: TrackingEvent, now: i64) -> TrackingEvent {
    let occurred_at = if event.occurred_at < 0 || event.occurred_at > now + FUTURE_SKEW_SECONDS {
        0
    } else {
        event.occurred_at
    };
    TrackingEvent {
        occurred_at,
        provider_status: cut_chars(&event.provider_status, PROVIDER_STATUS_MAX),
        message: cut_chars(&event.message, MESSAGE_MAX),
        cod_amount: storable(event.cod_amount),
        fee: storable(event.fee),
        ..event
    }
}

/// Reference the carrier books under: the order id, then `<order id>-<attempt>` from the second attempt.
///
/// AI-DLC: unit shop-shipping · story US-shop-shipping-shipment-lifecycle
pub fn booking_reference(order_id: &str, attempt: u32) -> String {
    if attempt > 1 {
        format!("{order_id}-{attempt}")
    } else {
        order_id.to_string()
    }
}

/// When an event counts as happening: its time, or `now` for 0.
///
/// AI-DLC: unit shop-shipping · story US-shop-shipping-tracking-webhook
pub fn effective_time(event: &TrackingEvent, now: i64) -> i64 {
    if event.occurred_at > 0 { event.occurred_at } else { now }
}

/// `events` in the order they apply: by effective time, ties keep their order.
///
/// AI-DLC: unit shop-shipping · story US-shop-shipping-tracking-webhook
pub fn in_order(mut events: Vec<TrackingEvent>, now: i64) -> Vec<TrackingEvent> {
    events.sort_by_key(|e| effective_time(e, now));
    events
}

/// The status part of a shipment that events move.
///
/// AI-DLC: unit shop-shipping · story US-shop-shipping-tracking-webhook
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ShipmentState {
    /// Status.
    pub status: ShipmentStatus,
    /// Whether the shipment was cancelled.
    pub cancelled: bool,
    /// Effective time of the last applied event (0 = none).
    pub last_event_at: i64,
}

/// What an event does to the shipment.
///
/// AI-DLC: unit shop-shipping · story US-shop-shipping-tracking-webhook
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EventEffect {
    /// Timeline only (informational, older than the last event, or refused by a cancelled shipment).
    TimelineOnly,
    /// Moves the shipment to a new state.
    Moves(ShipmentState),
}

/// The effect of `event` on `state` at `now`.
///
/// AI-DLC: unit shop-shipping · story US-shop-shipping-tracking-webhook
pub fn effect(state: ShipmentState, event: &TrackingEvent, now: i64) -> EventEffect {
    let Some(status) = event.status else {
        return EventEffect::TimelineOnly;
    };
    if state.cancelled && status != ShipmentStatus::Cancelled {
        return EventEffect::TimelineOnly;
    }
    let at = effective_time(event, now);
    if at < state.last_event_at {
        return EventEffect::TimelineOnly;
    }
    EventEffect::Moves(ShipmentState {
        status,
        cancelled: state.cancelled || status == ShipmentStatus::Cancelled,
        last_event_at: at,
    })
}

/// `tracking_url` kept only when it is an `http(s)` URL.
///
/// AI-DLC: unit shop-shipping · story US-shop-shipping-shipment-lifecycle
pub fn safe_tracking_url(url: &str) -> String {
    let lowered = url.trim().to_ascii_lowercase();
    if lowered.starts_with("https://") || lowered.starts_with("http://") {
        url.trim().to_string()
    } else {
        String::new()
    }
}

/// The first `max` characters of `text`.
///
/// AI-DLC: unit shop-shipping · story US-shop-shipping-tracking-webhook
pub fn cut_chars(text: &str, max: usize) -> String {
    text.chars().take(max).collect()
}

/// Longest text of a carrier written to the log, in characters.
pub const LOG_TEXT_MAX: usize = 200;

/// `text` of a carrier or plugin as it may be logged: short and without control characters, so it can neither forge a
/// line nor fill the disk. Log it as a string field, not with `%`: the formatter then quotes it.
///
/// AI-DLC: unit shop-shipping · story US-shop-shipping-provider-external-adapter
pub fn log_text(text: &str) -> String {
    text.chars().filter(|c| !c.is_control()).take(LOG_TEXT_MAX).collect()
}

/// The longest prefix of `text` of at most `max` bytes ending on a character boundary.
fn cut_bytes(text: &str, max: usize) -> &str {
    if text.len() <= max {
        return text;
    }
    let mut end = max;
    while !text.is_char_boundary(end) {
        end -= 1;
    }
    &text[..end]
}

/// HTML-escapes `& < > " '` (S-Cart PHP `e()`), for texts written into order history.
///
/// AI-DLC: unit shop-shipping · story US-shop-shipping-shipment-lifecycle
pub fn escape_html(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for c in text.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&#039;"),
            other => out.push(other),
        }
    }
    out
}

/// Suffix of a status history line: ` [<plugin>:<carrier status>]`, escaped.
///
/// AI-DLC: unit shop-shipping · story US-shop-shipping-shipment-lifecycle
pub fn history_suffix(plugin_key: &str, provider_status: &str) -> String {
    format!(" [{}]", escape_html(&format!("{plugin_key}:{provider_status}")))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn event(status: Option<ShipmentStatus>, at: i64) -> TrackingEvent {
        TrackingEvent {
            tracking_number: "T1".into(),
            status,
            provider_status: "x".into(),
            occurred_at: at,
            message: String::new(),
            cod_settled: false,
            cod_amount: None,
            fee: None,
        }
    }

    fn state(status: ShipmentStatus, cancelled: bool, last: i64) -> ShipmentState {
        ShipmentState {
            status,
            cancelled,
            last_event_at: last,
        }
    }

    #[test]
    fn php_tracking_vector() {
        let doc: serde_json::Value =
            serde_json::from_str(include_str!("../../../tests/vectors/shop-shipping_tracking.json")).unwrap();
        for case in doc["cases"].as_array().unwrap() {
            let (input, expected) = (&case["input"], &case["expected"]);
            match case["kind"].as_str().unwrap() {
                "order_status" => {
                    let status = ShipmentStatus::parse(input["status"].as_str().unwrap()).unwrap();
                    assert_eq!(
                        i64::from(status.order_shipping_status()),
                        expected["shipping_status"].as_i64().unwrap()
                    );
                    assert_eq!(status.is_final(), expected["final"].as_bool().unwrap());
                    assert_eq!(status.label_key(), expected["label_key"].as_str().unwrap());
                }
                "dedupe_key" => assert_eq!(
                    dedupe_key(
                        input["plugin_key"].as_str().unwrap(),
                        input["tracking_number"].as_str().unwrap(),
                        input["provider_status"].as_str().unwrap(),
                        input["occurred_at"].as_i64().unwrap(),
                    ),
                    expected["dedupe_key"].as_str().unwrap(),
                    "{}",
                    case["name"]
                ),
                _ => assert_eq!(
                    booking_reference(
                        input["order_id"].as_str().unwrap(),
                        u32::try_from(input["attempt"].as_u64().unwrap()).unwrap()
                    ),
                    expected["booking_reference"].as_str().unwrap()
                ),
            }
        }
    }

    #[test]
    fn events_never_move_back_in_time() {
        let moved = state(ShipmentStatus::Delivered, false, 2000);
        assert_eq!(
            effect(moved, &event(Some(ShipmentStatus::InTransit), 1500), 9000),
            EventEffect::TimelineOnly
        );
        assert!(matches!(
            effect(moved, &event(Some(ShipmentStatus::Returning), 2000), 9000),
            EventEffect::Moves(_)
        ));
    }

    #[test]
    fn a_cancelled_shipment_only_accepts_cancelled() {
        let cancelled = state(ShipmentStatus::Cancelled, true, 100);
        assert_eq!(
            effect(cancelled, &event(Some(ShipmentStatus::Delivered), 200), 300),
            EventEffect::TimelineOnly
        );
        assert!(matches!(
            effect(cancelled, &event(Some(ShipmentStatus::Cancelled), 200), 300),
            EventEffect::Moves(_)
        ));
    }

    #[test]
    fn informational_events_only_join_the_timeline() {
        assert_eq!(
            effect(state(ShipmentStatus::Pending, false, 0), &event(None, 5), 9),
            EventEffect::TimelineOnly
        );
    }

    #[test]
    fn time_zero_means_now_also_when_ordering() {
        let ordered = in_order(
            vec![
                event(Some(ShipmentStatus::Delivered), 0),
                event(Some(ShipmentStatus::PickedUp), 100),
            ],
            500,
        );
        assert_eq!(ordered[0].status, Some(ShipmentStatus::PickedUp));
        let picked = match effect(state(ShipmentStatus::Pending, false, 0), &ordered[0], 500) {
            EventEffect::Moves(s) => s,
            EventEffect::TimelineOnly => panic!("should move"),
        };
        assert!(matches!(effect(picked, &ordered[1], 500), EventEffect::Moves(s) if s.last_event_at == 500));
    }

    #[test]
    fn far_future_or_negative_times_count_as_now_and_bad_amounts_are_dropped() {
        let now = 1_800_000_000;
        let mut late = event(Some(ShipmentStatus::Delivered), 1_800_000_000_000);
        late.fee = Some(Money {
            amount: Decimal::from_str("-5").unwrap(),
            currency: "VND".into(),
        });
        late.cod_amount = Some(Money::parse("99999999999999999", "VND"));
        let clean = sanitize(late, now);
        assert_eq!(clean.occurred_at, 0);
        assert!(clean.fee.is_none() && clean.cod_amount.is_none());
        assert_eq!(sanitize(event(None, -3), now).occurred_at, 0);
        assert_eq!(
            sanitize(event(None, now + 3600), now).occurred_at,
            now + 3600,
            "within a day of skew"
        );
        assert_eq!(sanitize(event(None, 5), now).provider_status, "x");
    }

    #[test]
    fn helpers_sanitise_text() {
        assert_eq!(safe_tracking_url(" HTTPS://t.example/1 "), "HTTPS://t.example/1");
        assert_eq!(safe_tracking_url("javascript:alert(1)"), "");
        assert_eq!(history_suffix("GHN", ""), " [GHN:]");
        assert_eq!(escape_html("<b>&'\""), "&lt;b&gt;&amp;&#039;&quot;");
        assert_eq!(dedupe_key("K", &"é".repeat(100), "s", 1).len(), 190);
        assert_eq!(cut_chars("abcdef", 3), "abc");
        assert_eq!(log_text("a\nb\r\u{1b}[31mđ"), "ab[31mđ");
        assert_eq!(log_text(&"\nđ".repeat(300)), "đ".repeat(LOG_TEXT_MAX));
    }
}
