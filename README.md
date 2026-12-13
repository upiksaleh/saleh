# Saleh

Saleh installs and reads local Quran editions from the terminal. The `saleh-reader` library exposes the reader to Rust applications, and `saleh-quran` provides verse references without loading an edition.

## Install

Install Rust 1.85 or later, then build the `saleh` command from the main branch:

```sh
cargo install --locked --git https://github.com/upiksaleh/saleh saleh-cli
```

Audio playback needs mpv on PATH. Run `saleh doctor` to check it.

## Read interactively

Run `saleh` in an interactive terminal of at least 28 × 12 cells. Use `saleh --lang id` for the Indonesian interface. Install local packages with `saleh quran install DIR` and press `r` in the library to refresh the list.

Click a surah to select it, then choose **Read** or **Listen**. Double-click a list row to open it directly. The wheel scrolls the panel under the pointer and keeps the selection. **Tab** and **Shift+Tab** move focus, and **Enter** activates the focused control. Use **Menu** for navigation on a narrow terminal and `saleh --no-mouse` for native terminal text selection.

| Screen | Keys |
|---|---|
| Library | **↑/↓** select a surah, **/** finds a surah by Latin name or number, **Enter** opens it, **e** opens editions, **b** opens bookmarks. |
| Reader | **↑/↓** change ayah, **g** jumps to an ayah in the current surah, **PgUp/PgDn** scroll, **t** selects a translation, **a** shows sources, **m** saves a named bookmark, **y** copies the Arabic text. |
| Editions | **↑/↓** select a package, **Enter** activates it, **i** shows details. Select **Arabic only** to clear the active translation. |
| Bookmarks | **↑/↓** select a bookmark, **Enter** opens its original ayah and editions. |

Use **?** for the current screen's shortcuts, **Esc** to return, and **q** to quit. To copy in source character order, use **y** in a terminal that accepts OSC 52 clipboard requests. If your terminal handles bidirectional layout and Arabic shaping, run `saleh --terminal-bidi` to use its renderer.

Choose **Listen** or press **l** from the library or reader to open local recordings. Choose **Search MP3Quran** or press **/** to search for a reciter, then choose a set and surah. Use **Download** (**d**) or **Stream** (**Enter** from the list). A completed download is selected in the local list. **Play** starts a local recording and returns to the open reader or library.

During playback, **Space** pauses or resumes and **p** opens the controls. Click the playback status to open the same panel in a narrow terminal. For seekable recordings with a known duration, drag the time bar to preview a position and release to apply it. **Esc** cancels a drag. With the time bar focused, **←/→** seek five seconds. **Time** accepts minutes:seconds and **Credit** (**i** from the reader or library) shows the recording source. Playback controls keep the open ayah and its scroll position.

Open the same local recording after restarting with `saleh --offline` to resume its saved position. If the recording has changed, choose **From start** or press **0** on the selected recording to play the new revision from the beginning.

### Keyboard shortcuts

Press **Ctrl+P** in the library to find a surah. **F1** and **:** open the shortcut reference. **Ctrl+Shift+P** opens the same reference on terminals that support the kitty keyboard protocol. While typing in a field, **:** inserts a colon and **F1** still opens the reference.

To change shortcuts, create `keys.toml` in the profile directory reported by `saleh doctor`. Quote each command ID and give it one shortcut or an array of shortcuts. A setting replaces the command's default keys. An empty array clears the command's keys, while **F1** and **:** stay available for `app.command-palette`.

```toml
"app.quick-open" = ["Ctrl+P", "F2"]
"library.refresh" = "Ctrl+R"
"reader.mark" = "B"
```

Use characters or named keys such as `Space`, `Esc`, `Enter`, `Tab`, `PgUp`, `PgDn`, and `F1`, with modifiers such as `Ctrl+`, `Alt+`, and `Shift+`. If two commands use the same shortcut in an active context, Saleh reports both command IDs and starts with the defaults.

### Settings

Press **Ctrl+,** or search for Settings in the command palette to change the theme, ASCII icons, the ayah navigator, the interface language, editions, and the default text view. Saleh saves these choices in `settings.toml` in the profile directory and uses them the next time it opens. The `--lang` and `--theme` flags override the saved choice for one session.

### Themes

Saleh Malam (`saleh-night`) is the default. Choose a theme with **Ctrl+T** or on the settings page, or run `saleh --theme mushaf` to try Mushaf for one session, or choose `saleh-day`, `high-contrast`, `terminal`, or `monochrome`. Saleh adapts to the terminal's color support. Set `NO_COLOR=1` to use monochrome with any theme.

Pass a TOML file to `saleh --theme ./my-theme.toml`. Missing colors come from the theme named in `extends`, which can be a built-in or another TOML file in the same directory. Without `extends`, the file inherits Saleh Malam. `ansi256` is optional and defaults to the closest xterm palette color. Saleh accepts Quranify color names such as `"bg.app"` and `"text.secondary"`. If a file is invalid, Saleh reports the location and uses its default theme.

```toml
[meta]
name = "My theme"
extends = "mushaf"
kind = "light"

[colors]
accent = { rgb = "#2f6b4f", ansi256 = 29 }
```

## Install an edition for offline reading

From the checkout, prepare complete Tanzil Uthmani and Indonesian Ministry of Religious Affairs editions with Python 3 and an internet connection. Review the publisher terms and update instructions in the [edition guide](docs/editions.md).

```sh
cargo build --locked -p saleh-cli
python3 tools/prepare_edition.py tanzil "$HOME/saleh-editions/uthmani-1.1"
python3 tools/prepare_edition.py quranenc "$HOME/saleh-editions/indonesian-1.0.1"
target/debug/saleh --offline quran install "$HOME/saleh-editions/uthmani-1.1"
target/debug/saleh --offline quran install "$HOME/saleh-editions/indonesian-1.0.1"
target/debug/saleh --offline quran read 1 --ayah 2
```

Use `quran install` with a directory containing `manifest.json` and `verses.json`. The command validates the package, copies it into your profile, and makes it active for its kind of text.

```sh
saleh --offline quran install /path/to/arabic-edition
saleh --offline quran read 1 --ayah 2 --json
saleh --offline quran install /path/to/translation
saleh quran editions
saleh quran use INSTALLATION_ID
```

`quran editions` shows the installation ID, selection, edition, revision, surah coverage, and location. `quran use` takes the installation ID from that list. Saleh keeps each installed package in the profile, so you can move its source directory after installation. An update keeps the old package available to bookmarks and for reselection.

The profile has one active Arabic edition and an optional active translation. `quran read` and `bookmark add` use those selections when `--edition` is omitted. Use `--translation DIR` to override the translation for one command, or `--no-translation` to use Arabic alone. If an installed package is missing or damaged, run `quran install` again with the original package to restore it.

Set `SALEH_DATA_DIR` to an absolute directory to use a separate profile. Saleh keeps the installed packages, selections, and bookmarks in that directory, or in the platform's local application data directory by default.

## Play a local recording

On Unix, install mpv on PATH and run `saleh doctor` to see its version and the effective profile directory. To try playback with a 12-second synthetic tone from this checkout, run:

```sh
cargo build --locked -p saleh-cli
export SALEH_DATA_DIR="$(mktemp -d)"
mkdir -p "$SALEH_DATA_DIR/recordings/1"
cp apps/saleh-cli/tests/fixtures/recording/* "$SALEH_DATA_DIR/recordings/1/"
target/debug/saleh doctor
target/debug/saleh --offline quran play 1
```

Enter one command per line. Use `pause`, `resume`, `seek 3000` (absolute milliseconds), `position`, or `quit`. The reported position comes from mpv. With stdin closed, a playing track runs to the end. Add `--ao=null` to exercise the player silently.

To prepare your own recording, place `manifest.json` and `audio.wav` or `audio.mp3` in `recordings/SURAH/` in the profile. Use the [sample manifest](apps/saleh-cli/tests/fixtures/recording/manifest.json) for its schema. Supply the recording provider, stable item ID, reciter credit, attribution, surah number, format and lowercase SHA-256 of the audio. Saleh verifies that digest before starting mpv and displays the credit from the local manifest.

## Find and stream a recitation

Search MP3Quran by name, list the sets for the reciter you want, then pass a set code to the player:

```sh
saleh quran reciters hussary
saleh quran recitations mahmoud-husary --surah 1
saleh quran play 1 --stream mahmoud-husary/r1
```

Search results show each matching reciter's permanent code. Each set lists its style, riwayah and surah coverage. Omit `--surah` to see every set with a permanent code for the selected reciter. Add `--json` to either list command for versioned output, or `--lang id` to request Indonesian names.

Catalog commands contact the MP3Quran v4 API and work without an audio backend. On Unix, `--stream` resolves the selected surah's original HTTPS audio link at playback time and opens it with mpv. The session accepts the same commands as local playback. Use `--ao=null` for silent output. The `--offline` flag disables the catalog and streaming. To hear an installed recording, run `saleh --offline quran play 1`.

Audio and catalog metadata are provided by MP3Quran. [API guide](https://docs.mp3quran.net/quickstart) · [Publisher's terms](https://apiquran.mp3quran.net/eng/privacy/)

## Download and resume offline

Choose a permanent set code from `quran recitations`, then download the surah once:

```sh
saleh quran download 1 --recitation mahmoud-husary/r1
saleh --offline quran play 1
```

During playback, enter `seek 5000`, `pause`, then `quit`. Run the same play command again to resume. Saleh saves mpv's position on pause, seek and exit. Reaching the end resets the position for that revision. For a stream, saving a position requires a SHA-256 supplied by MP3Quran. Downloading computes a local revision even when the catalog omits that digest.

Repeat an interrupted download with the same command. Saleh resumes a partial transfer when it can verify the revision. It checks the final size or publisher checksum, verifies the MP3 format, and computes SHA-256 before selecting the download for its surah. Previously installed recordings stay available during a transfer.

`saleh quran recordings` lists downloaded revisions and their installation IDs. To open an older installation, use `saleh --offline quran play 1 --installation ID`. If the recording has changed since you saved a position, use `--from-start` to play the replacement from the beginning. The earlier revision keeps its own position.

## Use catalogs

A catalog is a collection that someone publishes as static JSON: recitations, recordings, playlists and verse lists. Saleh downloads it without a server of its own, from an HTTPS URL, a GitHub repository or a local folder.

```sh
saleh catalog add gh:OWNER/REPO
saleh catalog add https://example.org/quran/catalog.json --key RWQ...
saleh catalog list
saleh catalog show CATALOG
saleh catalog play CATALOG/ENTRY --surah 1
saleh catalog install CATALOG/ENTRY
saleh catalog import-rss https://example.org/podcast.xml
saleh catalog refresh
saleh catalog remove CATALOG
```

`gh:OWNER/REPO[@REF][/PATH]` reads `catalog.json` from the repository through raw.githubusercontent.com, with jsDelivr as a mirror. `catalog add` shows the publisher, the media domains, the number of entries and the trust level, then asks before adding. Add `--yes` in scripts.

A signed catalog is verified with minisign. Pass the publisher's public key with `--key`, or let Saleh read `catalog.pub` beside the catalog. Compare that key with the one the publisher shares. Saleh pins the key, refuses a different key on refresh and refuses an older catalog than the one it has seen. An unsigned catalog is shown as unverified. Use `--replace` to accept a new key for the same catalog ID.

Saleh keeps the last valid copy of each catalog. Without a connection, or with `--offline`, it uses that copy. Entries stream from the domains in the catalog's `media_hosts`, and MP3Quran entries play as `quran play --stream` does. Collections play their entries in order.

`catalog install` installs a text edition entry. Its package is an uncompressed tar archive holding `manifest.json` and `verses.json`, the same files `quran install` reads from a folder. Saleh downloads it from the catalog's `media_hosts`, checks it against the catalog's `sha256`, `bytes` and `manifest_sha256`, then installs it as the active revision. A damaged package leaves the current revision active. Pass `--package FILE` to install a package you already downloaded.

`catalog import-rss` turns a podcast feed into a local catalog of recordings and adds it as unverified. Each item with an HTTPS audio enclosure becomes an entry; enclosures over plain HTTP are skipped. Saleh takes each file's SHA-256 from the feed's `podcast:integrity` tag, or downloads the file once to compute it. The enclosure hosts become the catalog's `media_hosts`. A title such as `Surah 18` or a leading `018` marks the entry's surah. Run it again to update the catalog; `--limit` sets how many items to read (50 by default) and `--id` names the catalog.

My catalog keeps your favourite reciters, playlists and reading lists in your profile. Nothing in it leaves your computer until you export it.

```sh
saleh catalog mine save CATALOG/ENTRY
saleh catalog mine add CATALOG/ENTRY --surahs 18 --title "Friday"
saleh catalog mine read 18:1-10 --note "Friday"
saleh catalog mine list
saleh catalog export playlist reading-list -o friday.json --secret-key site/catalog.key
saleh catalog mine import friday.json --key RWQ...
```

`mine save` copies an entry of another catalog, `mine add` puts a reciter or a recording on a playlist, and `mine read` adds verses to a reading list. `--to` picks another list and `--title` names a new one. `mine remove ID` removes an entry with the playlist items that play it, and `--item N` removes one item from a list. In the terminal UI, press `s` on a reciter, surah or catalog entry to save it, `Delete` on an entry of My catalog to remove it, and use the action menu to add the selection to a playlist or the open verse to a reading list. `catalog export` writes the chosen entries, and the entries their playlists play, to a `saleh.catalog/1` file; with `--secret-key` it also writes the minisign signature beside it. `mine import` merges such a file, skips entries you already have and changes nothing when an entry with the same ID differs.

To publish a catalog:

```sh
saleh catalog new site --id family --title "Family picks" --publisher "Your name"
saleh catalog keygen site
saleh catalog check site
saleh catalog sign site --secret-key site/catalog.key
```

`keygen` writes `catalog.pub` to publish and `catalog.key` to keep secret. Set `SALEH_CATALOG_KEY_PASSWORD` to encrypt the secret key; `sign` reads the same variable. Never commit `catalog.key`. Sign `catalog.json` again after every change, and raise its `sequence`. The [catalog schema](crates/saleh-catalog/schema/saleh.catalog-1.schema.json) describes every field.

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

Use `bookmark add morning 1 --ayah 2` to save the same verse with the profile's active editions. Pass `--no-translation` to save only Arabic. Opening a bookmark produces the same verse and attribution as `quran read`. Each name identifies one bookmark. The list shows the original citations even when an edition is unavailable.

Saleh stores bookmarks in `bookmarks.sqlite3` in the profile. A bookmark records the verse address and edition identities, and opens the package revisions used when it was saved. For a bookmark made with `--edition DIR` or `--translation DIR`, restore that revision at its original location if the external package moves or is replaced.

## Edition format

The [synthetic test edition](crates/saleh-reader/tests/fixtures/edition/) illustrates the format. Its placeholder text is for software tests only.

- `manifest.json` declares `schema_version` 1 or 2. It records `provider`, `id`, `revision`, `kind` (`arabic_text`), `language` (`ar`), `numbering` (`kufan`), inclusive `first_surah` and `last_surah` chapter numbers, and the lowercase `verses_sha256` digest for the exact bytes of `verses.json`.
- `attribution` in the manifest contains `publisher`, `source_url`, `license_url`, and `notice`. Include the source's required credit and notice when preparing an edition.
- In schema 1, `verses.json` contains an array of objects with `surah`, `ayah`, and `text`. Supply the complete surahs in the declared range and preserve source order and text.
- Schema 2 stores an object in `verses.json` with the manifest’s exact `attribution.notice` in `notice` and the array in `verses`. A translation verse may include a `footnotes` string with the publisher’s line breaks. Read it with `Verse::footnotes()` in Rust or `verses[].translation_footnotes` in CLI JSON. Plain text and the interactive reader show it below the translation.
- Translation packages use the same schema and integrity checks. Set `kind` to `translation`, set `language` to the translation language, and give the translator's credit in the top-level `translator` field. The translation must cover the requested surah and use matching verse numbering. In Rust, open the two directories with `Reader::open` and `Reader::open_translation`, then pass the Arabic verse's `reference()` to the translation reader's `verse` method.

## Development

See the [contributing guide](CONTRIBUTING.md) for build instructions, checks, and the crate map.

The Kufan verse counts, Arabic surah names, English name meanings, and revelation classifications use Tanzil Quran Metadata v1.0, copyright (C) 2008–2009 Tanzil.info. The Indonesian name meanings are adapted for Saleh. [Source](https://tanzil.net/docs/quran_metadata) · [CC BY 3.0](https://creativecommons.org/licenses/by/3.0/)
