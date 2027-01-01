//! Stock movements as atomic, conditional updates (PHP `ShopProduct::updateStock`, `applyStockDelta`).
//!
//! Deviations from PHP, approved as Q-B1b-5: a build product and its components move in one transaction
//! (one short component leaves nothing moved); the enforcement settings are read for the store passed in,
//! not from the request; returning stock never takes `sold` below zero. Like PHP, a build row whose
//! component product no longer exists is skipped. `stock`, `sold` and `kind` are nullable in the shared
//! schema, so a NULL counts as zero (a single product for `kind`).
//!
//! Rows are locked in product-id order over everything an order moves, components included ([`take_stock_of`]), so two
//! orders never wait on each other's rows. A caller that moves several products moves them in one call.
// @aidlc-unit compat-foundation
// @aidlc-story US-CMP-atomic-stock-movement
// @aidlc-story US-api-admin-write-stock-delta
// @aidlc-story US-CMP-stock-zero-not-for-sale
// @aidlc-adr ADR-compat-foundation-framework-first

use std::collections::BTreeMap;

use gp247_core::kernel::StoreId;
use laravel::db::{self, Transaction};
use laravel::event::Event;
use laravel::numeric::Decimal;

use super::settings::effective;
use crate::compat_foundation::domain::stock_policy::{ProductKind, SaleSettings, check_quantity};

/// Store settings keys of the sale and stock rules (same keys as S-Cart PHP).
const SHOW_PRICE: &str = "product_price";
const PREORDER: &str = "product_preorder";
const SELL_OUT_OF_STOCK: &str = "product_buy_out_of_stock";
const MANAGE_STOCK: &str = "product_stock";

/// The stock of one product after a sale or a return.
///
/// AI-DLC: unit api-sync · story US-api-admin-write-shop-events
#[derive(Debug, Clone, PartialEq)]
pub struct StockMove {
    /// Product id.
    pub product_id: String,
    /// Its store.
    pub store_id: Option<String>,
    /// Units that came back, or went when below zero.
    pub delta: Decimal,
    /// Stock now.
    pub stock: Decimal,
}

/// Orders took products out of stock or gave them back, or an outside system moved it. A number an administrator typed is told by `StockChanged` instead.
///
/// AI-DLC: unit api-sync · story US-api-admin-write-shop-events
#[derive(Debug, Clone, Event)]
pub struct StockMoved {
    /// The products, in id order.
    pub moves: Vec<StockMove>,
}

/// A row just updated.
#[derive(Debug, db::FromRow)]
struct StockRow {
    stock: Option<Decimal>,
    store_id: Option<String>,
}

impl StockRow {
    /// What happened to product `id`.
    fn moved(self, id: &str, delta: Decimal) -> StockMove {
        StockMove {
            product_id: id.to_owned(),
            store_id: self.store_id,
            delta,
            stock: self.stock.unwrap_or_default(),
        }
    }
}

/// Sale and stock settings in force for a store (its own value, else the one shared by every store); a missing
/// setting is off, as in PHP.
///
/// Errors: the configuration cannot be read.
///
/// AI-DLC: unit compat-foundation · story US-CMP-atomic-stock-movement
pub async fn sale_settings(store: &StoreId) -> laravel::Result<SaleSettings> {
    let values = effective(store).await?;
    let on = |key: &str| values.get(key).is_some_and(|v| v.trim() == "1");
    Ok(SaleSettings {
        show_price: on(SHOW_PRICE),
        preorder: on(PREORDER),
        sell_out_of_stock: on(SELL_OUT_OF_STOCK),
        manage_stock: on(MANAGE_STOCK),
    })
}

/// Takes `qty` units of a product (and, for a build product, `qty × quantity` of each component) out of
/// stock and adds them to `sold`. When the settings enforce stock, every row must hold enough; otherwise
/// nothing moves and the result is `false`.
///
/// Errors: [`gp247_core::kernel::DomainError`] when `qty` is not positive or has more than two decimals;
/// database errors.
///
/// AI-DLC: unit compat-foundation · story US-CMP-atomic-stock-movement
pub async fn take_stock(product_id: &str, qty: &Decimal, settings: &SaleSettings) -> laravel::Result<bool> {
    let line = [(product_id.to_string(), qty.clone())];
    Ok(take_stock_of(&line, settings).await?.is_ok())
}

/// The first line of a movement that could not take its stock (its place in the list given).
///
/// AI-DLC: unit compat-foundation · story US-CMP-atomic-stock-movement
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ShortLine(pub usize);

/// Takes the stock of every line `(product id, quantity)` of an order at once, all or nothing. The lines are broken
/// down to the products that hold stock, what is needed of each is summed, and those rows are then updated in id
/// order: whatever the lines of two orders and whichever bundles share a component, the orders never wait on each
/// other's rows in a circle, and one component is checked against everything the order needs of it.
///
/// Errors: outer — a quantity that is not positive or has more than two decimals, database errors; inner — the line
/// that is short (nothing moved).
///
/// AI-DLC: unit compat-foundation · story US-CMP-atomic-stock-movement
pub async fn take_stock_of(
    lines: &[(String, Decimal)],
    settings: &SaleSettings,
) -> laravel::Result<Result<(), ShortLine>> {
    let mut tx = db::begin().await?;
    let moved = movements(&mut tx, lines).await?;
    if let Some(index) = moved.missing {
        tx.rollback().await?;
        return Ok(Err(ShortLine(index)));
    }
    let mut moves = Vec::with_capacity(moved.rows.len());
    for (id, (amount, index)) in &moved.rows {
        let Some(row) = take_row(&mut tx, id, amount, settings.enforces_stock(amount)).await? else {
            tx.rollback().await?;
            return Ok(Err(ShortLine(*index)));
        };
        moves.push(row.moved(id, -amount.clone()));
    }
    announce(&mut tx, moves).await?;
    tx.commit().await?;
    Ok(Ok(()))
}

/// Puts `qty` units of a product (and of its components) back into stock, never taking `sold` below zero.
/// Returns `false` when the product does not exist.
///
/// Errors: [`gp247_core::kernel::DomainError`] when `qty` is not positive or has more than two decimals;
/// database errors.
///
/// AI-DLC: unit compat-foundation · story US-CMP-atomic-stock-movement
pub async fn return_stock(product_id: &str, qty: &Decimal) -> laravel::Result<bool> {
    let line = [(product_id.to_string(), qty.clone())];
    Ok(return_stock_of(&line).await? > 0)
}

/// Puts the stock of every line `(product id, quantity)` of an order back, in the same order of rows as
/// [`take_stock_of`]. A product deleted since then has no stock to give back: its line is skipped, as in PHP. Returns
/// how many products were given back.
///
/// Errors: a quantity that is not positive or has more than two decimals; database errors.
///
/// AI-DLC: unit compat-foundation · story US-CMP-atomic-stock-movement
pub async fn return_stock_of(lines: &[(String, Decimal)]) -> laravel::Result<usize> {
    let mut tx = db::begin().await?;
    let moved = movements(&mut tx, lines).await?;
    let mut moves = Vec::with_capacity(moved.rows.len());
    for (id, (amount, _)) in &moved.rows {
        let rows: Vec<StockRow> = db::query!(
            tx,
            "UPDATE gp247_shop_product SET stock = COALESCE(stock, 0) + {amount}, sold = GREATEST(COALESCE(sold, 0) - {amount}, 0),
                    updated_at = (clock_timestamp() AT TIME ZONE 'UTC')::timestamp(0)
             WHERE id = {id} RETURNING stock, store_id"
        )
        .select_as()
        .await?;
        moves.extend(rows.into_iter().map(|row| row.moved(id, amount.clone())));
    }
    announce(&mut tx, moves).await?;
    tx.commit().await?;
    Ok(moved.rows.len())
}

/// What an outside system tells about the stock of a product.
///
/// AI-DLC: unit api-admin-write · story US-api-admin-write-stock-delta
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum StockCommand {
    /// Goods came in, or went out when below zero.
    Add(Decimal),
    /// This many were counted.
    Set(Decimal),
}

/// Why a stock stays as it is.
///
/// AI-DLC: unit api-admin-write · story US-api-admin-write-stock-delta
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StockRefusal {
    /// The product is not there.
    Gone,
    /// It is assembled: its stock comes from its components.
    Components,
    /// A group lists other products and has no stock.
    Group,
    /// Less would be left than nothing, which is refused also where the shop sells beyond its stock.
    Negative,
}

/// Carries out `commands` — a product and what to do with its stock — and returns the stock of each afterwards, in the order given.
/// One that is refused changes nothing and stops no other. The products are taken in id order, as orders take them, so a list and
/// an order never wait for each other. How many were sold stays as it is: these are no sales.
///
/// # Errors
///
/// Database failures (nothing is changed then).
///
/// AI-DLC: unit api-admin-write · story US-api-admin-write-stock-batch
pub async fn command_stock(commands: &[(String, StockCommand)]) -> laravel::Result<Vec<Result<Decimal, StockRefusal>>> {
    let mut turns: Vec<usize> = (0..commands.len()).collect();
    turns.sort_by(|one, other| commands[*one].0.cmp(&commands[*other].0));
    let mut tx = db::begin().await?;
    let mut results = vec![Err(StockRefusal::Gone); commands.len()];
    let mut moves = Vec::new();
    for turn in turns {
        let (id, command) = &commands[turn];
        results[turn] = match command_row(&mut tx, id, command).await? {
            Ok(moved) => {
                let stock = moved.stock.clone();
                if moved.delta != Decimal::from(0) {
                    moves.push(moved);
                }
                Ok(stock)
            }
            Err(refusal) => Err(refusal),
        };
    }
    if !moves.is_empty() {
        announce(&mut tx, moves).await?;
    }
    tx.commit().await?;
    Ok(results)
}

/// Carries out `command` on product `id` with one conditional statement: nothing that happens in the same moment is lost.
async fn command_row(
    tx: &mut Transaction<'_>,
    id: &str,
    command: &StockCommand,
) -> laravel::Result<Result<StockMove, StockRefusal>> {
    const BUILD: i16 = ProductKind::Build as i16;
    const GROUP: i16 = ProductKind::Group as i16;
    let (adds, amount) = match command {
        StockCommand::Add(amount) => (true, amount),
        StockCommand::Set(amount) => (false, amount),
    };
    let rows: Vec<(Decimal, Decimal, Option<String>)> = db::query!(
        tx,
        "UPDATE gp247_shop_product p
         SET stock = CASE WHEN {adds} THEN was.stock + {amount} ELSE {amount} END,
             updated_at = (clock_timestamp() AT TIME ZONE 'UTC')::timestamp(0)
         FROM (SELECT id, COALESCE(stock, 0) AS stock FROM gp247_shop_product WHERE id = {id} FOR UPDATE) was
         WHERE p.id = was.id AND COALESCE(p.kind, 0) NOT IN ({BUILD}, {GROUP}) AND (NOT {adds} OR was.stock + {amount} >= 0)
         RETURNING p.stock, p.stock - was.stock, p.store_id"
    )
    .select_as()
    .await?;
    if let Some((stock, delta, store_id)) = rows.into_iter().next() {
        return Ok(Ok(StockMove {
            product_id: id.to_owned(),
            store_id,
            delta,
            stock,
        }));
    }
    let kind: Option<i16> = db::query!(tx, "SELECT COALESCE(kind, 0) FROM gp247_shop_product WHERE id = {id}")
        .scalar()
        .await?;
    Ok(Err(match kind {
        None => StockRefusal::Gone,
        Some(BUILD) => StockRefusal::Components,
        Some(GROUP) => StockRefusal::Group,
        Some(_) => StockRefusal::Negative,
    }))
}

/// Rows a movement touches.
struct Moved {
    /// Product id → quantity over every line, and the first line needing it; in id order.
    rows: BTreeMap<String, (Decimal, usize)>,
    /// First line whose product does not exist.
    missing: Option<usize>,
}

/// The products `lines` take their stock from — each product itself, then each existing component of a build product —
/// with the quantities summed.
async fn movements(tx: &mut Transaction<'_>, lines: &[(String, Decimal)]) -> laravel::Result<Moved> {
    for (_, qty) in lines {
        check_quantity(qty)?;
    }
    let mut moved = Moved {
        rows: BTreeMap::new(),
        missing: None,
    };
    let ids: Vec<String> = lines.iter().map(|(id, _)| id.clone()).collect();
    if ids.is_empty() {
        return Ok(moved);
    }
    let kinds: BTreeMap<String, i16> = db::query!(
        tx,
        "SELECT id, COALESCE(kind, 0) FROM gp247_shop_product WHERE id IN ({...ids})"
    )
    .select_as::<(String, i16)>()
    .await?
    .into_iter()
    .collect();
    let components: Vec<(String, String, Decimal)> = db::query!(
        tx,
        "SELECT b.build_id, b.product_id, b.quantity FROM gp247_shop_product_build b
         JOIN gp247_shop_product p ON p.id = b.product_id WHERE b.build_id IN ({...ids}) ORDER BY b.build_id, b.product_id"
    )
    .select_as()
    .await?;
    for (index, (id, qty)) in lines.iter().enumerate() {
        let Some(kind) = kinds.get(id) else {
            moved.missing = moved.missing.or(Some(index));
            continue;
        };
        let mut need = |id: &str, amount: Decimal| {
            moved
                .rows
                .entry(id.to_string())
                .and_modify(|(sum, _)| *sum += &amount)
                .or_insert((amount, index));
        };
        need(id, qty.clone());
        if ProductKind::from_stored(*kind) == ProductKind::Build {
            for (_, part, per_unit) in components.iter().filter(|(build, _, _)| build == id) {
                need(part, qty * per_unit);
            }
        }
    }
    Ok(moved)
}

/// Tells of `moves` once `tx`, and whatever it is part of, is saved.
async fn announce(tx: &mut Transaction<'_>, moves: Vec<StockMove>) -> laravel::Result<()> {
    tx.scope(async |_| StockMoved { moves }.dispatch().await).await
}

/// Takes from one row; with `enforce`, only when it holds at least `amount`. `None` when nothing moved.
async fn take_row(
    tx: &mut Transaction<'_>,
    id: &str,
    amount: &Decimal,
    enforce: bool,
) -> laravel::Result<Option<StockRow>> {
    let rows: Vec<StockRow> = db::query!(
        tx,
        "UPDATE gp247_shop_product SET stock = COALESCE(stock, 0) - {amount}, sold = COALESCE(sold, 0) + {amount},
                updated_at = (clock_timestamp() AT TIME ZONE 'UTC')::timestamp(0)
         WHERE id = {id} AND (NOT {enforce} OR COALESCE(stock, 0) >= {amount}) RETURNING stock, store_id"
    )
    .select_as()
    .await?;
    Ok(rows.into_iter().next())
}
