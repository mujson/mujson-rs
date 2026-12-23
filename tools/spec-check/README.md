# Checks of the MuJSON specification

```bash
python3 tools/spec-check/check.py
```

Checks the documents in `spec/spec/` and prints their word counts. It needs only the Python
standard library, reads files and writes none. Exit status 1 when something is wrong.

- **Links.** Every link leads to a file and an anchor that exist, anchors are unique in a document,
  and no section is named without a link.
- **Fields.** Every record of the schema (`crates/mujson-core/src/schema`) is defined in exactly one
  place, with exactly the fields of the schema.
- **Order of keys.** The key sequences of `canonical.md` are the field orders of the schema.
- **Fixed defaults.** The column *Fixed default* of the tables of `appearance` lists exactly those of the
  schema. Where a table has a row for each field, the field states its default; in prose, a default given as
  "`field`, fixed default `value`" is that of the schema.
- **Sections named in the crates.** Every reference such as `core 3.6` or "canonical, Section 2.7" in the
  documents (`CODES.md`) and comments of `crates/mujson-*` names a section that exists.
- **Derivation rules.** Every rule stands in exactly one rule table: 18 content rules in `core.md`,
  43 presentation rules in `presentation.md`. A rule named in a text is one of them.
- **Relative defaults.** The fields that the schema marks as having one (`Stated`, `Derived`) are, record by
  record, those of the field tables and of the rule table of `presentation.md`, with the same rules. Those that
  the documents state elsewhere are listed in `IN_PROSE`; `times` and `of` have no mark. `drop_derived` of
  `mujson-core` relies on these marks.
- **JSON Schema.** `spec/schema/mujson.schema.json` has the same records and fields. Each has a
  description of one short sentence; where a field table names the derivation rule of a relative
  default, so does the description; and the fields that a table calls required are required.
- **Dynamics.** The glyphs of each dynamic value in `presentation.md` and the list of values in
  `core.md` are those of the reference (`crates/mujson-core/src/printed_text.rs`).

Words are counted without HTML comments and link targets.

The place that defines a record is marked in the documents by an HTML comment, which readers do not
see:

| Comment | Defines |
| --- | --- |
| `<!-- fields: Note -->` before a table | the record `Note`; the first column names the fields |
| `<!-- shape: Head -->` before a code span `{id?, note}` | the record `Head`; the braces list the fields |
| `<!-- rows: Spans -->` before a table | the record `Spans`, whose fields are the first column, and the record of each row, whose fields are the shape in the second column |
| `<!-- rows: Appearance -->` before a table | the same for the appearance tables: the third column lists the fields, and the style fields of the second column (*Draws*) are added |
| `<!-- rules -->` before a table | the derivation rules in its first column |
| `<!-- dynamics -->` before a table | the glyphs of the dynamic values |
| `<!-- keys -->` before a table | the key sequences of `canonical.md` |

A new field of the schema fails the check until the specification defines it, and the other way
round. When a rule is added, change the numbers in `RULES` and in the texts.
