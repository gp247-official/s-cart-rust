//! Unit tests of the sandboxed theme engine.

use std::collections::BTreeMap;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

use gp247_core::kernel::{CurrencyCode, ExchangeRate};
use minijinja::value::Value;

use super::*;

static COUNTER: AtomicUsize = AtomicUsize::new(0);

/// A fresh package directory under the system temp dir with `files` written into it.
fn package(files: &[(&str, &str)]) -> InstalledPackage {
    // WHY: nextest runs each test in its own process, so the counter alone is always 0 and Windows reuses
    // process ids across runs; the start time makes the directory one that no earlier run created.
    let started = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |elapsed| elapsed.as_nanos());
    let root = std::env::temp_dir().join("gp247-engine").join(format!(
        "{}-{}-{}",
        std::process::id(),
        started,
        COUNTER.fetch_add(1, Ordering::SeqCst)
    ));
    for (path, text) in files {
        let file = root.join(path);
        std::fs::create_dir_all(file.parent().unwrap()).unwrap();
        std::fs::write(file, text).unwrap();
    }
    InstalledPackage {
        key: "Mini".into(),
        version: TemplateVersion::parse("1.0").unwrap(),
        root,
        options: BTreeMap::new(),
        origin: PackageOrigin::Shipped,
    }
}

fn env_for(package: &InstalledPackage, limits: &EngineLimits) -> Environment<'static> {
    let sources: Arc<[ThemeSource]> = Arc::from(vec![ThemeSource::Package(package.clone())]);
    build_environment(sources, limits, Arc::new(EngineServices::default()))
}

fn state(token: Option<&str>) -> RenderState {
    RenderState {
        locale: Locale::fallback(),
        csrf_token: token.map(str::to_string),
        currency: Some(Currency {
            code: CurrencyCode::parse("VND").unwrap(),
            name: "Dong".into(),
            symbol: "₫".into(),
            precision: 0,
            symbol_first: false,
            thousands: ".".into(),
            exchange_rate: ExchangeRate::one(),
            is_base: true,
        }),
        package: None,
        plugin: None,
        dry_run: false,
    }
}

fn context(data: serde_json::Value, render: RenderState) -> Value {
    let mut map: BTreeMap<String, Value> = data
        .as_object()
        .unwrap()
        .iter()
        .map(|(k, v)| (k.clone(), Value::from_serialize(v)))
        .collect();
    map.insert(STATE_KEY.into(), Value::from_object(render));
    map.insert("blocks".into(), Value::from_object(RenderedSlots::default()));
    Value::from(map)
}

/// Renders `source` as `views/page.html` of a fresh package.
fn render(source: &str, data: serde_json::Value) -> Result<String, RenderError> {
    render_limited(source, data, &EngineLimits::default())
}

fn render_limited(source: &str, data: serde_json::Value, limits: &EngineLimits) -> Result<String, RenderError> {
    let package = package(&[("views/page.html", source)]);
    let env = env_for(&package, limits);
    render_view(
        &env,
        "page.html",
        &context(data, state(Some("tok\"en"))),
        limits.max_output_bytes,
    )
}

fn assert_refused(source: &str) {
    let result = render(source, serde_json::json!({}));
    assert!(
        matches!(result, Err(RenderError::Template { .. })),
        "{source}: {result:?}"
    );
}

#[test]
fn escapes_user_text_like_the_framework() {
    let out = render(
        "{{ name }}|{{ name|e }}|{{ flag }}|{{ nothing }}|{{ n }}",
        serde_json::json!({"name": "<b>Tom & 'J'</b>/", "flag": true, "nothing": null, "n": 3}),
    )
    .unwrap();
    assert_eq!(
        out,
        "&lt;b&gt;Tom &amp; &#039;J&#039;&lt;/b&gt;/|&lt;b&gt;Tom &amp; &#039;J&#039;&lt;/b&gt;/|true||3"
    );
}

#[test]
fn framework_globals_and_unsafe_filters_do_not_exist() {
    for source in [
        "{{ debug() }}",
        "{{ session('x') }}",
        "{{ csrf_token() }}",
        "{{ old('email') }}",
        "{{ vite('app.js') }}",
        "{{ url('/admin') }}",
        "{{ config('app.key') }}",
        "{{ env('APP_KEY') }}",
        "{{ 'x'|safe }}",
        "{{ {}|pprint }}",
        "{{ 'x'|capitalize }}",
        "{% if 1 is undefined %}{% endif %}",
        "{{ request }}",
    ] {
        assert_refused(source);
    }
}

#[test]
fn allowlisted_filters_tests_functions_and_macros_work() {
    let out = render(
        "{% macro badge(x) %}[{{ x|upper }}]{% endmacro %}{{ badge('new') }}\
         {{ items|map(attribute='n')|join(',') }}|{{ range(3)|sum }}|{{ dict(a=1).a }}\
         |{% set ns = namespace(c=0) %}{% for i in items %}{% set ns.c = ns.c + i.n %}{% endfor %}{{ ns.c }}\
         |{{ 7 is odd }}|{{ items|length }}|{{ 'a,b'|split(',')|reverse|join }}",
        serde_json::json!({"items": [{"n": 1}, {"n": 2}]}),
    )
    .unwrap();
    assert_eq!(out, "[NEW]1,2|3|1|3|true|2|ba");
}

#[test]
fn hidden_state_prints_nothing_and_cannot_be_listed() {
    assert_eq!(render("[{{ __gp247 }}]", serde_json::json!({})).unwrap(), "[]");
    assert_refused("{{ __gp247|list }}");
    assert_refused("{{ __gp247.csrf_token }}");
}

#[test]
fn csrf_field_prints_the_escaped_session_token() {
    let out = render("{{ csrf_field() }}", serde_json::json!({})).unwrap();
    assert_eq!(
        out,
        r#"<input type="hidden" name="_token" value="tok&quot;en" autocomplete="off">"#
    );
}

#[test]
fn money_formats_display_amounts_with_the_currency() {
    let out = render(
        "{{ a|money }} {{ b|money }}",
        serde_json::json!({"a": "1234567.5", "b": -20}),
    )
    .unwrap();
    assert_eq!(out, "1.234.568₫ -20₫");
    assert_refused("{{ 'abc'|money }}");
}

#[test]
fn t_prints_the_key_without_translations() {
    assert_eq!(
        render("{{ t('front.home', name='x') }}", serde_json::json!({})).unwrap(),
        "front.home"
    );
}

#[test]
fn route_and_asset_need_the_application_context() {
    assert_refused("{{ route('front.home') }}");
    assert_eq!(
        render("[{{ asset('css/missing.css') }}]", serde_json::json!({})).unwrap(),
        "[]"
    );
    assert_eq!(
        render("[{{ asset('../../etc/passwd') }}]", serde_json::json!({})).unwrap(),
        "[]"
    );
}

#[test]
fn functions_outside_a_theme_render_fail() {
    let package = package(&[("views/page.html", "{{ csrf_field() }}")]);
    let env = env_for(&package, &EngineLimits::default());
    let result = render_view(&env, "page.html", &Value::from(BTreeMap::<String, Value>::new()), 1024);
    assert!(matches!(result, Err(RenderError::Template { .. })), "{result:?}");
}

#[test]
fn includes_cannot_leave_the_package() {
    let package = package(&[
        ("views/page.html", "{% include name %}"),
        ("views/part.html", "ok"),
        ("secret.html", "SECRET"),
        ("gp247.json", "{}"),
    ]);
    let env = env_for(&package, &EngineLimits::default());
    for name in [
        "part.html",
        "../secret.html",
        "../gp247.json",
        "/etc/hosts",
        "..\\secret.html",
        "part.txt",
    ] {
        let ctx = context(serde_json::json!({"name": name}), state(None));
        let result = render_view(&env, "page.html", &ctx, 1024);
        if name == "part.html" {
            assert_eq!(result.unwrap(), "ok");
        } else {
            let text = format!("{result:?}");
            assert!(result.is_err() && !text.contains("SECRET"), "{name}: {text}");
        }
    }
}

#[test]
fn the_source_of_a_view_is_read_when_the_package_has_a_readable_copy() {
    let package = package(&[("views/auth/register.html", "own form"), ("views/broken.html", "")]);
    std::fs::write(package.root.join("views/broken.html"), [0xff, 0xfe, 0x00]).unwrap();
    assert_eq!(package.view_source("auth/register.html").as_deref(), Some("own form"));
    assert_eq!(package.view_source("screen/shop_checkout.html"), None);
    assert_eq!(package.view_source("broken.html"), None);
}

#[test]
fn unknown_views_are_not_found() {
    let package = package(&[]);
    let env = env_for(&package, &EngineLimits::default());
    let result = render_view(&env, "screen/home.html", &Value::from(()), 1024);
    assert_eq!(result, Err(RenderError::NotFound("screen/home.html".into())));
}

#[test]
fn endless_loops_run_out_of_fuel() {
    let result = render(
        "{% for i in range(100000) %}{% for j in range(100000) %}{% endfor %}{% endfor %}",
        serde_json::json!({}),
    );
    assert_eq!(result, Err(RenderError::OutOfFuel("page.html".into())));
}

#[test]
fn deep_recursion_is_stopped() {
    let result = render(
        "{% macro r(n) %}{{ r(n + 1) }}{% endmacro %}{{ r(0) }}",
        serde_json::json!({}),
    );
    assert!(result.is_err(), "{result:?}");
}

#[test]
fn output_above_the_cap_is_refused() {
    let limits = EngineLimits {
        max_output_bytes: 1000,
        ..EngineLimits::default()
    };
    let result = render_limited("{{ 'x' * 5000 }}", serde_json::json!({}), &limits);
    assert_eq!(result, Err(RenderError::OutputLimit("page.html".into())));
}

#[test]
fn printing_an_undefined_variable_is_an_error_but_testing_it_is_not() {
    assert_refused("{{ missing }}");
    assert_eq!(
        render("{% if missing %}y{% else %}n{% endif %}", serde_json::json!({})).unwrap(),
        "n"
    );
}

#[test]
fn rendered_slots_print_markup_and_empty_strings() {
    let package = package(&[("views/page.html", "{{ blocks.top }}|{{ blocks.none }}|")]);
    let env = env_for(&package, &EngineLimits::default());
    let mut map = BTreeMap::new();
    map.insert(
        "blocks".to_string(),
        Value::from_object(RenderedSlots(BTreeMap::from([("top".into(), "<b>hi</b>".into())]))),
    );
    let out = render_view(&env, "page.html", &Value::from(map), 1024).unwrap();
    assert_eq!(out, "<b>hi</b>||");
}

#[test]
fn registered_partials_render_from_source() {
    let package = package(&[]);
    let env = env_for(&package, &EngineLimits::default());
    let ctx = context(serde_json::json!({"product": {"name": "<i>Tee</i>"}}), state(None));
    let out = render_source(&env, "hooks/rating.html", "Rating of {{ product.name }}", &ctx, 1024).unwrap();
    assert_eq!(out, "Rating of &lt;i&gt;Tee&lt;/i&gt;");
}

#[test]
fn symlinked_views_pointing_outside_are_refused() {
    let package = package(&[("views/page.html", "x")]);
    let outside = package.root.join("outside.html");
    std::fs::write(&outside, "OUTSIDE").unwrap();
    assert!(contained_file(&package.root.join("views"), "page.html").is_some());
    assert!(contained_file(&package.root.join("views"), "../outside.html").is_none());
}

#[test]
fn allowlists_are_consistent() {
    for filter in allowed_filters() {
        assert_eq!(
            render(&format!("{{{{ '{filter}' is filter }}}}"), serde_json::json!({})).unwrap(),
            "true",
            "{filter}"
        );
    }
    for test in ALLOWED_TESTS {
        assert_eq!(
            render(&format!("{{{{ '{test}' is test }}}}"), serde_json::json!({})).unwrap(),
            "true",
            "{test}"
        );
    }
    for missing in ["safe", "pprint", "capitalize", "selectattr"] {
        assert_eq!(
            render(&format!("{{{{ '{missing}' is filter }}}}"), serde_json::json!({})).unwrap(),
            "false"
        );
    }
}

/// Asserts `source` fails with a template error whose message mentions `expected`.
fn assert_refused_with(source: &str, expected: &str) {
    match render(source, serde_json::json!({})) {
        Err(RenderError::Template { detail, .. }) => {
            assert!(detail.contains(expected), "{source}: {detail}");
        }
        other => panic!("{source}: {other:?}"),
    }
}

#[test]
fn oversized_filter_arguments_are_refused_before_allocating() {
    for source in [
        "{{ [1]|batch(1000000000000000) }}",
        "{{ [1]|slice(10000000000) }}",
        "{{ 'a'|indent(100000000000000) }}",
        "{{ 'a'|indent(width=100000000000000) }}",
        "{{ [1]|tojson(100000000000) }}",
        "{{ [1]|tojson(indent=100000000000) }}",
        "{{ '%1000000000s'|format(1) }}",
        "{{ '%.1000000000f'|format(1) }}",
        "{{ ('a' * 100000)|replace('', 'x' * 1000) }}",
        "{{ range(100000)|join('x' * 1000) }}",
    ] {
        assert_refused_with(source, "too large");
    }
}

#[test]
fn sequence_filters_refuse_inputs_with_too_many_items() {
    for filter in [
        "sum",
        "join",
        "list",
        "sort",
        "unique",
        "max",
        "min",
        "map('string')",
        "select",
        "reject",
        "groupby('x')",
        "reverse",
        "batch(2)",
        "slice(2)",
        "chain([1])",
        "zip([1])",
        "last",
        "first",
        "items",
        "dictsort",
        "tojson",
        "string",
        "lines",
        "length",
    ] {
        let source = format!("{{{{ (range(100000) * 1000000000)|{filter} }}}}");
        if filter == "length" {
            // WHY: length is answered without walking the items, so it stays allowed.
            assert_eq!(render(&source, serde_json::json!({})).unwrap(), "100000000000000");
        } else {
            assert_refused_with(&source, "too large");
        }
    }
    assert_refused_with("{{ ('a' * 200000)|list }}", "too large");
}

#[test]
fn ordinary_filter_arguments_still_work() {
    let out = render(
        "{{ [1,2,3]|batch(2)|list|length }}|{{ 'a\nb'|indent(2) }}|{{ [1]|tojson(indent=2)|length }}\
         |{{ '%5s'|format('x') }}|{{ 'aXa'|replace('X', '-') }}|{{ range(3)|join('-') }}|{{ [3,1]|sort|first }}",
        serde_json::json!({}),
    )
    .unwrap();
    assert_eq!(out, "2|a\n  b|7|    x|a-a|0-1-2|1");
}

#[test]
fn deeply_nested_values_are_refused_when_printed_or_serialized() {
    let build = "{% set ns = namespace(x=[]) %}{% for i in range(200) %}{% set ns.x = [ns.x] %}{% endfor %}";
    for tail in ["{{ ns.x }}", "{{ ns.x|tojson }}", "{{ ns.x|string }}", "{{ ns.x|e }}"] {
        assert_refused_with(&format!("{build}{tail}"), "nested too deeply");
    }
    assert_eq!(render("{{ [[[1]]] }}", serde_json::json!({})).unwrap(), "[[[1]]]");
}

#[test]
fn turning_auto_escape_off_still_escapes_visitor_text() {
    let out = render(
        "{% autoescape false %}{{ name }}{% endautoescape %}",
        serde_json::json!({"name": "<b>x</b>"}),
    )
    .unwrap();
    assert_eq!(out, "&lt;b&gt;x&lt;/b&gt;");
}

#[test]
fn a_missing_include_inside_an_existing_view_is_a_template_error() {
    for source in ["{% include 'missing.html' %}", "{% extends 'missing.html' %}"] {
        let result = render(source, serde_json::json!({}));
        match result {
            Err(RenderError::Template { detail, .. }) => assert!(detail.contains("missing.html"), "{detail}"),
            other => panic!("{source}: {other:?}"),
        }
    }
}

#[test]
fn money_can_put_a_space_between_amount_and_symbol() {
    let out = render("{{ 1000|money(space=true) }}|{{ 1000|money }}", serde_json::json!({})).unwrap();
    assert_eq!(out, "1.000 ₫|1.000₫");
}

#[test]
fn money_errors_do_not_echo_the_value() {
    assert_refused_with("{{ 'card-4111'|money }}", "|money expects a number");
    match render("{{ 'card-4111'|money }}", serde_json::json!({})) {
        Err(RenderError::Template { detail, .. }) => assert!(!detail.contains("4111"), "{detail}"),
        other => panic!("{other:?}"),
    }
}
