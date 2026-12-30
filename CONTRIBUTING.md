# Contributing

Please open an [issue](https://github.com/mujson/mujson-rs/issues) for a defect. The most helpful is a small file that shows it. For the importer, name the program that wrote the source file; do not attach music that you may not share. Questions about the format itself, and wishes for it, belong to the [specification](https://github.com/mujson/spec/issues).

Where a crate and the specification disagree, one of them is wrong. Say which section you mean.

## Checks

A change passes these before it is merged:

```
git submodule update --init
cargo fmt --all --check
cargo clippy --workspace --all-targets --locked -- -D warnings
cargo test --workspace --locked
RUSTDOCFLAGS="-D warnings" cargo doc --workspace --no-deps --locked
python3 tools/spec-check/check.py
python3 .github/check_links.py
```

A corrected defect comes with a test that fails without the correction. Tests are named after the behaviour that they show.

## Tools

They need Python 3.11 and no packages.

| | |
| --- | --- |
| [tools/spec-check](tools/spec-check/README.md) | compares the texts and tables of the specification with the crate |
| [tools/conformance](tools/conformance/README.md) | writes the conformance tests of the specification |
| [tools/route-model](tools/route-model/README.md) | compares the formal model of repeats and jumps with the crate; needs Lean |
| `tools/smufl-glyph-table/generate.py` | writes the table of glyph names, from files of SMuFL and Bravura |

## When the format changes

The [specification](https://github.com/mujson/spec/blob/main/CONTRIBUTING.md) says what a change needs. In this repository it goes in this order:

1. the text in the submodule `spec`, and the record or rule in `crates/mujson-core`;
2. the JSON Schema: `MUJSON_WRITE_SCHEMA=1 cargo test -p mujson-core --lib json_schema`;
3. a case in `tools/conformance`, and `python3 tools/conformance/generate.py`;
4. the checks above, and `tools/route-model` when a rule on repeats or jumps changed.

Then the submodule gets its own commit in the repository of the specification, and this repository the new commit of the submodule.
