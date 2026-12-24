# mujson-import

Import **MusicXML** (`.musicxml`, `.xml`) and compressed MusicXML (`.mxl`) into
checked **MuJSON** scores (format version 0, a draft).

The crate is a library and a command-line program. It builds a MuJSON document
from the source and checks it with [`mujson-core`](../mujson-core), so every
imported score is a valid MuJSON score. It keeps the written content and the
presentation values the source chose to write, and reports what it had to
interpret. With `--drop-derived` it leaves out the values that the MuJSON rules
give anyway.

## Scope and limits

- **Input**: MusicXML 1.0 to 4.0, `score-partwise` or `score-timewise`, UTF-8,
  without XML namespaces and without a DTD internal subset; MXL archives with
  stored or deflated members.
- **No guessing**: a source that is not valid MusicXML is refused; valid
  MusicXML that uses a feature MuJSON or this importer does not support is
  refused with a code starting with `UNSUPPORTED_`. Where the source needs an
  interpretation (a missing voice, a defaulted staff), the importer takes the
  documented default and reports it.
- **Not in scope**: other formats (MEI, MIDI, ABC), exporting MusicXML, layout
  that MuJSON leaves to renderers (page and system breaks, exact positions),
  and playback data (sounds, MIDI instruments, performance timing).
- **Resource limits**: at most 64 MiB of MusicXML or MXL, 4,000,000 XML nodes,
  XML nesting depth 128; an MXL archive may have 4096 members, a 256 KiB
  container description and a score member of at most 64 MiB uncompressed; a
  score may have 256 parts, 256 staves per part, 16,384 measures and 262,144
  notes. Exceeding a limit refuses the source with `XML_RESOURCE_LIMIT`,
  `MXL_RESOURCE_LIMIT` or `RESOURCE_LIMIT`.

## Install

With Rust 1.85 or later:

```console
$ cargo install --locked mujson-import
```

The [releases](https://github.com/mujson/mujson-rs/releases) have the program
ready built for Windows, macOS and Linux. In a clone of the repository,
`cargo build --release -p mujson-import` builds it. As a library:

```toml
[dependencies]
mujson-import = "0.2"
mujson-core = "0.2"
```

## Command line

```text
mujson-import FILE [-o OUT] [OPTION]...
mujson-import --version
```

FILE comes first. The canonical MuJSON score goes to stdout, or to OUT with
`-o OUT` (OUT must not exist yet). Findings go to stderr:

```text
SEVERITY[CODE]: MESSAGE           a notice of the MuJSON checker:
                                  SEVERITY[CODE KIND]: MESSAGE
  --> FILE:LINE:COLUMN POINTER
```

`LINE` and `COLUMN` are a place in FILE. `POINTER` is always a JSON pointer into the
score made from it. Where only that is known, `(the score made from it)` stands for
FILE. Related places follow in the same form, indented.

| Option (each at most once) | Values | Default | Effect |
| --- | --- | --- | --- |
| `--voice-home-staff` | `first`, `majority` | `majority` | Staff of a voice whose notes are on several staves: the staff of its first note, or the staff with most of its noteheads. |
| `--analysis-labels` | `drop`, `text` | `drop` | Harmonic analysis labels (`<function>`, `<numeral>`): leave out (reported) or keep as harmony text. |
| `--source-without-beams` | `literal`, `derive` | `literal` | A source that writes no beams at all: import it unbeamed, or derive the beams. |
| `--page-texts-from-metadata` | `yes`, `no` | `yes` | Make page texts (title, composer, …) from the metadata when the source has no credits. |
| `--drop-derived` | none | off | Leave out the values the source writes and the rules give anyway, such as most stem directions, beams and sides of marks, and the names made only for them. Their number goes to stderr. The value of every field stays the same, but follows the rules when the notes are edited later. Every list of passes (`times`) and the `of` beside it stay, since they choose what is played. |

| Exit status | Meaning |
| --- | --- |
| 0 | Imported. |
| 2 | Refused: invalid or ambiguous source. |
| 3 | Refused: the source uses an unsupported feature (code `UNSUPPORTED_…`). |
| 4 | Input or output error (for example OUT already exists). |
| 64 | Usage error. |

`mujson-import --help` prints the same summary, and `--version` (or `-V`) the
version of the program and of the format, such as
`mujson-import 0.2.0 (MuJSON format version 0)`.

### Example

`examples/data/scale.musicxml` (in this crate's directory) is a two-measure
flute part:

```console
$ mujson-import examples/data/scale.musicxml
info[DEFAULTED_VOICE]: Missing voice labels use voice 1.
  --> examples/data/scale.musicxml:7:3

info[DEFAULTED_STAFF]: Missing staff labels or staff count use staff 1.
  --> examples/data/scale.musicxml:7:3

{
  "format_version": 0,
  "derivation_rules": "standard/1",
  "metadata": {"title": "Scale"},
  "page_texts": [
    {"role": "title", "text": "Scale"}
  ],
  "music": {
    "parts": [
      {
        "id": "P1",
        "name": {"value": "Flute"},
        "staves": [
          {"id": "P1-s1"}
        ],
        "voices": [
          {"id": "P1-v1", "staff": "P1-s1"}
        ]
      }
    ],
    "measures": [
      {
        "time": "4/4",
        "context": {"clef": [{"name": "treble", "staff": "P1-s1"}], "key": [{"key": []}]},
        "voices": {
          "P1-v1": [
            {"note": "C5", "type": "4"},
            {"note": "D5", "type": "4"},
            {"id": "P1-n3", "note": "E5", "type": "8"},
            {"id": "P1-n4", "note": "F5", "type": "8"},
            {"note": "G5", "type": "4"}
          ]
        }
      },
      {"voices": {"P1-v1": [{"note": "C6", "type": "1"}]}, "barlines": [{"style": "light_heavy"}]}
    ]
  },
  "appearance": {"beam": [{"of": "P1-n3", "depth": 0}, {"of": "P1-n4", "depth": 1}]}
}
```

Refusals:

```console
$ mujson-import wrong-step.musicxml          # <step>H</step> on line 22
error[INVALID_MUSICXML_PITCH]: Expected a pitch step A–G
  --> wrong-step.musicxml:22:13
$ echo $?
2
$ mujson-import dtd.musicxml                 # <!DOCTYPE ... [<!ENTITY ...>]>
error[UNSUPPORTED_XML_DTD]: Internal subsets and entity declarations are unsupported
  --> dtd.musicxml
$ echo $?
3
```

## Library usage

```rust
use mujson_import::{import_musicxml_bytes_with_options, ImportOptions, VoiceHomeStaff};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let source = std::fs::read("score.mxl")?;
    let options = ImportOptions {
        voice_home_staff: VoiceHomeStaff::First,
        ..ImportOptions::default()
    };
    let imported = import_musicxml_bytes_with_options(&source, options)?;
    for notice in &imported.source_notices {
        eprintln!("{}", notice.display("score.mxl"));
    }
    std::fs::write("score.mujson", mujson_core::write(&imported.score))?;
    Ok(())
}
```

`import_musicxml_bytes` uses the default options. Bytes starting with `PK` are
read as an MXL archive, anything else as MusicXML text. The runnable example
`cargo run -p mujson-import --example import_string` imports a MusicXML string.

Results:

- `Imported::score` — the checked `mujson_core::Score`; write it with
  `mujson_core::write`.
- `Imported::source_notices` — `mujson_core::Diagnostic`s of severity `info` or
  `warning` about the source: defaults taken, content left out by an option,
  places a person may want to review. Their origin is `music_xml` (or `mxl`
  with the archive member) and they carry a line and column when known. Codes
  are in `mujson_import::codes`; [CODES.md](CODES.md) gives the severity and
  condition of each.
- `Imported::core_notices` — notices of `mujson-core` about `Imported::score`;
  their pointers lead into it.
- `Imported::dropped_values` — how many values that option left out.
- `ImportError::diagnostics` (on refusal) — the refusal first (severity
  `error`), then any source notices found before it. `pointer` leads into the
  built document, and `location` is a line and column in the source, which `origin`
  names. Where the place in the source is not known, the origin is
  `imported_mujson`. Related places are the same.
  `ImportError::code()` is the first code. `ImportError::omitted` is the number
  of errors of the built document that were left out, as in `mujson_core::Refusal`.

All findings serialize to the JSON shapes described in `mujson-core`.

## Changes from 0.1 to 0.2

`ImportError` has the new field `omitted` and is `#[non_exhaustive]`: make one with
`ImportError::from(diagnostic)` or `ImportError::from(refusal)`, and write `..` in a
pattern. It can have several errors of the built document, where it had one. The
types of `mujson-core` have changed in the same way; see its README.

## Relation to the specification

The target format is defined by the [MuJSON specification](https://github.com/mujson/spec).
What the importer does with a source is its own matter: it keeps the values the
source chose to write, writes a value that restates the default only where it
differs from it, and refuses what cannot be represented.

## Conversion rules

These rules belong to this importer, not to the MuJSON format; the format
itself refuses duplicate chord heads and spans written twice.

- **Source IDs.** An XML `id` attribute that is a valid MuJSON name and occurs
  exactly once in the source (elements `part`, `instrument` and
  `midi-instrument` are not counted) becomes the `id` of the record made from
  that element. An `id` that cannot name a MuJSON record is dropped with an
  `INVALID_ID` warning. A record that needs a name and has no usable source ID
  gets a generated name: `{part}-n{k}` for a head and `{part}-grace-note{k}` for
  a grace head, where `k` counts the heads of the part; when that name is
  already a source ID or a generated name, `-2`, `-3`, … is appended.
- **Duplicate chord heads.** Two heads of one chord (a note and a following
  `<chord/>` note at the same position in the same voice; grace chords
  likewise) are duplicates when they are on the same staff and have the same
  concert spelling. Duplicates are **identical** when the chord's duration
  equals the duplicate's duration and the two `<note>` elements make the same
  claims: the same attributes apart from `id`, and the same child elements in
  the same order apart from `chord`, `pitch`, `staff` and `voice`, compared
  element by element with their attributes and descendants. Identical
  duplicates are merged into the first head with a `SOURCE_REPAIRED` notice
  ("Merged an identical duplicate chord head"). Duplicates that are not
  identical are refused with `INVALID_MUSICXML_CHORD`.
- **Spans written twice.** Two slurs, hairpins, lines or other spans of one kind
  that become equal records with equal appearance, names aside, are merged into
  the first with a `SOURCE_REPAIRED` notice at the start of the second
  ("Merged an identical duplicate hairpin"; for slurs also "Identical slurs on
  the same pair of heads were merged"). Spans that differ in anything, such as
  the side or the staff, are both kept, also when only one of them states its
  side: a chord often has one slur above and one below. Some sources have two
  real slurs whose MusicXML is identical, because they differ only in a shift
  that the exporter left out; they cannot be told apart from a slur written
  twice, and are merged. Ties are paired by rules of their own.
- **Names when merging** heads or spans. If only the second has a usable source
  ID, or both carry the same ID (which then occurs exactly twice in the source),
  the merged record takes it, and every reference made to the first one's
  generated name is moved to it. If both have source IDs and they differ, the
  source is refused: heads with `INVALID_MUSICXML_CHORD`, spans, which are then
  not merged, with `DUPLICATE_SPAN`.

## License

Licensed under either of

- Apache License, Version 2.0 ([LICENSE-APACHE](LICENSE-APACHE) or
  <http://www.apache.org/licenses/LICENSE-2.0>)
- MIT license ([LICENSE-MIT](LICENSE-MIT) or <http://opensource.org/licenses/MIT>)

at your option.

### Contribution

Unless you explicitly state otherwise, any contribution intentionally submitted
for inclusion in the work by you, as defined in the Apache-2.0 license, shall be
dual licensed as above, without any additional terms or conditions.
