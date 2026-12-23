#!/usr/bin/env python3
"""Compares the Lean model of the routes with mujson-core. See README.md."""
import argparse
from collections import Counter
from concurrent.futures import ThreadPoolExecutor
import gzip
import json
from pathlib import Path
import subprocess
import sys

sys.dont_write_bytecode = True
from generate import exhaustive, random_files
from translate import Outside, has_routes, translate

ROOT = Path(__file__).resolve().parents[2]
FORMAL = ROOT / "spec/formal"

# The refusals of the reference that concern the rules of the model.
ROUTE_CODES = {
    "CHOICE_CROSSES_ROUTE", "COMPETING_OPTIONAL_CUT", "EMPTY_LOOP_BODY", "INVALID_CHOICE",
    "INVALID_ROUTE", "INVALID_REPEAT", "INVALID_ROUTE_ENDING", "NESTED_OPEN_REPEAT",
    "OPEN_REPEAT_NAVIGATION",
}


def built():
    """The programs of the reference (the example `routes` of mujson-core) and of the model."""
    words = ["cargo", "build", "--locked", "--release", "-p", "mujson-core", "--example", "routes", "--message-format=json"]
    done = subprocess.run(words, cwd=ROOT, check=True, stdout=subprocess.PIPE)
    rows = map(json.loads, done.stdout.splitlines())
    subprocess.run(["lake", "build", "route-model"], cwd=FORMAL, check=True)
    return next(row["executable"] for row in rows if row.get("executable")), FORMAL / ".lake/build/bin/route-model"


def written_files(directory, skipped):
    """The files of a directory that have route records."""
    for path in sorted(directory.rglob("*.mujson")):
        data = path.read_bytes()
        try:
            routed = has_routes(json.loads(data))
        except (ValueError, AttributeError):
            routed = False
        if routed:
            yield directory.name, str(path), data
        else:
            skipped[directory.name] += 1


def generated_files(args):
    for group, document in (*exhaustive(), *random_files(args.random, args.seed)):
        yield group, "", json.dumps(document, separators=(",", ":")).encode()


def blocks(text):
    """The output of a program by case: (verdict, rows)."""
    result = {}
    for line in text.decode().splitlines():
        name, rest = line.split(" ", 1)
        if rest.startswith("| "):
            result[name][1].append(rest[2:])
        else:
            result[name] = (rest, [])
    return result


# The reference checks at most this many readings (choices, Section 1.2). The model has no such
# bound; a description beyond it is not given to the model program.
MOST_READINGS = 4096


def readings_of(lines):
    """The number of combinations of route choices."""
    count = 1
    for words in map(str.split, lines):
        if words[0] == "r" and words[3] == "open":
            count *= int(words[4]) + 3
        elif words[0] == "r" and words[3] == "optional" or words[0] == "j" and words[5] == "1":
            count *= 2
    return count


def unmodelled_choice(document):
    """Whether a choice point breaks a rule on printed signs or texts (core, Section 11.3 and
    choices, Sections 2.3 and 2.4). The model leaves these out; the reference reports them with INVALID_CHOICE."""
    routes = document["music"].get("routes", {})
    signs = [row.get("signs", []) for row in routes.get("repeat", [])
             if row.get("rounds") in ("optional", "open")]
    texts = [row.get("text") for row in routes.get("jump", []) if row.get("optional")]
    return any(not names or len(set(names)) < len(names) for names in signs) or not all(texts)


def compare(args, reference, model, batch):
    """Runs both programs on a batch of (name, group, origin, bytes)."""
    requests, descriptions, outside = [], [], {}
    for name, _, _, data in batch:
        requests.append(f"{len(data)} {name}\n".encode() + data)
        try:
            lines = translate(json.loads(data))
            if readings_of(lines) > MOST_READINGS:
                outside[name] = f"{readings_of(lines)} readings"
                continue
            descriptions.append("\n".join([f"case {name}", *lines, "end\n"]))
        except Outside as why:
            outside[name] = str(why)
    observed = blocks(subprocess.run(
        [reference], input=b"".join(requests), check=True, stdout=subprocess.PIPE).stdout)
    modelled = blocks(subprocess.run(
        [model], input="".join(descriptions).encode(), check=True, stdout=subprocess.PIPE).stdout)
    rows = []
    for name, group, origin, data in batch:
        verdict, readings = observed[name]
        row = {"id": name, "group": group, "origin": origin, "reference": verdict}
        codes = set(verdict.split()[1].split(",")) if verdict.startswith("refused") else set()
        if name in outside:
            row["model"] = "outside: " + outside[name]
            if "RESOURCE_LIMIT" in codes:
                row["class"] = "reference capacity"
            else:
                row["class"] = "no description" if codes else "DIFFERENCE"
        else:
            row["model"], expected = modelled[name]
            row["readings"] = len(expected)
            row["visits"] = sum(r.count(" V") for r in expected)
            if not codes:
                same = row["model"] == verdict and expected == readings
                row["class"] = "same readings" if same else "DIFFERENCE"
                if not same:
                    row["different"] = [[a, b] for a, b in zip(expected, readings) if a != b][:3]
            elif "RESOURCE_LIMIT" in codes:
                row["class"] = "reference capacity"
            elif row["model"].startswith("refused"):
                row["class"] = "both refuse"
            else:
                routes = codes & ROUTE_CODES
                if routes == {"INVALID_CHOICE"} and unmodelled_choice(json.loads(data)):
                    routes = None
                row["class"] = "DIFFERENCE" if routes else "refused outside routes"
        if row["class"] == "DIFFERENCE" or args.keep:
            (args.out / "differences" / f"{name}.mujson").write_bytes(data)
        rows.append(row)
    return rows


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--files", type=Path, action="append", default=[], metavar="DIRECTORY",
                        help="also the scores in this directory")
    parser.add_argument("--out", type=Path, default=ROOT / "target/route-model")
    parser.add_argument("--random", type=int, default=100_000)
    parser.add_argument("--seed", default="routes")
    parser.add_argument("--jobs", type=int, default=4)
    parser.add_argument("--keep", action="store_true", help="keep every compared file")
    args = parser.parse_args()
    (args.out / "differences").mkdir(parents=True, exist_ok=True)
    for stale in (args.out / "differences").iterdir():
        stale.unlink()
    reference, model = built()

    skipped = Counter()

    def files():
        for directory in args.files:
            yield from written_files(directory, skipped)
        yield from generated_files(args)

    def batches():
        batch, size = [], 0
        for i, (group, origin, data) in enumerate(files()):
            batch.append((f"{group}-{i}", group, origin, data))
            size += len(data)
            if len(batch) == 2000 or size > 20_000_000:
                yield batch
                batch, size = [], 0
        if batch:
            yield batch

    classes, reasons, totals = {}, Counter(), Counter()
    with ThreadPoolExecutor(args.jobs) as pool, gzip.open(args.out / "rows.jsonl.gz", "wt") as stream:
        for rows in pool.map(lambda batch: compare(args, reference, model, batch), batches()):
            for row in rows:
                stream.write(json.dumps(row, ensure_ascii=False) + "\n")
                classes.setdefault(row["group"], Counter())[row["class"]] += 1
                if row["reference"].startswith("refused"):
                    reasons[f'{row["model"].split(":")[0]} / {row["reference"]}'] += 1
                elif row["class"] == "same readings":
                    totals["readings"] += row["readings"]
                    totals["visits"] += row["visits"]
                if row["class"] == "DIFFERENCE":
                    print(json.dumps(row, ensure_ascii=False)[:600])
    summary = {"classes": classes, "without route records": skipped, "compared": totals,
               "refusals (model / reference)": dict(reasons.most_common())}
    (args.out / "summary.json").write_text(json.dumps(summary, indent=2) + "\n")
    print(json.dumps({"classes": classes, "compared": totals}, indent=2))
    sys.exit(any(c["DIFFERENCE"] for c in classes.values()))


if __name__ == "__main__":
    main()
