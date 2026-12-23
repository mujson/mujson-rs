"""Translates the route part of a MuJSON file to the input of the Lean model.

Written from the specification (core.md and choices.md) only; it shares no code with the
Rust implementation. It reads and orders the records and judges nothing: every rule on
routes is left to the model. `Outside` is raised for a file whose route records do not have
the shape the specification gives them, so that no description of a route exists.
"""
from fractions import Fraction
from math import lcm
import re


class Outside(Exception):
    pass


def need(condition, why):
    if not condition:
        raise Outside(why)


def nominal(time):
    """The nominal length of a time signature (core, Section 6.2); None in free time."""
    if time == "senza_misura":
        return None
    term = r"\d+(\+\d+)*/[1-9]\d*"
    need(isinstance(time, str) and re.fullmatch(rf"{term}(\+{term})*", time), f"time {time!r}")
    total = Fraction(0)
    for numerators, denominator in re.findall(r"([0-9+]+)/([0-9]+)", time):
        total += Fraction(4 * sum(int(n) for n in numerators.split("+") if n), int(denominator))
    return total


def rational(text):
    need(isinstance(text, str) and re.fullmatch(r"-?\d+(/-?\d+)?", text), f"rational {text!r}")
    a, _, b = text.partition("/")
    need(int(b or 1) != 0, "zero denominator")
    return Fraction(int(a), int(b or 1))


def highest_pass(document, first, last):
    """*M* of choices, Section 1.1 for the open repeat from measure `first` to `last`. A repeat is
    made of whole measures, so the measure of a cut settles whether the cut lies in it."""
    music = document["music"]
    names = {bar["id"]: m for m, bar in enumerate(music["measures"]) if "id" in bar}
    largest = 0

    def consider(row, m, default=0):
        nonlocal largest
        if not first <= m <= last:
            return
        if "of" in row and [names.get(name) for name in row["of"]] != [first, last]:
            return
        largest = max([largest, *row["times"]] if "times" in row else [largest, default])

    heads = {}

    def items(rows, m):
        for row in rows:
            if "tuplet" in row:
                items(row["items"], m)
            consider(row, m)
            for head in [row, *row.get("chord", [])]:
                if "id" in head:
                    heads[head["id"]] = m

    for m, bar in enumerate(music["measures"]):
        for rows in bar.get("voices", {}).values():
            items(rows, m)
        for table in bar.get("directions", {}).values():
            for row in table:
                consider(row, m)
    for row in music.get("spans", {}).get("hairpin", []):
        consider(row, names.get(row["from"].partition("@")[0], -1))
    for lines in document.get("lyrics", {}).values():
        rounds = {}
        for line in lines:
            group = line.get("language", "").lower()
            rounds[group] = rounds.get(group, 0) + 1
            for word in line["words"]:
                for syllable in word:
                    if syllable["note_id"] in heads:
                        consider(line, heads[syllable["note_id"]], rounds[group])
    return largest


def has_routes(document):
    routes = document.get("music", {}).get("routes", {})
    return any(routes.get(kind) for kind in ("repeat", "target", "jump"))


def translate(document):
    """The description of the routes, as lines without the `case` and `end` lines."""
    try:
        return describe(document)
    except (AttributeError, KeyError, TypeError, ValueError) as error:
        # a missing field or a value of another type
        raise Outside(f"{type(error).__name__} {error}") from error


def describe(document):
    music = document["music"]
    measures = music["measures"]
    names, lengths, meter = {}, [], None
    for m, bar in enumerate(measures):
        if "id" in bar:
            need(bar["id"] not in names, "duplicate measure name")
            names[bar["id"]] = m
        if "time" in bar:
            meter = nominal(bar["time"])
        length = rational(bar["length"]) if "length" in bar else meter
        need(length is not None, "a measure without a length")
        lengths.append(length)

    def measure(name):
        need(name in names, f"no measure {name!r}")
        return names[name]

    def cut(text):
        name, _, offset = text.partition("@")
        m = measure(name)
        return m, lengths[m] if offset == "end" else rational(offset or "0")

    def span(row):
        first, last = map(measure, row["measures"])
        need(first <= last, "a range that ends before it starts")  # core, Section 3.6
        return first, last

    def passes(times):
        need(isinstance(times, list) and all(type(n) is int and n >= 0 for n in times), "times")
        return ",".join(map(str, times)) or "-"

    routes = music.get("routes", {})
    repeats = []
    for row in routes.get("repeat", []):
        endings = []
        for ending in row.get("endings", []):
            need(("when" in ending) == (row.get("rounds") == "open"), "ending of another kind")
            selector = ending["when"] if "when" in ending else passes(ending["times"])
            endings.append((*span(ending), selector))
        endings.sort(key=lambda e: e[:2])
        first, last = span(row)
        rounds = row.get("rounds", "-")
        need(rounds in ("-", "optional", "open") or type(rounds) is int, "rounds")
        repeats.append((first, last, rounds, endings))
    repeats.sort(key=lambda r: r[:2])
    targets = [(row.get("id"), *cut(row["at"])) for row in routes.get("target", [])]
    targets.sort(key=lambda t: t[1:])
    jumps = []
    for row in routes.get("jump", []):
        to = row["to"]
        to = to if isinstance(to, str) else "=" + to["target"]
        jumps.append((*cut(row["at"]), to, passes(row.get("times", [1])),
                      int(row.get("optional", False)), int(row.get("replica") == "con")))
    jumps.sort(key=lambda j: j[:2])  # stable: jumps at one cut keep author order

    offsets = lengths + [t[2] for t in targets] + [j[1] for j in jumps]
    need(all(x >= 0 for x in offsets), "negative offset")
    unit = lcm(*(x.denominator for x in offsets))
    lines = [f"u {unit}", "m " + " ".join(str(int(x * unit)) for x in lengths)]
    for first, last, rounds, endings in repeats:
        most = highest_pass(document, first, last) if rounds == "open" else 0
        words = [f"{a}:{b}:{selector}" for a, b, selector in endings]
        lines.append(" ".join(["r", str(first), str(last), str(rounds), str(most), *words]))
    for name, m, x in targets:
        lines.append(f"t {'-' if name is None else '=' + name} {m} {int(x * unit)}")
    for m, x, to, times, optional, con in jumps:
        lines.append(f"j {m} {int(x * unit)} {to} {times} {optional} {con}")
    return lines
