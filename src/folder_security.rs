//! Password hashing and migration for protected folders.
//!
//! Older Aerie versions stored folder passwords as reversible Base64 text in
//! `folder_entries.password`. This module replaces that with a salted,
//! iterated PBKDF2-HMAC-SHA256 verifier and provides a one-way migration for
//! legacy values. Plaintext passwords are never returned to API clients or
//! persisted after migration.

use anyhow::{Result, bail};
use base64::Engine as _;
use sha2::{Digest, Sha256};
use uuid::Uuid;

pub const HASH_PREFIX: &str = "pbkdf2-sha256$";
pub const DEFAULT_ITERATIONS: u32 = 210_000;
const MIN_ITERATIONS: u32 = 10_000;
const MAX_ITERATIONS: u32 = 2_000_000;
const SALT_BYTES: usize = 16;
const HASH_BYTES: usize = 32;
const HMAC_BLOCK: usize = 64;

fn hmac_sha256(key: &[u8], data: &[u8]) -> [u8; 32] {
    let mut normalized_key = [0u8; HMAC_BLOCK];
    if key.len() > HMAC_BLOCK {
        let digest = Sha256::digest(key);
        normalized_key[..digest.len()].copy_from_slice(&digest);
    } else {
        normalized_key[..key.len()].copy_from_slice(key);
    }
    let mut inner_pad = [0x36u8; HMAC_BLOCK];
    let mut outer_pad = [0x5cu8; HMAC_BLOCK];
    for index in 0..HMAC_BLOCK {
        inner_pad[index] ^= normalized_key[index];
        outer_pad[index] ^= normalized_key[index];
    }
    let mut inner = Sha256::new();
    inner.update(inner_pad);
    inner.update(data);
    let inner_digest = inner.finalize();
    let mut outer = Sha256::new();
    outer.update(outer_pad);
    outer.update(inner_digest);
    outer.finalize().into()
}

fn pbkdf2_sha256(password: &[u8], salt: &[u8], iterations: u32, output_len: usize) -> Vec<u8> {
    let mut output = Vec::with_capacity(output_len);
    let mut block_index: u32 = 1;
    while output.len() < output_len {
        let mut block_input = Vec::with_capacity(salt.len() + 4);
        block_input.extend_from_slice(salt);
        block_input.extend_from_slice(&block_index.to_be_bytes());
        let mut u = hmac_sha256(password, &block_input);
        let mut t = u;
        for _ in 1..iterations {
            u = hmac_sha256(password, &u);
            for (left, right) in t.iter_mut().zip(u.iter()) {
                *left ^= *right;
            }
        }
        output.extend_from_slice(&t);
        block_index = block_index.saturating_add(1);
    }
    output.truncate(output_len);
    output
}

fn constant_time_eq(left: &[u8], right: &[u8]) -> bool {
    if left.len() != right.len() {
        return false;
    }
    left.iter()
        .zip(right.iter())
        .fold(0u8, |acc, (a, b)| acc | (a ^ b))
        == 0
}

fn random_salt() -> [u8; SALT_BYTES] {
    let mut salt = [0u8; SALT_BYTES];
    salt[..16].copy_from_slice(Uuid::new_v4().as_bytes());
    salt
}

/// Resolve the folder whose password protects `folder`.
///
/// A folder's own password takes precedence; otherwise the nearest locked
/// ancestor (longest path prefix) is returned. This keeps desktop and API
/// unlock flows aligned for nested folders.
pub fn resolve_lock_root(entries: &[crate::model::FolderEntry], folder: &str) -> Option<String> {
    if entries
        .iter()
        .find(|entry| entry.name == folder)
        .is_some_and(|entry| entry.password.is_some())
    {
        return Some(folder.to_string());
    }
    entries
        .iter()
        .filter(|candidate| {
            candidate.password.is_some() && folder.starts_with(&format!("{}/", candidate.name))
        })
        .max_by_key(|candidate| candidate.name.len())
        .map(|candidate| candidate.name.clone())
}

/// Hash a plaintext folder password with a fresh random salt.
pub fn hash_password(password: &str) -> Result<String> {
    if password.is_empty() {
        bail!("password must not be empty");
    }
    if password.len() > 1024 {
        bail!("password is too long");
    }
    let salt = random_salt();
    let digest = pbkdf2_sha256(password.as_bytes(), &salt, DEFAULT_ITERATIONS, HASH_BYTES);
    Ok(format!(
        "{HASH_PREFIX}{DEFAULT_ITERATIONS}${}${}",
        hex::encode(salt),
        hex::encode(digest)
    ))
}

/// Returns true if the stored value is already a PBKDF2 verifier produced by
/// this module (or a syntactically compatible value).
pub fn is_password_hash(stored: &str) -> bool {
    stored.starts_with(HASH_PREFIX)
}

/// Decode a legacy Aerie folder password. Legacy Aerie/Eagle metadata stores
/// Base64(plaintext UTF-8); early Aerie API builds could also store raw text.
pub fn legacy_password_bytes(stored: &str) -> Vec<u8> {
    base64::engine::general_purpose::STANDARD
        .decode(stored)
        .ok()
        .filter(|bytes| std::str::from_utf8(bytes).is_ok())
        .unwrap_or_else(|| stored.as_bytes().to_vec())
}

/// Verify a candidate password against either a hashed verifier or a legacy
/// Base64/plain value. The verification is constant-time for matching lengths.
pub fn verify_password(stored: &str, candidate: &str) -> bool {
    if !is_password_hash(stored) {
        return constant_time_eq(&legacy_password_bytes(stored), candidate.as_bytes());
    }
    let mut parts = stored.split('$');
    if parts.next() != Some("pbkdf2-sha256") {
        return false;
    }
    let Some(iterations) = parts.next().and_then(|value| value.parse::<u32>().ok()) else {
        return false;
    };
    if !(MIN_ITERATIONS..=MAX_ITERATIONS).contains(&iterations) {
        return false;
    }
    let Some(salt) = parts.next().and_then(|value| hex::decode(value).ok()) else {
        return false;
    };
    let Some(expected) = parts.next().and_then(|value| hex::decode(value).ok()) else {
        return false;
    };
    if parts.next().is_some() || salt.len() < 8 || expected.len() != HASH_BYTES {
        return false;
    }
    let actual = pbkdf2_sha256(candidate.as_bytes(), &salt, iterations, expected.len());
    constant_time_eq(&actual, &expected)
}

/// Convert a legacy value to a PBKDF2 verifier. Returns `Ok(None)` when the
/// stored value is already hashed or empty.
pub fn migrate_legacy_password(stored: &str) -> Result<Option<String>> {
    if stored.is_empty() || is_password_hash(stored) {
        return Ok(None);
    }
    let bytes = legacy_password_bytes(stored);
    let plaintext = String::from_utf8(bytes)
        .map_err(|_| anyhow::anyhow!("legacy folder password is not valid UTF-8"))?;
    Ok(Some(hash_password(&plaintext)?))
}

/// Normalize a password field before persistence: hashes plaintext or legacy
/// Base64 values and leaves already-hashed values untouched.
pub fn normalize_password_field(stored: &str) -> Result<String> {
    if is_password_hash(stored) {
        return Ok(stored.to_string());
    }
    if stored.is_empty() {
        return Ok(String::new());
    }
    Ok(hash_password(&String::from_utf8_lossy(
        &legacy_password_bytes(stored),
    ))?)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hashes_with_unique_salts_and_verifies() {
        let first = hash_password("synthetic-secret").unwrap();
        let second = hash_password("synthetic-secret").unwrap();
        assert!(is_password_hash(&first));
        assert!(is_password_hash(&second));
        assert_ne!(first, second);
        assert!(!first.contains("synthetic-secret"));
        assert!(
            !first.contains(&base64::engine::general_purpose::STANDARD.encode("synthetic-secret"))
        );
        assert!(verify_password(&first, "synthetic-secret"));
        assert!(!verify_password(&first, "wrong"));
    }

    #[test]
    fn verifies_legacy_base64_and_raw_values() {
        let legacy = base64::engine::general_purpose::STANDARD.encode("legacy-secret");
        assert!(verify_password(&legacy, "legacy-secret"));
        assert!(!verify_password(&legacy, "other"));
        assert!(verify_password("raw-secret", "raw-secret"));
    }

    #[test]
    fn migrates_legacy_values_to_one_way_hashes() {
        let legacy = base64::engine::general_purpose::STANDARD.encode("legacy-secret");
        let migrated = migrate_legacy_password(&legacy).unwrap().unwrap();
        assert!(is_password_hash(&migrated));
        assert!(verify_password(&migrated, "legacy-secret"));
        assert!(!migrated.contains("legacy-secret"));
        assert!(migrate_legacy_password(&migrated).unwrap().is_none());
        assert!(migrate_legacy_password("").unwrap().is_none());
    }

    #[test]
    fn rejects_malformed_or_weak_hashes() {
        assert!(!verify_password("pbkdf2-sha256$100$00$00", "x"));
        assert!(!verify_password("pbkdf2-sha256$notanumber$00$00", "x"));
        assert!(!verify_password("pbkdf2-sha256$210000$abcd$00", "x"));
        assert!(hash_password("").is_err());
    }

    #[test]
    fn resolves_nearest_locked_ancestor_for_nested_folders() {
        let entry = |name: &str, password: Option<&str>| crate::model::FolderEntry {
            id: format!("id-{name}"),
            name: name.into(),
            parent: name.rsplit_once('/').map(|(parent, _)| parent.to_string()),
            tags: Vec::new(),
            password: password.map(str::to_string),
            password_tips: None,
            cover_id: None,
            order_by: None,
            sort_increase: None,
        };
        let entries = vec![
            entry("Parent", Some("hash-parent")),
            entry("Parent/Inner", None),
            entry("Parent/Inner/Deep", Some("hash-deep")),
            entry("Sibling", None),
        ];
        assert_eq!(
            resolve_lock_root(&entries, "Parent/Inner"),
            Some("Parent".into())
        );
        assert_eq!(
            resolve_lock_root(&entries, "Parent/Inner/Deep"),
            Some("Parent/Inner/Deep".into())
        );
        assert_eq!(resolve_lock_root(&entries, "Sibling"), None);
        assert_eq!(resolve_lock_root(&entries, "Parent"), Some("Parent".into()));
    }

    #[test]
    fn normalize_hashes_plain_and_preserves_hashes() {
        let hashed = hash_password("secret").unwrap();
        assert_eq!(normalize_password_field(&hashed).unwrap(), hashed);
        let legacy = base64::engine::general_purpose::STANDARD.encode("secret");
        let normalized = normalize_password_field(&legacy).unwrap();
        assert!(is_password_hash(&normalized));
        assert!(verify_password(&normalized, "secret"));
        assert_eq!(normalize_password_field("").unwrap(), "");
    }
}
