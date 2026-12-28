# mujson-core

Read, check, derive and canonically write **MuJSON** score files.

MuJSON is a JSON format for music scores. A `.mujson` score file holds the
written content of a score (parts, staves, voices, measures, notes, marks,
directions, spans, routes, lyrics) and the author's explicit presentation
choices. Everything the file does not write is derived by a declared rule set,
`"derivation_rules": "standard/1"`. This crate is the reference implementation
of format version 0, a draft, and of the 65 rules of `standard/1`.

## What it does

- **Read and check** — `read(&[u8])` parses the file, decodes every record and
  applies every check of the format. It returns a checked, immutable `Score`
  with non-fatal notices, or a `Refusal` listing why the file is not a valid
  score. Nothing is repaired or guessed.
- **Check program-built documents** — `check(Document)` and
  `check_with_notices(Document)` apply the same checks to a document built in
  memory (this is how `mujson-import` produces scores).
- **Derive** — `Score::derive(DerivationRule)` evaluates one rule and returns the
  derived value at every written address it applies to.
- **Write** — `write(&Score)` produces the canonical bytes: one field order, one
  spelling per value, fixed defaults omitted. Formatting is idempotent:
  `write(read(write(x)))` equals `write(x)`.
- **Leave out derived values** — `drop_derived(&Score)` leaves out the written
  values that hold without being written. The value of every field, the result
  of every rule and the readings stay the same.
- **Routes** — `Score::routes()` and `Score::readings()` expose the repeats,
  endings, jumps and choice points and the readings through them.

## What it does not do

No file, network or device I/O; no threads; no mutable global state. It does
not import other formats (see [`mujson-import`](../mujson-import) for
MusicXML), engrave or lay out pages, play or interpret music, or read the
separate performance and accompaniment files that refer to a score. A `Score`
cannot be edited: change the `Document` and check it again.

## Install

The crate needs Rust 1.85 or later and depends only on `serde` and
`serde_json`.

```toml
[dependencies]
mujson-core = "0.3"
```

## Library usage

```rust
use mujson_core::{read, write, DerivationRule};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let bytes = std::fs::read("score.mujson")?;
    match read(&bytes) {
        Ok(read) => {
            for notice in &read.notices {
                println!("{} {}: {}", notice.code, notice.pointer, notice.message);
            }
            for value in read.score.derive(DerivationRule::MeasureNumber) {
                println!("{} -> {}", value.address.pointer, value.value);
            }
            std::fs::write("score.canonical.mujson", write(&read.score))?;
        }
        Err(refusal) => {
            for diagnostic in &refusal.diagnostics {
                println!("{} {} {}", diagnostic.code, diagnostic.pointer, diagnostic.message);
            }
        }
    }
    Ok(())
}
```

Runnable examples (inputs in `examples/data/`):

```console
$ cargo run -p mujson-core --example check_file
accepted: 1 part(s), 2 measure(s), 3 notice(s)
info[NONCANONICAL_INPUT field_order]: The fields of this record are not in the canonical order: "note", "type" and "dots". This is reported once for each kind of record.
  --> noncanonical.mujson:7:52 /music/measures/0/voices/v/0
info[NONCANONICAL_INPUT field_order]: The fields of this record are not in the canonical order: "format_version", "derivation_rules" and "music". This is reported once for each kind of record.
  --> noncanonical.mujson:1:1
info[NONCANONICAL_INPUT fixed_default]: "rounds" is 2, the value it has without being written. It can be left out.
  --> noncanonical.mujson:10:64 /music/routes/repeat/0/rounds

$ cargo run -p mujson-core --example check_file -- crates/mujson-core/examples/data/refused.mujson
refused: 2 diagnostic(s)
error[INVALID_ANCHOR_EVENT]: No record has the name "n1". "from" must name a note, a grace note or a rest.
  --> refused.mujson:9:33 /music/spans/slur/0/from
error[INVALID_ANCHOR_EVENT]: No record has the name "n2". "to" must name a note, a grace note or a rest.
  --> refused.mujson:9:45 /music/spans/slur/0/to

$ cargo run -p mujson-core --example derive
measure_number:
  {"address":{"pointer":"/music/measures/0","name":"m1"},"value":1}
  {"address":{"pointer":"/music/measures/1","name":"m2"},"value":2}
stem_direction:
  {"address":{"pointer":"/music/measures/0/voices/v/0/items/0","name":"n1"},"value":"up"}
  {"address":{"pointer":"/music/measures/0/voices/v/0/items/1","name":"n2"},"value":"up"}
  {"address":{"pointer":"/music/measures/0/voices/v/0/items/2","name":"n3"},"value":"up"}
```

`measure_number` is a content rule; `stem_direction` is a presentation rule. A
rule reports every target it applies to, also targets whose value the file
writes explicitly; a written value takes precedence.

For a command-line checker and formatter see [`mujson-check`](../mujson-check).

## Diagnostics and notices

Every finding has a stable upper-case `code` (constants in `mujson_core::codes`),
a severity and an [RFC 6901](https://www.rfc-editor.org/rfc/rfc6901) JSON
pointer into the input as written (the empty pointer is the whole document).
The message says what the file has there and what is expected; it is for people
and may change, so match on codes. `Diagnostic::display` and `Notice::display`
give the text that `mujson-check` prints. [CODES.md](CODES.md)
lists every code with its severity, its condition and the section of the
specification that states the rule. The codes belong to this implementation;
the specification states the rules without codes.

`Refusal::diagnostics` has the errors in the order of the file, except those that
may only follow from another one. They are at most `MAX_ERRORS`, and fewer when
their pointers are together longer than 1 MiB; `Refusal::omitted` is the number
of those left out. Relations between records are checked only when the records, the
names and the lengths of the voices are in order.

| Severity | Where | Meaning |
| --- | --- | --- |
| `error` | `Refusal::diagnostics` | The input is not a valid score. |
| `warning` | `Read::notices` | Accepted, but the meaning may differ from the author's intent (for example `UNKNOWN_DERIVATION_RULES`). |
| `info` | `Read::notices` | Accepted; a valid but non-canonical writing (`NONCANONICAL_INPUT` with a `kind` such as `field_order`, `record_order`, `equivalent_spelling`, `fixed_default`), or a finding about the content. The file is canonical when `write` gives back its bytes. |

JSON shapes (as printed by `mujson-check check --json`):

```json
{"code": "INVALID_JSON", "severity": "error", "pointer": "",
 "message": "The file ends before its JSON is complete.",
 "origin": {"kind": "mujson"}, "location": [1, 22]}

{"code": "NONCANONICAL_INPUT", "severity": "info", "kind": "fixed_default",
 "pointer": "/music/routes/repeat/0/rounds", "measure": null, "event": null,
 "message": "\"rounds\" is 2, the value it has without being written. It can be left out."}
```

- `pointer`: always a place in the MuJSON document, which an importer may have
  made.
- `origin.kind`: the input that the finding describes: `mujson`,
  `imported_mujson`, `music_xml`, `mxl` (with `member`), or `file`.
- `location`: one-based `[line, column]` in that input, in a MuJSON file with the
  column in bytes, present only when known. `read` leaves it out of notices; `locate` finds it.
- `related`: other places that the finding is about, each with `pointer`,
  `message` and `location` of the same meaning, present only when there are any.
- `category`: present only for resource limits, value `"ResourceLimit"`.
- `measure`, `event`: IDs of the enclosing measure and event, or `null`.

A derived value serializes as `{"address": {...}, "value": ...}`. The address
has a `pointer` into the canonical document (`Score::document()`, not the
input), the target's written `name` when it has one, and a `subpart` when the
value belongs to a component of the record (tagged by `kind`: `mark`,
`fingering`, `string`, `tuplet`, `beam_hook`, `signature`, `ossia_boundary`,
`strophic_repeat`, `voice`). The value has the JSON shape the field would have
in the file.

## Changes from 0.2 to 0.3

`DerivationRule`, `DerivationSubpart`, `Dropped`, `Read`, `DiagnosticOrigin` and
`DiagnosticCategory` are `#[non_exhaustive]`. Allow for other variants in a
`match` and use `..` when unpacking a result.

The draft of the format has changed, so files written for 0.2 may be refused or, where
they leave a value to the rules, look different. Import them again from their sources.
This holds above all for files made with `--drop-derived`: they lack the values that the
rules of that time gave.

- The records of `schema` follow the format: a part has `instruments`, a staff `lines` and
  `tablature`, a head `string`, a measure `context.time`; beat groups, the labels of
  measures and the texts of octave lines, hammer-ons and pull-offs are in `appearance`;
  `metadata.opus` is gone.
- An unpitched note names an instrument of its part; `snare_drum` is no word of the format
  any more.
- `Dropped::kept` is gone: every written value that equals its derived value is left out.
- `cross_staff_membership` is no rule any more; `fret`, `measure_label`, `measure_meter`,
  `notehead_shape` and `string_print` are new.

## Resource limits

At most 64 MiB of input, JSON nesting depth 128, 16,384 measures, 16,384 notices
with pointers and names of together 256 MiB, 1,048,576 measure visits per reading, 4,096 combinations of the choice points (each is
walked and checked), and bounded work for the checked readings, lyric
assignment and tie connections. A JSON number that the parser cannot represent
(such as `1e400`) is also a capacity refusal. Exceeding one refuses the input with
`RESOURCE_LIMIT` (category `ResourceLimit`): these are capacities of this
implementation, not rules of the format; so are integers beyond 32 bits where
the format sets no bound, and musical time and tempi beyond the exact rationals
of this implementation (a numerator of 64 bits, a denominator of 32 bits). Size limits that the format itself sets (4096 bytes per
printed text in its canonical spelling, 4 MiB per metadata string,
tuplets nested at most 4 deep, the limits of a time signature) are refused with
the code of the record, like any other invalid value.

## Relation to the specification

The format is defined by the [MuJSON specification](https://github.com/mujson/spec). This crate
implements format version 0 and rule set `standard/1` and reads no other
version. Version 0 is a draft: a later version of this crate need not read the
files of today, so keep the source of a score that you want to keep. A difference between the crate and the specification is a defect in one
of them. `tests/conformance.rs` runs the conformance suite of the specification.

## Third-party data

To resolve `${name}` glyphs in printed text, the crate embeds a table of SMuFL
glyph names and code points (`src/smufl_glyphs.rs`), generated by
`tools/smufl-glyph-table/generate.py` in the repository from the SMuFL
glyph-name registry and the metadata of the Bravura font, version 1.482. Their
licences are in [`third-party/`](third-party): `SMUFL-LICENSE.md` (SMuFL, W3C
Community Final Specification Agreement) and `OFL.txt` (Bravura, SIL Open Font
License 1.1).

## License

Licensed under either of

- Apache License, Version 2.0 ([LICENSE-APACHE](LICENSE-APACHE) or
  <http://www.apache.org/licenses/LICENSE-2.0>)
- MIT license ([LICENSE-MIT](LICENSE-MIT) or <http://opensource.org/licenses/MIT>)

at your option.

The third-party data named above keeps its own licences.

### Contribution

Unless you explicitly state otherwise, any contribution intentionally submitted
for inclusion in the work by you, as defined in the Apache-2.0 license, shall be
dual licensed as above, without any additional terms or conditions.
