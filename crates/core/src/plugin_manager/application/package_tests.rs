//! Unit tests of package intake, verification and signing, on packages built in a temporary directory.
// @aidlc-unit plugin-manager
// @aidlc-story US-plugin-manager-package-integrity

use std::fs;
use std::io::{Cursor, Write};
use std::path::{Path, PathBuf};

use ed25519_dalek::SigningKey;
use zip::CompressionMethod;
use zip::write::{SimpleFileOptions, ZipWriter};

use super::intake::{IntakeError, list_files, stage_directory, stage_zip};
use super::signing::{SigningError, read_public_key_file, read_secret_key_file, sign_directory, write_key_pair};
use super::trusted_keys::{KeySource, TrustedKey, TrustedKeySet, key_id};
use super::verifier::{signature_valid, still_intact, verify};
use crate::plugin_manager::domain::base64;
use crate::plugin_manager::domain::errors::ProblemCode;

/// A temporary directory removed on drop.
struct Temp(PathBuf);

impl Temp {
    fn new() -> Self {
        let dir = std::env::temp_dir().join(format!("gp247-pm-{}", laravel::str::random(16)));
        fs::create_dir_all(&dir).unwrap();
        Self(dir)
    }

    fn path(&self) -> &Path {
        &self.0
    }
}

impl Drop for Temp {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

const MANIFEST: &[u8] = br#"{"manifestVersion":1}"#;

/// Zip bytes with `entries` written with `method`.
fn zip_bytes(entries: &[(&str, &[u8])], method: CompressionMethod) -> Vec<u8> {
    let mut writer = ZipWriter::new(Cursor::new(Vec::new()));
    let options = SimpleFileOptions::default().compression_method(method);
    for (name, bytes) in entries {
        writer.start_file(*name, options).unwrap();
        writer.write_all(bytes).unwrap();
    }
    writer.finish().unwrap().into_inner()
}

/// Writes `bytes` as `package.zip` in `temp`.
fn zip_file(temp: &Temp, bytes: &[u8]) -> PathBuf {
    let path = temp.path().join("package.zip");
    fs::write(&path, bytes).unwrap();
    path
}

/// Code of the first problem of a refused intake.
fn refused(result: Result<impl std::fmt::Debug, IntakeError>) -> ProblemCode {
    match result {
        Err(IntakeError::Refused(problems)) => problems[0].code,
        other => panic!("expected a refusal, got {other:?}"),
    }
}

/// Stages a zip of `entries` (stored).
fn stage(entries: &[(&str, &[u8])]) -> Result<PathBuf, IntakeError> {
    let temp = Temp::new();
    let zip = zip_file(&temp, &zip_bytes(entries, CompressionMethod::Stored));
    stage_zip(&zip, &temp.path().join("staging")).map(|s| s.path().to_path_buf())
}

/// Patches the general-purpose flag and compression method of every local and central header.
fn patch_headers(bytes: &mut [u8], flag: Option<u16>, method: Option<u16>) {
    let mut i = 0;
    while i + 12 <= bytes.len() {
        let offsets = match &bytes[i..i + 4] {
            [0x50, 0x4b, 0x03, 0x04] => Some((6, 8)),
            [0x50, 0x4b, 0x01, 0x02] => Some((8, 10)),
            _ => None,
        };
        if let Some((flag_at, method_at)) = offsets {
            if let Some(flag) = flag {
                bytes[i + flag_at..i + flag_at + 2].copy_from_slice(&flag.to_le_bytes());
            }
            if let Some(method) = method {
                bytes[i + method_at..i + method_at + 2].copy_from_slice(&method.to_le_bytes());
            }
        }
        i += 1;
    }
}

#[test]
fn a_valid_zip_is_staged_and_its_staging_is_removed_on_drop() {
    let temp = Temp::new();
    let zip = zip_file(
        &temp,
        &zip_bytes(
            &[("gp247.json", MANIFEST), ("public/css/a.css", b"a{}")],
            CompressionMethod::Deflated,
        ),
    );
    let staging = stage_zip(&zip, &temp.path().join("staging")).unwrap();
    assert_eq!(list_files(staging.path()).unwrap(), ["gp247.json", "public/css/a.css"]);
    let dir = staging.path().to_path_buf();
    drop(staging);
    assert!(!dir.exists());
}

#[test]
fn unsafe_names_are_refused() {
    for name in ["../evil.txt", "/abs.txt", "a\\b.txt", ".env", "a/./b.txt", "C:/x.txt"] {
        assert_eq!(
            refused(stage(&[("gp247.json", MANIFEST), (name, b"x")])),
            ProblemCode::UnsafeEntry,
            "{name}"
        );
    }
}

#[test]
fn case_insensitive_duplicates_are_refused() {
    let code = refused(stage(&[
        ("gp247.json", MANIFEST),
        ("views/A.html", b"1"),
        ("views/a.html", b"2"),
    ]));
    assert_eq!(code, ProblemCode::DuplicateEntry);
}

#[test]
fn symlinks_are_refused() {
    let temp = Temp::new();
    let mut writer = ZipWriter::new(Cursor::new(Vec::new()));
    writer.start_file("gp247.json", SimpleFileOptions::default()).unwrap();
    writer.write_all(MANIFEST).unwrap();
    writer
        .add_symlink("link", "/etc/passwd", SimpleFileOptions::default())
        .unwrap();
    let zip = zip_file(&temp, &writer.finish().unwrap().into_inner());
    assert_eq!(
        refused(stage_zip(&zip, &temp.path().join("s"))),
        ProblemCode::UnsafeEntry
    );
}

#[test]
fn compression_bombs_and_oversized_files_are_refused() {
    let temp = Temp::new();
    let zeros = vec![0u8; 1024 * 1024];
    let bomb = zip_file(
        &temp,
        &zip_bytes(
            &[("gp247.json", MANIFEST), ("big.css", &zeros)],
            CompressionMethod::Deflated,
        ),
    );
    assert_eq!(
        refused(stage_zip(&bomb, &temp.path().join("s"))),
        ProblemCode::CompressionRatio
    );
    let large = vec![b'a'; 2 * 1024 * 1024 + 1];
    let temp2 = Temp::new();
    let big = zip_file(
        &temp2,
        &zip_bytes(
            &[("gp247.json", MANIFEST), ("big.css", &large)],
            CompressionMethod::Stored,
        ),
    );
    assert_eq!(
        refused(stage_zip(&big, &temp2.path().join("s"))),
        ProblemCode::PackageTooLarge
    );
}

#[test]
fn other_compressions_and_encryption_are_refused() {
    let mut bzip = zip_bytes(&[("gp247.json", MANIFEST)], CompressionMethod::Stored);
    patch_headers(&mut bzip, None, Some(12));
    let temp = Temp::new();
    assert_eq!(
        refused(stage_zip(&zip_file(&temp, &bzip), &temp.path().join("s"))),
        ProblemCode::UnsupportedCompression
    );
    let mut encrypted = zip_bytes(&[("gp247.json", MANIFEST)], CompressionMethod::Stored);
    patch_headers(&mut encrypted, Some(1), None);
    let temp2 = Temp::new();
    assert_eq!(
        refused(stage_zip(&zip_file(&temp2, &encrypted), &temp2.path().join("s"))),
        ProblemCode::UnsafeEntry
    );
}

#[test]
fn the_layout_needs_the_manifest_at_the_root() {
    assert_eq!(
        refused(stage(&[("Banner/gp247.json", MANIFEST)])),
        ProblemCode::InvalidLayout
    );
    match stage(&[("Banner/gp247.json", MANIFEST)]) {
        Err(IntakeError::Refused(p)) => assert!(p[0].detail.contains("Banner")),
        other => panic!("{other:?}"),
    }
    assert_eq!(refused(stage(&[("readme.txt", b"x")])), ProblemCode::InvalidLayout);
    let temp = Temp::new();
    let not_zip = zip_file(&temp, b"not a zip");
    assert_eq!(
        refused(stage_zip(&not_zip, &temp.path().join("s"))),
        ProblemCode::InvalidLayout
    );
}

#[test]
fn a_directory_is_staged_with_the_same_rules() {
    let source = Temp::new();
    fs::create_dir_all(source.path().join("views/blocks")).unwrap();
    fs::write(source.path().join("gp247.json"), MANIFEST).unwrap();
    fs::write(source.path().join("views/blocks/top.html"), b"<p>").unwrap();
    let staging_root = Temp::new();
    let staging = stage_directory(source.path(), staging_root.path()).unwrap();
    assert_eq!(
        list_files(staging.path()).unwrap(),
        ["gp247.json", "views/blocks/top.html"]
    );
    fs::write(source.path().join(".hidden"), b"x").unwrap();
    assert_eq!(
        refused(stage_directory(source.path(), staging_root.path())),
        ProblemCode::UnsafeEntry
    );
    assert_eq!(
        refused(stage_directory(&source.path().join("gp247.json"), staging_root.path())),
        ProblemCode::InvalidLayout
    );
}

/// A package directory with two files, signed by `key`.
fn signed_package(key: &SigningKey) -> Temp {
    let dir = Temp::new();
    fs::create_dir_all(dir.path().join("public")).unwrap();
    fs::write(dir.path().join("gp247.json"), MANIFEST).unwrap();
    fs::write(dir.path().join("public/a.css"), b"a{}").unwrap();
    sign_directory(dir.path(), key).unwrap();
    dir
}

/// A key set trusting `key` (revoked or not).
fn trusting(key: &SigningKey, revoked: bool) -> TrustedKeySet {
    let public = key.verifying_key().to_bytes();
    TrustedKeySet::new(
        vec![TrustedKey {
            id: key_id(&public),
            public_key: public,
            public_key_text: base64::encode(&public),
            label: "dev".into(),
            revoked,
            source: KeySource::Admin,
        }],
        vec![],
    )
}

/// Code of the first problem of a refused verification.
fn rejected(dir: &Path, keys: &TrustedKeySet) -> ProblemCode {
    match verify(dir, keys) {
        Err(Ok(problems)) => problems[0].code,
        other => panic!("expected a refusal, got {other:?}"),
    }
}

#[test]
fn a_signed_package_verifies_and_stays_intact() {
    let key = SigningKey::from_bytes(&[3; 32]);
    let dir = signed_package(&key);
    let verified = verify(dir.path(), &trusting(&key, false)).unwrap();
    assert_eq!(verified.files, ["gp247.json", "public/a.css"]);
    assert_eq!(verified.key_id, key_id(&key.verifying_key().to_bytes()));
    assert!(still_intact(dir.path(), &verified.checksum).unwrap());
    fs::write(dir.path().join("public/a.css"), b"b{}").unwrap();
    assert!(!still_intact(dir.path(), &verified.checksum).unwrap());
    assert!(!still_intact(dir.path(), "0").unwrap());
}

#[test]
fn tampered_unlisted_and_missing_files_are_refused() {
    let key = SigningKey::from_bytes(&[3; 32]);
    let keys = trusting(&key, false);
    let changed = signed_package(&key);
    fs::write(changed.path().join("public/a.css"), b"a{ }").unwrap();
    assert_eq!(rejected(changed.path(), &keys), ProblemCode::ChecksumMismatch);
    let extra = signed_package(&key);
    fs::write(extra.path().join("public/b.css"), b"b{}").unwrap();
    assert_eq!(rejected(extra.path(), &keys), ProblemCode::UnlistedFile);
    let missing = signed_package(&key);
    fs::remove_file(missing.path().join("public/a.css")).unwrap();
    assert_eq!(rejected(missing.path(), &keys), ProblemCode::MissingFile);
    let no_list = signed_package(&key);
    fs::remove_file(no_list.path().join("checksums.json")).unwrap();
    assert_eq!(rejected(no_list.path(), &keys), ProblemCode::MissingFile);
}

#[test]
fn unsigned_unknown_revoked_and_forged_signatures_are_refused() {
    let key = SigningKey::from_bytes(&[3; 32]);
    let other = SigningKey::from_bytes(&[4; 32]);
    let dir = signed_package(&key);
    assert_eq!(
        rejected(dir.path(), &trusting(&other, false)),
        ProblemCode::SignatureUntrusted
    );
    assert_eq!(
        rejected(dir.path(), &trusting(&key, true)),
        ProblemCode::SignatureUntrusted
    );
    let respaced = signed_package(&key);
    let text = fs::read_to_string(respaced.path().join("checksums.json")).unwrap();
    fs::write(respaced.path().join("checksums.json"), text.replace(':', ": ")).unwrap();
    assert_eq!(
        rejected(respaced.path(), &trusting(&key, false)),
        ProblemCode::SignatureInvalid
    );
    let unsigned = signed_package(&key);
    fs::remove_file(unsigned.path().join("signature")).unwrap();
    assert_eq!(
        rejected(unsigned.path(), &trusting(&key, false)),
        ProblemCode::SignatureUntrusted
    );
    let garbage = signed_package(&key);
    fs::write(garbage.path().join("signature"), b"{}").unwrap();
    assert_eq!(
        rejected(garbage.path(), &trusting(&key, false)),
        ProblemCode::SignatureInvalid
    );
    assert!(!signature_valid(&[0; 32], b"m", &[0; 64]));
    assert!(!signature_valid(&key.verifying_key().to_bytes(), b"m", &[0; 10]));
}

#[test]
fn key_pairs_are_written_once_and_read_back() {
    let dir = Temp::new();
    let files = write_key_pair(dir.path(), "dev").unwrap();
    assert!(matches!(
        write_key_pair(dir.path(), "dev"),
        Err(SigningError::Exists(_))
    ));
    let secret = read_secret_key_file(&files.secret).unwrap();
    assert_eq!(key_id(&secret.verifying_key().to_bytes()), files.key_id);
    assert_eq!(read_public_key_file(&files.public).unwrap(), files.public_key);
    let bare = dir.path().join("bare.txt");
    fs::write(&bare, format!("{}\n", files.public_key)).unwrap();
    assert_eq!(read_public_key_file(&bare).unwrap(), files.public_key);
    assert!(matches!(
        read_secret_key_file(&files.public),
        Err(SigningError::InvalidKeyFile)
    ));
    let package = signed_package(&secret);
    let public = read_public_key_file(&files.public).unwrap();
    let keys = TrustedKeySet::new(
        vec![TrustedKey {
            id: files.key_id.clone(),
            public_key: super::trusted_keys::parse_public_key(&public).unwrap(),
            public_key_text: public,
            label: "dev".into(),
            revoked: false,
            source: KeySource::Admin,
        }],
        vec![],
    );
    assert!(verify(package.path(), &keys).is_ok());
}
