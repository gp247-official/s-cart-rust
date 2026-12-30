//! The saved security header settings: eight GLOBAL keys named as in S-Cart PHP, read through the configuration memo
//! (no query per request once loaded) and saved all at once.
// @aidlc-unit security-headers
// @aidlc-story US-security-headers-settings
// @aidlc-story US-security-headers-hsts-opt-in
// @aidlc-story US-security-headers-install-lifecycle
// @aidlc-adr ADR-security-headers-settings-hsts-kill-switch

use std::collections::HashMap;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

use laravel::db::{self, values};

use super::grants::SecurityHeaderGrants;
use crate::compat_foundation::infrastructure::runtime_config::CoreConfigRepository;
use crate::kernel::StoreId;
use crate::security_headers::domain::hsts::{HstsSetting, InvalidSecuritySetting};
use crate::security_headers::domain::policy::HeaderPolicy;
use crate::system_cli::application::precondition::DATABASE_TIMEOUT;

/// `code` of the eight settings rows (S-Cart PHP `SecurityHeaderSettings::CODE`).
pub const CODE: &str = "security_headers";
/// `group` of GLOBAL settings rows.
const GROUP: &str = "global";
/// Settings table.
const TABLE: &str = "gp247_admin_config";
/// Shortest time between two warnings about unreadable settings.
const WARNING_INTERVAL_SECS: u64 = 60;

/// Key of the `X-Frame-Options` switch.
pub const FRAME: &str = "security_header_frame";
/// Key of the `X-Content-Type-Options` switch.
pub const NOSNIFF: &str = "security_header_nosniff";
/// Key of the `Referrer-Policy` switch.
pub const REFERRER: &str = "security_header_referrer";
/// Key of the `Permissions-Policy` switch.
pub const PERMISSIONS: &str = "security_header_permissions";
/// Key of the HSTS switch.
pub const HSTS_ENABLED: &str = "security_hsts_enabled";
/// Key of the HSTS `max-age`, in seconds.
pub const HSTS_MAX_AGE: &str = "security_hsts_max_age";
/// Key of the HSTS `includeSubDomains` switch.
pub const HSTS_SUBDOMAINS: &str = "security_hsts_subdomains";
/// Key of the HSTS `preload` switch.
pub const HSTS_PRELOAD: &str = "security_hsts_preload";

/// The eight keys with the value a new site starts with, in screen order.
pub const DEFAULTS: [(&str, &str); 8] = [
    (FRAME, "1"),
    (NOSNIFF, "1"),
    (REFERRER, "1"),
    (PERMISSIONS, "1"),
    (HSTS_ENABLED, "0"),
    (HSTS_MAX_AGE, "300"),
    (HSTS_SUBDOMAINS, "0"),
    (HSTS_PRELOAD, "0"),
];

/// What an administrator submits on the settings screen.
///
/// AI-DLC: unit security-headers · story US-security-headers-settings
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SettingsInput {
    /// `X-Frame-Options` on.
    pub frame: bool,
    /// `X-Content-Type-Options` on.
    pub nosniff: bool,
    /// `Referrer-Policy` on.
    pub referrer: bool,
    /// `Permissions-Policy` on.
    pub permissions: bool,
    /// HSTS on.
    pub hsts_enabled: bool,
    /// HSTS `max-age` in seconds.
    pub hsts_max_age: u64,
    /// HSTS `includeSubDomains`.
    pub hsts_subdomains: bool,
    /// HSTS `preload`.
    pub hsts_preload: bool,
}

/// Whether the site address (`APP_URL`) uses HTTPS, the condition for switching HSTS on.
///
/// AI-DLC: unit security-headers · story US-security-headers-hsts-opt-in
pub fn site_is_https() -> bool {
    is_https(&laravel::config().section::<laravel::config::app::App>().url)
}

/// Whether `url` starts with `https://` (any case).
pub fn is_https(url: &str) -> bool {
    url.trim()
        .get(..8)
        .is_some_and(|scheme| scheme.eq_ignore_ascii_case("https://"))
}

/// The policy stored in `values`, never refused: a missing or unreadable header switch counts as on (conservative),
/// a missing or unreadable HSTS value as off.
///
/// AI-DLC: unit security-headers · story US-security-headers-defaults
pub fn policy_from(values: &HashMap<String, String>) -> HeaderPolicy {
    let header_on = |key: &str| values.get(key).is_none_or(|v| v.trim() != "0");
    let hsts_on = |key: &str| values.get(key).is_some_and(|v| v.trim() == "1");
    let max_age = values
        .get(HSTS_MAX_AGE)
        .and_then(|v| v.trim().parse::<u64>().ok())
        .unwrap_or(0);
    let hsts = HstsSetting::from_stored(
        hsts_on(HSTS_ENABLED),
        max_age,
        hsts_on(HSTS_SUBDOMAINS),
        hsts_on(HSTS_PRELOAD),
    );
    HeaderPolicy::new(
        header_on(FRAME),
        header_on(NOSNIFF),
        header_on(REFERRER),
        header_on(PERMISSIONS),
        hsts,
    )
}

/// The policy in force: the saved settings plus the browser features extensions opened. When the settings cannot be
/// read, the conservative policy (never no header at all).
///
/// AI-DLC: unit security-headers · story US-security-headers-defaults
pub async fn current() -> HeaderPolicy {
    let grants = match laravel::resolve::<SecurityHeaderGrants>().await {
        Ok(grants) => grants.features(),
        Err(error) => {
            warn_rarely(&format!(
                "browser feature grants unavailable ({error}); keeping every feature off"
            ));
            Vec::new()
        }
    };
    match laravel::task::timeout(DATABASE_TIMEOUT, stored_policy()).await {
        Ok(Ok(policy)) => policy.granting(grants),
        Ok(Err(error)) => {
            warn_rarely(&format!(
                "security header settings unreadable ({error}); sending the conservative headers"
            ));
            HeaderPolicy::conservative().granting(grants)
        }
        Err(_) => {
            warn_rarely("security header settings did not load in time; sending the conservative headers");
            HeaderPolicy::conservative().granting(grants)
        }
    }
}

/// The saved policy, from the configuration memo.
async fn stored_policy() -> Result<HeaderPolicy, String> {
    let repository = laravel::resolve::<CoreConfigRepository>()
        .await
        .map_err(|error| error.to_string())?;
    repository
        .values(&StoreId::global())
        .await
        .map(|values| policy_from(&values))
        .map_err(|error| error.to_string())
}

/// Logs `message` as a warning at most once per [`WARNING_INTERVAL_SECS`] in this process, else at debug level: the
/// policy is read for every response, and an outage must not flood the log.
fn warn_rarely(message: &str) {
    // WHY a process-wide timestamp: the warning throttle is the only state, and it carries no data between requests.
    static LAST_WARNING: AtomicU64 = AtomicU64::new(0);
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |elapsed| elapsed.as_secs());
    let last = LAST_WARNING.load(Ordering::Relaxed);
    if now.saturating_sub(last) >= WARNING_INTERVAL_SECS
        && LAST_WARNING
            .compare_exchange(last, now, Ordering::Relaxed, Ordering::Relaxed)
            .is_ok()
    {
        tracing::warn!("{message}");
    } else {
        tracing::debug!("{message}");
    }
}

/// Saves the eight settings at once, after checking the HSTS rules against the site address.
///
/// # Errors
///
/// The outer error is a database or cache failure; the inner one is the HSTS rule the input breaks (nothing written).
///
/// AI-DLC: unit security-headers · story US-security-headers-settings
pub async fn save(input: &SettingsInput) -> laravel::Result<Result<HeaderPolicy, InvalidSecuritySetting>> {
    let hsts = match HstsSetting::new(
        input.hsts_enabled,
        input.hsts_max_age,
        input.hsts_subdomains,
        input.hsts_preload,
        site_is_https(),
    ) {
        Ok(hsts) => hsts,
        Err(invalid) => return Ok(Err(invalid)),
    };
    let flag = |on: bool| if on { "1" } else { "0" }.to_owned();
    let rows = [
        (FRAME, flag(input.frame)),
        (NOSNIFF, flag(input.nosniff)),
        (REFERRER, flag(input.referrer)),
        (PERMISSIONS, flag(input.permissions)),
        (HSTS_ENABLED, flag(hsts.enabled())),
        (HSTS_MAX_AGE, hsts.max_age().seconds().to_string()),
        (HSTS_SUBDOMAINS, flag(hsts.subdomains())),
        (HSTS_PRELOAD, flag(hsts.preload())),
    ];
    write(&rows).await?;
    laravel::resolve::<CoreConfigRepository>()
        .await?
        .invalidate(&StoreId::global())
        .await?;
    Ok(Ok(HeaderPolicy::new(
        input.frame,
        input.nosniff,
        input.referrer,
        input.permissions,
        hsts,
    )))
}

/// Upserts the rows in one transaction; an existing row keeps its code, group, detail and sort.
async fn write(rows: &[(&str, String)]) -> laravel::Result<()> {
    let now = laravel::now();
    let store = StoreId::global();
    db::transaction(async |_tx| {
        for (position, (key, value)) in rows.iter().enumerate() {
            let detail = format!("admin.security_headers.{key}");
            db::table(TABLE)
                .upsert(
                    [values! {
                        group: GROUP,
                        code: CODE,
                        key: *key,
                        value: value.as_str(),
                        security: 0,
                        store_id: store.as_str(),
                        sort: i32::try_from(position).unwrap_or(i32::MAX),
                        detail: detail.as_str(),
                        created_at: now.clone(),
                        updated_at: now.clone(),
                    }],
                    ["key", "store_id"],
                    ["value", "updated_at"],
                )
                .await?;
        }
        Ok(())
    })
    .await
}

/// Inserts the eight settings that are missing, never changing a saved one; returns how many rows were added. Runs at
/// install and at every update.
///
/// # Errors
///
/// Database failures.
///
/// AI-DLC: unit security-headers · story US-security-headers-install-lifecycle
pub async fn insert_missing_defaults() -> laravel::Result<u64> {
    let store = StoreId::global();
    let store = store.as_str();
    let mut added = 0;
    for (position, &(key, value)) in DEFAULTS.iter().enumerate() {
        let sort = i32::try_from(position).unwrap_or(i32::MAX);
        let detail = format!("admin.security_headers.{key}");
        added += db::query!(
            r#"INSERT INTO gp247_admin_config ("group", code, key, value, security, store_id, sort, detail, created_at, updated_at)
               VALUES ({GROUP}, {CODE}, {key}, {value}, 0, {store}, {sort}, {detail}, now(), now())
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
    use crate::security_headers::domain::hsts::MaxAgeStep;
    use crate::security_headers::domain::policy::SecurityHeader;

    fn values(pairs: &[(&str, &str)]) -> HashMap<String, String> {
        pairs.iter().map(|(k, v)| ((*k).to_owned(), (*v).to_owned())).collect()
    }

    #[test]
    fn nothing_stored_reads_as_the_conservative_policy() {
        assert_eq!(policy_from(&HashMap::new()), HeaderPolicy::conservative());
        assert_eq!(policy_from(&values(&DEFAULTS)), HeaderPolicy::conservative());
    }

    #[test]
    fn only_a_zero_switches_a_header_off() {
        let policy = policy_from(&values(&[
            (FRAME, "0"),
            (NOSNIFF, "garbage"),
            (REFERRER, " 0 "),
            (PERMISSIONS, ""),
        ]));
        assert_eq!(
            policy.switched_off(),
            [SecurityHeader::FrameOptions, SecurityHeader::ReferrerPolicy]
        );
    }

    #[test]
    fn hsts_needs_an_explicit_one_and_a_known_step() {
        let on = policy_from(&values(&[
            (HSTS_ENABLED, "1"),
            (HSTS_MAX_AGE, "604800"),
            (HSTS_SUBDOMAINS, "1"),
        ]));
        assert!(on.hsts().enabled() && on.hsts().subdomains());
        assert_eq!(on.hsts().max_age(), MaxAgeStep::OneWeek);
        let odd = policy_from(&values(&[(HSTS_ENABLED, "yes"), (HSTS_MAX_AGE, "604800")]));
        assert!(!odd.hsts().enabled());
        let bad_step = policy_from(&values(&[(HSTS_ENABLED, "1"), (HSTS_MAX_AGE, "-5")]));
        assert!(!bad_step.hsts().enabled());
    }

    #[test]
    fn https_is_recognised_whatever_the_case() {
        assert!(is_https("https://shop.example"));
        assert!(is_https(" HTTPS://shop.example"));
        assert!(!is_https("http://shop.example"));
        assert!(!is_https("https:"));
    }

    #[test]
    fn the_defaults_cover_the_eight_php_keys() {
        let keys: Vec<&str> = DEFAULTS.iter().map(|(k, _)| *k).collect();
        assert_eq!(
            keys,
            [
                "security_header_frame",
                "security_header_nosniff",
                "security_header_referrer",
                "security_header_permissions",
                "security_hsts_enabled",
                "security_hsts_max_age",
                "security_hsts_subdomains",
                "security_hsts_preload",
            ]
        );
    }
}
