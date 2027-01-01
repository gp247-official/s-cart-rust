//! Storefront forms whose fields the shop's settings decide: reading what was posted, showing a refused form again and
//! describing the fields to the template (`fields`, `address_block`, `customFields` of the data map).
// @aidlc-unit storefront
// @aidlc-story US-LW-checkout-city-district
// @aidlc-story US-storefront-jinja-rendering-contract
// @aidlc-adr ADR-storefront-checkout-draft-and-steps

use std::collections::BTreeMap;

use gp247_core::admin_shell::application::custom_fields;
use gp247_core::admin_shell::application::translator::{Translator, translator};
use gp247_core::admin_shell::domain::custom_field::Submitted;
use gp247_core::kernel::{Locale, StoreId};
use gp247_front::frontend_template_dev::domain::form_state::FormState;
use laravel::hash::Password;
use laravel::prelude::*;
use serde_json::{Map, Value, json};

use crate::shop_address::application::context::AddressContext;
use crate::shop_address::application::service::field_set;
use crate::shop_address::domain::field::Context;
use crate::shop_address::domain::resolution::AddressInput;
use crate::shop_address::domain::resolution::AddressMeta;
use crate::shop_address::infrastructure::block::{BlockInput, build};
use crate::shop_admin::application::customer::{ADDRESS_COLUMNS, TABLE};
use crate::shop_admin::domain::customer_fields::{CustomerFieldSet, CustomerInput, FieldState};
use crate::shop_admin::domain::problems::CatalogProblem;
use crate::shop_admin::infrastructure::handlers::common::rule_message;

/// Name of the group the custom fields are posted under.
const CUSTOM_FIELDS: &str = "custom_fields";
/// Prefix of the address problems of the write services.
const ADDRESS_PREFIX: &str = "address.";

/// What a form posted: field => text (blank when absent).
///
/// AI-DLC: unit storefront · story US-storefront-interaction-endpoints
pub struct Posted(Map<String, Value>);

impl std::fmt::Debug for Posted {
    /// Prints no field: they are personal data or secrets.
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.debug_struct("Posted").finish_non_exhaustive()
    }
}

/// Text of a posted value. The zero character, which no keyboard types and the database refuses, is dropped.
fn text_of(value: &Value) -> String {
    match value {
        Value::String(text) => text.replace('\0', ""),
        Value::Number(number) => number.to_string(),
        Value::Bool(on) => i32::from(*on).to_string(),
        _ => String::new(),
    }
}

/// Text of a custom field value: ticked boxes as the store keeps them, joined by commas.
fn joined(value: &Value) -> String {
    match value {
        Value::Array(items) => items
            .iter()
            .map(text_of)
            .filter(|item| !item.is_empty())
            .collect::<Vec<_>>()
            .join(","),
        other => text_of(other),
    }
}

impl Posted {
    /// The form of `request`.
    ///
    /// # Errors
    ///
    /// `422` for a body that is not a form.
    pub fn read(request: &Request) -> laravel::Result<Self> {
        Ok(Self(request.parse::<Map<String, Value>>()?))
    }

    /// Text of `field`, blank when absent or not a text.
    pub fn text(&self, field: &str) -> String {
        self.0.get(field).map(text_of).unwrap_or_default()
    }

    /// Text of `field`; when it was not sent, its `stored` value, unless the field is `required` and must be.
    pub fn over(&self, field: &str, required: bool, stored: Option<&str>) -> String {
        if self.0.contains_key(field) || required {
            self.text(field)
        } else {
            stored.unwrap_or_default().to_owned()
        }
    }

    /// The form with `stored` under every field that was not sent.
    pub fn over_all(mut self, stored: BTreeMap<String, String>) -> Self {
        for (field, value) in stored {
            self.0.entry(field).or_insert(Value::String(value));
        }
        self
    }

    /// Whether the box `field` was ticked.
    pub fn ticked(&self, field: &str) -> bool {
        !matches!(self.text(field).as_str(), "" | "0" | "false" | "off")
    }

    /// The password typed in `field`, exactly as typed.
    pub fn password(&self, field: &str) -> Password {
        Password::from(self.text(field).as_str())
    }

    /// The address block: the known columns and the codes picked from a provider's list.
    pub fn address(&self) -> AddressInput {
        ADDRESS_COLUMNS
            .iter()
            .flat_map(|column| [(*column).to_string(), format!("{column}_code")])
            .filter(|name| self.0.contains_key(name))
            .map(|name| {
                let text = self.text(&name);
                (name, text)
            })
            .collect()
    }

    /// The profile fields; the switch and the group are never read from a customer's form.
    pub fn profile(&self) -> CustomerInput {
        CustomerInput {
            first_name: self.text("first_name"),
            last_name: self.text("last_name"),
            first_name_kana: self.text("first_name_kana"),
            last_name_kana: self.text("last_name_kana"),
            email: self.text("email"),
            phone: self.text("phone"),
            company: self.text("company"),
            birthday: self.text("birthday"),
            sex: self.text("sex"),
            group: String::new(),
            status: "1".into(),
        }
    }

    /// Fields holding a list or an object where one value belongs; custom fields, sent under `group`, may be lists.
    pub fn not_single(&self, group: &str) -> Vec<String> {
        let nested = |value: &Value| value.is_array() || value.is_object();
        let mut wrong = Vec::new();
        for (field, value) in &self.0 {
            match value {
                Value::Object(values) if field == group => {
                    wrong.extend(values.iter().filter_map(|(code, value)| {
                        let bad = match value {
                            Value::Array(items) => items.iter().any(nested),
                            value => value.is_object(),
                        };
                        bad.then(|| format!("{group}.{code}"))
                    }));
                }
                Value::Null => {}
                value if field == group || nested(value) => wrong.push(field.clone()),
                _ => {}
            }
        }
        wrong
    }

    /// The custom field values.
    pub fn custom_fields(&self) -> BTreeMap<String, Submitted> {
        self.custom_fields_in(CUSTOM_FIELDS)
    }

    /// The custom field values sent under `group`.
    pub fn custom_fields_in(&self, group: &str) -> BTreeMap<String, Submitted> {
        let Some(Value::Object(values)) = self.0.get(group) else {
            return BTreeMap::new();
        };
        values
            .iter()
            .map(|(code, value)| {
                let submitted = match value {
                    // WHY: the form sends a blank beside the boxes, so that none ticked is still an answer.
                    Value::Array(items) => {
                        Submitted::Many(items.iter().map(text_of).filter(|item| !item.is_empty()).collect())
                    }
                    other => Submitted::One(text_of(other)),
                };
                (code.clone(), submitted)
            })
            .collect()
    }

    /// The form to show again: what was typed, without secrets — the custom fields holding a password among them.
    ///
    /// # Errors
    ///
    /// Database failures.
    pub async fn typed(&self) -> laravel::Result<FormState> {
        let secrets: Vec<String> = if self.0.contains_key(CUSTOM_FIELDS) {
            let texts = translator().await?;
            custom_fields::form(TABLE, None, &texts)
                .await?
                .into_iter()
                .filter(|view| view.password_set.is_some())
                .map(|view| view.code)
                .collect()
        } else {
            Vec::new()
        };
        Ok(self.shown(&secrets))
    }

    /// What was typed, without the custom fields `secrets`.
    fn shown(&self, secrets: &[String]) -> FormState {
        let mut typed: Vec<(String, String)> = self
            .0
            .iter()
            .filter(|(_, value)| !value.is_object() && !value.is_array())
            .map(|(field, value)| (field.clone(), text_of(value)))
            .collect();
        if let Some(Value::Object(values)) = self.0.get(CUSTOM_FIELDS) {
            typed.extend(
                values
                    .iter()
                    .filter(|(code, _)| !secrets.contains(code))
                    .map(|(code, value)| (format!("{CUSTOM_FIELDS}.{code}"), joined(value))),
            );
        }
        FormState::typed(typed)
    }

    /// The form to show again with the messages of `problems`.
    ///
    /// # Errors
    ///
    /// Container failures.
    pub async fn refused(&self, problems: &[CatalogProblem]) -> laravel::Result<FormState> {
        let texts = translator().await?;
        let mut form = self.typed().await?;
        for problem in problems {
            form.refuse(problem.field.clone(), rule_message(&problem.rule, &texts));
        }
        Ok(form)
    }
}

/// One profile field as the template prints it.
fn field(name: &str, label: String, kind: &str, state: FieldState, value: String, options: &[(&str, String)]) -> Value {
    json!({
        "name": name,
        "label": label,
        "type": kind,
        "required": state.required,
        "value": value,
        "options": options.iter().map(|(value, label)| json!({ "value": value, "label": label })).collect::<Vec<_>>(),
    })
}

/// The profile fields `set` shows, with what was typed, else the stored value.
///
/// AI-DLC: unit storefront · story US-LW-checkout-city-district
pub fn profile_fields(
    set: &CustomerFieldSet,
    form: &FormState,
    stored: &BTreeMap<&str, String>,
    texts: &Translator,
) -> Vec<Value> {
    let always = FieldState {
        show: true,
        required: true,
    };
    let optional_kana = set.name_kana;
    let shown = [
        ("first_name", "text", always),
        ("last_name", "text", set.last_name),
        ("first_name_kana", "text", optional_kana),
        ("last_name_kana", "text", optional_kana),
        ("email", "email", set.email),
        ("phone", "tel", set.phone),
        ("company", "text", set.company),
        ("birthday", "date", set.birthday),
        ("sex", "select", set.sex),
    ];
    shown
        .into_iter()
        .filter(|(_, _, state)| state.show)
        .map(|(name, kind, state)| {
            let value = form
                .old
                .get(name)
                .cloned()
                .or_else(|| stored.get(name).cloned())
                .unwrap_or_default();
            let options = if name == "sex" {
                vec![
                    ("1", texts.get("customer.sex_men", &[])),
                    ("0", texts.get("customer.sex_women", &[])),
                ]
            } else {
                Vec::new()
            };
            field(
                name,
                texts.get(&format!("customer.{name}"), &[]),
                kind,
                state,
                value,
                &options,
            )
        })
        .collect()
}

/// The custom fields customers fill in, with what was typed, else the stored values of `customer`.
///
/// # Errors
///
/// Database failures.
///
/// AI-DLC: unit storefront · story US-LW-checkout-city-district
pub async fn custom_field_views(
    customer: Option<&str>,
    form: &FormState,
    texts: &Translator,
) -> laravel::Result<Vec<Value>> {
    let mut views = Vec::new();
    for mut view in custom_fields::form(TABLE, customer, texts).await? {
        if let Some(typed) = form.old.get(&format!("{CUSTOM_FIELDS}.{}", view.code)) {
            view.value = typed.clone();
        }
        let mut view = serde_json::to_value(&view)?;
        if let Some(code) = view["code"].as_str().map(str::to_string) {
            view["name"] = json!(format!("{CUSTOM_FIELDS}[{code}]"));
            view["errors"] = json!(form.errors.get(&format!("{CUSTOM_FIELDS}.{code}")));
        }
        views.push(view);
    }
    Ok(views)
}

/// The address block of a form (`address_block` of the data map): what was typed, else `stored`.
///
/// # Errors
///
/// Database failures.
///
/// AI-DLC: unit storefront · story US-LW-checkout-city-district
pub async fn address_block(
    store: &StoreId,
    locale: &Locale,
    purpose: Context,
    form: &FormState,
    stored: &BTreeMap<String, String>,
    meta: Option<&str>,
    area: &str,
) -> laravel::Result<Value> {
    let typed: BTreeMap<String, String> = ADDRESS_COLUMNS
        .iter()
        .filter_map(|column| {
            form.old
                .get(*column)
                .map(|value| ((*column).to_string(), value.clone()))
        })
        .collect();
    let values = if typed.is_empty() { stored } else { &typed };
    let context = AddressContext::load(store, locale.clone()).await?;
    let country = values
        .get("country")
        .map(String::as_str)
        .filter(|country| !country.trim().is_empty());
    let set = field_set(&context, country, purpose).await?;
    let errors: BTreeMap<String, String> = form
        .errors
        .iter()
        .filter_map(|(field, messages)| {
            let name = field.strip_prefix(ADDRESS_PREFIX)?;
            Some((name.to_string(), messages.first().cloned()?))
        })
        .collect();
    let meta = meta.filter(|_| typed.is_empty()).and_then(AddressMeta::from_json);
    let mut block = build(
        &context,
        &BlockInput {
            set: &set,
            values,
            meta: meta.as_ref(),
            errors: &errors,
            area,
        },
    )
    .await?;
    for column in ADDRESS_COLUMNS {
        if let Some(code) = form.old.get(&format!("{column}_code")).filter(|code| !code.is_empty()) {
            block["codes"][column] = json!(code);
        }
    }
    Ok(block)
}
