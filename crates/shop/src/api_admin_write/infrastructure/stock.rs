//! `POST /api/v2/core/product/{id}/stock` and `/stock/batch`: goods received or issued, and stock counted. Done once per key, in the same
//! moment as orders, without losing either.
// @aidlc-unit api-admin-write
// @aidlc-story US-api-admin-write-stock-delta
// @aidlc-story US-api-admin-write-stock-absolute
// @aidlc-story US-api-admin-write-stock-batch

use std::collections::HashMap;

use gp247_core::admin_shell::infrastructure::models::AdminUser;
use gp247_core::api_sync::infrastructure::writing::{Key, only, sent, write_once};
use gp247_core::compat_foundation::application::api::failure::ApiFailure;
use gp247_core::compat_foundation::application::api::reading::json_number;
use gp247_core::kernel::StoreId;
use gp247_core::rbac::application::access::is_administrator;
use laravel::db;
use laravel::http::Response;
use laravel::numeric::Decimal;
use laravel::prelude::*;
use laravel::validation::InvalidInput;
use serde_json::{Map, Value, json};

use super::fields::{Writer, amount, text, wrong};
use super::products::TABLE;
use crate::compat_foundation::application::stock::{StockCommand, StockRefusal, command_stock};
use crate::shop_admin::application::gates::product_gates;

/// Most lines of one list.
const BATCH_MAX: usize = 100;
/// Largest amount of one command.
const AMOUNT_MAX: i64 = 999_999_999;
/// Decimal places a quantity may have where the store counts in fractions.
const PLACES: i64 = 2;
/// Longest id and SKU of a line.
const ID_MAX: usize = 100;
const SKU_MAX: usize = 100;

/// Code and message of a command that is not carried out.
type Refused = (&'static str, &'static str);

const NOT_FOUND: Refused = ("not_found", "Not found");
const SKU_NOT_FOUND: Refused = ("sku_not_found", "No product has this SKU");
const SKU_AMBIGUOUS: Refused = ("sku_ambiguous", "Several products share this SKU; send the id");
const WHOLE_ONLY: Refused = ("invalid_quantity", "The store of this product counts in whole numbers");
const FORBIDDEN: Refused = ("forbidden", "Only an administrator may set the stock outright");

/// Why `refusal`, told to an application.
const fn why(refusal: StockRefusal) -> Refused {
    match refusal {
        StockRefusal::Gone => NOT_FOUND,
        StockRefusal::Components => (
            "stock_managed_by_components",
            "The stock of a build product comes from its components",
        ),
        StockRefusal::Group => ("group_has_no_stock", "A group has no stock; its products do"),
        StockRefusal::Negative => ("stock_would_be_negative", "Not enough stock to issue this quantity"),
    }
}

/// The quantity of `command`.
const fn quantity(command: &StockCommand) -> &Decimal {
    let (StockCommand::Add(quantity) | StockCommand::Set(quantity)) = command;
    quantity
}

/// Decimal places `number` needs; below zero for round tens.
fn places(number: &Decimal) -> i64 {
    number.normalized().fractional_digit_count()
}

/// Whether the store counts the quantity of `command`, in whole numbers unless it sells by fractions.
async fn counts(store: &StoreId, command: &StockCommand) -> laravel::Result<bool> {
    Ok(places(quantity(command)) <= 0 || product_gates(store).await?.decimal_quantities())
}

/// The command of `sent`: `delta` or `set`, exactly one.
fn command(sent: &Map<String, Value>) -> laravel::Result<StockCommand> {
    let (name, command) = match (amount(sent, "delta")?, amount(sent, "set")?) {
        (Some(delta), None) if delta == Decimal::from(0) => {
            return Err(wrong("delta", "The difference cannot be zero."));
        }
        (Some(delta), None) => ("delta", StockCommand::Add(delta)),
        (None, Some(count)) if count < Decimal::from(0) => {
            return Err(wrong("set", "The stock cannot be below zero."));
        }
        (None, Some(count)) => ("set", StockCommand::Set(count)),
        _ => return Err(wrong("delta", "Send either delta or set.")),
    };
    let asked = quantity(&command);
    let most = Decimal::from(AMOUNT_MAX);
    if *asked > most || *asked < -most {
        return Err(wrong(name, "This number is too large."));
    }
    if places(asked) > PLACES {
        return Err(wrong(name, "This number has too many decimal places."));
    }
    Ok(command)
}

/// `POST /product/{id}/stock`: `{delta}` to receive or issue goods, `{set}` after a count (administrators only).
///
/// # Errors
///
/// `404`, `403` for a count by somebody else, field errors, `422 stock_would_be_negative` or `stock_managed_by_components`, those of
/// [`write_once`]; database failures.
///
/// AI-DLC: unit api-admin-write · story US-api-admin-write-stock-delta
pub async fn single(
    Authenticated(user): Authenticated<AdminUser>,
    Params(id): Params<String>,
    request: Request,
) -> laravel::Result<Response> {
    let (sent, writer) = (sent(&request)?, Writer::of(user, &request)?);
    write_once(&request, Key::Required, &sent, || {
        Box::pin(async {
            let context = writer.on(TABLE, &id).await?;
            only(&sent, &["delta", "set"])?;
            let command = command(&sent)?;
            if !counts(&context.store, &command).await? {
                let name = if matches!(command, StockCommand::Set(_)) {
                    "set"
                } else {
                    "delta"
                };
                return Err(wrong(name, "This number has too many decimal places."));
            }
            if matches!(command, StockCommand::Set(_)) && !is_administrator(&writer.user).await? {
                return Err(ApiFailure::FORBIDDEN.into_error());
            }
            let results = command_stock(&[(id.clone(), command)]).await?;
            match results.into_iter().next() {
                Some(Ok(stock)) => {
                    let sku: Option<String> = db::query!("SELECT sku FROM gp247_shop_product WHERE id = {id}")
                        .scalar()
                        .await?;
                    Ok(json!({ "id": id, "sku": sku, "stock": json_number(&stock) }))
                }
                Some(Err(refusal)) if refusal != StockRefusal::Gone => {
                    let (code, message) = why(refusal);
                    Err(ApiFailure::new(422, code, message).into_error())
                }
                _ => Err(ApiFailure::NOT_FOUND.into_error()),
            }
        })
    })
    .await
}

/// One line of a list: how it names its product, and what to do.
struct Line {
    id: Option<String>,
    sku: Option<String>,
    command: StockCommand,
}

impl Line {
    /// Reads line `sent`.
    fn of(sent: &Value) -> laravel::Result<Self> {
        let sent = sent.as_object().ok_or_else(|| wrong("", "Each line is an object."))?;
        only(sent, &["id", "sku", "delta", "set"])?;
        let (id, sku) = (text(sent, "id", ID_MAX)?, text(sent, "sku", SKU_MAX)?);
        if id.is_some() == sku.is_some() {
            return Err(wrong("id", "Send either id or sku."));
        }
        Ok(Self {
            id,
            sku,
            command: command(sent)?,
        })
    }

    /// The name of the product as it was sent.
    fn named(&self) -> Map<String, Value> {
        let name = if self.id.is_some() { "id" } else { "sku" };
        Map::from_iter([(name.to_owned(), json!(self.id.as_ref().or(self.sku.as_ref())))])
    }
}

/// The lines of `sent`; every mistake of every line is named, and then none is carried out.
fn lines(sent: &Map<String, Value>) -> laravel::Result<Vec<Line>> {
    only(sent, &["items"])?;
    let Some(items) = sent
        .get("items")
        .and_then(Value::as_array)
        .filter(|items| !items.is_empty())
    else {
        return Err(wrong("items", "Send a list of lines."));
    };
    if items.len() > BATCH_MAX {
        return Err(wrong("items", &format!("A list has at most {BATCH_MAX} lines.")));
    }
    let mut invalid = InvalidInput::new();
    let mut lines = Vec::with_capacity(items.len());
    for (place, item) in items.iter().enumerate() {
        match Line::of(item) {
            Ok(line) => lines.push(line),
            Err(error) => {
                let Some(found) = error.downcast_ref::<InvalidInput>() else {
                    return Err(error);
                };
                for (field, messages) in found.errors() {
                    let name = format!("items.{place}.{field}");
                    for message in messages {
                        invalid.add(name.trim_end_matches('.').to_owned(), message.as_str());
                    }
                }
            }
        }
    }
    if lines.len() < items.len() {
        Err(invalid.into())
    } else {
        Ok(lines)
    }
}

/// The products lines name: the store of each by id, and the ids of each SKU.
#[derive(Default)]
struct Products {
    stores: HashMap<String, String>,
    named: HashMap<String, Vec<String>>,
}

impl Products {
    /// Those `lines` name, among those of `only` when it is set.
    async fn of(lines: &[Line], only: Option<&StoreId>) -> laravel::Result<Self> {
        let ids: Vec<String> = lines.iter().filter_map(|line| line.id.clone()).collect();
        let skus: Vec<String> = lines.iter().filter_map(|line| line.sku.clone()).collect();
        let (any, store) = (only.is_none(), only.map(StoreId::as_str).unwrap_or_default());
        let mut products = Self::default();
        if !ids.is_empty() {
            let found: Vec<(String, String)> = db::query!(
                "SELECT id, COALESCE(store_id, '') FROM gp247_shop_product
                 WHERE id IN ({...ids}) AND ({any} OR store_id = {store})"
            )
            .select_as()
            .await?;
            products.stores.extend(found);
        }
        if !skus.is_empty() {
            let found: Vec<(String, String, String)> = db::query!(
                "SELECT sku, id, COALESCE(store_id, '') FROM gp247_shop_product
                 WHERE sku IN ({...skus}) AND ({any} OR store_id = {store})"
            )
            .select_as()
            .await?;
            for (sku, id, store) in found {
                products.named.entry(sku).or_default().push(id.clone());
                products.stores.insert(id, store);
            }
        }
        Ok(products)
    }

    /// The product `line` is about, when what it asks for may be done there; `may_count` for whoever may set the stock outright.
    async fn meant(&self, line: &Line, may_count: bool) -> laravel::Result<Result<String, Refused>> {
        let id = match (&line.id, &line.sku) {
            (Some(id), _) if self.stores.contains_key(id) => id,
            (Some(_), _) => return Ok(Err(NOT_FOUND)),
            (None, sku) => match sku.as_ref().and_then(|sku| self.named.get(sku)).map(Vec::as_slice) {
                Some([id]) => id,
                Some([_, _, ..]) => return Ok(Err(SKU_AMBIGUOUS)),
                _ => return Ok(Err(SKU_NOT_FOUND)),
            },
        };
        if matches!(line.command, StockCommand::Set(_)) && !may_count {
            return Ok(Err(FORBIDDEN));
        }
        let store = self.stores.get(id).and_then(|store| StoreId::parse(store).ok());
        let counted = counts(&store.unwrap_or_else(StoreId::root), &line.command).await?;
        Ok(if counted { Ok(id.clone()) } else { Err(WHOLE_ONLY) })
    }
}

/// `POST /stock/batch`: up to a hundred lines. Each has a result of its own; one that fails stops no other.
///
/// # Errors
///
/// Field errors (nothing is carried out then), those of [`write_once`]; database failures.
///
/// AI-DLC: unit api-admin-write · story US-api-admin-write-stock-batch
pub async fn batch(Authenticated(user): Authenticated<AdminUser>, request: Request) -> laravel::Result<Response> {
    let (sent, writer) = (sent(&request)?, Writer::of(user, &request)?);
    write_once(&request, Key::Required, &sent, || {
        Box::pin(async {
            let lines = lines(&sent)?;
            let counts = lines.iter().any(|line| matches!(line.command, StockCommand::Set(_)));
            let may_count = counts && is_administrator(&writer.user).await?;
            let products = Products::of(&lines, writer.scope.record_filter()).await?;
            // The product of each line, or why there is none.
            let mut meant = Vec::with_capacity(lines.len());
            for line in &lines {
                meant.push(products.meant(line, may_count).await?);
            }
            let commands: Vec<(String, StockCommand)> = meant
                .iter()
                .zip(&lines)
                .filter_map(|(id, line)| Some((id.as_ref().ok()?.clone(), line.command.clone())))
                .collect();
            let mut stocks = command_stock(&commands).await?.into_iter();
            let mut done = 0;
            let results: Vec<Value> = meant
                .into_iter()
                .zip(&lines)
                .map(|(id, line)| {
                    let mut told = line.named();
                    let outcome = match id {
                        Ok(id) => {
                            told.insert("id".into(), json!(id));
                            stocks.next().unwrap_or(Err(StockRefusal::Gone)).map_err(why)
                        }
                        Err(refused) => Err(refused),
                    };
                    told.insert("ok".into(), json!(outcome.is_ok()));
                    match outcome {
                        Ok(stock) => {
                            done += 1;
                            told.insert("stock".into(), json_number(&stock));
                        }
                        Err((code, message)) => {
                            told.insert("code".into(), json!(code));
                            told.insert("msg".into(), json!(message));
                        }
                    }
                    Value::Object(told)
                })
                .collect();
            let failed = results.len() - done;
            Ok(json!({ "results": results, "ok": done, "failed": failed }))
        })
    })
    .await
}
