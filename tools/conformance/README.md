# The conformance suite

The files of the suite, `spec/tests`, are written by `generate.py` from the cases in this directory and the
reference, the crate `mujson-core`. The README of the suite, written by hand, describes the files for implementers.

```bash
python3 tools/conformance/generate.py
```

builds the reference (the example `conformance` of the crate; `--reference PROGRAM` takes another build) and writes the
five directories. It needs Python 3.11 and a minute beside the build. It writes nothing when one of these does not hold:

- a refused file is refused for its own rule alone: every code of the refusal has the section in `CODES.md`, there is one
  reason (else the case says in `reasons` why they are one breach), at the place that the index gives, compared as
  the README of the suite says; the corrected file is accepted and canonical (`free` marks the few that are not), and
  the correction in the index has only the steps it needs;
- no second breach shows behind the first (`second.py`): small edits are made to the refused file and to its corrected
  twin; where the twin stays valid and the refused file is refused for a new reason, a person looks, and either mends
  the case or adds it to `REVIEWED`. This finds only breaches that the reference reports and that one edit uncovers. A
  second breach that no file can avoid is stated in `breaks_too`;
- a pair is accepted, is not canonical before, and does not change when it is written again; the pairs use every key
  of the table in canonical.md, Section 6;
- an accepted case is accepted and canonical; every rule of presentation.md has a case; the findings are those that the
  case names; the worked examples of the specification have the values of the reference.

It also prints `disputed:` for a case on which the reference and the specification disagree. A disputed case is not
written until one of the two is changed; then the word is `no longer disputed`, or the mark `disputed` is taken out by
hand (`presentation_cases.py`).

| File | Holds |
| --- | --- |
| `refuse_core.py`, `refuse_annexes.py` | a valid document, the patch that breaks it, the rule; and the rules without a file |
| `canonical_pairs.py` | the pairs for canonical.md, Sections 1, 2 and 4 |
| `cut.json` | the documents for the other pairs: a few that have every key of the table in Section 6, and a small one for each list of the table in Section 3. When a table changes, change a document or add one. |
| `content_cases.py`, `presentation_cases.py`, `findings_cases.py` | the accepted files |
| `large.py` | the long score of `content` |
| `second.py` | the search for a second breach, and the reviewed cases |
| `notation.py`, `layout.py`, `forms.py` | a short notation for scores, their canonical text, and the tables of canonical.md |

## The test of mujson-core

`cargo test -p mujson-core --test conformance` runs the whole suite. It is stricter than the runner of the suite in three
things: a file of `refuse` must be refused with codes of its section only (the last column of `CODES.md` names every
section of a code), at the record of the breach; findings may point into the record only; and every accepted file must be
canonical. The answers of `content` come from `tests/answers/content.rs`, which computes from the results of the crate
what the crate does not give itself.
