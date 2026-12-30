//! "Website information" screen (`core::store/WebsiteInfo`, S-Cart PHP `store_info`): the images, contact details,
//! domain, language, currency, template and texts of the store the administrator works on, saved together, and the
//! maintenance switch, saved at once. The route carries no store id: nothing the browser sends can name another store.
// @aidlc-unit admin-shell
// @aidlc-story US-UI-009
// @aidlc-story US-DEP-005
// @aidlc-adr ADR-admin-shell-website-info-screen

use std::collections::BTreeMap;

use laravel::auth::Auth;
use laravel::container::Inject;
use laravel::inertia::{self, Page, props};
use laravel::prelude::*;
use laravel::routing::Router;
use laravel::validation::{InvalidInput, Sometimes};

use super::auth::STATUS_FLASH;
use crate::admin_shell::application::store_info::{self, StoreInfoInput};
use crate::admin_shell::application::store_info_fields::{StoreField, StoreInfoFields};
use crate::admin_shell::application::store_scoped::AdminStore;
use crate::admin_shell::application::translator::{Translator, translator};
use crate::admin_shell::domain::media_path::{MEDIA_ROOT, store_folder};
use crate::admin_shell::domain::registry::{MenuItem, RegistryBuilder};
use crate::admin_shell::domain::store_info::{
    CONTACT_LIMITS, DESCRIPTION_LIMITS, DOMAIN_MAX, MEDIA_CATEGORY, StoreProblem, StoreRule,
};
use crate::admin_shell::infrastructure::models::AdminUser;
use crate::rbac::application::access::signed_in_administrator;

/// Admin path of the screen.
pub const STORE_INFO_PATH: &str = "store_info";

/// Declares the paths, the menu entry and the label group of the screen.
///
/// AI-DLC: unit admin-shell · story US-UI-009
pub fn declare(slots: &mut RegistryBuilder) {
    slots
        .routes([STORE_INFO_PATH, "store_info/*"])
        .translation_prefix("store.")
        .menu(
            MenuItem::link("system.store_info", "admin.menu_titles.store_info", STORE_INFO_PATH)
                .parent("system")
                .icon("store")
                .order(5),
        );
}

/// Routes of the screen.
///
/// AI-DLC: unit admin-shell · story US-UI-009
pub fn routes(route: &mut Router) {
    route.get("/store_info", show);
    route.post("/store_info", update);
    route.post("/store_info/active", set_active);
}

/// The posted fields among `fields`, by name; an emptied field arrives as `None` and is stored blank.
fn posted<const N: usize>(fields: [(&'static str, Sometimes<Option<String>>); N]) -> BTreeMap<&'static str, String> {
    fields
        .into_iter()
        .filter_map(|(field, value)| match value {
            Sometimes::Present(text) => Some((field, text.unwrap_or_default())),
            Sometimes::Missing => None,
        })
        .collect()
}

// WHY 2 000: only a cap on what is read; the rules of each column answer below it with their own message.
/// Texts of one language as the form posts them.
#[laravel::input]
pub struct TextsForm {
    #[validate(max_length(2_000))]
    name: Sometimes<Option<String>>,
    #[validate(max_length(2_000))]
    keyword: Sometimes<Option<String>>,
    #[validate(max_length(2_000))]
    description: Sometimes<Option<String>>,
    #[validate(max_length(200_000))]
    maintain_content: Sometimes<Option<String>>,
    #[validate(max_length(2_000))]
    maintain_note: Sometimes<Option<String>>,
}

/// The fields the administrator changed. A field left out keeps what is stored, an emptied text clears it, an empty
/// choice keeps the stored one.
///
/// AI-DLC: unit admin-shell · story US-UI-009
#[laravel::input]
#[validate(authenticated)]
pub struct StoreInfoForm {
    #[validate(max_length(2_000))]
    logo: Sometimes<Option<String>>,
    #[validate(max_length(2_000))]
    icon: Sometimes<Option<String>>,
    #[validate(max_length(2_000))]
    og_image: Sometimes<Option<String>>,
    #[validate(max_length(2_000))]
    phone: Sometimes<Option<String>>,
    #[validate(max_length(2_000))]
    long_phone: Sometimes<Option<String>>,
    #[validate(max_length(2_000))]
    email: Sometimes<Option<String>>,
    #[validate(max_length(2_000))]
    time_active: Sometimes<Option<String>>,
    #[validate(max_length(2_000))]
    address: Sometimes<Option<String>>,
    #[validate(max_length(2_000))]
    office: Sometimes<Option<String>>,
    #[validate(max_length(2_000))]
    warehouse: Sometimes<Option<String>>,
    #[validate(max_length(2_000))]
    domain: Sometimes<Option<String>>,
    #[serde(default)]
    #[validate(max_length(2_000))]
    language: Option<String>,
    #[serde(default)]
    #[validate(max_length(2_000))]
    currency: Option<String>,
    #[serde(default)]
    #[validate(max_length(2_000))]
    template: Option<String>,
    #[serde(default)]
    #[validate(max_items(50))]
    descriptions: BTreeMap<String, TextsForm>,
}

impl StoreInfoForm {
    /// The service input, for an author who is a full administrator or not.
    fn into_input(self, by_administrator: bool) -> StoreInfoInput {
        StoreInfoInput {
            profile: posted([
                ("logo", self.logo),
                ("icon", self.icon),
                ("og_image", self.og_image),
                ("phone", self.phone),
                ("long_phone", self.long_phone),
                ("email", self.email),
                ("time_active", self.time_active),
                ("address", self.address),
                ("office", self.office),
                ("warehouse", self.warehouse),
            ]),
            by_administrator,
            domain: posted([("domain", self.domain)]).remove("domain"),
            language: self.language,
            currency: self.currency,
            template: self.template,
            descriptions: self
                .descriptions
                .into_iter()
                .map(|(lang, form)| {
                    let texts = posted([
                        ("name", form.name),
                        ("keyword", form.keyword),
                        ("description", form.description),
                        ("maintain_content", form.maintain_content),
                        ("maintain_note", form.maintain_note),
                    ]);
                    (lang, texts)
                })
                .collect(),
        }
    }
}

/// Position of the maintenance switch.
///
/// AI-DLC: unit admin-shell · story US-DEP-005
#[laravel::input]
#[validate(authenticated)]
pub struct ActiveForm {
    active: bool,
}

/// The screen of the administrator's store.
///
/// # Errors
///
/// `404` when the store does not exist; database or translation failures.
///
/// AI-DLC: unit admin-shell · story US-UI-009
pub async fn show(scope: AdminStore, fields: Inject<StoreInfoFields>, auth: Auth<AdminUser>) -> laravel::Result<Page> {
    let languages = store_info::languages().await?;
    let Some(info) = store_info::find(&scope, &languages).await? else {
        return Err(laravel::abort(404));
    };
    let currencies = store_info::choices(&scope, &fields, StoreField::Currency, &info.currency).await?;
    let templates = store_info::choices(&scope, &fields, StoreField::Template, &info.template).await?;
    let limits: BTreeMap<&str, usize> = CONTACT_LIMITS
        .into_iter()
        .chain(DESCRIPTION_LIMITS)
        .chain([("domain", DOMAIN_MAX)])
        .collect();
    Ok(inertia::render(
        "core::store/WebsiteInfo",
        props! {
            "info" => info,
            "languages" => languages,
            "currencies" => currencies,
            "templates" => templates,
            "canEditDomain" => scope.is_root() && signed_in_administrator(&auth).await?,
            "imageFolder" => store_folder(MEDIA_ROOT, MEDIA_CATEGORY, scope.store()),
            "limits" => limits,
        },
    ))
}

/// Saves the screen, all or nothing.
///
/// # Errors
///
/// `404` when the store does not exist; field errors; database failures.
///
/// AI-DLC: unit admin-shell · story US-UI-009
pub async fn update(
    scope: AdminStore,
    fields: Inject<StoreInfoFields>,
    auth: Auth<AdminUser>,
    Valid(form): Valid<StoreInfoForm>,
) -> laravel::Result<Redirect> {
    let labels = translator().await?;
    let input = form.into_input(signed_in_administrator(&auth).await?);
    match store_info::save(&scope, &fields, &input).await? {
        Ok(told) => inertia::flash(STATUS_FLASH, saved_message("admin.store.updated", told, &labels))?,
        Err(problems) => return Err(field_errors(&problems, &labels).into()),
    }
    Ok(Redirect::to(route!(show)?))
}

/// Opens the store to customers or closes it for maintenance.
///
/// # Errors
///
/// `404` when the store does not exist; database failures.
///
/// AI-DLC: unit admin-shell · story US-DEP-005
pub async fn set_active(scope: AdminStore, Valid(form): Valid<ActiveForm>) -> laravel::Result<Redirect> {
    let told = store_info::set_active(&scope, form.active).await?;
    let labels = translator().await?;
    let message = if form.active {
        "admin.store.opened"
    } else {
        "admin.store.closed"
    };
    inertia::flash(STATUS_FLASH, saved_message(message, told, &labels))?;
    Ok(Redirect::to(route!(show)?))
}

/// `message`, plus a warning when other processes of the site were not told about the change.
fn saved_message(message: &str, told: bool, labels: &Translator) -> String {
    let message = labels.get(message, &[]);
    if told {
        message
    } else {
        format!("{message}. {}", labels.get("admin.store.not_told", &[]))
    }
}

/// Every refused field as validation errors.
fn field_errors(problems: &[StoreProblem], labels: &Translator) -> InvalidInput {
    let mut errors = InvalidInput::new();
    for problem in problems {
        errors.add(problem.field.clone(), rule_message(&problem.rule, labels));
    }
    errors
}

/// Message of a broken rule.
fn rule_message(rule: &StoreRule, labels: &Translator) -> String {
    match rule {
        StoreRule::TooLong { max } => labels.get("admin.store.rule.too_long", &[("max", &max.to_string())]),
        StoreRule::NotAnEmail => labels.get("admin.store.rule.not_an_email", &[]),
        StoreRule::NotMediaPath => labels.get("admin.store.rule.not_media_path", &[]),
        StoreRule::OtherStoreFile => labels.get("admin.store.rule.other_store_file", &[]),
        StoreRule::NotOffered => labels.get("admin.store.rule.not_offered", &[]),
        StoreRule::NotADomain => labels.get("admin.store.domain_invalid", &[]),
        StoreRule::DomainTaken => labels.get("admin.store.domain_exist", &[]),
        StoreRule::AdministratorOnly => labels.get("admin.store.rule.administrator_only", &[]),
    }
}
