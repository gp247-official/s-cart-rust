//! `checksums.json` and `signature` of a package: their formats, and the comparison of the signed file list with
//! the files really in the package. Hashing and signature checks run in the application layer.
// @aidlc-unit plugin-manager
// @aidlc-story US-plugin-manager-package-integrity
// @aidlc-adr ADR-plugin-manager-package-signature-checksum

use std::collections::BTreeMap;

use serde_json::{Map, Value};

use super::base64;
use super::errors::{PackageProblem, ProblemCode};
use super::package_paths::{is_integrity_file, plain_path};

/// The only checksum algorithm accepted.
pub const CHECKSUM_ALGORITHM: &str = "sha256";
/// The only signature algorithm accepted.
pub const SIGNATURE_ALGORITHM: &str = "ed25519";
/// Length of an Ed25519 signature.
pub const SIGNATURE_LEN: usize = 64;
/// Length of an Ed25519 public key.
pub const PUBLIC_KEY_LEN: usize = 32;
/// Hex characters of a key id (the first 8 bytes of the SHA-256 of the public key).
pub const KEY_ID_LEN: usize = 16;
/// Largest `checksums.json` / `signature`, in bytes.
pub const MAX_INTEGRITY_FILE_BYTES: usize = 512 * 1024;

/// Lower-case hex of `bytes`.
///
/// AI-DLC: unit plugin-manager · story US-plugin-manager-package-integrity
pub fn hex(bytes: &[u8]) -> String {
    const DIGITS: &[u8; 16] = b"0123456789abcdef";
    let mut out = String::with_capacity(bytes.len() * 2);
    for byte in bytes {
        out.push(char::from(DIGITS[usize::from(byte >> 4)]));
        out.push(char::from(DIGITS[usize::from(byte & 15)]));
    }
    out
}

/// The key id of a public key given the SHA-256 digest of its 32 bytes.
///
/// AI-DLC: unit plugin-manager · story US-plugin-manager-package-integrity
pub fn key_id_from_digest(digest: &[u8]) -> String {
    hex(digest).chars().take(KEY_ID_LEN).collect()
}

/// Whether `text` is a key id: 16 lower-case hex characters.
pub fn valid_key_id(text: &str) -> bool {
    text.len() == KEY_ID_LEN && text.bytes().all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}

/// Whether `text` is a lower-case SHA-256 hex digest.
fn valid_digest(text: &str) -> bool {
    text.len() == 64 && text.bytes().all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}

/// The signed list: package-relative path → SHA-256 hex.
///
/// AI-DLC: unit plugin-manager · story US-plugin-manager-package-integrity
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Checksums {
    files: BTreeMap<String, String>,
}

impl Checksums {
    /// A list from `path → digest` pairs (digests must be lower-case hex).
    pub fn new(files: BTreeMap<String, String>) -> Self {
        Self { files }
    }

    /// Listed files.
    pub fn files(&self) -> &BTreeMap<String, String> {
        &self.files
    }

    /// Canonical bytes: compact JSON, keys sorted by byte, no BOM (what `ext-sign` writes and signs).
    pub fn to_bytes(&self) -> Vec<u8> {
        let files: Map<String, Value> = self
            .files
            .iter()
            .map(|(path, digest)| (path.clone(), Value::String(digest.clone())))
            .collect();
        let mut root = Map::new();
        root.insert("algorithm".into(), Value::String(CHECKSUM_ALGORITHM.into()));
        root.insert("files".into(), Value::Object(files));
        Value::Object(root).to_string().into_bytes()
    }

    /// Reads `checksums.json` (already covered by a valid signature).
    ///
    /// # Errors
    ///
    /// `checksum_mismatch` naming `checksums.json` when the format is not the spec's.
    pub fn parse(bytes: &[u8]) -> Result<Self, PackageProblem> {
        let bad = || PackageProblem::new(ProblemCode::ChecksumMismatch, "checksums.json");
        if bytes.len() > MAX_INTEGRITY_FILE_BYTES || bytes.starts_with(&[0xEF, 0xBB, 0xBF]) {
            return Err(bad());
        }
        let value: Value = serde_json::from_slice(bytes).map_err(|_| bad())?;
        let root = value.as_object().filter(|r| r.len() == 2).ok_or_else(bad)?;
        if root.get("algorithm").and_then(Value::as_str) != Some(CHECKSUM_ALGORITHM) {
            return Err(bad());
        }
        let listed = root.get("files").and_then(Value::as_object).ok_or_else(bad)?;
        let mut files = BTreeMap::new();
        for (path, digest) in listed {
            let digest = digest.as_str().filter(|d| valid_digest(d)).ok_or_else(bad)?;
            if plain_path(path).is_none() || is_integrity_file(path) {
                return Err(bad());
            }
            files.insert(path.clone(), digest.to_string());
        }
        Ok(Self { files })
    }

    /// Problems between this list and the `actual` digests of the package files (integrity files excluded):
    /// `missing_file`, `unlisted_file`, `checksum_mismatch`, in path order.
    pub fn compare(&self, actual: &BTreeMap<String, String>) -> Vec<PackageProblem> {
        let mut problems = Vec::new();
        for (path, digest) in &self.files {
            match actual.get(path) {
                None => problems.push(PackageProblem::new(ProblemCode::MissingFile, path.clone())),
                Some(found) if found != digest => {
                    problems.push(PackageProblem::new(ProblemCode::ChecksumMismatch, path.clone()));
                }
                Some(_) => {}
            }
        }
        for path in actual.keys().filter(|path| !self.files.contains_key(*path)) {
            problems.push(PackageProblem::new(ProblemCode::UnlistedFile, path.clone()));
        }
        problems
    }
}

/// The `signature` file: which key signed, and the signature bytes.
///
/// AI-DLC: unit plugin-manager · story US-plugin-manager-package-integrity
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SignatureFile {
    /// Key id of the signing key.
    pub key_id: String,
    /// The 64 signature bytes.
    pub signature: Vec<u8>,
}

impl SignatureFile {
    /// Reads the `signature` file.
    ///
    /// # Errors
    ///
    /// `signature_invalid` for any other format (wrong algorithm, bad base64, wrong length, extra keys).
    pub fn parse(bytes: &[u8]) -> Result<Self, PackageProblem> {
        let bad = || PackageProblem::new(ProblemCode::SignatureInvalid, "signature");
        if bytes.len() > MAX_INTEGRITY_FILE_BYTES {
            return Err(bad());
        }
        let value: Value = serde_json::from_slice(bytes).map_err(|_| bad())?;
        let root = value.as_object().filter(|r| r.len() == 3).ok_or_else(bad)?;
        if root.get("algorithm").and_then(Value::as_str) != Some(SIGNATURE_ALGORITHM) {
            return Err(bad());
        }
        let key_id = root
            .get("keyId")
            .and_then(Value::as_str)
            .filter(|id| valid_key_id(id))
            .ok_or_else(bad)?;
        let signature = root
            .get("signature")
            .and_then(Value::as_str)
            .and_then(base64::decode)
            .filter(|s| s.len() == SIGNATURE_LEN)
            .ok_or_else(bad)?;
        Ok(Self {
            key_id: key_id.to_string(),
            signature,
        })
    }

    /// The file content `ext-sign` writes.
    pub fn to_bytes(&self) -> Vec<u8> {
        serde_json::json!({
            "keyId": self.key_id,
            "algorithm": SIGNATURE_ALGORITHM,
            "signature": base64::encode(&self.signature),
        })
        .to_string()
        .into_bytes()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const D1: &str = "0000000000000000000000000000000000000000000000000000000000000001";
    const D2: &str = "0000000000000000000000000000000000000000000000000000000000000002";

    fn list(pairs: &[(&str, &str)]) -> BTreeMap<String, String> {
        pairs.iter().map(|(p, d)| (p.to_string(), d.to_string())).collect()
    }

    #[test]
    fn checksums_round_trip_in_canonical_byte_order() {
        let sums = Checksums::new(list(&[("views/b.html", D2), ("gp247.json", D1)]));
        let bytes = sums.to_bytes();
        let text = String::from_utf8(bytes.clone()).unwrap();
        assert!(text.find("gp247.json").unwrap() < text.find("views/b.html").unwrap());
        assert_eq!(Checksums::parse(&bytes).unwrap(), sums);
    }

    #[test]
    fn malformed_checksum_lists_are_refused() {
        for bad in [
            r#"{"algorithm":"md5","files":{}}"#,
            r#"{"algorithm":"sha256"}"#,
            r#"{"algorithm":"sha256","files":{},"x":1}"#,
            r#"{"algorithm":"sha256","files":{"../x":"0000000000000000000000000000000000000000000000000000000000000001"}}"#,
            r#"{"algorithm":"sha256","files":{"signature":"0000000000000000000000000000000000000000000000000000000000000001"}}"#,
            r#"{"algorithm":"sha256","files":{"a":"ABCD"}}"#,
            "\u{feff}{}",
            "[",
        ] {
            assert_eq!(
                Checksums::parse(bad.as_bytes()).unwrap_err().code,
                ProblemCode::ChecksumMismatch,
                "{bad}"
            );
        }
    }

    #[test]
    fn comparison_reports_missing_unlisted_and_changed_files() {
        let sums = Checksums::new(list(&[("a", D1), ("b", D1), ("c", D1)]));
        let actual = list(&[("a", D1), ("b", D2), ("d", D1)]);
        let found: Vec<(ProblemCode, String)> = sums.compare(&actual).into_iter().map(|p| (p.code, p.detail)).collect();
        assert_eq!(
            found,
            [
                (ProblemCode::ChecksumMismatch, "b".to_string()),
                (ProblemCode::MissingFile, "c".to_string()),
                (ProblemCode::UnlistedFile, "d".to_string()),
            ]
        );
        assert!(sums.compare(&list(&[("a", D1), ("b", D1), ("c", D1)])).is_empty());
    }

    #[test]
    fn signature_files_round_trip_and_refuse_other_formats() {
        let file = SignatureFile {
            key_id: "0123456789abcdef".into(),
            signature: vec![7; SIGNATURE_LEN],
        };
        assert_eq!(SignatureFile::parse(&file.to_bytes()).unwrap(), file);
        let sig = base64::encode(&[7; SIGNATURE_LEN]);
        for bad in [
            format!(r#"{{"keyId":"0123456789abcdef","algorithm":"rsa","signature":"{sig}"}}"#),
            format!(r#"{{"keyId":"0123456789ABCDEF","algorithm":"ed25519","signature":"{sig}"}}"#),
            r#"{"keyId":"0123456789abcdef","algorithm":"ed25519","signature":"Zm9v"}"#.to_string(),
            r#"{"keyId":"0123456789abcdef","algorithm":"ed25519","signature":"%%%"}"#.to_string(),
            format!(r#"{{"keyId":"0123456789abcdef","algorithm":"ed25519","signature":"{sig}","x":1}}"#),
            "nope".to_string(),
        ] {
            assert_eq!(
                SignatureFile::parse(bad.as_bytes()).unwrap_err().code,
                ProblemCode::SignatureInvalid,
                "{bad}"
            );
        }
    }

    #[test]
    fn hex_and_key_ids() {
        assert_eq!(hex(&[0, 15, 255]), "000fff");
        assert_eq!(key_id_from_digest(&[0xab; 32]), "abababababababab");
        assert!(valid_key_id("abababababababab") && !valid_key_id("abab"));
    }
}
