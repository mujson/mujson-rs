#!/usr/bin/env python3
"""Writes spec/tests from the cases of this directory and the reference. See README.md."""
import argparse
import json
from pathlib import Path
import re
import shutil
import subprocess
import sys
import tempfile

sys.dont_write_bytecode = True
HERE = Path(__file__).resolve().parent
ROOT = HERE.parents[1]
import layout
import notation
from run import agree
import second

SECTIONS = {code: re.findall(r"(core|presentation|canonical|choices) ([\d., ]+)", text) for code, text in re.findall(
    r"^\| `(\w+)` \| error.*\| ([^|]+) \|$", (ROOT / "crates/mujson-core/CODES.md").read_text(), re.M)}


def built():
    """The reference: the example `conformance` of mujson-core, built from this tree."""
    done = subprocess.run(["cargo", "build", "--locked", "--release", "-p", "mujson-core", "--example", "conformance", "--message-format=json"],
                          cwd=ROOT, check=True, stdout=subprocess.PIPE)
    return next(row["executable"] for row in map(json.loads, done.stdout.splitlines()) if row.get("executable"))


class Reference:
    def __init__(self, program):
        self.program = program

    def ask(self, command, files):
        """One answer for each of the files, given as bytes."""
        with tempfile.TemporaryDirectory() as folder:
            for i, data in enumerate(files):
                Path(folder, str(i)).write_bytes(data)
            out = subprocess.run([self.program, command], input="".join(f"{folder}/{i}\n" for i in range(len(files))).encode(), check=True, stdout=subprocess.PIPE)
        return [json.loads(line) for line in out.stdout.decode().split("\n")[:-1]]


def allowed(code, document, section):
    return any(document == name and section in re.findall(r"[\d.]+", numbers) for name, numbers in SECTIONS.get(code, []))


def refusals(reference, document, module, problems):
    """The cases of one document: (name, broken bytes, entry of the index, corrected bytes or None)."""
    cases = [case | {"document": layout.ordered(case["document"])} for case in module.CASES]
    texts = module.BYTES
    valid = [layout.write(case["document"]).encode() for case in cases + texts]
    written = reference.ask("write", valid)
    broken = [layout.write(notation.patched(case["document"], case["patch"])).encode() for case in cases] + [case["change"](data) for case, data in zip(texts, valid[len(cases):])]
    answers = reference.ask("check", broken)
    names, single = set(), []
    for case, before, after, bad, answer in zip(cases + texts, valid, written, broken, answers):
        name = f"{document}-{case['section']}-{case['subject']}"
        say = lambda text: problems.append(f"{name}: {text}")
        if name in names:
            say("the name occurs twice")
        names.add(name)
        if after["verdict"] != "accept":
            say(f"the corrected file is refused: {after['reasons']}")
            continue
        if after["canonical"].encode() != before and not case.get("free"):
            say("the corrected file is not canonical")
        if case.get("disputed"):
            say("disputed: the reference accepts it" if answer["verdict"] == "accept" else "no longer disputed")
            continue
        if answer["verdict"] != "refuse":
            say(f"the file is not refused: {answer['verdict']} {answer.get('reasons', '')}")
            continue
        reasons = answer["reasons"]
        codes = {row["code"] for row in reasons}
        if case["code"] and not codes <= set(case["code"].split()) or not all(allowed(c, document, case["section"]) for c in codes):
            say(f"it breaks another rule, or more than one: {[(r['code'], r['at'], r['message'][:60]) for r in reasons]}")
        if (len(reasons) > 1) != ("reasons" in case):
            say(f"{len(reasons)} reasons; a case with several says in `reasons` why they are one breach: {[(r['code'], r['at']) for r in reasons]}")
        at = case["at"] if case["at"] is not None else case["patch"][0]["path"] if case.get("patch") else ""
        if at.endswith("/-"):
            path = notation.keys(at)[:-1]
            row = case["document"]
            for key in path:
                row = row[int(key)] if isinstance(row, list) else row[key]
            at = notation.pointer([*path, len(row)])
        places = [at, *case.get("also_at", ())]
        if not any(agree(place, row["at"]) for place in places for row in reasons):
            say(f"the reference points at {', '.join(r['at'] for r in reasons)}; the breach is at {at}")
        finder = case.get("finder", "content reader" if document == "core" and not at.startswith("/appearance") else "checker")
        entry = {"file": f"{name}.mujson", "document": f"{document}.md", "section": case["section"], "rule": case["rule"], "at": at}
        entry |= {key: case[key] for key in ("also_at", "breaks_too") if key in case} | {"finder": finder}
        if "patch" in case:
            patch = notation.inverse(case["document"], case["patch"])
            assert notation.patched(notation.patched(case["document"], case["patch"]), patch) == case["document"], name
            patch = entry["correction"] = shortest(reference, notation.patched(case["document"], case["patch"]), patch)
            if "breaks_too" not in case:
                single.append((name, notation.patched(case["document"], case["patch"]), case["document"], reasons))
        yield name, bad, entry, None if "patch" in case else before
    second_breaches(reference, single, problems)


def second_breaches(reference, single, problems):
    """Whether a file seems to break a second rule. See second.py."""
    found = {}
    for name, step, new in second.search(reference, single):
        found.setdefault(name, f"{step['op']} {step['path']} {step['value'] or ''}-> {new[0]['code']} {new[0]['at']}: {new[0]['message']}")
    for name, what in found.items():
        if name not in second.REVIEWED:
            problems.append(f"{name}: perhaps a second breach: {what}")
    problems += [f"{name}: reviewed, but nothing is found any more" for name in second.REVIEWED if name not in found and name.split("-")[0] == single[0][0].split("-")[0]]


def shortest(reference, broken, patch):
    """The correction without the steps that it does not need."""
    for step in list(patch) if len(patch) > 1 else ():
        rest = [other for other in patch if other is not step]
        try:
            corrected = notation.patched(broken, rest)
        except (LookupError, TypeError, ValueError):
            continue
        if reference.ask("check", [layout.write(layout.ordered(corrected)).encode()])[0]["verdict"] == "accept":
            patch = rest
    return patch


# --- writing ---------------------------------------------------------------------------------


class Suite:
    def __init__(self, out):
        self.out, self.counts, self.problems = out, {}, []

    def write(self, name, data):
        path = self.out / name
        path.parent.mkdir(parents=True, exist_ok=True)
        path.write_bytes(data if isinstance(data, bytes) else data.encode())

    def index(self, directory, about, entries, **more):
        rows = ",\n".join("    " + json.dumps(entry, ensure_ascii=False) for entry in entries)
        extra = "".join(f',\n  {json.dumps(k)}: [\n' + ",\n".join("    " + json.dumps(r, ensure_ascii=False) for r in v) + "\n  ]" for k, v in more.items())
        self.write(f"{directory}/index.json", f'{{\n  "about": {json.dumps(about, ensure_ascii=False)},\n  "tests": [\n{rows}\n  ]{extra}\n}}\n')
        self.counts[directory] = len(entries)


def listed(value):
    """JSON with one entry of the outer lists on a line."""
    def row(v):
        return json.dumps(v, ensure_ascii=False)
    lines = []
    for key, inner in value.items():
        if isinstance(inner, list) and inner and isinstance(inner[0], (dict, list)):
            lines.append(f"  {row(key)}: [\n" + ",\n".join(f"    {row(v)}" for v in inner) + "\n  ]")
        else:
            lines.append(f"  {row(key)}: {row(inner)}")
    return "{\n" + ",\n".join(lines) + "\n}\n"


def refuse(suite, reference):
    import refuse_annexes
    import refuse_core
    entries, without = [], []
    for name, module in (("core", refuse_core), ("presentation", refuse_annexes.presentation), ("choices", refuse_annexes.choices), ("canonical", refuse_annexes.canonical)):
        for case, bad, entry, twin in refusals(reference, name, module, suite.problems):
            suite.write(f"refuse/{case}.mujson", bad)
            if twin:
                suite.write(f"refuse/{case}.corrected.mujson", twin)
                entry["corrected"] = f"{case}.corrected.mujson"
            entries.append(entry)
        without += [{"document": f"{name}.md"} | row for row in module.WITHOUT]
    order = {"core.md": 0, "presentation.md": 1, "choices.md": 2, "canonical.md": 3}
    entries.sort(key=lambda e: (order[e["document"]], [int(n) for n in e["section"].split(".")], e["file"]))
    suite.index("refuse", "Files that break exactly one rule of the specification. README.md describes the fields.", entries, without_a_file=without)


def accepted(suite, reference, cases, command):
    """(case, canonical bytes, answer of a command) for accepted cases."""
    texts = [layout.write(case["document"]).encode() for case in cases]
    for case, text, answer, written in zip(cases, texts, reference.ask(command, texts), reference.ask("write", texts)):
        if answer["verdict"] != "accept":
            suite.problems.append(f"{case['subject']}: refused: {answer.get('reasons')}")
            continue
        if written["canonical"].encode() != text and not case.get("free"):
            suite.problems.append(f"{case['subject']}: not canonical")
        yield case, text, answer


def content(suite, reference):
    import content_cases
    entries = []
    for case, text, answer in accepted(suite, reference, content_cases.CASES, "read"):
        name = case["subject"]
        suite.write(f"content/{name}.mujson", text)
        suite.write(f"content/{name}.expected.json", listed(answer))
        entries.append({"file": f"{name}.mujson", "expected": f"{name}.expected.json", "sections": [f"core {s}" for s in case["sections"]], "shows": case["shows"]})
    for name, sections in content_cases.EXAMPLES.items():
        path = ROOT / f"spec/spec/examples/{name}.mujson"
        if reference.ask("read", [path.read_bytes()])[0] != json.loads(path.with_suffix(".expected.json").read_bytes()):
            suite.problems.append(f"{path.name}: the expected values of the specification are not those of the reference")
        title = json.loads(path.read_bytes()).get("metadata", {}).get("title", name)
        entries.append({"file": f"../../spec/examples/{name}.mujson", "expected": f"../../spec/examples/{name}.expected.json", "sections": [f"core {s}" for s in sections.split()], "shows": f"Worked example of the specification: {title}."})
    suite.index("content", "Accepted files with what a content reader finds in them. README.md describes the expected values.", entries)


def presentation(suite, reference):
    import presentation_cases
    entries = []
    for case, text, answer in accepted(suite, reference, presentation_cases.CASES, "derive"):
        name, rule = case["subject"], case["rule"]
        if case.get("disputed"):
            suite.problems.append(f"presentation {name}: disputed: {case['disputed']}")
            continue
        suite.write(f"presentation/{name}.mujson", text)
        values = sorted(answer["rules"][rule], key=lambda row: json.dumps([row["at"], row.get("part")]))
        if not values:
            suite.problems.append(f"{name}: no values")
        suite.write(f"presentation/{name}.expected.json", listed({"rule": rule, "values": values}))
        entries.append({"file": f"{name}.mujson", "expected": f"{name}.expected.json", "rule": rule, "shows": case["shows"]})
    rules = set(re.findall(r"^\| `([\w.]+)` \|", (ROOT / "spec/spec/presentation.md").read_text().split("<!-- rules -->")[1], re.M))
    if rules != {case["rule"] for case in presentation_cases.CASES}:
        suite.problems.append(f"presentation: rules without a file or unknown: {rules ^ {case['rule'] for case in presentation_cases.CASES}}")
    suite.index("presentation", "Accepted files with the values of one presentation rule. The values are those of the reference implementation; no second implementation has confirmed them yet.", entries)


def findings(suite, reference):
    import findings_cases
    entries = []
    for case, text, answer in accepted(suite, reference, findings_cases.CASES, "check"):
        name, wanted = case["subject"], case["findings"]
        found = [next((w["at"] for w in wanted if w["kind"] == f["kind"] and (f["at"] + "/").startswith(w["at"] + "/")), None) for f in answer["findings"]]
        if sorted(map(str, found)) != sorted(w["at"] for w in wanted):
            suite.problems.append(f"{name}: the reference finds {answer['findings']}")
        suite.write(f"findings/{name}.mujson", text)
        entries.append({"file": f"{name}.mujson", "shows": case["shows"], "findings": wanted})
    suite.index("findings", "Accepted files and the findings about their content (canonical.md, Section 5.2): `at` is the record.", entries)


def slug(name):
    return re.sub(r"[^a-z0-9]+", "-", name.lower()).strip("-")


def canonical(suite, reference):
    import canonical_pairs
    pairs = []  # (subject, section, does, bytes as written)
    cases = canonical_pairs.CASES
    first = reference.ask("write", [layout.write(case["document"]).encode() for case in cases])
    for case, answer in zip(cases, first):
        if answer["verdict"] != "accept":
            suite.problems.append(f"canonical {case['subject']}: refused: {answer['reasons']}")
            continue
        text = case["change"](answer["canonical"]) if case["change"] else plain(case["document"])
        pairs.append((f"{case['section']}-{case['subject']}", case["section"], case["does"], text.encode()))
    objects = {}  # of a file for the table of keys: where its rows are found
    for row in json.loads((HERE / "cut.json").read_text()):
        document, title = row["document"], slug(row["name"])
        if row["table"] == "keys":
            title = f"{title.removeprefix('style-')}-with-appearance" if title.startswith("style-") else {"extra": "a-turn"}.get(title, title)
            pairs.append((f"6-keys-{title}", "6", "The keys of every object stand in the order of the table; `objects` says which rows of the table the file has.", plain(backwards(document)).encode()))
            objects[f"6-keys-{title}"] = rows_of(document)
            continue
        *path, last = notation.keys(row["path"])
        above = document
        for key in path:
            above = above[int(key)] if isinstance(above, list) else above[key]
        above[last] = [*above[last][:-2], above[last][-1], above[last][-2]]
        pairs.append((f"3-order-{title}", "3", f"The rows of `{row['name'].replace('`', '')}` are sorted.", plain(document).encode()))
    entries, names = [], set()
    answers = reference.ask("write", [data for *_, data in pairs])
    again = reference.ask("write", [a.get("canonical", "").encode() for a in answers])
    for (name, section, does, data), answer, second in zip(pairs, answers, again):
        if answer["verdict"] != "accept":
            suite.problems.append(f"canonical {name}: refused: {answer['reasons']}")
            continue
        result = answer["canonical"].encode()
        if second.get("canonical", "").encode() != result:
            suite.problems.append(f"canonical {name}: writing twice changes the file")
        if (result == data) != name.endswith("canonical-file"):
            suite.problems.append(f"canonical {name}: the file is {'already' if result == data else 'not'} canonical")
        if name in names:
            suite.problems.append(f"canonical {name}: twice")
        names.add(name)
        suite.write(f"canonical/{name}.mujson", data)
        suite.write(f"canonical/{name}.canonical.mujson", result)
        entries.append({"file": f"{name}.mujson", "canonical": f"{name}.canonical.mujson", "section": section, "does": does} | ({"objects": objects[name]} if name in objects else {}))
    entries.sort(key=lambda e: ([int(n) for n in e["section"].split(".")], e["file"]))
    covered(suite, [json.loads((suite.out / f"canonical/{e['file']}").read_bytes()) for e in entries if e["section"] == "6"])
    suite.index("canonical", "Pairs of an accepted file and its canonical form, byte for byte. Reading the canonical file and writing it again gives the same bytes.", entries)


def backwards(value):
    """The document with the keys of every object in the opposite order."""
    if isinstance(value, dict):
        return {key: backwards(inner) for key, inner in reversed(value.items())}
    return [backwards(inner) for inner in value] if isinstance(value, list) else value


def rows_of(document):
    """The rows of the table of keys that a document has, with places that together have all its keys of the row."""
    import forms
    found = {}
    for path, value in forms.walk(document):
        name = forms.object_of(path, value) if isinstance(value, dict) else None
        if name and len(value) > 1:
            found.setdefault(name.replace("`", ""), []).append((path, set(value)))
    result = []
    for name, places in found.items():
        missing, at = set().union(*(keys for _, keys in places)), []
        while missing:
            path, keys = max(places, key=lambda place: len(place[1] & missing))
            at.append(notation.pointer(path))
            missing -= keys
        result.append({"object": name, "at": at})
    return result


def covered(suite, documents):
    """Every key of the table in canonical.md, Section 6 stands in one of the files for that table."""
    import forms
    single = {name for name, (_, keys, _) in forms.order().items() if len(keys) == 1}
    missing = {pair for pair in forms.wanted() - set().union(*map(forms.used, documents)) if pair[0] not in single and pair[1]}
    if missing := missing - {("`time_form.form` objects", k) for k in ("symbol", "text", "interchangeable")}:
        suite.problems.append(f"canonical: no file for {sorted(missing)}")


def plain(document):
    """The usual layout of a program that knows nothing of the format: two spaces, one value a line."""
    text = json.dumps(marked(document), ensure_ascii=False, indent=2) + "\n"
    return re.sub(r'"\\u0000([^"]*)"', r"\1", text)


def marked(value):
    if isinstance(value, dict):
        return {k: marked(v) for k, v in value.items()}
    if isinstance(value, list):
        return [marked(v) for v in value]
    return f"\x00{value}" if isinstance(value, notation.Digits) else value


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--reference", metavar="PROGRAM", help="another build of the example `conformance` of mujson-core")
    parser.add_argument("--out", type=Path, default=ROOT / "spec/tests")
    args = parser.parse_args()
    reference = Reference(args.reference or built())
    with tempfile.TemporaryDirectory() as new:
        write(reference, Path(new), args.out)


def write(reference, new, out):
    """Makes the suite in the directory `new`, and copies it to `out` when it has no problem."""
    suite = Suite(new)
    for part in (refuse, canonical, content, presentation, findings):
        part(suite, reference)
    size = sum(path.stat().st_size for path in new.rglob("*") if path.is_file())
    print(json.dumps(suite.counts), f"{size / 1e6:.2f} MB")
    disputes = [p for p in suite.problems if "disputed" in p]
    for problem in suite.problems:
        print("PROBLEM:" if problem not in disputes else "disputed:", problem)
    if len(suite.problems) > len(disputes):
        sys.exit("nothing was written to spec/tests")
    for part in suite.counts:
        shutil.rmtree(out / part, ignore_errors=True)
        shutil.copytree(new / part, out / part)


if __name__ == "__main__":
    main()
