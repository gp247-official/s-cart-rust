// @aidlc-unit compat-foundation
// @aidlc-story US-compat-foundation-framework-first-layering
// @aidlc-story US-CMP-dynamic-sql-guard
// @aidlc-story US-CMP-raw-output-guard
// @aidlc-adr ADR-compat-foundation-framework-first
// @aidlc-adr ADR-installer-deploy-redis-optional-at-runtime
//
// Static guards over the whole workspace source tree. They need no database and no framework boot.

use std::fs;
use std::path::{Path, PathBuf};

use gp247_core::testing::migration_rules::problems;

/// Returns the workspace root (two levels above this crate's manifest).
fn workspace_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .canonicalize()
        .expect("workspace root")
}

/// Recursively collects files under `dir` whose extension is in `exts`, skipping build and vendor output.
fn collect_files(dir: &Path, exts: &[&str], out: &mut Vec<PathBuf>) {
    let Ok(entries) = fs::read_dir(dir) else { return };
    for entry in entries.flatten() {
        let path = entry.path();
        let name = entry.file_name().to_string_lossy().to_string();
        if path.is_dir() {
            if !matches!(
                name.as_str(),
                "target" | "node_modules" | ".git" | "vendor" | "storage" | "dist"
            ) {
                collect_files(&path, exts, out);
            }
        } else if path
            .extension()
            .and_then(|e| e.to_str())
            .is_some_and(|e| exts.contains(&e))
        {
            out.push(path);
        }
    }
}

/// Source roots that hold GP247 Rust code: every crate, every bundled extension, and the app.
fn rust_sources() -> Vec<PathBuf> {
    let root = workspace_root();
    let mut files = Vec::new();
    for dir in ["crates", "extensions", "src"] {
        collect_files(&root.join(dir), &["rs"], &mut files);
    }
    // WHY: this file holds the forbidden patterns as self-test samples.
    files.retain(|p| !p.ends_with("compat_foundation_architecture_guard.rs"));
    files
}

/// True when the file belongs to a layer that must not perform I/O: `kernel` or `domain`
/// (ADR-compat-foundation-framework-first, decision 6).
fn is_io_free_layer(path: &Path) -> bool {
    path.components().any(|c| {
        let part = c.as_os_str().to_string_lossy();
        matches!(part.as_ref(), "kernel" | "domain" | "domain.rs")
    })
}

/// Framework modules an I/O-free layer may use: value types and the clock.
const IO_FREE_FRAMEWORK_MODULES: [&str; 4] = ["numeric", "str", "time", "now"];

/// True when `token` occurs in `line` as a path root (not as the tail of a longer name such as `my_db::`).
fn starts_a_path(line: &str, token: &str) -> bool {
    line.match_indices(token).any(|(at, _)| {
        at == 0 || !line[..at].ends_with(|c: char| c.is_alphanumeric() || c == '_' || c == ':' || c == '.')
    })
}

/// True when `line` reaches I/O indirectly: through an `application` / `infrastructure` module of any crate,
/// or through `laravel` renamed (`use laravel as l;` would hide `l::db::` from the module check).
fn reaches_an_io_layer(line: &str) -> bool {
    ["application::", "infrastructure::"]
        .iter()
        .any(|segment| line.contains(&format!("::{segment}")) || starts_a_path(line, segment))
        || line.contains("laravel as ")
}

/// Lines of `content` that reach framework I/O (database, cache, queue, mail, HTTP, events, container).
fn framework_io_uses(content: &str) -> Vec<String> {
    content
        .lines()
        .filter(|l| !l.trim_start().starts_with("//"))
        .filter(|l| {
            let other_module = l.match_indices("laravel::").any(|(at, _)| {
                let module: String = l[at + "laravel::".len()..]
                    .chars()
                    .take_while(|c| c.is_alphanumeric() || *c == '_')
                    .collect();
                !IO_FREE_FRAMEWORK_MODULES.contains(&module.as_str())
            });
            other_module
                || starts_a_path(l, "db::")
                || starts_a_path(l, "cache::")
                || l.contains("laravel_rust")
                || reaches_an_io_layer(l)
        })
        .map(|l| l.trim().to_string())
        .collect()
}

/// Lines that build raw SQL from a runtime string without a written justification.
fn unjustified_dynamic_sql(content: &str) -> Vec<String> {
    let lines: Vec<&str> = content.lines().collect();
    lines
        .iter()
        .enumerate()
        .filter(|(_, l)| l.contains("AssertSqlSafe(") && !l.trim_start().starts_with("//"))
        .filter(|(i, l)| {
            let prev = if *i > 0 { lines[i - 1] } else { "" };
            !(l.contains("gp247-sql-safe:") || prev.contains("gp247-sql-safe:"))
        })
        .map(|(i, l)| format!("{}: {}", i + 1, l.trim()))
        .collect()
}

/// Lines of a template or React component that print markup unescaped without a written justification.
fn unjustified_raw_output(content: &str) -> Vec<String> {
    content
        .lines()
        .enumerate()
        .filter(|(_, l)| {
            let compact: String = l.chars().filter(|c| !c.is_whitespace()).collect();
            compact.contains("|safe") || compact.contains("autoescapefalse") || l.contains("dangerouslySetInnerHTML")
        })
        .filter(|(_, l)| !l.contains("gp247-raw-ok:"))
        .map(|(i, l)| format!("{}: {}", i + 1, l.trim()))
        .collect()
}

/// Crates an I/O-free layer may import (ADR-compat-foundation-framework-first); `laravel` is limited to
/// [`IO_FREE_FRAMEWORK_MODULES`] by [`framework_io_uses`]. Adding a crate means amending the ADR.
// WHY regex / ammonia (bolt B12a, ADR-storefront-product-search-index, ADR-storefront-rich-content-output): pure text
// libraries without I/O — the search tokenizer needs Unicode classes and catalog HTML is cleaned in the domain.
const PURE_LAYER_CRATES: [&str; 12] = [
    "std",
    "core",
    "alloc",
    "crate",
    "super",
    "self",
    "serde",
    "serde_json",
    "thiserror",
    "laravel",
    "regex",
    "ammonia",
];

/// Paths of other GP247 crates an I/O-free layer may import: only the shared kernel, never their services.
const PURE_LAYER_PATHS: [&str; 1] = ["gp247_core::kernel"];

/// `use` lines of `content` whose root crate is not in [`PURE_LAYER_CRATES`] nor under [`PURE_LAYER_PATHS`].
fn imports_outside_allowlist(content: &str) -> Vec<String> {
    // WHY: `pub use money::Money;` re-exports a child module of the same file, not a crate.
    let local_modules: Vec<&str> = content
        .lines()
        .map(str::trim_start)
        .filter_map(|l| l.strip_prefix("pub mod ").or_else(|| l.strip_prefix("mod ")))
        .map(|rest| rest.trim_end_matches(';').trim())
        .collect();
    content
        .lines()
        .map(str::trim_start)
        .filter_map(|l| {
            l.strip_prefix("pub use ")
                .or_else(|| l.strip_prefix("use "))
                .map(|rest| (l, rest))
        })
        .filter(|(_, rest)| {
            let root = rest
                .trim_start_matches("::")
                .split(|c: char| !(c.is_alphanumeric() || c == '_'))
                .next()
                .unwrap_or_default();
            let path = rest.trim_start_matches("::");
            let shared_kernel = PURE_LAYER_PATHS.iter().any(|p| {
                path.strip_prefix(p)
                    .is_some_and(|tail| tail.starts_with("::") || tail.starts_with(';'))
            });
            !PURE_LAYER_CRATES.contains(&root) && !local_modules.contains(&root) && !shared_kernel
        })
        .map(|(l, _)| l.trim().to_string())
        .collect()
}

/// Dependencies declared in a crate manifest (normal, dev and build sections).
fn manifest_dependencies(manifest: &str) -> Vec<String> {
    let doc: toml::Table = manifest.parse().expect("valid Cargo.toml");
    ["dependencies", "dev-dependencies", "build-dependencies"]
        .iter()
        .filter_map(|section| doc.get(*section).and_then(|v| v.as_table()))
        .flat_map(|table| table.keys().cloned())
        .collect()
}

#[test]
fn kernel_and_domain_layers_never_perform_framework_io() {
    let offenders: Vec<String> = rust_sources()
        .into_iter()
        .filter(|p| is_io_free_layer(p))
        .flat_map(|p| {
            let content = fs::read_to_string(&p).unwrap_or_default();
            framework_io_uses(&content)
                .into_iter()
                .map(move |l| format!("{}: {l}", p.display()))
        })
        .collect();
    assert!(
        offenders.is_empty(),
        "framework I/O in the kernel or a domain layer:\n{}",
        offenders.join("\n")
    );
}

#[test]
fn kernel_and_domain_layers_import_only_approved_crates() {
    let offenders: Vec<String> = rust_sources()
        .into_iter()
        .filter(|p| is_io_free_layer(p))
        .flat_map(|p| {
            let content = fs::read_to_string(&p).unwrap_or_default();
            imports_outside_allowlist(&content)
                .into_iter()
                .map(move |l| format!("{}: {l}", p.display()))
        })
        .collect();
    assert!(
        offenders.is_empty(),
        "crate not approved for the kernel or a domain layer (amend ADR-compat-foundation-framework-first first):\n{}",
        offenders.join("\n")
    );
}

#[test]
fn gp247_crates_depend_only_towards_the_core() {
    let root = workspace_root();
    // WHY: core must stay usable by other products on GP247; front must stay usable without the shop (a CMS on
    // GP247); front/shop must not need the MCP server. The shop builds its storefront on front's template engine, as
    // gp247/shop requires gp247/front in S-Cart PHP (ADR-storefront-screen-context-contributors).
    let forbidden: [(&str, &[&str]); 3] = [
        ("core", &["gp247-front", "gp247-shop", "gp247-mcp"]),
        ("front", &["gp247-shop", "gp247-mcp"]),
        ("shop", &["gp247-mcp"]),
    ];
    let mut offenders = Vec::new();
    for (krate, banned) in forbidden {
        let manifest = fs::read_to_string(root.join("crates").join(krate).join("Cargo.toml")).expect("crate manifest");
        for dep in manifest_dependencies(&manifest) {
            if banned.contains(&dep.as_str()) {
                offenders.push(format!("gp247-{krate} -> {dep}"));
            }
        }
    }
    assert!(
        offenders.is_empty(),
        "forbidden crate dependencies:\n{}",
        offenders.join("\n")
    );
}

/// Values in Redis may be old after an outage, so only copies that carry their version go there, through one function
/// (ADR-installer-deploy-redis-optional-at-runtime). Everything else uses the default store.
#[test]
fn only_versioned_page_content_leaves_the_default_cache_store() {
    let offenders: Vec<String> = rust_sources()
        .into_iter()
        .filter(|p| !p.ends_with("compat_foundation/application/content_cache.rs"))
        .filter(|p| !p.components().any(|c| c.as_os_str() == "tests"))
        .filter(|p| {
            let content = fs::read_to_string(p).unwrap_or_default();
            content.contains("cache::store(") || content.contains("\"gp247_content\"")
        })
        .map(|p| p.display().to_string())
        .collect();
    assert!(
        offenders.is_empty(),
        "names a cache store; use `content_cache::remember` or the default store:\n{}",
        offenders.join("\n")
    );
}

/// Migrations of the first release: made before the rules, and run on an empty database.
const FIRST_RELEASE_ENDS: &str = "2026_12_23";
/// How many there are, so that none can be added behind the date.
const FIRST_RELEASE_MIGRATIONS: usize = 109;

/// Every later migration can run while the shop is open, and names what is lost when something is
/// (ADR-installer-deploy-destructive-migration-gate).
#[test]
fn migrations_after_the_first_release_can_run_while_the_shop_is_open() {
    let sources = rust_sources();
    let declarations: String = sources
        .iter()
        .filter(|p| !p.components().any(|c| c.as_os_str() == "tests"))
        .map(|p| fs::read_to_string(p).unwrap_or_default())
        .filter(|content| content.contains("breaking_migrations("))
        .collect();
    let mut migrations = sources;
    collect_files(&workspace_root().join("database"), &["rs"], &mut migrations);
    migrations.retain(|p| p.parent().is_some_and(|dir| dir.ends_with("database/migrations")));
    let name = |p: &PathBuf| p.file_stem().unwrap_or_default().to_string_lossy().to_string();
    let (first, later): (Vec<PathBuf>, Vec<PathBuf>) = migrations
        .into_iter()
        .partition(|p| name(p).as_str() < FIRST_RELEASE_ENDS);
    assert_eq!(
        first.len(),
        FIRST_RELEASE_MIGRATIONS,
        "date a new migration today, not earlier"
    );
    let offenders: Vec<String> = later
        .iter()
        .flat_map(|p| {
            let declared = declarations.contains(&format!("\"{}\"", name(p)));
            problems(&fs::read_to_string(p).unwrap_or_default(), declared)
                .into_iter()
                .map(move |problem| format!("{}: {problem}", p.display()))
        })
        .collect();
    assert!(offenders.is_empty(), "{}", offenders.join("\n"));
}

/// Attributes `#[<attribute>…]` of `content`, comments left out.
fn attributes(content: &str, attribute: &str) -> Vec<String> {
    let code: String = content
        .lines()
        .filter(|l| !l.trim_start().starts_with("//"))
        .map(|l| format!("{}\n", l.trim()))
        .collect();
    code.split(&format!("#[{attribute}"))
        .skip(1)
        .filter(|rest| rest.starts_with(['(', ']']))
        .map(|rest| {
            let mut depth = 1_usize;
            let end = rest.find(|c| {
                depth = match c {
                    '[' => depth + 1,
                    ']' => depth - 1,
                    _ => depth,
                };
                depth == 0
            });
            rest[..end.unwrap_or(rest.len())].to_string()
        })
        .collect()
}

/// Queued work waits in the database while the site is updated, and is found again by its name. Without one the name is the
/// place in the code, so moving a file would strand the work of the version before.
#[test]
fn queued_work_has_a_name_that_does_not_move_with_the_code() {
    let (mut names, mut unnamed) = (Vec::new(), Vec::new());
    for path in rust_sources() {
        if path.components().any(|c| c.as_os_str() == "tests") {
            continue;
        }
        let content = fs::read_to_string(&path).unwrap_or_default();
        let queued = attributes(&content, "job")
            .into_iter()
            .chain(attributes(&content, "workflow"))
            .chain(
                attributes(&content, "listener")
                    .into_iter()
                    .filter(|a| a.contains("queued")),
            );
        for attribute in queued {
            match attribute
                .split("name = \"")
                .nth(1)
                .and_then(|rest| rest.split('"').next())
            {
                Some(name) => names.push(name.to_string()),
                None => unnamed.push(format!("{}: {attribute}", path.display())),
            }
        }
    }
    assert!(unnamed.is_empty(), "give it a `name`:\n{}", unnamed.join("\n"));
    assert!(names.len() >= 17, "the guard no longer sees the jobs: {names:?}");
    let unique: std::collections::BTreeSet<&String> = names.iter().collect();
    assert_eq!(unique.len(), names.len(), "two share a name: {names:?}");
}

/// A worker that is killed uses up a try of its job, and one try is all a job gets unless it says otherwise: the work would
/// be lost. `tries = 1` is allowed, as a decision that can be seen.
#[test]
fn queued_work_says_how_often_it_is_tried() {
    let mut silent = Vec::new();
    for path in rust_sources() {
        if path.components().any(|c| c.as_os_str() == "tests") {
            continue;
        }
        let content = fs::read_to_string(&path).unwrap_or_default();
        let queued = attributes(&content, "job").into_iter().chain(
            attributes(&content, "listener")
                .into_iter()
                .filter(|a| a.contains("queued")),
        );
        silent.extend(
            queued
                .filter(|a| !a.contains("tries = ") && !a.contains("retry_for = "))
                .map(|a| format!("{}: {a}", path.display())),
        );
    }
    assert!(
        silent.is_empty(),
        "say how many `tries` it gets:\n{}",
        silent.join("\n")
    );
}

#[test]
fn dynamic_sql_is_only_built_from_identifiers_the_code_decides() {
    let offenders: Vec<String> = rust_sources()
        .into_iter()
        .flat_map(|p| {
            let content = fs::read_to_string(&p).unwrap_or_default();
            unjustified_dynamic_sql(&content)
                .into_iter()
                .map(move |l| format!("{}:{l}", p.display()))
        })
        .collect();
    assert!(
        offenders.is_empty(),
        "AssertSqlSafe without `gp247-sql-safe:` justification:\n{}",
        offenders.join("\n")
    );
}

#[test]
fn no_view_prints_user_text_raw() {
    let root = workspace_root();
    let mut files = Vec::new();
    for dir in ["resources", "crates", "extensions", "templates"] {
        collect_files(&root.join(dir), &["html", "jinja", "j2", "tsx", "jsx"], &mut files);
    }
    let offenders: Vec<String> = files
        .into_iter()
        .flat_map(|p| {
            let content = fs::read_to_string(&p).unwrap_or_default();
            unjustified_raw_output(&content)
                .into_iter()
                .map(move |l| format!("{}:{l}", p.display()))
        })
        .collect();
    assert!(
        offenders.is_empty(),
        "raw output without `gp247-raw-ok:` justification:\n{}",
        offenders.join("\n")
    );
}

// --- Self-tests: the guards must actually catch the patterns they exist for. ---

#[test]
fn guard_detects_framework_io_but_allows_value_types_and_comments() {
    assert_eq!(framework_io_uses("use laravel::prelude::*;\nfn a() {}").len(), 1);
    assert_eq!(framework_io_uses("let x = laravel::db::table(\"t\");").len(), 1);
    assert_eq!(framework_io_uses("db::query!(\"SELECT 1\")").len(), 1);
    assert_eq!(framework_io_uses("let v = cache::get(k);").len(), 1);
    assert!(framework_io_uses("use laravel::numeric::Decimal;\nuse laravel::str::Ulid;").is_empty());
    assert!(framework_io_uses("let t = laravel::now();\nlet d = laravel::time::today();").is_empty());
    assert!(framework_io_uses("let x = my_db::open();\nlet y = self.cache::<u8>();").is_empty());
    assert!(framework_io_uses("// laravel::db is mentioned in a comment\nuse std::fmt;").is_empty());
    assert_eq!(
        framework_io_uses("use crate::compat_foundation::infrastructure::currency_seed;").len(),
        1
    );
    assert_eq!(
        framework_io_uses("let n = super::super::application::stock::take_stock(id).await;").len(),
        1
    );
    assert_eq!(framework_io_uses("use laravel as l;").len(), 1);
    assert!(framework_io_uses("use super::line_tax::MONEY_PLACES;\n/// runs in the application service").is_empty());
}

#[test]
fn guard_flags_imports_of_crates_outside_the_allowlist() {
    let sample = "use std::sync::Arc;\nuse serde::Serialize;\nuse laravel::numeric::Decimal;\npub use super::x;\nuse tokio::spawn;\nuse sqlx::{Pool};";
    assert_eq!(
        imports_outside_allowlist(sample),
        ["use tokio::spawn;", "use sqlx::{Pool};"]
    );
}

#[test]
fn guard_classifies_io_free_layers_by_path() {
    assert!(is_io_free_layer(Path::new("crates/core/src/kernel/money.rs")));
    assert!(is_io_free_layer(Path::new(
        "crates/shop/src/compat_foundation/domain/currency.rs"
    )));
    assert!(is_io_free_layer(Path::new("crates/core/src/rbac/domain.rs")));
    assert!(!is_io_free_layer(Path::new("crates/core/src/rbac/application.rs")));
    assert!(!is_io_free_layer(Path::new(
        "crates/core/src/compat_foundation/infrastructure/provider.rs"
    )));
}

#[test]
fn guard_requires_a_justification_for_runtime_sql() {
    let bad = "db::raw!(AssertSqlSafe(format!(\"{col} desc\")))";
    assert_eq!(unjustified_dynamic_sql(bad).len(), 1);
    let same_line = "db::raw!(AssertSqlSafe(sql)) // gp247-sql-safe: column from allowlist";
    assert!(unjustified_dynamic_sql(same_line).is_empty());
    let prev_line = "// gp247-sql-safe: identifier from a const table\ndb::raw!(AssertSqlSafe(sql))";
    assert!(unjustified_dynamic_sql(prev_line).is_empty());
}

#[test]
fn guard_flags_unescaped_output_in_templates_and_react() {
    assert_eq!(unjustified_raw_output("<p>{{ body | safe }}</p>").len(), 1);
    assert_eq!(unjustified_raw_output("{% autoescape false %}").len(), 1);
    assert_eq!(
        unjustified_raw_output("<div dangerouslySetInnerHTML={{ __html: x }} />").len(),
        1
    );
    assert!(unjustified_raw_output("<p>{{ html|safe }}{# gp247-raw-ok: sanitized by purifier #}</p>").is_empty());
    assert!(unjustified_raw_output("<p>{{ name }}</p>").is_empty());
}

#[test]
fn guard_reads_every_dependency_section() {
    let manifest =
        "[package]\nname='x'\n[dependencies]\na='1'\n[dev-dependencies]\nb='1'\n[build-dependencies]\nc='1'\n";
    let deps = manifest_dependencies(manifest);
    assert_eq!(deps, vec!["a", "b", "c"]);
}
