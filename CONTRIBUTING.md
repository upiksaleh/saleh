# Contributing to Saleh

## Build

Building Saleh requires Rust 1.85 or later and a C toolchain for the bundled
SQLite library. Run these commands from the repository root.

```sh
cargo build --locked --workspace
cargo run --locked -p saleh-cli -- --help
```

See the [README](README.md) for examples of reading and playing a recording.

## Run checks

Install the `rustfmt` and `clippy` components for your Rust toolchain. The Unix
terminal and playback tests use Python 3 on `PATH`.

```sh
./scripts/check
```

The script checks formatting, runs Clippy with warnings treated as errors, and
runs the Rust tests. CI runs it on stable Rust and Rust 1.85.0. The default
catalog and playback tests use local fixtures, including a substitute for mpv.
To run the optional playback test on Unix, add mpv to `PATH` and run the
following command.

```sh
cargo test --locked -p saleh-cli --test playback -- --ignored
```

Run the edition preparation tool's tests separately.

```sh
python3 -B -m unittest discover -s tools
```

## Crates

| Crate | Responsibility |
| --- | --- |
| [`saleh-cli`](apps/saleh-cli/) | The `saleh` binary, command-line and interactive terminal interfaces, content installation, and user data. |
| [`saleh-quran`](crates/saleh-quran/) | Surah and verse references, numbering, and address validation. |
| [`saleh-reader`](crates/saleh-reader/) | Opens and verifies local Quran editions and reads verse text and attribution. |
| [`saleh-recitation`](crates/saleh-recitation/) | Searches the MP3Quran catalog and resolves recording URLs and metadata. |
| [`saleh-player`](crates/saleh-player/) | Controls local and streamed playback through mpv on Unix. |
