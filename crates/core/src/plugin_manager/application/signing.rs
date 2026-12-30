//! Signing a package directory for developers (`gp247:ext-keygen`, `gp247:ext-sign`): an Ed25519 key pair from the
//! operating system's random source, `checksums.json` over every file, and `signature` over its exact bytes. The
//! secret key lives only in its own file and is never printed or logged. Blocking I/O: call from `spawn_blocking`.
// @aidlc-unit plugin-manager
// @aidlc-story US-plugin-manager-package-integrity
// @aidlc-adr ADR-plugin-manager-package-signature-checksum

use std::collections::BTreeMap;
use std::fs::{self, OpenOptions};
use std::io::{self, Write};
use std::path::{Path, PathBuf};

use ed25519_dalek::{Signer, SigningKey};
use laravel::crypt::{Cipher, Encrypter};
use serde_json::{Value, json};

use super::intake::list_files;
use super::trusted_keys::key_id;
use super::verifier::{sha256_file, sha256_hex};
use crate::plugin_manager::domain::base64;
use crate::plugin_manager::domain::checksums::{Checksums, SIGNATURE_ALGORITHM, SignatureFile};
use crate::plugin_manager::domain::package_paths::{CHECKSUMS_FILE, SIGNATURE_FILE, is_integrity_file};

/// Largest key file read.
const MAX_KEY_FILE_BYTES: u64 = 4 * 1024;

/// Paths of a newly written key pair.
///
/// AI-DLC: unit plugin-manager · story US-plugin-manager-package-integrity
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct KeyFiles {
    /// Key id of the pair.
    pub key_id: String,
    /// Secret key file (keep private).
    pub secret: PathBuf,
    /// Public key file (give to site administrators).
    pub public: PathBuf,
    /// Public key as base64.
    pub public_key: String,
}

/// What signing wrote.
///
/// AI-DLC: unit plugin-manager · story US-plugin-manager-package-integrity
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Signed {
    /// Key id used.
    pub key_id: String,
    /// SHA-256 of the written `checksums.json`.
    pub checksum: String,
    /// Number of files listed.
    pub files: usize,
}

/// Why signing failed.
///
/// AI-DLC: unit plugin-manager · story US-plugin-manager-package-integrity
#[derive(Debug, thiserror::Error)]
pub enum SigningError {
    /// The secret key file is not a key written by [`write_key_pair`].
    #[error("the secret key file is not valid")]
    InvalidKeyFile,
    /// A file already exists where a key would be written.
    #[error("{0} already exists; choose another name")]
    Exists(PathBuf),
    /// File system failure.
    #[error(transparent)]
    Io(#[from] io::Error),
}

/// A fresh signing key from the operating system's random source.
fn generate() -> SigningKey {
    // WHY: the framework's key generator is the OS random source; 32 bytes of an AES-256 key are an Ed25519 seed.
    let encoded = Encrypter::generate_key(Cipher::Aes256Gcm);
    let mut seed = base64::decode(encoded.trim_start_matches("base64:")).unwrap_or_default();
    let mut bytes = [0u8; 32];
    for (target, source) in bytes.iter_mut().zip(seed.iter()) {
        *target = *source;
    }
    seed.fill(0);
    let key = SigningKey::from_bytes(&bytes);
    bytes.fill(0);
    key
}

/// Writes `contents` to a new file (never overwriting); the secret key file is readable by its owner only.
fn write_new(path: &Path, contents: &[u8], private: bool) -> Result<(), SigningError> {
    let mut options = OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    if private {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    #[cfg(not(unix))]
    let _ = private;
    let mut file = options.open(path).map_err(|error| match error.kind() {
        io::ErrorKind::AlreadyExists => SigningError::Exists(path.to_path_buf()),
        _ => SigningError::Io(error),
    })?;
    file.write_all(contents)?;
    file.sync_all()?;
    Ok(())
}

/// Generates a key pair and writes `<dir>/<name>.secret.json` and `<dir>/<name>.public.json`.
///
/// # Errors
///
/// [`SigningError::Exists`] when either file exists; I/O failures.
///
/// AI-DLC: unit plugin-manager · story US-plugin-manager-package-integrity
pub fn write_key_pair(dir: &Path, name: &str) -> Result<KeyFiles, SigningError> {
    fs::create_dir_all(dir)?;
    let key = generate();
    let public = key.verifying_key().to_bytes();
    let id = key_id(&public);
    let public_key = base64::encode(&public);
    let secret_path = dir.join(format!("{name}.secret.json"));
    let public_path = dir.join(format!("{name}.public.json"));
    if public_path.exists() {
        return Err(SigningError::Exists(public_path));
    }
    let secret_doc =
        json!({"keyId": id, "algorithm": SIGNATURE_ALGORITHM, "secretKey": base64::encode(&key.to_bytes())});
    write_new(&secret_path, secret_doc.to_string().as_bytes(), true)?;
    let public_doc = json!({"keyId": id, "algorithm": SIGNATURE_ALGORITHM, "publicKey": public_key});
    write_new(&public_path, public_doc.to_string().as_bytes(), false)?;
    Ok(KeyFiles {
        key_id: id,
        secret: secret_path,
        public: public_path,
        public_key,
    })
}

/// Reads the public key (base64) from a public key file written by [`write_key_pair`], or a bare base64 key.
///
/// # Errors
///
/// [`SigningError::InvalidKeyFile`] when no key can be read; I/O failures.
///
/// AI-DLC: unit plugin-manager · story US-plugin-manager-package-integrity
pub fn read_public_key_file(path: &Path) -> Result<String, SigningError> {
    let text = read_key_file(path)?;
    let parsed: Option<Value> = serde_json::from_str(&text).ok();
    let key = match parsed {
        Some(doc) => doc.get("publicKey").and_then(Value::as_str).map(str::to_string),
        None => Some(text.trim().to_string()),
    };
    key.filter(|k| !k.is_empty()).ok_or(SigningError::InvalidKeyFile)
}

/// Reads a small key file.
fn read_key_file(path: &Path) -> Result<String, SigningError> {
    if fs::metadata(path)?.len() > MAX_KEY_FILE_BYTES {
        return Err(SigningError::InvalidKeyFile);
    }
    Ok(fs::read_to_string(path)?)
}

/// Reads the signing key from a secret key file written by [`write_key_pair`].
///
/// # Errors
///
/// [`SigningError::InvalidKeyFile`] for anything else; I/O failures.
///
/// AI-DLC: unit plugin-manager · story US-plugin-manager-package-integrity
pub fn read_secret_key_file(path: &Path) -> Result<SigningKey, SigningError> {
    let mut text = read_key_file(path)?;
    let doc: Option<Value> = serde_json::from_str(&text).ok();
    text.clear();
    let mut bytes = doc
        .as_ref()
        .filter(|d| d.get("algorithm").and_then(Value::as_str) == Some(SIGNATURE_ALGORITHM))
        .and_then(|d| d.get("secretKey"))
        .and_then(Value::as_str)
        .and_then(base64::decode)
        .ok_or(SigningError::InvalidKeyFile)?;
    let seed: Result<[u8; 32], _> = bytes.as_slice().try_into();
    bytes.fill(0);
    let mut seed = seed.map_err(|_| SigningError::InvalidKeyFile)?;
    let key = SigningKey::from_bytes(&seed);
    seed.fill(0);
    Ok(key)
}

/// Writes `checksums.json` (every file but the integrity files) and `signature` into the package directory `dir`,
/// replacing earlier ones.
///
/// # Errors
///
/// I/O failures.
///
/// AI-DLC: unit plugin-manager · story US-plugin-manager-package-integrity
pub fn sign_directory(dir: &Path, key: &SigningKey) -> Result<Signed, SigningError> {
    let mut files = BTreeMap::new();
    for file in list_files(dir)?.into_iter().filter(|f| !is_integrity_file(f)) {
        let digest = sha256_file(&dir.join(&file))?;
        files.insert(file, digest);
    }
    let count = files.len();
    let bytes = Checksums::new(files).to_bytes();
    let signature = SignatureFile {
        key_id: key_id(&key.verifying_key().to_bytes()),
        signature: key.sign(&bytes).to_bytes().to_vec(),
    };
    fs::write(dir.join(CHECKSUMS_FILE), &bytes)?;
    fs::write(dir.join(SIGNATURE_FILE), signature.to_bytes())?;
    Ok(Signed {
        key_id: signature.key_id,
        checksum: sha256_hex(&bytes),
        files: count,
    })
}
