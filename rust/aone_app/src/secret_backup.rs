//! SEC-008: passphrase-protected secret backup container.
//!
//! Pure format/crypto layer: Argon2id key derivation, AES-256-GCM authenticated encryption,
//! versioned header bound as AAD. It never touches the vault or the Settings document, never
//! logs, and errors never carry passphrase, plaintext or ciphertext bytes. The Settings
//! service owns staging/commit (see `SettingsService::import_secret_backup`).

use aes_gcm::aead::{Aead, KeyInit, Payload};
use aes_gcm::Aes256Gcm;
use base64::engine::general_purpose::STANDARD as B64;
use base64::Engine;
use serde_json::{json, Value};
use zeroize::Zeroizing;

pub const FORMAT: &str = "kira-secret-backup";
pub const VERSION: u64 = 1;
pub const MIN_PASSPHRASE_BYTES: usize = 12;
pub const MAX_PASSPHRASE_BYTES: usize = 1024;
/// 1,024 independent Google keys plus other provider credentials.
pub const MAX_ENTRIES: usize = 1_280;
/// Accommodates the maximum Google keyset while keeping imports bounded.
pub const MAX_BACKUP_BYTES: usize = 4 * 1024 * 1024;
const MAX_FIELD_BYTES: usize = 256;
const SALT_LEN: usize = 16;
const NONCE_LEN: usize = 12;
const KEY_LEN: usize = 32;
const TAG_LEN: usize = 16;

/// Argon2id cost (KiB, passes, lanes). Import enforces both a floor (no downgrade) and a
/// ceiling (no memory/time exhaustion from a hostile file).
pub const DEFAULT_COST: KdfCost = KdfCost { memory_kib: 65_536, passes: 3, lanes: 1 };
const MIN_MEMORY_KIB: u32 = 19_456;
const MAX_MEMORY_KIB: u32 = 262_144;
const MIN_PASSES: u32 = 2;
const MAX_PASSES: u32 = 10;
const MAX_LANES: u32 = 4;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct KdfCost {
    pub memory_kib: u32,
    pub passes: u32,
    pub lanes: u32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BackupError {
    Passphrase,
    Format,
    /// Wrong passphrase or tampered/corrupt file (indistinguishable by design).
    Authentication,
    Entry,
    Random,
    Crypto,
}

impl std::fmt::Display for BackupError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(match self {
            Self::Passphrase => "backup passphrase is invalid",
            Self::Format => "backup file is invalid",
            Self::Authentication => "backup could not be decrypted",
            Self::Entry => "backup contains an invalid entry",
            Self::Random => "secure randomness is unavailable",
            Self::Crypto => "backup encryption failed",
        })
    }
}

impl std::error::Error for BackupError {}

/// One credential: Settings field name plus plaintext bytes (zeroized on drop, redacted Debug).
pub struct BackupEntry {
    pub field: String,
    pub secret: Zeroizing<Vec<u8>>,
}

impl std::fmt::Debug for BackupEntry {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.debug_struct("BackupEntry").field("field", &self.field).field("secret", &"[REDACTED]").finish()
    }
}

fn validate_passphrase(passphrase: &[u8]) -> Result<(), BackupError> {
    if passphrase.len() < MIN_PASSPHRASE_BYTES
        || passphrase.len() > MAX_PASSPHRASE_BYTES
        || std::str::from_utf8(passphrase).is_err()
    {
        return Err(BackupError::Passphrase);
    }
    Ok(())
}

fn validate_cost(cost: KdfCost) -> Result<(), BackupError> {
    if cost.memory_kib < MIN_MEMORY_KIB
        || cost.memory_kib > MAX_MEMORY_KIB
        || cost.passes < MIN_PASSES
        || cost.passes > MAX_PASSES
        || cost.lanes == 0
        || cost.lanes > MAX_LANES
    {
        return Err(BackupError::Format);
    }
    Ok(())
}

fn derive_key(
    passphrase: &[u8],
    salt: &[u8],
    cost: KdfCost,
) -> Result<Zeroizing<[u8; KEY_LEN]>, BackupError> {
    validate_cost(cost)?;
    let params = argon2::Params::new(cost.memory_kib, cost.passes, cost.lanes, Some(KEY_LEN))
        .map_err(|_| BackupError::Format)?;
    let kdf = argon2::Argon2::new(argon2::Algorithm::Argon2id, argon2::Version::V0x13, params);
    let mut key = Zeroizing::new([0u8; KEY_LEN]);
    kdf.hash_password_into(passphrase, salt, key.as_mut_slice())
        .map_err(|_| BackupError::Crypto)?;
    Ok(key)
}

/// Header fields authenticated as AAD so any edit (cost downgrade, salt swap) fails the tag.
fn aad(cost: KdfCost, salt: &[u8], nonce: &[u8]) -> Vec<u8> {
    format!(
        "{FORMAT}|v{VERSION}|argon2id|m={}|t={}|p={}|aes-256-gcm|{}|{}",
        cost.memory_kib,
        cost.passes,
        cost.lanes,
        B64.encode(salt),
        B64.encode(nonce)
    )
    .into_bytes()
}

fn encode_plaintext(entries: &[BackupEntry]) -> Result<Zeroizing<Vec<u8>>, BackupError> {
    if entries.is_empty() || entries.len() > MAX_ENTRIES {
        return Err(BackupError::Entry);
    }
    let mut out = Zeroizing::new(Vec::new());
    out.extend_from_slice(&(entries.len() as u32).to_be_bytes());
    for entry in entries {
        let field = entry.field.as_bytes();
        if field.is_empty() || field.len() > MAX_FIELD_BYTES || entry.secret.is_empty() {
            return Err(BackupError::Entry);
        }
        out.extend_from_slice(&(field.len() as u16).to_be_bytes());
        out.extend_from_slice(field);
        out.extend_from_slice(&(entry.secret.len() as u32).to_be_bytes());
        out.extend_from_slice(&entry.secret);
    }
    Ok(out)
}

fn take<'a>(input: &mut &'a [u8], count: usize) -> Result<&'a [u8], BackupError> {
    if input.len() < count {
        return Err(BackupError::Format);
    }
    let (head, tail) = input.split_at(count);
    *input = tail;
    Ok(head)
}

fn decode_plaintext(mut input: &[u8]) -> Result<Vec<BackupEntry>, BackupError> {
    let count = u32::from_be_bytes(take(&mut input, 4)?.try_into().map_err(|_| BackupError::Format)?) as usize;
    if count == 0 || count > MAX_ENTRIES {
        return Err(BackupError::Entry);
    }
    let mut entries: Vec<BackupEntry> = Vec::with_capacity(count);
    for _ in 0..count {
        let field_len = u16::from_be_bytes(take(&mut input, 2)?.try_into().map_err(|_| BackupError::Format)?) as usize;
        if field_len == 0 || field_len > MAX_FIELD_BYTES {
            return Err(BackupError::Entry);
        }
        let field = std::str::from_utf8(take(&mut input, field_len)?)
            .map_err(|_| BackupError::Entry)?
            .to_owned();
        let secret_len = u32::from_be_bytes(take(&mut input, 4)?.try_into().map_err(|_| BackupError::Format)?) as usize;
        if secret_len == 0 || secret_len > crate::credentials::MAX_CREDENTIAL_BYTES {
            return Err(BackupError::Entry);
        }
        let secret = Zeroizing::new(take(&mut input, secret_len)?.to_vec());
        if entries.iter().any(|existing| existing.field == field) {
            return Err(BackupError::Entry);
        }
        entries.push(BackupEntry { field, secret });
    }
    if !input.is_empty() {
        return Err(BackupError::Format);
    }
    Ok(entries)
}

fn random<const N: usize>() -> Result<[u8; N], BackupError> {
    let mut bytes = [0u8; N];
    getrandom::fill(&mut bytes).map_err(|_| BackupError::Random)?;
    Ok(bytes)
}

/// Encrypts entries into the versioned container (UTF-8 JSON bytes).
pub fn seal(entries: &[BackupEntry], passphrase: &[u8], cost: KdfCost) -> Result<Vec<u8>, BackupError> {
    validate_passphrase(passphrase)?;
    let plaintext = encode_plaintext(entries)?;
    let salt: [u8; SALT_LEN] = random()?;
    let nonce: [u8; NONCE_LEN] = random()?;
    let key = derive_key(passphrase, &salt, cost)?;
    let cipher = Aes256Gcm::new_from_slice(key.as_slice()).map_err(|_| BackupError::Crypto)?;
    let header = aad(cost, &salt, &nonce);
    let ciphertext = cipher
        .encrypt(
            nonce.as_slice().try_into().map_err(|_| BackupError::Crypto)?,
            Payload { msg: plaintext.as_slice(), aad: &header },
        )
        .map_err(|_| BackupError::Crypto)?;
    let container = serde_json::to_vec(&json!({
        "format": FORMAT,
        "version": VERSION,
        "kdf": {
            "algorithm": "argon2id",
            "memory_kib": cost.memory_kib,
            "passes": cost.passes,
            "lanes": cost.lanes,
            "salt": B64.encode(salt),
        },
        "cipher": { "algorithm": "aes-256-gcm", "nonce": B64.encode(nonce) },
        "ciphertext": B64.encode(ciphertext),
    }))
    .map_err(|_| BackupError::Format)?;
    if container.len() > MAX_BACKUP_BYTES {
        return Err(BackupError::Format);
    }
    Ok(container)
}

fn field<'a>(value: &'a Value, name: &str) -> Result<&'a Value, BackupError> {
    value.get(name).ok_or(BackupError::Format)
}

fn text<'a>(value: &'a Value, name: &str) -> Result<&'a str, BackupError> {
    field(value, name)?.as_str().ok_or(BackupError::Format)
}

fn number(value: &Value, name: &str) -> Result<u32, BackupError> {
    field(value, name)?
        .as_u64()
        .and_then(|n| u32::try_from(n).ok())
        .ok_or(BackupError::Format)
}

/// Authenticates and decrypts a container. Unknown versions/algorithms fail closed.
pub fn open(container: &[u8], passphrase: &[u8]) -> Result<Vec<BackupEntry>, BackupError> {
    if container.len() > MAX_BACKUP_BYTES {
        return Err(BackupError::Format);
    }
    validate_passphrase(passphrase)?;
    let root: Value = serde_json::from_slice(container).map_err(|_| BackupError::Format)?;
    if text(&root, "format")? != FORMAT || field(&root, "version")?.as_u64() != Some(VERSION) {
        return Err(BackupError::Format);
    }
    let kdf = field(&root, "kdf")?;
    let cipher_meta = field(&root, "cipher")?;
    if text(kdf, "algorithm")? != "argon2id" || text(cipher_meta, "algorithm")? != "aes-256-gcm" {
        return Err(BackupError::Format);
    }
    let cost = KdfCost {
        memory_kib: number(kdf, "memory_kib")?,
        passes: number(kdf, "passes")?,
        lanes: number(kdf, "lanes")?,
    };
    validate_cost(cost)?;
    let salt = B64.decode(text(kdf, "salt")?).map_err(|_| BackupError::Format)?;
    let nonce = B64.decode(text(cipher_meta, "nonce")?).map_err(|_| BackupError::Format)?;
    let ciphertext = B64.decode(text(&root, "ciphertext")?).map_err(|_| BackupError::Format)?;
    if salt.len() != SALT_LEN || nonce.len() != NONCE_LEN || ciphertext.len() < TAG_LEN {
        return Err(BackupError::Format);
    }
    let key = derive_key(passphrase, &salt, cost)?;
    let cipher = Aes256Gcm::new_from_slice(key.as_slice()).map_err(|_| BackupError::Crypto)?;
    let header = aad(cost, &salt, &nonce);
    let plaintext = Zeroizing::new(
        cipher
            .decrypt(
                nonce.as_slice().try_into().map_err(|_| BackupError::Format)?,
                Payload { msg: ciphertext.as_slice(), aad: &header },
            )
            .map_err(|_| BackupError::Authentication)?,
    );
    decode_plaintext(&plaintext)
}

#[cfg(test)]
mod tests {
    use super::*;

    const FAST: KdfCost = KdfCost { memory_kib: MIN_MEMORY_KIB, passes: MIN_PASSES, lanes: 1 };
    const PASS: &[u8] = b"correct horse battery staple";

    fn entries() -> Vec<BackupEntry> {
        vec![
            BackupEntry { field: "tavily_api_key".into(), secret: Zeroizing::new(b"tvly-CANARY-1".to_vec()) },
            BackupEntry {
                field: "providers.custom.api_key".into(),
                secret: Zeroizing::new("sk-ünï-CANARY-2".as_bytes().to_vec()),
            },
        ]
    }

    #[test]
    fn round_trips_and_container_has_no_plaintext() {
        let sealed = seal(&entries(), PASS, FAST).unwrap();
        let text = String::from_utf8(sealed.clone()).unwrap();
        assert!(!text.contains("CANARY") && !text.contains("tavily_api_key"));
        let opened = open(&sealed, PASS).unwrap();
        assert_eq!(opened.len(), 2);
        assert_eq!(opened[1].field, "providers.custom.api_key");
        assert_eq!(opened[1].secret.as_slice(), "sk-ünï-CANARY-2".as_bytes());
    }

    #[test]
    fn two_exports_differ_by_salt_and_nonce() {
        assert_ne!(seal(&entries(), PASS, FAST).unwrap(), seal(&entries(), PASS, FAST).unwrap());
    }

    #[test]
    fn wrong_passphrase_fails_authentication_without_echo() {
        let sealed = seal(&entries(), PASS, FAST).unwrap();
        let error = open(&sealed, b"another long passphrase").unwrap_err();
        assert_eq!(error, BackupError::Authentication);
        assert!(!format!("{error} {error:?}").contains("CANARY"));
    }

    #[test]
    fn short_or_non_utf8_passphrase_is_rejected() {
        assert_eq!(seal(&entries(), b"short", FAST).unwrap_err(), BackupError::Passphrase);
        assert_eq!(seal(&entries(), &[0xff; 16], FAST).unwrap_err(), BackupError::Passphrase);
        assert_eq!(open(b"{}", b"short").unwrap_err(), BackupError::Passphrase);
    }

    fn mutate(sealed: &[u8], edit: impl FnOnce(&mut Value)) -> Vec<u8> {
        let mut value: Value = serde_json::from_slice(sealed).unwrap();
        edit(&mut value);
        serde_json::to_vec(&value).unwrap()
    }

    #[test]
    fn tampering_with_ciphertext_header_or_cost_is_rejected() {
        let sealed = seal(&entries(), PASS, FAST).unwrap();
        let flipped = mutate(&sealed, |v| {
            let mut raw = B64.decode(v["ciphertext"].as_str().unwrap()).unwrap();
            raw[0] ^= 1;
            v["ciphertext"] = Value::String(B64.encode(raw));
        });
        assert_eq!(open(&flipped, PASS).unwrap_err(), BackupError::Authentication);
        let other_salt = mutate(&sealed, |v| v["kdf"]["salt"] = Value::String(B64.encode([7u8; SALT_LEN])));
        assert_eq!(open(&other_salt, PASS).unwrap_err(), BackupError::Authentication);
        let other_cost = mutate(&sealed, |v| v["kdf"]["passes"] = Value::from(3));
        assert_eq!(open(&other_cost, PASS).unwrap_err(), BackupError::Authentication);
    }

    #[test]
    fn downgraded_excessive_or_unknown_parameters_fail_closed() {
        let sealed = seal(&entries(), PASS, FAST).unwrap();
        for edit in [
            (|v: &mut Value| v["kdf"]["memory_kib"] = Value::from(8)) as fn(&mut Value),
            |v| v["kdf"]["memory_kib"] = Value::from(4_000_000_000u64),
            |v| v["kdf"]["passes"] = Value::from(1),
            |v| v["kdf"]["lanes"] = Value::from(0),
            |v| v["version"] = Value::from(2),
            |v| v["format"] = Value::from("other"),
            |v| v["cipher"]["algorithm"] = Value::from("aes-128-gcm"),
            |v| v["kdf"]["algorithm"] = Value::from("argon2i"),
        ] {
            assert_eq!(open(&mutate(&sealed, edit), PASS).unwrap_err(), BackupError::Format);
        }
        assert_eq!(open(b"not json", PASS).unwrap_err(), BackupError::Format);
        assert_eq!(open(&vec![b' '; MAX_BACKUP_BYTES + 1], PASS).unwrap_err(), BackupError::Format);
    }

    #[test]
    fn malformed_entry_sets_are_rejected() {
        assert_eq!(seal(&[], PASS, FAST).unwrap_err(), BackupError::Entry);
        let mut duplicate = entries();
        duplicate[1].field = duplicate[0].field.clone();
        let sealed = seal(&duplicate, PASS, FAST).unwrap();
        assert_eq!(open(&sealed, PASS).unwrap_err(), BackupError::Entry);
        let empty_secret = vec![BackupEntry { field: "tavily_api_key".into(), secret: Zeroizing::new(vec![]) }];
        assert_eq!(seal(&empty_secret, PASS, FAST).unwrap_err(), BackupError::Entry);
    }

    #[test]
    fn entry_limit_covers_all_google_slots_and_other_credentials() {
        let mut values = Vec::with_capacity(1_026);
        for index in 1..=1_024 {
            values.push(BackupEntry {
                field: format!("google_api_key.slot.{index:04}"),
                secret: Zeroizing::new(b"google-slot-canary".to_vec()),
            });
        }
        values.push(BackupEntry {
            field: "tavily_api_key".into(),
            secret: Zeroizing::new(b"tavily-canary".to_vec()),
        });
        values.push(BackupEntry {
            field: "providers.custom.api_key".into(),
            secret: Zeroizing::new(b"provider-canary".to_vec()),
        });

        let sealed = seal(&values, PASS, FAST).expect("full Google keyset plus other credentials");
        assert_eq!(open(&sealed, PASS).expect("open full keyset").len(), 1_026);
    }

    #[test]
    fn seal_rejects_a_container_that_exceeds_the_import_size_limit() {
        let values = (0..MAX_ENTRIES)
            .map(|index| BackupEntry {
                field: format!("credential_{index:04}"),
                secret: Zeroizing::new(vec![b'x'; crate::credentials::MAX_CREDENTIAL_BYTES]),
            })
            .collect::<Vec<_>>();
        assert_eq!(seal(&values, PASS, FAST).unwrap_err(), BackupError::Format);
    }

    #[test]
    fn entry_debug_is_redacted() {
        let debug = format!("{:?}", entries());
        assert!(!debug.contains("CANARY") && debug.contains("REDACTED"));
    }
}
