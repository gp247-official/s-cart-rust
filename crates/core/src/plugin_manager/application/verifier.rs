//! Checks a staged package before its manifest is even read: the signature over the exact bytes of
//! `checksums.json` must verify with a trusted, unrevoked key, then every file must match its checksum and the
//! file set must equal the signed list. Blocking I/O: call from `spawn_blocking`.
// @aidlc-unit plugin-manager
// @aidlc-story US-plugin-manager-package-integrity
// @aidlc-adr ADR-plugin-manager-package-signature-checksum

use std::collections::BTreeMap;
use std::fs::File;
use std::io::{self, Read};
use std::path::Path;

use ed25519_dalek::{Signature, VerifyingKey};
use sha2::{Digest, Sha256};

use super::intake::list_files;
use super::trusted_keys::TrustedKeySet;
use crate::plugin_manager::domain::checksums::{Checksums, MAX_INTEGRITY_FILE_BYTES, SignatureFile, hex};
use crate::plugin_manager::domain::errors::{PackageProblem, ProblemCode};
use crate::plugin_manager::domain::package_paths::{CHECKSUMS_FILE, SIGNATURE_FILE, is_integrity_file};

/// Bytes read from an integrity file: one more than allowed, so an oversized file fails its format check.
const INTEGRITY_READ_LIMIT: u64 = MAX_INTEGRITY_FILE_BYTES as u64 + 1;

/// What the checks established about a package.
///
/// AI-DLC: unit plugin-manager · story US-plugin-manager-package-integrity
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VerifiedPackage {
    /// Key id of the signing key.
    pub key_id: String,
    /// SHA-256 of `checksums.json` (identifies the exact package content).
    pub checksum: String,
    /// Files of the package (integrity files excluded), sorted.
    pub files: Vec<String>,
}

/// SHA-256 hex of `bytes`.
///
/// AI-DLC: unit plugin-manager · story US-plugin-manager-package-integrity
pub fn sha256_hex(bytes: &[u8]) -> String {
    hex(&Sha256::digest(bytes))
}

/// SHA-256 hex of the file at `path`, read in chunks.
///
/// # Errors
///
/// I/O failures.
pub fn sha256_file(path: &Path) -> io::Result<String> {
    let mut file = File::open(path)?;
    let mut hasher = Sha256::new();
    let mut buffer = vec![0u8; 64 * 1024];
    loop {
        let read = file.read(&mut buffer)?;
        if read == 0 {
            break;
        }
        hasher.update(&buffer[..read]);
    }
    Ok(hex(&hasher.finalize()))
}

/// Reads an integrity file of at most the allowed size; `None` when absent.
fn read_small(path: &Path) -> io::Result<Option<Vec<u8>>> {
    match File::open(path) {
        Ok(file) => {
            let mut bytes = Vec::new();
            file.take(INTEGRITY_READ_LIMIT).read_to_end(&mut bytes)?;
            Ok(Some(bytes))
        }
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(error) => Err(error),
    }
}

/// Checks the signature and the checksums of the package staged in `root` against `keys`.
///
/// # Errors
///
/// `Err(Ok(problems))` when the package is refused (`signature_untrusted`, `signature_invalid`,
/// `checksum_mismatch`, `missing_file`, `unlisted_file`); `Err(Err(io))` when the staging cannot be read.
///
/// AI-DLC: unit plugin-manager · story US-plugin-manager-package-integrity
pub fn verify(root: &Path, keys: &TrustedKeySet) -> Result<VerifiedPackage, Result<Vec<PackageProblem>, io::Error>> {
    let refused = |code, detail: &str| Err(Ok(vec![PackageProblem::new(code, detail)]));
    let Some(signature_bytes) = read_small(&root.join(SIGNATURE_FILE)).map_err(Err)? else {
        return refused(ProblemCode::SignatureUntrusted, "the package is not signed");
    };
    let signature = SignatureFile::parse(&signature_bytes).map_err(|p| Ok(vec![p]))?;
    let Some(key) = keys.find(&signature.key_id) else {
        return refused(ProblemCode::SignatureUntrusted, &signature.key_id);
    };
    if key.revoked {
        return refused(ProblemCode::SignatureUntrusted, &format!("{} (revoked)", key.id));
    }
    let Some(checksums_bytes) = read_small(&root.join(CHECKSUMS_FILE)).map_err(Err)? else {
        return refused(ProblemCode::MissingFile, CHECKSUMS_FILE);
    };
    if !signature_valid(&key.public_key, &checksums_bytes, &signature.signature) {
        return refused(ProblemCode::SignatureInvalid, "signature");
    }
    let checksums = Checksums::parse(&checksums_bytes).map_err(|p| Ok(vec![p]))?;
    let files: Vec<String> = list_files(root)
        .map_err(Err)?
        .into_iter()
        .filter(|f| !is_integrity_file(f))
        .collect();
    let mut actual = BTreeMap::new();
    for file in &files {
        actual.insert(file.clone(), sha256_file(&root.join(file)).map_err(Err)?);
    }
    let problems = checksums.compare(&actual);
    if !problems.is_empty() {
        return Err(Ok(problems));
    }
    Ok(VerifiedPackage {
        key_id: key.id.clone(),
        checksum: sha256_hex(&checksums_bytes),
        files,
    })
}

/// Whether `signature` is a valid strict Ed25519 signature of `message` by `public_key`.
///
/// AI-DLC: unit plugin-manager · story US-plugin-manager-package-integrity
pub fn signature_valid(public_key: &[u8; 32], message: &[u8], signature: &[u8]) -> bool {
    let Ok(key) = VerifyingKey::from_bytes(public_key) else {
        return false;
    };
    let Ok(bytes) = <[u8; 64]>::try_from(signature) else {
        return false;
    };
    key.verify_strict(message, &Signature::from_bytes(&bytes)).is_ok()
}

/// Re-checks an installed version directory against its own signed list (doctor, rollback): `true` when every file
/// still matches and `checksums.json` still hashes to `expected_checksum`.
///
/// # Errors
///
/// I/O failures other than a missing file.
///
/// AI-DLC: unit plugin-manager · story US-plugin-manager-package-integrity
pub fn still_intact(root: &Path, expected_checksum: &str) -> io::Result<bool> {
    let Some(bytes) = read_small(&root.join(CHECKSUMS_FILE))? else {
        return Ok(false);
    };
    if sha256_hex(&bytes) != expected_checksum {
        return Ok(false);
    }
    let Ok(checksums) = Checksums::parse(&bytes) else {
        return Ok(false);
    };
    let mut actual = BTreeMap::new();
    for file in list_files(root)?.into_iter().filter(|f| !is_integrity_file(f)) {
        let digest = sha256_file(&root.join(&file))?;
        actual.insert(file, digest);
    }
    Ok(checksums.compare(&actual).is_empty())
}
