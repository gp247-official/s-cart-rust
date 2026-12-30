//! Brings a package (a `.zip` or a directory) into a fresh private staging directory, checking every entry on the
//! way: plain names only, regular files only, no encryption, stored / deflate only, byte limits counted on the
//! bytes really read, no case-insensitive duplicates, and `gp247.json` at the root. Every later check runs on the
//! staging copy, so what is installed is exactly what was checked. Blocking I/O: call from `spawn_blocking`.
// @aidlc-unit plugin-manager
// @aidlc-story US-plugin-manager-package-integrity
// @aidlc-story US-PLG-001
// @aidlc-adr ADR-plugin-manager-zip-intake-hardening

use std::fs::{self, File, OpenOptions};
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};

use zip::CompressionMethod;
use zip::ZipArchive;

use crate::plugin_manager::domain::errors::{PackageProblem, ProblemCode};
use crate::plugin_manager::domain::package_paths::{
    MANIFEST_FILE, MAX_ENTRIES, MAX_FILE_BYTES, MAX_ZIP_BYTES, PackageTally, ratio_allowed, sanitize,
};

/// Size of one read while copying a file.
const CHUNK: usize = 64 * 1024;
/// Unix file-type bits of a regular file and of a directory.
const S_IFMT: u32 = 0o170_000;
/// Regular file.
const S_IFREG: u32 = 0o100_000;
/// Directory.
const S_IFDIR: u32 = 0o040_000;

/// Why a package did not reach staging.
///
/// AI-DLC: unit plugin-manager · story US-plugin-manager-package-integrity
#[derive(Debug, thiserror::Error)]
pub enum IntakeError {
    /// The package breaks a rule; the problems name the entry concerned.
    #[error("the package was refused: {}", .0.iter().map(ToString::to_string).collect::<Vec<_>>().join("; "))]
    Refused(Vec<PackageProblem>),
    /// The staging directory could not be written.
    #[error("the package could not be staged: {0}")]
    Io(#[from] io::Error),
}

impl IntakeError {
    /// A refusal with one problem.
    fn refused(code: ProblemCode, detail: impl Into<String>) -> Self {
        Self::Refused(vec![PackageProblem::new(code, detail)])
    }
}

impl From<PackageProblem> for IntakeError {
    fn from(problem: PackageProblem) -> Self {
        Self::Refused(vec![problem])
    }
}

/// A staging directory that is removed when dropped (unless its content was moved away).
///
/// AI-DLC: unit plugin-manager · story US-plugin-manager-package-integrity
#[derive(Debug)]
pub struct Staging {
    dir: PathBuf,
}

impl Staging {
    /// Creates `<root>/<random>/` (the root is created when missing).
    ///
    /// # Errors
    ///
    /// I/O failures.
    pub fn create(root: &Path) -> io::Result<Self> {
        fs::create_dir_all(root)?;
        let dir = root.join(laravel::str::random(24));
        fs::create_dir(&dir)?;
        Ok(Self { dir })
    }

    /// The staging directory.
    pub fn path(&self) -> &Path {
        &self.dir
    }
}

impl Drop for Staging {
    fn drop(&mut self) {
        match fs::remove_dir_all(&self.dir) {
            Ok(()) => {}
            Err(error) if error.kind() == io::ErrorKind::NotFound => {}
            Err(error) => tracing::warn!(%error, "extension staging directory left behind"),
        }
    }
}

/// Extracts the zip at `zip_path` into a new staging directory under `staging_root`.
///
/// # Errors
///
/// [`IntakeError::Refused`] with the first broken rule (`package_too_large`, `unsafe_entry`, `duplicate_entry`,
/// `compression_ratio`, `unsupported_compression`, `invalid_layout`); [`IntakeError::Io`] when staging fails.
/// Nothing is left in staging after an error.
///
/// AI-DLC: unit plugin-manager · story US-plugin-manager-package-integrity
pub fn stage_zip(zip_path: &Path, staging_root: &Path) -> Result<Staging, IntakeError> {
    let size = fs::metadata(zip_path)?.len();
    if size > MAX_ZIP_BYTES {
        return Err(IntakeError::refused(ProblemCode::PackageTooLarge, "zip"));
    }
    let mut archive = ZipArchive::new(File::open(zip_path)?)
        .map_err(|_| IntakeError::refused(ProblemCode::InvalidLayout, "not a zip archive"))?;
    if archive.len() > MAX_ENTRIES {
        return Err(IntakeError::refused(
            ProblemCode::PackageTooLarge,
            format!("more than {MAX_ENTRIES} entries"),
        ));
    }
    let staging = Staging::create(staging_root)?;
    let mut tally = PackageTally::default();
    let mut names = Vec::new();
    for index in 0..archive.len() {
        let Some(name) = check_entry(&mut archive, index, &mut tally)? else {
            continue;
        };
        let mut entry = archive
            .by_index(index)
            .map_err(|_| IntakeError::refused(ProblemCode::UnsafeEntry, name.clone()))?;
        let compressed = entry.compressed_size();
        let written = copy_limited(&mut entry, &staging.path().join(&name), &name, &mut tally)?;
        if !ratio_allowed(compressed, written) {
            return Err(IntakeError::refused(ProblemCode::CompressionRatio, name));
        }
        names.push(name);
    }
    check_layout(&names)?;
    Ok(staging)
}

/// Checks entry `index` from its header; `Some(name)` for a file to extract, `None` for a directory.
fn check_entry(
    archive: &mut ZipArchive<File>,
    index: usize,
    tally: &mut PackageTally,
) -> Result<Option<String>, IntakeError> {
    let entry = archive
        .by_index_raw(index)
        .map_err(|_| IntakeError::refused(ProblemCode::UnsafeEntry, format!("entry {index}")))?;
    let raw = String::from_utf8_lossy(entry.name_raw()).into_owned();
    let name = std::str::from_utf8(entry.name_raw())
        .ok()
        .filter(|_| entry.enclosed_name().is_some())
        .map(str::to_string)
        .ok_or_else(|| IntakeError::refused(ProblemCode::UnsafeEntry, sanitize(&raw)))?;
    let is_dir = entry.is_dir();
    tally.admit(&name, is_dir)?;
    let mode_ok = entry
        .unix_mode()
        .is_none_or(|mode| matches!(mode & S_IFMT, 0 | S_IFREG) || (is_dir && mode & S_IFMT == S_IFDIR));
    if entry.is_symlink() || !mode_ok || entry.encrypted() {
        return Err(IntakeError::refused(ProblemCode::UnsafeEntry, name));
    }
    if is_dir {
        return Ok(None);
    }
    if !matches!(
        entry.compression(),
        CompressionMethod::Stored | CompressionMethod::Deflated
    ) {
        return Err(IntakeError::refused(ProblemCode::UnsupportedCompression, name));
    }
    if entry.size() > MAX_FILE_BYTES {
        return Err(IntakeError::refused(ProblemCode::PackageTooLarge, name));
    }
    if !ratio_allowed(entry.compressed_size(), entry.size()) {
        return Err(IntakeError::refused(ProblemCode::CompressionRatio, name));
    }
    Ok(Some(name))
}

/// Copies `reader` into a new file `target` (never overwriting, never following a link), counting real bytes.
fn copy_limited(
    reader: &mut impl Read,
    target: &Path,
    name: &str,
    tally: &mut PackageTally,
) -> Result<u64, IntakeError> {
    if let Some(parent) = target.parent() {
        fs::create_dir_all(parent)?;
    }
    let mut file = OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(target)
        .map_err(|error| {
            if error.kind() == io::ErrorKind::AlreadyExists {
                IntakeError::refused(ProblemCode::DuplicateEntry, name)
            } else {
                IntakeError::Io(error)
            }
        })?;
    let mut buffer = vec![0u8; CHUNK];
    let mut total: u64 = 0;
    loop {
        let read = reader
            .read(&mut buffer)
            .map_err(|_| IntakeError::refused(ProblemCode::InvalidLayout, format!("{name} is corrupt")))?;
        if read == 0 {
            break;
        }
        let read_u64 = u64::try_from(read).unwrap_or(u64::MAX);
        total = total.saturating_add(read_u64);
        tally.add_bytes(name, total, read_u64)?;
        file.write_all(&buffer[..read])?;
    }
    file.sync_all()?;
    Ok(total)
}

/// `gp247.json` must sit at the root; a package wrapped in one extra folder is refused with a hint.
fn check_layout(names: &[String]) -> Result<(), IntakeError> {
    if names.iter().any(|n| n == MANIFEST_FILE) {
        return Ok(());
    }
    let wrapped = names.iter().find_map(|n| {
        n.strip_suffix(&format!("/{MANIFEST_FILE}"))
            .filter(|dir| !dir.contains('/'))
    });
    let detail = match wrapped {
        Some(folder) => format!("gp247.json is inside the folder {folder}; zip the folder's content, not the folder"),
        None => "gp247.json is missing at the package root".to_string(),
    };
    Err(IntakeError::refused(ProblemCode::InvalidLayout, detail))
}

/// Copies the package directory `source` into a new staging directory under `staging_root`, with the rules of
/// [`stage_zip`] (links and special files are refused, never followed).
///
/// # Errors
///
/// As [`stage_zip`].
///
/// AI-DLC: unit plugin-manager · story US-PLG-local-install-publishes-assets
pub fn stage_directory(source: &Path, staging_root: &Path) -> Result<Staging, IntakeError> {
    if !fs::symlink_metadata(source)?.is_dir() {
        return Err(IntakeError::refused(ProblemCode::InvalidLayout, "not a directory"));
    }
    let staging = Staging::create(staging_root)?;
    let mut tally = PackageTally::default();
    let mut names = Vec::new();
    let mut pending = vec![(source.to_path_buf(), String::new())];
    while let Some((dir, prefix)) = pending.pop() {
        let mut entries: Vec<fs::DirEntry> = fs::read_dir(&dir)?.collect::<Result<_, _>>()?;
        entries.sort_by_key(fs::DirEntry::file_name);
        for entry in entries {
            let file_name = entry.file_name();
            let Some(file_name) = file_name.to_str() else {
                return Err(IntakeError::refused(
                    ProblemCode::UnsafeEntry,
                    sanitize(&file_name.to_string_lossy()),
                ));
            };
            let name = format!("{prefix}{file_name}");
            let kind = fs::symlink_metadata(entry.path())?.file_type();
            if kind.is_dir() {
                tally.admit(&format!("{name}/"), true)?;
                pending.push((entry.path(), format!("{name}/")));
            } else if kind.is_file() {
                tally.admit(&name, false)?;
                let mut file = File::open(entry.path())?;
                copy_limited(&mut file, &staging.path().join(&name), &name, &mut tally)?;
                names.push(name);
            } else {
                return Err(IntakeError::refused(ProblemCode::UnsafeEntry, name));
            }
        }
    }
    check_layout(&names)?;
    Ok(staging)
}

/// Files of a staged package (package-relative, `/` separators), sorted.
///
/// # Errors
///
/// I/O failures.
///
/// AI-DLC: unit plugin-manager · story US-plugin-manager-package-integrity
pub fn list_files(root: &Path) -> io::Result<Vec<String>> {
    let mut files = Vec::new();
    let mut pending = vec![(root.to_path_buf(), String::new())];
    while let Some((dir, prefix)) = pending.pop() {
        for entry in fs::read_dir(&dir)? {
            let entry = entry?;
            let name = format!("{prefix}{}", entry.file_name().to_string_lossy());
            let kind = fs::symlink_metadata(entry.path())?.file_type();
            if kind.is_dir() {
                pending.push((entry.path(), format!("{name}/")));
            } else {
                files.push(name);
            }
        }
    }
    files.sort();
    Ok(files)
}
