<h1>
<picture>
  <source media="(prefers-color-scheme: dark)" srcset=".github/images/mujson-dark.svg">
  <img src=".github/images/mujson-light.svg" alt="MuJSON" width="220">
</picture> in Rust
</h1>

[![Check](https://github.com/mujson/mujson-rs/actions/workflows/check.yml/badge.svg)](https://github.com/mujson/mujson-rs/actions/workflows/check.yml)
[![Format version: 0, draft](https://img.shields.io/badge/format-version_0_(draft)-8e2a2a)](https://github.com/mujson/spec)
[![Rust 1.85 or later](https://img.shields.io/badge/rust-1.85+-555)](#install)
[![Licence: MIT or Apache-2.0](https://img.shields.io/badge/licence-MIT_or_Apache--2.0-555)](#licence)

Programs and libraries in Rust for [MuJSON](https://github.com/mujson/spec), an open format for music scores based on JSON. This is the reference implementation of the format.

| Crate | What it is |
| --- | --- |
| [mujson-core](crates/mujson-core) | The library: reads and checks a score, derives the values that the file leaves out, walks through its repeats and jumps, and writes the canonical file. |
| [mujson-check](crates/mujson-check) | The command `mujson-check`: checks a file, and writes it in canonical form. |
| [mujson-import](crates/mujson-import) | The command and library `mujson-import`: turns MusicXML (`.musicxml`, `.xml`, `.mxl`) or MuseScore 4 (`.mscx`, `.mscz`) into MuJSON. |

**Status.** They read and write format version 0 only, [a draft](https://github.com/mujson/spec#status): it may change without a new number, and later programs need not read it. Keep the MusicXML or other source of a score that you want to keep. The interfaces may change too.

## Install

With Rust 1.85 or later:

```console
$ cargo install --locked mujson-check mujson-import
```

Without Rust, take the archive for your system from the [releases](https://github.com/mujson/mujson-rs/releases): Windows, macOS and Linux. It contains both programs. The programs are not signed, so Windows and macOS may warn when you first start them.

## On the command line

The examples use files of this repository.

```console
$ mujson-import crates/mujson-import/examples/data/scale.musicxml -o scale.mujson
info[DEFAULTED_VOICE]: Used voice 1 as the default where the file gives no voice
  --> crates/mujson-import/examples/data/scale.musicxml:7:3

info[DEFAULTED_STAFF]: Used 1 as the default staff number and staff count
  --> crates/mujson-import/examples/data/scale.musicxml:7:3

info[PAGE_TEXT_FROM_METADATA]: The source prints no title or names of its own; they were taken from its metadata
  --> crates/mujson-import/examples/data/scale.musicxml:2:1
$ mujson-check check scale.mujson
canonical
$ mujson-check check crates/mujson-core/examples/data/refused.mujson
error[INVALID_ANCHOR_EVENT]: No record has the name "n1". "from" must name a note, a grace note or a rest.
  --> crates/mujson-core/examples/data/refused.mujson:9:33 /music/spans/slur/0/from

error[INVALID_ANCHOR_EVENT]: No record has the name "n2". "to" must name a note, a grace note or a rest.
  --> crates/mujson-core/examples/data/refused.mujson:9:45 /music/spans/slur/0/to

2 errors
```

`mujson-check format FILE` prints the canonical form. Both commands have `--help`, and their READMEs describe every option, the exit statuses and the output for programs.

## In a program

```toml
[dependencies]
mujson-core = "0.4"
```

```rust
let bytes = std::fs::read("scale.mujson")?;
let score = mujson_core::read(&bytes)?.score;
for number in score.derive(mujson_core::DerivationRule::MeasureNumber) {
    println!("{} is measure {}", number.address.pointer, number.value);
}
std::fs::write("scale.mujson", mujson_core::write(&score))?;
```

The error of `read` lists what is wrong, each with a code, the place in the file and a message.

## Limits

- The programs do not draw or play music, and do not edit scores. `mujson-core` gives what a program needs for that: the values of all rules, and the order of play.
- The importer reads MusicXML and MuseScore 4. It refuses a source that is invalid or uses something that MuJSON cannot write, and says where; it does not guess. It leaves out exact positions, page breaks and playback data.
- Files are limited to 64 MiB. The READMEs of the crates list the other limits.

## Development

The specification, with its conformance tests and schema, is the submodule `spec`:

```console
$ git submodule update --init
$ cargo test
```

[CONTRIBUTING.md](CONTRIBUTING.md) describes the other checks and the tools in `tools/`.

## Licence

[MIT](LICENSE-MIT) or [Apache-2.0](LICENSE-APACHE), at your option. `mujson-core` contains a table of glyph names from SMuFL and the font Bravura, which keep [licences of their own](crates/mujson-core/README.md#third-party-data). The submodule `spec` has [its own licences](https://github.com/mujson/spec#licences).

Unless you explicitly state otherwise, any contribution intentionally submitted for inclusion in the work by you, as defined in the Apache-2.0 license, shall be dual licensed as above, without any additional terms or conditions.
