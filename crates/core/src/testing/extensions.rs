//! Test helpers that put extension packages in place the way an administrator would: through the plugin
//! manager, signed by a publisher key the store trusts. Fixtures stay unsigned in the repository; each call signs
//! a fresh copy with the publisher key generated once per test process, so no secret key is ever committed and
//! successive versions of one extension come from the same publisher, as in real updates.
//!
//! Enabled with the `testing` cargo feature; never compiled into release binaries.
// @aidlc-unit plugin-manager
// @aidlc-story US-plugin-manager-package-integrity
// @aidlc-story US-PLG-001
// @aidlc-adr ADR-plugin-manager-package-signature-checksum

use std::fs;
use std::io::{Cursor, Write};
use std::path::{Path, PathBuf};
use std::sync::OnceLock;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

use crate::plugin_manager::application::intake::list_files;
use crate::plugin_manager::application::lifecycle::{
    ExtensionLifecycle, LifecycleResult, PackageSource, Staged, StagedStatus,
};
use crate::plugin_manager::application::records::Actor;
use crate::plugin_manager::application::signing::{KeyFiles, read_secret_key_file, sign_directory, write_key_pair};
use crate::plugin_manager::domain::errors::ProblemCode;

static WORK_COUNTER: AtomicUsize = AtomicUsize::new(0);
/// The publisher key of this test process.
static PUBLISHER: OnceLock<KeyFiles> = OnceLock::new();

/// A fresh scratch directory under the system temporary directory.
///
/// # Panics
///
/// When the directory cannot be created (test setup failure).
pub fn scratch_dir(prefix: &str) -> PathBuf {
    // WHY: nextest runs each test in its own process and Windows reuses process ids across runs; the start
    // time keeps directories of earlier runs from being picked up.
    let started = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |elapsed| elapsed.as_nanos());
    let dir = std::env::temp_dir().join(prefix).join(format!(
        "{}-{}-{}",
        std::process::id(),
        started,
        WORK_COUNTER.fetch_add(1, Ordering::SeqCst)
    ));
    fs::create_dir_all(&dir).expect("create scratch directory");
    dir
}

/// Copies directory `from` to `to` (created), files and subdirectories.
///
/// # Panics
///
/// On any file system error (test setup failure).
pub fn copy_dir(from: &Path, to: &Path) {
    fs::create_dir_all(to).expect("create directory");
    for entry in fs::read_dir(from).expect("read directory").flatten() {
        let target = to.join(entry.file_name());
        if entry.file_type().expect("file type").is_dir() {
            copy_dir(&entry.path(), &target);
        } else {
            fs::copy(entry.path(), &target).expect("copy file");
        }
    }
}

/// The files of package directory `dir` as a zip (forward-slash names), the way a marketplace serves them.
///
/// # Panics
///
/// On any file system error (test setup failure).
pub fn zip_directory(dir: &Path) -> Vec<u8> {
    let mut writer = zip::ZipWriter::new(Cursor::new(Vec::new()));
    for file in list_files(dir).expect("list the package") {
        writer
            .start_file(file.as_str(), zip::write::SimpleFileOptions::default())
            .expect("start zip entry");
        writer
            .write_all(&fs::read(dir.join(&file)).expect("read file"))
            .expect("write zip entry");
    }
    writer.finish().expect("finish zip").into_inner()
}

/// The running lifecycle service.
///
/// # Panics
///
/// When the plugin manager is not registered in the test application.
pub async fn lifecycle() -> laravel::container::Inject<ExtensionLifecycle> {
    laravel::resolve::<ExtensionLifecycle>()
        .await
        .expect("plugin manager lifecycle")
}

/// Copies package directory `dir`, generates a publisher key, trusts it and signs the copy; returns the signed
/// copy (in a scratch directory the caller may change further, then sign again with [`resign`]).
///
/// # Panics
///
/// On file system or signing errors, or when the key cannot be trusted (test setup failure).
pub async fn signed_copy(dir: &Path) -> PathBuf {
    let work = scratch_dir("gp247-signed-packages");
    let package = work.join("package");
    copy_dir(dir, &package);
    resign(&package).await;
    package
}

/// Signs package directory `package` again (after the test changed its files) with the publisher key of this
/// test process, trusting it first when the test database does not yet.
///
/// # Panics
///
/// On file system or signing errors, or when the key cannot be trusted (test setup failure).
pub async fn resign(package: &Path) {
    let publisher = PUBLISHER.get_or_init(|| {
        write_key_pair(&scratch_dir("gp247-test-publisher"), "test-publisher").expect("generate test key")
    });
    sign_with(package, publisher).await;
}

/// Signs package directory `package` with a key of another, newly trusted publisher; returns its key id.
///
/// # Panics
///
/// On file system or signing errors, or when the key cannot be trusted (test setup failure).
pub async fn sign_as_other_publisher(package: &Path) -> String {
    let keys = scratch_dir("gp247-test-keys").join(format!("other-{}", WORK_COUNTER.fetch_add(1, Ordering::SeqCst)));
    let files = write_key_pair(&keys, "other-publisher").expect("generate test key");
    sign_with(package, &files).await;
    files.key_id
}

/// Trusts `files` (once) and signs `package` with it.
async fn sign_with(package: &Path, files: &KeyFiles) {
    match lifecycle()
        .await
        .add_key(&files.public_key, "test publisher", &Actor::cli())
        .await
    {
        Err(error) if error.code() != Some(ProblemCode::AlreadyInstalled) => panic!("trust test key: {error}"),
        _ => {}
    }
    let secret = read_secret_key_file(&files.secret).expect("read test key");
    sign_directory(package, &secret).expect("sign package");
}

/// Installs package directory `dir` through the plugin manager — signed copy, staged, its permissions approved
/// — so it runs as an administrator's upload would.
///
/// # Errors
///
/// The refusal of the plugin manager when the package is rejected (nothing is installed).
///
/// # Panics
///
/// On test setup failures (file system, key generation).
pub async fn install_and_activate(dir: &Path) -> LifecycleResult<Staged> {
    let package = signed_copy(dir).await;
    let result = activate(&package).await;
    if let Some(work) = package.parent() {
        // WHY: the plugin manager copied what it kept; a leftover scratch copy is harmless, so a failed
        // cleanup is not a test failure.
        fs::remove_dir_all(work).ok();
    }
    result
}

/// Stages the signed package directory `package` and approves its permissions when they wait for approval.
///
/// # Errors
///
/// The refusal of the plugin manager.
pub async fn activate(package: &Path) -> LifecycleResult<Staged> {
    let lifecycle = lifecycle().await;
    let actor = Actor::cli();
    let mut staged = lifecycle
        .stage(PackageSource::Directory(package.to_path_buf()), &actor)
        .await?;
    if staged.status == StagedStatus::PendingApproval {
        lifecycle
            .approve(staged.group, &staged.key, &staged.permissions_hash, &actor)
            .await?;
        staged.status = StagedStatus::Activated;
    }
    Ok(staged)
}
