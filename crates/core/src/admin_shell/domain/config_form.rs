//! Declarative configuration forms (ADR-admin-shell-config-form-engine): a spec lists sections and fields over
//! `gp247_admin_config` keys; one generic screen renders every spec. This module checks a spec when a crate
//! registers it and reviews a submission into the changes to write: values verbatim, secrets write-only (blank
//! keeps the stored one), locked keys never written, and nothing written when any field is wrong.
// @aidlc-unit admin-shell
// @aidlc-story US-UI-005
// @aidlc-story US-AUI-config-form-sections
// @aidlc-story US-AUI-config-form-secret-write-only
// @aidlc-story US-admin-shell-locked-config-effective-state
// @aidlc-story US-admin-shell-config-value-verbatim
// @aidlc-adr ADR-admin-shell-config-form-engine

use std::collections::{BTreeMap, BTreeSet};

use super::admin_account::is_plausible_email;
use super::text::plain_text;

/// Longest key of `gp247_admin_config` (`varchar(50)`).
pub const MAX_CONFIG_KEY_LEN: usize = 50;
/// Longest text value when a field names no limit.
pub const DEFAULT_TEXT_MAX: usize = 255;

/// One choice of a select field.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SelectOption {
    /// Stored value.
    pub value: String,
    /// Translation key of the label.
    pub label: String,
}

impl SelectOption {
    /// A choice storing `value`, labelled by translation key `label`.
    pub fn new(value: impl Into<String>, label: impl Into<String>) -> Self {
        Self {
            value: value.into(),
            label: label.into(),
        }
    }
}

/// What a field holds and how it is edited.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FieldKind {
    /// One line of text, at most `max` characters.
    Text {
        /// Longest value in characters.
        max: usize,
    },
    /// Several lines of text, at most `max` characters.
    Textarea {
        /// Longest value in characters.
        max: usize,
    },
    /// An e-mail address, or blank.
    Email,
    /// A whole number within `min..=max`, or blank.
    Number {
        /// Smallest value.
        min: i64,
        /// Largest value.
        max: i64,
    },
    /// On / off, stored as `1` / `0`.
    Bool,
    /// One of the listed values.
    Select(Vec<SelectOption>),
    /// A secret: stored encrypted, never sent to the browser, blank keeps the stored value.
    Secret,
    /// Any number of the listed values, stored as a JSON list in option order (S-Cart PHP `captcha_page`).
    Checklist(Vec<SelectOption>),
}

/// Which store row a field lives in.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FieldScope {
    /// The GLOBAL row (store `0`), shared by every store (`smtp_mode`).
    Global,
    /// The row of the store the administrator works on.
    Store,
    /// A GLOBAL base that each store may override (S-Cart PHP customer / order settings): the root store
    /// edits the GLOBAL row, another store edits its own row and otherwise inherits the GLOBAL value.
    Layered,
}

/// A field of a configuration form.
///
/// AI-DLC: unit admin-shell · story US-UI-005
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ConfigField {
    /// Key in `gp247_admin_config`.
    pub key: String,
    /// Translation key of the label.
    pub label: String,
    /// Translation key of a help line, if any.
    pub hint: Option<String>,
    /// Kind of value.
    pub kind: FieldKind,
    /// Row the value lives in.
    pub scope: FieldScope,
    /// Value shown while nothing is stored.
    pub default: String,
    /// Whether text is stored exactly as typed (SMTP settings, US-admin-shell-config-value-verbatim);
    /// otherwise it is normalised like any stored text (control characters and outer spaces dropped).
    pub verbatim: bool,
    /// `code` of the row when it differs from its block's (S-Cart PHP files `smtp_mode` under `env_mail`).
    pub code: Option<String>,
    /// Whether the value is a server the site connects to on the store's behalf (the SMTP host): outside the root store
    /// it must be a public address (ADR-compat-foundation-substore-smtp-network-guard).
    pub outbound_host: bool,
    /// For a secret: keys deciding where it is sent. Changing one of them asks for the secret again, so a saved one is
    /// never handed to another server.
    pub sent_to: Vec<String>,
}

impl ConfigField {
    /// A field of `kind` for `key`, in the store's row, blank by default.
    pub fn new(key: impl Into<String>, label: impl Into<String>, kind: FieldKind) -> Self {
        Self {
            key: key.into(),
            label: label.into(),
            hint: None,
            kind,
            scope: FieldScope::Store,
            default: String::new(),
            verbatim: false,
            code: None,
            outbound_host: false,
            sent_to: Vec::new(),
        }
    }

    /// A one-line text field of at most [`DEFAULT_TEXT_MAX`] characters.
    pub fn text(key: impl Into<String>, label: impl Into<String>) -> Self {
        Self::new(key, label, FieldKind::Text { max: DEFAULT_TEXT_MAX })
    }

    /// An on / off field, off by default.
    pub fn bool(key: impl Into<String>, label: impl Into<String>) -> Self {
        Self::new(key, label, FieldKind::Bool).default_value("0")
    }

    /// Adds a help line.
    #[must_use]
    pub fn hint(mut self, hint: impl Into<String>) -> Self {
        self.hint = Some(hint.into());
        self
    }

    /// Moves the field to the GLOBAL row.
    #[must_use]
    pub fn global(mut self) -> Self {
        self.scope = FieldScope::Global;
        self
    }

    /// Makes the field a GLOBAL base each store may override ([`FieldScope::Layered`]).
    #[must_use]
    pub fn layered(mut self) -> Self {
        self.scope = FieldScope::Layered;
        self
    }

    /// Sets the value shown while nothing is stored.
    #[must_use]
    pub fn default_value(mut self, value: impl Into<String>) -> Self {
        self.default = value.into();
        self
    }

    /// Stores the text exactly as typed, spaces included.
    #[must_use]
    pub fn verbatim(mut self) -> Self {
        self.verbatim = true;
        self
    }

    /// Sets the `code` of the row the field creates.
    #[must_use]
    pub fn code(mut self, code: impl Into<String>) -> Self {
        self.code = Some(code.into());
        self
    }

    /// Marks the value as a server the site connects to for the store, which a store other than the root one may only
    /// point at a public address.
    ///
    /// AI-DLC: unit admin-shell · story US-compat-foundation-substore-smtp-network-guard
    #[must_use]
    pub fn outbound_host(mut self) -> Self {
        self.outbound_host = true;
        self
    }

    /// Marks a secret that goes where the settings `keys` say: it must be typed again when one of them changes.
    ///
    /// AI-DLC: unit admin-shell · story US-AUI-config-form-secret-write-only
    #[must_use]
    pub fn sent_to<I, S>(mut self, keys: I) -> Self
    where
        I: IntoIterator<Item = S>,
        S: Into<String>,
    {
        self.sent_to = keys.into_iter().map(Into::into).collect();
        self
    }

    /// Whether the field is a secret.
    pub fn is_secret(&self) -> bool {
        self.kind == FieldKind::Secret
    }
}

/// A titled block of fields, shown in declaration order.
///
/// AI-DLC: unit admin-shell · story US-AUI-config-form-sections
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ConfigSection {
    /// Identifier, unique in the form (used in `data-testid`).
    pub id: String,
    /// Translation key of the title.
    pub title: String,
    /// Translation key of a line describing the whole block, if any.
    pub hint: Option<String>,
    /// Fields in display order.
    pub fields: Vec<ConfigField>,
    /// `code` of the rows the block creates, when it differs from the form's (S-Cart PHP keeps
    /// `email_action` and `smtp_config` apart on one screen).
    pub code: Option<String>,
}

impl ConfigSection {
    /// An empty block.
    pub fn new(id: impl Into<String>, title: impl Into<String>) -> Self {
        Self {
            id: id.into(),
            title: title.into(),
            hint: None,
            fields: Vec::new(),
            code: None,
        }
    }

    /// Adds a line describing the block.
    #[must_use]
    pub fn hint(mut self, hint: impl Into<String>) -> Self {
        self.hint = Some(hint.into());
        self
    }

    /// Sets the `code` of rows the block creates.
    #[must_use]
    pub fn code(mut self, code: impl Into<String>) -> Self {
        self.code = Some(code.into());
        self
    }

    /// Adds a field at the end.
    #[must_use]
    pub fn field(mut self, field: ConfigField) -> Self {
        self.fields.push(field);
        self
    }
}

/// Why a key cannot be edited (a licence, an add-on, a value fixed by the server's configuration), and the
/// value actually in force.
///
/// AI-DLC: unit admin-shell · story US-admin-shell-locked-config-effective-state
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ConfigLock {
    /// Value in force while locked; `None` shows the stored value.
    pub value: Option<String>,
    /// Translation key of the reason, shown next to the field.
    pub reason: String,
    /// Where the lock can be lifted, if anywhere.
    pub url: Option<String>,
}

/// A configuration form a crate registers.
///
/// AI-DLC: unit admin-shell · story US-UI-005
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ConfigFormSpec {
    /// Unique key, also the form's segment in `config/<key>`.
    pub key: String,
    /// Translation key of the heading.
    pub title: String,
    /// `code` of rows the form creates.
    pub code: String,
    /// `group` of rows the form creates.
    pub group: String,
    /// Blocks in display order.
    pub sections: Vec<ConfigSection>,
    /// Locked keys.
    pub locks: BTreeMap<String, ConfigLock>,
}

/// A value to write.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum NewValue {
    /// Store this value (a secret is encrypted first).
    Set(String),
    /// Empty a stored secret.
    Clear,
}

/// One key to write after a successful review.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Change {
    /// Key in `gp247_admin_config`.
    pub key: String,
    /// Row it lives in.
    pub scope: FieldScope,
    /// Whether the row holds a secret.
    pub secret: bool,
    /// What to write.
    pub value: NewValue,
}

/// Why a submitted value was refused.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FieldRule {
    /// Longer than `max` characters.
    TooLong {
        /// Longest value allowed.
        max: usize,
    },
    /// Not a whole number.
    NotANumber,
    /// A number outside `min..=max`.
    OutOfRange {
        /// Smallest value.
        min: i64,
        /// Largest value.
        max: i64,
    },
    /// Not one of the listed choices.
    NotAnOption,
    /// Not an e-mail address.
    NotAnEmail,
    /// Not an on / off value.
    NotABool,
    /// A secret that cannot be encrypted because the server has no secret key (raised when saving).
    NotEncryptable,
    /// A line break or other control character in a single-line field (such values end up in mail headers).
    ControlCharacter,
    /// A server on this machine or an internal network, which a store other than the root one may not use (raised
    /// when saving).
    InternalNetwork,
    /// A saved secret that must be typed again, because the server it goes to changes (raised when saving).
    TypeAgain,
}

/// A refused field.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FieldProblem {
    /// Field key.
    pub key: String,
    /// Rule broken.
    pub rule: FieldRule,
}

impl ConfigFormSpec {
    /// An empty form `key` titled by translation key `title`, creating rows with `code`.
    pub fn new(key: impl Into<String>, title: impl Into<String>, code: impl Into<String>) -> Self {
        Self {
            key: key.into(),
            title: title.into(),
            code: code.into(),
            group: String::new(),
            sections: Vec::new(),
            locks: BTreeMap::new(),
        }
    }

    /// Sets the `group` of rows the form creates.
    #[must_use]
    pub fn group(mut self, group: impl Into<String>) -> Self {
        self.group = group.into();
        self
    }

    /// Adds a block at the end.
    #[must_use]
    pub fn section(mut self, section: ConfigSection) -> Self {
        self.sections.push(section);
        self
    }

    /// Locks `key`: shown with the value in force and the reason, never written.
    #[must_use]
    pub fn lock(mut self, key: impl Into<String>, lock: ConfigLock) -> Self {
        self.locks.insert(key.into(), lock);
        self
    }

    /// `code` of the row created for `key`: the field's, else its block's, else the form's.
    pub fn code_of(&self, key: &str) -> &str {
        self.sections
            .iter()
            .find_map(|section| {
                let field = section.fields.iter().find(|field| field.key == key)?;
                field.code.as_deref().or(section.code.as_deref())
            })
            .unwrap_or(&self.code)
    }

    /// Every field, in display order.
    pub fn fields(&self) -> impl Iterator<Item = &ConfigField> {
        self.sections.iter().flat_map(|section| section.fields.iter())
    }

    /// Everything wrong with the spec, so a crate cannot register a form the screen cannot show.
    pub fn problems(&self) -> Vec<String> {
        let mut problems = Vec::new();
        let mut keys = BTreeSet::new();
        let mut sections = BTreeSet::new();
        for section in &self.sections {
            if !is_identifier(&section.id) || !sections.insert(section.id.as_str()) {
                problems.push(format!(
                    "section `{}` needs a unique id of a-z, 0-9, `_` or `-`",
                    section.id
                ));
            }
            if section.fields.is_empty() {
                problems.push(format!("section `{}` has no field", section.id));
            }
            if section
                .code
                .as_ref()
                .is_some_and(|code| code.is_empty() || code.len() > MAX_CONFIG_KEY_LEN)
            {
                problems.push(format!("section `{}`: code must be 1-50 characters", section.id));
            }
        }
        for field in self.fields() {
            if !is_config_key(&field.key) {
                problems.push(format!(
                    "field key `{}` must be 1-50 characters of A-Z, a-z, 0-9, `_`, `.` or `-`",
                    field.key
                ));
            } else if !keys.insert(field.key.as_str()) {
                problems.push(format!("field `{}` appears twice", field.key));
            }
            problems.extend(kind_problem(field));
            if field
                .code
                .as_ref()
                .is_some_and(|code| code.is_empty() || code.len() > MAX_CONFIG_KEY_LEN)
            {
                problems.push(format!("field `{}`: code must be 1-50 characters", field.key));
            }
        }
        for key in self.locks.keys() {
            if !keys.contains(key.as_str()) {
                problems.push(format!("lock on `{key}`, which is not a field of the form"));
            }
        }
        if self.code.is_empty() || self.code.len() > MAX_CONFIG_KEY_LEN {
            problems.push("code must be 1-50 characters".to_string());
        }
        problems
    }

    /// Reviews submitted text values and the secrets to empty. Locked keys and unknown keys are ignored, a
    /// missing or blank secret keeps the stored one; text is normalised like any stored text unless the field is
    /// verbatim, and a secret is always kept exactly as typed.
    ///
    /// # Errors
    ///
    /// Every refused field; then nothing may be written.
    pub fn review(
        &self,
        submitted: &BTreeMap<String, String>,
        clear: &[String],
    ) -> Result<Vec<Change>, Vec<FieldProblem>> {
        let mut changes = Vec::new();
        let mut problems = Vec::new();
        for field in self.fields().filter(|field| !self.locks.contains_key(&field.key)) {
            let value = if field.is_secret() && clear.contains(&field.key) {
                Some(NewValue::Clear)
            } else {
                match submitted.get(&field.key) {
                    None => None,
                    Some(raw) => match accept(field, raw) {
                        Ok(value) => value.map(NewValue::Set),
                        Err(rule) => {
                            problems.push(FieldProblem {
                                key: field.key.clone(),
                                rule,
                            });
                            None
                        }
                    },
                }
            };
            if let Some(value) = value {
                changes.push(Change {
                    key: field.key.clone(),
                    scope: field.scope,
                    secret: field.is_secret(),
                    value,
                });
            }
        }
        if problems.is_empty() {
            Ok(changes)
        } else {
            Err(problems)
        }
    }
}

/// The value to store for `raw`, `None` to keep the stored one (a blank secret).
fn accept(field: &ConfigField, raw: &str) -> Result<Option<String>, FieldRule> {
    let normalised;
    let raw = if field.verbatim || field.is_secret() {
        raw
    } else {
        normalised = plain_text(raw);
        normalised.as_str()
    };
    if matches!(field.kind, FieldKind::Text { .. } | FieldKind::Email) && has_line_control(raw) {
        return Err(FieldRule::ControlCharacter);
    }
    match &field.kind {
        FieldKind::Text { max } | FieldKind::Textarea { max } => {
            if raw.chars().count() > *max {
                return Err(FieldRule::TooLong { max: *max });
            }
            Ok(Some(raw.to_string()))
        }
        FieldKind::Email => {
            if raw.is_empty() || is_plausible_email(raw) {
                Ok(Some(raw.to_string()))
            } else {
                Err(FieldRule::NotAnEmail)
            }
        }
        FieldKind::Number { min, max } => {
            if raw.is_empty() {
                return Ok(Some(String::new()));
            }
            let number = raw.parse::<i64>().map_err(|_| FieldRule::NotANumber)?;
            if !(*min..=*max).contains(&number) {
                return Err(FieldRule::OutOfRange { min: *min, max: *max });
            }
            Ok(Some(number.to_string()))
        }
        FieldKind::Bool => match raw {
            "1" | "true" | "on" => Ok(Some("1".to_string())),
            "0" | "false" | "off" | "" => Ok(Some("0".to_string())),
            _ => Err(FieldRule::NotABool),
        },
        FieldKind::Select(options) => {
            if options.iter().any(|option| option.value == raw) {
                Ok(Some(raw.to_string()))
            } else {
                Err(FieldRule::NotAnOption)
            }
        }
        FieldKind::Secret => Ok((!raw.is_empty()).then(|| raw.to_string())),
        FieldKind::Checklist(options) => accept_checklist(options, raw).map(Some),
    }
}

/// The JSON list to store for a submitted checklist: known values only, each once, in option order; blank is
/// the empty list.
fn accept_checklist(options: &[SelectOption], raw: &str) -> Result<String, FieldRule> {
    let chosen: Vec<String> = if raw.trim().is_empty() {
        Vec::new()
    } else {
        serde_json::from_str(raw).map_err(|_| FieldRule::NotAnOption)?
    };
    if chosen
        .iter()
        .any(|value| !options.iter().any(|option| &option.value == value))
    {
        return Err(FieldRule::NotAnOption);
    }
    let ordered: Vec<&str> = options
        .iter()
        .map(|option| option.value.as_str())
        .filter(|value| chosen.iter().any(|c| c == value))
        .collect();
    serde_json::to_string(&ordered).map_err(|_| FieldRule::NotAnOption)
}

/// Whether `raw` holds a control character other than tab (line feeds and carriage returns above all).
fn has_line_control(raw: &str) -> bool {
    raw.chars().any(|c| c.is_control() && c != '\t')
}

/// What is wrong with a field's kind or default, if anything.
fn kind_problem(field: &ConfigField) -> Option<String> {
    match &field.kind {
        FieldKind::Number { min, max } if min > max => {
            Some(format!("number field `{}` has min {min} above max {max}", field.key))
        }
        FieldKind::Select(options) | FieldKind::Checklist(options) if options.is_empty() => {
            Some(format!("choice field `{}` has no option", field.key))
        }
        FieldKind::Secret if field.scope == FieldScope::Layered => {
            Some(format!("secret field `{}` cannot be layered", field.key))
        }
        FieldKind::Secret if !field.default.is_empty() => {
            Some(format!("secret field `{}` cannot have a default", field.key))
        }
        _ if !field.default.is_empty() && accept(field, &field.default).is_err() => {
            Some(format!("field `{}` has a default its own rules refuse", field.key))
        }
        _ => None,
    }
}

/// Whether `key` may name a `gp247_admin_config` row: 1-50 of `A-Z a-z 0-9 _ . -`.
pub fn is_config_key(key: &str) -> bool {
    !key.is_empty()
        && key.len() <= MAX_CONFIG_KEY_LEN
        && key
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '.' | '-'))
}

/// Whether `id` is 1-50 of `a-z 0-9 _ -`.
fn is_identifier(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= MAX_CONFIG_KEY_LEN
        && id
            .chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || matches!(c, '_' | '-'))
}

#[cfg(test)]
#[path = "config_form_tests.rs"]
mod tests;
