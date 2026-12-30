//! Product form screen (`shop::catalog/ProductForm`, US-SADM-001): create a single product, combo or group, or edit
//! one; the props carry the switches of the shop configuration so the form shows exactly the fields the server
//! checks and writes (ADR-shop-admin-product-field-gates).
// @aidlc-unit shop-admin
// @aidlc-story US-SADM-001
// @aidlc-story US-SADM-product-field-config-scope
// @aidlc-story US-SADM-money-input-currency-hint
// @aidlc-story US-SADM-product-tag-input
// @aidlc-story US-SADM-product-attribute-slug
// @aidlc-adr ADR-shop-admin-catalog-screen-composition

use gp247_front::seo::infrastructure::panel::SeoPanelForm;
use std::collections::BTreeMap;

use gp247_core::admin_shell::application::store_scoped::AdminStore;
use gp247_core::admin_shell::application::translator::translator;
use gp247_core::admin_shell::infrastructure::handlers::auth::STATUS_FLASH;
use gp247_core::admin_shell::infrastructure::models::AdminUser;
use gp247_core::compat_foundation::infrastructure::translations::current_locale;
use gp247_core::kernel::StoreId;
use laravel::auth::Authenticated;
use laravel::inertia::{self, Page, props};
use laravel::prelude::*;

use super::common::{
    PRODUCT_LABELS, create_context, field_errors, labels_of, owner_context, store_choices, submitted_custom_fields,
};
use crate::compat_foundation::application::currency::base_currency_code;
use crate::shop_admin::application::gates::product_gates;
use crate::shop_admin::application::hooks::registered_hooks;
use crate::shop_admin::application::product::read::{self, ProductDetail};
use crate::shop_admin::application::product::{
    CONTENT_MAX, ComponentInput, DESCRIPTION_MAX, KEYWORD_MAX, NAME_MAX, PATH_MAX, ProductInput, ProductText,
    PromotionInput, SKU_MAX, VariantInput, write,
};
use crate::shop_admin::application::records::active_languages;
use crate::shop_admin::application::{attribute_group, category, product_tag};
use crate::shop_admin::domain::field_gates::TAX_KEY;
use crate::shop_admin::domain::text::ALIAS_LIMIT;

/// Texts of a product in one language, as posted.
#[laravel::input]
pub struct ProductTextForm {
    #[serde(default)]
    #[validate(max_length(1000))]
    name: Option<String>,
    #[serde(default)]
    #[validate(max_length(1000))]
    keyword: Option<String>,
    #[serde(default)]
    #[validate(max_length(2000))]
    description: Option<String>,
    #[serde(default)]
    #[validate(max_length(200000))]
    content: Option<String>,
}

/// A variant as posted.
#[laravel::input]
pub struct VariantForm {
    #[serde(default)]
    #[validate(max_length(20))]
    attribute_group_id: Option<String>,
    #[serde(default)]
    #[validate(max_length(1000))]
    name: Option<String>,
    #[serde(default)]
    #[validate(max_length(30))]
    add_price: Option<String>,
    #[serde(default)]
    #[validate(max_length(1000))]
    slug: Option<String>,
    #[serde(default)]
    #[validate(max_length(20))]
    sort: Option<String>,
}

/// A combo component or group member as posted.
#[laravel::input]
pub struct ComponentForm {
    #[serde(default)]
    #[validate(max_length(36))]
    product_id: Option<String>,
    #[serde(default)]
    #[validate(max_length(30))]
    quantity: Option<String>,
}

/// The promotion as posted.
#[laravel::input]
pub struct PromotionForm {
    #[serde(default)]
    #[validate(max_length(30))]
    price: Option<String>,
    #[serde(default)]
    #[validate(max_length(30))]
    date_start: Option<String>,
    #[serde(default)]
    #[validate(max_length(30))]
    date_end: Option<String>,
}

/// A product as the form posts it.
#[laravel::input]
#[validate(authenticated)]
pub struct ProductForm {
    #[serde(default)]
    #[validate(max_length(5))]
    kind: Option<String>,
    #[serde(default)]
    #[validate(max_length(200))]
    sku: Option<String>,
    #[serde(default)]
    #[validate(max_length(500))]
    alias: Option<String>,
    #[serde(default)]
    #[validate(max_length(1000))]
    image: Option<String>,
    #[serde(default)]
    #[validate(max_length(36))]
    brand_id: Option<String>,
    #[serde(default)]
    #[validate(max_length(36))]
    supplier_id: Option<String>,
    #[serde(default)]
    #[validate(max_length(50))]
    tax_id: Option<String>,
    #[serde(default)]
    #[validate(max_length(50))]
    product_type: Option<String>,
    #[serde(default)]
    #[validate(max_length(1000))]
    download_path: Option<String>,
    #[serde(default)]
    #[validate(max_length(30))]
    price: Option<String>,
    #[serde(default)]
    #[validate(max_length(30))]
    cost: Option<String>,
    #[serde(default)]
    #[validate(max_length(30))]
    stock: Option<String>,
    #[serde(default)]
    #[validate(max_length(30))]
    stock_seen: Option<String>,
    #[serde(default)]
    #[validate(max_length(30))]
    minimum: Option<String>,
    #[serde(default)]
    #[validate(max_length(1000))]
    weight_class: Option<String>,
    #[serde(default)]
    #[validate(max_length(30))]
    weight: Option<String>,
    #[serde(default)]
    #[validate(max_length(1000))]
    length_class: Option<String>,
    #[serde(default)]
    #[validate(max_length(30))]
    length: Option<String>,
    #[serde(default)]
    #[validate(max_length(30))]
    width: Option<String>,
    #[serde(default)]
    #[validate(max_length(30))]
    height: Option<String>,
    #[serde(default)]
    #[validate(max_length(10))]
    status: Option<String>,
    #[serde(default)]
    #[validate(max_length(10))]
    approve: Option<String>,
    #[serde(default)]
    #[validate(max_length(20))]
    sort: Option<String>,
    #[serde(default)]
    #[validate(max_length(30))]
    date_available: Option<String>,
    #[serde(default)]
    #[validate(max_items(200))]
    categories: Vec<Option<String>>,
    #[serde(default)]
    #[validate(max_items(20))]
    descriptions: BTreeMap<String, ProductTextForm>,
    #[serde(default)]
    #[validate(max_items(200))]
    images: Vec<Option<String>>,
    #[serde(default)]
    #[validate(max_items(200))]
    variants: Vec<VariantForm>,
    #[serde(default)]
    #[validate(max_items(200))]
    build: Vec<ComponentForm>,
    #[serde(default)]
    #[validate(max_items(200))]
    group: Vec<ComponentForm>,
    #[serde(default)]
    #[validate(max_length(10))]
    promotion_use: Option<String>,
    #[serde(default)]
    promotion: Option<PromotionForm>,
    #[serde(default)]
    #[validate(max_length(5000))]
    tags: Option<String>,
    #[serde(default)]
    seo: Option<SeoPanelForm>,
    #[serde(default)]
    #[validate(max_items(100), each(max_length(70000)))]
    custom_fields: BTreeMap<String, Option<String>>,
    // WHY: checkbox fields post the ticked values as a list; the form engine has no "text or list" field type.
    #[serde(default)]
    #[validate(max_items(100))]
    custom_field_lists: BTreeMap<String, Vec<String>>,
    #[serde(default)]
    #[validate(max_length(36))]
    store_id: Option<String>,
}

/// Text of an optional field.
fn text(value: &Option<String>) -> String {
    value.clone().unwrap_or_default()
}

impl ProductForm {
    /// The service input.
    fn input(&self) -> ProductInput {
        let promotion_on = matches!(text(&self.promotion_use).trim(), "1" | "true" | "on");
        ProductInput {
            kind: text(&self.kind),
            sku: text(&self.sku),
            alias: text(&self.alias),
            image: text(&self.image),
            brand_id: text(&self.brand_id),
            supplier_id: text(&self.supplier_id),
            tax_id: text(&self.tax_id),
            product_type: text(&self.product_type),
            download_path: text(&self.download_path),
            price: text(&self.price),
            cost: text(&self.cost),
            stock: text(&self.stock),
            stock_seen: text(&self.stock_seen),
            minimum: text(&self.minimum),
            weight_class: text(&self.weight_class),
            weight: text(&self.weight),
            length_class: text(&self.length_class),
            length: text(&self.length),
            width: text(&self.width),
            height: text(&self.height),
            status: text(&self.status),
            approve: text(&self.approve),
            sort: text(&self.sort),
            date_available: text(&self.date_available),
            categories: self.categories.iter().map(text).collect(),
            descriptions: self
                .descriptions
                .iter()
                .map(|(lang, form)| {
                    (
                        lang.clone(),
                        ProductText {
                            lang: lang.clone(),
                            name: text(&form.name),
                            keyword: text(&form.keyword),
                            description: text(&form.description),
                            content: text(&form.content),
                        },
                    )
                })
                .collect(),
            images: self.images.iter().map(text).collect(),
            variants: self
                .variants
                .iter()
                .map(|row| VariantInput {
                    attribute_group_id: text(&row.attribute_group_id),
                    name: text(&row.name),
                    add_price: text(&row.add_price),
                    slug: text(&row.slug),
                    sort: text(&row.sort),
                })
                .collect(),
            build: self.build.iter().map(component).collect(),
            group: self.group.iter().map(component).collect(),
            promotion: self
                .promotion
                .as_ref()
                .filter(|_| promotion_on)
                .map(|form| PromotionInput {
                    price: text(&form.price),
                    date_start: text(&form.date_start),
                    date_end: text(&form.date_end),
                }),
            tags: text(&self.tags),
            seo: self.seo.as_ref().map(SeoPanelForm::input),
            custom_fields: submitted_custom_fields(self.custom_fields.clone(), self.custom_field_lists.clone()),
        }
    }
}

/// A component as the service reads it.
fn component(row: &ComponentForm) -> ComponentInput {
    ComponentInput {
        product_id: text(&row.product_id),
        quantity: text(&row.quantity),
    }
}

/// Store a new product goes to, as the create page was opened.
#[laravel::query]
pub struct CreateQuery {
    store: Option<String>,
}

/// Renders the form of `product` (or a new product of `kind`) for `store`.
async fn render(
    scope: &AdminStore,
    store: StoreId,
    kind: &str,
    product: Option<ProductDetail>,
) -> laravel::Result<Page> {
    let locale = current_locale();
    let labels = gp247_core::admin_shell::application::translator::translator().await?;
    let gates = product_gates(&store).await?;
    let store_text = store.as_str();
    let reference = registered_hooks().await?.reference_store(&store).await;
    let reference = reference.as_str();
    let (brands, suppliers, taxes) = read::reference_choices(reference).await?;
    let custom_field_views = gp247_core::admin_shell::application::custom_fields::form(
        crate::shop_admin::application::product::TABLE,
        product.as_ref().map(|product| product.fields.id.as_str()),
        &labels,
    )
    .await?;
    let tax_mode =
        laravel::resolve::<gp247_core::compat_foundation::infrastructure::runtime_config::CoreConfigRepository>()
            .await?
            .get(&StoreId::global(), TAX_KEY)
            .await?
            .unwrap_or_else(|| "auto".into());
    Ok(inertia::render(
        "shop::catalog/ProductForm",
        props! {
            "seo" => crate::seo::hooks::panel("product", product.as_ref().map(|detail| detail.fields.id.as_str())).await?,
            "product" => product,
            "labels" => labels_of(&PRODUCT_LABELS, &labels),
            "kind" => kind,
            "storeId" => store_text,
            "stores" => store_choices(scope).await?,
            "gates" => gates.view(),
            "languages" => active_languages().await?,
            "categories" => category::choices(Some(reference), locale.as_str()).await?,
            "brands" => brands,
            "suppliers" => suppliers,
            "taxes" => taxes,
            "taxMode" => tax_mode,
            "attributeGroups" => attribute_group::of_store(reference).await?,
            "slugSuggestions" => read::slug_suggestions(reference).await?,
            "tags" => product_tag::active_names().await?,
            "customFields" => custom_field_views,
            "baseCurrency" => base_currency_code().await?,
            "limits" => props! {
                "sku" => SKU_MAX, "alias" => ALIAS_LIMIT, "name" => NAME_MAX, "keyword" => KEYWORD_MAX,
                "description" => DESCRIPTION_MAX, "content" => CONTENT_MAX, "path" => PATH_MAX,
            },
        },
    ))
}

/// Store the create page works on: the scope's store, or the existing store the root administrator chose.
async fn creation_store(scope: &AdminStore, chosen: Option<&str>) -> laravel::Result<StoreId> {
    if !scope.picker_visible() {
        return Ok(scope.store().clone());
    }
    let Some(chosen) = chosen.and_then(|store| StoreId::parse(store).ok()) else {
        return Ok(scope.store().clone());
    };
    let id = chosen.as_str().to_string();
    let exists = laravel::db::query!("SELECT 1 FROM gp247_admin_store WHERE id = {id}")
        .scalar::<i32>()
        .await?
        .is_some();
    Ok(if exists { chosen } else { scope.store().clone() })
}

/// New single product.
///
/// # Errors
///
/// Database or configuration failures.
///
/// AI-DLC: unit shop-admin · story US-SADM-001
pub async fn create(Query(params): Query<CreateQuery>, scope: AdminStore) -> laravel::Result<Page> {
    let store = creation_store(&scope, params.store.as_deref()).await?;
    render(&scope, store, "0", None).await
}

/// New combo.
///
/// # Errors
///
/// Database or configuration failures.
///
/// AI-DLC: unit shop-admin · story US-SADM-001
pub async fn create_build(Query(params): Query<CreateQuery>, scope: AdminStore) -> laravel::Result<Page> {
    let store = creation_store(&scope, params.store.as_deref()).await?;
    render(&scope, store, "1", None).await
}

/// New group.
///
/// # Errors
///
/// Database or configuration failures.
///
/// AI-DLC: unit shop-admin · story US-SADM-001
pub async fn create_group(Query(params): Query<CreateQuery>, scope: AdminStore) -> laravel::Result<Page> {
    let store = creation_store(&scope, params.store.as_deref()).await?;
    render(&scope, store, "2", None).await
}

/// Edit product `id`.
///
/// # Errors
///
/// `404` for a product outside the administrator's stores; database failures.
///
/// AI-DLC: unit shop-admin · story US-SADM-001
pub async fn edit(Params(id): Params<String>, scope: AdminStore) -> laravel::Result<Page> {
    let filter = scope.record_filter().cloned();
    let Some(product) = read::find(&id, &filter).await? else {
        return Err(laravel::abort(404));
    };
    let store = StoreId::parse(&product.fields.store_id).unwrap_or_else(|_| scope.store().clone());
    let kind = product.fields.kind.clone();
    render(&scope, store, &kind, Some(product)).await
}

/// Creates a product and opens it in the form.
///
/// # Errors
///
/// Field errors; database failures.
///
/// AI-DLC: unit shop-admin · story US-SADM-001
pub async fn store(
    Authenticated(user): Authenticated<AdminUser>,
    scope: AdminStore,
    Valid(form): Valid<ProductForm>,
) -> laravel::Result<Redirect> {
    let labels = translator().await?;
    let context = create_context(&user, &scope, form.store_id.as_deref(), &labels).await?;
    let id = match write::save(&context, None, &form.input()).await? {
        Ok(id) => id,
        Err(problems) => return Err(field_errors(&problems, &labels).into()),
    };
    inertia::flash(STATUS_FLASH, labels.get("action.create_success", &[]))?;
    Ok(Redirect::to(route!(edit, &id)?))
}

/// Saves product `id` and stays on its form.
///
/// # Errors
///
/// `404` for a product outside the administrator's stores; field errors; database failures.
///
/// AI-DLC: unit shop-admin · story US-SADM-001
pub async fn update(
    Params(id): Params<String>,
    Authenticated(user): Authenticated<AdminUser>,
    scope: AdminStore,
    Valid(form): Valid<ProductForm>,
) -> laravel::Result<Redirect> {
    let labels = translator().await?;
    let Some(current) = read::find_row(&id, &scope.record_filter().cloned(), "").await? else {
        return Err(laravel::abort(404));
    };
    let context = owner_context(&user, &scope, &current.store_id);
    if let Err(problems) = write::save(&context, Some(&id), &form.input()).await? {
        return Err(field_errors(&problems, &labels).into());
    }
    inertia::flash(STATUS_FLASH, labels.get("action.update_success", &[]))?;
    Ok(Redirect::to(route!(edit, &id)?))
}
