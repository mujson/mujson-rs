"""What canonical.md says about the objects of a score: their names, key order and layout class,
read from its tables, and which of them a document uses."""
from pathlib import Path
import re

SPEC = Path(__file__).resolve().parents[2] / "spec/spec/canonical.md"
# The rows of the table "Order of keys" by the record names of core.md (see `record_of`).
ROWS = {
    "Document": "document", "Metadata": "`metadata`", "MeasureContext": "`context`", "Directions": "`directions`", "Spans": "`spans`",
    "Routes": "`routes`", "Creator": "creator", "Rights": "rights", "PageText": "page text", "Music": "`music`", "Part": "part",
    "PartName": "part name", "Instrument": "unpitched instrument", "Staff": "staff", "Tablature": "tablature", "Ossia": "ossia", "OssiaStaff": "ossia member staff", "Voice": "voice", "Measure": "measure",
    "MeasureContext.clef": "clef row", "MeasureContext.key": "key row", "MeasureContext.time": "time signature row", "MeasureContext.transpose": "transposition row",
    "MeasureContext.label": "label row", "Barline": "barline", "Note": "note or rest", "Chord": "chord", "Head": "chord head",
    "GraceNote": "grace note", "GraceChord": "grace chord", "Tuplet": "tuplet", "Space": "space",
    "Fermata": "mark parameters: `fermata`",
    "OtherArticulation": "mark parameters: `other_articulation`", "OtherOrnament": "mark parameters: `other_ornament`",
    "Trill": "mark parameters: `trill`", "Mordent": "mark parameters: `mordent`", "Turn": "mark parameters: `turn`",
    "AccidentalMark": "mark parameters: `accidental_mark`", "Directions.rehearsal": "rehearsal", "Directions.harmony": "harmony",
    "Directions.figured_bass": "figured bass", "Figure": "figure", "Directions.dynamic": "dynamic", "Directions.text": "text direction",
    "Directions.tempo": "tempo", "Spans.tie": "tie",
    **{f"Spans.{k}": "slur, voice-leading line, hammer-on, pull-off" for k in ("slur", "voice_leading", "hammer_on", "pull_off")},
    "Spans.glissando": "glissando, slide", "Spans.slide": "glissando, slide",
    "Spans.arpeggio": "arpeggio", "Spans.non_arpeggiate": "non-arpeggiate bracket", "Spans.tremolo": "tremolo", "Spans.hairpin": "hairpin",
    "Spans.pedal": "pedal", "PedalChange": "pedal change", "Spans.octave_line": "octave line", "Spans.line": "position line",
    "Repeat": "repeat", "CountedEnding": "counted ending", "OpenEnding": "open ending", "RouteTarget": "target", "Jump": "jump",
    "JumpTarget": "jump destination object", "OmissionRange": "omission of a range", "OmissionHeads": "omission of heads",
    "LyricLine": "lyric line", "Syllable": "syllable",
}


def record_kind(path):
    """The record of core.md at a pointer (a list of keys), or None. `path` holds no indexes."""
    match path:
        case []: return "Document"
        case ["music"]: return "Music"
        case ["metadata"]: return "Metadata"
        case ["metadata", "creators"]: return "Creator"
        case ["metadata", "rights"]: return "Rights"
        case ["page_texts"]: return "PageText"
        case ["lyrics", _]: return "LyricLine"
        case ["lyrics", _, "words"]: return "Syllable"
        case ["music", "parts"]: return "Part"
        case ["music", "parts", "name"]: return "PartName"
        case ["music", "parts", "instruments"]: return "Instrument"
        case ["music", "parts", "staves"]: return "Staff"
        case ["music", "parts", "staves", "tablature"]: return "Tablature"
        case ["music", "parts", "voices"]: return "Voice"
        case ["music", "parts", "ossia"]: return "Ossia"
        case ["music", "parts", "ossia", "staves"]: return "OssiaStaff"
        case ["music", "measures"]: return "Measure"
        case ["music", "measures", "context"]: return "MeasureContext"
        case ["music", "measures", "context", kind]: return f"MeasureContext.{kind}"
        case ["music", "measures", "directions"]: return "Directions"
        case ["music", "measures", "directions", "figured_bass", "figures"]: return "Figure"
        case ["music", "measures", "directions", kind]: return f"Directions.{kind}"
        case ["music", "measures", "barlines"]: return "Barline"
        case ["music", "spans"]: return "Spans"
        case ["music", "spans", "pedal", "changes"]: return "PedalChange"
        case ["music", "spans", kind]: return f"Spans.{kind}"
        case ["music", "routes"]: return "Routes"
        case ["music", "routes", "repeat"]: return "Repeat"
        case ["music", "routes", "repeat", "endings"]: return "Ending"
        case ["music", "routes", "target"]: return "RouteTarget"
        case ["music", "routes", "jump"]: return "Jump"
        case ["music", "routes", "jump", "to"]: return "JumpTarget"
        case ["music", "omissions"]: return "Omission"
        case [*_, "marks", kind]: return {
            "fermata": "Fermata", "other_articulation": "OtherArticulation", "other_ornament": "OtherOrnament",
            "trill": "Trill", "accidental_mark": "AccidentalMark"}.get(
                kind, "Mordent" if "mordent" in kind else "Turn" if "turn" in kind else None)
        case ["music", "measures", "voices", _, *rest]:
            grace = any(key in rest for key in ("graces", "tail_graces"))
            if rest and rest[-1] == "chord":
                return "Head"
            if not rest or rest[-1] in ("items", "graces", "tail_graces"):
                return "Grace" if grace else "Item"
    return None


def record_of(path, value):
    """`record_kind`, told apart by the content of the record where core.md has two shapes."""
    kind = record_kind([key for key in path if isinstance(key, str)])
    if kind == "Item":
        return next((r for f, r in (("chord", "Chord"), ("tuplet", "Tuplet"), ("space", "Space")) if f in value), "Note")
    if kind == "Grace":
        return "GraceChord" if "chord" in value else "GraceNote"
    if kind == "Ending":
        return "OpenEnding" if "when" in value else "CountedEnding"
    if kind == "Omission":
        return "OmissionHeads" if "heads" in value else "OmissionRange"
    return kind


def order():
    """{object: (kind, keys in order, list fields)} of canonical.md, Section 6."""
    text = SPEC.read_text()
    table = text.split("<!-- keys -->")[1].split("\n---")[0]
    result = {}
    for line in table.strip().split("\n")[2:]:
        name, kind, keys = (cell.strip() for cell in line.strip("|").split("|"))
        result[name] = kind, re.findall(r"`(\w+)`", re.sub(r"\(.*?\)|; a fermata.*", "", keys)), re.findall(r"`(\w+)`†", keys)
    spans = [k for k in result["`spans`"][1]]
    assert spans == sorted(spans)
    return result


def object_of(path, value):
    """The name of an object in that table; `path` is the path of keys and indexes."""
    names = [key for key in path if isinstance(key, str)]
    if names[:1] == ["appearance"]:
        if len(names) == 1:
            return "`appearance`"
        if names[-1] == "font":
            return "`font`"
        if names[-1] == "form":
            return "`time_form.form` objects"
        if names[-1] == "segments":
            return "print segment"
        if names[-1] == "harmony_style" and len(names) == 3:
            return "harmony style object"
        return "`appearance.global`" if names[1] == "global" else f"`{names[1]}`"
    if names[-1:] == ["voices"] and names[:-1] == ["music", "measures"]:
        return "measure `voices`"
    if names == ["lyrics"]:
        return "`lyrics`"
    return ROWS.get(record_of(path, value))


def walk(value, path=()):
    yield path, value
    inner = value.items() if isinstance(value, dict) else enumerate(value) if isinstance(value, list) else ()
    for key, item in inner:
        yield from walk(item, (*path, key))


def used(document):
    """The (object, key) pairs a document writes, and for values with a closed vocabulary the value."""
    found = set()
    for path, value in walk(document):
        if isinstance(value, dict) and (name := object_of(path, value)):
            found |= {(name, key) for key in value}
        elif len(path) == 5 and path[0] == "lyrics" and isinstance(value, list):
            found.add(("lyric word", None))
    return found


def wanted():
    """Every (object, key) of the table. The keys of the keyed maps are names, those of `appearance` its tables."""
    rows = order()
    tables = {re.sub("`", "", name) for name, _ in rows.items() if re.fullmatch(r"`\w+`", name)}
    tables -= {"metadata", "context", "directions", "spans", "routes", "music", "lyrics", "font", "appearance"}
    result = {(name, key) for name, (_, keys, _) in rows.items() for key in keys}
    result |= {("`appearance`", table) for table in tables} | {("lyric word", None)}
    result -= {("`appearance`", None)}
    return result
