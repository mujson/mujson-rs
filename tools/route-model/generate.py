"""Small MuJSON files with route records, valid and invalid.

`exhaustive()` yields every file of three families; `random_files(count, seed)` yields
random files that are larger and mix the records more. Everything outside the route
records is valid, so a refusal is about the routes: no note crosses a cut, and every
variable repeat has a sign.
"""
from itertools import product
import random


def document(lengths, repeats, targets, jumps, rows=()):
    """`rows`: (measure, times, of) of texts with passes."""
    measures = []
    for m, length in enumerate(lengths):
        bar = {"id": f"m{m}", "length": length}
        if m == 0:
            bar["time"] = "4/4"
        texts = [{"id": f"s{i}", "at": "0", "staff": "staff", "text": "sign"}
                 for i, r in enumerate(repeats)
                 if r.get("rounds") in ("optional", "open") and r["measures"][0] == f"m{m}"]
        for at, times, of in rows:
            if at == m:
                texts.append({"staff": "staff", "text": "x", "times": times}
                             | ({"of": of} if of else {}))
        if texts:
            bar["directions"] = {"text": texts}
        measures.append(bar)
    repeats = [r | {"signs": [f"s{i}"]} if r.get("rounds") in ("optional", "open") else r
               for i, r in enumerate(repeats)]
    routes = {"repeat": repeats, "target": targets, "jump": jumps}
    return {
        "format_version": 0, "derivation_rules": "standard/1",
        "music": {
            "parts": [{"staves": [{"id": "staff"}], "voices": []}],
            "measures": measures,
            "routes": {kind: table for kind, table in routes.items() if table},
        },
    }


def jump(at, to, times, kind=0):
    """`kind`: 0 plain, 1 optional, 2 replica con."""
    row = {"to": to if to in ("start", "end") else {"target": to}, "at": at, "text": "go"}
    if times != [1]:
        row["times"] = times
    if kind == 1:
        row["optional"] = True
    if kind == 2:
        row["replica"] = "con"
    return row


def rng(a, b):
    return [f"m{a}", f"m{b}"]


def ending(a, b, times):
    if isinstance(times, str):
        return {"measures": rng(a, b), "text": times, "when": times}
    return {"measures": rng(a, b), "times": times}


def repeats_of(n):
    """The repeats tried on `n` measures: every range with every number of rounds, and the
    splits of its end into two endings with valid and invalid passes."""
    for a in range(n):
        for b in range(a, n):
            for rounds in (None, 1, 3, "optional", "open"):
                row = {"measures": rng(a, b)}
                yield row if rounds is None else row | {"rounds": rounds}
            passes = [([1], [2]), ([2], [1]), ([1, 2], [3]), ([1], [3]), ([1], [1, 2])]
            for x in range(a, b):
                pair = lambda p: [ending(x, x, p[0]), ending(x + 1, b, p[1])]
                for p in passes:
                    yield {"measures": rng(a, b), "endings": pair(p)}
                for p in passes[:3]:
                    yield {"measures": rng(a, b), "rounds": "optional", "endings": pair(p)}
                for p in (("again", "exit"), ("exit", "again")):
                    yield {"measures": rng(a, b), "rounds": "open", "endings": pair(p)}


def cuts_of(n):
    return [f"m{m}{x}" for m in range(n) for x in ("", "@2", "@end")]


def jumps_of(n):
    for at in cuts_of(n):
        for to in ("start", "end", *cuts_of(n)):
            for times, kind in product(([1], [2], [1, 2]), (0, 1, 2)):
                yield at, to, times, kind


def with_jumps(n, repeats, rows):
    targets, jumps = {}, []
    for at, to, times, kind in rows:
        if to not in ("start", "end"):
            to = targets.setdefault(to, f"t{len(targets)}")
        jumps.append(jump(at, to, times, kind))
    table = [{"id": name, "at": at} for at, name in targets.items()]
    return document(["4"] * n, repeats, table, jumps)


def exhaustive():
    # at most one repeat and at most one jump on three measures
    for r in [None, *repeats_of(3)]:
        for j in [None, *jumps_of(3)]:
            if r or j:
                yield "one", with_jumps(3, [r] if r else [], [j] if j else [])
    # two repeats on four measures
    repeats = list(repeats_of(4))
    for i, r in enumerate(repeats):
        for q in repeats[i:]:
            yield "nest", with_jumps(4, [r, q], [])
    # two jumps, in both orders, on one measure
    for a, b in product(list(jumps_of(1)), repeat=2):
        yield "jumps", with_jumps(1, [], [a, b])


def random_repeat(rand, n):
    a = rand.randrange(n)
    b = min(n - 1, a + rand.choice((0, 0, 1, 1, 2, 3, 4)))
    row = {"measures": rng(a, b)}
    kind = rand.choice(("fixed", "fixed", "fixed", "optional", "open"))
    if b > a and rand.random() < 0.6 or rand.random() < 0.1:
        count = 2 if kind != "fixed" else rand.choice((1, 2, 2, 3, 4))
        starts = sorted(rand.sample(range(a, b + 1), min(count, b - a + 1)))
        ends = [x - 1 for x in starts[1:]] + [b]
        if rand.random() < 0.06:
            ends[rand.randrange(len(ends))] += rand.choice((-1, 1))
            ends = [min(n - 1, max(x, y)) for x, y in zip(starts, ends)]
        if kind == "open":
            selectors = ["again", "exit"][: len(starts)]
            if rand.random() < 0.05:
                selectors.reverse()
        else:
            top = max(len(starts), 2 if kind == "optional" else rand.choice((1, 2, 3, 4)))
            selectors = [[] for _ in starts]
            order = list(range(1, top + 1))
            if rand.random() < 0.3:
                rand.shuffle(order)
            for i, p in enumerate(order):
                selectors[i if i < len(starts) else rand.randrange(len(starts))].append(p)
            selectors = [sorted(s) for s in selectors]
            if rand.random() < 0.05:
                rand.choice(selectors).append(rand.randrange(1, 5))
        row["endings"] = [ending(x, y, s) for x, y, s in zip(starts, ends, selectors)]
        if rand.random() < 0.05:
            rand.shuffle(row["endings"])
        if kind == "fixed" and rand.random() < 0.1:
            row["rounds"] = rand.randrange(1, 5)
    elif kind == "fixed" and rand.random() < 0.5:
        row["rounds"] = rand.choice((1, 2, 3, 3, 4, 0))
    if kind != "fixed":
        row["rounds"] = kind
    return row


def random_files(count, seed):
    for i in range(count):
        rand = random.Random(f"{seed}/{i}")
        n = rand.randrange(1, 9)
        lengths = [rand.choice(("4", "4", "4", "2", "3", "5/2")) for _ in range(n)]
        cut = lambda: "m{}{}".format(
            rand.randrange(n), rand.choice(("", "", "@end", "@end", "@1", "@3/2", "@2", "@7/2")
                                           if rand.random() < 0.7 else ("", "@end")))
        tries = 1 if rand.random() < 0.2 else 30
        repeats = []
        for _ in range(rand.choice((0, 1, 1, 2, 2, 3, 4))):
            for _ in range(tries):  # mostly keep repeats that nest
                row = random_repeat(rand, n)
                a, b = (int(x[1:]) for x in row["measures"])
                ranges = [[int(x[1:]) for x in r["measures"]] for r in repeats]
                if all((b < c or d < a or a <= c and d <= b or c <= a and b <= d)
                       and [a, b] != [c, d] for c, d in ranges):
                    repeats.append(row)
                    break
        targets = [{"id": f"t{k}", "at": cut()} for k in range(rand.choice((0, 1, 1, 2, 3)))]
        if rand.random() < 0.02:
            targets.append({"at": cut()})
        if targets and rand.random() < 0.01:
            targets.append({"id": "t0", "at": cut()})
        jumps, last = [], None
        for _ in range(rand.choice((0, 1, 1, 2, 2, 3, 4))):
            at = last if last and rand.random() < 0.3 else cut()
            last = at
            to = rand.choice(["start", "end", *(t.get("id", "t0") for t in targets)] * 20 + ["t9"])
            times = sorted(rand.sample(range(1, 5), rand.choice((1, 1, 1, 2, 3))))
            if rand.random() < 0.01:
                times = rand.choice(([], [0], [1, 1]))
            jumps.append(jump(at, to, times, rand.choice((0, 0, 0, 1, 1, 2))))
        rows = [(m, sorted(rand.sample(range(1, 4), rand.choice((1, 2)))),
                 rand.choice(repeats)["measures"] if repeats and rand.random() < 0.3 else None)
                for m in range(n) if rand.random() < 0.15]
        rows = [(m, ts, of) for m, ts, of in rows
                if not of or int(of[0][1:]) <= m <= int(of[1][1:])]
        yield "random", document(lengths, repeats, targets, jumps, rows)
