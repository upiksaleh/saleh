# Saleh

Saleh reads a local Quran edition from the terminal. The `saleh-reader` library exposes the same reader to Rust applications, and `saleh-quran` provides verse references without loading an edition.

## Read from a local edition

Use Rust 1.85 or later. Run the following from the checkout with the directory containing an edition's `manifest.json` and `verses.json`.

```sh
cargo run --locked -p saleh-cli -- --offline quran read 1 --edition /path/to/edition --ayah 2 --json
```

Leave out `--ayah` to read the entire surah. Leave out `--json` for plain text with source attribution. Reading uses files from the specified directory and works offline.

Add `--translation DIR` to read a translation alongside the Arabic text. Try the synthetic examples from the checkout:

```sh
fixtures=crates/saleh-reader/tests/fixtures
cargo run --locked -p saleh-cli -- --offline quran read 1 --ayah 2 \
  --edition "$fixtures/edition" --translation "$fixtures/translation-a" --json
```

Select `translation-b` to read the same verse from another Indonesian edition. With a translation selected, the JSON document includes its provider, edition ID, revision, language, translator and attribution under `translation`. Each verse keeps its Arabic `text` and includes a `translation` string.

## Bookmark a verse

Give the bookmark a name and choose the verse and local editions to save:

```sh
fixtures=crates/saleh-reader/tests/fixtures
saleh --offline bookmark add morning 1 --ayah 2 \
  --edition "$fixtures/edition" --translation "$fixtures/translation-a"
saleh bookmark list
saleh --offline bookmark open morning --json
```

Omit `--translation` for an Arabic-only bookmark. Opening a bookmark produces the same verse and attribution as `quran read`. Each name identifies one bookmark. The list shows the original citations even when an edition is unavailable.

Saleh stores bookmarks in `bookmarks.sqlite3` in the user's local application data directory. Set `SALEH_DATA_DIR` to an absolute directory to use a separate profile. The bookmark records the verse address, absolute edition directories, provider IDs, edition IDs and revisions. If a package moves or is replaced, restore the saved revision at its original location to read it again.

## Edition format

The [synthetic test edition](crates/saleh-reader/tests/fixtures/edition/) illustrates the format. Its placeholder text is for software tests only.

- `manifest.json` uses `schema_version` `1`. It records `provider`, `id`, `revision`, `kind` (`arabic_text`), `language` (`ar`), `numbering` (`kufan`), inclusive `first_surah` and `last_surah` chapter numbers, and the lowercase `verses_sha256` digest for the exact bytes of `verses.json`.
- `attribution` in the manifest contains `publisher`, `source_url`, `license_url`, and `notice`. Include the source's required credit and notice when preparing an edition.
- `verses.json` contains an array of objects with `surah`, `ayah`, and `text`. Supply the complete surahs in the declared range and preserve source order and text.
- Translation packages use the same schema and integrity checks. Set `kind` to `translation`, set `language` to the translation language, and give the translator's credit in the top-level `translator` field. The translation must cover the requested surah and use matching verse numbering. In Rust, open the two directories with `Reader::open` and `Reader::open_translation`, then pass the Arabic verse's `reference()` to the translation reader's `verse` method.

## Development

Building the CLI requires a C toolchain for the bundled SQLite library.

```sh
cargo fmt --all -- --check
cargo clippy --locked --workspace --all-targets
cargo test --locked --workspace
```

The Kufan verse-count table uses [Tanzil Quran Metadata v1.0](https://tanzil.net/docs/Quran_Metadata).
