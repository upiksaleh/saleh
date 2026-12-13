use std::io::Cursor;
use std::path::Path;

use saleh_catalog::verify::{signature_key_id, verify_root, verify_shard};
use saleh_catalog::{Catalog, Error, Expect, PublicKey, Trust};

/// 2026-12-13T03:00:00Z, before the fixture's `expires`.
const NOW: i64 = 1_797_130_800;
/// 2027-01-10T00:00:00Z, the fixture's `expires`.
const EXPIRES: i64 = 1_799_539_200;

fn fixture(path: &str) -> Vec<u8> {
    std::fs::read(
        Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("tests/fixtures")
            .join(path),
    )
    .unwrap()
}

struct Signer {
    public: PublicKey,
    pair: minisign::KeyPair,
}

impl Signer {
    fn new() -> Self {
        let pair = minisign::KeyPair::generate_unencrypted_keypair().unwrap();
        let public = PublicKey::decode(&pair.pk.to_base64()).unwrap();
        Self { public, pair }
    }

    fn sign(&self, bytes: &[u8]) -> String {
        minisign::sign(
            Some(&self.pair.pk),
            &self.pair.sk,
            Cursor::new(bytes),
            Some("file:catalog.json"),
            None,
        )
        .unwrap()
        .into_string()
    }
}

fn pinned(key: &PublicKey) -> Expect<'_> {
    Expect {
        id: Some("saleh-sample"),
        key: Some(key),
        now: NOW,
        ..Expect::default()
    }
}

#[test]
fn accepts_a_root_signed_by_the_pinned_key() {
    let signer = Signer::new();
    let root = fixture("sharded/catalog.json");
    let verified = verify_root(&root, Some(&signer.sign(&root)), &pinned(&signer.public)).unwrap();
    assert_eq!(verified.trust, Trust::Signed);
    assert_eq!(
        verified.key_id.as_deref(),
        Some(signer.public.key_id().as_str())
    );
    assert!(!verified.expired);
}

#[test]
fn labels_a_root_signed_by_the_built_in_key() {
    let signer = Signer::new();
    let root = fixture("sharded/catalog.json");
    let expect = Expect {
        builtin: true,
        ..pinned(&signer.public)
    };
    let verified = verify_root(&root, Some(&signer.sign(&root)), &expect).unwrap();
    assert_eq!(verified.trust, Trust::Builtin);
}

#[test]
fn rejects_a_signature_over_other_bytes() {
    let signer = Signer::new();
    let root = fixture("sharded/catalog.json");
    let signature = signer.sign(&root);
    let mut changed = String::from_utf8(root).unwrap();
    changed = changed.replace("\"sequence\": 412", "\"sequence\": 413");
    let error = verify_root(
        changed.as_bytes(),
        Some(&signature),
        &pinned(&signer.public),
    );
    assert!(matches!(error, Err(Error::Signature(_))), "{error:?}");
}

#[test]
fn rejects_a_signature_from_another_key() {
    let pinned_signer = Signer::new();
    let other = Signer::new();
    let root = fixture("sharded/catalog.json");
    let error = verify_root(
        &root,
        Some(&other.sign(&root)),
        &pinned(&pinned_signer.public),
    );
    match error {
        Err(Error::KeyChanged { pinned, found, .. }) => {
            assert_eq!(pinned, pinned_signer.public.key_id());
            assert_eq!(found, other.public.key_id());
        }
        other => panic!("{other:?}"),
    }
}

#[test]
fn requires_a_signature_once_a_key_is_pinned() {
    let signer = Signer::new();
    let root = fixture("sharded/catalog.json");
    let error = verify_root(&root, None, &pinned(&signer.public));
    assert!(matches!(error, Err(Error::Unsigned { .. })), "{error:?}");
}

#[test]
fn names_the_key_of_a_signature_with_no_known_key() {
    let signer = Signer::new();
    let root = fixture("sharded/catalog.json");
    let signature = signer.sign(&root);
    let expect = Expect {
        now: NOW,
        ..Expect::default()
    };
    match verify_root(&root, Some(&signature), &expect) {
        Err(Error::UnknownKey { key_id, .. }) => assert_eq!(key_id, signer.public.key_id()),
        other => panic!("{other:?}"),
    }
    assert_eq!(
        signature_key_id(&signature).unwrap(),
        signer.public.key_id()
    );
}

#[test]
fn accepts_an_unsigned_root_as_unverified() {
    let expect = Expect {
        now: NOW,
        ..Expect::default()
    };
    let verified = verify_root(&fixture("sharded/catalog.json"), None, &expect).unwrap();
    assert_eq!(verified.trust, Trust::Unverified);
    assert_eq!(verified.key_id, None);
}

#[test]
fn checks_shard_digests_and_sizes() {
    let expect = Expect {
        now: NOW,
        ..Expect::default()
    };
    let verified = verify_root(&fixture("sharded/catalog.json"), None, &expect).unwrap();
    let document = verified.document;
    let section = document.root.sections[0].clone();
    let shard_bytes = fixture("sharded/mp3quran/id.json");

    let shard = verify_shard(&shard_bytes, &document, &section).unwrap();
    let catalog = Catalog::assemble(document.clone(), vec![shard]).unwrap();
    assert!(!catalog.entries.is_empty());

    let mut changed = shard_bytes.clone();
    let last = changed.len() - 2;
    changed[last] = b' ';
    let error = verify_shard(&changed, &document, &section);
    assert!(matches!(error, Err(Error::Digest { .. })), "{error:?}");

    let mut longer = shard_bytes;
    longer.push(b'\n');
    let error = verify_shard(&longer, &document, &section);
    assert!(matches!(error, Err(Error::Digest { .. })), "{error:?}");
}

#[test]
fn refuses_an_older_sequence() {
    let root = fixture("sharded/catalog.json");
    let mut expect = Expect {
        sequence: Some(413),
        now: NOW,
        ..Expect::default()
    };
    match verify_root(&root, None, &expect) {
        Err(Error::Rollback { seen, found, .. }) => assert_eq!((seen, found), (413, 412)),
        other => panic!("{other:?}"),
    }
    expect.sequence = Some(412);
    assert!(verify_root(&root, None, &expect).is_ok());
}

#[test]
fn refuses_a_newly_fetched_root_past_its_expiry() {
    let root = fixture("sharded/catalog.json");
    let mut expect = Expect {
        now: EXPIRES + 1,
        ..Expect::default()
    };
    let error = verify_root(&root, None, &expect);
    match error {
        Err(Error::Expired { expires, .. }) => assert_eq!(expires, "2027-01-10T00:00:00Z"),
        other => panic!("{other:?}"),
    }

    expect.allow_expired = true;
    let cached = verify_root(&root, None, &expect).unwrap();
    assert!(cached.expired);
}

#[test]
fn refuses_a_root_with_another_catalog_id() {
    let expect = Expect {
        id: Some("someone-else"),
        now: NOW,
        ..Expect::default()
    };
    let error = verify_root(&fixture("sharded/catalog.json"), None, &expect);
    assert!(
        matches!(error, Err(Error::OtherCatalog { .. })),
        "{error:?}"
    );
}

#[test]
fn reads_public_keys_from_a_line_or_a_pub_file() {
    let signer = Signer::new();
    let file = signer.pair.pk.to_box().unwrap().into_string();
    let from_file = PublicKey::decode(&file).unwrap();
    assert_eq!(from_file, signer.public);
    assert_eq!(from_file.key_id().len(), 16);
    assert!(PublicKey::decode("not a key").is_err());
    assert!(PublicKey::decode("").is_err());
}

#[test]
fn loads_a_local_catalog_with_its_shards() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/sharded/catalog.json");
    let expect = Expect {
        now: NOW,
        ..Expect::default()
    };
    let loaded = saleh_catalog::load_file(&root, &expect).unwrap();
    assert_eq!(loaded.trust, Trust::Unverified);
    assert_eq!(loaded.files.shards.len(), 1);
    assert!(loaded.catalog.entry_sections.iter().any(Option::is_some));
}
