# Saleh

Saleh reads a local Quran edition from the terminal. The `saleh-reader` library exposes the same reader to Rust applications, and `saleh-quran` provides verse references without loading an edition.

## Read from a local edition

Use Rust 1.85 or later. Run the following from the checkout with the directory containing an edition's `manifest.json` and `verses.json`.

```sh
cargo run --locked -p saleh-cli -- --offline quran read 1 --edition /path/to/edition --ayah 2 --json
```

Leave out `--ayah` to read the entire surah. Leave out `--json` for plain text with source attribution. Reading uses files from the specified directory and works offline.

## Edition format

The [synthetic test edition](crates/saleh-reader/tests/fixtures/edition/) illustrates the format. Its placeholder text is for software tests only.

- `manifest.json` uses `schema_version` `1`. It records `provider`, `id`, `revision`, `kind` (`arabic_text`), `language` (`ar`), `numbering` (`kufan`), inclusive `first_surah` and `last_surah` chapter numbers, and the lowercase `verses_sha256` digest for the exact bytes of `verses.json`.
- `attribution` in the manifest contains `publisher`, `source_url`, `license_url`, and `notice`. Include the source's required credit and notice when preparing an edition.
- `verses.json` contains an array of objects with `surah`, `ayah`, and `text`. Supply the complete surahs in the declared range and preserve source order and text.

## Development

```sh
cargo fmt --all -- --check
cargo clippy --locked --workspace --all-targets
cargo test --locked --workspace
```

The Kufan verse-count table uses [Tanzil Quran Metadata v1.0](https://tanzil.net/docs/Quran_Metadata).
