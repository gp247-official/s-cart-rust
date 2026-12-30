//! Extension screen (US-PLG-001): the catalog of the four tiers, the package upload, the review of a version
//! waiting for approval and every lifecycle action.
// @aidlc-unit plugin-manager
// @aidlc-story US-PLG-001
// @aidlc-story US-PLG-config-code-filter
// @aidlc-story US-PLG-per-store-plugin-enable-list
// @aidlc-story US-plugin-manager-extension-tiers
// @aidlc-story US-plugin-manager-package-integrity
// @aidlc-adr ADR-plugin-manager-declared-permission-approval
// @aidlc-adr ADR-plugin-manager-lifecycle-service-and-events

use laravel::auth::Authenticated;
use laravel::http::UploadedFile;
use laravel::inertia::{self, Page, props};
use laravel::prelude::*;
use laravel::validation::InvalidInput;

use super::{admin_url, administrator, lifecycle, problem_text, refusal};
use crate::admin_shell::application::translator::translator;
use crate::admin_shell::infrastructure::handlers::auth::STATUS_FLASH;
use crate::admin_shell::infrastructure::models::AdminUser;
use crate::kernel::store_id::StoreId;
use crate::plugin_manager::application::catalog::{catalog, group_counts};
use crate::plugin_manager::application::lifecycle::{LifecycleError, PackageSource, StagedStatus};
use crate::plugin_manager::application::marketplace::connection::{Readiness, readiness};
use crate::plugin_manager::application::marketplace::{cached_update_check, licenses, local_items};
use crate::plugin_manager::application::records::find_record;
use crate::plugin_manager::domain::config_group::group_label;
use crate::plugin_manager::domain::errors::{PackageProblem, ProblemCode};
use crate::plugin_manager::domain::tier::ExtensionGroup;

/// Largest upload the validator lets through, in kilobytes (the service applies the configured limit).
const MAX_UPLOAD_KB: u64 = 25 * 1024;

/// Filters of the screen.
#[laravel::query]
pub struct ExtensionListQuery {
    r#type: Option<String>,
}

/// An uploaded package.
#[laravel::input]
#[validate(authenticated)]
pub struct UploadForm {
    #[validate(required, extensions("zip"), max_kilobytes(25600))]
    package: UploadedFile,
}

/// Options of a lifecycle action.
#[laravel::input]
#[validate(authenticated)]
pub struct ActionForm {
    /// Permission hash the administrator saw on the review page (`approve`).
    #[serde(default)]
    #[validate(max_length(128))]
    hash: Option<String>,
    /// Store of a per-store `enable` / `disable`; the GLOBAL flag when absent.
    #[serde(default)]
    #[validate(max_length(40))]
    store: Option<String>,
    /// Version directory to install (`adopt`).
    #[serde(default)]
    #[validate(max_length(40))]
    version: Option<String>,
}

/// Group named by the `{type}` segment.
fn group_of(slug: &str) -> laravel::Result<ExtensionGroup> {
    ExtensionGroup::from_slug(slug).ok_or_else(|| laravel::abort(404))
}

/// The screen: every extension of the chosen group (or all). On the plugin list, every configuration group with
/// how many listed plugins it holds; the screen filters by group at once (US-PLG-config-code-filter).
///
/// # Errors
///
/// Database, file system or translation failures.
///
/// AI-DLC: unit plugin-manager · story US-PLG-001
pub async fn index(Query(params): Query<ExtensionListQuery>) -> laravel::Result<Page> {
    let service = lifecycle().await?;
    let group = params.r#type.as_deref().and_then(ExtensionGroup::from_slug);
    let entries = catalog(service.active(), group).await?;
    let groups: Vec<serde_json::Value> = if group == Some(ExtensionGroup::Plugins) {
        group_counts(&entries)
            .into_iter()
            .map(|(key, count)| serde_json::json!({ "key": key, "label": group_label(key), "count": count }))
            .collect()
    } else {
        Vec::new()
    };
    let licenses = licenses().await?;
    let accepted: Vec<String> = licenses
        .iter()
        .filter(|license| license.status.valid)
        .map(|license| license.key.clone())
        .collect();
    let kept = cached_update_check().await;
    let snapshot = service.active().current().await;
    let readiness = readiness().await?;
    // WHY the state of the connection first: a site that asks nothing must not be told it is up to date.
    let error = match readiness {
        Readiness::Off | Readiness::NotConnected => readiness.blocker().map(|code| code.as_str().to_string()),
        Readiness::NoKeys | Readiness::Ready => kept.error.clone(),
    };
    Ok(inertia::render(
        "core::extension/Index",
        props! {
            "entries" => entries,
            "type" => group.map(ExtensionGroup::slug),
            "groups" => groups,
            "uploadMb" => service.config().upload_limit_mb(),
            "updates" => serde_json::json!({ "notices": kept.due(&local_items(&snapshot), &accepted), "error": error, "checked_at": kept.checked_at }),
            "licenses" => licenses,
            "marketplace" => serde_json::json!({
                "enabled": readiness != Readiness::Off, "installs": readiness == Readiness::Ready,
            }),
        },
    ))
}

/// Installs an uploaded package: running at once when it asks for no new permission, else waiting on the
/// review page.
///
/// # Errors
///
/// Refusals on `package` (nothing installed); database or file system failures.
///
/// AI-DLC: unit plugin-manager · story US-PLG-001
pub async fn upload(
    Authenticated(user): Authenticated<AdminUser>,
    Valid(form): Valid<UploadForm>,
) -> laravel::Result<Redirect> {
    let actor = administrator(&user).await?;
    let labels = translator().await?;
    let service = lifecycle().await?;
    if form.package.size() > service.config().upload_limit_bytes().min(MAX_UPLOAD_KB * 1024) {
        let problem = PackageProblem::new(ProblemCode::PackageTooLarge, "");
        let mut errors = InvalidInput::new();
        errors.add("package", problem_text(&problem, &labels));
        return Err(errors.into());
    }
    let staged = service
        .stage(PackageSource::Zip(form.package.path().to_path_buf()), &actor)
        .await
        .map_err(|error| refusal(error, "package", &labels))?;
    let params = [("key", staged.key.as_str()), ("version", staged.version.as_str())];
    match staged.status {
        StagedStatus::Activated => {
            inertia::flash(STATUS_FLASH, labels.get("plugin.manager.uploaded_active", &params))?;
            Ok(Redirect::to(admin_url(&format!(
                "extension?type={}",
                staged.group.slug()
            ))))
        }
        StagedStatus::PendingApproval => {
            inertia::flash(STATUS_FLASH, labels.get("plugin.manager.uploaded_pending", &params))?;
            Ok(Redirect::to(admin_url(&format!(
                "extension/{}/{}/review",
                staged.group.slug(),
                staged.key
            ))))
        }
    }
}

/// The version of `(type, key)` waiting for approval, with the permissions it asks for.
///
/// # Errors
///
/// `404` when nothing waits; database failures.
///
/// AI-DLC: unit plugin-manager · story US-plugin-manager-extension-tiers
pub async fn review(Params((kind, key)): Params<(String, String)>) -> laravel::Result<Page> {
    let group = group_of(&kind)?;
    let record = find_record(group, &key).await?.ok_or_else(|| laravel::abort(404))?;
    let (Some(version), Some(permissions)) = (record.pending_version.clone(), record.pending_permissions()) else {
        return Err(laravel::abort(404));
    };
    Ok(inertia::render(
        "core::extension/Review",
        props! {
            "type" => group.slug(),
            // WHY not `key`: React keeps that name for itself, so the page would read `undefined`.
            "extension" => record.key.clone(),
            "tier" => record.tier.clone(),
            "version" => version,
            "activeVersion" => record.active_version.clone(),
            "permissions" => permissions.names().to_vec(),
            "origins" => permissions.origins().to_vec(),
            "approved" => record.approved_permissions().names().to_vec(),
            "hash" => record.pending_permissions_hash.clone().unwrap_or_default(),
        },
    ))
}

/// Runs `action` on `(type, key)`: `approve`, `reject`, `enable`, `disable`, `rollback`, `uninstall`,
/// `forget`, `purge` or `adopt`.
///
/// # Errors
///
/// `404` for an unknown type or action; refusals on `action`; database or file system failures.
///
/// AI-DLC: unit plugin-manager · story US-PLG-001
pub async fn act(
    Authenticated(user): Authenticated<AdminUser>,
    Params((kind, key, action)): Params<(String, String, String)>,
    Valid(form): Valid<ActionForm>,
) -> laravel::Result<Redirect> {
    let group = group_of(&kind)?;
    let actor = administrator(&user).await?;
    let labels = translator().await?;
    let service = lifecycle().await?;
    let store = match form.store.as_deref().filter(|s| !s.is_empty()) {
        Some(text) => Some(StoreId::parse(text).map_err(|_| laravel::abort(404))?),
        None => None,
    };
    let result: Result<(), LifecycleError> = match action.as_str() {
        "approve" => service
            .approve(group, &key, form.hash.as_deref().unwrap_or_default(), &actor)
            .await
            .map(|_| ()),
        "reject" => service.reject_pending(group, &key, &actor).await,
        "enable" => service.set_enabled(group, &key, store.as_ref(), true, &actor).await,
        "disable" => service.set_enabled(group, &key, store.as_ref(), false, &actor).await,
        "rollback" => service.rollback(group, &key, &actor).await.map(|_| ()),
        "uninstall" => service.uninstall(group, &key, &actor).await,
        "forget" => service.forget(group, &key, &actor).await,
        "purge" => service.purge(group, &key, &actor).await,
        "adopt" => service
            .adopt_local(group, &key, form.version.as_deref().unwrap_or_default(), &actor)
            .await
            .map(|_| ()),
        _ => return Err(laravel::abort(404)),
    };
    result.map_err(|error| refusal(error, "action", &labels))?;
    inertia::flash(STATUS_FLASH, labels.get("plugin.manager.done", &[]))?;
    Ok(Redirect::to(admin_url(&format!("extension?type={}", group.slug()))))
}
