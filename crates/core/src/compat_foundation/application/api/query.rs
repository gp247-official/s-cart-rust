//! What a reading request asks for: page, filters, order, search, language, fields and includes. A name or a value the
//! route does not know is refused with the names it does, instead of being ignored: a filter that silently does nothing
//! is found out only when the wrong rows have been used.
// @aidlc-unit compat-foundation
// @aidlc-story US-CMP-api-v2-query-parameters
// @aidlc-story US-CMP-api-sparse-fieldsets
// @aidlc-story US-CMP-api-include-relations
// @aidlc-adr ADR-compat-foundation-api-resource-contract

use laravel::numeric::Decimal;
use laravel::validation::InvalidInput;

use super::changes::{ChangeMark, Changes, moment};
use super::resource::{Filter, Resource, Selection, Test, View, kept};

/// Rows of a page when the request does not say.
const PAGE_SIZE: u64 = 20;
/// Most rows of a page.
const MAX_PAGE_SIZE: u64 = 100;
/// Last page that can be asked for, far beyond any shop, so that no number overflows.
const MAX_PAGE: u64 = 10_000_000;
/// Longest search term.
const MAX_TERM: usize = 255;
/// Most parameters of an address, and most names of a list, far beyond what any route takes: they are compared with one
/// another, and a refusal repeats some of them.
const MAX_NAMES: usize = 100;
/// Most names a refusal repeats.
const MAX_REPEATED: usize = 5;

/// The value of a filter, of the type its test compares.
#[derive(Debug, Clone, PartialEq)]
pub enum FilterValue {
    /// A text.
    Text(String),
    /// A whole number.
    Integer(i32),
    /// An amount.
    Number(Decimal),
}

/// What a reading request asks for.
///
/// AI-DLC: unit compat-foundation · story US-CMP-api-v2-query-parameters
#[derive(Debug, Clone)]
pub struct ApiQuery {
    /// Page, from 1.
    pub page: u64,
    /// Rows per page.
    pub size: u64,
    /// Column to sort by, and whether from high to low.
    pub sort: Option<(&'static str, bool)>,
    /// Search term.
    pub term: Option<String>,
    /// Language of the texts, as asked.
    pub lang: Option<String>,
    /// Filters and their values.
    pub filters: Vec<(&'static Filter, FilterValue)>,
    /// Fields and includes.
    pub selection: Selection,
    /// The changes asked for, when the list is read by the time of change.
    pub changes: Option<Changes>,
}

impl ApiQuery {
    /// Reads `pairs`, the parameters of the address, for a route that shows `resource` to `view` and includes at most
    /// `max_include` kinds of record at once.
    ///
    /// # Errors
    ///
    /// [`InvalidInput`] naming every parameter the route does not take as it was sent.
    ///
    /// AI-DLC: unit compat-foundation · story US-CMP-api-v2-query-parameters
    pub fn parse(
        pairs: &[(String, String)],
        resource: &Resource,
        view: View,
        max_include: usize,
    ) -> Result<Self, InvalidInput> {
        let mut wrong = InvalidInput::new();
        if let Some((name, _)) = pairs
            .iter()
            .find(|(name, value)| name.contains('\0') || value.contains('\0'))
        {
            wrong.add(root(name), "This parameter holds a character that is not text.");
            return Err(wrong);
        }
        if pairs.len() > MAX_NAMES || pairs.iter().any(|(_, value)| value.split(',').count() > MAX_NAMES) {
            wrong.add(
                "query",
                format!("The address has more than {MAX_NAMES} parameters or names in one list."),
            );
            return Err(wrong);
        }
        let read = Pairs(pairs);
        let mut query = Self {
            page: 1,
            size: PAGE_SIZE,
            sort: None,
            term: None,
            lang: read.one("lang", &mut wrong),
            filters: Vec::new(),
            selection: selection(&read, resource, view, max_include, &mut wrong),
            changes: None,
        };
        if !view.detail {
            query.page = number(&read, "number", 1, MAX_PAGE, &mut wrong);
            query.size = number(&read, "size", PAGE_SIZE, MAX_PAGE_SIZE, &mut wrong);
            query.sort = sort(&read, resource, &mut wrong);
            query.term = term(&read, &mut wrong);
            query.filters = filters(&read, resource, view, &mut wrong);
            if view.admin {
                query.changes = changes(&read, &mut wrong);
            }
        }
        if wrong.is_empty() { Ok(query) } else { Err(wrong) }
    }

    /// The value of the filter `name`, when it was sent.
    pub fn filter(&self, name: &str) -> Option<&FilterValue> {
        self.filters
            .iter()
            .find(|(filter, _)| filter.name == name)
            .map(|(_, value)| value)
    }
}

/// The parameters of an address; of one sent twice the last counts.
struct Pairs<'a>(&'a [(String, String)]);

impl<'a> Pairs<'a> {
    /// The text sent as `name`, unless it is empty.
    fn one(&self, name: &'static str, wrong: &mut InvalidInput) -> Option<String> {
        if self.0.iter().any(|(sent, _)| sent != name && root(sent) == name) {
            wrong.add(name, format!("The {name} parameter must be a single value."));
        }
        let (_, value) = self.0.iter().rfind(|(sent, _)| sent == name)?;
        let value = value.trim();
        (!value.is_empty()).then(|| value.to_owned())
    }

    /// The values sent as `<name>[<key>]`, by key.
    fn many(&self, name: &'static str, wrong: &mut InvalidInput) -> Vec<(&'a str, &'a str)> {
        let mut found: Vec<(&str, &str)> = Vec::new();
        for (sent, value) in self.0.iter().filter(|(sent, _)| root(sent) == name) {
            let key = sent[name.len()..]
                .strip_prefix('[')
                .and_then(|rest| rest.strip_suffix(']'));
            let Some(key) = key.filter(|key| !key.contains(['[', ']'])) else {
                wrong.add(name, format!("Send the {name} parameter as {name}[<name>]=<value>."));
                continue;
            };
            found.retain(|(before, _)| *before != key);
            found.push((key, value.trim()));
        }
        found
    }
}

/// `filter` of `filter[status]`.
fn root(name: &str) -> &str {
    name.split('[').next().unwrap_or(name)
}

/// The names of a comma-separated list, each once.
fn names(list: &str) -> Vec<String> {
    let mut names: Vec<String> = Vec::new();
    for name in list.split(',').map(str::trim).filter(|name| !name.is_empty()) {
        if !names.iter().any(|before| before == name) {
            names.push(name.to_owned());
        }
    }
    names
}

/// Says that `unknown` is not one of `allowed`.
fn unknown(what: &str, unknown: &[&str], allowed: &[&str]) -> String {
    let allowed = if allowed.is_empty() {
        "none".to_owned()
    } else {
        allowed.join(", ")
    };
    let repeated = unknown
        .iter()
        .take(MAX_REPEATED)
        .copied()
        .collect::<Vec<_>>()
        .join(", ");
    format!("Unknown {what}: {repeated}. Allowed: {allowed}.")
}

/// `page[<name>]` between 1 and `most`; a number outside is brought back inside.
fn number(read: &Pairs<'_>, name: &str, default: u64, most: u64, wrong: &mut InvalidInput) -> u64 {
    let pages = read.many("page", &mut InvalidInput::new());
    let Some((_, sent)) = pages.iter().find(|(key, sent)| *key == name && !sent.is_empty()) else {
        return default;
    };
    match sent.parse::<i64>() {
        Ok(number) => u64::try_from(number).unwrap_or(0).clamp(1, most),
        Err(_) => {
            wrong.add("page", format!("page[{name}] must be a whole number."));
            default
        }
    }
}

/// The order asked for.
fn sort(read: &Pairs<'_>, resource: &Resource, wrong: &mut InvalidInput) -> Option<(&'static str, bool)> {
    let sent = read.one("sort", wrong)?;
    let (field, down) = match sent.strip_prefix('-') {
        Some(field) => (field, true),
        None => (sent.as_str(), false),
    };
    let known = resource.sorts.iter().find(|column| **column == field);
    if known.is_none() {
        wrong.add("sort", unknown("sort field", &[field], resource.sorts));
    }
    known.map(|column| (*column, down))
}

/// The search term.
fn term(read: &Pairs<'_>, wrong: &mut InvalidInput) -> Option<String> {
    let term = read.one("q", wrong)?;
    if term.chars().count() > MAX_TERM {
        wrong.add("q", format!("The search term has at most {MAX_TERM} characters."));
    }
    Some(term)
}

/// The filters asked for; one without a value asks nothing.
fn filters(
    read: &Pairs<'_>,
    resource: &Resource,
    view: View,
    wrong: &mut InvalidInput,
) -> Vec<(&'static Filter, FilterValue)> {
    let sent = read.many("filter", wrong);
    let known: Vec<&'static Filter> = resource.filters_of(view).collect();
    let strange: Vec<&str> = sent
        .iter()
        .map(|(name, _)| *name)
        .filter(|name| !known.iter().any(|filter| filter.name == *name))
        .collect();
    if !strange.is_empty() {
        let allowed: Vec<&str> = known.iter().map(|filter| filter.name).collect();
        wrong.add("filter", unknown("filter", &strange, &allowed));
    }
    let mut filters = Vec::new();
    for filter in known {
        let Some((_, value)) = sent
            .iter()
            .find(|(name, value)| *name == filter.name && !value.is_empty())
        else {
            continue;
        };
        match filter_value(filter.test, value) {
            Some(value) => filters.push((filter, value)),
            None => {
                wrong.add("filter", format!("filter[{}] must be a number.", filter.name));
            }
        }
    }
    filters
}

/// `value` as `test` compares it.
fn filter_value(test: Test, value: &str) -> Option<FilterValue> {
    match test {
        Test::TextIs(_) | Test::Own => Some(FilterValue::Text(value.to_owned())),
        Test::IntegerIs(_) => value.parse().ok().map(FilterValue::Integer),
        Test::AtLeast(_) | Test::AtMost(_) => value.parse().ok().map(FilterValue::Number),
    }
}

/// What a request for the changes since a moment asks for. Such a list has its own order and pages.
fn changes(read: &Pairs<'_>, wrong: &mut InvalidInput) -> Option<Changes> {
    let asked = read.0.iter().any(|(name, _)| root(name) == "updated_since");
    let pages = read.many("page", &mut InvalidInput::new());
    let page = |name: &str| pages.iter().find(|(key, _)| *key == name).map(|(_, value)| *value);
    let after = page("after");
    if !asked {
        // WHY refused: ignored, it would pass the first page off as the next one, again and again.
        if after.is_some() {
            wrong.add(
                "page",
                "page[after] goes with updated_since; this list has numbered pages.",
            );
        }
        return None;
    }
    let since = read.one("updated_since", wrong).as_deref().and_then(moment);
    if since.is_none() {
        wrong.add(
            "updated_since",
            "updated_since must be an ISO 8601 date-time, e.g. 2026-10-31T08:00:00+07:00.",
        );
    }
    if read
        .0
        .iter()
        .any(|(name, value)| root(name) == "sort" && !value.trim().is_empty())
        || page("number").is_some()
    {
        wrong.add(
            "updated_since",
            "updated_since sorts by update time and pages with page[after]; drop sort and page[number].",
        );
    }
    let mark = after.map(ChangeMark::decode);
    if mark == Some(None) {
        wrong.add("page", "page[after] is not a cursor from this list.");
    }
    Some(Changes {
        since: since?,
        after: mark.flatten(),
    })
}

/// The fields and includes asked for.
fn selection(
    read: &Pairs<'_>,
    resource: &Resource,
    view: View,
    max_include: usize,
    wrong: &mut InvalidInput,
) -> Selection {
    let mut selection = Selection::all(resource, view);
    let offered: Vec<_> = resource.offered(view).collect();
    let offered_names: Vec<&str> = offered.iter().map(|include| include.name).collect();
    let asked = read.one("include", wrong).map(|list| names(&list)).unwrap_or_default();
    let strange: Vec<&str> = asked
        .iter()
        .map(String::as_str)
        .filter(|name| !offered_names.contains(name))
        .collect();
    if !strange.is_empty() {
        wrong.add("include", unknown("include", &strange, &offered_names));
    } else if asked.len() > max_include {
        wrong.add("include", format!("At most {max_include} includes per request."));
    }
    selection.includes = offered
        .iter()
        .copied()
        .filter(|include| asked.iter().any(|name| name == include.name))
        .collect();

    for (kind, list) in read.many("fields", wrong) {
        let nested = offered
            .iter()
            .filter_map(|include| include.resource)
            .find(|nested| nested.kind == kind);
        let own = resource.kind == kind;
        let allowed: Vec<&str> = match nested {
            _ if own => resource
                .shown(view)
                .map(|field| field.name)
                .chain(offered_names.clone())
                .collect(),
            Some(nested) => nested
                .shown(View { detail: false, ..view })
                .map(|field| field.name)
                .collect(),
            None => {
                let mut kinds = vec![resource.kind];
                kinds.extend(
                    offered
                        .iter()
                        .filter_map(|include| include.resource)
                        .map(|nested| nested.kind),
                );
                wrong.add("fields", unknown("fields type", &[kind], &kinds));
                continue;
            }
        };
        let chosen = names(list);
        let strange: Vec<&str> = chosen
            .iter()
            .map(String::as_str)
            .filter(|name| !allowed.contains(name))
            .collect();
        if !strange.is_empty() {
            wrong.add("fields", unknown(&format!("field of {kind}"), &strange, &allowed));
        } else if chosen.is_empty() {
            // Nothing chosen: every field, as without the parameter.
        } else if own {
            selection.fields.retain(|field| kept(field.name, &chosen));
            selection.includes.retain(|include| kept(include.name, &chosen));
        } else if let Some(nested) = nested {
            selection.nested.push((nested.kind, chosen));
        }
    }
    selection
}

#[cfg(test)]
mod tests {
    use super::super::resource::{Audience, Field, Include};
    use super::*;

    static BRAND: Resource = Resource {
        kind: "brand",
        table: "brands",
        texts: None,
        fields: &[Field::text("id"), Field::text("name"), Field::text("url")],
        includes: &[],
        filters: &[],
        sorts: &[],
    };

    static PRODUCT: Resource = Resource {
        kind: "product",
        table: "products",
        texts: None,
        fields: &[
            Field::text("id"),
            Field::text("sku"),
            Field::made("price", &["price"]),
            Field::words("content").on_detail(),
            Field::number("cost").for_admin(),
        ],
        includes: &[
            Include {
                name: "brand",
                resource: Some(&BRAND),
                columns: &["brand_id"],
                audience: Audience::Everyone,
            },
            Include {
                name: "images",
                resource: None,
                columns: &[],
                audience: Audience::Everyone,
            },
        ],
        filters: &[
            Filter::new("brand_id", Test::TextIs("brand_id")),
            Filter::new("price_min", Test::AtLeast("price")),
            Filter::new("status", Test::IntegerIs("status")).only_for(Audience::Admin),
        ],
        sorts: &["price", "sku"],
    };

    const LIST: View = View {
        admin: false,
        detail: false,
    };

    fn ask(view: View, sent: &[(&str, &str)]) -> Result<ApiQuery, String> {
        let pairs: Vec<(String, String)> = sent.iter().map(|(a, b)| ((*a).into(), (*b).into())).collect();
        ApiQuery::parse(&pairs, &PRODUCT, view, 1).map_err(|wrong| serde_json::to_string(&wrong).unwrap())
    }

    #[test]
    fn nothing_asked_gives_the_first_page_with_every_field() {
        let query = ask(LIST, &[("utm_source", "mail"), ("q", " "), ("filter[brand_id]", "")]).unwrap();
        assert_eq!(
            (query.page, query.size, query.sort, query.term.clone()),
            (1, 20, None, None)
        );
        assert!(query.filters.is_empty());
        assert!(query.selection.wants("price") && !query.selection.wants("content") && !query.selection.wants("cost"));
    }

    #[test]
    fn a_page_outside_the_limits_is_brought_inside() {
        let page = |number, size| {
            let query = ask(LIST, &[("page[number]", number), ("page[size]", size)]).unwrap();
            (query.page, query.size)
        };
        assert_eq!(page("3", "50"), (3, 50));
        assert_eq!(page("-2", "0"), (1, 1));
        assert_eq!(page("9000000000000000000", "5000"), (MAX_PAGE, MAX_PAGE_SIZE));
    }

    #[test]
    fn filters_and_order_are_read_as_what_they_compare() {
        let query = ask(
            LIST,
            &[
                ("filter[price_min]", "9.90"),
                ("filter[brand_id]", "b"),
                ("sort", "-price"),
            ],
        )
        .unwrap();
        assert_eq!(query.sort, Some(("price", true)));
        assert_eq!(
            query.filter("price_min"),
            Some(&FilterValue::Number("9.90".parse().unwrap()))
        );
        assert_eq!(query.filter("brand_id"), Some(&FilterValue::Text("b".into())));
    }

    #[test]
    fn what_the_route_does_not_know_is_refused_with_what_it_does() {
        for (sent, field, told) in [
            (("filter[status]", "1"), "filter", "Allowed: brand_id, price_min."),
            (("filter", "1"), "filter", "filter[<name>]"),
            (("filter[a][b]", "1"), "filter", "filter[<name>]"),
            (
                ("filter[price_min]", "abc"),
                "filter",
                "filter[price_min] must be a number",
            ),
            (("sort", "cost"), "sort", "Allowed: price, sku."),
            (("sort[]", "price"), "sort", "single value"),
            (("page[number]", "two"), "page", "whole number"),
            (("include", "supplier"), "include", "Allowed: brand, images."),
            (("include", "brand,images"), "include", "At most 1"),
            (
                ("fields[product]", "cost"),
                "fields",
                "Allowed: id, sku, price, brand, images.",
            ),
            (("fields[order]", "id"), "fields", "Allowed: product, brand."),
            (("fields", "id"), "fields", "fields[<name>]"),
            (("q", "a\0"), "q", "not text"),
        ] {
            let told_of = ask(LIST, &[sent]).expect_err(sent.0);
            assert!(
                told_of.contains(&format!("\"{field}\"")) && told_of.contains(told),
                "{told_of}"
            );
        }
        assert!(ask(LIST, &[("q", &"x".repeat(256))]).is_err());
    }

    #[test]
    fn an_administrator_follows_the_changes_and_a_visitor_does_not() {
        let admin = View { admin: true, ..LIST };
        let query = ask(admin, &[("updated_since", "2026-12-01"), ("filter[status]", "1")]).unwrap();
        let changes = query.changes.expect("changes");
        assert_eq!(
            (changes.since.to_string().as_str(), changes.after),
            ("2026-12-01T00:00:00", None)
        );
        assert_eq!(ask(admin, &[]).unwrap().changes, None);
        assert_eq!(ask(LIST, &[("updated_since", "2026-12-01")]).unwrap().changes, None);
        for sent in [
            vec![("updated_since", "soon")],
            vec![("updated_since[gte]", "2026-12-01")],
            vec![("updated_since", "2026-12-01"), ("sort", "price")],
            vec![("updated_since", "2026-12-01"), ("page[number]", "1")],
            vec![("updated_since", "2026-12-01"), ("page[after]", "x")],
            vec![("page[after]", "x")],
        ] {
            assert!(ask(admin, &sent).is_err(), "{sent:?}");
        }
    }

    #[test]
    fn a_list_without_end_is_not_gone_through() {
        let long = vec!["a"; MAX_NAMES + 1].join(",");
        let told = ask(LIST, &[("include", &long)]).unwrap_err();
        assert!(told.contains("\"query\"") && told.len() < 200, "{told}");
        let many: Vec<(&str, &str)> = vec![("filter[a]", "1"); MAX_NAMES + 1];
        assert!(ask(LIST, &many).is_err());
        let told = ask(LIST, &[("include", "a,b,c,d,e,f,g")]).unwrap_err();
        assert!(told.contains("a, b, c, d, e. Allowed"), "{told}");
    }

    #[test]
    fn chosen_fields_leave_the_rest_out() {
        let query = ask(
            LIST,
            &[
                ("fields[product]", "sku, brand"),
                ("include", "brand"),
                ("fields[brand]", "name"),
            ],
        )
        .unwrap();
        let chosen = &query.selection;
        assert!(chosen.wants("id") && chosen.wants("sku") && chosen.includes("brand") && !chosen.wants("price"));
        assert!(chosen.of(&BRAND).wants("name") && !chosen.of(&BRAND).wants("url"));
        let without = ask(LIST, &[("fields[product]", "sku"), ("include", "brand")]).unwrap();
        assert!(
            !without.selection.includes("brand"),
            "an include that was not chosen is not told"
        );
        assert!(ask(LIST, &[("fields[product]", "")]).unwrap().selection.wants("price"));
    }
}
