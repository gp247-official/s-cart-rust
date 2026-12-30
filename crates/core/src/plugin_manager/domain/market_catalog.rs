//! The marketplace catalog as this site reads it. Everything in an answer is untrusted text: each field is checked
//! and bounded here, an item that cannot be identified is dropped, and no address in it is ever called. What a line
//! of the screen offers ([`RowState`]) is decided here too; the real gate stays the install pipeline. Pure.
// @aidlc-unit plugin-manager
// @aidlc-story US-PLG-002
// @aidlc-story US-PLG-online-catalog-all-cores
// @aidlc-adr ADR-plugin-manager-marketplace-online-install

use std::collections::BTreeMap;

use serde::Serialize;
use serde_json::{Map, Value};

use super::manifest::{MAX_KEY_LEN, valid_key};
use super::presence::Presence;
use super::tier::ExtensionGroup;
use super::update_notice::PLATFORM;
use super::version::Version;

/// Longest name kept, in characters.
const MAX_NAME: usize = 120;
/// Longest description kept, in characters.
const MAX_DESCRIPTION: usize = 400;
/// Longest short text (author, category, price…), in characters.
const MAX_SHORT: usize = 60;
/// Longest SKU accepted, in bytes.
const MAX_SKU: usize = 100;
/// Longest product link accepted, in bytes.
const MAX_LINK: usize = 255;
/// Most core lines read of one item.
const MAX_CORE_LINES: usize = 40;
/// Most items read of one page (the marketplace sends at most 30).
const MAX_ITEMS: usize = 100;
/// Most categories counted.
const MAX_CATEGORIES: usize = 500;

/// One extension offered by the marketplace.
///
/// AI-DLC: unit plugin-manager · story US-PLG-002
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct MarketItem {
    /// Extension key.
    pub key: String,
    /// Product name.
    pub name: String,
    /// Product description.
    pub description: String,
    /// Product code the free download is asked by (never shown).
    #[serde(skip)]
    pub sku: String,
    /// Version offered.
    pub version: String,
    /// Core lines that version runs on.
    pub cores: Vec<String>,
    /// Free of charge.
    pub free: bool,
    /// Price as a plain number, `None` when the marketplace sent none.
    pub price: Option<String>,
    /// The marketplace has a version for this site's core.
    pub compatible: bool,
    /// The package says it runs on this platform.
    pub on_platform: bool,
    /// Category (`configCode`).
    pub code: String,
    /// Author account.
    pub author: String,
    /// Product page (`https` only).
    pub link: Option<String>,
    /// Average rating, 0 when none.
    pub rated: f64,
    /// Number of reviews.
    pub reviews: u64,
    /// Download count, `None` when the marketplace hides it.
    pub downloads: Option<u64>,
    /// SHA-256 of the package zip.
    #[serde(skip)]
    pub checksum: Option<String>,
    /// Key that signed the package.
    #[serde(skip)]
    pub signer: Option<String>,
}

/// One page of the catalog.
///
/// AI-DLC: unit plugin-manager · story US-PLG-002
#[derive(Debug, Clone, Default, PartialEq, Serialize)]
pub struct MarketPage {
    /// Items, in the order the marketplace sent them.
    pub items: Vec<MarketItem>,
    /// Page shown.
    pub page: u32,
    /// Last page.
    pub last_page: u32,
    /// Items over every page.
    pub total: u64,
    /// Items per raw category over the whole result, when the marketplace counts them.
    #[serde(skip)]
    pub code_counts: Option<BTreeMap<String, u64>>,
}

/// Text of a scalar, trimmed and cut to `max` characters; control characters become spaces.
fn text(value: Option<&Value>, max: usize) -> String {
    let raw = match value {
        Some(Value::String(text)) => text.clone(),
        Some(Value::Number(number)) => number.to_string(),
        _ => return String::new(),
    };
    let clean: String = raw.chars().map(|c| if c.is_control() { ' ' } else { c }).collect();
    clean.trim().chars().take(max).collect()
}

/// A number sent as a number or as text (`"4.5000"`); `None` for anything else, negative or not finite.
fn number(value: Option<&Value>) -> Option<f64> {
    let found = match value? {
        Value::Number(number) => number.as_f64(),
        Value::String(text) => text.trim().parse().ok(),
        _ => None,
    };
    found.filter(|n: &f64| n.is_finite() && *n >= 0.0)
}

/// A whole number sent as a number or as text.
fn whole(value: Option<&Value>) -> Option<u64> {
    match value? {
        Value::Number(number) => number.as_u64(),
        Value::String(text) => text.trim().parse().ok(),
        _ => None,
    }
}

/// A price in plain decimal notation (`"19.90"`), kept as text: it is shown, never computed with.
fn price(value: Option<&Value>) -> Option<String> {
    let shown = text(value, MAX_SHORT);
    let (units, cents) = shown.split_once('.').unwrap_or((&shown, "0"));
    let digits = |part: &str| !part.is_empty() && part.bytes().all(|b| b.is_ascii_digit());
    (digits(units) && digits(cents)).then(|| {
        let cents: String = format!("{cents}00").chars().take(2).collect();
        if cents == "00" {
            units.to_string()
        } else {
            format!("{units}.{cents}")
        }
    })
}

/// A lower-case hexadecimal text of exactly `len` characters.
fn hexadecimal(value: Option<&Value>, len: usize) -> Option<String> {
    let found = value?.as_str()?.to_ascii_lowercase();
    (found.len() == len && found.bytes().all(|b| b.is_ascii_hexdigit())).then_some(found)
}

/// One item, or `None` when it cannot be identified or installed at all.
fn item(value: &Value) -> Option<MarketItem> {
    let map: &Map<String, Value> = value.as_object()?;
    let key = map
        .get("key")?
        .as_str()
        .filter(|key| valid_key(key) && key.len() <= MAX_KEY_LEN)?
        .to_string();
    let version = Version::parse(map.get("version")?.as_str()?)?.as_str().to_string();
    let sku = map.get("sku").and_then(Value::as_str).unwrap_or_default();
    let name = text(map.get("name"), MAX_NAME);
    let compatible = map.get("compatible").and_then(Value::as_bool).unwrap_or(true);
    let on_platform = map
        .get("platforms")
        .and_then(Value::as_array)
        .is_some_and(|list| list.iter().any(|p| p == PLATFORM));
    Some(MarketItem {
        name: if name.is_empty() { key.clone() } else { name },
        description: text(map.get("description"), MAX_DESCRIPTION),
        sku: if sku.len() <= MAX_SKU {
            sku.to_string()
        } else {
            String::new()
        },
        version,
        cores: core_lines(&text(map.get("gp247_version"), 400)),
        free: whole(map.get("is_free")) == Some(1),
        price: price(map.get("price")),
        // WHY absent means compatible: a marketplace without that field lists only what this core runs.
        compatible,
        on_platform,
        code: text(map.get("code"), MAX_SHORT),
        author: text(map.get("username"), MAX_SHORT),
        link: map
            .get("link")
            .and_then(Value::as_str)
            .filter(|link| link.starts_with("https://") && link.len() <= MAX_LINK)
            .map(str::to_string),
        rated: number(map.get("rated")).unwrap_or(0.0).min(10.0),
        reviews: whole(map.get("times")).unwrap_or(0),
        downloads: whole(map.get("download")),
        checksum: hexadecimal(map.get("checksum_sha256"), 64),
        signer: hexadecimal(map.get("signer_key_id"), 16),
        key,
    })
}

/// Core lines of a comma-separated list.
fn core_lines(list: &str) -> Vec<String> {
    list.split(',')
        .map(str::trim)
        .filter(|line| !line.is_empty())
        .take(MAX_CORE_LINES)
        .map(str::to_string)
        .collect()
}

/// Reads one page of `plugins` / `templates`; `None` when the answer is not a page at all.
///
/// AI-DLC: unit plugin-manager · story US-PLG-002
pub fn parse_page(answer: &Value) -> Option<MarketPage> {
    let data = answer.get("data")?.as_array()?;
    let bounded = |name: &str| {
        whole(answer.get(name))
            .and_then(|n| u32::try_from(n).ok())
            .unwrap_or(1)
            .max(1)
    };
    let last_page = bounded("last_page");
    let code_counts = answer
        .pointer("/meta/code_counts")
        .and_then(Value::as_object)
        .map(|counts| {
            counts
                .iter()
                .take(MAX_CATEGORIES)
                .filter_map(|(code, count)| Some((code.clone(), whole(Some(count))?)))
                .collect()
        });
    Some(MarketPage {
        items: data.iter().take(MAX_ITEMS).filter_map(item).collect(),
        page: bounded("current_page").min(last_page),
        last_page,
        total: whole(answer.get("total")).unwrap_or(0),
        code_counts,
    })
}

/// The lowest core line of `cores` above `current`, as `MAJOR.MINOR`; `None` when a newer core would not help.
///
/// AI-DLC: unit plugin-manager · story US-PLG-online-catalog-all-cores
pub fn needed_core(cores: &[String], current: &Version) -> Option<String> {
    let [major, minor, _] = current.parts();
    cores
        .iter()
        .filter_map(|line| core_line(line))
        .filter(|line| *line > (major, minor))
        .min()
        .map(|(major, minor)| format!("{major}.{minor}"))
}

/// First core of a line (`1`, `1.x`, `1.*` start at `1.0`).
fn core_line(line: &str) -> Option<(u32, u32)> {
    let mut parts = line.split('.');
    let major = parts.next()?.parse().ok()?;
    let minor = match parts.next() {
        None | Some("x" | "*") => 0,
        Some(minor) => minor.parse().ok()?,
    };
    Some((major, minor))
}

/// What this site already has of an item.
///
/// AI-DLC: unit plugin-manager · story US-PLG-002
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct LocalState {
    /// Compiled into this binary.
    pub bundled: bool,
    /// Presence of the installed package.
    pub presence: Option<Presence>,
    /// Version running.
    pub active: Option<Version>,
    /// Version waiting for approval.
    pub pending: Option<Version>,
    /// The marketplace accepted a stored license.
    pub licensed: bool,
}

/// What a line of the catalog offers.
///
/// AI-DLC: unit plugin-manager · story US-PLG-online-catalog-all-cores
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(tag = "state", rename_all = "snake_case")]
pub enum RowState {
    /// Comes with S-Cart: nothing to install.
    BuiltIn,
    /// Registered here, but its files are missing.
    Orphan {
        /// Version its data was registered with.
        data_version: Option<String>,
    },
    /// On disk without a registration: handled on the extension screen.
    OnDisk,
    /// This version was downloaded and waits for approval.
    Pending {
        /// Version waiting.
        waiting: String,
    },
    /// Runs here; the marketplace has a newer version.
    Update {
        /// Version running.
        current: String,
        /// A license must be entered first.
        license_needed: bool,
    },
    /// Runs here, nothing newer to install.
    Installed {
        /// Version running.
        current: String,
    },
    /// Needs a newer core.
    NeedsCore {
        /// Lowest core line that runs it.
        needed: String,
    },
    /// Not made for this core, and a newer core would not help.
    CoreNotSupported,
    /// Can be installed.
    Install {
        /// A license must be entered first.
        license_needed: bool,
    },
}

/// What the catalog offers for `item` on a site in state `local` running `core`. What is installed here keeps its
/// own label whatever the marketplace says of the core.
///
/// AI-DLC: unit plugin-manager · story US-PLG-online-catalog-all-cores
pub fn row_state(item: &MarketItem, local: &LocalState, core: &Version) -> RowState {
    if local.bundled {
        return RowState::BuiltIn;
    }
    match local.presence {
        Some(Presence::Orphan) => {
            return RowState::Orphan {
                data_version: local.active.as_ref().map(|version| version.as_str().to_string()),
            };
        }
        Some(Presence::LocalOnly) => return RowState::OnDisk,
        _ => {}
    }
    let offered = Version::parse(&item.version);
    if let Some(pending) = &local.pending
        && offered.as_ref().is_none_or(|offered| offered <= pending)
    {
        return RowState::Pending {
            waiting: pending.as_str().to_string(),
        };
    }
    let installable = item.compatible && item.on_platform;
    let license_needed = !item.free && !local.licensed;
    if let Some(active) = &local.active {
        let current = active.as_str().to_string();
        let newer = offered.is_some_and(|offered| offered > *active);
        return if newer && installable {
            RowState::Update {
                current,
                license_needed,
            }
        } else {
            RowState::Installed { current }
        };
    }
    if installable {
        return RowState::Install { license_needed };
    }
    match needed_core(&item.cores, core) {
        Some(needed) if !item.compatible => RowState::NeedsCore { needed },
        _ => RowState::CoreNotSupported,
    }
}

/// Group slug of the listing endpoint (`plugins` / `templates`).
///
/// AI-DLC: unit plugin-manager · story US-PLG-002
pub const fn listing_path(group: ExtensionGroup) -> &'static str {
    match group {
        ExtensionGroup::Plugins => "/plugins",
        ExtensionGroup::Templates => "/templates",
    }
}

#[cfg(test)]
#[path = "market_catalog_tests.rs"]
mod tests;
