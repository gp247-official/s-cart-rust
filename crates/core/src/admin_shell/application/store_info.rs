//! The one write path of a store's own information (ADR-admin-shell-website-info-screen): everything is checked first,
//! then the store and its texts are written in one transaction, so a refused field leaves nothing half saved. The store
//! is always the one the administrator works on; `status` (the platform's lock) is never read nor written here.
// @aidlc-unit admin-shell
// @aidlc-story US-UI-009
// @aidlc-story US-DEP-005
// @aidlc-adr ADR-admin-shell-website-info-screen

use std::collections::BTreeMap;

use laravel::db::{self, col, values};
use laravel::event::Event;
use serde::Serialize;

use super::store_info_fields::{StoreChoice, StoreField, StoreInfoFields};
use super::store_scoped::AdminStore;
use crate::admin_shell::domain::store_info::{
    StoreProblem, StoreProfile, StoreRule, StoreTexts, checked_domain, review_profile, review_texts, same_domain,
};
use crate::compat_foundation::application::cache_version::CacheStoreVersion;
use crate::compat_foundation::application::store_directory::STORES_GROUP;
use crate::compat_foundation::application::store_state::StoreStates;
use crate::kernel::StoreId;

/// Table of stores.
const TABLE: &str = "gp247_admin_store";

/// A store's information changed and was committed.
///
/// AI-DLC: unit admin-shell · story US-UI-009
#[derive(Debug, Clone, PartialEq, Eq, Event)]
pub struct StoreInfoChanged {
    /// Store id.
    pub store: String,
    /// Changed fields: columns of the store, and `descriptions` for the texts of any language.
    pub fields: Vec<String>,
}

/// An active language.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, db::FromRow)]
pub struct StoreLanguage {
    /// Code.
    pub code: String,
    /// Name.
    pub name: String,
}

/// A store row as this service reads it.
#[derive(Debug, Clone, db::FromRow)]
struct StoreRow {
    logo: String,
    icon: String,
    og_image: String,
    phone: String,
    long_phone: String,
    email: String,
    time_active: String,
    address: String,
    office: String,
    warehouse: String,
    domain: String,
    language: String,
    currency: String,
    template: String,
    active: i32,
}

impl StoreRow {
    /// Contact details and images.
    fn profile(&self) -> StoreProfile {
        StoreProfile {
            logo: self.logo.clone(),
            icon: self.icon.clone(),
            og_image: self.og_image.clone(),
            phone: self.phone.clone(),
            long_phone: self.long_phone.clone(),
            email: self.email.clone(),
            time_active: self.time_active.clone(),
            address: self.address.clone(),
            office: self.office.clone(),
            warehouse: self.warehouse.clone(),
        }
    }
}

/// Texts of a store in one language, as stored.
#[derive(Debug, Clone, db::FromRow)]
struct TextsRow {
    lang: String,
    name: String,
    keyword: String,
    description: String,
    maintain_content: String,
    maintain_note: String,
}

/// A store as the screen shows it.
///
/// AI-DLC: unit admin-shell · story US-UI-009
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct StoreInfo {
    /// Images and contact details.
    #[serde(flatten)]
    pub profile: StoreProfile,
    /// Domain.
    pub domain: String,
    /// Default language.
    pub language: String,
    /// Default currency.
    pub currency: String,
    /// Template.
    pub template: String,
    /// Open to customers (`false`: maintenance).
    pub active: bool,
    /// Texts per active language.
    pub descriptions: BTreeMap<String, StoreTexts>,
}

/// What the administrator changed. A field that is not named keeps what is stored, so a page opened earlier never
/// takes back what somebody else saved since.
///
/// AI-DLC: unit admin-shell · story US-UI-009
#[derive(Debug, Clone, Default)]
pub struct StoreInfoInput {
    /// Images and contact details, by field.
    pub profile: BTreeMap<&'static str, String>,
    /// Whether the author is a full administrator, who alone may change the domain.
    pub by_administrator: bool,
    /// Domain (root store only).
    pub domain: Option<String>,
    /// Default language.
    pub language: Option<String>,
    /// Default currency.
    pub currency: Option<String>,
    /// Template.
    pub template: Option<String>,
    /// Texts per language, by field.
    pub descriptions: BTreeMap<String, BTreeMap<&'static str, String>>,
}

/// Active languages, in their order.
///
/// # Errors
///
/// Database failures.
///
/// AI-DLC: unit admin-shell · story US-UI-009
pub async fn languages() -> laravel::Result<Vec<StoreLanguage>> {
    db::query!(
        "SELECT code, COALESCE(name, code) AS name FROM gp247_admin_language WHERE status = 1 ORDER BY sort, code"
    )
    .select_as::<StoreLanguage>()
    .await
}

/// The store `scope` works on, `None` when it does not exist.
///
/// # Errors
///
/// Database failures.
///
/// AI-DLC: unit admin-shell · story US-UI-009
pub async fn find(scope: &AdminStore, languages: &[StoreLanguage]) -> laravel::Result<Option<StoreInfo>> {
    let id = scope.store().as_str();
    let Some(row) = store_row(id).await? else {
        return Ok(None);
    };
    let mut stored = stored_texts(id).await?;
    Ok(Some(StoreInfo {
        profile: row.profile(),
        descriptions: languages
            .iter()
            .map(|language| (language.code.clone(), stored.remove(&language.code).unwrap_or_default()))
            .collect(),
        domain: row.domain,
        language: row.language,
        currency: row.currency,
        template: row.template,
        active: row.active != 0,
    }))
}

/// Row of store `id`.
async fn store_row(id: &str) -> laravel::Result<Option<StoreRow>> {
    db::query!(
        "SELECT COALESCE(logo, '') AS logo, COALESCE(icon, '') AS icon, COALESCE(og_image, '') AS og_image,
                COALESCE(phone, '') AS phone, COALESCE(long_phone, '') AS long_phone, COALESCE(email, '') AS email,
                COALESCE(time_active, '') AS time_active, COALESCE(address, '') AS address,
                COALESCE(office, '') AS office, COALESCE(warehouse, '') AS warehouse,
                COALESCE(domain, '') AS domain, language, currency, COALESCE(template, '') AS template, active
         FROM gp247_admin_store WHERE id = {id}"
    )
    .select_one_as::<StoreRow>()
    .await
}

/// Texts of store `id` in every language.
async fn stored_texts(id: &str) -> laravel::Result<BTreeMap<String, StoreTexts>> {
    let rows = db::query!(
        "SELECT lang, COALESCE(name, '') AS name, COALESCE(keyword, '') AS keyword,
                COALESCE(description, '') AS description, COALESCE(maintain_content, '') AS maintain_content,
                COALESCE(maintain_note, '') AS maintain_note
         FROM gp247_admin_store_description WHERE store_id = {id}"
    )
    .select_as::<TextsRow>()
    .await?;
    Ok(rows
        .into_iter()
        .map(|row| {
            let texts = StoreTexts {
                name: row.name,
                keyword: row.keyword,
                description: row.description,
                maintain_content: row.maintain_content,
                maintain_note: row.maintain_note,
            };
            (row.lang, texts)
        })
        .collect())
}

/// Choices of the columns other crates own; `None` when no crate registered the column.
///
/// The stored value is always offered, even when the crate no longer does, so saving the screen does not silently
/// change it.
///
/// # Errors
///
/// Failures of the crate's field.
///
/// AI-DLC: unit admin-shell · story US-UI-009
pub async fn choices(
    scope: &AdminStore,
    fields: &StoreInfoFields,
    column: StoreField,
    stored: &str,
) -> laravel::Result<Option<Vec<StoreChoice>>> {
    let Some(field) = fields.of(column) else {
        return Ok(None);
    };
    let mut choices = field.choices(scope.store()).await?;
    if !stored.is_empty() && !choices.iter().any(|choice| choice.value == stored) {
        choices.insert(
            0,
            StoreChoice {
                value: stored.to_owned(),
                label: stored.to_owned(),
            },
        );
    }
    Ok(Some(choices))
}

/// The columns of a store after its review.
struct Reviewed {
    profile: StoreProfile,
    domain: String,
    language: String,
    currency: String,
    template: String,
}

/// Saves the store `scope` works on: every change, or nothing when a field is refused. Returns whether every process of
/// the site was told (`false`: some may show the old information for a while).
///
/// # Errors
///
/// Outer: `404` when the store does not exist; database failures. Inner: every refused field (nothing written).
///
/// AI-DLC: unit admin-shell · story US-UI-009
pub async fn save(
    scope: &AdminStore,
    fields: &StoreInfoFields,
    input: &StoreInfoInput,
) -> laravel::Result<Result<bool, Vec<StoreProblem>>> {
    let id = scope.store().as_str();
    let saved = db::transaction(async |_| {
        // WHY locked: two administrators saving at once must each compare with what is really stored.
        db::query!("SELECT id FROM gp247_admin_store WHERE id = {id} FOR UPDATE")
            .scalar::<String>()
            .await?;
        let Some(stored) = store_row(id).await? else {
            return Err(laravel::abort(404));
        };
        let languages: Vec<String> = languages().await?.into_iter().map(|language| language.code).collect();
        let mut problems = Vec::new();
        let mut stored_texts = stored_texts(id).await?;
        let edited: BTreeMap<String, StoreTexts> = input
            .descriptions
            .iter()
            .map(|(lang, edits)| {
                let texts = stored_texts.remove(lang).unwrap_or_default();
                (lang.clone(), texts.with(edits))
            })
            .collect();
        let texts = review_texts(&edited, &languages).unwrap_or_else(|refused| {
            problems.extend(refused);
            BTreeMap::new()
        });
        let reviewed = review(scope, fields, input, &stored, &languages, &mut problems).await?;
        let Some(reviewed) = reviewed.filter(|_| problems.is_empty()) else {
            return Ok(Err(problems));
        };
        let mut changed = changed_columns(&stored, &reviewed);
        write_store(id, &reviewed).await?;
        if write_texts(id, &texts).await? {
            changed.push("descriptions".to_owned());
        }
        Ok(Ok(changed))
    })
    .await?;
    match saved {
        Ok(changed) => Ok(Ok(announce(scope.store(), changed).await)),
        Err(problems) => Ok(Err(problems)),
    }
}

/// Checks every column of the store; refused fields are added to `problems` (`None` when the profile is refused).
async fn review(
    scope: &AdminStore,
    fields: &StoreInfoFields,
    input: &StoreInfoInput,
    stored: &StoreRow,
    languages: &[String],
    problems: &mut Vec<StoreProblem>,
) -> laravel::Result<Option<Reviewed>> {
    let edited = stored.profile().with(&input.profile);
    let profile = match review_profile(&edited, &stored.profile(), scope.store()) {
        Ok(profile) => Some(profile),
        Err(refused) => {
            problems.extend(refused);
            None
        }
    };
    let domain = review_domain(scope, input, &stored.domain, problems).await?;
    let language = kept_or(input.language.as_deref(), &stored.language);
    if language != stored.language && !languages.contains(&language) {
        problems.push(StoreProblem::new("language", StoreRule::NotOffered));
    }
    let currency = review_choice(
        scope.store(),
        fields,
        StoreField::Currency,
        (input.currency.as_deref(), &stored.currency),
        problems,
    )
    .await?;
    let template = review_choice(
        scope.store(),
        fields,
        StoreField::Template,
        (input.template.as_deref(), &stored.template),
        problems,
    )
    .await?;
    Ok(profile.map(|profile| Reviewed {
        profile,
        domain,
        language,
        currency,
        template,
    }))
}

/// `typed` when it holds something, else `stored`: these columns always have a value.
fn kept_or(typed: Option<&str>, stored: &str) -> String {
    typed
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .unwrap_or(stored)
        .to_owned()
}

/// The value of a column another crate owns; an unregistered column keeps what is stored.
async fn review_choice(
    store: &StoreId,
    fields: &StoreInfoFields,
    column: StoreField,
    (typed, stored): (Option<&str>, &str),
    problems: &mut Vec<StoreProblem>,
) -> laravel::Result<String> {
    let value = kept_or(typed, stored);
    let Some(field) = fields.of(column).filter(|_| value != stored) else {
        return Ok(stored.to_owned());
    };
    if !field.accepts(store, &value).await? {
        problems.push(StoreProblem::new(column.key(), StoreRule::NotOffered));
    }
    Ok(value)
}

/// The domain to store: only full administrators of the root store change it, and no two stores answer on one host.
async fn review_domain(
    scope: &AdminStore,
    input: &StoreInfoInput,
    stored: &str,
    problems: &mut Vec<StoreProblem>,
) -> laravel::Result<String> {
    let Some(typed) = input.domain.as_deref() else {
        return Ok(stored.to_owned());
    };
    // WHY only when changed: an old domain that breaks today's rules must not block saving the other fields.
    if typed.trim() == stored {
        return Ok(stored.to_owned());
    }
    // WHY: the domain decides which store answers a request; a store's own administrator could take over another
    // store's address (S-Cart PHP RISK-SEC-website-info-domain-hijack). Links that set a customer's password start with
    // it too, so the permission to manage the store is not enough on the root store either.
    if !scope.is_root() || !input.by_administrator {
        problems.push(StoreProblem::new("domain", StoreRule::AdministratorOnly));
        return Ok(stored.to_owned());
    }
    match checked_domain(typed) {
        Ok(domain) if domain == stored => Ok(domain),
        Ok(domain) => {
            if domain_taken(scope.store(), &domain).await? {
                problems.push(StoreProblem::new("domain", StoreRule::DomainTaken));
            }
            Ok(domain)
        }
        Err(rule) => {
            problems.push(StoreProblem::new("domain", rule));
            Ok(stored.to_owned())
        }
    }
}

/// Whether a store other than `store` answers on `domain`; holds a lock until the transaction ends, so two stores
/// cannot take one domain at the same moment.
async fn domain_taken(store: &StoreId, domain: &str) -> laravel::Result<bool> {
    db::query!("SELECT pg_advisory_xact_lock(hashtextextended('gp247-store-domain', 0))")
        .select()
        .await?;
    let others = db::table(TABLE)
        .filter(col("id").ne(store.as_str()))
        .pluck::<Option<String>>("domain")
        .await?;
    Ok(others.into_iter().flatten().any(|other| same_domain(&other, domain)))
}

/// Columns whose value moves from `stored` to `reviewed`.
fn changed_columns(stored: &StoreRow, reviewed: &Reviewed) -> Vec<String> {
    let (old, new) = (stored.profile(), &reviewed.profile);
    [
        ("logo", old.logo != new.logo),
        ("icon", old.icon != new.icon),
        ("og_image", old.og_image != new.og_image),
        ("phone", old.phone != new.phone),
        ("long_phone", old.long_phone != new.long_phone),
        ("email", old.email != new.email),
        ("time_active", old.time_active != new.time_active),
        ("address", old.address != new.address),
        ("office", old.office != new.office),
        ("warehouse", old.warehouse != new.warehouse),
        ("domain", stored.domain != reviewed.domain),
        ("language", stored.language != reviewed.language),
        ("currency", stored.currency != reviewed.currency),
        ("template", stored.template != reviewed.template),
    ]
    .into_iter()
    .filter(|(_, moved)| *moved)
    .map(|(field, _)| field.to_owned())
    .collect()
}

/// Writes the columns of store `id`.
async fn write_store(id: &str, store: &Reviewed) -> laravel::Result<()> {
    let profile = &store.profile;
    db::table(TABLE)
        .filter(col("id").eq(id))
        .update(values! {
            logo: profile.logo.as_str(), icon: profile.icon.as_str(), og_image: profile.og_image.as_str(),
            phone: profile.phone.as_str(), long_phone: profile.long_phone.as_str(), email: profile.email.as_str(),
            time_active: profile.time_active.as_str(), address: profile.address.as_str(),
            office: profile.office.as_str(), warehouse: profile.warehouse.as_str(),
            domain: store.domain.as_str(), language: store.language.as_str(), currency: store.currency.as_str(),
            template: store.template.as_str(), updated_at: laravel::now(),
        })
        .await?;
    Ok(())
}

/// Adds or changes the texts of store `id`; returns whether any of them moved.
async fn write_texts(id: &str, texts: &BTreeMap<String, StoreTexts>) -> laravel::Result<bool> {
    let mut moved = false;
    for (lang, text) in texts {
        let (name, keyword, description) = (&text.name, &text.keyword, &text.description);
        let (content, note) = (&text.maintain_content, &text.maintain_note);
        let written = db::query!(
            "INSERT INTO gp247_admin_store_description AS d
                    (store_id, lang, name, keyword, description, maintain_content, maintain_note)
             VALUES ({id}, {lang}, {name}, {keyword}, {description}, {content}, {note})
             ON CONFLICT (store_id, lang) DO UPDATE
                SET name = EXCLUDED.name, keyword = EXCLUDED.keyword, description = EXCLUDED.description,
                    maintain_content = EXCLUDED.maintain_content, maintain_note = EXCLUDED.maintain_note
              WHERE (d.name, d.keyword, d.description, d.maintain_content, d.maintain_note)
                    IS DISTINCT FROM (EXCLUDED.name, EXCLUDED.keyword, EXCLUDED.description,
                                      EXCLUDED.maintain_content, EXCLUDED.maintain_note)"
        )
        .update()
        .await?;
        moved |= written > 0;
    }
    Ok(moved)
}

/// Opens the store `scope` works on to customers, or closes it for maintenance; nothing else of the store changes.
/// Returns whether every process of the site was told, as [`save`] does.
///
/// # Errors
///
/// `404` when the store does not exist; database failures.
///
/// AI-DLC: unit admin-shell · story US-DEP-005
pub async fn set_active(scope: &AdminStore, active: bool) -> laravel::Result<bool> {
    let id = scope.store().as_str();
    let changed = db::table(TABLE)
        .filter(col("id").eq(id))
        .update(values! { active: i32::from(active), updated_at: laravel::now() })
        .await?;
    if changed == 0 {
        return Err(laravel::abort(404));
    }
    Ok(announce(scope.store(), vec!["active".to_owned()]).await)
}

/// Tells every reader of the store group that `store` changed, this process first, then the listeners. Returns whether
/// the other processes were told: the store is saved either way, but a process that was not keeps its copy.
async fn announce(store: &StoreId, fields: Vec<String>) -> bool {
    let told = match CacheStoreVersion.bump(STORES_GROUP).await {
        Ok(_) => true,
        Err(error) => {
            laravel::report(laravel::Error::msg(format!(
                "store cache version could not be moved ({error}); other processes keep the old information"
            )));
            false
        }
    };
    // WHY forgotten and not only checked again: without a new version a check would keep the old value.
    if let Ok(states) = laravel::resolve::<StoreStates>().await {
        states.reset();
    }
    if fields.is_empty() {
        return told;
    }
    // WHY last: a listener that builds addresses (the sitemap) must already read the new domain.
    let event = StoreInfoChanged {
        store: store.as_str().to_owned(),
        fields,
    };
    if let Err(error) = event.dispatch().await {
        laravel::report(error);
    }
    told
}
