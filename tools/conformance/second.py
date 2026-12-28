"""Looks for a second breach in the refused files. The reference stops at the first reason of many kinds, which can hide
another one. So a small edit is made to the broken file and to its corrected twin alike. When the twin stays valid
and the broken file is refused for a new reason, the first breach is gone and another one shows, or the edit has
changed the breach itself; a person decides which."""
import re

import layout
import notation


# Cases in which such an edit changes the breach itself, or takes away what hides a consequence of it.
REVIEWED = {
    "core-6.4-tuplet-across-an-interior-barline": "the tuplet moves",
    "core-5.5-drum-on-a-tablature": "the drum loses its instrument",
    "core-7.2-whole-measure-rest-in-a-tuplet": "the rest becomes a note",
    "core-10.8-slur-across-a-choice": "the end of the slur moves",
    "core-10.8-two-note-tremolo-in-an-ossia": "the two notes become unequal",
    "presentation-3.1-beam-deeper-than-the-flags": "the note has fewer flags, not none",
    "presentation-3.1-beam-to-the-first-grace": "the grace loses its flag",
    "presentation-3.1-hook-that-is-a-full-beam": "the measure becomes too long",
    "presentation-3.1-two-fermata-rows-without-sides": "the row loses its only choice",
    "presentation-3.6-shared-stem-with-a-beamed-note": "the items are no longer simultaneous",
    "presentation-5.4-written-key-too-large": "still too large, with another code",
    "choices-2.1-overlapping-choices": "a note moves across the start of the choice",
    "choices-2.3-sign-long-before-the-choice": "the choice becomes empty",
    "choices-3.1-tie-of-cue-notes-that-never-connects": "the notes sound",
    "choices-3.1-tie-that-never-connects": "the notes have two pitches",
    "choices-3.1-two-ties-to-one-note": "the ends of a tie move",
    "choices-3.5-sides-of-different-lengths": "a note of the ossia moves",
}
# An edit that takes away what only the broken file refers to, or the last thing in a list or a record, shows nothing.
EMPTY = ("No record has the name", "No repeat goes from", "It must have at least", "This tempo is empty")


def edits(value, path=()):
    """(path, operation, value) of small edits: every record, field and entry left out, numbers and rhythms changed."""
    if isinstance(value, (dict, list)):
        for key, inner in value.items() if isinstance(value, dict) else enumerate(value):
            here = (*path, str(key))
            yield here, "remove", None
            yield from edits(inner, here)
    elif isinstance(value, bool):
        yield path, "replace", not value
    elif isinstance(value, int):
        for other in {1, 2, value - 1, value + 1} - {value}:
            yield path, "replace", other
    elif isinstance(value, str) and path[-1] == "type" and value in ("1", "2", "4", "8", "16"):
        for other in ("2", "4", "8", "16"):
            if other != value:
                yield path, "replace", other
    elif isinstance(value, str) and path[-1] == "note" and re.fullmatch("[A-G][0-9]", value):
        for other in ("C4", "D4"):
            if other != value:
                yield path, "replace", other


def holds(document, path):
    """Whether something stands at a path."""
    for key in path:
        try:
            document = document[int(key)] if isinstance(document, list) else document[key]
        except (LookupError, TypeError, ValueError):
            return False
    return True


def words(reason):
    """What a reason says, without its place and the names in it."""
    return reason["code"], re.sub(r'\d+|"[^"]*"', "#", reason["message"])


def search(reference, cases):
    """(name, edit, reasons) for the edits that show another reason. Cases: (name, broken, corrected, reasons)."""
    jobs, texts = [], []
    for name, broken, twin, reasons in cases:
        for path, op, value in edits(twin):
            step = [{"op": op, "path": notation.pointer(path), "value": value}]
            if not all(holds(document, path) for document in (twin, broken)):
                continue
            pair = [notation.patched(document, step) for document in (twin, broken)]
            jobs.append((name, step[0], {words(r) for r in reasons}))
            texts += [layout.write(layout.ordered(document)).encode() for document in pair]
    answers = reference.ask("check", texts)
    for (name, step, known), good, bad in zip(jobs, answers[::2], answers[1::2]):
        if good["verdict"] == "accept" and bad["verdict"] == "refuse":
            new = [r for r in bad["reasons"] if words(r) not in known and not any(text in r["message"] for text in EMPTY)]
            if new:
                yield name, step, new
