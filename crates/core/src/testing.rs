//! Test database guard (ADR-compat-foundation-test-database-guard).
//!
//! Every GP247 test application that touches the database resolves its `DATABASE_URL` through
//! [`guarded_database_url`] and checks the live connection with [`assert_test_database`]. A target that is
//! not a local `scart_test*` database, or that equals the development database, stops the run with a
//! clear message instead of letting `refresh_database()` work on it.
//!
//! Enabled with the `testing` cargo feature; never compiled into release binaries.
// @aidlc-unit compat-foundation
// @aidlc-story US-compat-foundation-schema-parity-postgres
// @aidlc-adr ADR-compat-foundation-test-database-guard

use std::fmt;
use std::fs;
use std::path::{Path, PathBuf};

use laravel::foundation::ApplicationBuilder;

pub mod bundled;
pub mod databases;
pub mod extensions;
pub mod lost_connection;
pub mod migration_rules;

/// Name prefix every test database must carry.
pub const TEST_DATABASE_PREFIX: &str = "scart_test";
/// Environment variable that may override the test database URL (for example in CI).
pub const TEST_DATABASE_URL_VAR: &str = "GP247_TEST_DATABASE_URL";
/// Hosts accepted as local.
const LOCAL_HOSTS: [&str; 3] = ["localhost", "127.0.0.1", "::1"];
/// Query parameters with which the PostgreSQL driver would override the host, port or database of the URL.
const TARGET_OVERRIDE_PARAMS: [&str; 5] = ["host", "hostaddr", "port", "dbname", "service"];

/// A complete PNG of one red pixel, for tests that upload a picture.
pub const SAMPLE_PNG: [u8; 69] = [
    0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a, 0x00, 0x00, 0x00, 0x0d, 0x49, 0x48, 0x44, 0x52, 0x00, 0x00, 0x00,
    0x01, 0x00, 0x00, 0x00, 0x01, 0x08, 0x02, 0x00, 0x00, 0x00, 0x90, 0x77, 0x53, 0xde, 0x00, 0x00, 0x00, 0x0c, 0x49,
    0x44, 0x41, 0x54, 0x78, 0x9c, 0x63, 0xf8, 0xcf, 0xc0, 0x00, 0x00, 0x03, 0x01, 0x01, 0x00, 0xc9, 0xfe, 0x92, 0xef,
    0x00, 0x00, 0x00, 0x00, 0x49, 0x45, 0x4e, 0x44, 0xae, 0x42, 0x60, 0x82,
];

/// Host, port and database name extracted from a connection URL (credentials are dropped).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DatabaseTarget {
    /// Host name or IP, without brackets.
    pub host: String,
    /// Port, when the URL names one.
    pub port: Option<u16>,
    /// Database name.
    pub database: String,
}

impl fmt::Display for DatabaseTarget {
    /// Writes `host:port/database` without credentials, safe for logs and panic messages.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self.port {
            Some(port) => write!(f, "{}:{}/{}", self.host, port, self.database),
            None => write!(f, "{}/{}", self.host, self.database),
        }
    }
}

/// Parses a `postgres://user:pass@host:port/db?params` URL.
///
/// Errors: a message (without credentials) when the URL is not a PostgreSQL URL with a host and database.
pub fn parse_database_url(url: &str) -> Result<DatabaseTarget, String> {
    let rest = url
        .strip_prefix("postgres://")
        .or_else(|| url.strip_prefix("postgresql://"))
        .ok_or("test DATABASE_URL must be a postgres:// URL")?;
    let (authority, path) = rest.split_once('/').ok_or("DATABASE_URL has no database name")?;
    let host_port = authority.rsplit_once('@').map_or(authority, |(_, hp)| hp);
    let (host, port) = split_host_port(host_port)?;
    let (database, query) = path.split_once('?').unwrap_or((path, ""));
    let database = database.split('#').next().unwrap_or_default().to_string();
    reject_target_overrides(query)?;
    if host.is_empty() || database.is_empty() {
        return Err("DATABASE_URL must name a host and a database".into());
    }
    Ok(DatabaseTarget { host, port, database })
}

/// Rejects query parameters that would send the connection somewhere other than the URL's host and path
/// (sqlx honours `?host=`, `?dbname=`…, so checking only the authority and path could be bypassed).
fn reject_target_overrides(query: &str) -> Result<(), String> {
    let query = query.split('#').next().unwrap_or_default();
    for pair in query.split('&').filter(|p| !p.is_empty()) {
        let key = percent_decode(pair.split_once('=').map_or(pair, |(k, _)| k)).to_ascii_lowercase();
        if TARGET_OVERRIDE_PARAMS.contains(&key.as_str()) {
            return Err(format!(
                "DATABASE_URL must not override the target with the `{key}` query parameter"
            ));
        }
    }
    Ok(())
}

/// Decodes `%XX` escapes (invalid escapes are kept as written).
fn percent_decode(value: &str) -> String {
    let bytes = value.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        let hex = (bytes[i] == b'%')
            .then(|| value.get(i + 1..i + 3))
            .flatten()
            .and_then(|h| u8::from_str_radix(h, 16).ok());
        match hex {
            Some(byte) => {
                out.push(byte);
                i += 3;
            }
            None => {
                out.push(bytes[i]);
                i += 1;
            }
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// Splits `host:port`, `[::1]:port` or a bare host.
fn split_host_port(value: &str) -> Result<(String, Option<u16>), String> {
    let (host, port) = if let Some(inner) = value.strip_prefix('[') {
        let (h, tail) = inner.split_once(']').ok_or("unterminated IPv6 host in DATABASE_URL")?;
        (h, tail.strip_prefix(':'))
    } else {
        match value.rsplit_once(':') {
            Some((h, p)) => (h, Some(p)),
            None => (value, None),
        }
    };
    let port = port
        .map(|p| p.parse::<u16>().map_err(|_| "invalid port in DATABASE_URL".to_string()))
        .transpose()?;
    Ok((host.to_ascii_lowercase(), port))
}

/// Checks that `test_url` is a dedicated local test database distinct from every development URL.
///
/// Parameters: `test_url` — candidate test URL; `dev_urls` — development URLs to stay away from
/// (unparsable ones are ignored).
/// Errors: a message explaining which rule failed (never contains credentials).
pub fn check_test_database(test_url: &str, dev_urls: &[&str]) -> Result<DatabaseTarget, String> {
    let target = parse_database_url(test_url)?;
    if !LOCAL_HOSTS.contains(&target.host.as_str()) {
        return Err(format!("test database host must be local, got {target}"));
    }
    if !target.database.starts_with(TEST_DATABASE_PREFIX) {
        return Err(format!(
            "test database name must start with \"{TEST_DATABASE_PREFIX}\", got {target}"
        ));
    }
    for dev in dev_urls.iter().filter_map(|u| parse_database_url(u).ok()) {
        // WHY: compare by name alone too — "localhost" and "127.0.0.1" reach the same server.
        if dev.database == target.database {
            return Err(format!(
                "test database {target} is the same as the development database"
            ));
        }
    }
    Ok(target)
}

/// Reads `KEY=VALUE` from a dotenv file (comments, blank lines and surrounding quotes handled).
fn read_env_value(file: &Path, key: &str) -> Option<String> {
    let content = fs::read_to_string(file).ok()?;
    content.lines().find_map(|line| {
        let line = line.trim();
        let (k, v) = line.split_once('=')?;
        if line.starts_with('#') || k.trim() != key {
            return None;
        }
        let v = v.trim().trim_matches(['"', '\'']);
        (!v.is_empty()).then(|| v.to_string())
    })
}

/// Every ancestor of `start` whose `Cargo.toml` declares a workspace, innermost first.
///
/// `tests-private/` declares its own empty workspace inside the repository, so the guard must look past it.
fn workspace_roots(start: &Path) -> Vec<PathBuf> {
    start
        .ancestors()
        .filter(|dir| fs::read_to_string(dir.join("Cargo.toml")).is_ok_and(|toml| toml.contains("[workspace]")))
        .map(Path::to_path_buf)
        .collect()
}

/// Resolves the test database URL and panics unless it passes [`check_test_database`].
///
/// The candidate is `GP247_TEST_DATABASE_URL`, else `DATABASE_URL` in `.env.testing` of the outermost
/// workspace (the repository root). It is compared against `DATABASE_URL` from the shell and from the `.env`
/// of every enclosing workspace.
/// Pass the returned URL to `.with_env("DATABASE_URL", ...)` so no other source can win.
///
/// Parameters: `manifest_dir` — `env!("CARGO_MANIFEST_DIR")` of the calling crate.
pub fn guarded_database_url(manifest_dir: &str) -> String {
    let guarded = guarded_candidate(manifest_dir);
    let dev_refs: Vec<&str> = guarded.dev_urls.iter().map(String::as_str).collect();
    crate_database_url(&guarded.url, Path::new(manifest_dir), &guarded.root)
        .and_then(|url| check_test_database(&url, &dev_refs).map(|_| url))
        .unwrap_or_else(|reason| panic!("refusing to run database tests: {reason}"))
}

/// The configured test database, before each crate gets its own.
struct GuardedCandidate {
    /// Its URL, accepted by [`check_test_database`].
    url: String,
    /// The outermost workspace.
    root: PathBuf,
    /// The innermost workspace: the checkout the calling crate belongs to.
    checkout: PathBuf,
    /// The development URLs it was compared against.
    dev_urls: Vec<String>,
}

/// Finds and checks the configured test database for the crate in `manifest_dir`.
///
/// Panics: see [`guarded_database_url`].
fn guarded_candidate(manifest_dir: &str) -> GuardedCandidate {
    let manifest = Path::new(manifest_dir);
    let roots = workspace_roots(manifest);
    let root = roots.last().map_or(manifest, PathBuf::as_path);
    let candidate = std::env::var(TEST_DATABASE_URL_VAR)
        .ok()
        .filter(|v| !v.is_empty())
        .or_else(|| read_env_value(&root.join(".env.testing"), "DATABASE_URL"));
    let Some(candidate) = candidate else {
        panic!(
            "no test database configured: copy .env.testing.example to .env.testing and start \
             `docker compose -f deploy/compose.test.yaml up -d --wait` (or set {TEST_DATABASE_URL_VAR})"
        );
    };
    let dev_urls: Vec<String> = std::iter::once(std::env::var("DATABASE_URL").ok())
        .chain(
            roots
                .iter()
                .map(|dir| read_env_value(&dir.join(".env"), "DATABASE_URL")),
        )
        .flatten()
        .collect();
    let dev_refs: Vec<&str> = dev_urls.iter().map(String::as_str).collect();
    if let Err(reason) = check_test_database(&candidate, &dev_refs) {
        panic!("refusing to run database tests: {reason}");
    }
    GuardedCandidate {
        root: root.to_path_buf(),
        checkout: roots.first().map_or(manifest, PathBuf::as_path).to_path_buf(),
        url: candidate,
        dev_urls,
    }
}

/// Gives each crate its own test database: the configured name plus the crate's directory name, such as
/// `scart_test_core`, or `scart_test_app` for the workspace root.
///
/// WHY: `refresh_database()` names its slots and their lock files after the database. Test binaries of
/// different crates register different migrations, so they fingerprint their slots differently; sharing
/// `scart_test_<n>` made parallel runs rebuild each other's slots until PostgreSQL ran out of lock space.
///
/// Parameters: `url` — the guarded test URL; `manifest` — the calling crate's directory; `root` — the
/// outermost workspace.
/// Returns: `url` with the database renamed (credentials, host and query kept).
/// Errors: when `url` has no database segment.
fn crate_database_url(url: &str, manifest: &Path, root: &Path) -> Result<String, String> {
    let suffix = if manifest == root {
        "app".to_string()
    } else {
        let name = manifest.file_name().map(|n| n.to_string_lossy()).unwrap_or_default();
        name.chars()
            .map(|c| {
                if c.is_ascii_alphanumeric() {
                    c.to_ascii_lowercase()
                } else {
                    '_'
                }
            })
            .collect()
    };
    let (name_start, name_end) = database_name_range(url)?;
    with_database(url, &format!("{}_{suffix}", &url[name_start..name_end]))
}

/// Where the database name of `url` starts and ends.
fn database_name_range(url: &str) -> Result<(usize, usize), String> {
    let scheme_end = url.find("://").map_or(0, |i| i + 3);
    let start = url[scheme_end..]
        .find('/')
        .map(|i| scheme_end + i + 1)
        .ok_or("DATABASE_URL has no database name")?;
    let end = url[start..].find(['?', '#']).map_or(url.len(), |i| start + i);
    Ok((start, end))
}

/// `url` naming database `name` (credentials, host and query kept).
fn with_database(url: &str, name: &str) -> Result<String, String> {
    let (start, end) = database_name_range(url)?;
    Ok(format!("{}{name}{}", &url[..start], &url[end..]))
}

/// Environment every GP247 test application uses: in-memory side channels, no telemetry, fast hashing.
pub const TEST_ENV: [(&str, &str); 15] = [
    ("APP_ENV", "testing"),
    ("APP_DEBUG", "true"),
    ("BCRYPT_ROUNDS", "4"),
    ("BROADCAST_CONNECTION", "discard"),
    ("CACHE_STORE", "memory"),
    ("DB_TIME_PRECISION", "0"),
    ("FEATURE_STORE", "memory"),
    ("INERTIA_SSR", "false"),
    ("MAIL_MAILER", "log"),
    ("OTEL_SDK_DISABLED", "true"),
    ("QUEUE_CONNECTION", "sync"),
    ("SEARCH_ENGINE", "database"),
    ("SESSION_DRIVER", "memory"),
    ("SMS_SENDER", "log"),
    ("WORKFLOW_STORE", "memory"),
];

/// Turns `builder` into a test application on the guarded test database, refreshed per test.
///
/// The single place where crates and the app set up database tests, so no test can bypass the guard.
///
/// Parameters: `builder` — the application or package builder; `manifest_dir` — `env!("CARGO_MANIFEST_DIR")`.
/// Panics: when no test database is configured or the guard refuses it (see [`guarded_database_url`]).
pub fn guarded_application(builder: ApplicationBuilder, manifest_dir: &str) -> ApplicationBuilder {
    builder
        .for_testing(manifest_dir)
        .with_env("DATABASE_URL", guarded_database_url(manifest_dir))
        .with_envs(TEST_ENV)
        .refresh_database()
}

/// Connections of a test application whose test races requests against each other.
const CONCURRENT_CONNECTIONS: &str = "24";

/// Ending of the name of the database for tests that race requests.
const CONCURRENT_SUFFIX: &str = "concurrent";

/// The file locked while a test uses a [`ConcurrentDatabase`].
fn concurrent_lock_file() -> PathBuf {
    std::env::temp_dir().join("gp247-scart-test-concurrent.lock")
}

/// The guarded URL of the database of `manifest_dir`'s crate for tests that race requests: `scart_test_<crate>_concurrent`.
fn concurrent_database_url(manifest_dir: &str) -> Result<String, String> {
    let url = guarded_database_url(manifest_dir);
    let (name_start, name_end) = database_name_range(&url)?;
    let url = with_database(&url, &format!("{}_{CONCURRENT_SUFFIX}", &url[name_start..name_end]))?;
    parse_database_url(&url)?;
    Ok(url)
}

/// Turns `builder` into a test application for tests that race requests against each other: the same guard as
/// [`guarded_application`], but a database of its own and real commits on many connections.
///
/// WHY not `refresh_database`: it runs a whole test in one transaction on one connection, so two requests never compete
/// for a row and an oversold product would go unseen. The price: every test must take [`ConcurrentDatabase::ready`]
/// first and remove the rows it made.
///
/// Parameters: `builder` — the application or package builder; `manifest_dir` — `env!("CARGO_MANIFEST_DIR")`.
/// Panics: as [`guarded_application`].
pub fn guarded_concurrent_application(builder: ApplicationBuilder, manifest_dir: &str) -> ApplicationBuilder {
    let url = concurrent_database_url(manifest_dir)
        .unwrap_or_else(|reason| panic!("refusing to run concurrent database tests: {reason}"));
    builder
        .for_testing(manifest_dir)
        .with_env("DATABASE_URL", url)
        .with_env("DB_MAX_CONNECTIONS", CONCURRENT_CONNECTIONS)
        .with_envs(TEST_ENV)
}

/// The database of a [`guarded_concurrent_application`], held by one test at a time (across processes) until dropped.
pub struct ConcurrentDatabase {
    /// Locked while the test runs; the system releases it when the process ends, even on a panic.
    _lock: fs::File,
}

impl ConcurrentDatabase {
    /// Waits for its turn, then creates the database when it is missing and runs the pending migrations. Nothing is
    /// dropped or emptied.
    ///
    /// Parameters: `app` — the application under test.
    /// Panics: when the lock file or the database cannot be used, or the live connection is not a test database.
    pub async fn ready(app: &laravel::Application) -> Self {
        let path = concurrent_lock_file();
        let lock = laravel::task::spawn_blocking(move || -> std::io::Result<fs::File> {
            let file = fs::OpenOptions::new()
                .create(true)
                .truncate(false)
                .write(true)
                .open(&path)?;
            file.lock()?;
            Ok(file)
        })
        .await
        .unwrap_or_else(|error| panic!("the lock of the concurrent test database was not taken: {error}"))
        .unwrap_or_else(|error| panic!("the lock of the concurrent test database was not taken: {error}"));
        use laravel::testing::prelude::*;
        // WHY --force: it only creates the missing database without asking; `migrate` never removes anything.
        app.command("migrate --force").await.assert_exit_code(0);
        assert_test_database().await;
        // WHY here: a test killed before its trigger fired would make the next insert of an unrelated test fail.
        lost_connection::remove().await;
        Self { _lock: lock }
    }
}

/// Panics unless the live connection is on a `scart_test*` database.
///
/// Call at the start of every test that touches the database; `refresh_database()` copies are named
/// `scart_test_<crate>_<n>`, so they pass.
pub async fn assert_test_database() {
    let current = laravel::db::query!("SELECT current_database()")
        .scalar::<String>()
        .await
        .unwrap_or_else(|e| panic!("cannot query current_database(): {e}"))
        .unwrap_or_default();
    assert!(
        current.starts_with(TEST_DATABASE_PREFIX),
        "refusing to continue: connected to database {current:?}, expected a {TEST_DATABASE_PREFIX}* database"
    );
}

/// File of an Inertia page named `<crate>::<page>` (ADR-admin-shell-inertia-page-bundling), relative to the
/// testing crate's `manifest_dir`: `core::Dashboard` is `crates/core/resources/js/pages/Dashboard.tsx`.
///
/// Returns `None` for a name without a crate (`Welcome`) or a path that leaves the page tree.
pub fn crate_page_file(manifest_dir: &str, component: &str) -> Option<PathBuf> {
    let (krate, page) = component.split_once("::")?;
    let safe = |part: &str| !part.is_empty() && part.split('/').all(|seg| !seg.is_empty() && seg != "." && seg != "..");
    if !safe(krate) || krate.contains('/') || !safe(page) {
        return None;
    }
    let manifest = Path::new(manifest_dir);
    let roots = workspace_roots(manifest);
    // WHY: the innermost workspace holding the crate, not the outermost: a git worktree checked out inside the
    // main checkout is itself nested in the main checkout's workspace.
    let root = roots
        .iter()
        .find(|root| root.join("crates").join(krate).is_dir())
        .or(roots.last())
        .map_or(manifest, PathBuf::as_path);
    Some(
        root.join("crates")
            .join(krate)
            .join("resources/js/pages")
            .join(format!("{page}.tsx")),
    )
}

/// Asserts that `page` renders the crate page `expected` (`<crate>::<page>`) and that its file exists.
///
/// Replaces `assert_inertia().component()`, which only looks for pages of the application.
#[track_caller]
pub fn assert_crate_page(page: &laravel::inertia::AssertablePage, expected: &str, manifest_dir: &str) {
    let actual = &page.page().component;
    assert_eq!(
        actual,
        expected,
        "Inertia page component; props: {:?}",
        page.page().props
    );
    let file = crate_page_file(manifest_dir, expected)
        .unwrap_or_else(|| panic!("`{expected}` is not a crate page name such as `core::Dashboard`"));
    assert!(
        file.is_file(),
        "the crate page `{expected}` has no file at {}",
        file.display()
    );
    // WHY: React keeps these two names for itself, so the page would read `undefined`.
    for reserved in ["key", "ref"] {
        assert!(
            !page.page().props.contains_key(reserved),
            "the page `{expected}` never receives a prop named `{reserved}`; rename it"
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const TEST_URL: &str = "postgres://scart_test:secret@127.0.0.1:45433/scart_test";

    #[test]
    fn crate_page_names_map_to_files_in_the_crate() {
        let manifest = env!("CARGO_MANIFEST_DIR");
        let file = crate_page_file(manifest, "core::Dashboard").unwrap();
        assert!(
            file.ends_with("crates/core/resources/js/pages/Dashboard.tsx"),
            "{}",
            file.display()
        );
        assert!(file.is_file());
        assert!(crate_page_file(manifest, "Welcome").is_none());
        assert!(crate_page_file(manifest, "core::../secret").is_none());
        assert!(crate_page_file(manifest, "../x::Page").is_none());
        assert!(crate_page_file(manifest, "core::").is_none());
    }

    #[test]
    fn accepts_a_local_scart_test_database() {
        let target = check_test_database(TEST_URL, &[]).unwrap();
        assert_eq!(
            target,
            DatabaseTarget {
                host: "127.0.0.1".into(),
                port: Some(45433),
                database: "scart_test".into()
            }
        );
        assert_eq!(target.to_string(), "127.0.0.1:45433/scart_test");
        assert!(check_test_database("postgresql://u@[::1]/scart_test_2?sslmode=disable", &[]).is_ok());
        assert!(check_test_database("postgres://localhost/scart_testing", &[]).is_ok());
    }

    #[test]
    fn rejects_remote_hosts_other_names_and_other_drivers() {
        for bad in [
            "postgres://u:p@db.example.com:5432/scart_test",
            "postgres://u:p@10.0.0.5/scart_test",
            "postgres://u:p@127.0.0.1/laravel",
            "postgres://u:p@127.0.0.1/s_cart_test",
            "mysql://u:p@127.0.0.1/scart_test",
            "postgres://127.0.0.1",
            "postgres://u:p@127.0.0.1:notaport/scart_test",
            "postgres://u:p@[::1/scart_test",
        ] {
            assert!(check_test_database(bad, &[]).is_err(), "{bad} should be rejected");
        }
    }

    #[test]
    fn rejects_the_development_database_even_through_another_host_alias() {
        let dev = "postgres://postgres@localhost:45433/scart_test";
        let err = check_test_database(TEST_URL, &[dev, "not a url"]).unwrap_err();
        assert!(err.contains("development database"));
        assert!(check_test_database(TEST_URL, &["postgres://postgres@127.0.0.1/laravel"]).is_ok());
    }

    #[test]
    fn rejects_query_parameters_that_would_redirect_the_connection() {
        for bad in [
            "postgres://u@127.0.0.1/scart_test?host=db.prod.example",
            "postgres://u@127.0.0.1/scart_test?sslmode=disable&dbname=shop",
            "postgres://u@127.0.0.1/scart_test?hostaddr=10.0.0.5",
            "postgres://u@127.0.0.1/scart_test?port=5432",
            "postgres://u@127.0.0.1/scart_test?service=prod",
            "postgres://u@127.0.0.1/scart_test?%68ost=db.prod.example",
            "postgres://u@127.0.0.1/scart_test?HOST=/var/run/postgresql",
            "postgres://u@%2Fvar%2Frun%2Fpostgresql/scart_test",
        ] {
            assert!(check_test_database(bad, &[]).is_err(), "{bad} should be rejected");
        }
        assert!(
            check_test_database(
                "postgres://u@127.0.0.1/scart_test?sslmode=disable&application_name=t",
                &[]
            )
            .is_ok()
        );
        assert_eq!(percent_decode("%68ost%zz%"), "host%zz%");
    }

    #[test]
    fn each_crate_gets_its_own_test_database() {
        let root = Path::new("/repo");
        let url = |manifest: &str, test_url: &str| crate_database_url(test_url, Path::new(manifest), root);
        assert_eq!(
            url("/repo/crates/core", TEST_URL).as_deref(),
            Ok("postgres://scart_test:secret@127.0.0.1:45433/scart_test_core")
        );
        assert_eq!(
            url("/repo", "postgres://u@localhost/scart_test?sslmode=disable").as_deref(),
            Ok("postgres://u@localhost/scart_test_app?sslmode=disable")
        );
        assert_eq!(
            url("/repo/extensions/Cash-Payment", "postgresql://u@[::1]/scart_test#x").as_deref(),
            Ok("postgresql://u@[::1]/scart_test_cash_payment#x")
        );
        assert_eq!(
            url("/repo/tests-private", TEST_URL).as_deref(),
            Ok("postgres://scart_test:secret@127.0.0.1:45433/scart_test_tests_private")
        );
        assert!(url("/repo/crates/core", "postgres://127.0.0.1").is_err());
        let core = url("/repo/crates/core", TEST_URL).unwrap();
        assert!(check_test_database(&core, &[]).is_ok());
    }

    #[test]
    fn error_messages_never_contain_credentials() {
        let err = check_test_database("postgres://admin:hunter2@db.example.com/prod", &[]).unwrap_err();
        assert!(!err.contains("hunter2") && !err.contains("admin"));
    }

    #[test]
    fn reads_env_files_and_finds_the_workspace_root() {
        let dir = std::env::temp_dir().join(format!("gp247-guard-{}", laravel::str::ulid()));
        fs::create_dir_all(dir.join("crates/core")).unwrap();
        fs::write(dir.join("Cargo.toml"), "[workspace]\nmembers = []\n").unwrap();
        fs::write(
            dir.join(".env.testing"),
            "# comment\nAPP_ENV=testing\nDATABASE_URL=\"postgres://u@127.0.0.1/scart_test\"\nEMPTY=\n",
        )
        .unwrap();
        fs::create_dir_all(dir.join("tests-private")).unwrap();
        fs::write(
            dir.join("tests-private/Cargo.toml"),
            "[workspace]
",
        )
        .unwrap();
        assert_eq!(workspace_roots(&dir.join("crates/core")).last(), Some(&dir));
        let private = workspace_roots(&dir.join("tests-private"));
        assert_eq!(
            (private.first(), private.get(1)),
            (Some(&dir.join("tests-private")), Some(&dir))
        );
        let file = dir.join(".env.testing");
        assert_eq!(
            read_env_value(&file, "DATABASE_URL").as_deref(),
            Some("postgres://u@127.0.0.1/scart_test")
        );
        assert_eq!(read_env_value(&file, "EMPTY"), None);
        assert_eq!(read_env_value(&file, "MISSING"), None);
        assert_eq!(read_env_value(&dir.join("nope"), "DATABASE_URL"), None);
        fs::remove_dir_all(&dir).unwrap();
    }
}
