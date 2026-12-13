//! The published JSON Schema accepts the fixtures that the parser accepts and
//! rejects the structurally broken ones.

use std::path::Path;

use serde_json::Value;

fn load(path: &str) -> Value {
    let full = Path::new(env!("CARGO_MANIFEST_DIR")).join(path);
    serde_json::from_slice(&std::fs::read(full).unwrap()).unwrap()
}

fn validator() -> jsonschema::Validator {
    jsonschema::validator_for(&load("schema/saleh.catalog-1.schema.json")).unwrap()
}

#[test]
fn schema_accepts_valid_fixtures() {
    let validator = validator();
    for path in [
        "tests/fixtures/inline/catalog.json",
        "tests/fixtures/sharded/catalog.json",
        "tests/fixtures/sharded/mp3quran/id.json",
    ] {
        let errors: Vec<_> = validator
            .iter_errors(&load(path))
            .map(|e| e.to_string())
            .collect();
        assert!(errors.is_empty(), "{path}: {errors:?}");
    }
}

#[test]
fn schema_rejects_broken_fixtures() {
    let validator = validator();
    let broken = load("tests/fixtures/broken/newer-schema.json");
    assert!(!validator.is_valid(&broken));
    let mut no_sha = load("tests/fixtures/broken/foreign-host.json");
    no_sha["items"][0]["media"]
        .as_object_mut()
        .unwrap()
        .remove("sha256");
    assert!(!validator.is_valid(&no_sha));
    let mut http = load("tests/fixtures/inline/catalog.json");
    http["items"][2]["media"]["url"] = Value::from("http://github.com/a.mp3");
    assert!(!validator.is_valid(&http));
}
