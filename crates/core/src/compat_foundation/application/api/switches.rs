//! The owner's switches of the REST API: one for all of it, one for each group of routes, and those a crate adds for a part of
//! its own. They are read from the database for every request, not from a cache: a door the owner shut is shut for the next
//! request on every process, and when the settings cannot be read nothing is open.
// @aidlc-unit compat-foundation
// @aidlc-story US-CMP-api-admin-switch
// @aidlc-adr ADR-compat-foundation-api-route-seam

use std::collections::HashMap;

use laravel::config::Config;
use laravel::db::{self, col, values};

use crate::kernel::StoreId;

/// Switch of the whole API.
pub const ALL: &str = "api_enabled";
/// Switch of the administrators' API (`/api/v2/core`).
pub const CORE: &str = "api_v2_core";
/// Switch of the public and customers' API (`/api/v2/front`).
pub const FRONT: &str = "api_v2_front";
/// Setting that lets only known applications call.
pub const CONNECTION_REQUIRED: &str = "api_connection_required";
/// Table of the settings.
const TABLE: &str = "gp247_admin_config";
/// `code` of the rows, as in S-Cart PHP.
const CODE: &str = "api_config";
/// `group` of settings shared by every store.
const GROUP: &str = "global";

/// A switch of the API screen.
///
/// AI-DLC: unit compat-foundation · story US-CMP-api-admin-switch
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ApiSwitch {
    /// Key of the setting.
    pub key: &'static str,
    /// Translation key of its label.
    pub label: &'static str,
    /// Whether it is on while nobody chose.
    pub default: bool,
}

/// The switches of the core. The administrators' API starts off: it is one more place to sign in with a password, and most
/// shops have no use for it.
const CORE_SWITCHES: [ApiSwitch; 4] = [
    ApiSwitch {
        key: ALL,
        label: "admin.api_connection.switch_all",
        default: true,
    },
    ApiSwitch {
        key: CORE,
        label: "admin.api_connection.switch_core",
        default: false,
    },
    ApiSwitch {
        key: FRONT,
        label: "admin.api_connection.switch_front",
        default: true,
    },
    ApiSwitch {
        key: CONNECTION_REQUIRED,
        label: "admin.api_connection.service",
        default: false,
    },
];

/// Every switch of the application, the core's first.
///
/// AI-DLC: unit compat-foundation · story US-CMP-api-admin-switch
#[derive(Debug, Clone)]
pub struct ApiSwitches(Vec<ApiSwitch>);

impl Default for ApiSwitches {
    fn default() -> Self {
        Self(CORE_SWITCHES.to_vec())
    }
}

impl ApiSwitches {
    /// Adds the switch of a crate or plugin; one whose key is taken is left out.
    pub fn add(&mut self, switch: ApiSwitch) -> &mut Self {
        if self.get(switch.key).is_none() {
            self.0.push(switch);
        }
        self
    }

    /// The switch stored under `key`.
    pub fn get(&self, key: &str) -> Option<&ApiSwitch> {
        self.0.iter().find(|switch| switch.key == key)
    }

    /// The switches, in the order of the screen.
    pub fn iter(&self) -> impl Iterator<Item = &ApiSwitch> {
        self.0.iter()
    }

    /// Whether `key` is on in `stored`. An empty value or `0` is off; a key no crate declared is off too.
    pub fn is_on(&self, key: &str, stored: &HashMap<String, String>) -> bool {
        let Some(switch) = self.get(key) else {
            return false;
        };
        stored
            .get(key)
            .map_or(switch.default, |value| !matches!(value.trim(), "" | "0"))
    }
}

/// Switches of the application being configured; call it from a provider's `config` hook.
///
/// AI-DLC: unit compat-foundation · story US-CMP-api-admin-switch
pub fn api_switches(config: &mut Config) -> &mut ApiSwitches {
    if config.get::<ApiSwitches>().is_none() {
        config.set(ApiSwitches::default());
    }
    config
        .get_mut::<ApiSwitches>()
        .expect("the switches were inserted just above")
}

/// A stored switch.
#[derive(Debug, db::FromRow)]
struct SwitchRow {
    key: String,
    value: Option<String>,
}

/// Which switches are on now.
///
/// AI-DLC: unit compat-foundation · story US-CMP-api-admin-switch
#[derive(Debug, Clone)]
pub struct ApiState {
    switches: ApiSwitches,
    stored: HashMap<String, String>,
}

impl ApiState {
    /// Reads the switches from the database.
    ///
    /// # Errors
    ///
    /// The settings cannot be read. The caller must refuse the request.
    pub async fn read() -> laravel::Result<Self> {
        let switches = laravel::config().get::<ApiSwitches>().cloned().unwrap_or_default();
        let keys: Vec<&str> = switches.iter().map(|switch| switch.key).collect();
        let stored = db::table(TABLE)
            .filter(col("store_id").eq(StoreId::GLOBAL))
            .filter(col("key").is_in(keys))
            // WHY: a copy of the database that lags behind would keep a door open that was just shut.
            .use_write_connection()
            .get::<SwitchRow>()
            .await?
            .into_iter()
            .map(|row| (row.key, row.value.unwrap_or_default()))
            .collect();
        Ok(Self { switches, stored })
    }

    /// Whether `key` is on.
    pub fn is_on(&self, key: &str) -> bool {
        self.switches.is_on(key, &self.stored)
    }

    /// Whether the routes behind switch `group` answer: the whole API and the group are on.
    pub fn answers(&self, group: &str) -> bool {
        self.is_on(ALL) && self.is_on(group)
    }

    /// The switches, in the order of the screen.
    pub const fn switches(&self) -> &ApiSwitches {
        &self.switches
    }
}

/// Turns switch `key` on or off; `false` when no crate declared it, and nothing is written.
///
/// # Errors
///
/// Database failures.
///
/// AI-DLC: unit compat-foundation · story US-CMP-api-admin-switch
pub async fn turn(key: &str, on: bool) -> laravel::Result<bool> {
    let known = laravel::config().get::<ApiSwitches>().cloned().unwrap_or_default();
    let Some(switch) = known.get(key) else {
        return Ok(false);
    };
    let (now, store) = (laravel::now(), StoreId::global());
    db::table(TABLE)
        .upsert(
            [values! {
                group: GROUP,
                code: CODE,
                key: switch.key,
                value: if on { "1" } else { "0" },
                security: 0,
                store_id: store.as_str(),
                sort: 0,
                detail: switch.label,
                created_at: now.clone(),
                updated_at: now.clone(),
            }],
            ["key", "store_id"],
            ["value", "updated_at"],
        )
        .await?;
    Ok(true)
}

/// Stores the default of every switch that has no row yet; returns how many were added.
///
/// # Errors
///
/// Database failures.
///
/// AI-DLC: unit compat-foundation · story US-CMP-api-admin-switch
pub async fn insert_missing() -> laravel::Result<u64> {
    let known = laravel::config().get::<ApiSwitches>().cloned().unwrap_or_default();
    let store = StoreId::global();
    let store = store.as_str();
    let mut added = 0;
    for switch in known.iter() {
        let (key, detail) = (switch.key, switch.label);
        let value = if switch.default { "1" } else { "0" };
        added += db::query!(
            r#"INSERT INTO gp247_admin_config ("group", code, key, value, security, store_id, sort, detail, created_at, updated_at)
               VALUES ({GROUP}, {CODE}, {key}, {value}, 0, {store}, 0, {detail}, now(), now())
               ON CONFLICT (key, store_id) DO NOTHING"#
        )
        .update()
        .await?;
    }
    Ok(added)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn stored(pairs: &[(&str, &str)]) -> HashMap<String, String> {
        pairs.iter().map(|(k, v)| ((*k).to_owned(), (*v).to_owned())).collect()
    }

    #[test]
    fn a_site_that_never_chose_opens_the_shop_api_and_keeps_the_admin_api_shut() {
        let switches = ApiSwitches::default();
        let nothing = HashMap::new();
        assert!(switches.is_on(ALL, &nothing) && switches.is_on(FRONT, &nothing));
        assert!(!switches.is_on(CORE, &nothing));
        assert!(!switches.is_on(CONNECTION_REQUIRED, &nothing));
    }

    #[test]
    fn zero_and_an_empty_value_are_off_and_an_unknown_switch_is_never_on() {
        let switches = ApiSwitches::default();
        let values = stored(&[(ALL, " 0 "), (FRONT, ""), (CORE, "1"), ("api_other", "1")]);
        assert!(!switches.is_on(ALL, &values) && !switches.is_on(FRONT, &values));
        assert!(switches.is_on(CORE, &values));
        assert!(!switches.is_on("api_other", &values));
    }

    #[test]
    fn a_crate_adds_a_switch_but_never_replaces_one() {
        let mut config = Config::default();
        let orders = ApiSwitch {
            key: "api_orders",
            label: "shop.api_orders",
            default: false,
        };
        api_switches(&mut config).add(orders).add(ApiSwitch {
            key: CORE,
            label: "x",
            default: true,
        });
        let switches = config.get::<ApiSwitches>().expect("declared");
        assert_eq!(switches.iter().count(), 5);
        assert_eq!(switches.get("api_orders"), Some(&orders));
        assert!(!switches.is_on(CORE, &HashMap::new()));
    }
}
