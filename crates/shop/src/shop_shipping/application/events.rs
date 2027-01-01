//! Tracking events, whatever their source (carrier webhook, external service, periodic sync, administrator): each
//! event in its own transaction — stored once by its dedupe key, moving the shipment in time order, then the order's
//! `shipping_status` through the one seam [`apply_to_order`], then cash on delivery (ADR-shop-shipping-shipment-
//! tracking-channels). Settled COD is announced with [`ShipmentCodSettled`] once committed; the Unit owning the
//! order's payment ledger records it.
// @aidlc-unit shop-shipping
// @aidlc-story US-shop-shipping-tracking-webhook
// @aidlc-story US-shop-shipping-shipment-lifecycle
// @aidlc-story US-shop-shipping-cod
// @aidlc-adr ADR-shop-shipping-shipment-tracking-channels

use std::sync::Arc;

use gp247_core::compat_foundation::infrastructure::translations::CoreTranslations;
use gp247_core::kernel::locale::Locale;
use gp247_core::kernel::prefixed_id::UlidIdGenerator;
use gp247_core::kernel::store_id::StoreId;
use laravel::db::{self, Transaction};
use laravel::event::Event;
use laravel::numeric::Decimal;

use super::guard::{guarded, sync_limit};
use super::providers::ShippingProviders;
use super::rate_service::exchange_rates;
use super::settings::StoreSettings;
use super::shipments::{Shipment, ShipmentError, by_tracking, carrier};
use crate::shop_admin::application::order::events::OrderStatusChanged;
use crate::shop_admin::application::order::ledger::tell_overpaid;
use crate::shop_shipping::contract::{Money, ProviderError, ShipmentStatus, TrackingEvent};
use crate::shop_shipping::domain::cod::{over_collected, settle, transaction_id};
use crate::shop_shipping::domain::tracking::{
    EventEffect, MESSAGE_MAX, PROVIDER_STATUS_MAX, ShipmentState, cut_chars, dedupe_key, effect, escape_html,
    history_suffix, in_order, log_text, sanitize,
};
use gp247_core::plugin_manager::application::active::ActiveExtensions;

/// Event source: a carrier webhook.
pub const SOURCE_WEBHOOK: &str = "webhook";
/// Event source: a sync (button or schedule).
pub const SOURCE_SYNC: &str = "sync";
/// Most shipments one scheduled run syncs.
pub const SYNC_BATCH: usize = 50;
/// Meta key marking that a COD settlement was recorded for the shipment.
const COD_SETTLED_META: &str = "cod_settled_at";

/// Which shipments events from an outside source may reach.
///
/// AI-DLC: unit shop-shipping · story US-shop-shipping-tracking-webhook
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct EventScope {
    /// Only shipments of this store (the store whose secret authenticated the call).
    pub store: Option<String>,
    /// Only shipments of stores where the carrier runs (webhooks, external services).
    pub require_running: bool,
}

/// A carrier settled the cash it collected on delivery for an order; the payment ledger records `amount` under
/// `txn_id` (idempotent across every order). Dispatched inside the event's transaction, delivered after commit.
///
/// AI-DLC: unit shop-shipping · story US-shop-shipping-cod
#[derive(Debug, Clone, PartialEq, Eq, Event)]
pub struct ShipmentCodSettled {
    /// Order.
    pub order_id: String,
    /// Amount to record, in the order currency (at most its balance).
    pub amount: String,
    /// Order currency.
    pub currency: String,
    /// Payment method (the carrier id).
    pub method: String,
    /// Payment transaction id (`<carrier>:<tracking>`).
    pub txn_id: String,
    /// Note of the payment line.
    pub note: String,
}

/// English texts used when a key is not translated yet (S-Cart PHP passes the same defaults).
const DEFAULT_TEXTS: [(&str, &str); 14] = [
    (
        "admin.shipment.history_created",
        "Shipment :tracking booked with :carrier",
    ),
    ("admin.shipment.history_status", "Shipment :tracking: :status"),
    (
        "admin.shipment.history_cod",
        "COD :amount recorded from :carrier (:tracking)",
    ),
    (
        "admin.shipment.history_cod_mismatch",
        "Carrier reported :carrier_amount COD, order balance is :balance",
    ),
    ("admin.shipment.status_pending", "Awaiting pick-up"),
    ("admin.shipment.status_picked_up", "Picked up"),
    ("admin.shipment.status_in_transit", "In transit"),
    ("admin.shipment.status_out_for_delivery", "Out for delivery"),
    ("admin.shipment.status_delivery_failed", "Delivery failed"),
    ("admin.shipment.status_delivered", "Delivered"),
    ("admin.shipment.status_returning", "Returning"),
    ("admin.shipment.status_returned", "Returned"),
    ("admin.shipment.status_cancelled", "Cancelled"),
    ("admin.shipment.status_exception", "Exception"),
];

/// `key` translated in `locale` with `params`; the English default, else the key, when untranslated.
pub(crate) async fn trans(locale: &str, key: &str, params: &[(&str, &str)]) -> String {
    let default = DEFAULT_TEXTS.iter().find(|(k, _)| *k == key).map(|(_, text)| *text);
    let Ok(locale) = Locale::parse(locale).or_else(|_| Locale::parse(Locale::FALLBACK)) else {
        return key.to_string();
    };
    match laravel::resolve::<CoreTranslations>().await {
        Ok(translations) => translations.snapshot().translate(&locale, key, default, params),
        Err(_) => key.to_string(),
    }
}

/// Stores `event` of shipment `shipment_id` once; `false` when its dedupe key was seen.
///
/// # Errors
///
/// Database failures.
pub(crate) async fn record_event(
    tx: &mut Transaction<'_>,
    shipment_id: &str,
    plugin_key: &str,
    event: &TrackingEvent,
    source: &str,
    now: i64,
) -> laravel::Result<bool> {
    let status = event.status.map(ShipmentStatus::as_str);
    let provider_status = cut_chars(&event.provider_status, PROVIDER_STATUS_MAX);
    let message = cut_chars(&event.message, MESSAGE_MAX);
    let at = if event.occurred_at > 0 { event.occurred_at } else { now };
    let key = dedupe_key(
        plugin_key,
        &event.tracking_number,
        &event.provider_status,
        event.occurred_at,
    );
    let inserted = db::query!(
        tx,
        "INSERT INTO gp247_shop_shipment_event (shipment_id, status, provider_status, occurred_at, message, source, dedupe_key, created_at) VALUES ({shipment_id}, {status}::text, {provider_status}, (to_timestamp({at}) AT TIME ZONE 'UTC')::timestamp(0), {message}, {source}, {key}, (now() AT TIME ZONE 'UTC')::timestamp(0)) ON CONFLICT (dedupe_key) DO NOTHING"
    )
    .insert()
    .await?;
    Ok(inserted.rows_affected() > 0)
}

/// Writes one line of order history.
///
/// # Errors
///
/// Database or id failures.
pub(crate) async fn history(
    tx: &mut Transaction<'_>,
    order_id: &str,
    content: &str,
    admin_id: &str,
    order_status: i32,
) -> laravel::Result<()> {
    let id = UlidIdGenerator
        .next("ODH")
        .map_err(|e| laravel::Error::from(std::io::Error::other(e.to_string())))?
        .as_str()
        .to_string();
    let admin = if admin_id.is_empty() { "0" } else { admin_id };
    db::query!(
        tx,
        "INSERT INTO gp247_shop_order_history (id, order_id, content, admin_id, customer_id, order_status_id, add_date) VALUES ({id}, {order_id}, {content}, {admin}, '0', {order_status}, (now() AT TIME ZONE 'UTC')::timestamp(0))"
    )
    .insert()
    .await?;
    Ok(())
}

/// The one seam that moves an order's `shipping_status` from a shipment: only when the status it means differs, with
/// one history line `<status label> [<carrier>:<carrier status>]`. Order status and stock are never touched.
///
/// # Errors
///
/// Database failures.
///
/// AI-DLC: unit shop-shipping · story US-shop-shipping-shipment-lifecycle
#[allow(clippy::too_many_arguments)] // WHY: the history line needs every part; a struct would only rename them.
pub async fn apply_to_order(
    tx: &mut Transaction<'_>,
    order_id: &str,
    plugin_key: &str,
    tracking: &str,
    status: ShipmentStatus,
    provider_status: &str,
    admin_id: &str,
    locale: &str,
) -> laravel::Result<bool> {
    let current: Vec<(i32, i32)> = db::query!(
        tx,
        "SELECT shipping_status, status FROM gp247_shop_order WHERE id = {order_id} FOR UPDATE"
    )
    .select_as()
    .await?;
    let Some((shipping_status, order_status)) = current.into_iter().next() else {
        return Ok(false);
    };
    let target = status.order_shipping_status();
    if target == shipping_status {
        return Ok(false);
    }
    db::query!(
        tx,
        "UPDATE gp247_shop_order SET shipping_status = {target}, updated_at = (now() AT TIME ZONE 'UTC')::timestamp(0) WHERE id = {order_id}"
    )
    .update()
    .await?;
    OrderStatusChanged {
        id: order_id.to_string(),
        field: "shipping_status",
        from: shipping_status,
        to: target,
    }
    .dispatch()
    .await?;
    let label = trans(locale, &status.label_key(), &[]).await;
    let content = trans(
        locale,
        "admin.shipment.history_status",
        &[("tracking", &escape_html(tracking)), ("status", &label)],
    )
    .await
        + &history_suffix(plugin_key, provider_status);
    history(tx, order_id, &content, admin_id, order_status).await?;
    Ok(true)
}

/// Applies one event to `shipment` in its own transaction; `false` when the event was already stored.
///
/// # Errors
///
/// Database failures.
///
/// AI-DLC: unit shop-shipping · story US-shop-shipping-tracking-webhook
pub async fn apply_one(
    shipment: &Shipment,
    event: &TrackingEvent,
    source: &str,
    admin_id: &str,
    locale: &str,
    now: i64,
) -> laravel::Result<bool> {
    let settings = StoreSettings::load(&StoreId::parse(&shipment.store_id).unwrap_or_else(|_| StoreId::root())).await?;
    let rates = exchange_rates().await?;
    let id = shipment.id.as_str();
    db::transaction(async |tx| {
        if !record_event(tx, id, &shipment.plugin_key, event, source, now).await? {
            return Ok(false);
        }
        // WHY: read under lock so two sources of the same shipment cannot both move it from the same state.
        let locked: Vec<(String, Option<String>, String)> = db::query!(
            tx,
            "SELECT status, to_char(cancelled_at, 'YYYY-MM-DD') AS cancelled, COALESCE(meta, '') FROM gp247_shop_shipment WHERE id = {id} FOR UPDATE"
        )
        .select_as()
        .await?;
        let Some((status, cancelled, meta)) = locked.into_iter().next() else {
            return Ok(false);
        };
        let mut meta: serde_json::Map<String, serde_json::Value> = serde_json::from_str(&meta).unwrap_or_default();
        let state = ShipmentState {
            status: ShipmentStatus::from_stored(&status),
            cancelled: cancelled.is_some(),
            last_event_at: meta.get("last_event_at").and_then(serde_json::Value::as_i64).unwrap_or(0),
        };
        let cod_due = event.cod_settled
            && settings.cod_auto_record()
            && !state.cancelled
            && !meta.contains_key(COD_SETTLED_META);
        if cod_due {
            meta.insert(COD_SETTLED_META.into(), serde_json::Value::from(now));
        }
        let moved = effect(state, event, now);
        if let EventEffect::Moves(next) = moved {
            meta.insert("last_event_at".into(), serde_json::Value::from(next.last_event_at));
        }
        let meta_text = serde_json::Value::Object(meta).to_string();
        if let EventEffect::Moves(next) = moved {
            let meta = meta_text.as_str();
            let (new_status, provider_status) = (next.status.as_str(), cut_chars(&event.provider_status, PROVIDER_STATUS_MAX));
            let fee = event.fee.as_ref().map(|f| f.amount.clone());
            let cancel = next.status == ShipmentStatus::Cancelled;
            db::query!(
                tx,
                "UPDATE gp247_shop_shipment SET status = {new_status}, provider_status = {provider_status}, meta = {meta}, fee = COALESCE({fee}::numeric, fee), cancelled_at = CASE WHEN {cancel} THEN (now() AT TIME ZONE 'UTC')::timestamp(0) ELSE cancelled_at END, updated_at = (now() AT TIME ZONE 'UTC')::timestamp(0) WHERE id = {id}"
            )
            .update()
            .await?;
            apply_to_order(tx, &shipment.order_id, &shipment.plugin_key, &shipment.tracking_number, next.status, &provider_status, admin_id, locale).await?;
        } else if cod_due {
            let meta = meta_text.as_str();
            db::query!(tx, "UPDATE gp247_shop_shipment SET meta = {meta} WHERE id = {id}")
                .update()
                .await?;
        }
        // WHY: one settlement per shipment: a repeated or late `cod_settled` must not announce or warn again.
        if cod_due {
            cod(tx, shipment, event, &rates, locale).await?;
        }
        Ok(true)
    })
    .await
}

/// Records a settled COD: announces the payment and warns in history when the carrier amount differs.
async fn cod(
    tx: &mut Transaction<'_>,
    shipment: &Shipment,
    event: &TrackingEvent,
    rates: &std::collections::BTreeMap<String, Decimal>,
    locale: &str,
) -> laravel::Result<()> {
    let order_id = shipment.order_id.as_str();
    let rows: Vec<(Decimal, String, i32)> = db::query!(
        tx,
        "SELECT COALESCE(balance, 0), currency, status FROM gp247_shop_order WHERE id = {order_id} FOR UPDATE"
    )
    .select_as()
    .await?;
    let Some((balance, currency, order_status)) = rows.into_iter().next() else {
        return Ok(());
    };
    let reported = event
        .cod_amount
        .clone()
        .unwrap_or_else(|| Money::new(shipment.cod_amount.clone(), &shipment.currency));
    let over = over_collected(&reported, &currency, &balance, rates);
    if over.is_some() {
        tell_overpaid(order_id);
    }
    let Some(settled) = settle(&reported, &currency, &balance, rates) else {
        if let Some(collected) = over {
            mismatch(tx, order_id, order_status, &collected, &balance, locale).await?;
        }
        return Ok(());
    };
    let (amount, carrier, tracking) = (
        settled.amount.to_string(),
        escape_html(&shipment.plugin_key),
        escape_html(&shipment.tracking_number),
    );
    let note = trans(
        locale,
        "admin.shipment.history_cod",
        &[("amount", &amount), ("carrier", &carrier), ("tracking", &tracking)],
    )
    .await;
    ShipmentCodSettled {
        order_id: shipment.order_id.clone(),
        amount: amount.clone(),
        currency: currency.clone(),
        method: shipment.plugin_key.clone(),
        txn_id: transaction_id(&shipment.plugin_key, &shipment.tracking_number),
        note,
    }
    .dispatch()
    .await?;
    if settled.mismatch {
        mismatch(tx, order_id, order_status, &settled.reported, &balance, locale).await?;
    }
    Ok(())
}

/// Says in the history of order `order_id` that the carrier collected `collected` where `balance` was owed.
async fn mismatch(
    tx: &mut Transaction<'_>,
    order_id: &str,
    order_status: i32,
    collected: &Decimal,
    balance: &Decimal,
    locale: &str,
) -> laravel::Result<()> {
    let (collected, owed) = (collected.to_string(), balance.normalized().to_string());
    let content = trans(
        locale,
        "admin.shipment.history_cod_mismatch",
        &[("carrier_amount", &collected), ("balance", &owed)],
    )
    .await;
    history(tx, order_id, &content, "0", order_status).await
}

/// Applies `events` of carrier `plugin_key` in time order; events about unknown tracking numbers are skipped. Returns
/// how many were new.
///
/// # Errors
///
/// Database failures (events applied before the failure stay applied).
///
/// AI-DLC: unit shop-shipping · story US-shop-shipping-tracking-webhook
pub async fn apply_events(
    plugin_key: &str,
    events: Vec<TrackingEvent>,
    source: &str,
    locale: &str,
) -> laravel::Result<usize> {
    apply_events_scoped(plugin_key, events, source, locale, &EventScope::default()).await
}

/// Same as [`apply_events`] for events from outside: each event is cleaned first, and only reaches shipments allowed
/// by `scope`.
///
/// # Errors
///
/// As [`apply_events`].
///
/// AI-DLC: unit shop-shipping · story US-shop-shipping-tracking-webhook
pub async fn apply_events_scoped(
    plugin_key: &str,
    events: Vec<TrackingEvent>,
    source: &str,
    locale: &str,
    scope: &EventScope,
) -> laravel::Result<usize> {
    let now = laravel::now().timestamp().as_second();
    let cleaned: Vec<TrackingEvent> = events.into_iter().map(|e| sanitize(e, now)).collect();
    let snapshot = laravel::resolve::<ActiveExtensions>().await?.current().await;
    let providers = laravel::resolve::<ShippingProviders>().await?;
    let mut applied = 0;
    for event in in_order(cleaned, now) {
        let Some(shipment) = by_tracking(plugin_key, &event.tracking_number).await? else {
            tracing::debug!(provider = plugin_key, "tracking event for an unknown shipment ignored");
            continue;
        };
        if scope.store.as_deref().is_some_and(|store| store != shipment.store_id) {
            tracing::warn!(
                provider = plugin_key,
                "tracking event for a shipment of another store ignored"
            );
            continue;
        }
        if scope.require_running {
            let store = StoreId::parse(&shipment.store_id).unwrap_or_else(|_| StoreId::root());
            if providers.find(&store, &snapshot, plugin_key).is_none() {
                tracing::debug!(
                    provider = plugin_key,
                    "tracking event for a store where the carrier is off ignored"
                );
                continue;
            }
        }
        if apply_one(&shipment, &event, source, "0", locale, now).await? {
            applied += 1;
        }
    }
    Ok(applied)
}

/// Asks the carrier for the events of `shipment` and applies them; stamps the sync time.
///
/// # Errors
///
/// [`ShipmentError::NoProvider`] when the carrier cannot track; the carrier's failure (sync time untouched).
///
/// AI-DLC: unit shop-shipping · story US-shop-shipping-tracking-webhook
pub async fn sync(shipment: &Shipment, locale: &str) -> Result<usize, ShipmentError> {
    let store = StoreId::parse(&shipment.store_id).unwrap_or_else(|_| StoreId::root());
    let Some((entry, set)) = carrier(&store, &shipment.plugin_key).await? else {
        return Err(ShipmentError::NoProvider);
    };
    if !set.tracking || entry.provider.tracking().is_none() {
        return Err(ShipmentError::NoProvider);
    }
    let provider = Arc::clone(&entry.provider);
    let reference = shipment.reference();
    let events = guarded(sync_limit(), async move {
        match provider.tracking() {
            Some(tracking) => tracking.track(&reference).await,
            None => Err(ProviderError::new("not_supported", "")),
        }
    })
    .await
    .map_err(ShipmentError::Carrier)?;
    // WHY: an answer about shipment A must not move other shipments of the carrier.
    let own: Vec<TrackingEvent> = events
        .into_iter()
        .filter(|e| e.tracking_number.is_empty() || e.tracking_number == shipment.tracking_number)
        .map(|e| TrackingEvent {
            tracking_number: shipment.tracking_number.clone(),
            ..e
        })
        .collect();
    let applied = apply_events(&shipment.plugin_key, own, SOURCE_SYNC, locale).await?;
    stamp_synced(&shipment.id).await?;
    Ok(applied)
}

/// Stamps the sync time of shipment `id`.
async fn stamp_synced(id: &str) -> laravel::Result<()> {
    db::query!(
        "UPDATE gp247_shop_shipment SET last_synced_at = (now() AT TIME ZONE 'UTC')::timestamp(0) WHERE id = {id}"
    )
    .update()
    .await?;
    Ok(())
}

/// A shipment due for sync: not final, not hand-written, last sync older than its store's interval.
#[derive(Debug, Clone, db::FromRow)]
struct Due {
    id: String,
    store_id: String,
    minutes_since: Option<i64>,
}

/// Asks the carriers about at most [`SYNC_BATCH`] shipments that are due (scheduled every five minutes); a failure is
/// logged and the shipment waits a full interval before the next try. Returns how many were synced.
///
/// # Errors
///
/// Database failures.
///
/// AI-DLC: unit shop-shipping · story US-shop-shipping-tracking-webhook
pub async fn sync_due(locale: &str) -> laravel::Result<usize> {
    let candidates: Vec<Due> = db::query!(
        "SELECT id, store_id, (EXTRACT(EPOCH FROM ((now() AT TIME ZONE 'UTC')::timestamp(0) - last_synced_at)) / 60)::bigint AS minutes_since FROM gp247_shop_shipment WHERE status NOT IN ('delivered', 'returned', 'cancelled') AND plugin_key <> 'manual' AND cancelled_at IS NULL ORDER BY last_synced_at NULLS FIRST, id LIMIT 500"
    )
    .select_as()
    .await?;
    let (mut asked, mut synced) = (0, 0);
    let mut intervals: std::collections::BTreeMap<String, i64> = std::collections::BTreeMap::new();
    for due in candidates {
        if asked >= SYNC_BATCH {
            break;
        }
        let interval = match intervals.get(&due.store_id) {
            Some(minutes) => *minutes,
            None => {
                let store = StoreId::parse(&due.store_id).unwrap_or_else(|_| StoreId::root());
                let minutes = i64::from(StoreSettings::load(&store).await?.sync_interval_minutes());
                intervals.insert(due.store_id.clone(), minutes);
                minutes
            }
        };
        if due.minutes_since.is_some_and(|m| m < interval) {
            continue;
        }
        let Some(shipment) = super::shipments::find(&due.id).await? else {
            continue;
        };
        match sync(&shipment, locale).await {
            Ok(_) => {
                asked += 1;
                synced += 1;
            }
            Err(ShipmentError::NoProvider) => stamp_synced(&shipment.id).await?,
            Err(error) => {
                // WHY counted: a carrier that hangs would otherwise hold one run for every shipment that is due.
                asked += 1;
                let code = match &error {
                    ShipmentError::Carrier(e) => log_text(&e.code),
                    other => other.message_key().unwrap_or("failure").to_string(),
                };
                tracing::warn!(provider = %shipment.plugin_key, code = code.as_str(), "scheduled tracking sync failed");
                stamp_synced(&shipment.id).await?;
            }
        }
    }
    Ok(synced)
}
