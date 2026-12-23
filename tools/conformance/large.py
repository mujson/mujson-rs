"""A score of 400 measures with many kinds of records, for what small files cannot show: names and measures whose
order is not the order of their digits, long readings, many passes, and speed."""
from notation import *

MEASURES = 400
VERSE = "la li lu le lo".split()


def eight(first):
    """Eight measures, with the names of their notes from the number of the first one."""
    a, b, c, d, e, f, g, h = (first + i for i in range(8))
    n = lambda measure, name: f"n{measure}{name}"
    upper = [
        f"{n(a, 'a')}=C5/4. {n(a, 'b')}=D5/8 {n(a, 'c')}=E5/2",
        f"{n(b, 'a')}=E5/4 {n(b, 'b')}=F#5/4 r/4 {n(b, 'c')}=G5/4",
        [note(f"{n(c, 'a')}=G5/2", graces=items("A5/16 B5/16"), marks=["trill"]), f"({n(c, 'b')}=E5,{n(c, 'c')}=C6)/2"],
        [tuplet("3:2", f"{n(d, 'a')}=C5/8 D5/8 E5/8"), tuplet("3:2", ["F5/8", tuplet("3:2", "G5/16 A5/16 B5/16"), "C6/8"]), f"{n(d, 'b')}=D5/2"],
        [f"{n(e, 'a')}=D5/2", note(f"{n(e, 'b')}=E5/4", times=[1]), note(f"{n(e, 'c')}=F5/4", times=[2])],
        f"{n(f, 'a')}=G5/1",
        f"{n(g, 'a')}=F5/1",
        ["_1", note(f"{n(h, 'a')}=B4/4", cue=True), f"{n(h, 'b')}=C5/2"],
    ]
    lower = ["C3/1", f"{n(b, 'l')}=G2/2 {n(b, 'm')}=G3/2", "r/measure", f"{n(d, 'l')}=C3/4 D3/4 {n(d, 'm')}=C3/4 E3/4", "G2/2. r/4", "C3/1", "C3/1", "r/2 G2/2"]
    bars = [{"id": f"m{first + i}", "voices": {"v": items(v), "w": items(w)}} for i, (v, w) in enumerate(zip(upper, lower))]
    bars[0]["directions"] = {"dynamic": [{"id": f"d{a}", "value": "p"}, {"at": "2", "value": "mf"}], "text": [text(f"t{a}", at="1", words="*dolce*")]}
    bars[1]["directions"] = {"harmony": [{"staff": "s", "value": "C"}, {"at": "2", "staff": "s", "value": "G7/B"}]}
    bars[3]["directions"] = {"dynamic": [{"scope": "w", "at": "2", "value": "f", "times": [2]}]}
    bars[7]["directions"] = {"tempo": [{"bpm": 60 + first % 50}]}
    bars[2]["context"] = {"key": [{"key": ["F#"] if first % 16 == 1 else []}]}
    bars[6]["context"] = {"clef": [{"name": "treble" if first % 16 == 1 else "alto", "staff": "t"}]}
    spans = {
        "tie": [{"from": n(d, "l"), "to": n(d, "m")}, {"from": n(e, "c"), "to": n(g, "a")}],
        "slur": [{"from": n(a, "a"), "to": n(b, "a")}, {"from": n(a, "b"), "to": n(a, "c")}],
        "tremolo": [{"from": n(b, "l"), "to": n(b, "m"), "slashes": 3}],
        "hairpin": [{"from": f"m{a}@2", "to": f"m{b}@3", "kind": "crescendo"}],
        "pedal": [{"from": f"m{f}", "to": f"m{h}", "kind": "damper", "part": "p"}],
    }
    repeat = {"measures": [f"m{a}", f"m{g}"], "endings": [{"measures": [f"m{f}", f"m{f}"], "times": [1]}, {"measures": [f"m{g}", f"m{g}"], "times": [2]}]}
    sung = [n(a, "a"), n(a, "b"), n(b, "a"), n(c, "a"), n(e, "a")]
    return bars, spans, repeat, [[f"{name}:{word}" for name, word in zip(sung, VERSE)], [f"{name}:{word}" for name, word in zip(sung, reversed(VERSE))]]


def large():
    bars, spans, repeats, lines = [], {}, [], [[], []]
    for first in range(1, MEASURES, 8):
        block, tables, repeat, verses = eight(first)
        bars += block
        repeats.append(repeat)
        for name, rows in tables.items():
            spans.setdefault(name, []).extend(rows)
        for line, words_ in zip(lines, verses):
            line += words_
    bars[0]["context"] = {"clef": [{"name": "treble", "staff": "s"}, {"name": "bass", "staff": "t"}]}
    return score(bars, parts=PIANO, metadata={"title": "A long score"}, lyrics={"p": [words(*line) for line in lines]}, repeat=repeats,
                 target=[{"id": "sign", "at": "m9", "text": "${segno}"}, {"id": "coda", "at": f"m{MEASURES}", "text": "${coda}"}],
                 jump=[{"to": {"target": "coda"}, "at": "m16@end", "text": "To Coda", "times": [2]}, {"to": {"target": "sign"}, "at": f"m{MEASURES - 1}@end", "text": "D.S. al Coda"}], **spans)
