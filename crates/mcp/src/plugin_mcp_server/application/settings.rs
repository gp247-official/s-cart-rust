//! Settings of the MCP server, named and filled as in S-Cart PHP. They are read from the database for every request: a door the owner
//! shut is shut for the next request on every process.
// @aidlc-unit plugin-mcp-server
// @aidlc-story US-plugin-mcp-server-endpoint
// @aidlc-story US-plugin-mcp-server-package-install

use std::collections::HashMap;

use gp247_core::admin_shell::domain::config_form::{ConfigField, ConfigFormSpec, ConfigSection, FieldKind};
use gp247_core::kernel::StoreId;
use laravel::db::{self, col};

use super::catalog::{Level, TOOLS, Tool};

/// Key of the settings form.
pub const FORM: &str = "mcp";
/// `code` of the rows.
const CODE: &str = "mcp_config";
/// What every key starts with.
const PREFIX: &str = "mcp_";

/// A number of the settings: key, default, least and most.
struct Number(&'static str, i64, i64, i64);

const THROTTLE: Number = Number("throttle_per_minute", 60, 1, 10_000);
const DEFAULT_DAYS: Number = Number("token_default_days", 30, 1, 3650);
const MAX_DAYS: Number = Number("token_max_days", 365, 1, 3650);
const LOW_STOCK: Number = Number("low_stock_threshold", 5, 0, 1_000_000);
const MAX_RANGE: Number = Number("max_range_days", 366, 1, 3660);
const MAX_REQUEST: Number = Number("max_request_kb", 64, 1, 2048);

/// The settings in force.
///
/// AI-DLC: unit plugin-mcp-server · story US-plugin-mcp-server-endpoint
#[derive(Debug, Clone, Default)]
pub struct McpSettings(HashMap<String, String>);

impl McpSettings {
    /// Reads the settings.
    ///
    /// # Errors
    ///
    /// Database failures. The caller must refuse the request.
    pub async fn read() -> laravel::Result<Self> {
        let rows = db::table("gp247_admin_config")
            .select(["key", "value"])
            .filter(col("code").eq(CODE))
            .filter(col("store_id").eq(StoreId::GLOBAL))
            // WHY: a copy of the database that lags behind would keep a door open that was just shut.
            .use_write_connection()
            .get::<(String, Option<String>)>()
            .await?;
        Ok(Self(
            rows.into_iter()
                .filter_map(|(key, value)| Some((key.strip_prefix(PREFIX)?.to_owned(), value.unwrap_or_default())))
                .collect(),
        ))
    }

    /// Whether `name` is on; `default` while nobody chose.
    fn on(&self, name: &str, default: bool) -> bool {
        self.0.get(name).map_or(default, |value| {
            matches!(value.trim().to_ascii_lowercase().as_str(), "1" | "true" | "on" | "yes")
        })
    }

    /// The number `of`, brought back into reason.
    fn number(&self, of: &Number) -> i64 {
        let Number(name, default, least, most) = *of;
        self.0
            .get(name)
            .and_then(|value| value.trim().parse().ok())
            .unwrap_or(default)
            .clamp(least, most)
    }

    /// Whether agents may connect at all; not until the owner says so.
    pub fn open(&self) -> bool {
        self.on("endpoint_enabled", false)
    }

    /// Whether agents get the contact details of customers as they are.
    pub fn reveals_contacts(&self) -> bool {
        self.on("allow_pii", false)
    }

    /// Whether `tool` is on at this site.
    pub fn has(&self, tool: &Tool) -> bool {
        self.on(&format!("tool_{}", tool.name), tool.level == Level::Read)
    }

    /// Whether some tool that changes the shop is on.
    pub fn may_write(&self) -> bool {
        TOOLS.iter().any(|tool| tool.level == Level::Write && self.has(tool))
    }

    /// Requests a minute of one token.
    pub fn per_minute(&self) -> u32 {
        u32::try_from(self.number(&THROTTLE)).unwrap_or(u32::MAX)
    }

    /// Days a token lives when nobody says otherwise.
    pub fn default_days(&self) -> i64 {
        self.number(&DEFAULT_DAYS).min(self.most_days())
    }

    /// Most days a token may live.
    pub fn most_days(&self) -> i64 {
        self.number(&MAX_DAYS)
    }

    /// Stock at or below which a product runs low.
    pub fn low_stock(&self) -> i64 {
        self.number(&LOW_STOCK)
    }

    /// Most days one sales summary covers.
    pub fn most_range_days(&self) -> i64 {
        self.number(&MAX_RANGE)
    }

    /// Most bytes of a request.
    pub fn most_bytes(&self) -> usize {
        usize::try_from(self.number(&MAX_REQUEST)).unwrap_or(64) * 1024
    }

    /// Origins besides the site's own that a browser may call from, in lower case.
    pub fn origins(&self) -> Vec<String> {
        self.0
            .get("allowed_origins")
            .map(String::as_str)
            .unwrap_or_default()
            .split(|c: char| c == ',' || c.is_whitespace())
            .map(|origin| origin.trim_end_matches('/').to_ascii_lowercase())
            .filter(|origin| !origin.is_empty())
            .collect()
    }
}

/// The settings form.
///
/// AI-DLC: unit plugin-mcp-server · story US-plugin-mcp-server-package-install
pub fn form() -> ConfigFormSpec {
    let key = |name: &str| format!("{PREFIX}{name}");
    let label = |name: &str| format!("admin.mcp.setting_{name}");
    let switch = |name: &str, on: bool| {
        ConfigField::bool(key(name), label(name))
            .default_value(if on { "1" } else { "0" })
            .global()
    };
    let number = |of: &Number| {
        let Number(name, default, min, max) = *of;
        ConfigField::new(key(name), label(name), FieldKind::Number { min, max })
            .default_value(default.to_string())
            .global()
    };
    let tools = |level: Level, id: &str| {
        let section =
            ConfigSection::new(id, format!("admin.mcp.section_{id}")).hint(format!("admin.mcp.section_{id}_hint"));
        TOOLS
            .iter()
            .filter(|tool| tool.level == level)
            .fold(section, |section, tool| {
                section.field(switch(&format!("tool_{}", tool.name), level == Level::Read))
            })
    };
    let mut form = ConfigFormSpec::new(FORM, "admin.mcp.settings_heading", CODE)
        .group("gp247_mcp")
        .section(
            ConfigSection::new("endpoint", "admin.mcp.section_endpoint")
                .hint("admin.mcp.section_endpoint_hint")
                .field(switch("endpoint_enabled", false))
                .field(
                    ConfigField::text(key("allowed_origins"), label("allowed_origins"))
                        .hint("admin.mcp.allowed_origins_hint")
                        .global(),
                ),
        )
        .section(tools(Level::Read, "read_tools"));
    if TOOLS.iter().any(|tool| tool.level == Level::Write) {
        form = form.section(tools(Level::Write, "write_tools"));
    }
    form.section(
        ConfigSection::new("privacy", "admin.mcp.section_privacy")
            .hint("admin.mcp.section_privacy_hint")
            .field(switch("allow_pii", false)),
    )
    .section(
        [THROTTLE, DEFAULT_DAYS, MAX_DAYS, LOW_STOCK, MAX_RANGE, MAX_REQUEST]
            .iter()
            .fold(
                ConfigSection::new("limits", "admin.mcp.section_limits"),
                |section, of| section.field(number(of)),
            ),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn settings(pairs: &[(&str, &str)]) -> McpSettings {
        McpSettings(
            pairs
                .iter()
                .map(|(name, value)| ((*name).to_owned(), (*value).to_owned()))
                .collect(),
        )
    }

    #[test]
    fn a_new_site_is_shut_and_hides_contacts() {
        let new = McpSettings::default();
        assert!(!new.open() && !new.reveals_contacts() && !new.may_write());
        assert!(TOOLS.iter().all(|tool| new.has(tool) == (tool.level == Level::Read)));
        assert_eq!((new.per_minute(), new.default_days(), new.most_days()), (60, 30, 365));
        assert_eq!((new.low_stock(), new.most_bytes()), (5, 65_536));
    }

    #[test]
    fn numbers_out_of_reason_are_brought_back_into_it() {
        let odd = settings(&[
            ("throttle_per_minute", "0"),
            ("token_max_days", "9"),
            ("max_request_kb", "x"),
            ("max_range_days", "99999"),
        ]);
        assert_eq!(
            (
                odd.per_minute(),
                odd.default_days(),
                odd.most_bytes(),
                odd.most_range_days()
            ),
            (1, 9, 65_536, 3660)
        );
    }

    #[test]
    fn origins_are_read_from_a_list() {
        let listed = settings(&[(
            "allowed_origins",
            "https://App.example.com/, https://b.example\nhttp://c.example:8080",
        )]);
        assert_eq!(
            listed.origins(),
            ["https://app.example.com", "https://b.example", "http://c.example:8080"]
        );
        assert!(McpSettings::default().origins().is_empty());
    }

    #[test]
    fn the_form_has_no_mistake() {
        assert_eq!(form().problems(), Vec::<String>::new());
    }
}
