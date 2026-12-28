"""A short notation for small scores, so that a case fits on a few lines.

`items("a=C4/4 D4/8. r/8 (b=E4,G4)/2 _1/2")`: notes, rests, chords and spaces of a voice; `name=` gives a name,
dots stand after the value, `E4~1` is played on string 1, `r` is a rest, a word such as `snare` an instrument of `DRUMS`, `_` a space with its length. `bar(v="...")` is a
measure, `score(bars)` a document; measures are named m1, m2 ... in order."""
from pathlib import Path
import re
import sys

sys.path.insert(1, str(Path(__file__).resolve().parents[2] / "spec/tests"))
from run import keys, patched

HEAD = re.compile(r"(?:([\w.]+)=)?(r|[A-G][#b]*-?\d*|[a-z]{2,})(?:~(\d+))?")


def head(text, **fields):
    name, pitch, string = HEAD.fullmatch(text).groups()
    return ({"id": name} if name else {}) | {"note": "rest" if pitch == "r" else pitch} | ({"string": int(string)} if string else {}) | fields


def item(token):
    if token.startswith("_"):
        return {"space": token[1:]}
    what, _, value = token.rpartition("/")
    kind = {"type": value.rstrip(".")} | ({"dots": value.count(".")} if "." in value else {})
    if what.startswith("("):
        return kind | {"chord": [head(part) for part in what[1:-1].split(",")]}
    row = head(what)
    return row | kind


def items(text):
    """The items of a voice; what is not a string is left as it is."""
    return [item(token) for token in text.split()] if isinstance(text, str) else [x for part in text for x in (items(part) if isinstance(part, str) else [part])]


def note(text, **fields):
    return item(text) | fields


def tuplet(ratio, content):
    return {"tuplet": ratio, "items": items(content)}


def bar(_voices=None, *, v=None, w=None, x=None, **fields):
    voices = {k: items(t) for k, t in ({"v": v, "w": w, "x": x} | (_voices or {})).items() if t is not None}
    return fields | ({"voices": voices} if voices else {})


def part(own="p", staves=("s",), voices=(("v", "s"),), **fields):
    return {"id": own, "staves": [{"id": s} for s in staves], "voices": [{"id": v, "staff": s} for v, s in voices]} | fields


ONE = part()
TWO = part(voices=(("v", "s"), ("w", "s")))
PIANO = part(staves=("s", "t"), voices=(("v", "s"), ("w", "t")))
PERCUSSION = {"context": {"clef": [{"name": "percussion", "staff": "s"}]}}
DRUMS = part(instruments=[{"id": "kick", "position": 1}, {"id": "snare", "position": 5}, {"id": "hihat", "name": "Closed Hi-Hat", "position": 9, "notehead": "x"}])
STRINGS = ["E4", "B3", "G3", "D3", "A2", "E2"]
SECOND = part("q", staves=("u",), voices=(("x", "u"),))


def tablature(*staves, voices=(("v", "s"),), **fields):
    """A guitar whose staff `s` is a tablature; or with other staves, `t` is a tablature that shows `s`."""
    result = part(staves=staves or ("s",), voices=voices)
    result["staves"][-1]["tablature"] = {"strings": STRINGS} | ({"shows": "s"} if staves else {}) | fields
    return result


def ossia(kind, *, voices=(("v", "s"),), staves=("s",), member=("o", "s"), ossia_voice="x", **fields):
    """A part with one ossia, its staff `o` and its voice `x`."""
    return part(staves=staves, voices=(*voices, (ossia_voice, member[0])), ossia=[{"id": "os", "kind": kind, "staves": [{"id": member[0], "host": member[1]}]} | fields])


def score(bars, parts=ONE, time="4/4", appearance=None, lyrics=None, metadata=None, page_texts=None, rules="standard/1", **music):
    """`music` holds spans, routes and omissions; spans and routes may be given by the name of their table."""
    parts = parts if isinstance(parts, list) else [parts]
    bars = [{"id": f"m{i}"} | b for i, b in enumerate(bars, 1)]
    bars[0] = {"id": bars[0]["id"], "time": time} | bars[0]
    spans = {k: music.pop(k) for k in list(music) if k in SPANS}
    routes = {k: music.pop(k) for k in list(music) if k in ("repeat", "target", "jump")}
    music = music | ({"spans": spans} if spans else {}) | ({"routes": routes} if routes else {})
    top = {"metadata": metadata, "page_texts": page_texts, "appearance": appearance, "lyrics": lyrics}
    return {"format_version": 0, "derivation_rules": rules, "music": {"parts": parts, "measures": bars} | music} | {k: v for k, v in top.items() if v is not None}


SPANS = "tie slur glissando slide hammer_on pull_off voice_leading arpeggio non_arpeggiate tremolo hairpin pedal octave_line line".split()


def words(*syllables, times=None, language=None, of=None):
    """A lyric line of one-syllable words: `"a:Ah"`; a `_` at the end draws an extender; a list is one word."""
    def syllable(text):
        name, _, sung = text.partition(":")
        return {"note_id": name} | ({"extender": True} if sung.endswith("_") else {}) | {"text": sung.rstrip("_")}
    line = {"words": [[syllable(s) for s in (word if isinstance(word, list) else [word])] for word in syllables]}
    return ({"language": language} if language else {}) | ({"times": times} if times else {}) | ({"of": of} if of else {}) | line


def text(name, at=None, staff="s", words="words", **fields):
    return {"id": name} | ({"at": at} if at else {}) | {"staff": staff, "text": words} | fields


def treble(*staves, name="treble"):
    return {"context": {"clef": [{"name": name, "staff": s} for s in staves or ("s",)]}}


class Digits(str):
    """A number that is written with these digits."""


# --- changes ---------------------------------------------------------------------------------


def pointer(path):
    return "".join("/" + str(key).replace("~", "~0").replace("/", "~1") for key in path)


def inverse(document, patch):
    """The patch that undoes `patch` on `document`."""
    undo = []
    for step in patch:
        *path, last = keys(step["path"])
        row = document
        for key in path:
            row = row[int(key)] if isinstance(row, list) else row[key]
        if isinstance(row, list):
            last = len(row) if last == "-" else int(last)
        where = pointer([*path, last])
        if step["op"] == "add" and (isinstance(row, list) or last not in row):
            undo.insert(0, {"op": "remove", "path": where})
        elif step["op"] == "remove":
            undo.insert(0, {"op": "add", "path": where, "value": row[last]})
        else:
            undo.insert(0, {"op": "replace", "path": where, "value": row[last]})
        document = patched(document, [step])
    return undo


def put(path, value):
    """Writes a field, or adds an entry to a list (`-` for the end)."""
    return {"op": "add", "path": path, "value": value}


def replace(path, value):
    return {"op": "replace", "path": path, "value": value}


def drop(path):
    return {"op": "remove", "path": path}
