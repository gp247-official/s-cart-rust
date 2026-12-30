//! Address fields of every form: their order, contexts, validation rules and the resolved field set.
// @aidlc-unit shop-address
// @aidlc-story US-shop-address-unified-field-rules
// @aidlc-adr ADR-shop-address-capability-provider-contract

use std::collections::BTreeMap;

use serde::Serialize;

/// Display order when no provider serves the country (S-Cart PHP `AddressForm::FIELD_ORDER`).
pub const FIELD_ORDER: [&str; 8] = [
    "city", "district", "ward", "address1", "address2", "address3", "country", "postcode",
];

/// Fields a provider component may feed (`country` picks the provider instead).
pub const MAPPABLE_FIELDS: [&str; 7] = [
    "postcode", "city", "district", "ward", "address1", "address2", "address3",
];

/// Longest component code accepted from a form.
pub const CODE_MAX: usize = 64;

/// Longest name passed to a provider (the column size).
pub const NAME_MAX: usize = 100;

/// Longest value of a text address field.
pub const TEXT_MAX: usize = 100;

/// Shortest postcode.
pub const POSTCODE_MIN: usize = 5;

/// Shortest country value.
pub const COUNTRY_MIN: usize = 2;

/// Form an address is entered in.
///
/// AI-DLC: unit shop-address · story US-shop-address-unified-field-rules
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Context {
    /// Storefront checkout.
    Checkout,
    /// Storefront registration.
    CustomerInsert,
    /// Storefront account details.
    CustomerEdit,
    /// Storefront address book.
    AddressBook,
    /// Admin customer screen.
    AdminCustomer,
    /// Admin order screens.
    AdminOrder,
    /// Commerce API.
    Api,
}

impl Context {
    /// Every context.
    pub const ALL: [Context; 7] = [
        Context::Checkout,
        Context::CustomerInsert,
        Context::CustomerEdit,
        Context::AddressBook,
        Context::AdminCustomer,
        Context::AdminOrder,
        Context::Api,
    ];

    /// Wire name.
    pub fn as_str(self) -> &'static str {
        match self {
            Context::Checkout => "checkout",
            Context::CustomerInsert => "customer_insert",
            Context::CustomerEdit => "customer_edit",
            Context::AddressBook => "address_book",
            Context::AdminCustomer => "admin_customer",
            Context::AdminOrder => "admin_order",
            Context::Api => "api",
        }
    }

    /// The context named `name`.
    pub fn parse(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|c| c.as_str() == name)
    }

    /// Language group of the default field labels.
    pub fn label_group(self) -> &'static str {
        match self {
            Context::Checkout | Context::Api => "cart",
            Context::AdminOrder => "order",
            _ => "customer",
        }
    }

    /// Whether the form always carries the main address line.
    pub fn always_shows_address1(self) -> bool {
        matches!(
            self,
            Context::CustomerInsert | Context::CustomerEdit | Context::AddressBook | Context::AdminCustomer
        )
    }
}

/// How a field is entered.
///
/// AI-DLC: unit shop-address · story US-shop-address-dependent-select
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum InputKind {
    /// Free text.
    Text,
    /// Picked from the provider's list.
    Select,
    /// A key looked up by the provider (postcode).
    Lookup,
}

/// What a field's value must satisfy.
///
/// AI-DLC: unit shop-address · story US-shop-address-unified-field-rules
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum RuleKind {
    /// A string of at most `max` characters.
    Text {
        /// Longest value.
        max: usize,
    },
    /// At least `min` characters.
    Postcode {
        /// Shortest value.
        min: usize,
    },
    /// A country code of the shop.
    Country {
        /// Shortest value.
        min: usize,
        /// Accepted codes.
        codes: Vec<String>,
    },
}

/// Why a value breaks its rule.
///
/// AI-DLC: unit shop-address · story US-shop-address-unified-field-rules
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RuleViolation {
    /// Missing while required.
    Required,
    /// Longer than allowed.
    TooLong {
        /// Longest value.
        max: usize,
    },
    /// Shorter than allowed.
    TooShort {
        /// Shortest value.
        min: usize,
    },
    /// Not among the accepted values.
    NotAccepted,
}

/// The rule of one field.
///
/// AI-DLC: unit shop-address · story US-shop-address-unified-field-rules
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct FieldRule {
    /// Whether a value is required.
    pub required: bool,
    /// Value constraint.
    #[serde(flatten)]
    pub kind: RuleKind,
}

impl FieldRule {
    /// The rule of field `name` (S-Cart PHP `AddressForm::rule`).
    pub fn for_field(name: &str, required: bool, country_codes: &[String]) -> Self {
        let kind = match name {
            "country" => RuleKind::Country {
                min: COUNTRY_MIN,
                codes: country_codes.to_vec(),
            },
            "postcode" => RuleKind::Postcode { min: POSTCODE_MIN },
            _ => RuleKind::Text { max: TEXT_MAX },
        };
        Self { required, kind }
    }

    /// Checks `value` (trimmed; empty means missing).
    ///
    /// # Errors
    ///
    /// The broken constraint.
    pub fn check(&self, value: Option<&str>) -> Result<(), RuleViolation> {
        let value = value.map(str::trim).unwrap_or_default();
        if value.is_empty() {
            return if self.required {
                Err(RuleViolation::Required)
            } else {
                Ok(())
            };
        }
        let length = value.chars().count();
        match &self.kind {
            RuleKind::Text { max } if length > *max => Err(RuleViolation::TooLong { max: *max }),
            RuleKind::Postcode { min } if length < *min => Err(RuleViolation::TooShort { min: *min }),
            RuleKind::Country { min, .. } if length < *min => Err(RuleViolation::TooShort { min: *min }),
            RuleKind::Country { codes, .. } if !codes.iter().any(|c| c == value) => Err(RuleViolation::NotAccepted),
            _ => Ok(()),
        }
    }
}

/// One address field as a form shows it.
///
/// AI-DLC: unit shop-address · story US-shop-address-unified-field-rules
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct AddressField {
    /// Column name (`city`, `ward`…).
    pub name: String,
    /// Whether the form shows it.
    pub show: bool,
    /// Whether a value is required.
    pub required: bool,
    /// Label in the current language.
    pub label: String,
    /// How it is entered.
    pub input: InputKind,
    /// Provider component feeding it (`None` = typed).
    pub component: Option<String>,
    /// Field holding the parent component.
    pub parent_field: Option<String>,
    /// Whether the shopper may change a prefilled value.
    pub editable: bool,
    /// Position (ascending).
    #[serde(skip)]
    pub order: i32,
}

impl AddressField {
    /// Whether a provider component feeds it.
    pub fn is_mapped(&self) -> bool {
        self.component.is_some()
    }
}

/// The fields and rules of one form for one store, country and context.
///
/// AI-DLC: unit shop-address · story US-shop-address-unified-field-rules
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct AddressFieldSet {
    /// Store whose settings applied.
    pub store_id: String,
    /// Country of the address (`None` when unknown).
    pub country: Option<String>,
    /// Context.
    pub context: Context,
    /// Provider serving the country (`None` = free text).
    pub provider: Option<String>,
    /// Whether unmatched list values are refused.
    pub strict: bool,
    /// Data version of the provider.
    pub data_version: String,
    /// Fields in display order.
    pub fields: Vec<AddressField>,
    /// Rules of the shown fields.
    #[serde(skip)]
    pub rules: BTreeMap<String, FieldRule>,
}

impl AddressFieldSet {
    /// Whether a provider serves the country.
    pub fn has_provider(&self) -> bool {
        self.provider.is_some()
    }

    /// The field `name`.
    pub fn field(&self, name: &str) -> Option<&AddressField> {
        self.fields.iter().find(|f| f.name == name)
    }

    /// Shown fields.
    pub fn visible(&self) -> impl Iterator<Item = &AddressField> {
        self.fields.iter().filter(|f| f.show)
    }

    /// Shown fields fed by a provider component.
    pub fn mapped(&self) -> impl Iterator<Item = &AddressField> {
        self.visible().filter(|f| f.is_mapped())
    }

    /// Rule of `name`, when shown.
    pub fn rule(&self, name: &str) -> Option<&FieldRule> {
        self.rules.get(name)
    }

    /// Names of the `<field>_code` inputs a form may send (codes are not columns, so not in [`Self::rules`]).
    pub fn code_fields(&self) -> Vec<String> {
        self.mapped()
            .filter(|f| f.input != InputKind::Lookup)
            .map(|f| format!("{}_code", f.name))
            .collect()
    }

    /// The public shape returned by the `schema` endpoint and printed into form blocks.
    pub fn public(&self) -> PublicSchema<'_> {
        PublicSchema {
            country: self.country.as_deref(),
            provider: self.provider.as_deref(),
            strict: self.strict,
            data_version: &self.data_version,
            fields: self.visible().collect(),
        }
    }
}

/// Field definitions without store settings (S-Cart PHP `AddressFieldSet::toArray`).
///
/// AI-DLC: unit shop-address · story US-shop-address-data-endpoints
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct PublicSchema<'a> {
    /// Country.
    pub country: Option<&'a str>,
    /// Provider.
    pub provider: Option<&'a str>,
    /// Strict matching.
    pub strict: bool,
    /// Data version.
    pub data_version: &'a str,
    /// Shown fields in order.
    pub fields: Vec<&'a AddressField>,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn contexts_round_trip_and_group_their_labels() {
        for context in Context::ALL {
            assert_eq!(Context::parse(context.as_str()), Some(context));
        }
        assert_eq!(Context::parse("other"), None);
        assert_eq!(Context::Api.label_group(), "cart");
        assert_eq!(Context::AdminOrder.label_group(), "order");
        assert_eq!(Context::AddressBook.label_group(), "customer");
        assert!(Context::AdminCustomer.always_shows_address1());
        assert!(!Context::Checkout.always_shows_address1());
    }

    #[test]
    fn rules_check_presence_length_and_country_codes() {
        let codes = vec!["VN".to_string(), "JP".to_string()];
        let text = FieldRule::for_field("city", true, &codes);
        assert_eq!(text.check(None), Err(RuleViolation::Required));
        assert_eq!(text.check(Some("  ")), Err(RuleViolation::Required));
        assert_eq!(
            text.check(Some(&"a".repeat(101))),
            Err(RuleViolation::TooLong { max: 100 })
        );
        assert_eq!(text.check(Some("Hà Nội")), Ok(()));
        let optional = FieldRule::for_field("address2", false, &codes);
        assert_eq!(optional.check(None), Ok(()));
        let postcode = FieldRule::for_field("postcode", false, &codes);
        assert_eq!(postcode.check(Some("1234")), Err(RuleViolation::TooShort { min: 5 }));
        assert_eq!(postcode.check(Some("100-0001")), Ok(()));
        let country = FieldRule::for_field("country", true, &codes);
        assert_eq!(country.check(Some("V")), Err(RuleViolation::TooShort { min: 2 }));
        assert_eq!(country.check(Some("US")), Err(RuleViolation::NotAccepted));
        assert_eq!(country.check(Some("VN")), Ok(()));
    }

    fn field(name: &str, show: bool, component: Option<&str>, input: InputKind, order: i32) -> AddressField {
        AddressField {
            name: name.to_string(),
            show,
            required: false,
            label: name.to_string(),
            input,
            component: component.map(str::to_string),
            parent_field: None,
            editable: true,
            order,
        }
    }

    #[test]
    fn a_field_set_lists_mapped_fields_and_their_code_inputs() {
        let set = AddressFieldSet {
            store_id: "1".into(),
            country: Some("VN".into()),
            context: Context::Checkout,
            provider: Some("AddressVN".into()),
            strict: true,
            data_version: "v".into(),
            fields: vec![
                field("city", true, Some("province"), InputKind::Select, 0),
                field("ward", false, Some("ward"), InputKind::Select, 2),
                field("postcode", true, Some("zip"), InputKind::Lookup, 7),
                field("address1", true, None, InputKind::Text, 3),
            ],
            rules: BTreeMap::new(),
        };
        assert!(set.has_provider());
        let mapped: Vec<&str> = set.mapped().map(|f| f.name.as_str()).collect();
        assert_eq!(mapped, ["city", "postcode"]);
        assert_eq!(set.code_fields(), ["city_code"]);
        assert_eq!(set.field("ward").map(|f| f.show), Some(false));
        let public = set.public();
        assert_eq!(public.fields.len(), 3);
        let json = serde_json::to_value(&public).expect("serializable");
        assert_eq!(json["fields"][0]["input"], "select");
        assert_eq!(json["fields"][0]["parent_field"], serde_json::Value::Null);
        assert!(json["fields"][0].get("order").is_none());
    }
}
