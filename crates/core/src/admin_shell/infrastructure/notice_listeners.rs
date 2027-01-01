//! What administrators are told about without any crate asking: accounts created and deleted, extensions changed, an alert
//! that became critical. Whoever did it is not told (S-Cart PHP tells them too).
// @aidlc-unit admin-shell
// @aidlc-story US-admin-shell-realtime-notifications
// @aidlc-adr ADR-admin-shell-realtime-notifications

use laravel::auth::Auth;
use laravel::config::Config;
use laravel::context;
use laravel::event::{Event, listener};
use laravel::http::{Next, Request, Response, middleware};

use super::handlers::system_alerts::SYSTEM_ALERTS_PATH;
use super::models::AdminUser;
use crate::admin_shell::application::notices::{Notice, NoticeKind, deliver, notice_kind, notify};
use crate::admin_shell::application::system_alerts::AlertBecameCritical;
use crate::admin_shell::domain::notice::{FALLBACK, NoticeText};
use crate::compat_foundation::application::change_origin::ChangeOrigin;
use crate::plugin_manager::application::events::ExtensionChanged;
use crate::rbac::infrastructure::events::{AdminUserCreated, AdminUserDeleted};

/// Kind of the notices about administrator accounts (the PHP edition's `type`).
const ADMIN: &str = "Admin";
/// Kind of the notices about alerts.
const ALERT: &str = "Alert";
/// Where the context of a request keeps who asks.
const AUTHOR: &str = "gp247.admin";

/// Declares the core's kinds. The names of the extension kinds are the groups of the extension manager.
pub fn declare(config: &mut Config) {
    for kind in [
        NoticeKind::screen(ADMIN, "admin.menu_titles.users", "user"),
        NoticeKind::screen("Plugins", "admin.notice.kind_plugins", "extension"),
        NoticeKind::screen("Templates", "admin.notice.kind_templates", "extension"),
        NoticeKind::screen(ALERT, "admin.menu_titles.system_alerts", SYSTEM_ALERTS_PATH),
    ] {
        notice_kind(config, kind);
    }
}

/// Notes who asks, for the events of the request that do not say it.
///
/// AI-DLC: unit admin-shell · story US-admin-shell-realtime-notifications
#[middleware]
pub async fn note_author(auth: Auth<AdminUser>, request: Request, next: Next) -> Response {
    if !request.method().is_safe()
        && let Ok(Some(user)) = auth.user().await
    {
        ChangeOrigin::made_by("admin", &user.id);
        context::add_hidden(AUTHOR, user.id);
    }
    next.run(request).await
}

/// Writes a notice for everybody it concerns. A failure is logged and nothing else: what the notice is about has already
/// happened.
///
/// AI-DLC: unit admin-shell · story US-admin-shell-realtime-notifications
#[listener]
pub async fn write_notice(event: Event<Notice>) {
    if let Err(error) = deliver(&event).await {
        tracing::error!(%error, kind = %event.kind, id = %event.id, "administrators not told");
    }
}

/// An administrator account was created.
///
/// AI-DLC: unit admin-shell · story US-admin-shell-realtime-notifications
#[listener]
pub async fn tell_account_created(event: Event<AdminUserCreated>) {
    notify(Notice {
        kind: ADMIN.to_string(),
        id: event.id.clone(),
        text: NoticeText::new("admin.notice.gp247_new_admin_add").with("name", &event.name),
        author: Some(event.author.clone()),
    });
}

/// An administrator account was deleted.
///
/// AI-DLC: unit admin-shell · story US-admin-shell-realtime-notifications
#[listener]
pub async fn tell_account_deleted(event: Event<AdminUserDeleted>) {
    notify(Notice {
        kind: ADMIN.to_string(),
        id: event.id.clone(),
        text: NoticeText::new("admin.notice.gp247_new_admin_delete").with("name", &event.name),
        author: Some(event.author.clone()),
    });
}

/// An extension was installed, removed, switched or updated.
///
/// AI-DLC: unit admin-shell · story US-admin-shell-realtime-notifications
#[listener]
pub async fn tell_extension_changed(event: Event<ExtensionChanged>) {
    let Some(key) = extension_text(&event) else {
        return;
    };
    notify(Notice {
        kind: event.group.clone(),
        id: event.key.clone(),
        text: NoticeText::new(key).with("name", &event.key),
        author: context::get_hidden::<String>(AUTHOR),
    });
}

/// The text telling of `change`; none for a service that went down or came back, which is an alert.
fn extension_text(change: &ExtensionChanged) -> Option<String> {
    let what = match change.action.as_str() {
        "approve" if change.from_version.is_none() => "install",
        "approve" | "update" | "rollback" => "update",
        "uninstall" => "uninstall",
        "enable" => "enable",
        "disable" => "disable",
        _ => return None,
    };
    Some(format!("admin.notice.gp247_{}_{what}", change.group.to_lowercase()))
}

/// An alert became critical.
///
/// # Errors
///
/// The notice cannot be written. Unlike elsewhere the failure is returned, and nobody waits for it: the alert then counts
/// as not told, and the next check tells of it again.
///
/// AI-DLC: unit admin-shell · story US-admin-shell-realtime-notifications
#[listener]
pub async fn tell_critical_alert(event: Event<AlertBecameCritical>) -> laravel::Result<()> {
    let text = event
        .text
        .params
        .iter()
        .fold(NoticeText::new(&event.text.key), |text, (name, value)| {
            text.with(name, value)
        })
        .with(FALLBACK, &event.detail);
    let notice = Notice {
        kind: ALERT.to_string(),
        id: event.check.clone(),
        text,
        author: None,
    };
    deliver(&notice).await.map(drop)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_change_of_an_extension_has_its_text() {
        let text = |group: &str, action: &str, from: Option<&str>| {
            extension_text(&ExtensionChanged {
                group: group.into(),
                key: "Banner".into(),
                action: action.into(),
                from_version: from.map(str::to_owned),
                to_version: None,
            })
        };
        let told = [
            text("Plugins", "approve", None),
            text("Plugins", "approve", Some("1.0.0")),
            text("Templates", "rollback", Some("1.1.0")),
            text("Templates", "uninstall", Some("1.0.0")),
            text("Plugins", "enable", Some("1.0.0")),
            text("Plugins", "service_down", None),
        ];
        let told: Vec<_> = told.iter().map(|key| key.as_deref().unwrap_or("-")).collect();
        assert_eq!(
            told,
            [
                "admin.notice.gp247_plugins_install",
                "admin.notice.gp247_plugins_update",
                "admin.notice.gp247_templates_update",
                "admin.notice.gp247_templates_uninstall",
                "admin.notice.gp247_plugins_enable",
                "-",
            ]
        );
    }
}
