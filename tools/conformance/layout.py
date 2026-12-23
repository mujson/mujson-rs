"""The canonical layout and key order (canonical.md, Sections 4.3 and 6) for documents that are not
valid scores and so cannot be written by a reader. Lists stay as they are."""
import json

import forms
from notation import Digits

ORDER = forms.order()


def text(value):
    return str(value) if isinstance(value, Digits) else json.dumps(value, ensure_ascii=False)


def one_line(value):
    if isinstance(value, dict):
        return "{" + ", ".join(f"{text(k)}: {one_line(v)}" for k, v in value.items()) + "}"
    return "[" + ", ".join(map(one_line, value)) + "]" if isinstance(value, list) else text(value)


def ordered(value, path=()):
    """The keys in canonical order; an unknown one last."""
    if isinstance(value, dict):
        name = forms.object_of(path, value)
        order = ORDER.get(name, ("", [], []))[1]
        if name == "`mark`" and value.get("mark") == "fermata":
            order = ["of", "mark", "order", "placement", *order[3:]]
        if name == "`appearance`":
            order = ["global"]
        rows = sorted(value.items(), key=lambda row: order.index(row[0]) if row[0] in order else len(order))
        if name == "`appearance`":
            rows = [r for r in rows if r[0] == "global"] + sorted((r for r in rows if r[0] != "global"), key=lambda r: r[0])
        return {k: ordered(v, (*path, k)) for k, v in rows}
    return [ordered(v, (*path, i)) for i, v in enumerate(value)] if isinstance(value, list) else value


def render(value, path, depth, inline, tail, column):
    """The text of a value that starts at a column; `column` counts what is on the line before it."""
    if not isinstance(value, (dict, list)):
        return text(value)
    name = forms.object_of(path, value) if isinstance(value, dict) else None
    kind, _, lists = ORDER.get(name, ("O", [], []))
    if isinstance(value, list) and len(path) == 5 and path[0] == "lyrics":
        kind = "R"
    whole = one_line(value)
    if inline or kind == "R" or not value:
        return whole
    if kind == "G":
        parts, line = [], column + 1
        for key, inner in value.items():
            start = f"{text(key)}: "
            if key in lists and isinstance(inner, list) and inner:
                body = rows(inner, (*path, key), depth)
                parts.append(f"{start}{body}")
            else:
                parts.append(start + one_line(inner))
        return "{" + ", ".join(parts) + "}"
    if isinstance(value, dict) and len(whole) <= 100 - column - tail:
        return whole
    if isinstance(value, list) and all(not isinstance(v, (dict, list)) for v in value):
        return whole
    if isinstance(value, list):
        return rows(value, path, depth)
    pad, lines = "  " * (depth + 1), []
    for i, (key, inner) in enumerate(value.items()):
        start, last = f"{pad}{text(key)}: ", i == len(value) - 1
        lines.append(start + render(inner, (*path, key), depth + 1, False, 0 if last else 1, len(start)))
    return "{\n" + ",\n".join(lines) + "\n" + "  " * depth + "}"


def rows(value, path, depth):
    pad = "  " * (depth + 1)
    lines = [pad + render(v, (*path, i), depth + 1, False, int(i < len(value) - 1), len(pad)) for i, v in enumerate(value)]
    return "[\n" + ",\n".join(lines) + "\n" + "  " * depth + "]"


def write(document):
    document = ordered(document)
    return render(document, (), 0, False, 0, 0) + "\n"
