//! Removes the copies of the test database that a test run leaves behind.
//!
//! `refresh_database()` keeps one copy per parallel test and crate (`scart_test_core_1`, …) for the next run. The test
//! server keeps its data in memory, so the copies of a few checkouts fill it up and stop it for everyone. Only copies
//! that belong to the crates of one checkout are touched, and none while another run works on them.
// @aidlc-unit compat-foundation
// @aidlc-story US-compat-foundation-schema-parity-postgres
// @aidlc-adr ADR-compat-foundation-test-database-guard

use std::collections::BTreeMap;
use std::collections::btree_map::Entry;
use std::fs::{self, File, OpenOptions, TryLockError};
use std::io;
use std::path::{Path, PathBuf};

use laravel::db;
use laravel::db::AssertSqlSafe;
use laravel::foundation::Application;

use super::{
    CONCURRENT_SUFFIX, TEST_ENV, check_test_database, concurrent_lock_file, crate_database_url, guarded_candidate,
    parse_database_url, with_database,
};

/// Database every PostgreSQL server has: a copy cannot be dropped over a connection to itself.
const MAINTENANCE_DATABASE: &str = "postgres";
/// PostgreSQL's code for "other sessions are using the database".
const IN_USE: &str = "55006";

/// Locked files by path; freed when dropped.
type Locks = BTreeMap<PathBuf, File>;

/// The test databases of the crates of one checkout.
#[derive(Debug, Clone)]
pub struct TestDatabases {
    maintenance_url: String,
    names: Vec<String>,
}

/// What [`TestDatabases::drop_unused`] did.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Cleanup {
    /// Nothing: another test run works on this copy.
    InUse(String),
    /// Dropped the first ones; the second ones are still used: a session is connected, or tests that race requests are
    /// running in some checkout.
    Dropped(Vec<String>, Vec<String>),
}

impl TestDatabases {
    /// The databases of every crate of the checkout `manifest_dir` belongs to.
    ///
    /// # Panics
    ///
    /// When no test database is configured or the guard refuses it (see [`super::guarded_database_url`]).
    pub fn of_checkout(manifest_dir: &str) -> Self {
        let guarded = guarded_candidate(manifest_dir);
        let names = crate_dirs(&guarded.checkout)
            .iter()
            .filter_map(|dir| crate_database_url(&guarded.url, dir, &guarded.root).ok())
            .filter_map(|url| Some(parse_database_url(&url).ok()?.database))
            .collect();
        Self::named(&guarded.url, names).unwrap_or_else(|reason| panic!("refusing to clean up: {reason}"))
    }

    /// The databases `names` on the server of the test database `url`.
    ///
    /// # Errors
    ///
    /// `url` is not a local test database, or a name is not one of a test database.
    pub fn named(url: &str, names: Vec<String>) -> Result<Self, String> {
        for name in &names {
            check_test_database(&with_database(url, name)?, &[])?;
        }
        check_test_database(url, &[])?;
        Ok(Self {
            maintenance_url: with_database(url, MAINTENANCE_DATABASE)?,
            names,
        })
    }

    /// The copies on the server, sorted by name.
    ///
    /// # Errors
    ///
    /// Database failures.
    pub async fn copies(&self) -> laravel::Result<Vec<String>> {
        self.on_the_server(async || self.list().await).await
    }

    /// Drops every copy, unless another run works on one of them. A copy with a connected session stays, and so do the
    /// databases for tests that race requests while such a test runs anywhere: all checkouts share their lock.
    ///
    /// # Errors
    ///
    /// Database and lock file failures; the copies dropped before are gone.
    pub async fn drop_unused(&self) -> laravel::Result<Cleanup> {
        self.on_the_server(async || {
            let (racing, mut copies): (Vec<_>, Vec<_>) = self
                .list()
                .await?
                .into_iter()
                .partition(|copy| self.lock_file(copy) == concurrent_lock_file());
            // WHY all locks first: a run that uses one copy will ask for the others next.
            let _locks = match lock_all(copies.iter().map(|copy| (copy.as_str(), self.lock_file(copy))))? {
                Ok(locks) => locks,
                Err(copy) => return Ok(Cleanup::InUse(copy)),
            };
            let (mut dropped, mut used) = (Vec::new(), Vec::new());
            let turn = lock_all(racing.iter().map(|copy| (copy.as_str(), concurrent_lock_file())))?;
            if turn.is_ok() {
                copies.extend(racing);
            } else {
                used.extend(racing);
            }
            for copy in copies {
                if drop_database(&copy).await? {
                    dropped.push(copy);
                } else {
                    used.push(copy);
                }
            }
            Ok(Cleanup::Dropped(dropped, used))
        })
        .await
    }

    /// Runs `work` connected to the server, outside any test database.
    async fn on_the_server<T>(&self, work: impl AsyncFnOnce() -> T) -> T {
        Application::configure()
            .for_testing(env!("CARGO_MANIFEST_DIR"))
            .with_envs(TEST_ENV)
            .with_env("DATABASE_URL", self.maintenance_url.clone())
            .create()
            .scope(work)
            .await
    }

    /// The copies among the databases of the connected server.
    async fn list(&self) -> laravel::Result<Vec<String>> {
        let rows = db::query!("SELECT datname::text AS name FROM pg_database ORDER BY datname")
            .select()
            .await?;
        let mut copies = Vec::new();
        for row in rows {
            let name: String = row.try_get("name")?;
            if self.names.iter().any(|database| copy_suffix(&name, database).is_some()) {
                copies.push(name);
            }
        }
        Ok(copies)
    }

    /// The file a test locks while it uses `copy`.
    fn lock_file(&self, copy: &str) -> PathBuf {
        let owner = self
            .names
            .iter()
            .find_map(|name| Some((name, copy_suffix(copy, name)?)));
        match owner {
            Some((_, CONCURRENT_SUFFIX)) | None => concurrent_lock_file(),
            Some((name, suffix)) => slot_lock_file(name, suffix),
        }
    }
}

/// Locks the file of every copy; else the first copy whose file is locked already. Copies may share a file.
fn lock_all<'a>(files: impl Iterator<Item = (&'a str, PathBuf)>) -> io::Result<Result<Locks, String>> {
    let mut locks = Locks::new();
    for (copy, path) in files {
        let Entry::Vacant(entry) = locks.entry(path) else {
            continue;
        };
        if let Some(folder) = entry.key().parent() {
            fs::create_dir_all(folder)?;
        }
        let file = OpenOptions::new()
            .create(true)
            .truncate(false)
            .write(true)
            .open(entry.key())?;
        match file.try_lock() {
            Ok(()) => entry.insert(file),
            Err(TryLockError::WouldBlock) => return Ok(Err(copy.to_string())),
            Err(TryLockError::Error(error)) => return Err(error),
        };
    }
    Ok(Ok(locks))
}

/// Drops `copy`; `false` when a session is connected to it.
async fn drop_database(copy: &str) -> laravel::Result<bool> {
    // WHY never FORCE: a run in a container has locks of its own, but its connections are seen here.
    // gp247-sql-safe: a name read from pg_database that `copy_suffix` accepted (letters, digits, `_`), quoted
    let sql = AssertSqlSafe(format!("DROP DATABASE IF EXISTS \"{copy}\""));
    let Err(error) = db::default_connection()?.query(sql).statement().await else {
        return Ok(true);
    };
    let code = error
        .downcast_ref::<db::DatabaseError>()
        .and_then(|error| error.as_server_error()?.code.as_deref());
    if code == Some(IN_USE) { Ok(false) } else { Err(error) }
}

/// What follows `database` in the name of one of its copies: `7`, `unit_7` or `concurrent`.
fn copy_suffix<'a>(name: &'a str, database: &str) -> Option<&'a str> {
    let suffix = name.strip_prefix(database)?.strip_prefix('_')?;
    let number = suffix.strip_prefix("unit_").unwrap_or(suffix);
    let numbered = !number.is_empty() && number.bytes().all(|byte| byte.is_ascii_digit());
    (numbered || suffix == CONCURRENT_SUFFIX).then_some(suffix)
}

/// The file a test locks while it uses copy `suffix` of `database`.
///
/// WHY repeated here: the framework keeps this private. A Feature-Test fails when a new version locks another file.
fn slot_lock_file(database: &str, suffix: &str) -> PathBuf {
    let key = format!("postgres:{database}")
        .bytes()
        .fold(0xcbf2_9ce4_8422_2325_u64, |hash, byte| {
            (hash ^ u64::from(byte)).wrapping_mul(0x0100_0000_01b3)
        });
    std::env::temp_dir()
        .join("laravel-rust-test-databases")
        .join(format!("{key:016x}-{suffix}.lock"))
}

/// The directories of the packages of `checkout` whose tests may use a database.
fn crate_dirs(checkout: &Path) -> Vec<PathBuf> {
    let members = ["crates", "extensions"]
        .iter()
        .filter_map(|folder| fs::read_dir(checkout.join(folder)).ok())
        .flat_map(|entries| entries.flatten().map(|entry| entry.path()));
    [checkout.to_path_buf(), checkout.join("tests-private")]
        .into_iter()
        .chain(members)
        .filter(|dir| dir.join("Cargo.toml").is_file())
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_copies_of_the_very_database_are_recognised() {
        for (name, suffix) in [
            ("scart_test_core_1", Some("1")),
            ("scart_test_core_unit_12", Some("unit_12")),
            ("scart_test_core_concurrent", Some("concurrent")),
            ("scart_test_core", None),
            ("scart_test_core_", None),
            ("scart_test_core_unit_", None),
            ("scart_test_core_b5c_1", None),
            ("scart_test_core2_1", None),
            ("scart_test_b5c_core_1", None),
            ("scart_dev", None),
        ] {
            assert_eq!(copy_suffix(name, "scart_test_core"), suffix, "{name}");
        }
    }

    /// The databases of two crates for tests that race requests are guarded by one file.
    #[test]
    fn copies_that_share_a_lock_file_do_not_block_each_other() {
        let local = "postgres://u@127.0.0.1/scart_test";
        let names = vec!["scart_test_core".to_string(), "scart_test_shop".to_string()];
        let databases = TestDatabases::named(local, names).unwrap();
        let shared = databases.lock_file("scart_test_core_concurrent");
        assert_eq!(shared, databases.lock_file("scart_test_shop_concurrent"));
        assert_ne!(
            databases.lock_file("scart_test_core_1"),
            databases.lock_file("scart_test_shop_1")
        );

        let file = std::env::temp_dir().join(format!("gp247-lock-{}.lock", laravel::str::random(12)));
        let copies = || ["a", "b"].into_iter().map(|copy| (copy, file.clone()));
        let locks = lock_all(copies()).unwrap().expect("nobody else holds it");
        assert_eq!(locks.len(), 1);
        assert_eq!(
            lock_all(copies()).unwrap().unwrap_err(),
            "a",
            "held by the first caller"
        );
        drop(locks);
        assert!(lock_all(copies()).unwrap().is_ok());
        fs::remove_file(&file).unwrap();
    }

    #[test]
    fn databases_that_are_not_for_tests_are_refused() {
        let local = "postgres://u:secret@127.0.0.1:45433/scart_test";
        assert!(TestDatabases::named(local, vec!["scart_dev".into()]).is_err());
        assert!(TestDatabases::named("postgres://u@127.0.0.1/scart_dev", vec!["scart_test_core".into()]).is_err());
        assert!(TestDatabases::named("postgres://u@db.example.com/scart_test", Vec::new()).is_err());
        let databases = TestDatabases::named(local, vec!["scart_test_core".into()]).unwrap();
        assert_eq!(
            databases.maintenance_url,
            "postgres://u:secret@127.0.0.1:45433/postgres"
        );
    }

    #[test]
    fn every_package_of_the_checkout_is_covered() {
        let checkout = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
        let dirs = crate_dirs(&checkout);
        for package in ["", "crates/core", "crates/shop", "extensions/address-vn"] {
            assert!(dirs.contains(&checkout.join(package)), "{package}");
        }
    }
}
