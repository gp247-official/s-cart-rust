//! Keys a site trusts for signed packages: the GP247 marketplace keys compiled into the binary, plus the keys an
//! administrator added (`gp247_admin_extension_key`). Keys are revoked, never deleted.
// @aidlc-unit plugin-manager
// @aidlc-story US-plugin-manager-package-integrity
// @aidlc-adr ADR-plugin-manager-package-signature-checksum
// @aidlc-adr ADR-plugin-manager-marketplace-publisher-identity

use laravel::db::{self, col, values};
use laravel::time::Timestamp;
use serde::Serialize;
use sha2::{Digest, Sha256};

use crate::plugin_manager::domain::base64;
use crate::plugin_manager::domain::checksums::{PUBLIC_KEY_LEN, key_id_from_digest};
use crate::plugin_manager::domain::errors::{PackageProblem, ProblemCode};
use crate::plugin_manager::domain::publisher::MarketplaceKeyIds;

/// Table of administrator-added keys.
pub const KEY_TABLE: &str = "gp247_admin_extension_key";
/// Public keys the marketplace signs with, compiled into the binary: `(base64 public key, label)`. Always two, the
/// one in use (id `4bf135799362e340`) and the one in reserve (`b0c72befab6528c3`). A build of one's own that empties
/// the list has online install turned off.
///
/// To take a key out, move its id to [`RETIRED_MARKETPLACE_KEY_IDS`]: without that, extensions it signed would never
/// be updated again (`signer_changed`).
pub const MARKETPLACE_KEYS: &[(&str, &str)] = &[
    ("9ubitrifJTA10g102+pJCB4s61QVwSL8Q1lRv59O5sI=", "marketplace-main"),
    ("HioJjpbNdCEna2qbfqH7TzwATvwY/TbJww03b9fz06w=", "marketplace-backup"),
];
/// Ids of the keys the marketplace no longer signs with. They verify nothing and cannot be trusted again; they only
/// say that what they signed came from the marketplace.
pub const RETIRED_MARKETPLACE_KEY_IDS: &[&str] = &[];
/// Longest key label.
pub const MAX_LABEL_LEN: usize = 100;

/// Where a trusted key comes from.
///
/// AI-DLC: unit plugin-manager · story US-plugin-manager-package-integrity
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum KeySource {
    /// Compiled into the binary.
    Marketplace,
    /// Added by an administrator.
    Admin,
}

/// One trusted (or revoked) key.
///
/// AI-DLC: unit plugin-manager · story US-plugin-manager-package-integrity
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct TrustedKey {
    /// Key id (16 hex characters).
    pub id: String,
    /// Public key bytes.
    #[serde(skip)]
    pub public_key: [u8; PUBLIC_KEY_LEN],
    /// Public key as base64 (what was added).
    pub public_key_text: String,
    /// Label shown to administrators.
    pub label: String,
    /// Whether the key was revoked.
    pub revoked: bool,
    /// Origin.
    pub source: KeySource,
}

/// Every key the verifier knows.
///
/// AI-DLC: unit plugin-manager · story US-plugin-manager-package-integrity
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct TrustedKeySet {
    keys: Vec<TrustedKey>,
    marketplace: MarketplaceKeyIds,
}

impl TrustedKeySet {
    /// A set of `keys`; `retired` names the marketplace keys no longer in use.
    pub fn new(keys: Vec<TrustedKey>, retired: Vec<String>) -> Self {
        let current = keys
            .iter()
            .filter(|key| key.source == KeySource::Marketplace)
            .map(|key| key.id.clone())
            .collect();
        Self {
            keys,
            marketplace: MarketplaceKeyIds::new(current, retired),
        }
    }

    /// Ids of the marketplace's keys, in use and retired.
    pub fn marketplace(&self) -> &MarketplaceKeyIds {
        &self.marketplace
    }

    /// Whether `id` is a marketplace key packages may be signed with now.
    pub fn is_marketplace_key(&self, id: &str) -> bool {
        self.find(id)
            .is_some_and(|key| key.source == KeySource::Marketplace && !key.revoked)
    }

    /// Whether any marketplace key can still check a package.
    pub fn marketplace_ready(&self) -> bool {
        self.keys.iter().any(|key| self.is_marketplace_key(&key.id))
    }

    /// The key with `id`, revoked or not.
    pub fn find(&self, id: &str) -> Option<&TrustedKey> {
        self.keys.iter().find(|key| key.id == id)
    }

    /// All keys.
    pub fn keys(&self) -> &[TrustedKey] {
        &self.keys
    }
}

/// Key id of a public key: the first 16 hex characters of its SHA-256.
///
/// AI-DLC: unit plugin-manager · story US-plugin-manager-package-integrity
pub fn key_id(public_key: &[u8; PUBLIC_KEY_LEN]) -> String {
    key_id_from_digest(&Sha256::digest(public_key))
}

/// Parses a base64 Ed25519 public key.
///
/// # Errors
///
/// `signature_invalid` when the text is not a 32-byte base64 key or not a valid curve point.
///
/// AI-DLC: unit plugin-manager · story US-plugin-manager-package-integrity
pub fn parse_public_key(text: &str) -> Result<[u8; PUBLIC_KEY_LEN], PackageProblem> {
    let bad = || PackageProblem::new(ProblemCode::SignatureInvalid, "public key");
    let bytes: [u8; PUBLIC_KEY_LEN] = base64::decode(text.trim())
        .and_then(|b| b.try_into().ok())
        .ok_or_else(bad)?;
    ed25519_dalek::VerifyingKey::from_bytes(&bytes).map_err(|_| bad())?;
    Ok(bytes)
}

/// Marketplace keys a test application takes for its own; never compiled into release binaries.
#[cfg(feature = "testing")]
#[derive(Debug, Clone, laravel::config::Section)]
pub struct TestMarketplaceKeys {
    /// Public keys (base64), comma separated, trusted besides the compiled-in ones; `none` stands for a binary
    /// without any marketplace key.
    #[env("GP247_TEST_MARKETPLACE_KEYS", default = "")]
    pub keys: String,
    /// Ids of retired keys, comma separated.
    #[env("GP247_TEST_RETIRED_MARKETPLACE_KEYS", default = "")]
    pub retired: String,
}

/// Public keys and labels of the marketplace, then the ids of its retired keys.
fn marketplace_sources() -> (Vec<(String, String)>, Vec<String>) {
    let keys = MARKETPLACE_KEYS
        .iter()
        .map(|(text, label)| ((*text).to_string(), (*label).to_string()));
    let retired = RETIRED_MARKETPLACE_KEY_IDS.iter().map(|id| (*id).to_string());
    #[cfg(feature = "testing")]
    {
        let config = laravel::config();
        let test = config.section::<TestMarketplaceKeys>();
        if test.keys == "none" {
            return (Vec::new(), retired.collect());
        }
        let listed = |text: &str| -> Vec<String> {
            text.split(',')
                .filter(|item| !item.is_empty())
                .map(str::to_string)
                .collect()
        };
        let test_keys = listed(&test.keys)
            .into_iter()
            .map(|key| (key, "test marketplace".to_string()));
        (
            keys.chain(test_keys).collect(),
            retired.chain(listed(&test.retired)).collect(),
        )
    }
    #[cfg(not(feature = "testing"))]
    (keys.collect(), retired.collect())
}

/// The marketplace keys as trusted keys; an unreadable or retired one is left out.
fn marketplace_keys(sources: &[(String, String)], retired: &[String]) -> Vec<TrustedKey> {
    sources
        .iter()
        .filter_map(|(text, label)| {
            let public_key = parse_public_key(text).ok()?;
            Some(TrustedKey {
                id: key_id(&public_key),
                public_key,
                public_key_text: text.clone(),
                label: label.clone(),
                revoked: false,
                source: KeySource::Marketplace,
            })
        })
        .filter(|key| !retired.contains(&key.id))
        .collect()
}

/// Loads the marketplace keys and every administrator key (revoked ones included).
///
/// # Errors
///
/// Database failures.
///
/// AI-DLC: unit plugin-manager · story US-plugin-manager-package-integrity
pub async fn load_trusted_keys() -> laravel::Result<TrustedKeySet> {
    let rows = db::table(KEY_TABLE)
        .select(["id", "public_key", "label", "revoked_at"])
        .order_by(col("created_at").asc())
        .get::<(String, String, String, Option<Timestamp>)>()
        .await?;
    let (sources, retired) = marketplace_sources();
    let mut keys = marketplace_keys(&sources, &retired);
    for (id, text, label, revoked_at) in rows {
        if let Some(known) = keys.iter_mut().find(|k| k.id == id) {
            // WHY: a revoked row for a marketplace key is how an administrator blocks that key on this site.
            known.revoked |= revoked_at.is_some();
            continue;
        }
        if retired.contains(&id) {
            continue;
        }
        let Ok(public_key) = parse_public_key(&text) else {
            tracing::warn!(key = %id, "stored extension key is unreadable; ignored");
            continue;
        };
        keys.push(TrustedKey {
            id,
            public_key,
            public_key_text: text,
            label,
            revoked: revoked_at.is_some(),
            source: KeySource::Admin,
        });
    }
    Ok(TrustedKeySet::new(keys, retired))
}

/// Adds `public_key` (base64) with `label`; returns its key id. Adding a key already present is refused, so a
/// revoked key cannot be brought back silently.
///
/// # Errors
///
/// `Ok(Err(problem))` for an invalid key or label (`signature_invalid`, `invalid_manifest`), a key already known
/// (`already_installed`) or one the marketplace retired (`signature_untrusted`); `Err` for database failures.
///
/// AI-DLC: unit plugin-manager · story US-plugin-manager-package-integrity
pub async fn add_key(
    public_key: &str,
    label: &str,
    admin: Option<&str>,
) -> laravel::Result<Result<String, PackageProblem>> {
    let bytes = match parse_public_key(public_key) {
        Ok(bytes) => bytes,
        Err(problem) => return Ok(Err(problem)),
    };
    let label = label.trim();
    if label.is_empty() || label.chars().count() > MAX_LABEL_LEN || label.chars().any(char::is_control) {
        return Ok(Err(PackageProblem::new(ProblemCode::InvalidManifest, "label")));
    }
    let id = key_id(&bytes);
    let known = load_trusted_keys().await?;
    if known.marketplace().is_retired(&id) {
        return Ok(Err(PackageProblem::new(ProblemCode::SignatureUntrusted, id)));
    }
    if known.find(&id).is_some() {
        return Ok(Err(PackageProblem::new(ProblemCode::AlreadyInstalled, id)));
    }
    db::table(KEY_TABLE)
        .insert(values! {
            id: id.as_str(),
            public_key: base64::encode(&bytes),
            label: label,
            added_by: admin,
            created_at: laravel::now(),
        })
        .await?;
    Ok(Ok(id))
}

/// Revokes key `id`: an administrator's, or a marketplace key, which is then blocked on this site.
///
/// # Errors
///
/// `Ok(Err(not_found))` when no unrevoked key has that id; `Err` for database failures.
///
/// AI-DLC: unit plugin-manager · story US-plugin-manager-package-integrity
pub async fn revoke_key(id: &str, admin: Option<&str>) -> laravel::Result<Result<(), PackageProblem>> {
    let changed = db::table(KEY_TABLE)
        .filter(col("id").eq(id))
        .filter(col("revoked_at").is_null())
        .update(values! {
            revoked_at: laravel::now(),
            revoked_by: admin,
        })
        .await?;
    if changed > 0 {
        return Ok(Ok(()));
    }
    let known = load_trusted_keys().await?;
    let Some(key) = known.find(id).filter(|_| known.is_marketplace_key(id)) else {
        return Ok(Err(PackageProblem::new(ProblemCode::NotFound, id)));
    };
    db::table(KEY_TABLE)
        .insert(values! {
            id: id,
            public_key: key.public_key_text.as_str(),
            label: key.label.as_str(),
            added_by: admin,
            created_at: laravel::now(),
            revoked_at: laravel::now(),
            revoked_by: admin,
        })
        .await?;
    Ok(Ok(()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn public_keys_parse_and_get_their_id() {
        let signing = ed25519_dalek::SigningKey::from_bytes(&[7; 32]);
        let public = signing.verifying_key().to_bytes();
        let text = base64::encode(&public);
        assert_eq!(parse_public_key(&text).unwrap(), public);
        assert_eq!(key_id(&public).len(), 16);
        assert_eq!(
            parse_public_key("Zm9v").unwrap_err().code,
            ProblemCode::SignatureInvalid
        );
        let set = TrustedKeySet::new(
            vec![TrustedKey {
                id: key_id(&public),
                public_key: public,
                public_key_text: text,
                label: "dev".into(),
                revoked: false,
                source: KeySource::Admin,
            }],
            vec![],
        );
        assert!(set.find(&key_id(&public)).is_some() && set.find("0000000000000000").is_none());
        assert_eq!(set.keys().len(), 1);
        assert!(!set.marketplace_ready() && !set.is_marketplace_key(&key_id(&public)));
    }

    #[test]
    fn a_retired_or_unreadable_marketplace_key_is_not_trusted() {
        let text = |seed: u8| {
            base64::encode(
                &ed25519_dalek::SigningKey::from_bytes(&[seed; 32])
                    .verifying_key()
                    .to_bytes(),
            )
        };
        let sources = [
            (text(1), "main".to_string()),
            (text(2), "old".into()),
            ("junk".into(), "junk".into()),
        ];
        let old = key_id(&parse_public_key(&text(2)).unwrap());
        let keys = marketplace_keys(&sources, std::slice::from_ref(&old));
        assert_eq!(keys.len(), 1);
        let set = TrustedKeySet::new(keys, vec![old.clone()]);
        assert!(set.marketplace_ready() && set.find(&old).is_none());
        assert!(set.marketplace().is_retired(&old));
    }

    /// Guards the lists compiled into the binary: a slip here would lock sites out of updates.
    #[test]
    fn the_compiled_in_marketplace_keys_are_sound() {
        let mut ids: Vec<String> = MARKETPLACE_KEYS
            .iter()
            .map(|(text, _)| key_id(&parse_public_key(text).expect("a readable public key")))
            .collect();
        assert_eq!(
            ids,
            ["4bf135799362e340", "b0c72befab6528c3"],
            "the key in use, then the one in reserve"
        );
        for retired in RETIRED_MARKETPLACE_KEY_IDS {
            assert!(retired.len() == 16 && !ids.iter().any(|id| id == retired), "{retired}");
        }
        ids.sort();
        let count = ids.len();
        ids.dedup();
        assert_eq!(ids.len(), count, "a key is listed twice");
    }
}
