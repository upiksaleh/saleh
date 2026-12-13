//! Sign a catalog root with a minisign secret key (feature `sign`).

use std::io::Cursor;

use crate::error::{Error, Result};

/// A new key pair: the public key file text and the secret key file text,
/// in the same format as the `minisign` tool.
///
/// The secret key is encrypted with `password`. An empty password leaves it
/// unencrypted, so keep it in a secret store such as a CI secret, never in
/// the catalog repository.
pub fn generate_keypair(password: &str) -> Result<(String, String)> {
    let pair = minisign::KeyPair::generate_encrypted_keypair(Some(password.to_string()))
        .map_err(|e| Error::Signature(format!("cannot create a key pair: {e}")))?;
    let public = pair
        .pk
        .to_box()
        .map_err(|e| Error::Signature(e.to_string()))?
        .into_string();
    let secret = pair
        .sk
        .to_box(None)
        .map_err(|e| Error::Signature(e.to_string()))?
        .into_string();
    Ok((public, secret))
}

/// Sign `root` with the secret key file text, returning the `.minisig` text.
/// Use an empty `password` for a key created without one.
pub fn sign_root(root: &[u8], secret_key: &str, password: &str) -> Result<String> {
    let secret_box = minisign::SecretKeyBox::from_string(secret_key)
        .map_err(|e| Error::Signature(format!("the secret key cannot be read: {e}")))?;
    let secret = secret_box
        .into_secret_key(Some(password.to_string()))
        .map_err(|e| Error::Signature(format!("the secret key cannot be opened: {e}")))?;
    let signature = minisign::sign(
        None,
        &secret,
        Cursor::new(root),
        Some("file:catalog.json"),
        Some("saleh catalog signature"),
    )
    .map_err(|e| Error::Signature(format!("cannot sign the catalog: {e}")))?;
    Ok(signature.into_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::verify::{Expect, PublicKey, Trust, verify_root};

    #[test]
    fn signs_a_root_that_verifies_with_its_public_key() {
        for password in ["", "correct horse"] {
            check_round_trip(password);
        }
        let (_, secret) = generate_keypair("right").unwrap();
        assert!(sign_root(b"{}", &secret, "wrong").is_err());
    }

    fn check_round_trip(password: &str) {
        let (public, secret) = generate_keypair(password).unwrap();
        let root = br#"{"schema":"saleh.catalog/1","id":"demo","title":{"en":"Demo"},
          "publisher":{"name":"Demo"},"sequence":1,"media_hosts":[],"items":[{"kind":"link","id":"home",
          "title":{"en":"Home"},"url":"https://example.org/"}]}"#;
        let signature = sign_root(root, &secret, password).unwrap();
        let key = PublicKey::decode(&public).unwrap();
        let expect = Expect {
            key: Some(&key),
            ..Expect::default()
        };
        let verified = verify_root(root, Some(&signature), &expect).unwrap();
        assert_eq!(verified.trust, Trust::Signed);
    }
}
