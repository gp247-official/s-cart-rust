//! What the API tells about a kind of record. A field is told only because it is written down here: a new column of the
//! table stays inside the site until somebody adds it. The same list says what may be asked (`fields`, `include`,
//! `filter`, `sort`) and which columns are read.
// @aidlc-unit compat-foundation
// @aidlc-story US-CMP-api-public-field-allowlist
// @aidlc-story US-CMP-api-sparse-fieldsets
// @aidlc-story US-CMP-api-include-relations
// @aidlc-adr ADR-compat-foundation-api-resource-contract

/// Who may see a field, or use a filter or an include.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Audience {
    /// Everybody who may read the record.
    Everyone,
    /// Administrators only.
    Admin,
    /// Visitors only: the administrators' route has another way to ask.
    Public,
}

/// Who is reading, and how much of the record.
///
/// AI-DLC: unit compat-foundation · story US-CMP-api-public-field-allowlist
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct View {
    /// An administrator reads.
    pub admin: bool,
    /// One record is read, not a list.
    pub detail: bool,
}

impl View {
    /// Whether what is meant for `audience` is meant for the reader.
    pub const fn admits(self, audience: Audience) -> bool {
        match audience {
            Audience::Everyone => true,
            Audience::Admin => self.admin,
            Audience::Public => !self.admin,
        }
    }
}

/// What a column holds, which decides how it is written in JSON.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    /// Text; nothing stays `null`.
    Text,
    /// A whole number; nothing is `0`.
    Integer,
    /// A whole number; nothing stays `null`.
    OptionalInteger,
    /// An amount, a quantity or a size; nothing is `0`.
    Number,
    /// A moment, in UTC.
    Time,
    /// A day.
    Date,
}

/// Where the value of a field comes from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Source {
    /// A column of the table.
    Column(&'static str, Kind),
    /// A column of the table of texts, in the language asked for.
    Words,
    /// The crate works it out, from these columns and from other tables.
    Made(&'static [&'static str]),
}

/// One field of a record.
///
/// AI-DLC: unit compat-foundation · story US-CMP-api-public-field-allowlist
#[derive(Debug, Clone, Copy)]
pub struct Field {
    /// Name in JSON.
    pub name: &'static str,
    /// Where its value comes from.
    pub source: Source,
    audience: Audience,
    on_detail: bool,
}

impl Field {
    const fn new(name: &'static str, source: Source) -> Self {
        Self {
            name,
            source,
            audience: Audience::Everyone,
            on_detail: false,
        }
    }

    /// The text column `name`.
    pub const fn text(name: &'static str) -> Self {
        Self::new(name, Source::Column(name, Kind::Text))
    }

    /// The whole number of column `name`.
    pub const fn integer(name: &'static str) -> Self {
        Self::new(name, Source::Column(name, Kind::Integer))
    }

    /// The whole number of column `name`, `null` when there is none.
    pub const fn optional_integer(name: &'static str) -> Self {
        Self::new(name, Source::Column(name, Kind::OptionalInteger))
    }

    /// The amount of column `name`.
    pub const fn number(name: &'static str) -> Self {
        Self::new(name, Source::Column(name, Kind::Number))
    }

    /// The moment of column `name`.
    pub const fn time(name: &'static str) -> Self {
        Self::time_of(name, name)
    }

    /// The moment of `column`, told as `name`.
    pub const fn time_of(name: &'static str, column: &'static str) -> Self {
        Self::new(name, Source::Column(column, Kind::Time))
    }

    /// The day of column `name`.
    pub const fn date(name: &'static str) -> Self {
        Self::new(name, Source::Column(name, Kind::Date))
    }

    /// The text `name` of the record in the language asked for.
    pub const fn words(name: &'static str) -> Self {
        Self::new(name, Source::Words)
    }

    /// A value the crate works out from `columns` and other tables; `null` until it does.
    pub const fn made(name: &'static str, columns: &'static [&'static str]) -> Self {
        Self::new(name, Source::Made(columns))
    }

    /// The field, for administrators only.
    pub const fn for_admin(mut self) -> Self {
        self.audience = Audience::Admin;
        self
    }

    /// The field, only when one record is read.
    pub const fn on_detail(mut self) -> Self {
        self.on_detail = true;
        self
    }

    /// Whether `view` shows the field.
    pub const fn shows(&self, view: View) -> bool {
        view.admits(self.audience) && (view.detail || !self.on_detail)
    }
}

/// Records that may be asked for along with a record.
///
/// AI-DLC: unit compat-foundation · story US-CMP-api-include-relations
#[derive(Debug, Clone, Copy)]
pub struct Include {
    /// Name in `include` and in JSON.
    pub name: &'static str,
    /// The kind of the records, when their fields can be chosen.
    pub resource: Option<&'static Resource>,
    /// Columns of the record it is found by.
    pub columns: &'static [&'static str],
    /// Who may ask for it.
    pub audience: Audience,
}

/// How a filter compares.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Test {
    /// The text column is the value.
    TextIs(&'static str),
    /// The number column is the value.
    IntegerIs(&'static str),
    /// The number column is the value or more.
    AtLeast(&'static str),
    /// The number column is the value or less.
    AtMost(&'static str),
    /// The crate applies it.
    Own,
}

/// A `filter[<name>]`.
///
/// AI-DLC: unit compat-foundation · story US-CMP-api-v2-query-parameters
#[derive(Debug, Clone, Copy)]
pub struct Filter {
    /// Name in the query.
    pub name: &'static str,
    /// What it asks of a record.
    pub test: Test,
    /// Who may use it.
    pub audience: Audience,
}

impl Filter {
    /// A filter for everybody.
    pub const fn new(name: &'static str, test: Test) -> Self {
        Self {
            name,
            test,
            audience: Audience::Everyone,
        }
    }

    /// The filter, for `audience` only.
    pub const fn only_for(mut self, audience: Audience) -> Self {
        self.audience = audience;
        self
    }
}

/// Texts of a record, one row per language.
#[derive(Debug, Clone, Copy)]
pub struct Texts {
    /// Table of the texts.
    pub table: &'static str,
    /// Its column with the id of the record.
    pub key: &'static str,
}

/// A kind of record the API serves.
///
/// AI-DLC: unit compat-foundation · story US-CMP-api-public-field-allowlist
#[derive(Debug)]
pub struct Resource {
    /// Name in `fields[<kind>]`.
    pub kind: &'static str,
    /// Table of the records; its key is `id`.
    pub table: &'static str,
    /// Table of their texts, when they have texts in several languages.
    pub texts: Option<Texts>,
    /// Every field, whoever sees it.
    pub fields: &'static [Field],
    /// What may be asked for along with them.
    pub includes: &'static [Include],
    /// The filters.
    pub filters: &'static [Filter],
    /// Columns a list can be sorted by.
    pub sorts: &'static [&'static str],
}

impl Resource {
    /// The fields `view` shows.
    pub fn shown(&self, view: View) -> impl Iterator<Item = &'static Field> + use<> {
        self.fields.iter().filter(move |field| field.shows(view))
    }

    /// What `view` may ask for along with a record.
    pub fn offered(&self, view: View) -> impl Iterator<Item = &'static Include> + use<> {
        self.includes
            .iter()
            .filter(move |include| view.admits(include.audience))
    }

    /// The filters of `view`.
    pub fn filters_of(&self, view: View) -> impl Iterator<Item = &'static Filter> + use<> {
        self.filters.iter().filter(move |filter| view.admits(filter.audience))
    }
}

/// The fields one answer holds, and what it includes.
///
/// AI-DLC: unit compat-foundation · story US-CMP-api-sparse-fieldsets
#[derive(Debug, Clone)]
pub struct Selection {
    /// Fields of the record.
    pub(super) fields: Vec<&'static Field>,
    /// Records told along with it.
    pub(super) includes: Vec<&'static Include>,
    /// Fields chosen for the included kinds.
    pub(super) nested: Vec<(&'static str, Vec<String>)>,
    /// Columns read besides those the fields need.
    pub(super) columns: Vec<&'static str>,
    pub(super) view: View,
}

impl Selection {
    /// Every field `view` shows of `resource`, and nothing along with it.
    pub fn all(resource: &Resource, view: View) -> Self {
        Self {
            fields: resource.shown(view).collect(),
            includes: Vec::new(),
            nested: Vec::new(),
            columns: Vec::new(),
            view,
        }
    }

    /// The selection, also reading `column`, which is not told.
    #[must_use]
    pub fn reading(mut self, column: &'static str) -> Self {
        self.columns.push(column);
        self
    }

    /// Whether the answer holds `name`, as a field or as something included.
    pub fn wants(&self, name: &str) -> bool {
        self.fields.iter().any(|field| field.name == name) || self.includes(name)
    }

    /// Whether `name` was asked for along with the record.
    pub fn includes(&self, name: &str) -> bool {
        self.includes.iter().any(|include| include.name == name)
    }

    /// The selection of an included `resource`: its fields as a list shows them, or those chosen for its kind.
    pub fn of(&self, resource: &Resource) -> Self {
        let view = View {
            admin: self.view.admin,
            detail: false,
        };
        let mut all = Self::all(resource, view);
        if let Some((_, chosen)) = self.nested.iter().find(|(kind, _)| *kind == resource.kind) {
            all.fields.retain(|field| kept(field.name, chosen));
        }
        all
    }
}

/// Whether `field` stays when only `chosen` were asked for; the id always does.
pub(super) fn kept(field: &str, chosen: &[String]) -> bool {
    field == "id" || chosen.iter().any(|name| name == field)
}

#[cfg(test)]
mod tests {
    use super::*;

    static PART: Resource = Resource {
        kind: "part",
        table: "parts",
        texts: None,
        fields: &[
            Field::text("id"),
            Field::text("name"),
            Field::number("cost").for_admin(),
        ],
        includes: &[],
        filters: &[],
        sorts: &[],
    };

    static THING: Resource = Resource {
        kind: "thing",
        table: "things",
        texts: None,
        fields: &[
            Field::text("id"),
            Field::words("content").on_detail(),
            Field::integer("stock").for_admin(),
        ],
        includes: &[Include {
            name: "parts",
            resource: Some(&PART),
            columns: &[],
            audience: Audience::Everyone,
        }],
        filters: &[Filter::new("top", Test::IntegerIs("top")).only_for(Audience::Public)],
        sorts: &[],
    };

    fn names(view: View) -> Vec<&'static str> {
        THING.shown(view).map(|field| field.name).collect()
    }

    #[test]
    fn a_visitor_never_sees_what_is_for_administrators() {
        let list = View {
            admin: false,
            detail: false,
        };
        assert_eq!(names(list), ["id"]);
        assert_eq!(names(View { detail: true, ..list }), ["id", "content"]);
        assert_eq!(
            names(View {
                admin: true,
                detail: true
            }),
            ["id", "content", "stock"]
        );
        assert_eq!(THING.filters_of(list).count(), 1);
        assert_eq!(THING.filters_of(View { admin: true, ..list }).count(), 0);
    }

    #[test]
    fn included_records_follow_the_reader_and_the_chosen_fields() {
        let view = View {
            admin: false,
            detail: true,
        };
        let mut selection = Selection::all(&THING, view);
        assert!(selection.wants("content") && !selection.wants("parts"));
        assert!(!selection.of(&PART).wants("cost"), "still not for visitors");
        selection.nested.push(("part", vec!["cost".into()]));
        let nested = selection.of(&PART);
        assert!(nested.wants("id") && !nested.wants("name") && !nested.wants("cost"));
    }
}
