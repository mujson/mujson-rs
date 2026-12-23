# The formal model of the routes against mujson-core

The specification has a model of its rules on repeats and jumps, with proofs, in Lean
(`spec/formal`). This tool compares it with `mujson-core`: whether a score is accepted, and every
visit and transition of every combination of route choices. Run it when a rule on routes changes.

```bash
python3 tools/route-model/run.py
```

It needs Python 3.11 and Lean (`lake` in the path, as [elan](https://github.com/leanprover/elan)
installs it), and takes some minutes. It exits 1 if there is a difference.

- `run.py` builds the two programs, the example `routes` of `mujson-core` and `route-model` of the
  model, runs both on the same scores and compares what they print.
- `generate.py` writes small scores: every one of three families, then random ones (`--random N
  --seed S`). About two thirds of them break a rule.
- `translate.py` translates a score to the input of the model, which the README of the model
  describes. It is written from the specification, shares no code with the Rust implementation and
  judges nothing.

`--files DIRECTORY` also takes the scores of a directory that have repeats or jumps. Give valid
scores: a code of the crate can stand for a rule of the model and for one on printed signs or
texts, which the model leaves out, so a refused score may count as a difference.

## Results

In `target/route-model` (`--out`), `summary.json` counts the classes, `rows.jsonl.gz` has a line for
each score, and `differences/` the scores that differ.

| Class | Meaning |
| --- | --- |
| `same readings` | Both accept, with the same readings to the letter. |
| `both refuse` | |
| `refused outside routes` | The crate refuses for a reason that is not in the model: content, signs, texts. |
| `no description` | The crate refuses, and the records have no shape that could be translated. |
| `reference capacity` | The crate refuses with `RESOURCE_LIMIT`. |
| `DIFFERENCE` | Anything else. |
