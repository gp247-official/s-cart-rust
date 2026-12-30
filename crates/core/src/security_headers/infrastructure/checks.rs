//! Doctor checks of the unit (S-Cart PHP `SecurityHeadersCheck`, plus the source map check of the Rust bundle). Neither
//! calls the network; the probe of the real headers is a separate option of `gp247:doctor`.
// @aidlc-unit security-headers
// @aidlc-story US-security-headers-doctor-checks
// @aidlc-story US-security-headers-no-source-maps
// @aidlc-adr ADR-security-headers-doctor-checks-and-probe

use crate::system_cli::domain::health::AlertFix;
use std::path::{Path, PathBuf};

use crate::CoreConfig;
use crate::security_headers::application::probe::{ProbeOutcome, probe};
use crate::security_headers::application::settings::{current, site_is_https};
use crate::security_headers::domain::policy::{HeaderPolicy, SecurityHeader};
use crate::system_cli::domain::health::{DoctorRow, DoctorStatus};
use crate::system_cli::{CheckFuture, HealthCheck, HealthLevel, HealthReport, Precondition};

/// Name of the settings check.
pub const SECURITY_HEADERS_CHECK: &str = "security_headers";
/// Name of the doctor line of the probe.
pub const LIVE_HEADERS_LINE: &str = "security_headers_live";
/// Name of the source map check.
pub const SOURCE_MAPS_CHECK: &str = "source_maps";
/// Folder of the built admin bundle, under `public/`.
const BUILD_DIR: &str = "build";
/// Source maps listed at most.
const MAPS_LISTED: usize = 5;

/// Report of the settings: `policy` is `None` while the emergency switch is set.
///
/// AI-DLC: unit security-headers · story US-security-headers-doctor-checks
pub fn settings_report(policy: Option<&HeaderPolicy>, site_is_https: bool) -> HealthReport {
    let Some(policy) = policy else {
        return HealthReport::new(
            HealthLevel::Warning,
            "GP247_SECURITY_HEADERS=0 is set: the application sends no security header",
        )
        .with_notice("admin.alerts.security_headers_emergency_off", &[]);
    };
    if policy.is_on(SecurityHeader::StrictTransportSecurity) && !site_is_https {
        return HealthReport::new(
            HealthLevel::Critical,
            "HSTS is on but APP_URL is not https://; switch HSTS off or fix APP_URL",
        )
        .with_notice("admin.alerts.security_headers_hsts_without_https", &[]);
    }
    let off = policy.switched_off();
    if off.is_empty() {
        return HealthReport::new(HealthLevel::Ok, "security headers are sent");
    }
    let names: Vec<String> = off.iter().map(|h| h.display_name().to_owned()).collect();
    HealthReport::new(HealthLevel::Info, "some security headers are switched off on purpose")
        .with_notice("admin.alerts.security_headers_off", &[("headers", names.join(", "))])
        .with_items(names)
}

/// Report of the source maps found in the built bundle while debug mode is off.
///
/// AI-DLC: unit security-headers · story US-security-headers-no-source-maps
pub fn source_map_report(bundle_present: bool, debug: bool, maps: &[String]) -> HealthReport {
    if !bundle_present {
        return HealthReport::new(HealthLevel::Ok, "no built bundle in public/build");
    }
    if debug || maps.is_empty() {
        return HealthReport::new(HealthLevel::Ok, "no source map is served");
    }
    HealthReport::new(
        HealthLevel::Warning,
        "the built bundle contains source maps; rebuild without them (vite build.sourcemap = false)",
    )
    .with_items(maps.to_vec())
}

/// Up to `limit` `*.map` files under `dir`, relative to it, sorted; nothing when the folder does not exist.
pub fn source_maps_in(dir: &Path, limit: usize) -> Vec<String> {
    let mut found = Vec::new();
    collect_maps(dir, dir, &mut found);
    found.sort();
    found.truncate(limit);
    found
}

/// Walks `dir` collecting map files relative to `root`.
fn collect_maps(root: &Path, dir: &Path, found: &mut Vec<String>) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path: PathBuf = entry.path();
        // WHY the entry's own type: it does not follow links, so a link loop under the bundle cannot recurse forever.
        let Ok(kind) = entry.file_type() else {
            continue;
        };
        if kind.is_symlink() {
            continue;
        }
        if kind.is_dir() {
            collect_maps(root, &path, found);
        } else if path.extension().is_some_and(|ext| ext.eq_ignore_ascii_case("map")) {
            let relative = path.strip_prefix(root).unwrap_or(&path);
            found.push(relative.to_string_lossy().replace('\\', "/"));
        }
    }
}

/// Doctor line of a probe outcome: differences warn, an unanswered probe passes as "could not check" (not a fault of
/// the site). Never fails, so the exit status does not change.
///
/// AI-DLC: unit security-headers · story US-security-headers-doctor-checks
pub fn live_headers_line(outcome: &ProbeOutcome) -> DoctorRow {
    match outcome {
        ProbeOutcome::Unreachable(reason) => DoctorRow::new(
            LIVE_HEADERS_LINE,
            DoctorStatus::Pass,
            format!("could not check: {reason}"),
        ),
        ProbeOutcome::Checked { url, findings } if findings.is_empty() => DoctorRow::new(
            LIVE_HEADERS_LINE,
            DoctorStatus::Pass,
            format!("{url} sends the headers as configured"),
        ),
        ProbeOutcome::Checked { url, findings } => {
            let mut row = DoctorRow::new(
                LIVE_HEADERS_LINE,
                DoctorStatus::Warn,
                format!("{url} differs from the settings (a web server or CDN may add or replace headers)"),
            );
            row.items = findings.iter().map(ToString::to_string).collect();
            row
        }
    }
}

/// Asks the site address and turns the outcome into the doctor line `security_headers_live`.
///
/// AI-DLC: unit security-headers · story US-security-headers-doctor-checks
pub async fn live_headers_row() -> DoctorRow {
    let url = laravel::config().section::<laravel::config::app::App>().url.clone();
    let outcome = if laravel::config().section::<CoreConfig>().security_headers {
        let policy = current().await;
        probe(&url, Some(&policy)).await
    } else {
        probe(&url, None).await
    };
    live_headers_line(&outcome)
}

/// `security_headers`: emergency switch, HSTS without HTTPS, headers switched off.
pub struct SecurityHeadersCheck;

impl HealthCheck for SecurityHeadersCheck {
    fn name(&self) -> &'static str {
        SECURITY_HEADERS_CHECK
    }

    fn fix(&self) -> Option<AlertFix> {
        Some(AlertFix {
            path: "security_headers",
            label: "admin.alerts.fix_security_headers",
        })
    }

    fn run(&self) -> CheckFuture<'_> {
        Box::pin(async {
            if !laravel::config().section::<CoreConfig>().security_headers {
                return Ok(settings_report(None, site_is_https()));
            }
            let policy = current().await;
            Ok(settings_report(Some(&policy), site_is_https()))
        })
    }
}

/// `source_maps`: maps in `public/build` while debug mode is off.
pub struct SourceMapCheck;

impl HealthCheck for SourceMapCheck {
    fn name(&self) -> &'static str {
        SOURCE_MAPS_CHECK
    }

    fn needs(&self) -> Precondition {
        Precondition::None
    }

    fn run(&self) -> CheckFuture<'_> {
        Box::pin(async {
            let app = &laravel::config().app;
            let build = app.public_path(BUILD_DIR);
            let maps = source_maps_in(&build, MAPS_LISTED);
            Ok(source_map_report(build.is_dir(), app.debug, &maps))
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::security_headers::domain::hsts::HstsSetting;

    #[test]
    fn the_settings_report_follows_the_php_levels() {
        assert_eq!(settings_report(None, true).level, HealthLevel::Warning);
        assert_eq!(
            settings_report(Some(&HeaderPolicy::conservative()), false).level,
            HealthLevel::Ok
        );
        let hsts = HstsSetting::from_stored(true, 300, false, false);
        let unsafe_hsts = HeaderPolicy::new(true, true, true, true, hsts);
        assert_eq!(settings_report(Some(&unsafe_hsts), false).level, HealthLevel::Critical);
        assert_eq!(settings_report(Some(&unsafe_hsts), true).level, HealthLevel::Ok);
        let off = HeaderPolicy::new(false, true, true, false, HstsSetting::default());
        let report = settings_report(Some(&off), true);
        assert_eq!(report.level, HealthLevel::Info);
        assert_eq!(report.items, ["X-Frame-Options", "Permissions-Policy"]);
    }

    #[test]
    fn the_live_line_never_fails() {
        use crate::security_headers::domain::probe::ProbeFinding;
        let down = live_headers_line(&ProbeOutcome::Unreachable("timeout".into()));
        assert_eq!(
            (down.status, down.detail.as_str()),
            (DoctorStatus::Pass, "could not check: timeout")
        );
        let fine = live_headers_line(&ProbeOutcome::Checked {
            url: "https://shop.test".into(),
            findings: vec![],
        });
        assert_eq!(fine.status, DoctorStatus::Pass);
        let off = live_headers_line(&ProbeOutcome::Checked {
            url: "https://shop.test".into(),
            findings: vec![ProbeFinding::Missing(SecurityHeader::ReferrerPolicy)],
        });
        assert_eq!(off.status, DoctorStatus::Warn);
        assert_eq!(off.items, ["Referrer-Policy is missing"]);
    }

    #[test]
    fn source_maps_warn_only_with_debug_off() {
        let maps = vec!["assets/app.js.map".to_owned()];
        assert_eq!(source_map_report(true, false, &maps).level, HealthLevel::Warning);
        assert_eq!(source_map_report(true, true, &maps).level, HealthLevel::Ok);
        assert_eq!(source_map_report(true, false, &[]).detail, "no source map is served");
        assert_eq!(
            source_map_report(false, false, &[]).detail,
            "no built bundle in public/build"
        );
    }

    #[test]
    fn maps_are_found_in_sub_folders_and_capped() {
        let dir = std::env::temp_dir().join(format!("gp247-maps-{}", std::process::id()));
        let assets = dir.join("assets");
        std::fs::create_dir_all(&assets).expect("scratch folder");
        for name in ["b.js.map", "a.css.MAP", "c.js", "d.js.map"] {
            std::fs::write(assets.join(name), "{}").expect("scratch file");
        }
        assert_eq!(source_maps_in(&dir, 2), ["assets/a.css.MAP", "assets/b.js.map"]);
        assert!(source_maps_in(&dir.join("missing"), 5).is_empty());
        std::fs::remove_dir_all(&dir).expect("remove scratch folder");
    }
}
