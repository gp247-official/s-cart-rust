//! Unit tests of the package validator.

use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

use super::*;
use crate::frontend_template_dev::application::render::base_views;
use crate::frontend_template_dev::application::routes::ThemeRoutes;
use crate::frontend_template_dev::application::theme_host::EngineServices;

static COUNTER: AtomicUsize = AtomicUsize::new(0);

const MANIFEST_OK: &str = r##"{"configKey":"Mini","name":"Mini","version":"1.0","jinja":{"dataMap":"1",
    "screens":["screen/home","screen/page_detail","screen/notfound"],"blocks":["promo"],
    "options":[{"key":"primary_color","type":"color","default":"#112233"}]}}"##;

const LAYOUT: &str = "<html><body>{{ blocks.top }}{% block main %}{% endblock %}<a href=\"{{ route('front.home') }}\">{{ store.name }}</a></body></html>";

/// A package directory with `files` written into it.
fn package_dir(files: &[(&str, &str)]) -> PathBuf {
    // WHY: nextest runs each test in its own process, so the counter alone is always 0 and Windows reuses
    // process ids across runs; the start time makes the directory one that no earlier run created.
    let started = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |elapsed| elapsed.as_nanos());
    let root = std::env::temp_dir().join("gp247-validate").join(format!(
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
    root
}

/// The smallest valid package, with `extra` files added or replaced.
fn minimal(extra: &[(&'static str, &'static str)]) -> PathBuf {
    let mut files: BTreeMap<&str, &str> = BTreeMap::from([
        ("gp247.json", MANIFEST_OK),
        ("views/layout.html", LAYOUT),
        (
            "views/screen/home.html",
            "{% extends \"layout.html\" %}{% block main %}{{ title }}{% endblock %}",
        ),
        (
            "views/screen/page_detail.html",
            "{% extends \"layout.html\" %}{% block main %}<h1>{{ page.title }}</h1>{{ page.content_html }}{% endblock %}",
        ),
        (
            "views/screen/notfound.html",
            "{% extends \"layout.html\" %}{% block main %}{{ t('front.page_not_found') }}{% endblock %}",
        ),
        ("views/blocks/promo.html", "<div>{{ store.name }}</div>"),
        ("public/css/app.css", "body{}"),
    ]);
    files.extend(extra.iter().copied());
    package_dir(&files.into_iter().collect::<Vec<_>>())
}

fn services() -> Arc<EngineServices> {
    let mut routes = ThemeRoutes::default();
    routes
        .register("front.home", "test", Arc::new(|_| Ok("/".to_string())))
        .unwrap();
    Arc::new(EngineServices {
        routes: Arc::new(routes),
        base_public: Some(crate::frontend_template_dev::application::render::base_public()),
        ..EngineServices::default()
    })
}

fn validate(dir: &Path) -> Result<ValidatedPackage, Vec<String>> {
    validate_package(dir, services(), &EngineLimits::default())
}

fn assert_refused(dir: &Path, expected: &str) {
    let problems = validate(dir).expect_err("package should be refused");
    assert!(
        problems.iter().any(|p| p.contains(expected)),
        "expected `{expected}` in {problems:#?}"
    );
}

#[test]
fn the_smallest_package_is_accepted_with_its_files() {
    let package = validate(&minimal(&[])).unwrap();
    assert_eq!(package.manifest.config_key, "Mini");
    assert!(package.files.contains(&"views/screen/home.html".to_string()));
    assert!(package.files.contains(&"public/css/app.css".to_string()));
    assert!(package.bytes > 0);
}

#[test]
fn a_manifest_without_the_jinja_section_is_refused() {
    let dir = minimal(&[("gp247.json", r#"{"configKey":"Mini","name":"Mini","version":"1.0"}"#)]);
    assert_refused(&dir, "jinja");
}

#[test]
fn missing_or_broken_manifests_are_refused() {
    assert_refused(&package_dir(&[("views/layout.html", "x")]), "gp247.json is missing");
    assert_refused(&minimal(&[("gp247.json", "{broken")]), "gp247.json");
    assert_refused(
        &minimal(&[(
            "gp247.json",
            r#"{"configKey":"Mini","name":"Mini","version":"x","jinja":{"dataMap":"1"}}"#,
        )]),
        "version",
    );
}

#[test]
fn files_outside_the_allowlist_are_refused() {
    assert_refused(&minimal(&[("views/screen/home.php", "<?php")]), "views/screen/home.php");
    assert_refused(&minimal(&[("public/run.exe", "MZ")]), "public/run.exe");
    assert_refused(&minimal(&[(".env", "APP_KEY=x")]), ".env");
    assert_refused(&minimal(&[("Provider.php", "<?php")]), "Provider.php");
}

#[test]
fn views_that_do_not_compile_are_refused() {
    assert_refused(
        &minimal(&[("views/common/broken.html", "{% if %}")]),
        "views/common/broken.html",
    );
}

#[test]
fn screen_views_reading_unknown_names_are_refused() {
    let dir = minimal(&[(
        "views/screen/home.html",
        "{% extends \"layout.html\" %}{% block main %}{{ session }}{{ debug() }}{% endblock %}",
    )]);
    let problems = validate(&dir).unwrap_err();
    let line = problems
        .iter()
        .find(|p| p.contains("views/screen/home.html"))
        .expect("home problem");
    assert!(line.contains("debug") && line.contains("session"), "{line}");
}

#[test]
fn loop_and_set_variables_are_not_unknown_names() {
    let dir = minimal(&[(
        "views/screen/home.html",
        "{% extends \"layout.html\" %}{% block main %}{% set n = 1 %}{% for b in banners %}{{ loop.index }}{{ b.title }}{{ n }}{% endfor %}{% endblock %}",
    )]);
    validate(&dir).unwrap();
}

#[test]
fn declared_screens_and_blocks_must_exist() {
    let manifest = r#"{"configKey":"Mini","name":"Mini","version":"1.0","jinja":{"dataMap":"1",
        "screens":["screen/home","screen/shop_cart","screen/nonsense"],"blocks":["missing_block"]}}"#;
    let dir = minimal(&[("gp247.json", manifest)]);
    let problems = validate(&dir).unwrap_err();
    for expected in ["screen/shop_cart", "screen/nonsense", "missing_block"] {
        assert!(
            problems.iter().any(|p| p.contains(expected)),
            "{expected}: {problems:#?}"
        );
    }
}

#[test]
fn screens_that_fail_the_sample_render_are_refused() {
    let dir = minimal(&[(
        "views/screen/home.html",
        "{% extends \"layout.html\" %}{% block main %}{{ route('front.unknown') }}{% endblock %}",
    )]);
    assert_refused(&dir, "sample render failed");
}

#[test]
fn endless_screens_run_out_of_fuel_during_the_sample_render() {
    let dir = minimal(&[(
        "views/screen/home.html",
        "{% extends \"layout.html\" %}{% block main %}{% for i in range(100000) %}{% for j in range(100000) %}{% endfor %}{% endfor %}{% endblock %}",
    )]);
    assert_refused(&dir, "fuel");
}

#[cfg(unix)]
#[test]
fn symbolic_links_are_refused() {
    let dir = minimal(&[]);
    std::os::unix::fs::symlink("/etc/hosts", dir.join("views/hosts.html")).unwrap();
    assert_refused(&dir, "symbolic links");
}

#[test]
fn too_deep_packages_are_refused() {
    let dir = minimal(&[("views/a/b/c/d/e/f/g/h/i.html", "x")]);
    assert_refused(&dir, "nested deeper");
}

#[test]
fn a_path_that_is_not_a_directory_is_refused() {
    let dir = minimal(&[]);
    assert!(validate(&dir.join("gp247.json")).is_err());
}

#[test]
fn the_platform_base_screens_pass_the_validator() {
    let base = base_views();
    let mut files: Vec<(String, String)> = vec![(
        "gp247.json".into(),
        r#"{"configKey":"Base","name":"Base","version":"1.0","jinja":{"dataMap":"1",
            "screens":["screen/home","screen/page_detail","screen/notfound"]}}"#
            .into(),
    )];
    for name in [
        "layout.html",
        "common/menu.html",
        "common/switchers.html",
        "common/notice.html",
        "common/breadcrumb.html",
        "common/pagination.html",
        "common/footer.html",
        "screen/home.html",
        "screen/page_detail.html",
        "screen/notfound.html",
    ] {
        let text = String::from_utf8(base.get(name).expect(name).to_vec()).unwrap();
        files.push((format!("views/{name}"), text));
    }
    let borrowed: Vec<(&str, &str)> = files.iter().map(|(p, t)| (p.as_str(), t.as_str())).collect();
    validate(&package_dir(&borrowed)).unwrap();
}

/// Smallest fuel that renders `screen` of the base screens with a busy store (many links, pages, banners).
fn base_fuel(screen: ScreenId) -> u64 {
    let render = |fuel: u64| {
        let limits = EngineLimits {
            fuel,
            ..EngineLimits::default()
        };
        let sources: Arc<[ThemeSource]> = Arc::from(vec![ThemeSource::Base]);
        let env = build_environment(sources, &limits, services());
        let mut fixture = DataMap::embedded().fixture(screen);
        let link = serde_json::json!({"title": "Link", "url": "/l", "target": "_self", "group": "menu"});
        let footer = serde_json::json!({"title": "Link", "url": "/l", "target": "_blank", "group": "footer"});
        fixture["links"] = serde_json::Value::Array([vec![link; 20], vec![footer; 20]].concat());
        fixture["pages"] = serde_json::Value::Array(vec![serde_json::json!({"title": "Page", "url": "/p"}); 20]);
        fixture["banners"] = serde_json::Value::Array(vec![fixture["banners"][0].clone(); 10]);
        fixture["flash_messages"] = serde_json::json!([{"kind": "success", "text": "Saved"}]);
        let mut map: BTreeMap<String, Value> = fixture
            .as_object()
            .unwrap()
            .iter()
            .map(|(k, v)| (k.clone(), field_value(k, v)))
            .collect();
        map.insert("theme".into(), Value::from(()));
        map.insert("blocks".into(), Value::from_object(RenderedSlots::default()));
        map.insert("hooks".into(), Value::from_object(RenderedSlots::default()));
        map.insert(PLACED_BLOCKS_KEY.into(), Value::from(Vec::<String>::new()));
        let state = RenderState {
            locale: Locale::fallback(),
            csrf_token: None,
            currency: sample_currency(),
            package: None,
            plugin: None,
            dry_run: true,
        };
        map.insert(STATE_KEY.into(), Value::from_object(state));
        render_view(&env, screen.view(), &Value::from(map), limits.max_output_bytes)
    };
    let (mut low, mut high) = (1u64, 1_000_000u64);
    assert!(render(high).is_ok(), "{screen}: {:?}", render(high));
    while low < high {
        let middle = low + (high - low) / 2;
        if render(middle).is_ok() {
            high = middle
        } else {
            low = middle + 1
        }
    }
    low
}

#[test]
fn default_fuel_is_about_twenty_times_the_heaviest_base_screen() {
    let heaviest = [ScreenId::Home, ScreenId::PageDetail, ScreenId::NotFound]
        .into_iter()
        .map(base_fuel)
        .max()
        .unwrap();
    assert!(
        (10 * heaviest..=40 * heaviest)
            .contains(&crate::frontend_template_dev::application::theme_engine::DEFAULT_FUEL),
        "heaviest base screen uses {heaviest} fuel"
    );
}

#[test]
fn undeclared_screen_views_and_block_views_are_sample_rendered_too() {
    let screen = minimal(&[(
        "views/screen/front_search.html",
        "{% extends \"layout.html\" %}{% block main %}{{ route('front.unknown') }}{% endblock %}",
    )]);
    assert_refused(&screen, "views/screen/front_search.html: sample render failed");
    let block = minimal(&[("views/blocks/promo.html", "<div>{{ store.name|no_such_filter }}</div>")]);
    assert_refused(&block, "views/blocks/promo.html");
    let reads_block_data = minimal(&[(
        "views/blocks/promo.html",
        "<div>{{ store.name }}{% if block_data.title is defined %}{{ block_data.title }}{% endif %}</div>",
    )]);
    assert!(validate(&reads_block_data).is_ok());
}

#[test]
fn listing_reports_package_relative_paths_only() {
    let dir = minimal(&[]);
    let problems = list_package_files(&dir.join("gp247.json")).unwrap_err();
    assert_eq!(problems, ["the package is not a directory"]);
    let many = minimal(&[]);
    for index in 0..(MAX_PROBLEMS + 20) {
        std::fs::write(many.join(format!("bad{index}.php")), "x").unwrap();
    }
    let problems = list_package_files(&many).unwrap_err();
    assert!(problems.len() <= MAX_PROBLEMS + 1, "{}", problems.len());
    assert!(
        problems.iter().all(|p| !p.contains(&*many.to_string_lossy())),
        "{problems:#?}"
    );
}
