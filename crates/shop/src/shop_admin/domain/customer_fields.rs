//! Rules of the customer profile (ADR-shop-admin-customer-write-service): which fields the store's settings show
//! and require (`customer_<field>[_required]`), and the check of a submitted profile. One set drives what a form
//! shows, what is validated and what is written; a field the store switched off is neither checked nor written.
//! The address block has its own rules (shop-address).
// @aidlc-unit shop-admin
// @aidlc-story US-SADM-004
// @aidlc-story US-SADM-catalog-write-service
// @aidlc-adr ADR-shop-admin-customer-write-service

use std::collections::BTreeMap;

use serde::Serialize;

use super::problems::{CatalogProblem, CatalogRule, Problems, flag, optional_email, optional_text, required_text};

/// Longest first or last name, kana name and company (columns `varchar(100)`).
pub const NAME_MAX: usize = 100;
/// Longest e-mail address (column `varchar(150)`; S-Cart PHP checked 255 — C6).
pub const EMAIL_MAX: usize = 150;
/// Largest sex or group code (S-Cart PHP `integer|max:10`).
pub const CODE_MAX: i16 = 10;

/// Whether a profile field is shown and whether it must be filled.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize)]
pub struct FieldState {
    /// Shown on forms.
    pub show: bool,
    /// Must be filled (only when shown).
    pub required: bool,
}

/// The profile fields a store's settings switch (the first name is always shown and required).
///
/// AI-DLC: unit shop-admin · story US-SADM-004
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CustomerFieldSet {
    /// E-mail address.
    pub email: FieldState,
    /// Last name.
    pub last_name: FieldState,
    /// Phone number.
    pub phone: FieldState,
    /// Company.
    pub company: FieldState,
    /// Birthday.
    pub birthday: FieldState,
    /// Sex.
    pub sex: FieldState,
    /// Customer group.
    pub group: FieldState,
    /// First and last name in kana.
    pub name_kana: FieldState,
}

impl CustomerFieldSet {
    /// The set in force for the settings `values` (GLOBAL base with the store's overrides applied). A missing
    /// key takes S-Cart PHP's seeded default: the e-mail shown, everything else hidden, nothing required.
    pub fn from_values(values: &BTreeMap<String, String>) -> Self {
        let state = |name: &str, default_show: bool| {
            let on = |key: String, default: bool| values.get(&key).map_or(default, |value| value.trim() == "1");
            let show = on(format!("customer_{name}"), default_show);
            FieldState {
                show,
                required: show && on(format!("customer_{name}_required"), false),
            }
        };
        Self {
            email: state("email", true),
            last_name: state("lastname", false),
            phone: state("phone", false),
            company: state("company", false),
            birthday: state("birthday", false),
            sex: state("sex", false),
            group: state("group", false),
            name_kana: state("name_kana", false),
        }
    }
}

impl CustomerFieldSet {
    /// The fields of a customer writing their own profile: registering always asks for the address they sign in with;
    /// afterwards (`registered`) the address is not theirs to change, and the group never is.
    ///
    /// AI-DLC: unit storefront · story US-LW-checkout-city-district
    pub fn for_shopper(mut self, registered: bool) -> Self {
        self.email = FieldState {
            show: !registered,
            required: !registered,
        };
        self.group = FieldState {
            show: false,
            required: false,
        };
        self
    }
}

/// A profile as a form submits it (texts as typed).
///
/// AI-DLC: unit shop-admin · story US-SADM-catalog-write-service
#[derive(Clone, Default, PartialEq, Eq)]
pub struct CustomerInput {
    /// First name.
    pub first_name: String,
    /// Last name.
    pub last_name: String,
    /// First name in kana.
    pub first_name_kana: String,
    /// Last name in kana.
    pub last_name_kana: String,
    /// E-mail address.
    pub email: String,
    /// Phone number.
    pub phone: String,
    /// Company.
    pub company: String,
    /// Birthday `YYYY-MM-DD`.
    pub birthday: String,
    /// Sex code.
    pub sex: String,
    /// Group code.
    pub group: String,
    /// Switch.
    pub status: String,
}

impl std::fmt::Debug for CustomerInput {
    /// Prints no field: every one of them is personal data.
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.debug_struct("CustomerInput").finish_non_exhaustive()
    }
}

/// A checked profile. For each optional column: `None` = the field is switched off, leave the column alone;
/// `Some(None)` = shown and left blank, store `NULL`; `Some(Some(v))` = store `v`.
#[derive(Clone, PartialEq, Eq)]
pub struct CustomerFields {
    /// First name.
    pub first_name: String,
    /// Last name.
    pub last_name: Option<Option<String>>,
    /// First name in kana.
    pub first_name_kana: Option<Option<String>>,
    /// Last name in kana.
    pub last_name_kana: Option<Option<String>>,
    /// E-mail address.
    pub email: Option<Option<String>>,
    /// Phone number.
    pub phone: Option<Option<String>>,
    /// Company.
    pub company: Option<Option<String>>,
    /// Birthday.
    pub birthday: Option<Option<String>>,
    /// Sex code.
    pub sex: Option<Option<i16>>,
    /// Group code.
    pub group: Option<Option<i16>>,
    /// `1` active.
    pub status: i16,
}

impl std::fmt::Debug for CustomerFields {
    /// Prints no field: every one of them is personal data.
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.debug_struct("CustomerFields").finish_non_exhaustive()
    }
}

impl CustomerFields {
    /// Names of the profile columns this check writes (switched-off fields are absent).
    pub fn written_columns(&self) -> Vec<&'static str> {
        let mut columns = vec!["first_name", "status"];
        let mut add = |written: bool, name: &'static str| {
            if written {
                columns.push(name);
            }
        };
        add(self.last_name.is_some(), "last_name");
        add(self.first_name_kana.is_some(), "first_name_kana");
        add(self.last_name_kana.is_some(), "last_name_kana");
        add(self.email.is_some(), "email");
        add(self.phone.is_some(), "phone");
        add(self.company.is_some(), "company");
        add(self.birthday.is_some(), "birthday");
        add(self.sex.is_some(), "sex");
        add(self.group.is_some(), "group");
        columns
    }
}

/// A shown text field: blank is `NULL` unless required.
fn shown_text(state: FieldState, raw: &str, max: usize) -> Result<Option<Option<String>>, CatalogRule> {
    if !state.show {
        return Ok(None);
    }
    let text = if state.required {
        required_text(raw, max)?
    } else {
        optional_text(raw, max)?
    };
    Ok(Some((!text.is_empty()).then_some(text)))
}

/// S-Cart's phone format: a leading `0`, a second character other than `0`, then 6–12 digits or dashes.
pub fn is_phone(raw: &str) -> bool {
    let mut chars = raw.chars();
    let (Some(first), Some(second)) = (chars.next(), chars.next()) else {
        return false;
    };
    let rest: Vec<char> = chars.collect();
    first == '0'
        && second != '0'
        && (6..=12).contains(&rest.len())
        && rest.iter().all(|c| c.is_ascii_digit() || *c == '-')
}

/// A shown phone number.
fn shown_phone(state: FieldState, raw: &str) -> Result<Option<Option<String>>, CatalogRule> {
    if !state.show {
        return Ok(None);
    }
    let phone = raw.trim();
    if phone.is_empty() {
        return if state.required {
            Err(CatalogRule::Required)
        } else {
            Ok(Some(None))
        };
    }
    if is_phone(phone) {
        Ok(Some(Some(phone.to_string())))
    } else {
        Err(CatalogRule::NotAllowed)
    }
}

/// A shown e-mail address.
fn shown_email(state: FieldState, raw: &str) -> Result<Option<Option<String>>, CatalogRule> {
    if !state.show {
        return Ok(None);
    }
    let email = optional_email(raw, EMAIL_MAX)?;
    if email.is_empty() && state.required {
        return Err(CatalogRule::Required);
    }
    Ok(Some((!email.is_empty()).then_some(email)))
}

/// A shown calendar date `YYYY-MM-DD`.
fn shown_date(state: FieldState, raw: &str) -> Result<Option<Option<String>>, CatalogRule> {
    if !state.show {
        return Ok(None);
    }
    let day = raw.trim();
    if day.is_empty() {
        return if state.required {
            Err(CatalogRule::Required)
        } else {
            Ok(Some(None))
        };
    }
    day.parse::<laravel::time::civil::Date>()
        .map(|_| Some(Some(day.to_string())))
        .map_err(|_| CatalogRule::NotDate)
}

/// A shown small code (`0..=10`): `0` is a value, not "blank".
fn shown_code(state: FieldState, raw: &str) -> Result<Option<Option<i16>>, CatalogRule> {
    if !state.show {
        return Ok(None);
    }
    let code = raw.trim();
    if code.is_empty() {
        return if state.required {
            Err(CatalogRule::Required)
        } else {
            Ok(Some(None))
        };
    }
    let value = code.parse::<i16>().map_err(|_| CatalogRule::NotInteger)?;
    if (0..=CODE_MAX).contains(&value) {
        Ok(Some(Some(value)))
    } else {
        Err(CatalogRule::TooLarge)
    }
}

/// Checks a submitted profile against the store's field set.
///
/// # Errors
///
/// Every refused field, keyed as on the form.
///
/// AI-DLC: unit shop-admin · story US-SADM-catalog-write-service
pub fn review(set: &CustomerFieldSet, input: &CustomerInput) -> Result<CustomerFields, Vec<CatalogProblem>> {
    let mut problems = Problems::new();
    let first_name = problems.take("first_name", required_text(&input.first_name, NAME_MAX));
    let last_name = problems.take("last_name", shown_text(set.last_name, &input.last_name, NAME_MAX));
    let first_name_kana = problems.take(
        "first_name_kana",
        shown_text(set.name_kana, &input.first_name_kana, NAME_MAX),
    );
    let last_name_kana = problems.take(
        "last_name_kana",
        shown_text(set.name_kana, &input.last_name_kana, NAME_MAX),
    );
    let email = problems.take("email", shown_email(set.email, &input.email));
    let phone = problems.take("phone", shown_phone(set.phone, &input.phone));
    let company = problems.take("company", shown_text(set.company, &input.company, NAME_MAX));
    let birthday = problems.take("birthday", shown_date(set.birthday, &input.birthday));
    let sex = problems.take("sex", shown_code(set.sex, &input.sex));
    let group = problems.take("group", shown_code(set.group, &input.group));
    match (
        first_name,
        last_name,
        first_name_kana,
        last_name_kana,
        email,
        phone,
        company,
        birthday,
        sex,
        group,
    ) {
        (
            Some(first_name),
            Some(last_name),
            Some(first_name_kana),
            Some(last_name_kana),
            Some(email),
            Some(phone),
            Some(company),
            Some(birthday),
            Some(sex),
            Some(group),
        ) if problems.is_empty() => Ok(CustomerFields {
            first_name,
            last_name,
            first_name_kana,
            last_name_kana,
            email,
            phone,
            company,
            birthday,
            sex,
            group,
            status: flag(&input.status),
        }),
        _ => Err(problems.into_vec()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Settings from pairs.
    fn settings(pairs: &[(&str, &str)]) -> BTreeMap<String, String> {
        pairs
            .iter()
            .map(|(k, v)| ((*k).to_string(), (*v).to_string()))
            .collect()
    }

    /// A set showing every field, none required.
    fn everything() -> CustomerFieldSet {
        let on = FieldState {
            show: true,
            required: false,
        };
        CustomerFieldSet {
            email: on,
            last_name: on,
            phone: on,
            company: on,
            birthday: on,
            sex: on,
            group: on,
            name_kana: on,
        }
    }

    #[test]
    fn debug_output_holds_no_personal_data() {
        let input = CustomerInput {
            first_name: "Yen".into(),
            ..CustomerInput::default()
        };
        assert_eq!(format!("{input:?}"), "CustomerInput { .. }");
    }

    #[test]
    fn a_missing_setting_takes_the_seeded_default_and_required_needs_shown() {
        let default = CustomerFieldSet::from_values(&BTreeMap::new());
        assert!(default.email.show && !default.email.required && !default.phone.show);
        let set = CustomerFieldSet::from_values(&settings(&[
            ("customer_phone", "1"),
            ("customer_phone_required", "1"),
            ("customer_company", "0"),
            ("customer_company_required", "1"),
            ("customer_email", "0"),
        ]));
        assert!(set.phone.show && set.phone.required);
        assert!(
            !set.company.show && !set.company.required,
            "a hidden field is never required"
        );
        assert!(!set.email.show);
    }

    #[test]
    fn blank_optional_fields_clear_and_zero_is_a_value() {
        let input = CustomerInput {
            first_name: " Lan ".into(),
            sex: "0".into(),
            status: "1".into(),
            ..CustomerInput::default()
        };
        let fields = review(&everything(), &input).expect("accepted");
        assert_eq!(fields.first_name, "Lan");
        assert_eq!(fields.email, Some(None), "a blank e-mail is stored as NULL");
        assert_eq!(fields.last_name, Some(None));
        assert_eq!(fields.sex, Some(Some(0)), "0 is a sex code, not a blank");
        assert_eq!(fields.group, Some(None));
        assert_eq!(fields.status, 1);
    }

    #[test]
    fn switched_off_fields_are_neither_checked_nor_written() {
        let input = CustomerInput {
            first_name: "Lan".into(),
            email: "not an email".into(),
            phone: "123".into(),
            birthday: "yesterday".into(),
            ..CustomerInput::default()
        };
        let fields = review(&CustomerFieldSet::default(), &input).expect("nothing shown, nothing checked");
        assert_eq!(
            (fields.email.clone(), fields.phone.clone(), fields.birthday.clone()),
            (None, None, None)
        );
        assert_eq!(fields.written_columns(), ["first_name", "status"]);
    }

    #[test]
    fn required_fields_and_formats_are_enforced() {
        let mut set = everything();
        set.phone.required = true;
        set.name_kana.required = true;
        let input = CustomerInput {
            first_name: String::new(),
            email: "lan@example".into(),
            phone: String::new(),
            birthday: "2026-02-30".into(),
            sex: "11".into(),
            group: "x".into(),
            ..CustomerInput::default()
        };
        let problems = review(&set, &input).expect_err("refused");
        let fields: Vec<&str> = problems.iter().map(|p| p.field.as_str()).collect();
        assert_eq!(
            fields,
            [
                "first_name",
                "first_name_kana",
                "last_name_kana",
                "email",
                "phone",
                "birthday",
                "sex",
                "group"
            ]
        );
    }

    #[test]
    fn phones_follow_the_s_cart_format() {
        for (raw, valid) in [
            ("0912345678", true),
            ("09-1234-5678", true),
            ("0012345678", false),
            ("912345678", false),
            ("09123", false),
            ("09123456789012345", false),
            ("09abc45678", false),
        ] {
            assert_eq!(is_phone(raw), valid, "{raw}");
        }
    }
}
