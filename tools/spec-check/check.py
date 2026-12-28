#!/usr/bin/env python3
"""Checks the documents of the MuJSON specification. See README.md."""
import json
import pathlib
import re
import sys

ROOT = pathlib.Path(__file__).resolve().parents[2]
SPEC = ROOT / "spec/spec"
SCHEMA = ROOT / "crates/mujson-core/src/schema"
JSON_SCHEMA = ROOT / "spec/schema/mujson.schema.json"
DOCS = ["README.md", "core.md", "presentation.md", "canonical.md", "choices.md"]
RULES = {"core.md": 19, "presentation.md": 46}

# The fields that the style groups of presentation.md ("Style groups") add to a
# table, by the words of its column *Draws*.
ANY = {"color", "size"}
TEXT = ANY | {"font", "enclosure"}
STROKE = ANY | {"line_type", "dash_length", "space_length"}

# The fixed default of a list or object: an empty one means the same as none.
EMPTY = "an empty collection"

errors = []


def error(place, text):
    errors.append(f"{place}: {text}")


def slug(heading):
    """The anchor GitHub gives a heading."""
    kept = [c for c in heading.lower() if c.isalnum() or c in " -_"]
    return "".join(kept).replace(" ", "-")


def prose(text):
    """The lines of a document outside code blocks, numbered from 1."""
    fenced = False
    for number, line in enumerate(text.split("\n"), 1):
        if line.startswith("```"):
            fenced = not fenced
        elif not fenced:
            yield number, line


def words(text):
    """The words a reader sees: no comments, no link targets."""
    text = re.sub(r"<!--.*?-->", "", text, flags=re.S)
    return len(re.sub(r"\]\([^)]*\)", "]", text).split())


def cells(line):
    """The cells of a table row; a `|` does not occur inside a cell of the specification."""
    return [cell.strip() for cell in line.strip().strip("|").split("|")]


def codes(text):
    return re.findall(r"`([^`]*)`", text)


# --- links -------------------------------------------------------------------


def check_links(texts):
    anchors = {}
    for name, text in texts.items():
        found = anchors[name] = set()
        for number, line in prose(text):
            heading = re.match(r"#{1,6} (.*)", line)
            if heading:
                anchor = slug(heading[1])
                if anchor in found:
                    error(f"{name}:{number}", f"two headings have the anchor #{anchor}")
                found.add(anchor)
    count = 0
    for name, text in texts.items():
        for number, line in prose(text):
            for target in re.findall(r"\]\(([^)]*)\)", line):
                if re.match(r"[a-z]+:", target):
                    continue
                count += 1
                path, _, anchor = target.partition("#")
                path = path or name
                if not (SPEC / path).exists():
                    error(f"{name}:{number}", f"no file {path}")
                elif anchor and anchor not in anchors.get(path, ()):
                    error(f"{name}:{number}", f"no anchor #{anchor} in {path}")
            # A section named without a link would not be checked.
            bare = re.sub(r"\[[^\]]*\]\([^)]*\)", "", line)
            if re.search(r"\b(Section|Appendix) [0-9A-Z]", bare) and not line.startswith("#"):
                error(f"{name}:{number}", "a section is named without a link")
    return count


# --- schema ------------------------------------------------------------------


def schema():
    """The records of the schema: {record: {field: type}}, fields in declared order, and
    their fixed defaults: {record: {field: value}}, every value as a string."""
    source = "\n".join(path.read_text("utf-8") for path in sorted(SCHEMA.glob("*.rs")))
    source = re.sub(r"//[^\n]*", "", source)
    # The words of the vocabularies, by the name of the variant: `BarlineKind::Regular`.
    words = {}
    for name, rows in re.findall(r"wire_enum!\(\s*(\w+),.*?\{(.*?)\}\);", source, re.S):
        words |= {f"{name}::{variant}": word for variant, word in re.findall(r"(\w+) => \"(\w+)\"", rows)}
    for name, variant in re.findall(r"impl (\w+) \{\s*pub\(crate\) const DEFAULT: Self = Self::(\w+);", source):
        words[f"{name}::DEFAULT"] = words[f"{name}::{variant}"]
    records, defaults = {}, {}
    for match in re.finditer(r"record!\(\s*(?:#\[[^\]]*\]\s*)?(\w+), \"[^\"]*\"[^{]*\{(.*?)\}\);", source, re.S):
        records[match[1]] = {
            field.replace("r#", ""): kind.strip()
            for field, kind in re.findall(
                r"(?:^|[;{])\s*(?:#\[[^\n]*\]\s*)*((?:r#)?\w+)\s*(?:\[default\])?:\s*([^;=]+)", match[2]
            )
        }
        defaults[match[1]] = {
            field: words[word] if word else text
            for field, text, word in re.findall(
                r"(\w+) \[default\]: [^;]*?\bDefault\((?:\"([^\"]*)\"|(\w+::\w+)\.as_str\(\))\)", match[2]
            )
        } | {field: EMPTY for field in re.findall(r"(\w+) \[default\]: [^;]*?\b(?:Empty|NamedRows)\b", match[2])}
    records.pop("$name", None)
    for name in re.findall(r"labeled_span!\(\s*(\w+)\s*\)", source):
        records[name] = {"id": "", "from": "", "to": "", "text": ""}
        defaults[name] = {"text": ""}
    tables = re.search(r"appearance_tables! \{(.*?)\n\}", source, re.S)[1]
    records["Appearance"] = {"global": "Option<GlobalStyle>"} | {
        table: f"Option<Vec<{kind}>>" for table, kind in re.findall(r"(\w+): (\w+) \(", tables)
    }
    return records, defaults


def record_of(kind):
    return re.findall(r"\w+", kind)[-1]


def style_fields(draws):
    fields = set()
    if draws != "—":
        fields |= ANY
    if "text" in draws:
        fields |= TEXT
    if re.search(r"(^|, )line\b", draws):
        fields |= STROKE
    return fields


def definitions(texts, records):
    """Every definition of a record in the documents: (record, place, [fields])."""
    for name, text in texts.items():
        lines = text.split("\n")
        for number, line in enumerate(lines, 1):
            place = f"{name}:{number}"
            for record, shape in re.findall(r"<!-- shape: (\w+) -->`\{([^}]*)\}`", line):
                yield record, place, [f.strip().rstrip("?") for f in shape.split(",")]
            tag = re.fullmatch(r"<!-- (fields|rows): (.*) -->", line)
            if not tag:
                continue
            at = number
            while not lines[at].startswith("|"):
                at += 1
            rows = []
            for row in lines[at + 2 :]:
                if not row.startswith("|"):
                    break
                rows.append(cells(row))
            if tag[1] == "fields":
                for record in tag[2].split():
                    yield record, place, [f for row in rows for f in codes(row[0])]
                continue
            container = records.get(tag[2], {})
            yield tag[2], place, [f for row in rows for f in codes(row[0])]
            for row in rows:
                for table in codes(row[0]):
                    if table not in container:
                        continue
                    record = record_of(container[table])
                    if tag[2] == "Appearance":
                        if table == "global":
                            continue
                        fields = codes(row[2])
                        extra = style_fields(row[1])
                        if table == "time_form":
                            extra -= {"enclosure"}
                        yield record, place, fields + sorted(extra - set(fields))
                    else:
                        shape = codes(row[1])[0].strip("{}")
                        yield record, place, [f.strip().rstrip("?") for f in shape.split(",")]


def check_fields(texts, records):
    places = {}
    for record, place, fields in definitions(texts, records):
        if record not in records:
            error(place, f"the schema has no record {record}")
            continue
        places.setdefault(record, []).append(place)
        for field in sorted({f for f in fields if fields.count(f) > 1}):
            error(place, f"{record}.{field} is listed twice")
        for field in records[record].keys() - set(fields):
            error(place, f"{record}.{field} is not defined")
        for field in set(fields) - records[record].keys():
            error(place, f"{record}.{field} is not in the schema")
    for record in records:
        found = places.get(record, [])
        if len(found) != 1:
            error("schema", f"{record} is defined in {len(found)} places {found}")
    return sum(map(len, records.values()))


def check_defaults(texts, records, defaults):
    """The fixed defaults the tables name are those of the schema. All are listed where a table has
    a column for them (the tables of `appearance`, the style of chord symbols) or for the presence of a field."""
    plain = lambda text: EMPTY if text in ("[]", "{}") else text.strip('"')
    count = 0
    for name, text in texts.items():
        lines = text.split("\n")
        for number, line in enumerate(lines, 1):
            tag = re.fullmatch(r"<!-- (fields|rows): (.*) -->", line)
            if not tag:
                continue
            at = number
            while not lines[at].startswith("|"):
                at += 1
            header = cells(lines[at])
            whole, stated = {}, {}
            for place, row in enumerate(lines[at + 2 :], at + 3):
                if not row.startswith("|"):
                    break
                row = cells(row)
                fields = codes(row[0])
                if tag[1] == "rows":
                    kind = records[tag[2]].get(fields[0]) if fields else None
                    if tag[2] == "Appearance" and fields != ["global"]:
                        record = record_of(kind)
                        found = {f: plain(v) for f, v in re.findall(r"`(\w+)`: `([^`]*)`", row[header.index("Fixed default")])}
                        expected = {f: v for f, v in defaults[record].items() if (f, v) != ("enclosure", "none") and v != EMPTY}
                        for field in sorted(found.items() ^ expected.items()):
                            error(f"{name}:{place}", f"fixed default {field} of {fields[0]} is not in both the table and the schema")
                        count += len(found)
                        continue
                    # In the other tables the prose names some of them.
                    for field, value in re.findall(r"`(\w+)`, fixed default `([^`]*)`", " ".join(row)):
                        for table in fields:
                            count += 1
                            if defaults[record_of(records[tag[2]][table])].get(field) != plain(value):
                                error(f"{name}:{place}", f"{table}.{field} has another fixed default in the schema")
                    continue
                value = re.search(r"Fixed default `([^`]*)`(?! without)", " ".join(row[1:]))
                value = value[1] if value else codes(row[1])[0] if header[1] == "Fixed default" else None
                for field in fields:
                    whole[field] = place
                    if value is not None:
                        stated[field] = plain(value)
            if tag[1] == "fields":
                # A table for several records may state what holds in some of them.
                known = [defaults[record] for record in tag[2].split() if record in defaults]
                expected = {}
                for row in known:
                    expected |= row
                for field in whole:
                    count += field in stated
                    # Of a text, "" is said to mean the omitted text in the table of texts (core, Section 3.10).
                    if field not in stated and expected.get(field) in ("", EMPTY):
                        continue
                    if stated.get(field) != expected.get(field):
                        error(f"{name}:{whole[field]}", f"{tag[2]}.{field}: the fixed default is {expected.get(field)!r} in the schema, {stated.get(field)!r} here")
    return count


def check_key_order(texts, records):
    """The key sequences of canonical.md are the declared field orders of the schema."""
    lines = texts["canonical.md"].split("\n")
    at = lines.index("<!-- keys -->") + 1
    while not lines[at].startswith("|"):
        at += 1
    sequences = [codes(row) for row in (cells(l)[2] for l in lines[at + 2 :] if l.startswith("|"))]
    for record, fields in records.items():
        if record in ("Appearance", "Interchangeable", "TimeSymbol", "TimeText"):
            continue
        if list(fields) not in sequences:
            error("canonical.md", f"no key sequence for {record}: {', '.join(fields)}")


def presence(texts, records):
    """What the tables say of a field left out: (place, record, [fields], presence or None, {rules})."""
    for name, text in texts.items():
        lines = text.split("\n")
        for number, line in enumerate(lines, 1):
            tag = re.fullmatch(r"<!-- (fields|rows): (.*) -->", line)
            if not tag or tag[1] == "rows" and tag[2] != "Appearance":
                continue
            at = number
            while not lines[at].startswith("|"):
                at += 1
            column = next((i for i, cell in enumerate(cells(lines[at])) if cell.startswith("Presence")), None)
            for place, row in enumerate(lines[at + 2 :], at + 3):
                if not row.startswith("|"):
                    break
                row = cells(row)
                if tag[1] == "rows":
                    if codes(row[0]) != ["global"]:
                        record = record_of(records["Appearance"][codes(row[0])[0]])
                        yield f"{name}:{place}", record, list(records[record]), None, {
                            rule for group in re.findall(r"relative \(([^)]*)", row[-1]) for rule in codes(group)}
                elif column is not None:
                    for record in tag[2].split():
                        rules = codes(re.sub(r".*?\brules? ", "", row[column])) if "rule" in row[column] else []
                        yield f"{name}:{place}", record, codes(row[0]), row[column], set(rules)


def check_json_schema(texts, records, rules):
    """The JSON Schema has the records and fields of the specification, says which are required, describes
    every one of them, and names the rule where the tables of the specification name one."""
    definitions = json.loads(JSON_SCHEMA.read_text("utf-8"))["$defs"]
    place = JSON_SCHEMA.name
    count = 0
    for record, fields in records.items():
        row = definitions.get(record)
        if row is None or list(row["properties"]) != list(fields) or row["x-key-order"] != list(fields):
            error(place, f"{record} is not the record of the schema of the crate")
            continue
        for name, described in [("", row), *((f".{field}", row["properties"][field]) for field in fields)]:
            count += 1
            text = described.get("description", "")
            if not re.fullmatch(r"[^\n]{4,239}\.", text):
                error(place, f"{record}{name} needs a description of one short sentence, not {text!r}")
            for rule in re.findall(r"\brule `([^`]*)`", text):
                if rule not in rules:
                    error(place, f"{record}{name} names the rule {rule}, which is not defined")
    for where, record, fields, kind, named in presence(texts, records):
        row = definitions.get(record, {"properties": {}})
        for field in fields:
            required = field in row.get("required", ())
            if kind is not None and kind.startswith("Required") != required and not kind.startswith("Required in"):
                error(where, f"{record}.{field} is {'' if required else 'not '}required in {place}")
        said = " ".join(row["properties"].get(field, {}).get("description", "") for field in fields)
        for rule in named - set(re.findall(r"\brule `([^`]*)`", said)):
            error(where, f"{place} does not name the rule {rule} at {record}: {', '.join(fields)}")
    return count


# --- derivation rules --------------------------------------------------------


def check_rules(texts):
    defined = {}
    for name, text in texts.items():
        lines = text.split("\n")
        found = 0
        for number, line in enumerate(lines, 1):
            if line != "<!-- rules -->":
                continue
            at = number
            while not lines[at].startswith("|"):
                at += 1
            for offset, row in enumerate(lines[at + 2 :], at + 3):
                if not row.startswith("|"):
                    break
                rule = codes(cells(row)[0])[0]
                found += 1
                if rule in defined:
                    error(f"{name}:{offset}", f"rule {rule} is also defined in {defined[rule]}")
                defined[rule] = f"{name}:{offset}"
        if found != RULES.get(name, 0):
            error(name, f"{found} derivation rules, expected {RULES.get(name, 0)}")
    # A name given as "rule `x`" must be a defined rule.
    for name, text in texts.items():
        for number, line in prose(text):
            for rule in re.findall(r"\brules? `([a-z_.]+)`", line):
                if rule not in defined:
                    error(f"{name}:{number}", f"rule {rule} is not defined")
            for rule in re.findall(r"relative \(`([a-z_.]+)`", line):
                if rule not in defined:
                    error(f"{name}:{number}", f"rule {rule} is not defined")
    return defined


# The relative defaults that the documents state outside their tables of fields and rules, with the rule that gives them.
IN_PROSE = {
    ("Head", "staff"): {"note_staff", "grace_staff"},
    ("GraceNote", "staff"): {"grace_staff"},
    ("CountedEnding", "text"): set(),
    ("SpanStyle", "text"): set(),
    ("TupletStyle", "text"): set(),
    ("SpanStyle", "line_type"): set(),
    ("OrnamentAccidentalStyle", "placement"): {"mark_placement"},
    # core 3.8
    **{(record, field): {rule}
       for record in ("Chord", "Dynamic", "FiguredBass", "Harmony", "Rehearsal", "Tempo", "TextDirection", "Hairpin", "OmissionHeads", "OmissionRange")
       for field, rule in (("times", "pass_set_times"), ("of", "pass_set_of"))},
    # presentation 2.1 and 2.2, and the row `event` of 3.1
    **{("Font", field): set() for field in ("style", "weight", "size")},
    **{(record, "alignment"): set() for record in ("DirectionStyle", "EndingStyle", "LyricStyle", "PartLabelStyle", "RouteSignStyle")},
    **{(record, field): set()
       for record in ("AccidentalStyle", "BeamStyle", "DotStyle", "HookStyle", "NoteheadStyle", "RestStyle", "SharedStemStyle", "StemStyle")
       for field in ("color", "size")},
    ("EventStyle", "size"): set(),
    # the row `time_form` of 3.1
    **{("TimeFormStyle", field): set() for field in ("alignment", "language", "color", "size")},
    # presentation 2.4
    **{(record, "smufl"): set() for record in ("AccidentalStyle", "ClefStyle", "MarkStyle", "NoteheadStyle", "OrnamentAccidentalStyle", "RouteSignStyle")},
}


def check_supplied(texts, records, rules):
    """The schema marks the fields with a relative default, `Stated` or `Derived(&[By::StemDirection])`. For every record
    these are the fields that the specification says to have one, with the rules that it names there."""
    names = dict(re.findall(r"^\s+(\w+): \"([a-z_.]+)\" =>", (ROOT / "crates/mujson-core/src/derivations.rs").read_text("utf-8"), re.M))
    source = re.sub(r"//[^\n]*", "", "\n".join(path.read_text("utf-8") for path in sorted(SCHEMA.glob("*.rs"))))
    marked = {}
    for record, body in re.findall(r"record!\(\s*(?:#\[[^\]]*\]\s*)?(\w+), \"[^\"]*\"[^{]*\{(.*?)\}\);", source, re.S):
        for field, checks in re.findall(r"(\w+)(?: \[default\])?: ((?:[^;\[]|\[[^\]]*\])*);", body):
            if given := re.search(r"\bStated\b|\bDerived\(&\[([^\]]*)\]\)", checks):
                marked[record, field] = {names[rule] for rule in re.findall(r"By::(\w+)", given[1] or "")}
    stated = {}
    for _, record, fields, kind, named in presence(texts, records):
        if kind and "Relative default" in kind:
            # `times`, `of`: each field of the row has its own rule.
            own = len(fields) > 1 and len(named) == len(fields)
            stated |= {(record, field): {rule for rule in named & rules.keys() if not own or rule.endswith(field)} for field in fields}
    lines = texts["presentation.md"].split("\n")
    for row in lines[lines.index("<!-- rules -->") :]:
        if not row.startswith("| `"):
            continue
        rule, given = codes(row)[0], codes(cells(row)[1])
        for code in given:
            table, *path = code.removeprefix("appearance.").split(".") if code.startswith("appearance.") else [""]
            if table == "harmony_style" or path == ["harmony_style"]:  # each style of a part or of a chord symbol
                fields = [(record, field) for record in ("HarmonyPolicy", "HarmonyStyle")[table == "harmony_style":][:1] for field in records[record] if field != "of"]
            elif table and not path:  # `beam_policy` or `stem_policy` of a part
                fields = [(record_of(records["Appearance"][table]), field) for field in given if "." not in field]
            else:
                fields = [(record_of(records["Appearance"][table]), field) for field in path]
            for field in fields:
                stated.setdefault(field, set()).add(rule)
    stated.setdefault(("MarkStyle", "placement"), set()).add("tie_placement")  # of `let_ring`, Section 8.1
    stated |= IN_PROSE
    for record, field in sorted(marked.keys() | stated.keys()):
        here, there = marked.get((record, field)), stated.get((record, field))
        if here != there:
            show = lambda found: "no relative default" if found is None else f"a relative default by {sorted(found) or 'its text'}"
            error("schema", f"{record}.{field} has {show(here)}, in the specification {show(there)}")
    return len(marked)


def check_dynamics(texts):
    """The table of dynamic signs is the table of the reference, and core.md lists its values."""
    source = (ROOT / "crates/mujson-core/src/printed_text.rs").read_text("utf-8")
    table = source.split("const DYNAMICS", 1)[1].split("];", 1)[0]
    reference = {
        value: re.findall(r'"(\w+)"', glyphs)
        for value, glyphs in re.findall(r'\("(\w+)", &\[(.*?)\]\)', table, re.S)
    }
    lines = texts["presentation.md"].split("\n")
    at = lines.index("<!-- dynamics -->") + 4
    written = {}
    while lines[at].startswith("|"):
        value, glyphs = cells(lines[at])
        written[codes(value)[0]] = codes(glyphs)
        at += 1
    for value in reference.keys() | written.keys():
        if reference.get(value) != written.get(value):
            error("presentation.md", f"the glyphs of dynamic {value} differ from the reference")
    row = next(line for line in texts["core.md"].split("\n") if line.startswith("- `value` is required without"))
    listed = set(codes(row.split(":", 1)[1]))
    listed |= {letter * n for letter in "pf" for n in range(1, 7)}
    if listed != reference.keys():
        error("core.md", f"dynamic values differ: {sorted(listed ^ reference.keys())}")


def check_sections(texts):
    """The sections that CODES.md and the comments and documents of the crates name exist."""
    sections = {}
    for name, text in texts.items():
        numbers = (re.match(r"#+ (\d[\d.]*?)\.? ", line) for _, line in prose(text))
        sections[name.removesuffix(".md")] = {number[1] for number in numbers if number}
    count = 0
    for crate in sorted((ROOT / "crates").glob("mujson-*")):
        for path in sorted([*crate.glob("*.md"), *crate.rglob("*.rs")]):
            place = path.relative_to(ROOT)
            text = path.read_text("utf-8")
            # A reference may be broken over two lines, also of a comment.
            joined = re.sub(r"\n\s*(?://[/!]?)?\s*", " ", text)
            for document, number in re.findall(r"\b(core|presentation|canonical|choices)(?:,? Sections?)? (\d+(?:\.\d+)*)\b", joined):
                count += 1
                if number not in sections[document]:
                    error(place, f"no Section {number} in {document}.md")
            if path.name == "CODES.md":
                for number in re.findall(r"(?<!core, )(?<!presentation, )(?<!canonical, )(?<!choices, )Section (\d[\d.]*)", joined):
                    if f"is Section {number}" not in joined:
                        error(place, f"Section {number} is named without its document")
    return count


def main():
    links = check_links({path.name: path.read_text("utf-8") for path in sorted(SPEC.glob("*.md"))})
    texts = {name: (SPEC / name).read_text("utf-8") for name in DOCS}
    records, defaults = schema()
    fields = check_fields(texts, records)
    fixed = check_defaults(texts, records, defaults)
    check_key_order(texts, records)
    sections = check_sections(texts)
    rules = check_rules(texts)
    supplied = check_supplied(texts, records, rules)
    check_dynamics(texts)
    described = check_json_schema(texts, records, rules)
    total = 0
    for name, text in texts.items():
        count = words(text)
        total += count
        print(f"{name:16} {count:6} words")
    print(f"{'total':16} {total:6} words")
    print(f"{links} links, {len(records)} records with {fields} fields, {fixed} fixed defaults, "
          f"{len(rules)} derivation rules, {supplied} relative defaults, {sections} sections named in the crates, "
          f"{described} descriptions in the JSON Schema")
    for text in errors:
        print(f"error: {text}")
    return 1 if errors else 0


if __name__ == "__main__":
    sys.exit(main())
