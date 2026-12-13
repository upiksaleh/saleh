//! Signature, digest, rollback and expiry checks.
//!
//! Only the root file is signed (`catalog.json.minisig` beside it). The root
//! records the SHA-256 and size of each shard, so one signature covers the
//! whole catalog and any mirror can serve it.

use std::fmt;

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use crate::error::{Error, Result};
use crate::model::Section;
use crate::parse::{Document, Shard, parse_root, parse_shard};

/// How far a catalog can be trusted.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Trust {
    /// Signed by a key built into Saleh. A signature is required.
    Builtin,
    /// Signed by the key pinned when the catalog was added.
    Signed,
    /// Not signed. Usable, but labelled; direct media still needs SHA-256.
    Unverified,
}

impl Trust {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Builtin => "builtin",
            Self::Signed => "signed",
            Self::Unverified => "unverified",
        }
    }

    pub fn parse(value: &str) -> Option<Self> {
        match value {
            "builtin" => Some(Self::Builtin),
            "signed" => Some(Self::Signed),
            "unverified" => Some(Self::Unverified),
            _ => None,
        }
    }
}

impl fmt::Display for Trust {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

/// A minisign public key.
#[derive(Clone)]
pub struct PublicKey {
    key: minisign_verify::PublicKey,
    base64: String,
    key_id: [u8; 8],
}

impl fmt::Debug for PublicKey {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("PublicKey")
            .field("key_id", &self.key_id())
            .finish()
    }
}

impl PublicKey {
    /// Read a key from its base64 line or from the text of a `.pub` file.
    pub fn decode(text: &str) -> Result<Self> {
        let line = text
            .lines()
            .map(str::trim)
            .find(|l| !l.is_empty() && !l.starts_with("untrusted comment:"))
            .ok_or_else(|| Error::Signature("the public key is empty".into()))?;
        let bytes = base64_decode(line)
            .filter(|b| b.len() == 42 && b[..2] == *b"Ed")
            .ok_or_else(|| Error::Signature("the public key is not a minisign key".into()))?;
        let key = minisign_verify::PublicKey::from_base64(line)
            .map_err(|e| Error::Signature(format!("the public key cannot be read: {e}")))?;
        let mut key_id = [0; 8];
        key_id.copy_from_slice(&bytes[2..10]);
        Ok(Self {
            key,
            base64: line.to_string(),
            key_id,
        })
    }

    /// The key as one base64 line, as stored when pinned.
    pub fn base64(&self) -> &str {
        &self.base64
    }

    /// The key ID as minisign prints it, e.g. `5B9F1E0C2A3D4E6F`.
    pub fn key_id(&self) -> String {
        format_key_id(self.key_id)
    }
}

impl PartialEq for PublicKey {
    fn eq(&self, other: &Self) -> bool {
        self.base64 == other.base64
    }
}

impl Eq for PublicKey {}

/// The key ID a signature file names, so the right key can be looked up.
pub fn signature_key_id(signature: &str) -> Result<String> {
    let line = signature
        .lines()
        .map(str::trim)
        .find(|l| !l.is_empty() && !l.starts_with("untrusted comment:"))
        .ok_or_else(|| Error::Signature("the signature file is empty".into()))?;
    let bytes = base64_decode(line)
        .filter(|b| b.len() == 74)
        .ok_or_else(|| Error::Signature("the signature file is not a minisign signature".into()))?;
    let mut key_id = [0; 8];
    key_id.copy_from_slice(&bytes[2..10]);
    Ok(format_key_id(key_id))
}

/// What is already known about a catalog before a new root is accepted.
#[derive(Clone, Debug, Default)]
pub struct Expect<'a> {
    /// The catalog ID recorded when it was added.
    pub id: Option<&'a str>,
    /// The key to check the signature with: the built-in key or the pinned key.
    pub key: Option<&'a PublicKey>,
    /// `key` is built into Saleh, so the result is [`Trust::Builtin`].
    pub builtin: bool,
    /// The highest `sequence` accepted so far.
    pub sequence: Option<u64>,
    /// The current time in Unix seconds.
    pub now: i64,
    /// Accept a root whose `expires` has passed. Used for the last valid
    /// copy in the cache, never for a newly downloaded root.
    pub allow_expired: bool,
}

/// A root that passed every check.
#[derive(Clone, Debug)]
pub struct Verified {
    pub document: Document,
    pub trust: Trust,
    /// The key ID that signed the root, if it was signed.
    pub key_id: Option<String>,
    /// The root's `expires` has passed (only with `allow_expired`).
    pub expired: bool,
}

/// Check a root file and its optional `.minisig` text against what is known.
pub fn verify_root(bytes: &[u8], signature: Option<&str>, expect: &Expect<'_>) -> Result<Verified> {
    let document = parse_root(bytes)?;
    let root = &document.root;
    if let Some(id) = expect.id {
        if id != root.id {
            return Err(Error::OtherCatalog {
                expected: id.to_string(),
                found: root.id.clone(),
            });
        }
    }
    let (trust, key_id) = match (signature, expect.key) {
        (Some(signature), Some(key)) => {
            let found = signature_key_id(signature)?;
            if found != key.key_id() {
                return Err(Error::KeyChanged {
                    id: root.id.clone(),
                    pinned: key.key_id(),
                    found,
                });
            }
            let parsed = minisign_verify::Signature::decode(signature)
                .map_err(|e| Error::Signature(format!("the signature cannot be read: {e}")))?;
            key.key
                .verify(bytes, &parsed, false)
                .map_err(|e| Error::Signature(format!("{} does not match: {e}", root.id)))?;
            let trust = if expect.builtin {
                Trust::Builtin
            } else {
                Trust::Signed
            };
            (trust, Some(found))
        }
        (Some(signature), None) => {
            return Err(Error::UnknownKey {
                id: root.id.clone(),
                key_id: signature_key_id(signature)?,
            });
        }
        (None, Some(_)) => {
            return Err(Error::Unsigned {
                id: root.id.clone(),
            });
        }
        (None, None) => (Trust::Unverified, None),
    };
    if let Some(seen) = expect.sequence {
        if root.sequence < seen {
            return Err(Error::Rollback {
                id: root.id.clone(),
                seen,
                found: root.sequence,
            });
        }
    }
    let expired = root
        .expires
        .as_ref()
        .is_some_and(|e| e.unix_seconds() <= expect.now);
    if expired && !expect.allow_expired {
        return Err(Error::Expired {
            id: root.id.clone(),
            expires: root
                .expires
                .as_ref()
                .map(|e| e.as_str().to_string())
                .unwrap_or_default(),
        });
    }
    Ok(Verified {
        document,
        trust,
        key_id,
        expired,
    })
}

/// Check a shard's size and SHA-256 against its section in the root, then parse it.
pub fn verify_shard(bytes: &[u8], document: &Document, section: &Section) -> Result<Shard> {
    if bytes.len() as u64 != section.bytes || sha256_hex(bytes) != section.sha256 {
        return Err(Error::Digest {
            what: format!("section {} ({})", section.id, section.href),
        });
    }
    parse_shard(bytes, &document.root, section)
}

/// Lower-case hex SHA-256 of `bytes`.
pub fn sha256_hex(bytes: &[u8]) -> String {
    use std::fmt::Write;
    Sha256::digest(bytes)
        .iter()
        .fold(String::with_capacity(64), |mut out, b| {
            let _ = write!(out, "{b:02x}");
            out
        })
}

fn format_key_id(id: [u8; 8]) -> String {
    format!("{:016X}", u64::from_le_bytes(id))
}

fn base64_decode(text: &str) -> Option<Vec<u8>> {
    let mut out = Vec::with_capacity(text.len() / 4 * 3);
    let mut buffer = 0u32;
    let mut bits = 0;
    let mut padding = 0;
    for c in text.bytes() {
        let value = match c {
            b'A'..=b'Z' => c - b'A',
            b'a'..=b'z' => c - b'a' + 26,
            b'0'..=b'9' => c - b'0' + 52,
            b'+' => 62,
            b'/' => 63,
            b'=' => {
                padding += 1;
                continue;
            }
            _ => return None,
        };
        if padding > 0 {
            return None;
        }
        buffer = (buffer << 6) | u32::from(value);
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            out.push((buffer >> bits) as u8);
            buffer &= (1 << bits) - 1;
        }
    }
    (padding <= 2 && (text.len() % 4 == 0)).then_some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn decodes_base64() {
        assert_eq!(base64_decode("aGVsbG8=").unwrap(), b"hello");
        assert_eq!(base64_decode("aGk=").unwrap(), b"hi");
        assert!(base64_decode("aGk").is_none());
        assert!(base64_decode("a$k=").is_none());
    }

    #[test]
    fn hashes_bytes() {
        assert_eq!(
            sha256_hex(b"abc"),
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
    }
}
