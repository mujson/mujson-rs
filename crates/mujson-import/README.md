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
mujson-import = "0.3"
mujson-core = "0.3"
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
| `--hidden-notes` | `refuse`, `drop`, `show` | `refuse` | The importer reports playback copies and leaves them out. For other hidden sounding notes, refuse the file, keep only the time or print the notes. |
| `--analysis-labels` | `drop`, `text` | `drop` | Harmonic analysis labels (`<function>`, `<numeral>`): leave out (reported) or keep as harmony text. |
| `--source-without-beams` | `literal`, `derive` | `literal` | When no measured note has a beam, leave measured notes separate or derive their beams. Written grace beams are kept. |
| `--page-texts-from-metadata` | `yes`, `no` | `yes` | Make page texts (title, composer, …) from the metadata when the source has no credits. |
| `--drop-derived` | none | off | Leave out the values the source writes and the rules give anyway, such as most stem directions, beams and sides of marks, and the names made only for them. Their number goes to stderr. The value of every field stays the same, but follows the rules when the notes are edited later. |

| Exit status | Meaning |
| --- | --- |
| 0 | Imported. |
| 2 | Refused: invalid or ambiguous source. |
| 3 | Refused: the source uses an unsupported feature (code `UNSUPPORTED_…`). |
| 4 | Input or output error (for example OUT already exists). |
| 64 | Usage error. |

`mujson-import --help` prints the same summary, and `--version` (or `-V`) the
version of the program and of the format, such as
`mujson-import 0.3.0 (MuJSON format version 0)`.

### Example

`examples/data/scale.musicxml` (in this crate's directory) is a two-measure
flute part:

```console
$ mujson-import examples/data/scale.musicxml
info[DEFAULTED_VOICE]: Used voice 1 as the default where the file gives no voice
  --> examples/data/scale.musicxml:7:3

info[DEFAULTED_STAFF]: Used 1 as the default staff number and staff count
  --> examples/data/scale.musicxml:7:3

info[PAGE_TEXT_FROM_METADATA]: The source prints no title or names of its own; they were taken from its metadata
  --> examples/data/scale.musicxml:2:1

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
error[INVALID_MUSICXML_PITCH]: Give this note a letter from A to G
  --> wrong-step.musicxml:22:13
$ echo $?
2
$ mujson-import dtd.musicxml                 # <!DOCTYPE ... [<!ENTITY ...>]>
error[UNSUPPORTED_XML_DTD]: This file defines XML entities or includes an internal DTD. Save it without these declarations
  --> dtd.musicxml
$ echo $?
3
```

## Library usage

```rust
use mujson_import::{import_musicxml_bytes_with_options, ImportOptions, VoiceHomeStaff};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let source = std::fs::read("score.mxl")?;
    let mut options = ImportOptions::default();
    options.voice_home_staff = VoiceHomeStaff::First;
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

## Changes from 0.2 to 0.3

- `Imported`, `ImportOptions` and the five option enums are `#[non_exhaustive]`.
  Start with `let mut options = ImportOptions::default();` and set the fields you need.
  Allow for other choices in a `match` and use `..` when unpacking the result.
- The importer now leaves out playback copies among hidden notes instead of
  refusing them. The new `hidden_notes` field controls the other hidden sounding
  notes. Its default is `HiddenNotes::Refuse`.
- The importer reads unpitched instruments, tablature and time signatures of
  individual parts. See the conversion rules below for the limits.
- `--drop-derived` now also leaves out measure labels, notehead shapes, the
  choice of whether to print a string number, `times` that exclude no passes
  and other written values that equal the defaults given by the specification.

## Relation to the specification

The target format is defined by the [MuJSON specification](https://github.com/mujson/spec).
What the importer does with a source is its own matter: it keeps the values the
source chose to write, writes a value that restates the default only where it
differs from it, and refuses what cannot be represented.

## Conversion rules

These rules belong to this importer, not to the MuJSON format; the format
itself refuses duplicate chord heads and spans written twice.

A repair is made only where the source itself leaves one meaning, and a notice
at its place says what was changed (`SOURCE_REPAIRED`, if no other code is
named).

- **Hidden notes.** A hidden sounding note is a playback copy if the music
  printed in the same part and measure accounts for its whole duration. The
  same pitch or percussion sound counts, including ties and the separate pitches
  of a rolled chord. Either pitch of a two-note tremolo counts throughout the
  tremolo. A printed note with a visible trill, turn, shake, mordent, schleifer
  or wavy line also covers notes within four semitones during its duration.
  A grace note matches a printed grace note of the same sound at the same time.
  Printed cues and tablature that shows another staff do not count. A sign on
  a note left out moves to a printed note when the match is clear. Other signs
  and all lyrics of that note are left out. The importer reports the changes.
- **Words of songs.** The mark of a syllable says whether a hyphen is printed
  after it, and so whether the next syllable in its line is of the same word.
  Where the mark of the next syllable says otherwise, the mark before holds; a
  word also ends where the singing does not go on to the next syllable, and at
  the end of the line. A syllable written twice under a note counts once.
- **Rounded durations.** Where `<divisions>` cannot hold the durations of a
  measure, its written values and tuplets give the exact ones, if all movements
  of the measure then have a single reading.
- **Parts with different time signatures.** One signature, the common one, gives
  the length of the measures, and the notes of a part with another one take the
  time that fills them. Programs write the durations of such notes in the
  signature of the part, but rests, movements and offsets in the common time. So
  the written values of the notes count; a `<duration>` that is not that of the
  written value in either of the two is refused. The common signature is one
  under which the notes, rests and movements of all parts end together in every
  measure. Of several, it is the one that the source counts the rests and
  movements of more measures in, then the one whose length more measures have,
  then the one of most staves, then the one of the first part. A notice names
  it. If there is none, the source is refused. Where the parts change their
  signatures one after the other, a source can count on in the one before for
  some measures; these are converted, and a notice names that signature.
  MusicXML from MuseScore gives a part the signature of its first staff only;
  where another staff has one of its own, the notes do not fill the measure, and
  the source is refused.
- **Blanks at the end of a measure.** A hidden rest or a `<forward>` that runs on
  past the end of the measure, with no sign and nothing after it, is cut off
  there. The same holds for a dropped sounding note after its signs have been
  moved or reported. A movement by zero is left out.
- **Graces at the end of a measure** follow the last note of their voice, unless
  a slur joins them to the next measure.
- **Tuplet marks** over notes with ordinary durations are left out.
- **Lines** (hairpins, brackets, dashes, octave lines) that stop at the place
  where they start are left out. A pedal sign written twice at one place counts
  once.
- **Transpositions.** Of two at one place the later one holds.
- **Formatting** that a run of `<words>`, `<rehearsal>` or `<credit-words>` does
  not write is that of the run before it. A rehearsal mark stands in a square
  unless its `enclosure` says otherwise.
- **Jumps.** Only `<sound>` elements make a play order; a sign or words without
  one are refused. A D.C. or D.S. where a repeat goes back is taken after the
  last pass, as is usual in print, if its `time-only` does not say otherwise. A Fine or To Coda is taken after the return whose words name it
  ("al Fine", "al Coda"), else after the only one that names no other exit.
- **Endings.** Brackets of one number side by side are one ending. A
  bracket that stops before the measure where the repeat goes back is refused.
- **Numbers of measures.** An implicit measure and one with a number such as
  `X1` are not counted (`"numbered": false`), so nothing is printed there. A
  number that is no integer (`12a`) and the attribute `text` become the label in
  `appearance.measure`.
- **Unpitched instruments.** Every `<score-instrument>` that an unpitched note
  names becomes an instrument of the part, with its name. Its place on the staff and its notehead are the
  most frequent written ones of its notes; other ones stand in `appearance`. A
  note without a place takes the usual one of its instrument, or the middle line
  if none is written, with a notice. A note with several instruments is refused. Notes
  that name no `<instrument>` are one instrument for each place and notehead,
  with a notice. A place is read as in the treble clef, so E4 is the lowest line,
  also on a staff with another number of lines. A place more than 32 steps from
  it is a mistake of the source: the note takes the usual place of its
  instrument, with a notice, and is refused if there is none. MIDI numbers and
  sounds are not kept.
- **Lines of a staff.** `<staff-lines>` is kept, but on a staff with a clef for
  pitches, which has five lines: one line there is read as five, with a notice.
- **Tablature.** `<staff-tuning>` counts the lines from the lowest one; MuJSON
  has string 1 first, which is the top line. The number of tuned lines is that of
  the strings, whatever `<staff-lines>` says, with a notice if it differs. The
  fret is not kept, because the pitch and the string give it, but every written
  one is compared: if a pitch is not that of its fret, or a note has two different
  frets, the score is refused.
  In a part that transposes, some writers give the pitches of the tablature as they
  sound, and only the tuning is transposed; the frets show this, and they are
  read so, with a notice. If no note there has a fret, the score is refused.
- **A tablature beside a staff** whose notes are the same (measure, onset,
  duration, grace, pitch, cue) prints the notes of that staff (`shows`): they are taken
  once, with the strings of the tablature. What only the tablature writes at a
  note or rest, such as a slur, another finger or a fermata, is left out with a
  notice. If some of the notes differ, the score is refused, because they would
  sound twice. A staff without notes is not compared. Only the staves of one part are
  compared: a tablature that is a part of its own stays one, and sounds, also
  where it repeats the notes of another part.
- **String numbers** of other staves are kept as `string`; one on a staff that a
  tablature shows gets `"print": true`.
- **Places of rests** become steps from the lowest line, by the clef in force.
- **Source IDs.** The `id` of an unpitched instrument is an exception: it is made
  from the name (`closed_hi_hat`), not from the source ID, with `-2`, `-3`, … if
  the name is taken. An XML `id` attribute that is a valid MuJSON name and occurs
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
  concert spelling or the same unpitched instrument. Duplicates are **identical** when the chord's duration
  equals the duplicate's duration and the two `<note>` elements make the same
  claims: the same attributes apart from `id`, and the same child elements in
  the same order apart from `chord`, `pitch`, `staff` and `voice`, compared
  element by element with their attributes and descendants. Identical
  duplicates are merged into the first head with a `SOURCE_REPAIRED` notice
  ("Merged an identical duplicate chord head"). Duplicates that are not
  identical are refused with `INVALID_MUSICXML_CHORD`.
- **Spans written twice.** Two slurs, hairpins, lines or other spans of one kind
  that become equal records with equal appearance, names aside, are merged into
  the first with a `SOURCE_REPAIRED` notice at the start of the second ("Merged
  an identical duplicate hairpin"; for slurs also "Identical slurs on the same
  pair of heads were merged"). Spans that differ in anything, such as the side
  or the staff, are both kept. Where several slurs have the same ends, one that
  states no side is given one first, with a notice: the side that its shape
  shows (`bezier-y` at both ends, with one sign), or else, if the others state
  one side only, the opposite one, because that side was written to turn them
  away from this slur. A slur whose side is still open and is by the rules
  that of another one, such as a third one beside one above and one below, is
  merged with it. Some sources have two real slurs whose MusicXML is identical,
  because they differ only in a shift that the exporter left out; they cannot be
  told apart from a slur written twice, and are merged. Ties are paired by rules
  of their own.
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
