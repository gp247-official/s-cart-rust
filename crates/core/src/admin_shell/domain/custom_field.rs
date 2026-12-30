//! Custom fields (`gp247_admin_custom_field` / `_detail`): the rules of a definition and of a submitted value,
//! without I/O. A definition belongs to an entity (the table name a crate registered), has a code unique for
//! that entity, an input kind among the 14 of S-Cart PHP and, for choice kinds, an ordered `{value: label}` list.
//! Every entity validates values by kind (S-Cart PHP only did it for customers) and stores text as typed.
// @aidlc-unit admin-shell
// @aidlc-story US-CMP-custom-field-hardening
// @aidlc-adr ADR-shop-admin-custom-field-seam

use std::fmt;

use serde::Deserialize;
use serde::de::{MapAccess, Visitor};

use super::admin_account::is_plausible_email;
use super::text::plain_text;
use crate::kernel::text::{limit_width, word_format_url};

/// Longest code of a definition.
pub const CODE_MAX: usize = 100;
/// Longest name of a definition.
pub const NAME_MAX: usize = 250;
/// Longest `default` (the choice list) of a definition (`varchar(250)`).
pub const DEFAULT_MAX: usize = 250;
/// Longest entity (table name) of a definition (`varchar(50)`).
pub const ENTITY_MAX: usize = 50;
/// Longest free-text value (S-Cart PHP `max:65535`).
pub const TEXT_MAX: usize = 65_535;
/// Longest e-mail address or URL value.
pub const LINK_MAX: usize = 255;

/// Input kind of a custom field (`option` column).
///
/// AI-DLC: unit admin-shell · story US-CMP-custom-field-hardening
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FieldOption {
    /// One line of text (also a blank `option`).
    Text,
    /// Several lines of text.
    Textarea,
    /// A number.
    Number,
    /// A calendar date `YYYY-MM-DD`.
    Date,
    /// A month `YYYY-MM`.
    Month,
    /// A week `YYYY-Www`.
    Week,
    /// A time `HH:MM` or `HH:MM:SS`.
    Time,
    /// An e-mail address.
    Email,
    /// A password: stored as typed, never sent back to a form.
    Password,
    /// An `http` / `https` address.
    Url,
    /// A colour `#rrggbb`.
    Color,
    /// One of the listed choices (drop-down).
    Select,
    /// One of the listed choices (radio buttons).
    Radio,
    /// Any of the listed choices, stored joined by commas.
    Checkbox,
}

impl FieldOption {
    /// Every kind, in the order the definition form lists them.
    pub const ALL: [Self; 14] = [
        Self::Text,
        Self::Textarea,
        Self::Number,
        Self::Date,
        Self::Month,
        Self::Week,
        Self::Time,
        Self::Email,
        Self::Password,
        Self::Url,
        Self::Color,
        Self::Select,
        Self::Radio,
        Self::Checkbox,
    ];

    /// The kind stored as `raw`; a blank value is plain text, as in S-Cart PHP.
    pub fn parse(raw: &str) -> Option<Self> {
        let raw = raw.trim();
        if raw.is_empty() {
            return Some(Self::Text);
        }
        Self::ALL.into_iter().find(|option| option.as_str() == raw)
    }

    /// Stored name.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Text => "text",
            Self::Textarea => "textarea",
            Self::Number => "number",
            Self::Date => "date",
            Self::Month => "month",
            Self::Week => "week",
            Self::Time => "time",
            Self::Email => "email",
            Self::Password => "password",
            Self::Url => "url",
            Self::Color => "color",
            Self::Select => "select",
            Self::Radio => "radio",
            Self::Checkbox => "checkbox",
        }
    }

    /// Whether values are picked from the definition's choice list.
    pub fn has_choices(self) -> bool {
        matches!(self, Self::Select | Self::Radio | Self::Checkbox)
    }
}

/// One choice of a select, radio or checkbox field.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Choice {
    /// Stored value.
    pub value: String,
    /// Label (may be a translation key).
    pub label: String,
}

/// Why a choice list was refused.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ChoiceProblem {
    /// Not a JSON object of text values.
    NotAList,
    /// No choice at all.
    Empty,
    /// A choice with a blank value.
    BlankValue,
    /// Two choices with the same value.
    Duplicate,
}

/// Ordered pairs of a JSON object (`serde_json` sorts maps unless `preserve_order` is on; the order is the one
/// the site owner typed and the form must show it).
struct Pairs(Vec<(String, String)>);

impl<'de> Deserialize<'de> for Pairs {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        struct PairsVisitor;
        impl<'de> Visitor<'de> for PairsVisitor {
            type Value = Pairs;
            fn expecting(&self, formatter: &mut fmt::Formatter) -> fmt::Result {
                formatter.write_str("an object of text values")
            }
            fn visit_map<A: MapAccess<'de>>(self, mut map: A) -> Result<Pairs, A::Error> {
                let mut pairs = Vec::new();
                while let Some(entry) = map.next_entry::<String, String>()? {
                    pairs.push(entry);
                }
                Ok(Pairs(pairs))
            }
        }
        deserializer.deserialize_map(PairsVisitor)
    }
}

/// The choices stored in a definition's `default` (`{"value": "label", …}` in typed order).
///
/// # Errors
///
/// [`ChoiceProblem`] when the text is not such an object, is empty, or repeats or blanks a value.
///
/// AI-DLC: unit admin-shell · story US-CMP-custom-field-hardening
pub fn parse_choices(default: &str) -> Result<Vec<Choice>, ChoiceProblem> {
    let Pairs(pairs) = serde_json::from_str(default).map_err(|_| ChoiceProblem::NotAList)?;
    if pairs.is_empty() {
        return Err(ChoiceProblem::Empty);
    }
    let mut choices: Vec<Choice> = Vec::with_capacity(pairs.len());
    for (value, label) in pairs {
        let value = value.trim().to_string();
        if value.is_empty() {
            return Err(ChoiceProblem::BlankValue);
        }
        if choices.iter().any(|choice| choice.value == value) {
            return Err(ChoiceProblem::Duplicate);
        }
        choices.push(Choice { value, label });
    }
    Ok(choices)
}

/// Code of a definition as stored: slugged like a URL and cut to [`CODE_MAX`] columns (S-Cart PHP).
pub fn normalize_code(raw: &str) -> String {
    limit_width(&word_format_url(raw.trim()), CODE_MAX)
}

/// A definition as forms use it.
///
/// AI-DLC: unit admin-shell · story US-CMP-custom-field-hardening
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Definition {
    /// Row id.
    pub id: String,
    /// Entity (table name) the field belongs to.
    pub entity: String,
    /// Code, the value's key in a submitted form.
    pub code: String,
    /// Label (may be a translation key).
    pub name: String,
    /// Whether a value must be given.
    pub required: bool,
    /// Input kind.
    pub option: FieldOption,
    /// Choices, for choice kinds (empty when the stored list is unreadable).
    pub choices: Vec<Choice>,
}

/// A submitted value: one text, or the ticked boxes of a checkbox field.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(untagged)]
pub enum Submitted {
    /// A single value.
    One(String),
    /// Several values (checkbox).
    Many(Vec<String>),
}

/// Why a submitted value was refused.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ValueRule {
    /// A required field left blank.
    Required,
    /// Longer than `max` characters.
    TooLong {
        /// Longest value.
        max: usize,
    },
    /// Not a number.
    NotANumber,
    /// Not a date `YYYY-MM-DD`.
    NotADate,
    /// Not a month `YYYY-MM`.
    NotAMonth,
    /// Not a week `YYYY-Www`.
    NotAWeek,
    /// Not a time `HH:MM[:SS]`.
    NotATime,
    /// Not an e-mail address.
    NotAnEmail,
    /// Not an `http` / `https` address.
    NotAUrl,
    /// Not a colour `#rrggbb`.
    NotAColor,
    /// Not one of the choices.
    NotAChoice,
}

impl ValueRule {
    /// The limit a too long value passed, when that is the rule.
    pub fn max(self) -> Option<usize> {
        match self {
            Self::TooLong { max } => Some(max),
            _ => None,
        }
    }

    /// Translation key of the message.
    pub fn message_key(self) -> &'static str {
        match self {
            Self::Required => "validation.required",
            Self::TooLong { .. } => "validation.max",
            Self::NotANumber => "validation.numeric",
            Self::NotADate => "validation.date",
            Self::NotAMonth => "admin.custom_field.rule_month",
            Self::NotAWeek => "admin.custom_field.rule_week",
            Self::NotATime => "admin.custom_field.rule_time",
            Self::NotAnEmail => "validation.email",
            Self::NotAUrl => "admin.custom_field.rule_url",
            Self::NotAColor => "admin.custom_field.rule_color",
            Self::NotAChoice => "admin.custom_field.rule_choice",
        }
    }
}

/// The text to store for `submitted` under `definition`: blank when nothing was given, checkbox values joined by
/// commas in choice order, any other value as typed (outer whitespace and control characters dropped).
///
/// # Errors
///
/// [`ValueRule`] naming the first rule the value breaks.
///
/// AI-DLC: unit admin-shell · story US-CMP-custom-field-hardening
pub fn check(definition: &Definition, submitted: Option<&Submitted>) -> Result<String, ValueRule> {
    if definition.option == FieldOption::Checkbox {
        return check_checkbox(definition, submitted);
    }
    let raw = match submitted {
        None => String::new(),
        Some(Submitted::One(value)) => plain_text(value),
        Some(Submitted::Many(_)) => return Err(ValueRule::NotAChoice),
    };
    if raw.is_empty() {
        return if definition.required {
            Err(ValueRule::Required)
        } else {
            Ok(raw)
        };
    }
    check_one(definition, &raw)?;
    Ok(raw)
}

/// Rules of a single non-blank value by kind.
fn check_one(definition: &Definition, raw: &str) -> Result<(), ValueRule> {
    let ok = |valid: bool, rule: ValueRule| if valid { Ok(()) } else { Err(rule) };
    match definition.option {
        FieldOption::Text | FieldOption::Textarea | FieldOption::Password => {
            ok(raw.chars().count() <= TEXT_MAX, ValueRule::TooLong { max: TEXT_MAX })
        }
        FieldOption::Number => ok(raw.parse::<f64>().is_ok_and(f64::is_finite), ValueRule::NotANumber),
        FieldOption::Date => ok(raw.parse::<laravel::time::civil::Date>().is_ok(), ValueRule::NotADate),
        FieldOption::Month => ok(is_month(raw), ValueRule::NotAMonth),
        FieldOption::Week => ok(is_week(raw), ValueRule::NotAWeek),
        FieldOption::Time => ok(is_time(raw), ValueRule::NotATime),
        FieldOption::Email => {
            ok(raw.len() <= LINK_MAX, ValueRule::TooLong { max: LINK_MAX })?;
            ok(is_plausible_email(raw), ValueRule::NotAnEmail)
        }
        FieldOption::Url => {
            ok(raw.len() <= LINK_MAX, ValueRule::TooLong { max: LINK_MAX })?;
            ok(is_web_url(raw), ValueRule::NotAUrl)
        }
        FieldOption::Color => ok(is_color(raw), ValueRule::NotAColor),
        FieldOption::Select | FieldOption::Radio => ok(
            definition.choices.iter().any(|choice| choice.value == raw),
            ValueRule::NotAChoice,
        ),
        FieldOption::Checkbox => Err(ValueRule::NotAChoice),
    }
}

/// Ticked values of a checkbox field, each a known choice, joined by commas in choice order.
fn check_checkbox(definition: &Definition, submitted: Option<&Submitted>) -> Result<String, ValueRule> {
    let ticked: Vec<String> = match submitted {
        None => Vec::new(),
        // WHY: a form ticks each choice once at most; a longer list is refused before any of it is read, so its
        // size never costs more than the choices do.
        Some(Submitted::Many(values)) if values.len() > definition.choices.len() => {
            return Err(ValueRule::NotAChoice);
        }
        Some(Submitted::Many(values)) => values.iter().map(|value| plain_text(value)).collect(),
        Some(Submitted::One(value)) if value.trim().is_empty() => Vec::new(),
        Some(Submitted::One(_)) => return Err(ValueRule::NotAChoice),
    };
    let ticked: Vec<String> = ticked.into_iter().filter(|value| !value.is_empty()).collect();
    if ticked
        .iter()
        .any(|value| !definition.choices.iter().any(|choice| &choice.value == value))
    {
        return Err(ValueRule::NotAChoice);
    }
    if ticked.is_empty() && definition.required {
        return Err(ValueRule::Required);
    }
    Ok(definition
        .choices
        .iter()
        .filter(|choice| ticked.contains(&choice.value))
        .map(|choice| choice.value.as_str())
        .collect::<Vec<_>>()
        .join(","))
}

/// Whether every character of `part` is an ASCII digit and it has `len` of them.
fn digits(part: &str, len: usize) -> bool {
    part.len() == len && part.bytes().all(|b| b.is_ascii_digit())
}

/// `YYYY-MM` with a month 01-12.
fn is_month(raw: &str) -> bool {
    raw.split_once('-').is_some_and(|(year, month)| {
        digits(year, 4) && digits(month, 2) && (1..=12).contains(&month.parse::<u8>().unwrap_or(0))
    })
}

/// `YYYY-Www` with a week 01-53.
fn is_week(raw: &str) -> bool {
    raw.split_once("-W").is_some_and(|(year, week)| {
        digits(year, 4) && digits(week, 2) && (1..=53).contains(&week.parse::<u8>().unwrap_or(0))
    })
}

/// `HH:MM` or `HH:MM:SS` on a 24-hour clock.
fn is_time(raw: &str) -> bool {
    let parts: Vec<&str> = raw.split(':').collect();
    let within = |part: &str, max: u8| digits(part, 2) && part.parse::<u8>().is_ok_and(|n| n <= max);
    match parts.as_slice() {
        [hour, minute] => within(hour, 23) && within(minute, 59),
        [hour, minute, second] => within(hour, 23) && within(minute, 59) && within(second, 59),
        _ => false,
    }
}

/// `#` followed by six hexadecimal digits.
fn is_color(raw: &str) -> bool {
    raw.strip_prefix('#')
        .is_some_and(|hex| hex.len() == 6 && hex.bytes().all(|b| b.is_ascii_hexdigit()))
}

/// An `http` or `https` address with a host and no whitespace.
fn is_web_url(raw: &str) -> bool {
    let rest = raw.strip_prefix("https://").or_else(|| raw.strip_prefix("http://"));
    rest.is_some_and(|rest| {
        let host = rest.split(['/', '?', '#']).next().unwrap_or_default();
        !host.is_empty() && !raw.chars().any(char::is_whitespace)
    })
}

/// A definition as submitted on the definition screen.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DefinitionInput {
    /// Entity (table name).
    pub entity: String,
    /// Code as typed.
    pub code: String,
    /// Name.
    pub name: String,
    /// Input kind as submitted.
    pub option: String,
    /// Choice list (JSON object) for choice kinds; ignored text for others.
    pub default: String,
    /// Whether a value is required.
    pub required: bool,
    /// Whether forms show the field.
    pub status: bool,
}

/// A definition ready to store.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DefinitionDraft {
    /// Entity (table name).
    pub entity: String,
    /// Normalised code.
    pub code: String,
    /// Name.
    pub name: String,
    /// Input kind.
    pub option: FieldOption,
    /// Stored `default`: the choice list for choice kinds, blank otherwise.
    pub default: String,
    /// Whether a value is required.
    pub required: bool,
    /// Whether forms show the field.
    pub status: bool,
}

/// A refused field of the definition form (`field`, translation key).
pub type DefinitionProblem = (&'static str, &'static str);

/// Checks a submitted definition against the entities crates registered; uniqueness of the code is checked by
/// the caller against stored rows.
///
/// # Errors
///
/// Every refused field, keyed as on the form.
///
/// AI-DLC: unit admin-shell · story US-CMP-custom-field-hardening
pub fn review_definition(
    input: &DefinitionInput,
    entities: &[&str],
) -> Result<DefinitionDraft, Vec<DefinitionProblem>> {
    let mut problems = Vec::new();
    let entity = input.entity.trim().to_string();
    if !entities.contains(&entity.as_str()) || entity.len() > ENTITY_MAX {
        problems.push(("type", "admin.custom_field.rule_entity"));
    }
    let code = normalize_code(&input.code);
    if code.is_empty() || code == "-" {
        problems.push(("code", "validation.required"));
    }
    let name = plain_text(&input.name);
    if name.is_empty() {
        problems.push(("name", "validation.required"));
    } else if name.chars().count() > NAME_MAX {
        problems.push(("name", "validation.max"));
    }
    let option = FieldOption::parse(&input.option);
    if option.is_none() {
        problems.push(("option", "admin.custom_field.rule_option"));
    }
    let option = option.unwrap_or(FieldOption::Text);
    let default = if option.has_choices() {
        let raw = input.default.trim();
        if raw.chars().count() > DEFAULT_MAX {
            problems.push(("default", "validation.max"));
        } else {
            match parse_choices(raw) {
                // WHY: ticked values are stored joined by commas; a value holding one could not be read back.
                Ok(choices)
                    if option == FieldOption::Checkbox && choices.iter().any(|choice| choice.value.contains(',')) =>
                {
                    problems.push(("default", "admin.custom_field.rule_choice_comma"));
                }
                Ok(_) => {}
                Err(problem) => problems.push(("default", choice_problem_key(problem))),
            }
        }
        raw.to_string()
    } else {
        // WHY: S-Cart PHP keeps a free "default" for plain kinds but never uses it; storing blank avoids a dead value.
        String::new()
    };
    if !problems.is_empty() {
        return Err(problems);
    }
    Ok(DefinitionDraft {
        entity,
        code,
        name,
        option,
        default,
        required: input.required,
        status: input.status,
    })
}

/// Translation key of a choice list problem.
fn choice_problem_key(problem: ChoiceProblem) -> &'static str {
    match problem {
        ChoiceProblem::NotAList | ChoiceProblem::Empty => "admin.custom_field.option_editor_help",
        ChoiceProblem::BlankValue => "admin.custom_field.option_key_required",
        ChoiceProblem::Duplicate => "admin.custom_field.option_key_duplicate",
    }
}

#[cfg(test)]
#[path = "custom_field_tests.rs"]
mod tests;
