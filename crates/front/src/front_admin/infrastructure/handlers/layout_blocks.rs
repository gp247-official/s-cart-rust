//! Layout blocks screen (`front::layout_block/Index`, US-FADM-004): the list beside a panel to add a block or edit
//! the open one. Positions, page types, block views and page aliases offered are those the storefront renders for
//! the block's store (ADR-front-admin-layout-block-pickers).
// @aidlc-unit front-admin
// @aidlc-story US-FADM-004
// @aidlc-story US-FADM-store-single-owner
// @aidlc-story US-FADM-store-content-assignment

use gp247_core::admin_shell::AdminUser;
use gp247_core::admin_shell::application::authentication::password_matches;
use gp247_core::admin_shell::application::store_scoped::AdminStore;
use gp247_core::admin_shell::application::translator::{Translator, translator};
use gp247_core::admin_shell::infrastructure::handlers::auth::STATUS_FLASH;
use gp247_core::rbac::application::access::signed_in_administrator;
use gp247_core::rbac::infrastructure::handlers::common::{ListState, StateView, columns, search_texts};
use laravel::auth::Auth;
use laravel::hash::Password;
use laravel::inertia::{self, Page, props};
use laravel::prelude::*;
use serde::Serialize;

use super::common::{
    ContentDeletion, ContentListQuery, creation_store, field_errors, last_page, list_url, owner_store, page_holding,
    panel_store, posted_list, store_choices, store_filter,
};
use crate::front_admin::application::layout_blocks::{self, Author, BlockInput, LIST, NAME_MAX};
use crate::front_admin::application::layout_pages::LayoutPages;
use crate::front_admin::domain::layout::{ALL_PAGES, KINDS, POSITIONS};
use crate::front_admin::domain::problems::{FieldProblem, FieldRule};

/// Kind of a block of raw HTML.
const RAW_KIND: &str = "html";

/// A block as the form posts it.
#[laravel::input]
#[validate(authenticated)]
pub struct BlockForm {
    #[serde(default)]
    #[validate(max_length(1000))]
    name: Option<String>,
    #[serde(default)]
    #[validate(max_length(200))]
    position: Option<String>,
    #[serde(default)]
    #[validate(max_items(100))]
    page: Vec<String>,
    #[serde(default, rename = "type")]
    #[validate(max_length(20))]
    kind: Option<String>,
    #[serde(default)]
    #[validate(max_length(1_000_000))]
    text: Option<String>,
    #[serde(default)]
    #[validate(max_length(20))]
    sort: Option<String>,
    #[serde(default)]
    #[validate(max_length(10))]
    status: Option<String>,
    #[serde(default)]
    #[validate(max_length(36))]
    store_id: Option<String>,
    #[serde(default)]
    list: Option<ListState>,
    /// The administrator's own password; read by the routes that write raw HTML only.
    #[serde(default)]
    current_password: Option<Password>,
}

impl BlockForm {
    /// The service input.
    fn input(&self) -> BlockInput {
        let text = |value: &Option<String>| value.clone().unwrap_or_default();
        BlockInput {
            name: text(&self.name),
            position: text(&self.position),
            page: self.page.clone(),
            kind: text(&self.kind),
            text: text(&self.text),
            sort: text(&self.sort),
            status: text(&self.status),
        }
    }
}

/// A choice of a picker.
#[derive(Debug, Serialize)]
struct Choice {
    value: String,
    label: String,
}

/// Page types offered: every page first, then the declared ones as `token — label` (PHP).
fn page_choices(pages: &LayoutPages, labels: &Translator) -> Vec<Choice> {
    let mut choices = vec![Choice {
        value: ALL_PAGES.to_string(),
        label: format!("* — {}", labels.get("admin.layout_block_page.all", &[])),
    }];
    choices.extend(pages.pages().iter().map(|page| Choice {
        value: page.token.clone(),
        label: format!("{} — {}", page.token, labels.get(&page.label, &[])),
    }));
    choices
}

/// The screen: a page of blocks and the edit panel when `edit` names one.
///
/// # Errors
///
/// Database, container or translation failures.
///
/// AI-DLC: unit front-admin · story US-FADM-004
pub async fn index(
    Query(params): Query<ContentListQuery>,
    scope: AdminStore,
    auth: Auth<AdminUser>,
) -> laravel::Result<Page> {
    let raw_html = signed_in_administrator(&auth).await?;
    let query = params.resolve(&LIST);
    let filter = store_filter(&scope);
    let labels = translator().await?;
    let rows = layout_blocks::list(&query, &filter).await?.with_query_string();
    let editing = match params.edit() {
        Some(id) => layout_blocks::find(id, &filter).await?,
        None => None,
    };
    let store = panel_store(&scope, editing.as_ref().map(|row| row.store_id.as_str()));
    let (views, aliases, template) = match &store {
        Some(store) => {
            let blocks = layout_blocks::store_blocks(store).await?;
            (
                blocks.views,
                layout_blocks::page_aliases(store).await?,
                Some(blocks.template),
            )
        }
        None => (Vec::new(), Vec::new(), None),
    };
    // WHY: the list flags blocks that belong to another template than the one their store renders with now.
    let current = match &store {
        Some(_) => template.clone(),
        None => Some(layout_blocks::store_blocks(scope.store()).await?.template),
    };
    let pages = laravel::resolve::<LayoutPages>().await?;
    let positions: Vec<Choice> = POSITIONS
        .iter()
        .map(|(key, label)| Choice {
            value: (*key).to_string(),
            label: format!("{key} — {}", labels.get(label, &[])),
        })
        .collect();
    let (search_hint, no_result) = search_texts(&LIST, &query, &labels);
    let raw_open = editing.as_ref().is_some_and(|row| row.kind == RAW_KIND);
    let kinds: Vec<&str> = KINDS
        .into_iter()
        .filter(|kind| raw_html || raw_open || *kind != RAW_KIND)
        .collect();
    Ok(inertia::render(
        "front::layout_block/Index",
        props! {
            "rows" => rows,
            "list" => StateView::from(&query),
            "columns" => columns(&LIST, &labels),
            "searchHint" => search_hint,
            "noResult" => no_result,
            "editMissing" => params.edit().is_some() && editing.is_none(),
            "editing" => editing,
            "stores" => store_choices(&scope).await?,
            "positions" => positions,
            "pages" => page_choices(&pages, &labels),
            "kinds" => kinds,
            "rawHtml" => raw_html,
            "views" => views,
            "aliases" => aliases,
            "template" => template,
            "currentTemplate" => current,
            "limits" => props! { "name" => NAME_MAX },
        },
    ))
}

/// Adds a block of the administrator's store and opens it. Raw HTML goes through [`store_html`].
///
/// # Errors
///
/// Field errors; database failures.
///
/// AI-DLC: unit front-admin · story US-FADM-store-content-assignment
pub async fn store(
    scope: AdminStore,
    auth: Auth<AdminUser>,
    Valid(form): Valid<BlockForm>,
) -> laravel::Result<Redirect> {
    add(&scope, &form, author(&auth).await?).await
}

/// Adds a block of raw HTML, once the administrator typed their own password again.
///
/// # Errors
///
/// A missing or wrong password on `current_password`; otherwise as [`store`].
///
/// AI-DLC: unit front-admin · story US-FADM-store-content-assignment
pub async fn store_html(
    scope: AdminStore,
    auth: Auth<AdminUser>,
    Valid(form): Valid<BlockForm>,
) -> laravel::Result<Redirect> {
    add(&scope, &form, confirmed_author(&auth, &form).await?).await
}

/// Adds the block of `form`, written by `author`.
async fn add(scope: &AdminStore, form: &BlockForm, author: Author) -> laravel::Result<Redirect> {
    let labels = translator().await?;
    let store = creation_store(scope, form.store_id.as_deref(), &labels).await?;
    let id = match layout_blocks::create(&store, &form.input(), author).await? {
        Ok(id) => id,
        Err(problems) => return Err(field_errors(&problems, &labels).into()),
    };
    inertia::flash(STATUS_FLASH, labels.get("action.create_success", &[]))?;
    back_to(scope, form.list.as_ref(), id).await
}

/// Saves block `id`; the list stays on its page. New raw HTML goes through [`update_html`].
///
/// # Errors
///
/// `404` for a block outside the administrator's stores; field errors; database failures.
///
/// AI-DLC: unit front-admin · story US-FADM-store-single-owner
pub async fn update(
    Params(id): Params<String>,
    scope: AdminStore,
    auth: Auth<AdminUser>,
    Valid(form): Valid<BlockForm>,
) -> laravel::Result<Redirect> {
    change(&id, &scope, &form, author(&auth).await?).await
}

/// Saves block `id` with new raw HTML, once the administrator typed their own password again.
///
/// # Errors
///
/// A missing or wrong password on `current_password`; otherwise as [`update`].
///
/// AI-DLC: unit front-admin · story US-FADM-store-single-owner
pub async fn update_html(
    Params(id): Params<String>,
    scope: AdminStore,
    auth: Auth<AdminUser>,
    Valid(form): Valid<BlockForm>,
) -> laravel::Result<Redirect> {
    change(&id, &scope, &form, confirmed_author(&auth, &form).await?).await
}

/// Saves block `id` as `form` says, written by `author`.
async fn change(id: &str, scope: &AdminStore, form: &BlockForm, author: Author) -> laravel::Result<Redirect> {
    let labels = translator().await?;
    let Some(current) = layout_blocks::find(id, &store_filter(scope)).await? else {
        return Err(laravel::abort(404));
    };
    let store = owner_store(&current.store_id)?;
    if let Err(problems) = layout_blocks::update(&current, &store, &form.input(), author).await? {
        return Err(field_errors(&problems, &labels).into());
    }
    inertia::flash(STATUS_FLASH, labels.get("action.update_success", &[]))?;
    back_to(scope, form.list.as_ref(), current.id).await
}

/// Who posts a form that asked for no password.
async fn author(auth: &Auth<AdminUser>) -> laravel::Result<Author> {
    Ok(if signed_in_administrator(auth).await? {
        Author::Administrator
    } else {
        Author::Staff
    })
}

/// Who posts `form` with a password: an administrator only with the right one. Staff write no raw HTML with any password,
/// so theirs is not looked at.
async fn confirmed_author(auth: &Auth<AdminUser>, form: &BlockForm) -> laravel::Result<Author> {
    if author(auth).await? == Author::Staff {
        return Ok(Author::Staff);
    }
    // WHY not the `current_password` rule: the form is shared with the routes that ask for none, and the rule lets a blank
    // answer through where the field is optional.
    let rule = match (&form.current_password, auth.user().await?) {
        (None, _) => FieldRule::OwnPasswordNeeded,
        (Some(password), Some(user)) if password_matches(password, Some(&user.password)).await => {
            return Ok(Author::ConfirmedAdministrator);
        }
        _ => FieldRule::OwnPasswordWrong,
    };
    let problem = FieldProblem {
        field: "current_password".to_owned(),
        rule,
    };
    Err(field_errors(&[problem], &translator().await?).into())
}

/// Deletes the selected blocks the administrator may touch.
///
/// # Errors
///
/// Database or translation failures.
///
/// AI-DLC: unit front-admin · story US-FADM-004
pub async fn destroy(scope: AdminStore, Valid(form): Valid<ContentDeletion>) -> laravel::Result<Redirect> {
    let labels = translator().await?;
    let filter = store_filter(&scope);
    let deleted = layout_blocks::delete(&form.ids, &filter).await?;
    inertia::flash(
        STATUS_FLASH,
        labels.get("admin.config.deleted_rows", &[("count", &deleted.to_string())]),
    )?;
    let mut query = posted_list(&LIST, form.list.as_ref());
    query.page = query
        .page
        .min(last_page(layout_blocks::count(&query, &filter).await?, &query));
    let edit = match form.edit.clone().filter(|id| !form.ids.contains(id)) {
        Some(id) => layout_blocks::find(&id, &filter).await?.map(|row| row.id),
        None => None,
    };
    Ok(Redirect::to(list_url(&route!(index)?, &query, edit)))
}

/// Redirects to the list page holding block `id`, with the block open.
async fn back_to(scope: &AdminStore, state: Option<&ListState>, id: String) -> laravel::Result<Redirect> {
    let filter = store_filter(scope);
    let mut query = posted_list(&LIST, state);
    let mut ids = layout_blocks::listed_ids(&query, &filter).await?;
    if !ids.contains(&id) {
        query.keyword = None;
        ids = layout_blocks::listed_ids(&query, &filter).await?;
    }
    query.page = page_holding(&ids, &query, &id);
    Ok(Redirect::to(list_url(&route!(index)?, &query, Some(id))))
}
