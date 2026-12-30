//! Feature-Test: only packages signed by a key the store trusts, unchanged since signing and holding nothing
//! but data, are installed; every refusal leaves nothing behind and is written to the extension log.
// @aidlc-unit plugin-manager
// @aidlc-story US-plugin-manager-package-integrity
// @aidlc-story US-plugin-manager-extension-tiers
// @aidlc-story US-PLG-001
// @aidlc-adr ADR-plugin-manager-package-signature-checksum
// @aidlc-adr ADR-plugin-manager-zip-intake-hardening
// @aidlc-adr ADR-plugin-manager-extension-state-storage
// @aidlc-adr ADR-plugin-manager-declarative-plugin-surfaces

mod support;

use std::fs;
use std::path::Path;

use gp247_core::kernel::store_id::StoreId;
use gp247_core::plugin_manager::application::lifecycle::{PackageSource, StagedStatus};
use gp247_core::plugin_manager::application::records::{Actor, LOG_TABLE, LogEntry, write_log};
use gp247_core::plugin_manager::application::signing::{read_secret_key_file, sign_directory, write_key_pair};
use gp247_core::plugin_manager::domain::errors::ProblemCode;
use gp247_core::plugin_manager::domain::tier::ExtensionGroup;
use gp247_core::testing::extensions::scratch_dir;
use gp247_core::testing::lost_connection::lose_connection_on_insert;
use gp247_core::testing::{ConcurrentDatabase, assert_test_database};
use laravel::db::{self, col, values};
use laravel::testing::prelude::*;
use support::extension_packages::{Package, raw_zip, refusal_codes, rejected_codes, service, zip_dir};

/// Nothing of plugin `key` was kept in the plugin storage.
async fn nothing_kept(key: &str) {
    let storage = service().await.config().plugin_dir();
    assert!(!storage.join(key).exists(), "{key} left files in the plugin storage");
}

/// Stages directory `package` as the command line would.
async fn stage_dir(
    package: &Path,
) -> gp247_core::plugin_manager::application::lifecycle::LifecycleResult<
    gp247_core::plugin_manager::application::lifecycle::Staged,
> {
    service()
        .await
        .stage(PackageSource::Directory(package.to_path_buf()), &Actor::cli())
        .await
}

/// A package signed by a trusted key installs but waits for its permissions to be approved; it runs only after.
#[laravel::test(app = support::extension_packages::create)]
async fn a_package_signed_by_a_trusted_key_installs_and_waits_for_permission_approval(_app: Application) {
    assert_test_database().await;
    let staged = Package::plugin("Banner", "1.0").stage().await.expect("stage");
    assert_eq!(staged.status, StagedStatus::PendingApproval);
    assert_eq!(staged.permissions, ["admin.config", "admin.menu", "storefront.blocks"]);
    let lifecycle = service().await;
    let root = StoreId::root();
    assert!(
        lifecycle.active().current().await.plugin("Banner", &root).is_none(),
        "runs before approval"
    );

    lifecycle
        .approve(
            ExtensionGroup::Plugins,
            "Banner",
            &staged.permissions_hash,
            &Actor::cli(),
        )
        .await
        .expect("approve");
    let snapshot = lifecycle.active().current().await;
    assert_eq!(
        snapshot
            .plugin("Banner", &root)
            .map(|e| e.version.as_str().to_string())
            .as_deref(),
        Some("1.0")
    );
}

/// Approving with the hash of permissions other than those pending is refused: the administrator must see
/// what they approve.
#[laravel::test(app = support::extension_packages::create)]
async fn approving_permissions_other_than_those_shown_is_refused(_app: Application) {
    assert_test_database().await;
    Package::plugin("Banner", "1.0").stage().await.expect("stage");
    let result = service()
        .await
        .approve(ExtensionGroup::Plugins, "Banner", "not-the-shown-hash", &Actor::cli())
        .await;
    assert_eq!(refusal_codes(&result), [ProblemCode::ApprovalStale]);
}

/// An unsigned package is refused, keeps nothing and the refusal is logged.
#[laravel::test(app = support::extension_packages::create)]
async fn an_unsigned_package_is_refused_and_the_refusal_is_logged(_app: Application) {
    assert_test_database().await;
    let package = Package::plugin("Banner", "1.0").build();
    let result = stage_dir(&package).await;
    assert_eq!(refusal_codes(&result), [ProblemCode::SignatureUntrusted]);
    nothing_kept("Banner").await;
    // WHY: the package is refused before its manifest is trusted, so the log row names no extension.
    assert_eq!(rejected_codes().await, ["signature_untrusted"]);
}

/// A package signed by a key the store does not know, or by a key it revoked, is refused.
#[laravel::test(app = support::extension_packages::create)]
async fn a_package_signed_by_an_unknown_or_revoked_key_is_refused(_app: Application) {
    assert_test_database().await;
    let package = Package::plugin("Banner", "1.0").build();
    let keys = write_key_pair(&scratch_dir("gp247-test-keys"), "stranger").expect("key pair");
    let secret = read_secret_key_file(&keys.secret).expect("secret key");
    sign_directory(&package, &secret).expect("sign");
    assert_eq!(
        refusal_codes(&stage_dir(&package).await),
        [ProblemCode::SignatureUntrusted]
    );

    let lifecycle = service().await;
    let id = lifecycle
        .add_key(&keys.public_key, "Stranger", &Actor::cli())
        .await
        .expect("trust key");
    lifecycle.revoke_key(&id, &Actor::cli()).await.expect("revoke key");
    let result = stage_dir(&package).await;
    assert_eq!(refusal_codes(&result), [ProblemCode::SignatureUntrusted]);
    nothing_kept("Banner").await;
}

/// A package changed by one byte after signing is refused.
#[laravel::test(app = support::extension_packages::create)]
async fn a_package_changed_after_signing_is_refused(_app: Application) {
    assert_test_database().await;
    let package = Package::plugin("Banner", "1.0").signed().await;
    let partial = package.join("views/blocks/banner_banner.html");
    let mut bytes = fs::read(&partial).expect("read partial");
    bytes.push(b' ');
    fs::write(&partial, bytes).expect("change partial");
    assert_eq!(
        refusal_codes(&stage_dir(&package).await),
        [ProblemCode::ChecksumMismatch]
    );
    nothing_kept("Banner").await;
}

/// A file added after signing (not listed in `checksums.json`) is refused.
#[laravel::test(app = support::extension_packages::create)]
async fn a_package_with_a_file_missing_from_its_checksums_is_refused(_app: Application) {
    assert_test_database().await;
    let package = Package::plugin("Banner", "1.0").signed().await;
    fs::write(package.join("views/blocks/extra.html"), "<p>extra</p>").expect("add file");
    assert_eq!(refusal_codes(&stage_dir(&package).await), [ProblemCode::UnlistedFile]);
}

/// Zip archives escaping their folder or naming one file twice in different letter case are refused before
/// anything is extracted.
#[laravel::test(app = support::extension_packages::create)]
async fn zip_archives_escaping_their_folder_or_with_duplicate_names_are_refused(_app: Application) {
    assert_test_database().await;
    let lifecycle = service().await;
    let escaping = raw_zip(&[("gp247.json", b"{}"), ("../evil.html", b"x")]);
    let result = lifecycle.stage(PackageSource::Zip(escaping), &Actor::cli()).await;
    assert_eq!(refusal_codes(&result), [ProblemCode::UnsafeEntry]);

    let duplicate = raw_zip(&[
        ("gp247.json", b"{}"),
        ("views/blocks/a.html", b"x"),
        ("views/blocks/A.html", b"y"),
    ]);
    let result = lifecycle.stage(PackageSource::Zip(duplicate), &Actor::cli()).await;
    assert_eq!(refusal_codes(&result), [ProblemCode::DuplicateEntry]);
    let staging = lifecycle.config().staging_dir();
    let left = fs::read_dir(&staging).map(|d| d.count()).unwrap_or(0);
    assert_eq!(left, 0, "staging kept {left} entries");
}

/// A signed zip of a valid package installs like its folder does.
#[laravel::test(app = support::extension_packages::create)]
async fn a_signed_zip_installs_like_its_folder(_app: Application) {
    assert_test_database().await;
    let package = Package::plugin("Banner", "1.0").signed().await;
    let staged = service()
        .await
        .stage(PackageSource::Zip(zip_dir(&package)), &Actor::cli())
        .await
        .expect("stage zip");
    assert_eq!((staged.key.as_str(), staged.version.as_str()), ("Banner", "1.0"));
}

/// No path brings code into the process: packages holding compiled libraries, Rust or PHP sources or shell
/// scripts are refused, even when correctly signed.
#[laravel::test(app = support::extension_packages::create)]
async fn packages_carrying_code_are_refused_even_when_signed(_app: Application) {
    assert_test_database().await;
    for (file, content) in [
        ("plugin.so", "\x7fELF"),
        ("src/lib.rs", "fn main() {}"),
        ("AppConfig.php", "<?php echo 1;"),
        ("run.sh", "#!/bin/sh"),
    ] {
        let result = Package::plugin("Banner", "1.0").file(file, content).stage().await;
        assert!(
            refusal_codes(&result).contains(&ProblemCode::FileNotAllowed),
            "{file}: {result:?}"
        );
        nothing_kept("Banner").await;
    }
}

/// A package using a surface it did not declare (storefront partial without `storefront.blocks`) is refused,
/// and a permission outside its tier is refused.
#[laravel::test(app = support::extension_packages::create)]
async fn undeclared_or_out_of_tier_permissions_are_refused(_app: Application) {
    assert_test_database().await;
    let undeclared = Package::plugin("Banner", "1.0")
        .manifest(|m| m["permissions"] = serde_json::json!(["admin.menu", "admin.config"]))
        .stage()
        .await;
    assert!(
        refusal_codes(&undeclared).contains(&ProblemCode::PermissionUndeclared),
        "{undeclared:?}"
    );

    let out_of_tier = Package::plugin("Banner", "1.0")
        .manifest(|m| {
            m["permissions"] = serde_json::json!(["admin.menu", "admin.config", "storefront.blocks", "http.outbound"])
        })
        .stage()
        .await;
    let codes = refusal_codes(&out_of_tier);
    assert!(
        codes.contains(&ProblemCode::PermissionOutOfTier) || codes.contains(&ProblemCode::InvalidManifest),
        "{codes:?}"
    );
}

/// A template package cannot be installed where no template kind runs (the core alone), and a PHP-only
/// package is refused on this platform.
#[laravel::test(app = support::extension_packages::create)]
async fn a_package_of_another_kind_or_platform_is_refused(_app: Application) {
    assert_test_database().await;
    let template = Package::plugin("Light", "1.0")
        .manifest(|m| {
            m["tier"] = "template".into();
            m["configGroup"] = "Templates".into();
            m["jinja"] = serde_json::json!({"dataMap": "1"});
            m.as_object_mut().map(|o| {
                o.remove("admin");
                o.remove("permissions");
                o.remove("storeScope")
            });
        })
        .stage()
        .await;
    assert_eq!(refusal_codes(&template), [ProblemCode::TypeMismatch]);

    let php_only = Package::plugin("Banner", "1.0")
        .manifest(|m| m["platforms"] = serde_json::json!(["php"]))
        .stage()
        .await;
    assert_eq!(refusal_codes(&php_only), [ProblemCode::PlatformUnsupported]);
}

/// Details of a refusal.
fn refusal_details<T: std::fmt::Debug>(
    result: &gp247_core::plugin_manager::application::lifecycle::LifecycleResult<T>,
) -> Vec<String> {
    match result {
        Err(gp247_core::plugin_manager::application::lifecycle::LifecycleError::Refused(problems)) => {
            problems.iter().map(|p| p.detail.clone()).collect()
        }
        other => panic!("expected a refusal, got {other:?}"),
    }
}

/// A package whose key or settings would take a setting of the shop, or derive the settings of an installed
/// extension, is refused before anything is kept.
#[laravel::test(app = support::extension_packages::create)]
async fn a_package_taking_a_shop_setting_or_another_extensions_key_is_refused(_app: Application) {
    assert_test_database().await;
    db::table("gp247_admin_config")
        .insert(values! {
            group: "",
            code: "env_mail",
            key: "Banner_text",
            value: "core value",
            security: 0_i32,
            store_id: "0",
            sort: 0_i32,
            detail: "",
            created_at: laravel::now(),
            updated_at: laravel::now(),
        })
        .await
        .expect("core setting");
    let taking = Package::plugin("Banner", "1.0").stage().await;
    assert_eq!(refusal_codes(&taking), [ProblemCode::KeyReserved]);
    assert_eq!(refusal_details(&taking), ["Banner_text"]);
    nothing_kept("Banner").await;

    Package::plugin("Promo", "1.0").install().await;
    let deriving = Package::plugin("Promo_box", "1.0").stage().await;
    assert_eq!(refusal_codes(&deriving), [ProblemCode::KeyReserved]);
    assert_eq!(refusal_details(&deriving), ["Plugins/Promo"]);
}

/// A storefront partial that runs script or loads from another address must declare it: without
/// `storefront.scripts` / `storefront.external_origins` the package is refused; declared, it waits for approval
/// like any permission.
#[laravel::test(app = support::extension_packages::create)]
async fn a_partial_running_script_or_loading_another_address_must_declare_it(_app: Application) {
    assert_test_database().await;
    let hook = "views/hooks/shop_product_detail_bottom.html";
    let pixel = r#"<img src="https://track.example.com/p.gif?{{ product.name }}">"#;
    let script = "<script>steal()</script>";

    let tracking = Package::plugin("Banner", "1.0").file(hook, pixel).stage().await;
    assert_eq!(refusal_codes(&tracking), [ProblemCode::PermissionUndeclared]);
    assert!(
        refusal_details(&tracking)[0].contains("https://track.example.com"),
        "{tracking:?}"
    );
    let scripted = Package::plugin("Banner", "1.0").file(hook, script).stage().await;
    assert_eq!(refusal_codes(&scripted), [ProblemCode::PermissionUndeclared]);
    assert_eq!(refusal_details(&scripted), ["storefront.scripts"]);
    nothing_kept("Banner").await;

    let declared = Package::plugin("Banner", "1.0")
        .file(hook, &format!("{pixel}{script}"))
        .manifest(|m| {
            m["permissions"] = serde_json::json!([
                "admin.menu", "admin.config", "storefront.blocks", "storefront.scripts",
                {"storefront.external_origins": ["https://track.example.com"]}
            ]);
        })
        .stage()
        .await
        .expect("declared surfaces");
    assert_eq!(declared.status, StagedStatus::PendingApproval);
    assert_eq!(declared.origins, ["https://track.example.com"]);
}

/// An action is logged once even when its log entry loses the database connection.
#[laravel::test(app = support::create_concurrent)]
async fn an_action_is_not_logged_twice_when_the_database_connection_is_lost(app: Application) {
    const KEY: &str = "CutOffLog";
    let _turn = ConcurrentDatabase::ready(&app).await;
    let take = async || {
        db::table(LOG_TABLE)
            .filter(col("key").eq(KEY))
            .delete()
            .await
            .expect("remove the entries of the run")
    };
    take().await;
    let entry = LogEntry {
        action: "staged",
        group: "Plugins",
        key: KEY,
        version: None,
        store: None,
        outcome: "ok",
        code: None,
        detail: None,
    };
    let lost = lose_connection_on_insert(LOG_TABLE, async || write_log(&Actor::cli(), entry).await).await;
    assert_eq!((lost.attempts, take().await), (1, 0));
}

/// A log entry the database refuses does not undo the action it tells about.
#[laravel::test(app = support::create)]
async fn a_refused_log_entry_does_not_undo_the_action(_app: Application) {
    assert_test_database().await;
    let entry = LogEntry {
        action: "an action longer than its column",
        group: "Plugins",
        key: "RefusedLog",
        version: None,
        store: None,
        outcome: "ok",
        code: None,
        detail: None,
    };
    let action = db::transaction(async |_| {
        write_log(&Actor::cli(), entry).await;
        db::query!("SELECT 1::int8").scalar::<i64>().await
    })
    .await;
    assert_eq!(action.expect("the action goes on"), Some(1));
}

/// A plugin whose settings would be those of the mail server is refused, also on a site where nobody saved them yet: staff
/// who may open its form would read and change what only administrators may.
#[laravel::test(app = support::extension_packages::create)]
async fn a_plugin_named_after_the_mail_settings_is_refused(_app: Application) {
    assert_test_database().await;
    let refused = Package::plugin("smtp", "1.0")
        .manifest(|manifest| manifest["admin"]["config"]["sections"][0]["fields"][0]["key"] = "host".into())
        .stage()
        .await;
    assert_eq!(refusal_codes(&refused), [ProblemCode::KeyReserved]);
}
