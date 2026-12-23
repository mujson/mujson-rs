# mujson-check

Command-line checker and canonical formatter for **MuJSON** score files
(format version 0, a draft; derivation rules `standard/1`).

`mujson-check` is a thin program over [`mujson-core`](../mujson-core): `check`
prints exactly the diagnostics and notices the core reports, and `format`
writes the core's canonical bytes.

## Install from source

The program is not yet published on crates.io. It needs Rust 1.85 or later.
From the root of a clone of the repository:

```console
$ cargo install --locked --path crates/mujson-check
```

or build it in place with `cargo build --release -p mujson-check` (the binary
is `target/release/mujson-check`).

## Usage

```text
mujson-check check FILE [--json]
mujson-check format FILE [-o OUT | --in-place] [--drop-derived]
mujson-check --version
```

| Command | Effect |
| --- | --- |
| `check FILE` | Read and check FILE; print every diagnostic and notice on stdout, one line each, and for an accepted file whether it is canonical. |
| `check FILE --json` | Print one JSON object `{"diagnostics": [...], "notices": [...]}` on one line instead, with `"canonical"` for an accepted file. |
| `format FILE` | Check FILE and write its canonical form to stdout. |
| `format FILE -o OUT` | Write the canonical form to OUT, replacing it atomically. |
| `format FILE --in-place` | Replace FILE with its canonical form, atomically. |
| `format FILE --drop-derived` | Leave out every written value that the rules give anyway, such as an ordinary stem direction, and report on stderr how many. Combines with `-o` and `--in-place`. |

With `--drop-derived` the value of every field and the result of every rule stay
the same, and so does every reading of the score; a value that another one
depends on is kept, and so is every name. The option also leaves alone every list
of passes (`times`) and the `of` beside it, since they choose what is played.
Afterwards the values follow the rules again when the notes are edited. In a file that declares `unspecified` the rules
are not fixed, so nothing is left out; the reason goes to stderr and the
canonical form is written as usual.

`format` writes nothing for a refused file or for a file that declares unknown
derivation rules (other than `standard/1` or `unspecified`); their findings go
to stderr. `mujson-check --help` prints the same summary, and `--version` (or
`-V`) the version of the program and of the format, such as
`mujson-check 0.1.0 (MuJSON format version 0)`.

### Exit status

| Status | Meaning |
| --- | --- |
| 0 | Accepted with at most `info` notices (`format`: written). |
| 1 | `check`: accepted with warnings. |
| 2 | Refused, unreadable or unwritable file, or (`format`) unknown derivation rules. |
| 64 | Usage error. |

### Text output

One line per finding:

```text
SEVERITY CODE POINTER [(LINE:COLUMN)] MESSAGE          diagnostics
SEVERITY CODE KIND POINTER [measure=ID] [event=ID]     notices
```

and for an accepted file the last line `canonical` or `not canonical`: whether
`format` would leave every byte as it is. White space between tokens counts,
although it gives no notice.

`SEVERITY` is `error`, `warning` or `info`; `POINTER` is an
[RFC 6901](https://www.rfc-editor.org/rfc/rfc6901) JSON pointer into FILE as
written (empty for the whole document).

### Examples

The inputs are in `crates/mujson-core/examples/data/`.

A canonical file without findings:

```console
$ mujson-check check two-measures.mujson
canonical
$ echo $?
0
```

A valid but non-canonical file:

```console
$ mujson-check check noncanonical.mujson
info NONCANONICAL_INPUT field_order /music/measures/0/voices/v/0 measure=m1
info NONCANONICAL_INPUT field_order 
info NONCANONICAL_INPUT fixed_default /music/routes/repeat/0/rounds
not canonical
$ mujson-check check noncanonical.mujson --json
{"diagnostics":[],"notices":[{"code":"NONCANONICAL_INPUT","severity":"info","kind":"field_order","pointer":"/music/measures/0/voices/v/0","measure":"m1","event":null},{"code":"NONCANONICAL_INPUT","severity":"info","kind":"field_order","pointer":"","measure":null,"event":null},{"code":"NONCANONICAL_INPUT","severity":"info","kind":"fixed_default","pointer":"/music/routes/repeat/0/rounds","measure":null,"event":null}],"canonical":false}
$ mujson-check format noncanonical.mujson
{
  "format_version": 0,
  "derivation_rules": "standard/1",
  "music": {
    "parts": [
      {"id": "p", "staves": [{"id": "s"}], "voices": [{"id": "v", "staff": "s"}]}
    ],
    "measures": [
      {"id": "m1", "time": "3/4", "voices": {"v": [{"note": "G4", "type": "2", "dots": 1}]}},
      {"id": "m2", "voices": {"v": [{"note": "A4", "type": "2", "dots": 1}]}}
    ],
    "routes": {"repeat": [{"measures": ["m1", "m2"]}]}
  }
}
```

A refused file:

```console
$ mujson-check check refused.mujson
error INVALID_ANCHOR_EVENT /music/spans/slur/0/from Name "n1" must identify a permitted record here
$ echo $?
2
$ mujson-check check refused.mujson --json
{"diagnostics":[{"code":"INVALID_ANCHOR_EVENT","severity":"error","pointer":"/music/spans/slur/0/from","message":"Name \"n1\" must identify a permitted record here","origin":{"kind":"mujson"}}],"notices":[]}
```

A file that is not complete JSON (it contains only `{"format_version": 0,`),
and a missing file:

```console
$ mujson-check check truncated.mujson
error INVALID_JSON  (1:21) EOF while parsing an object at line 1 column 21
$ mujson-check check missing.mujson --json
{"diagnostics":[{"code":"FILE_IO","severity":"error","pointer":"","message":"missing.mujson: No such file or directory (os error 2)","origin":{"kind":"file"}}],"notices":[]}
```

### JSON output

`check --json` prints `{"diagnostics": [...], "notices": [...]}`. A refused file
has diagnostics and no notices; an accepted file has notices, no diagnostics,
and `canonical`, true or false.

Diagnostic fields: `code`, `severity` (`"error"`), `pointer`, `message`,
`origin` (`{"kind": "mujson"}` for the file's content, `{"kind": "file"}` when
the file could not be read), and, only when known, `location` (`[line,
column]`, one-based) and `category` (`"ResourceLimit"` for resource limits).

Notice fields: `code`, `severity` (`"info"` or `"warning"`), `kind` (a
refinement of the code, such as `field_order`, `record_order`,
`equivalent_spelling` or `fixed_default`), `pointer`, `measure` and `event`
(IDs of the enclosing measure and event, or `null`).

Codes are stable identifiers; messages are for people and may change. The
codes of the file's content are listed in
[`mujson-core/CODES.md`](../mujson-core/CODES.md). `FILE_IO` is this
command's own code: the file could not be read or written. See the
[`mujson-core` documentation](../mujson-core) for the complete model.

## Scope and limits

- Reads format version 0 only. It is a draft; a later program need not read it.
- Files larger than 64 MiB are refused (`RESOURCE_LIMIT`); see `mujson-core`
  for the other limits.
- `format -o OUT` and `--in-place` write a temporary file next to the
  destination and rename it, keeping the destination's permissions; a symbolic
  link is followed and its target replaced.
- The program does not import other formats; use
  [`mujson-import`](../mujson-import) for MusicXML.

## Relation to the specification

The format is defined by the [MuJSON specification](https://github.com/mujson/spec);
this program reports exactly what `mujson-core`, its reference implementation,
reports.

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
