//! Builtin filters, tests and functions kept in the theme sandbox. Filters whose native work or allocation grows
//! with an argument or with the input are wrapped: fuel only counts template instructions, so a single filter call
//! must not allocate without bound or walk an endless sequence.
// @aidlc-unit frontend-template-dev
// @aidlc-story US-frontend-template-dev-jinja-package-format
// @aidlc-adr ADR-frontend-template-dev-theme-sandbox-engine

use std::borrow::Cow;

use minijinja::value::{Kwargs, Rest, StringInput, Value, ValueKind};
use minijinja::{Environment, Error, ErrorKind, State};

/// Most items a filter may walk (the same bound MiniJinja puts on `range`).
pub const MAX_SEQUENCE_ITEMS: usize = 100_000;
/// Largest size argument (`batch`, `slice`, `indent`, `tojson` indent, format width or precision).
pub const MAX_SIZE_ARGUMENT: usize = 1_000;
/// Largest string a filter may produce (16 MB).
pub const MAX_STRING_BYTES: usize = 16 * 1024 * 1024;
/// Deepest nesting of lists and maps a template may print or serialize.
pub const MAX_VALUE_DEPTH: usize = 64;
/// Most nodes the nesting check walks before it gives up.
const MAX_WALKED_NODES: usize = 1_000_000;

/// Registers the builtin filters, tests and functions of the allowlist on `env`.
///
/// AI-DLC: unit frontend-template-dev · story US-frontend-template-dev-jinja-package-format
pub fn add_builtins(env: &mut Environment<'static>) {
    add_plain_filters(env);
    add_shape_filters(env);
    add_reducing_filters(env);
    add_text_filters(env);
    add_tests(env);
    env.add_function("range", minijinja::functions::range);
    env.add_function("dict", minijinja::functions::dict);
    env.add_function("namespace", minijinja::functions::namespace);
}

/// Filters whose cost is bounded by their input value alone (one value, or one string already in memory).
fn add_plain_filters(env: &mut Environment<'static>) {
    use minijinja::filters as f;
    env.add_filter("abs", f::abs);
    env.add_filter("attr", f::attr);
    env.add_filter("bool", f::bool);
    env.add_filter("count", f::length);
    env.add_filter("d", f::default);
    env.add_filter("default", f::default);
    env.add_filter("float", f::float);
    env.add_filter("int", f::int);
    env.add_filter("length", f::length);
    env.add_filter("lower", f::lower);
    env.add_filter("round", f::round);
    env.add_filter("split", f::split);
    env.add_filter("title", f::title);
    env.add_filter("trim", f::trim);
    env.add_filter("upper", f::upper);
    env.add_filter("urlencode", f::urlencode);
}

/// Filters that regroup or pick from a sequence, behind the sandbox bounds.
fn add_shape_filters(env: &mut Environment<'static>) {
    use minijinja::filters as f;
    env.add_filter(
        "batch",
        |state: &State, value: Value, count: usize, fill: Option<Value>| {
            check_items(&value)?;
            check_size(count, "the batch size")?;
            f::batch(state, value, count, fill)
        },
    );
    env.add_filter(
        "slice",
        |state: &State, value: Value, count: usize, fill: Option<Value>| {
            check_items(&value)?;
            check_size(count, "the slice count")?;
            f::slice(state, value, count, fill)
        },
    );
    env.add_filter("chain", |state: &State, value: Value, others: Rest<Value>| {
        check_all(&value, &others)?;
        f::chain(state, value, others)
    });
    env.add_filter("zip", |state: &State, value: Value, others: Rest<Value>| {
        check_all(&value, &others)?;
        f::zip(state, value, others)
    });
    env.add_filter("dictsort", |value: &Value, kwargs: Kwargs| {
        check_items(value)?;
        f::dictsort(value, kwargs)
    });
    env.add_filter("items", |value: &Value| {
        check_items(value)?;
        f::items(value)
    });
    env.add_filter("first", |value: &Value| {
        check_items(value)?;
        f::first(value)
    });
    env.add_filter("last", |value: Value| {
        check_items(&value)?;
        f::last(value)
    });
    env.add_filter("reverse", |value: &Value| {
        check_items(value)?;
        f::reverse(value)
    });
}

/// Filters that walk a whole sequence to build or reduce it, behind the sandbox bounds.
fn add_reducing_filters(env: &mut Environment<'static>) {
    use minijinja::filters as f;
    env.add_filter("list", |state: &State, value: Value| {
        check_items(&value)?;
        f::list(state, value)
    });
    env.add_filter("sum", |state: &State, value: Value| {
        check_items(&value)?;
        f::sum(state, value)
    });
    env.add_filter("min", |state: &State, value: Value| {
        check_items(&value)?;
        f::min(state, value)
    });
    env.add_filter("max", |state: &State, value: Value| {
        check_items(&value)?;
        f::max(state, value)
    });
    env.add_filter("sort", |state: &State, value: Value, kwargs: Kwargs| {
        check_items(&value)?;
        f::sort(state, value, kwargs)
    });
    env.add_filter("unique", |state: &State, value: Value, kwargs: Kwargs| {
        check_items(&value)?;
        f::unique(state, value, kwargs)
    });
    env.add_filter("groupby", |value: Value, attribute: Option<&str>, kwargs: Kwargs| {
        check_items(&value)?;
        f::groupby(value, attribute, kwargs)
    });
    env.add_filter("map", |state: &State, value: Value, args: Rest<Value>| {
        check_items(&value)?;
        f::map(state, value, args)
    });
    env.add_filter(
        "select",
        |state: &State, value: Value, test: Option<Cow<'_, str>>, args: Rest<Value>| {
            check_items(&value)?;
            f::select(state, value, test, args)
        },
    );
    env.add_filter(
        "reject",
        |state: &State, value: Value, test: Option<Cow<'_, str>>, args: Rest<Value>| {
            check_items(&value)?;
            f::reject(state, value, test, args)
        },
    );
}

/// Filters that build text, behind the sandbox bounds.
fn add_text_filters(env: &mut Environment<'static>) {
    use minijinja::filters as f;
    env.add_filter("lines", |value: &Value| {
        check_items(value)?;
        f::lines(value)
    });
    env.add_filter("string", |state: &State, value: &Value| {
        check_printable(value)?;
        f::string(state, value)
    });
    env.add_filter("join", bounded_join);
    env.add_filter("replace", bounded_replace);
    env.add_filter("indent", bounded_indent);
    env.add_filter("tojson", bounded_tojson);
    env.add_filter("format", bounded_format);
}

/// The builtin tests of the allowlist (all constant cost).
fn add_tests(env: &mut Environment<'static>) {
    use minijinja::tests as t;
    for (name, test) in [
        ("boolean", t::is_boolean as fn(&Value) -> bool),
        ("defined", t::is_defined),
        ("escaped", t::is_safe),
        ("false", t::is_false),
        ("float", t::is_float),
        ("integer", t::is_integer),
        ("iterable", t::is_iterable),
        ("mapping", t::is_mapping),
        ("none", t::is_none),
        ("number", t::is_number),
        ("safe", t::is_safe),
        ("sequence", t::is_sequence),
        ("string", t::is_string),
        ("true", t::is_true),
    ] {
        env.add_test(name, test);
    }
    env.add_test("even", t::is_even);
    env.add_test("odd", t::is_odd);
    env.add_test("lower", t::is_lower);
    env.add_test("upper", t::is_upper);
    env.add_test("eq", t::is_eq);
    env.add_test("equalto", t::is_eq);
    env.add_test("ne", t::is_ne);
    env.add_test("lt", t::is_lt);
    env.add_test("le", t::is_le);
    env.add_test("gt", t::is_gt);
    env.add_test("ge", t::is_ge);
    env.add_test("in", t::is_in);
    env.add_test("sameas", t::is_sameas);
    env.add_test("filter", t::is_filter);
    env.add_test("test", t::is_test);
}

/// `|join`, refusing results whose separators alone pass the string bound.
fn bounded_join(state: &State, value: &Value, joiner: Option<StringInput<'_>>) -> Result<Value, Error> {
    let items = check_items(value)?;
    let separator = joiner.as_ref().map_or(0, |joiner| joiner.as_str().len());
    check_string_len(items.saturating_mul(separator), "the joined string")?;
    minijinja::filters::join(state, value, joiner)
}

/// `|replace`, refusing results that would pass the string bound.
fn bounded_replace(
    state: &State,
    value: StringInput<'_>,
    from: StringInput<'_>,
    to: StringInput<'_>,
) -> Result<Value, Error> {
    let text = value.as_str();
    let hits = if from.as_str().is_empty() {
        text.chars().count().saturating_add(1)
    } else {
        text.matches(from.as_str()).count()
    };
    check_string_len(
        text.len().saturating_add(hits.saturating_mul(to.as_str().len())),
        "the replaced string",
    )?;
    minijinja::filters::replace(state, value, from, to)
}

/// `|indent`, refusing large widths and results that would pass the string bound.
fn bounded_indent(
    value: StringInput<'_>,
    width: Option<usize>,
    first: Option<bool>,
    blank: Option<bool>,
    kwargs: Kwargs,
) -> Result<Value, Error> {
    let size = match width {
        Some(width) => width,
        None => kwargs.peek::<Option<usize>>("width")?.unwrap_or(4),
    };
    check_size(size, "the indent width")?;
    let lines = value.as_str().lines().count().saturating_add(1);
    check_string_len(
        value.as_str().len().saturating_add(lines.saturating_mul(size)),
        "the indented string",
    )?;
    minijinja::filters::indent(value, width, first, blank, kwargs)
}

/// `|tojson`, refusing large indents, long sequences and deep nesting.
fn bounded_tojson(value: &Value, indent: Option<Value>, kwargs: Kwargs) -> Result<Value, Error> {
    let size = match &indent {
        Some(indent) => indent.clone(),
        None => kwargs.peek::<Option<Value>>("indent")?.unwrap_or_default(),
    };
    if size.kind() == ValueKind::Number {
        check_size(usize::try_from(size).unwrap_or(usize::MAX), "the JSON indent")?;
    }
    check_printable(value)?;
    minijinja::filters::tojson(value, indent, kwargs)
}

/// `|format`, refusing widths and precisions above the size bound and `*` (a width read from the arguments).
fn bounded_format(state: &State, format: &Value, args: Rest<Value>) -> Result<Value, Error> {
    if let Some(text) = format.as_str() {
        check_format_string(text)?;
    }
    for arg in args.iter() {
        check_printable(arg)?;
    }
    minijinja::filters::format(state, format, args)
}

/// Checks every number of every `%` conversion in a printf-style format string.
fn check_format_string(format: &str) -> Result<(), Error> {
    let mut chars = format.chars().peekable();
    while let Some(c) = chars.next() {
        if c != '%' {
            continue;
        }
        let mut number = 0usize;
        while let Some(&next) = chars.peek() {
            match next {
                '0'..='9' => {
                    number = number
                        .saturating_mul(10)
                        .saturating_add(next.to_digit(10).map_or(0, |d| d as usize));
                    check_size(number, "a format width")?;
                }
                '*' => return Err(too_large("a format width read from the arguments")),
                '-' | '+' | ' ' | '#' | '.' => number = 0,
                _ => break,
            }
            chars.next();
        }
        // WHY: consume the conversion letter so `%%` does not start a new conversion.
        chars.next();
    }
    Ok(())
}

/// Number of items `value` would yield, failing above [`MAX_SEQUENCE_ITEMS`]. Strings count their characters;
/// single values count as one. Counting walks at most one item past the bound, so a sequence that reports a
/// wrong length cannot slip through.
///
/// # Errors
///
/// An `InvalidOperation` error saying the sequence is too large.
///
/// AI-DLC: unit frontend-template-dev · story US-frontend-template-dev-jinja-package-format
pub fn check_items(value: &Value) -> Result<usize, Error> {
    let count = match value.kind() {
        ValueKind::String => value.as_str().map_or(0, str::len),
        ValueKind::Seq | ValueKind::Map | ValueKind::Iterable => match value.try_iter() {
            Ok(iter) => iter.take(MAX_SEQUENCE_ITEMS + 1).count(),
            Err(_) => 0,
        },
        _ => 1,
    };
    if count > MAX_SEQUENCE_ITEMS {
        Err(too_large("the sequence"))
    } else {
        Ok(count)
    }
}

/// Checks a value that is about to be turned into text as a whole: lists and maps must stay within
/// [`MAX_VALUE_DEPTH`] levels and [`MAX_SEQUENCE_ITEMS`] items per level.
///
/// # Errors
///
/// An `InvalidOperation` error saying the value is nested too deeply or too large.
///
/// AI-DLC: unit frontend-template-dev · story US-frontend-template-dev-jinja-package-format
pub fn check_printable(value: &Value) -> Result<(), Error> {
    if !is_container(value) {
        return Ok(());
    }
    let mut pending = vec![(value.clone(), 0usize)];
    let mut walked = 0usize;
    while let Some((node, depth)) = pending.pop() {
        if depth >= MAX_VALUE_DEPTH {
            return Err(Error::new(
                ErrorKind::InvalidOperation,
                format!("the value is nested too deeply for a theme (more than {MAX_VALUE_DEPTH} levels)"),
            ));
        }
        check_items(&node)?;
        let Ok(children) = node.try_iter() else {
            continue;
        };
        let is_map = node.kind() == ValueKind::Map;
        for child in children {
            walked += 1;
            if walked > MAX_WALKED_NODES {
                return Err(too_large("the value"));
            }
            let child = if is_map {
                node.get_item(&child).unwrap_or_default()
            } else {
                child
            };
            if is_container(&child) {
                pending.push((child, depth + 1));
            }
        }
    }
    Ok(())
}

/// Whether `value` holds other values.
fn is_container(value: &Value) -> bool {
    matches!(value.kind(), ValueKind::Seq | ValueKind::Map | ValueKind::Iterable)
}

/// Checks `value` and every value in `others`.
fn check_all(value: &Value, others: &[Value]) -> Result<(), Error> {
    check_items(value)?;
    others.iter().try_for_each(|other| check_items(other).map(|_| ()))
}

/// Fails when a size argument passes [`MAX_SIZE_ARGUMENT`].
fn check_size(size: usize, what: &str) -> Result<(), Error> {
    if size > MAX_SIZE_ARGUMENT {
        Err(too_large(what))
    } else {
        Ok(())
    }
}

/// Fails when a string about to be built passes [`MAX_STRING_BYTES`].
fn check_string_len(len: usize, what: &str) -> Result<(), Error> {
    if len > MAX_STRING_BYTES {
        Err(too_large(what))
    } else {
        Ok(())
    }
}

/// The error of every sandbox bound.
fn too_large(what: &str) -> Error {
    Error::new(ErrorKind::InvalidOperation, format!("{what} is too large for a theme"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn format_strings_are_checked_per_conversion() {
        assert!(check_format_string("%5s %-10.2f %% %(name)s %03d").is_ok());
        assert!(check_format_string("%1001s").is_err());
        assert!(check_format_string("%.1001f").is_err());
        assert!(check_format_string("%*d").is_err());
        assert!(check_format_string("100%%").is_ok());
    }

    #[test]
    fn items_count_strings_sequences_and_single_values() {
        assert_eq!(check_items(&Value::from("abc")).unwrap(), 3);
        assert_eq!(check_items(&Value::from(vec![1, 2])).unwrap(), 2);
        assert_eq!(check_items(&Value::from(7)).unwrap(), 1);
        assert!(check_items(&Value::from(vec![0u8; MAX_SEQUENCE_ITEMS + 1])).is_err());
    }

    #[test]
    fn printable_values_are_shallow_enough() {
        let mut value = Value::from(1);
        for _ in 0..MAX_VALUE_DEPTH {
            value = Value::from(vec![value]);
        }
        assert!(check_printable(&value).is_ok());
        let deeper = Value::from(vec![value]);
        assert!(check_printable(&deeper).is_err());
        let map = Value::from_serialize(serde_json::json!({"a": {"b": [1, {"c": 2}]}}));
        assert!(check_printable(&map).is_ok());
    }

    /// Renders `source` in an empty environment holding only the sandbox builtins.
    fn render(source: &str) -> String {
        let mut env = Environment::empty();
        add_builtins(&mut env);
        env.render_str(source, minijinja::context! {}).unwrap()
    }

    #[test]
    fn bounded_filters_behave_like_the_engine_filters_on_ordinary_input() {
        let cases = [
            ("{{ [1, 2, 3]|slice(2)|list }}", "[[1, 2], [3]]"),
            ("{{ [1]|chain([2])|list }}", "[1, 2]"),
            ("{{ [1, 2]|zip(['a', 'b'])|list }}", "[[1, \"a\"], [2, \"b\"]]"),
            ("{{ {'b': 1, 'a': 2}|dictsort }}", "[[\"a\", 2], [\"b\", 1]]"),
            ("{{ {'a': 1}|items|list }}", "[[\"a\", 1]]"),
            ("{{ [4, 5]|first }}-{{ [4, 5]|last }}", "4-5"),
            ("{{ [3, 1, 2]|min }}-{{ [3, 1, 2]|max }}", "1-3"),
            ("{{ [1, 1, 2]|unique|list }}", "[1, 2]"),
            ("{{ [{'k': 1}, {'k': 1}]|groupby('k')|length }}", "1"),
            ("{{ [1, 2, 3, 4]|select('odd')|list }}", "[1, 3]"),
            ("{{ [1, 2, 3, 4]|reject('odd')|list }}", "[2, 4]"),
            ("{{ 'a\nb'|lines|list }}", "[\"a\", \"b\"]"),
        ];
        for (source, expected) in cases {
            assert_eq!(render(source), expected, "{source}");
        }
    }
}
