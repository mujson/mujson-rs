"""Files that break one rule of core.md. Each case: section, subject, the rule in one sentence, a
valid score, and the change that breaks the rule. See `cases` in generate.py."""
from notation import *

M = "/music/measures/0"
V = f"{M}/voices/v"
CASES, BYTES, WITHOUT = [], [], []


def case(section, subject, rule, document, *patch, at=None, code=None, free=False, disputed=False, **more):
    """`code` names the refusals of the reference where its table does not give the section; `free`
    marks a corrected file that is not canonical, because the rule is about such a writing; `disputed` one that the reference accepts, against the text: it is reported and not written.
    `more`: `also_at`, other places of the same breach; `finder`, where it is not the usual one; `breaks_too`, a second rule that no
    such file can keep; `reasons`, why the reference gives several reasons for the one breach."""
    CASES.append({"free": free, "disputed": disputed, "section": section, "subject": subject, "rule": rule, "document": document, "patch": list(patch), "at": at, "code": code} | more)


def bytewise(section, subject, rule, change, at="", code=None, document=None):
    """A breach in the bytes of the file, which no JSON Patch can describe."""
    BYTES.append({"section": section, "subject": subject, "rule": rule, "change": change, "at": at, "code": code, "document": document or PLAIN})


def without(section, rule, reason):
    WITHOUT.append({"section": section, "rule": rule, "reason": reason})


PLAIN = score([bar(v="C4/1")])
NAMED = score([bar(v="a=C4/4 b=D4/4 c=E4/4 d=F4/4"), bar(v="e=G4/2 f=A4/2")])
FOUR = [bar(v="a=C4/1"), bar(v="b=D4/1"), bar(v="c=E4/1"), bar(v="d=F4/1")]

# --- 3.1 JSON ---------------------------------------------------------------------------------
bytewise("3.1", "encoding", "A file is encoded in UTF-8.", lambda b: b.replace(b'"C4"', b'"C4\xff"'))
bytewise("3.1", "byte-order-mark", "A file has no byte order mark.", lambda b: b"\xef\xbb\xbf" + b)
bytewise("3.1", "syntax", "A file is a JSON text.", lambda b: b.replace(b'"type": "1"}', b'"type": "1",}'))
bytewise("3.1", "text-after-the-end", "A file holds one JSON value and nothing after it.", lambda b: b + b"{}\n")
bytewise("3.1", "duplicate-key", "The keys of an object are unique.", lambda b: b.replace(b'"type": "1"', b'"type": "2", "type": "1"'), at=f"{V}/0/type")
TEMPO = score([bar(v="C4/1", directions={"tempo": [{"bpm": 60}]})])
bytewise("3.1", "nan", "A number is a JSON number: there is no `NaN`.", lambda b: b.replace(b'"bpm": 60', b'"bpm": NaN'), document=TEMPO)
bytewise("3.1", "infinity", "A number is a JSON number: there is no `Infinity`.", lambda b: b.replace(b'"bpm": 60', b'"bpm": Infinity'), document=TEMPO)
bytewise("3.1", "top-level-array", "The top-level value is an object.", lambda b: b"[" + b.strip() + b"]\n")
case("3.1", "unknown-field", "Only the fields listed in the specification are allowed.", PLAIN, put(f"{V}/0/velocity", 64))
case("3.1", "unknown-field-in-appearance", "Only listed fields are allowed, also in `appearance`; a content reader may ignore what is not listed there.",
     score([bar(v="a=C4/1")], appearance={"notehead": [{"of": "a", "shape": "x"}]}), put("/appearance/notehead/0/fill", True))
case("3.1", "null", "`null` appears nowhere.", PLAIN, put(f"{V}/0/id", None))
case("3.1", "missing-field", "A required field is written.", PLAIN, drop(f"{V}/0/type"), at=f"{V}/0")
case("3.1", "wrong-type", "A value has the JSON type of its field.", PLAIN, replace(f"{V}/0/type", 1))
case("3.1", "string-for-a-number", "A value has the JSON type of its field.", TEMPO, replace(f"{M}/directions/tempo/0/bpm", "60"))
case("3.1", "object-for-a-list", "A value has the JSON type of its field.", PLAIN, replace(V, {"note": "C4", "type": "1"}))
case("3.1", "list-for-an-object", "A value has the JSON type of its field.", PLAIN, replace(f"{M}/voices", items("C4/1")))
case("3.1", "list-for-the-tables-of-directions", "A value has the JSON type of its field.", TEMPO, replace(f"{M}/directions", [{"bpm": 60}]))
# --- 3.2 to 3.4 -------------------------------------------------------------------------------
case("3.2", "necessary-value", "A necessary value that is written equals the value that the rest of the score determines.",
     score(FOUR, repeat=[{"measures": ["m1", "m2"], "endings": [{"measures": ["m1", "m1"], "times": [1]}, {"measures": ["m2", "m2"], "times": [2]}]}]),
     put("/music/routes/repeat/0/rounds", 3), code="INVALID_ROUTE")
case("3.3", "empty-name", "A name is not empty.", PLAIN, put(f"{V}/0/id", ""))
case("3.3", "name-with-at-sign", "A name does not contain the character `@`.", PLAIN, put(f"{V}/0/id", "n@1"))
case("3.3", "name-with-white-space", "A name does not contain white space.", PLAIN, put(f"{V}/0/id", "first note"))
case("3.3", "name-with-control-character", "A name does not contain control characters.", PLAIN, put(f"{V}/0/id", "n\u00851"))
case("3.3", "name-score", "The word `score` is not a name.", PLAIN, put(f"{V}/0/id", "score"))
case("3.3", "duplicate-name", "Every name is unique in the whole score.", NAMED, replace("/music/measures/1/voices/v/0/id", "m1"))
case("3.3", "unknown-reference", "A reference names a record that exists.", score([bar(v="a=C4/2 b=D4/2")], slur=[{"from": "a", "to": "b"}]), replace("/music/spans/slur/0/to", "c"))
case("3.3", "reference-to-another-kind", "A reference names a record of the right kind.", score([bar(v="a=C4/2 b=D4/2")], slur=[{"from": "a", "to": "b"}]), replace("/music/spans/slur/0/to", "v"))
case("3.3", "sign-that-is-a-dynamic", "`signs` names text directions or position lines.", score([bar(v="C4/1", directions={"dynamic": [{"id": "d", "value": "p"}], "text": [text("t", words="ad lib.")]})], repeat=[{"measures": ["m1", "m1"], "signs": ["t"], "rounds": "optional"}]), replace("/music/routes/repeat/0/signs/0", "d"), code="INVALID_CHOICE INVALID_ROUTE")
case("3.4", "integer-with-fraction", "An integer is written without a fraction, also when the fraction is zero.", score([bar(v="C4/2.")]), replace(f"{V}/0/dots", 1.0), code="INVALID_JSON")
case("3.4", "boolean-as-string", "A boolean is `true` or `false`.", PLAIN, put(f"{V}/0/cue", "true"), code="INVALID_JSON")
case("3.4", "unknown-word", "An enumeration has only the words of its list.", score([bar(v="C4/1", barlines=[{"style": "light_heavy"}])]), replace(f"{M}/barlines/0/style", "double"), code="INVALID_BARLINE")
case("3.4", "digits-beyond-ascii", "A number inside a string is written in ASCII digits.", PLAIN, replace(f"{M}/time", "٤/4"), code="INVALID_TIME_SIGNATURE")
case("3.4", "sign-where-none-is-allowed", "A number inside a string has a sign only where its syntax says so.", PLAIN, replace(f"{M}/time", "+4/4"), code="INVALID_TIME_SIGNATURE")
case("3.4", "character-outside-xml", "A string has only characters that XML 1.0 allows.", score([bar(v="C4/1")], metadata={"title": "Study"}), replace("/metadata/title", "Study\u0001"), code="INVALID_SCORE_METADATA")
case("3.4", "character-outside-xml-in-appearance", "A string has only characters that XML 1.0 allows, also in `appearance`.",
     score([bar(v=[tuplet("3:2", "a=C4/8 D4/8 E4/8"), "r/2."])], appearance={"tuplet": [{"of": "a", "depth": 1, "text": "three"}]}), replace("/appearance/tuplet/0/text", "three\u0001"), finder="content reader")
case("3.4", "character-outside-xml-in-a-name", "A string has only characters that XML 1.0 allows, also in a name.",
     score([bar(v="a=C4/1")]), replace(f"{V}/0/id", "a\ufffe"), code="INVALID_ID")
# --- 3.5 and 3.6 ------------------------------------------------------------------------------
HALF = score([bar(v="C4/2 _1 D4/4")])
case("3.5", "denominator-zero", "The denominator of a rational is not zero.", HALF, replace(f"{V}/1/space", "1/0"))
case("3.5", "decimal-point", "A rational has no decimal point.", HALF, replace(f"{V}/1/space", "1.0"))
case("3.5", "white-space", "A rational has no white space.", HALF, replace(f"{V}/1/space", "1 "))
AT = score([bar(v="C4/1", directions={"text": [text("t", at="2")]})])
case("3.6", "local-cut-beyond-the-measure", "A cut does not lie beyond the end of its measure.", AT, replace(f"{M}/directions/text/0/at", "5"), code="INVALID_TEXT_ANNOTATION")
case("3.6", "negative-cut", "A cut is not negative.", AT, replace(f"{M}/directions/text/0/at", "-1"), code="INVALID_TEXT_ANNOTATION INVALID_DIRECTION_POSITION")
HAIRPIN = score([bar(v="C4/1"), bar(v="D4/1")], hairpin=[{"from": "m1", "to": "m2@2", "kind": "crescendo"}])
case("3.6", "global-cut-beyond-the-measure", "A global cut does not lie beyond the end of its measure.", HAIRPIN, replace("/music/spans/hairpin/0/to", "m2@9/2"))
case("3.6", "malformed-cut", "A global cut is `m`, `m@Q` or `m@end`.", HAIRPIN, replace("/music/spans/hairpin/0/to", "m2@"))
case("3.6", "cut-in-an-unknown-measure", "A global cut names a measure that exists.", HAIRPIN, replace("/music/spans/hairpin/0/to", "m3"))
JOINED = score([bar(v="a=C4/2 b=D4/2")], slur=[{"from": "a", "to": "b"}])
case("3.6", "note-point-with-an-offset", "A note point is `n` or `n@end`.", JOINED, replace("/music/spans/slur/0/to", "b@1"))
case("3.6", "note-point-without-an-address", "A note point is `n` or `n@end`.", JOINED, replace("/music/spans/slur/0/to", "b@"))
case("3.6", "range-of-one-name", "The measures of a repeat are a range of two names.", score(FOUR, repeat=[{"measures": ["m1", "m1"]}]), replace("/music/routes/repeat/0/measures", ["m1"]))
case("3.6", "range-of-three-names", "The measures of a repeat are a range of two names.", score(FOUR, repeat=[{"measures": ["m1", "m2"]}]), replace("/music/routes/repeat/0/measures", ["m1", "m2", "m3"]))
case("3.6", "reversed-range", "In a measure range, the first measure does not come after the last.", score(FOUR, repeat=[{"measures": ["m1", "m2"]}]), replace("/music/routes/repeat/0/measures", ["m2", "m1"]), code="INVALID_REPEAT")
# --- 3.7 and 3.8 ------------------------------------------------------------------------------
KEY = score([bar(v="C4/1", context={"key": [{"scope": "s", "key": ["F#"]}]})])
case("3.7", "scope-of-a-level-not-accepted", "A key signature is scoped to a part or a staff, not to a voice.", KEY, replace(f"{M}/context/key/0/scope", "v"))
case("3.7", "time-signature-scoped-to-a-voice", "The time signature of a row is scoped to a part or a staff, not to a voice.", score([bar(v="C4/1", context={"time": [{"scope": "s", "time": "2/2"}]})]), replace(f"{M}/context/time/0/scope", "v"))
case("3.7", "barline-scoped-to-a-voice", "A barline is scoped to a part or a staff, not to a voice.", score([bar(v="C4/1", barlines=[{"scope": "s", "style": "dashed"}])]), replace(f"{M}/barlines/0/scope", "v"))
case("3.7", "scope-score", "The whole score is meant by omitting `scope`, not by the word `score`.", KEY, replace(f"{M}/context/key/0/scope", "score"))
case("3.7", "unknown-scope", "`scope` names a record that exists.", KEY, replace(f"{M}/context/key/0/scope", "t"))
PASS = score([bar(v=[note("C4/1", times=[1])]), bar(v="D4/1"), bar(v="E4/1")], repeat=[{"measures": ["m1", "m2"]}])
case("3.8", "empty-pass-list", "`times` is not empty.", PASS, replace(f"{V}/0/times", []))
case("3.8", "pass-written-twice", "The numbers in `times` are distinct.", PASS, replace(f"{V}/0/times", [1, 1]))
case("3.8", "pass-zero", "The numbers in `times` are positive.", PASS, replace(f"{V}/0/times", [0]))
OF = score([bar(v=[note("C4/1", times=[1], of=["m1", "m2"])]), bar(v="D4/1"), bar(v="E4/1")], repeat=[{"measures": ["m1", "m2"]}, {"measures": ["m3", "m3"]}])
case("3.8", "of-without-times", "`of` is written only together with `times`.", OF, drop(f"{V}/0/times"), at=f"{V}/0/of")
case("3.8", "of-without-such-a-repeat", "`of` names a repeat written in `routes.repeat`.", OF, replace(f"{V}/0/of", ["m1", "m1"]))
case("3.8", "of-a-repeat-elsewhere", "The repeat that `of` names contains the anchor of the record.", OF, replace(f"{V}/0/of", ["m3", "m3"]))
case("3.8", "of-a-repeat-elsewhere-on-a-direction", "The anchor of a direction is its cut.",
     score([bar(v="C4/1", directions={"dynamic": [{"value": "p", "times": [1], "of": ["m1", "m1"]}]}), bar(v="D4/1")], repeat=[{"measures": ["m1", "m1"]}, {"measures": ["m2", "m2"]}]), replace(f"{M}/directions/dynamic/0/of", ["m2", "m2"]))
case("3.8", "of-a-repeat-elsewhere-on-a-hairpin", "The anchor of a hairpin is its `from` cut; `\"m1@end\"` lies in m1.",
     score([bar(v="C4/1"), bar(v="D4/1")], repeat=[{"measures": ["m1", "m1"]}, {"measures": ["m2", "m2"]}], hairpin=[{"from": "m1@end", "to": "m2@2", "kind": "crescendo", "times": [1], "of": ["m1", "m1"]}]),
     replace("/music/spans/hairpin/0/of", ["m2", "m2"]))
# --- 3.10 printed text ------------------------------------------------------------------------
WORDS = score([bar(v="C4/1", directions={"text": [text("t", words="*dolce*")]})])
TEXT = f"{M}/directions/text/0/text"
for subject, rule, new in (
    ("unclosed-emphasis", "Emphasis is closed.", "*dolce"), ("empty-run", "A run of emphasis is not empty.", "dolce ****"), ("emphasis-across-a-glyph", "A run of emphasis does not cross a glyph.", "*da ${segno}*"),
    ("unknown-glyph", "A glyph name is one of the registry.", "${noSuchGlyph}"), ("stray-backslash", "A backslash stands only before `*` or another backslash.", "a\\b"),
    ("stray-dollar-sign", "A literal dollar sign is written `$$`.", "5 $"), ("only-white-space", "A text holds more than white space.", " \n"),
    ("only-characters-without-ink", "A text holds more than characters without ink.", "\u200b"), ("private-use-character", "A character of a private use area is written as a glyph name.", "\ue1d5"),
    ("empty-text", "The text of a direction is not empty.", ""), ("no-default-text", "`${auto}` stands only where the object has a default text.", "${auto}")):
    case("3.10", subject, rule, WORDS, replace(TEXT, new))
LABEL = score([bar(v="C4/1"), bar(v="C4/1", context={"label": [{"part": "p", "name": "${auto} II"}]})], parts=part(name={"value": "Horn"}))
case("3.10", "label-without-a-part-name", "`${auto}` in a label needs a part with a name.", LABEL, drop("/music/parts/0/name"), at="/music/measures/1/context/label/0/name")
case("3.10", "default-text-of-a-jump-to-a-target", "A jump to a target has no default text.", score(FOUR, target=[{"id": "t", "at": "m1"}], jump=[{"to": {"target": "t"}, "at": "m4@end", "text": "D.S."}]), replace("/music/routes/jump/0/text", "${auto}"))
case("3.10", "blank-plain-string", "A plain string is not blank.", score([bar(v="C4/1")], parts=part(name={"value": "Horn"})), replace("/music/parts/0/name/value", "\u00a0"))
case("3.10", "private-use-character-in-a-plain-string", "A plain string has no character of a private use area.", score([bar(v="C4/1")], parts=part(name={"value": "Horn"})), replace("/music/parts/0/name/value", "Horn \ue000"))
case("3.10", "default-text-of-a-return", "A return has no default text.", score([bar(v="C4/1", directions={"dynamic": [{"id": "d1", "value": "p"}, {"return_to": "d1", "at": "2", "text": "come prima"}]})]), replace(f"{M}/directions/dynamic/1/text", "${auto}"))
case("3.10", "metronome-mark-without-bpm", "`${auto}` in a tempo text needs `bpm` or `equals`.", score([bar(v="C4/1", directions={"tempo": [{"text": "Allegro"}]})]), replace(f"{M}/directions/tempo/0/text", "Allegro ${auto}"))
case("3.10", "empty-text-of-a-dynamic", "The text of a dynamic is not empty.", score([bar(v="C4/1", directions={"dynamic": [{"value": "p", "text": "*piano*"}]})]), replace(f"{M}/directions/dynamic/0/text", ""))
# --- 3.12 size limits -------------------------------------------------------------------------
case("3.12", "fingering-too-long", "A fingering has at most 4,096 bytes.", score([bar(v=[note("C4/1", fingering="1")])]), replace(f"{V}/0/fingering", " ".join(["1"] * 2049)), code="INVALID_FINGERING")
without("3.12", "A string in `metadata` has at most 4 MiB.", "The file would be larger than the whole suite.")
case("3.12", "too-many-numerators", "A time signature has at most 16 numerators.", score([bar(v="C4/4")], time="1+1+1+1+1+1+1+1+1+1+1+1+1+1+1+1/8"), replace(f"{M}/time", "+".join("1" * 17) + "/8"))
case("3.12", "too-many-units", "A time signature has at most 1,024 units of its finest denominator.", score([bar(v="C4/4")], time="1024/1024"), replace(f"{M}/time", "1025/1024"))
TRIPLET = score([bar(v=[tuplet("3:2", "C4/8 D4/8 E4/8"), "F4/2."])])
case("3.12", "tuplet-ratio-too-large", "The numbers of a tuplet ratio are from 1 to 64.", score([bar(v=[tuplet("3:64", "C4/64 D4/64 E4/64")])]), replace(f"{V}/0/tuplet", "3:65"))
case("3.12", "tuplet-with-too-many-items", "A tuplet has at most 64 items at one level.", score([bar(v=[tuplet("40:32", "C4/32 " * 16 + "C4/64 " * 48)])]),
     replace(f"{V}/0/items/0/type", "64"), put(f"{V}/0/items/-", {"note": "C4", "type": "64"}), at=f"{V}/0/items")
DEEP = tuplet("3:2", [tuplet("3:2", [tuplet("3:2", [tuplet("3:2", "C4/8 D4/8 E4/8"), "F4/4 G4/4"]), "A4/2 B4/2"]), "C5/1 D5/1"])
case("3.12", "tuplets-too-deep", "Tuplets are nested at most four levels deep.", score([bar(v=[DEEP])], time="8/4"), replace(f"{V}/0/items/0/items/0/items/0/items/0", tuplet("3:2", "C4/16 D4/16 E4/16")))
case("3.12", "too-many-dots", "A written value has at most 8 dots.", score([bar(v="C4/4........")]), replace(f"{V}/0/dots", 9), code="INVALID_ITEM")
case("3.12", "too-many-dots-on-a-beat", "A metronome beat has at most 2 dots.", score([bar(v="C4/1", directions={"tempo": [{"beat": "4..", "bpm": 60}]})]), replace(f"{M}/directions/tempo/0/beat", "4..."), code="INVALID_SCORE_TEMPO_POINT")
case("3.12", "too-many-figures", "A figured bass has at most 64 figures.", score([bar(v="C4/1", directions={"figured_bass": [{"staff": "s", "figures": [{"number": "6"}] * 64}]})]), put(f"{M}/directions/figured_bass/0/figures/-", {"number": "6"}), at=f"{M}/directions/figured_bass/0/figures", code="INVALID_FIGURED_BASS")
# --- 4 the document ---------------------------------------------------------------------------
case("4.1", "format-version", "`format_version` is 0.", PLAIN, replace("/format_version", 1))
case("4.1", "no-parts", "A score has at least one part.", score([bar()]), replace("/music/parts", []))
case("4.1", "no-measures", "A score has at least one measure.", PLAIN, replace("/music/measures", []))
for subject, rule, new in (
    ("rule-set-without-version", "A rule set is named `name/version`.", "standard"), ("rule-set-version-zero", "The version of a rule set is positive.", "standard/0"),
    ("rule-set-with-leading-zero", "The version of a rule set has no leading zeros.", "standard/01"), ("rule-set-of-one-label", "A custom rule set has at least two labels.", "house/1"),
    ("rule-set-in-upper-case", "The labels of a rule set are in lower case.", "com.Example/1"), ("rule-set-label-with-hyphen-at-the-end", "No label of a rule set starts or ends with a hyphen.", "com.example-/1"),
    ("unspecified-with-version", "`unspecified` has no version.", "unspecified/1")):
    case("4.2", subject, rule, PLAIN, replace("/derivation_rules", new))
case("4.4", "page-number", "There is no page text with the role `page_number`.", score([bar(v="C4/1")], page_texts=[{"role": "title", "text": "Study"}]), replace("/page_texts/0/role", "page_number"))
# --- 5 parts, staves, voices ------------------------------------------------------------------
case("5.1", "part-without-staves", "A part has at least one staff.", score([bar(v="C4/1")], parts=[ONE, {"staves": [{}], "voices": []}]), replace("/music/parts/1/staves", []), code="INVALID_SCORE")
case("5.2", "voice-on-a-staff-of-another-part", "The home staff of a voice is a staff of its own part.", score([bar(v="C4/1")], parts=[ONE, SECOND]), replace("/music/parts/1/voices/0/staff", "s"), code="INVALID_STAFF_REFERENCE")
CHOICE = score([bar(v="C4/1", x="E4/1"), bar(v="D4/1")], parts=ossia("choice"))
OSSIA = "/music/parts/0/ossia/0"
CHOICE2 = score([bar(v="C4/1", w="G3/1", x="E4/1"), bar(v="D4/1")], parts=ossia("choice", voices=(("v", "s"), ("w", "s")), main_voices=["v"]))
case("5.3", "main-voices-of-a-merge", "Only a choice writes `main_voices`.", score([bar(v="C4/1", x="E4/1")], parts=ossia("merge")), put(f"{OSSIA}/main_voices", ["v"]), at=OSSIA)
case("5.3", "empty-main-voices", "`main_voices` is not empty.", CHOICE2, replace(f"{OSSIA}/main_voices", []))
case("5.3", "main-voice-twice", "The names in `main_voices` are distinct.", CHOICE2, put(f"{OSSIA}/main_voices/-", "v"), at=OSSIA)
case("5.3", "main-voice-on-another-staff", "A main voice has a host of the ossia as its home staff.", score([bar(v="C4/1", w="G3/1", x="E4/1")], parts=ossia("choice", voices=(("v", "s"), ("w", "t")), staves=("s", "t"), main_voices=["v"])), replace(f"{OSSIA}/main_voices/0", "w"), at=OSSIA)
case("5.3", "host-twice", "The hosts of an ossia are distinct.", score([bar(v="C4/1", w="C3/1", x="E4/1")], parts=PIANO | {"voices": [*PIANO["voices"], {"id": "x", "staff": "o"}], "ossia": [{"kind": "decoration", "staves": [{"id": "o", "host": "s"}, {"id": "o2", "host": "t"}]}]}),
     replace(f"{OSSIA}/staves/1/host", "s"), at=OSSIA)
case("5.3", "host-in-another-part", "A host is a staff of the same part.", score([bar(v="C4/1", x="E4/1")], parts=[ossia("decoration"), part("q", ("u",), (("y", "u"),))]), replace(f"{OSSIA}/staves/0/host", "u"))
case("5.3", "ossia-without-notes", "An ossia holds at least one note, chord or rest.", CHOICE, replace(f"{M}/voices/x", items("_4")), at=OSSIA)
PIANO_CHOICE = ossia("choice", voices=(("v", "s"), ("w", "t")), staves=("s", "t"))
case("5.3", "ossia-note-on-a-main-staff", "A note of an ossia stands on a member staff of the same ossia.", CHOICE, put(f"{M}/voices/x/0/staff", "s"), reasons="the voice and the staff of one head")
case("5.3", "main-note-on-an-ossia-staff", "A note of an ordinary voice does not stand on a staff of an ossia.", score([bar(v="C4/1", x="E4/1"), bar(v="D4/1")], parts=ossia("merge")), put("/music/measures/1/voices/v/0/staff", "o"))
case("5.3", "passes-in-a-choice", "The items of an ossia choice have no `times`.", CHOICE, put(f"{M}/voices/x/0/times", [1]))
case("5.3", "passes-in-a-decoration", "The items of a decoration have no `times`.", score([bar(v="C4/1", x="E4/1")], parts=ossia("decoration")), put(f"{M}/voices/x/0/times", [1]))
case("5.3", "passes-in-a-replaced-voice", "An item of a replaced voice in the range of the choice has no `times`.", CHOICE, put(f"{V}/0/times", [1]))
case("5.3", "replaced-voice-leaves-the-hosts", "In the range of a choice, a replaced voice stays on the hosts.", score([bar(v="C4/1", w="C3/1", x="E4/1")], parts=PIANO_CHOICE), put(f"{V}/0/staff", "t"))
case("5.3", "note-across-the-start-of-a-choice", "A note of a replaced voice does not lie partly inside the range of the choice.", score([bar(v="C4/2 D4/2", w="_2 E3/2", x="_2 E4/2")], parts=ossia("choice", voices=(("v", "s"), ("w", "s")))), replace(V, items("C4/1")), code="OSSIA_CHOICE_BOUNDARY_CROSSED")
case("5.3", "other-voice-on-a-host", "In the range of a choice, a voice that is not replaced does not cross onto a host.", score([bar(v="C4/1", w="C3/1", x="E4/1")], parts=PIANO_CHOICE), put(f"{M}/voices/w/0/staff", "s"))
case("5.3", "clef-outside-the-range", "A clef on a member staff lies in the range of the ossia.", score([bar(v="C4/1", x="E4/2", context={"clef": [{"name": "treble", "staff": "o"}]}), bar(v="D4/1")], parts=ossia("decoration")), put(f"{M}/context/clef/0/at", "3"))
case("5.3", "key-signature-of-an-ossia", "A key signature is not scoped to a member staff.", score([bar(v="C4/1", x="E4/1", context={"key": [{"scope": "s", "key": ["F#"]}]})], parts=ossia("merge")), replace(f"{M}/context/key/0/scope", "o"))
case("5.3", "time-signature-of-an-ossia", "A time signature is not scoped to a member staff.", score([bar(v="C4/1", x="E4/1", context={"time": [{"scope": "p", "time": "2/2"}]})], parts=ossia("merge")), replace(f"{M}/context/time/0/scope", "o"))
case("5.3", "barline-of-an-ossia", "A barline is not scoped to a member staff.", score([bar(v="C4/1", x="E4/1", barlines=[{"scope": "s", "style": "dashed"}])], parts=ossia("merge")), replace(f"{M}/barlines/0/scope", "o"))
for kind, row in (("text", {"text": "dolce"}), ("harmony", {"value": "C"}), ("figured_bass", {"figures": [{"number": "6"}]})):
    case("5.3", f"{kind.replace('_', '-')}-on-an-ossia-staff", "Texts, chord symbols and figured bass do not stand on a member staff.", score([bar(v="C4/1", x="E4/1", directions={kind: [{"staff": "s"} | row]})], parts=ossia("merge")), replace(f"{M}/directions/{kind}/0/staff", "o"), at=f"{M}/directions/{kind}/0")
case("5.3", "dynamic-of-an-ossia-staff", "A dynamic is scoped to a voice of the ossia, not to a member staff.", score([bar(v="C4/1", x="E4/1", directions={"dynamic": [{"scope": "x", "value": "p"}]})], parts=ossia("merge")), replace(f"{M}/directions/dynamic/0/scope", "o"), at=f"{M}/directions/dynamic/0")
case("5.3", "dynamic-outside-the-range", "A dynamic of an ossia voice lies in the range of the ossia.", score([bar(v="C4/1", x="E4/2", directions={"dynamic": [{"scope": "x", "value": "p"}]})], parts=ossia("decoration")), put(f"{M}/directions/dynamic/0/at", "2"), at=f"{M}/directions/dynamic/0")
case("5.3", "passes-of-a-dynamic-in-a-choice", "A dynamic of an ossia voice has `times` only in a merge.", score([bar(v="C4/1", x="E4/1", directions={"dynamic": [{"scope": "x", "value": "p"}]})], parts=ossia("choice")), put(f"{M}/directions/dynamic/0/times", [1]), at=f"{M}/directions/dynamic/0")
case("5.3", "passes-of-a-dynamic-of-a-replaced-voice", "In the range of a choice, a dynamic of a replaced voice has no `times`.", score([bar(v="C4/1", x="E4/1", directions={"dynamic": [{"scope": "v", "value": "p"}]})], parts=ossia("choice")), put(f"{M}/directions/dynamic/0/times", [1]), at=f"{M}/directions/dynamic/0")
# --- 6 measures -------------------------------------------------------------------------------
case("6.1", "first-measure-without-time", "The first measure writes `time`.", PLAIN, drop(f"{M}/time"), at=M)
case("6.1", "length-zero", "The length of a measure is positive.", score([bar(length="1"), bar(v="C4/1")]), replace(f"{M}/length", "0"))
case("6.1", "free-time-without-length", "A measure in free time writes `length`.", score([bar(v="C4/1", length="4")], time="senza_misura"), drop(f"{M}/length"), at=M)
case("6.1", "alignment-of-a-regular-measure", "`align: \"right\"` stands only in a short measure.", score([bar(v="C4/4", length="1", align="right"), bar(v="D4/1")]), drop(f"{M}/length"), at=f"{M}/align")
case("6.1", "unknown-voice", "Every key of `voices` is the name of a declared voice.", PLAIN, put(f"{M}/voices/w", items("E4/1")))
case("6.1", "voice-longer-than-the-measure", "The items of a voice do not extend beyond the measure.", score([bar(v="C4/2. D4/4")]), replace(f"{V}/1/type", "2"), at=f"{V}/1")
case("6.1", "voice-longer-than-the-measure-under-its-own-time-signature", "In 12/8 against 4/4 a measure holds six quarters of note values.", score([bar(v="C4/1", w="C3/1.", context={"time": [{"scope": "t", "time": "12/8"}]})], parts=PIANO), replace(f"{M}/voices/w/0/dots", 2), at=f"{M}/voices/w/0")
case("6.1", "space-beyond-the-measure", "Spaces do not extend beyond the measure either.", score([bar(v="C4/2 _1 D4/4")]), replace(V, items("C4/2 D4/4 _2")), at=f"{V}/2")
for subject, rule, new in (("numerator-zero", "A numerator is a positive integer.", "0/4"), ("denominator-not-a-power-of-two", "A denominator is a power of two.", "4/3"), ("denominator-too-large", "A denominator is at most 1024.", "4/2048"),
                           ("alternating-time-signatures", "Alternating time signatures are not supported.", "3/4 2/4"), ("term-without-denominator", "A denominator ends every term.", "3/4+1")):
    case("6.2", subject, rule, score([bar()], time="3/4"), replace(f"{M}/time", new))
# A piano with the right hand in 4/4, the left in 12/8.
HANDS = score([bar(v="C4/1", w="C3/2. D3/2.", context={"time": [{"scope": "t", "time": "12/8"}]}), bar(v="C4/1", w="C3/1.")], parts=PIANO)
TIMEROW = f"{M}/context/time/0"
case("6.2", "time-signature-of-a-part-without-a-meter", "A part or staff has no free time of its own.", score([bar(v="C4/1", w="C3/1", context={"time": [{"scope": "t", "time": "2/2"}]})], parts=PIANO), replace(f"{TIMEROW}/time", "senza_misura"), at=TIMEROW)
case("6.2", "time-signature-of-a-part-in-free-time", "In free time a part or staff has no time signature of its own.", score([bar(v="C4/1", w="C3/1", context={"time": [{"scope": "t", "time": "2/2"}]})], parts=PIANO), replace(f"{M}/time", "senza_misura"), put(f"{M}/length", "4"), at=TIMEROW)
case("6.2", "note-on-a-staff-with-another-time-signature", "The notes of a voice stand on staves with one time signature.", HANDS, put("/music/measures/1/voices/w/0/staff", "s"))
case("6.2", "grace-on-a-staff-with-another-time-signature", "The graces of a voice stand on such staves too.", score([bar(v="C4/1", w=[note("C3/1.", graces=items("B2/8"))], context={"time": [{"scope": "t", "time": "12/8"}]})], parts=PIANO), put(f"{M}/voices/w/0/graces/0/staff", "s"))
without("6.2", "The time signature does not change inside a measure.", "A measure has one field `time`, so no file can write it.")
BARS = score([bar(v="C4/2 D4/2", barlines=[{"at": "2", "style": "dashed"}])])
case("6.4", "two-barlines-at-one-place", "There are no two barlines with the same cut and scope.", BARS, put(f"{M}/barlines/-", {"at": "2", "style": "dotted"}))
case("6.4", "invisible-interior-barline", "A barline inside a measure does not have the style `none`.", BARS, replace(f"{M}/barlines/0/style", "none"), at=f"{M}/barlines/0")
case("6.4", "note-across-an-interior-barline", "A note is split at a barline inside the measure.", BARS, replace(V, items("C4/1")), at=f"{V}/0")
case("6.4", "tuplet-across-an-interior-barline", "A tuplet is split at a barline inside the measure.", score([bar(v=["C4/4", tuplet("2:3", "D4/8 E4/8"), "F4/4."], barlines=[{"at": "1", "style": "dashed"}])]), replace(f"{M}/barlines/0/at", "7/4"), at=f"{V}/1", code="INVALID_TUPLET_BARLINE")
# --- 6.5 and 6.6 context ----------------------------------------------------------------------
CLEFS = score([bar(v="C4/2 D4/2", context={"clef": [{"name": "treble", "staff": "s"}, {"name": "bass", "at": "2", "staff": "s"}]}), bar(v="E4/1")])
CLEF = f"{M}/context/clef"
case("6.5", "clef-octave-out-of-range", "The octave mark of a clef is from -2 to 2.", CLEFS, put(f"{CLEF}/0/octave", 3))
case("6.5", "percussion-clef-with-octave", "A percussion clef has no octave mark.", score([bar(v="snare/1", context={"clef": [{"name": "percussion", "staff": "s"}]})], parts=DRUMS), put(f"{CLEF}/0/octave", 1))
case("6.5", "clef-after-the-barline-without-another", "A clef after the barline needs an earlier clef on the staff.", score([bar(v="C4/1", context={"clef": [{"name": "treble", "staff": "s"}, {"name": "bass", "at": "0", "staff": "s"}]})]), drop(f"{CLEF}/0"), at=f"{CLEF}/0/at")
KEYS = score([bar(v="C4/1"), bar(v="C4/2 D4/2", context={"key": [{"key": ["F#", "C#"]}]})])
KEYROW = "/music/measures/1/context/key/0"
case("6.5", "key-letter-twice", "A key signature has each letter at most once.", KEYS, replace(f"{KEYROW}/key", ["F#", "F##"]))
case("6.5", "key-accidental-malformed", "An entry of a key signature is a letter and an accidental.", KEYS, replace(f"{KEYROW}/key/1", "Cis"), at=f"{KEYROW}/key")
case("6.5", "key-signature-after-the-barline", "Only a clef is written `at: \"0\"`.", KEYS, put(f"{KEYROW}/at", "0"))
case("6.5", "transposition-after-the-barline", "Only a clef is written `at: \"0\"`.", score([bar(v="C4/1"), bar(v="C4/1", context={"transpose": [{"part": "p", "transpose": "-M2"}]})]), put("/music/measures/1/context/transpose/0/at", "0"))
case("6.5", "label-after-the-barline", "Only a clef is written `at: \"0\"`.", score([bar(v="C4/1"), bar(v="C4/1", context={"label": [{"part": "p", "name": "Oboe"}]})]), put("/music/measures/1/context/label/0/at", "0"))
case("6.5", "row-at-the-end-of-the-measure", "A context row at the end of a measure is written at the start of the next.", CLEFS, replace(f"{CLEF}/1/at", "4"))
case("6.5", "two-rows-for-one-place", "A table has one row for each place and target.", CLEFS, put(f"{CLEF}/-", {"name": "alto", "at": "2", "staff": "s"}))
case("6.5", "two-time-signatures-for-one-staff", "A table has one row for each target.", HANDS, put(f"{M}/context/time/-", {"scope": "t", "time": "6/4"}))
case("6.5", "label-at-the-start-of-the-score", "At the start of the score the label is the part name.", score([bar(v="C4/2 D4/2", context={"label": [{"part": "p", "name": "Oboe", "at": "2"}]})]), drop(f"{M}/context/label/0/at"), at=f"{M}/context/label/0")
for subject, rule, new in (("interval-quality", "Major and minor do not apply to a fifth.", "+M5"), ("interval-degree-zero", "The degree of an interval is from 1 to 71.", "+P0"), ("interval-degree-too-large", "The degree of an interval is from 1 to 71.", "+M72"),
                           ("interval-without-sign", "An interval has a sign.", "M2"), ("interval-with-too-many-augmentations", "The quality of an interval has at most 120 letters.", "+" + "A" * 121 + "4")):
    case("6.5", subject, rule, score([bar(v="C4/1", context={"transpose": [{"part": "p", "transpose": "-M2"}]})]), replace(f"{M}/context/transpose/0/transpose", new))
GRACE = [note("C4/2", graces=items("B3/8")), "D4/2"]
case("6.6", "clef-without-a-grace", "`after_graces` needs a before-grace on the staff at the cut.", score([bar(v=["C4/2", note("D4/2", graces=items("C4/8"))], context={"clef": [{"name": "treble", "staff": "s"}, {"name": "bass", "at": "2", "staff": "s", "after_graces": True}]})]),
     drop(f"{V}/1/graces"), at=f"{CLEF}/1/after_graces")
case("6.6", "octave-line-without-a-grace", "`after_graces` needs a before-grace on the staff at the cut.", score([bar(v=GRACE)], octave_line=[{"from": "m1", "to": "m1@end", "sign": "8va", "staff": "s", "after_graces": True}]), drop(f"{V}/0/graces"), at="/music/spans/octave_line/0/after_graces")
case("6.6", "pedal-with-only-a-tail-grace", "Tail graces do not count for `after_graces`.", score([bar(v=["C4/2", note("D4/2", graces=items("B3/8"))])], pedal=[{"from": "m1@2", "to": "m1@end", "kind": "damper", "part": "p", "after_graces": True}]),
     drop(f"{V}/1/graces"), put(f"{V}/0/tail_graces", items("B3/8")), at="/music/spans/pedal/0/after_graces")
case("6.6", "clef-after-graces-without-at", "A clef with `after_graces` writes `at`.", score([bar(v=GRACE, context={"clef": [{"name": "treble", "staff": "s"}, {"name": "bass", "at": "0", "staff": "s", "after_graces": True}]}), bar(v=GRACE)]),
     put("/music/measures/1/context", {"clef": [{"name": "bass", "staff": "s", "after_graces": True}]}), at="/music/measures/1/context/clef/0/after_graces", code="INVALID_CONTEXT")
# --- 7 items ----------------------------------------------------------------------------------
case("7.1", "item-of-two-kinds", "An item has exactly one of the keys `note`, `chord`, `tuplet` and `space`.", HALF, put(f"{V}/0/space", "2"), at=f"{V}/0", code="INVALID_JSON")
case("7.1", "item-of-no-kind", "An item has exactly one of the keys `note`, `chord`, `tuplet` and `space`.", HALF, replace(f"{V}/1", {}), code="INVALID_JSON")
case("7.1", "unknown-value", "A written value is one of the list.", PLAIN, replace(f"{V}/0/type", "3"))
for subject, rule, new in (("pitch-malformed", "A pitch is a letter, an accidental and an octave.", "Do4"), ("pitch-with-three-sharps", "A pitch has at most two sharps or two flats.", "C###4"), ("pitch-too-high", "The MIDI number of a pitch is at most 127.", "G#9"), ("pitch-too-low", "The MIDI number of a pitch is at least 0.", "Cb-1")):
    case("7.2", subject, rule, PLAIN, replace(f"{V}/0/note", new))
case("7.2", "note-on-a-staff-of-another-part", "A note stands on a staff of its own part.", score([bar(v=[note("C4/1", staff="s")])], parts=[ONE, SECOND]), replace(f"{V}/0/staff", "u"), code="INVALID_STAFF_REFERENCE")
MEASURE = score([bar(v="r/measure")])
case("7.2", "whole-measure-note", "The value `measure` is only for a rest.", MEASURE, replace(f"{V}/0/note", "C4"), at=f"{V}/0")
KIT = score([bar(v="snare/1")], parts=DRUMS)
I = "/music/parts/0/instruments/0"
case("5.4", "instrument-named-like-a-pitch", "The name of an instrument has not the form of a pitch.", KIT, replace(f"{I}/id", "C10"))
case("5.4", "instrument-named-rest", "An instrument is not called `rest`.", KIT, replace(f"{I}/id", "rest"))
case("5.4", "instrument-far-from-the-staff", "The position of an instrument lies from -32 to 32.", KIT, replace(f"{I}/position", -33))
TAB = score([bar(v="(E2~6,E4~1)/2 r/2")], parts=tablature())
SHOWN = score([bar(v="(E2~6,E4~1)/2 r/2")], parts=tablature("s", "t"))
T = "/music/parts/0/staves/0/tablature"
SHOWS = "/music/parts/0/staves/1/tablature/shows"
case("5.1", "lines-of-a-tablature", "The strings of a tablature are its lines.", TAB, put("/music/parts/0/staves/0/lines", 4))
case("5.5", "tablature-without-strings", "A tablature has at least one string.", score([bar(v="r/1")], parts=tablature()), replace(f"{T}/strings", []))
case("5.5", "string-without-an-octave", "The open strings are pitches.", TAB, replace(f"{T}/strings/3", "D"))
case("5.5", "too-many-strings", "A tablature has at most 32 strings.", TAB, replace(f"{T}/strings", [*STRINGS, *["C2"] * 27]))
case("5.5", "capo-beyond-the-frets", "A capo is at fret 24 at most.", score([bar(v="r/1")], parts=tablature(capo=24)), replace(f"{T}/capo", 25))
case("5.5", "note-without-a-string", "A head on a tablature has a `string`.", TAB, drop(f"{V}/0/chord/1/string"), at=f"{V}/0/chord/1")
case("5.5", "string-beyond-the-last", "The string of a head is one of the tablature.", TAB, replace(f"{V}/0/chord/1/string", 7))
case("5.5", "note-below-its-open-string", "A fret is not negative.", TAB, replace(f"{V}/0/chord/1/note", "D#4"), at=f"{V}/0/chord/1")
case("5.5", "note-below-the-capo", "Frets are counted from the capo.", score([bar(v="F4~1/1")], parts=tablature(capo=1)), replace(f"{T}/capo", 2), at=f"{V}/0")
case("5.5", "drum-on-a-tablature", "An unpitched head does not stand on a tablature.", score([bar(v="E4~1/1")], parts=tablature() | {"instruments": [{"id": "body", "position": 0}]}), replace(f"{V}/0", items("body/1")[0]))
case("5.5", "ossia-note-without-a-string", "An ossia of a tablature is one too.", score([bar(v="E4~1/1", x="E4~2/1")], parts=ossia("merge") | {"staves": tablature()["staves"]}), drop(f"{M}/voices/x/0/string"), at=f"{M}/voices/x/0")
case("5.5", "shown-note-without-a-string", "The heads on a staff that a tablature shows have a `string` too.", SHOWN, drop(f"{V}/0/chord/1/string"), at=f"{V}/0/chord/1")
case("5.5", "note-on-a-tablature-that-shows-a-staff", "A tablature that shows another staff has no heads of its own.", SHOWN, put(f"{V}/0/chord/1/staff", "t"))
case("5.5", "rest-on-a-tablature-that-shows-a-staff", "A tablature that shows another staff has no rests of its own.", SHOWN, put(f"{V}/1/staff", "t"))
case("5.5", "voice-of-a-tablature-that-shows-a-staff", "A tablature that shows another staff has no voices of its own.", score([bar(v="E4~1/1")], parts=tablature("s", "t", voices=(("v", "s"), ("w", "s")))), replace("/music/parts/0/voices/1/staff", "t"))
case("5.5", "ossia-of-a-tablature-that-shows-a-staff", "An ossia is not beside a tablature that shows another staff.", score([bar(v="E4~1/1", x="E4~1/1")], parts=ossia("merge", staves=("s", "t")) | {"staves": tablature("s", "t")["staves"]}), replace("/music/parts/0/ossia/0/staves/0/host", "t"))
case("5.5", "tablature-that-shows-itself", "A tablature shows a staff that is none.", SHOWN, replace(SHOWS, "t"))
case("5.5", "tablature-of-another-part", "A tablature shows a staff of its own part.", score([bar(v="E4~1/1")], parts=[tablature("s", "t"), SECOND]), replace(SHOWS, "u"))
case("5.5", "two-tablatures-of-one-staff", "Two tablatures do not show one staff.", score([bar(v="E4~1/1")], parts=tablature("s", "u", "t")), put("/music/parts/0/staves/1/tablature", {"strings": STRINGS, "shows": "s"}), at=SHOWS.replace("staves/1", "staves/2"), also_at=[SHOWS])
case("5.1", "staff-without-lines", "A staff has at least one line.", KIT, put("/music/parts/0/staves/0/lines", 0))
case("7.2", "instrument-of-another-part", "A note names an instrument of its own part.", score([bar(v="snare/1", x="gong/1")], parts=[DRUMS, SECOND | {"instruments": [{"id": "gong", "position": 0}]}]), replace(f"{V}/0/note", "gong"))
case("7.2", "unknown-instrument", "There are no built-in instruments.", KIT, replace(f"{V}/0/note", "snare_drum"))
case("7.2", "whole-measure-rest-with-dots", "A whole-measure rest has no dots.", MEASURE, put(f"{V}/0/dots", 1), at=f"{V}/0")
case("7.2", "whole-measure-rest-not-at-the-start", "A whole-measure rest starts at the start of the measure.", MEASURE, put(f"{V}/0", {"space": "1"}), at=f"{V}/1")
case("7.2", "whole-measure-rest-in-a-tuplet", "A whole-measure rest does not stand in a tuplet.", TRIPLET, replace(f"{V}/0/items/0", {"note": "rest", "type": "measure"}))
CHORD = score([bar(v=["(a=C4,b=E4,G4)/1"])])
case("7.3", "rest-in-a-chord", "The heads of a chord are notes.", CHORD, replace(f"{V}/0/chord/2/note", "rest"), at=f"{V}/0/chord/2")
case("7.3", "one-instrument-twice", "A chord has no two heads of one instrument on one staff.", score([bar(v="(hihat,snare)/1")], parts=DRUMS), replace(f"{V}/0/chord/1/note", "hihat"), at=f"{V}/0/chord/1")
case("7.3", "empty-chord", "A chord has heads.", CHORD, replace(f"{V}/0/chord", []))
case("7.3", "one-spelling-twice", "A chord has no two heads of one spelling on one staff.", CHORD, replace(f"{V}/0/chord/2/note", "E4"), at=f"{V}/0/chord/2")
case("7.3", "one-pitch-with-one-string", "Two heads of one pitch both name their string.", score([bar(v="(E4~1,E4~2)/1")]), drop(f"{V}/0/chord/1/string"), at=f"{V}/0/chord/1")
case("7.3", "mark-in-both-lists-of-a-one-head-chord", "In a chord with one head, a mark kind stands in one of the two lists only.", score([bar(v=[{"type": "1", "marks": ["accent"], "chord": [{"note": "C4", "marks": ["up_bow"]}]}])]),
     put(f"{V}/0/chord/0/marks/-", "accent"), at=f"{V}/0", code="INVALID_MARK", free=True)
case("7.3", "grace-chord-with-one-head", "A grace chord has at least two heads.", score([bar(v=[note("C4/1", graces=items("(B3,D4)/8"))])]), drop(f"{V}/0/graces/0/chord/1"), at=f"{V}/0/graces/0/chord")
case("7.4", "ratio-malformed", "The ratio of a tuplet is `actual:normal`.", TRIPLET, replace(f"{V}/0/tuplet", "3/2"))
case("7.4", "ratio-sign", "The numbers of a ratio have no sign.", TRIPLET, replace(f"{V}/0/tuplet", "+3:2"))
case("7.4", "tuplet-not-filled", "The items fill the tuplet: they add up to `actual` times one written value.", TRIPLET, replace(f"{V}/0/items", items("C4/8 D4/8 E4/8 F4/8")), at=f"{V}/0")
case("7.4", "tuplet-without-items", "A tuplet has items.", TRIPLET, replace(f"{V}/0/items", []), at=f"{V}/0", code="INVALID_ITEM")
case("7.4", "tuplet-of-spaces", "A tuplet holds more than spaces.", TRIPLET, replace(f"{V}/0/items", items("_1/2 _1/2 _1/2")), at=f"{V}/0")
case("7.4", "inner-tuplet-of-spaces", "A tuplet at any depth holds more than spaces.", score([bar(v=[tuplet("3:2", ["C4/4", tuplet("3:2", "D4/8 E4/8 F4/8"), "G4/4"])])]), replace(f"{V}/0/items/1/items", items("_1/2 _1/2 _1/2")), at=f"{V}/0/items/1")
CROSS = part(staves=("s", "t", "u"), voices=(("v", "s"),))
ACROSS = score([bar(**treble("s", "t", "u"), v=[tuplet("3:2", ["C4/8", note("D4/8", staff="t"), "E4/8"])])], parts=CROSS)
case("7.4", "tuplet-on-distant-staves", "A cross-staff tuplet uses two adjacent staves.", ACROSS, replace(f"{V}/0/items/1/staff", "u"), at=f"{V}/0")
case("7.4", "tuplet-on-three-staves", "A cross-staff tuplet uses exactly two staves.", ACROSS, put(f"{V}/0/items/2/staff", "u"), at=f"{V}/0")
case("7.4", "divided-chord-in-a-cross-staff-tuplet", "Each chord of a cross-staff tuplet is on one staff.", score([bar(**treble("s", "t", "u"), v=[tuplet("3:2", ["(C4,E4)/8", note("D4/8", staff="t"), "E4/8"])])], parts=CROSS), put(f"{V}/0/items/0/chord/0/staff", "t"), at=f"{V}/0")
GRACED = score([bar(v=[note("C4/1", graces=[note("B3/8", slash=True)])])])
G = f"{V}/0/graces/0"
case("7.5", "slash-without-a-stem", "A grace of a value without a stem has no slash.", GRACED, replace(f"{G}/type", "1"), at=f"{G}/slash")
case("7.5", "rest-as-a-grace", "A grace is a note or chord, not a rest.", GRACED, replace(G, {"note": "rest", "type": "8"}))
case("7.5", "space-as-a-grace", "A grace is a note or chord, not a space.", GRACED, replace(G, {"space": "1/2"}))
case("7.5", "tuplet-as-a-grace", "A grace is a note or chord, not a tuplet.", GRACED, replace(G, tuplet("3:2", "C4/8 D4/8 E4/8")))
case("7.5", "grace-of-a-grace", "A grace has no graces.", GRACED, put(f"{G}/graces", items("A3/8")), at=G)
case("7.5", "cue-grace", "A grace is not a cue note of its own.", GRACED, put(f"{G}/cue", True), at=G)
case("7.5", "cue-head-in-a-grace-chord", "A head of a grace chord is not a cue head of its own.", score([bar(v=[note("C4/1", graces=items("(B3,D4)/8"))])]), put(f"{G}/chord/0/cue", True), at=G)
case("7.5", "passes-on-a-grace", "A grace has no `times`; it follows its host.", GRACED, put(f"{G}/times", [1]), at=G)
case("7.5", "graces-of-a-space", "The host of a grace is not a space.", HALF, put(f"{V}/1/graces", items("B3/8")), code="INVALID_JSON")
case("7.6", "space-of-zero", "The length of a space is positive.", HALF, replace(f"{V}/1/space", "0"))
FINGER = score([bar(v=[note("C4/2", fingering="1 5-4"), "r/2"])])
for subject, rule, new in (("empty-fingering", "A fingering is not empty.", ""), ("digit-6", "An entry has the digits 0 to 5.", "6"), ("two-spaces", "Entries are separated by single spaces.", "1  2"), ("change-without-a-finger", "A hyphen stands between two digits.", "1-")):
    case("7.7", subject, rule, FINGER, replace(f"{V}/0/fingering", new))
case("7.7", "fingering-on-a-rest", "A fingering is not on a rest.", FINGER, put(f"{V}/1/fingering", "1"))
STRUNG = score([bar(v="(C4~2,E4~1)/2 r/2")])
case("7.7", "string-zero", "Strings are counted from 1.", STRUNG, replace(f"{V}/0/chord/0/string", 0))
case("7.7", "string-of-a-rest", "A rest has no `string`.", STRUNG, put(f"{V}/1/string", 1))
case("7.7", "string-of-a-drum", "An unpitched head has no `string`.", KIT, put(f"{V}/0/string", 1))
case("7.7", "one-string-twice", "Two heads of a chord are not on one string.", STRUNG, replace(f"{V}/0/chord/1/string", 2), at=f"{V}/0/chord/1")
# --- 8 marks ----------------------------------------------------------------------------------
MARKS = score([bar(v=[note("C4/2", marks=["accent", {"fermata": {"shape": "short"}}]), "r/2"])])
case("8.1", "kind-twice", "Each kind of mark appears at most once in a list.", MARKS, put(f"{V}/0/marks/-", "accent"))
case("8.1", "mark-with-two-keys", "A mark object has exactly one key.", MARKS, replace(f"{V}/0/marks/1", {"fermata": {"shape": "short"}, "trill": {}}))
case("8.1", "unknown-mark", "A mark is one of the listed kinds.", MARKS, replace(f"{V}/0/marks/0", "marcato"))
case("8.1", "parameters-of-a-mark-without-any", "A mark has only the parameters of its kind.", MARKS, replace(f"{V}/0/marks/0", {"accent": {"shape": "long"}}))
CHORDED = score([bar(v=[{"type": "1", "marks": ["accent"], "chord": [{"note": "C4", "marks": ["up_bow"]}, {"note": "E4"}]}])])
case("8.1", "head-mark-on-a-chord", "Technical marks and ornaments stand on a head of the chord.", CHORDED, put(f"{V}/0/marks/-", "down_bow"), at=f"{V}/0/marks")
case("8.1", "chord-mark-on-a-head", "Articulations and fermatas stand on the chord, not on a head.", CHORDED, put(f"{V}/0/chord/0/marks/-", "staccato"), at=f"{V}/0/chord/0/marks")
case("8.1", "articulation-on-a-rest", "A rest has no marks but `fermata`, `breath_mark` and `caesura`.", MARKS, put(f"{V}/1/marks", ["staccato"]), at=f"{V}/1/marks")
case("8.1", "ornament-on-a-rest", "A rest has no marks but `fermata`, `breath_mark` and `caesura`.", MARKS, put(f"{V}/1/marks", ["trill"]), at=f"{V}/1/marks")
case("8.1", "articulation-on-a-barline", "A barline has no mark but `fermata`.", score([bar(v="C4/1", barlines=[{"marks": ["fermata"]}])]), replace(f"{M}/barlines/0/marks/0", "accent"), at=f"{M}/barlines/0/marks")
case("8.2", "fermata-shape", "The shape of a fermata is one of five.", score([bar(v=[note("C4/1", marks=[{"fermata": {"shape": "long"}}])])]), replace(f"{V}/0/marks/0/fermata/shape", "square"), code="INVALID_MARK INVALID_JSON")
case("8.2", "articulation-without-texts", "`other_articulation` has at least one text.", score([bar(v=[note("C4/1", marks=[{"other_articulation": {"texts": ["x"]}}])])]), replace(f"{V}/0/marks/0/other_articulation/texts", []))
ORNAMENT = score([bar(v=[note("C4/1", marks=[{"mordent": {"accidental": "sharp", "approach": "above"}}, {"accidental_mark": {"accidental": "sori"}}])])])
case("8.2", "ornament-accidental", "The accidental of an ornament is one of five.", ORNAMENT, replace(f"{V}/0/marks/0/mordent/accidental", "sori"), code="INVALID_MARK INVALID_JSON")
case("8.2", "ornament-side", "The approach of a mordent is `above` or `below`.", ORNAMENT, replace(f"{V}/0/marks/0/mordent/approach", "left"), code="INVALID_MARK INVALID_JSON")
case("8.2", "accidental-mark-without-an-accidental", "An `accidental_mark` has an accidental.", ORNAMENT, replace(f"{V}/0/marks/1", {"accidental_mark": {}}), code="INVALID_MARK INVALID_JSON")
case("8.2", "accidental-mark", "`accidental_mark` takes an accidental of the list.", ORNAMENT, replace(f"{V}/0/marks/1/accidental_mark/accidental", "sharp_4"))
# --- 9 directions -----------------------------------------------------------------------------
DYN = score([bar(v="C4/1", directions={"dynamic": [{"id": "d1", "value": "p"}, {"id": "d2", "at": "2", "value": "f"}, {"return_to": "d1", "at": "3", "text": "come prima"}]})])
D = f"{M}/directions/dynamic"
case("9.2", "dynamic-without-value", "A dynamic without `return_to` has a value.", DYN, replace(f"{D}/1", {"id": "d2", "at": "2", "text": "forte"}))
case("9.2", "unknown-dynamic", "The value of a dynamic is one of the list.", DYN, replace(f"{D}/1/value", "fortissimo"))
case("9.2", "return-with-a-value", "A return has no value.", DYN, put(f"{D}/2/value", "p"), at=f"{D}/2")
case("9.2", "return-without-text", "A return has a text.", DYN, drop(f"{D}/2/text"), at=f"{D}/2")
case("9.2", "return-to-a-later-dynamic", "The dynamic to return to comes before the return.", DYN, replace(f"{D}/2/at", "1"), replace(f"{D}/2/return_to", "d2"), at=f"{D}/2/return_to")
case("9.2", "return-to-another-scope", "The dynamic to return to has the same scope.", DYN, put(f"{D}/0/scope", "s"), at=f"{D}/2/return_to")
TEMPO = score([bar(v="C4/1", directions={"tempo": [{"id": "t1", "text": "Allegro ${auto}", "bpm": 120}, {"id": "t2", "at": "1", "text": "rit."}, {"return_to": "t1", "at": "2", "text": "a tempo"}, {"at": "3", "beat": "4.", "equals": "4"}]})])
T = f"{M}/directions/tempo"
case("9.3", "tempo-without-content", "A tempo mark has at least one of `text`, `bpm` and `equals`.", TEMPO, replace(f"{T}/1", {"id": "t2", "at": "1"}))
case("9.3", "bpm-zero", "`bpm` is positive.", TEMPO, replace(f"{T}/0/bpm", 0))
case("9.3", "bpm-and-equation", "`bpm` and `equals` are not both written.", TEMPO, put(f"{T}/3/bpm", 60), at=f"{T}/3")
case("9.3", "beat-without-a-metronome-mark", "A `beat` other than a quarter needs `bpm` or `equals`.", TEMPO, put(f"{T}/1/beat", "2"), at=f"{T}/1")
case("9.3", "beat-of-a-whole-measure", "A beat is a written value other than `measure`.", TEMPO, replace(f"{T}/3/beat", "measure"), code="INVALID_NOTATED_DURATION")
case("9.3", "text-without-the-metronome-mark", "The text of a metronome mark contains `${auto}`.", TEMPO, replace(f"{T}/0/text", "Allegro"))
case("9.3", "escaped-placeholder", "The escaped `$${auto}` does not count as `${auto}`.", TEMPO, replace(f"{T}/0/text", "Allegro $${auto}"))
case("9.3", "tempo-return-without-text", "A return has a text.", TEMPO, drop(f"{T}/2/text"), at=f"{T}/2")
case("9.3", "tempo-return-with-bpm", "A return has no `bpm` and no `equals`.", TEMPO, put(f"{T}/2/bpm", 120), replace(f"{T}/2/text", "a tempo ${auto}"), at=f"{T}/2")
case("9.3", "return-to-a-later-tempo", "The tempo to return to comes before the return.", TEMPO, put(f"{T}/3/id", "t4"), replace(f"{T}/2/return_to", "t4"), at=f"{T}/2/return_to")
HARMONY = score([bar(v="C4/1", directions={"harmony": [{"staff": "s", "value": "C7(b9)"}]})])
for subject, rule, new in (
    ("modification-without-brackets", "Modifications stand in brackets.", "C7b9"), ("unknown-quality", "The quality of a chord symbol is one of the list.", "Cmaj5"), ("degree-zero", "A degree is from 1 to 99.", "C7(b0)"), ("degree-with-leading-zero", "A degree has no leading zero.", "C(add02)"),
    ("addition-with-plus-sign", "No other spelling of a degree is accepted.", "C(add+5)"), ("modification-twice", "The same modification is not written twice.", "C7(b9,b9)"), ("degree-omitted-and-altered", "A degree is not both omitted and altered.", "C7(b5,omit5)"),
    ("two-readings", "A value that can be read in two ways is refused: `Do7` could be C7 or Ddim7.", "Do7"), ("bass-with-octave", "Root and bass have no octave.", "C/E3")):
    case("9.4", subject, rule, HARMONY, replace(f"{M}/directions/harmony/0/value", new))
FIGURES = score([bar(v="C4/1", directions={"figured_bass": [{"staff": "s", "figures": [{"prefix": "#", "number": "6"}, {"number": "4", "extend": "start"}]}]})])
F = f"{M}/directions/figured_bass/0/figures"
case("9.5", "no-figures", "A figured bass has at least one figure.", FIGURES, replace(F, []), at=f"{M}/directions/figured_bass/0")
case("9.5", "empty-figure", "A figure has at least one of its fields.", FIGURES, replace(f"{F}/1", {}))
case("9.5", "blank-prefix", "The parts of a figure are plain strings and not blank.", FIGURES, replace(f"{F}/0/prefix", " "))
case("9.5", "unknown-extension", "`extend` is `start`, `continue` or `stop`.", FIGURES, replace(f"{F}/1/extend", "end"))
# --- 10 spans ---------------------------------------------------------------------------------
S = "/music/spans"
case("10.1", "hairpin-backwards", "`from` comes before `to`.", HAIRPIN, replace(f"{S}/hairpin/0/from", "m2@3"), at=f"{S}/hairpin/0")
case("10.1", "hairpin-without-length", "A span has a positive length: `m1@end` and `m2` are one moment.", HAIRPIN, replace(f"{S}/hairpin/0/from", "m1@end"), replace(f"{S}/hairpin/0/to", "m2"), at=f"{S}/hairpin/0")
case("10.1", "line-backwards", "`from` comes before `to`.", score([bar(v="C4/1"), bar(v="D4/1")], line=[{"from": "m1", "to": "m2"}]), replace(f"{S}/line/0/from", "m2@2"), at=f"{S}/line/0")
SLUR = score([bar(v="a=C4/4 b=D4/4 c=E4/4 r=r/4", w="k=E3/1", x="y=C3/1")], parts=[TWO, SECOND], slur=[{"from": "a", "to": "b"}])
case("10.1", "end-of-a-note-in-a-slur", "`n@end` stands only in glissandos, slides, hammer-ons and pull-offs.", SLUR, replace(f"{S}/slur/0/from", "a@end"), code="INVALID_ANCHOR_POSITION INVALID_NOTATION_SPAN")
RESTS = score([bar(v="q=r/4 a=C4/4 b=D4/4 r=r/4")], slur=[{"from": "a", "to": "r"}], glissando=[{"from": "a", "to": "b"}])
case("10.1", "slur-between-two-rests", "One end of a slur may be a rest, not both.", RESTS, replace(f"{S}/slur/0/from", "q"), at=f"{S}/slur/0", code="INVALID_SLUR")
case("10.1", "glissando-to-a-rest", "The ends of a glissando are heads.", RESTS, replace(f"{S}/glissando/0/to", "r"), code="INVALID_ANCHOR_EVENT")
case("10.2", "tie-between-two-instruments", "A tie joins two heads of one instrument.", score([bar(v="a=snare/4 b=snare/4 c=kick/2")], parts=DRUMS, tie=[{"from": "a", "to": "b"}]), replace(f"{S}/tie/0/to", "c"), at=f"{S}/tie/0")
case("10.1", "slur-from-a-note-to-itself", "A note is not joined to itself.", SLUR, replace(f"{S}/slur/0/to", "a"), at=f"{S}/slur/0", code="INVALID_SLUR")
case("10.1", "slur-into-another-part", "The ends of a slur lie in one part.", SLUR, replace(f"{S}/slur/0/to", "y"), at=f"{S}/slur/0", code="INVALID_SLUR")
OCTAVES = score([bar(v="C5/1"), bar(v="D5/1")], octave_line=[{"from": "m1", "to": "m2", "sign": "8va", "staff": "s"}, {"from": "m2", "to": "m2@end", "sign": "15ma", "staff": "s"}])
case("10.1", "overlapping-octave-lines", "Octave lines on one staff do not overlap.", OCTAVES, replace(f"{S}/octave_line/1/from", "m1@2"), at=f"{S}/octave_line/1")
TIE = score([bar(v="a=C4/2 b=C4/2", w="c=E4/2 d=C4/2", x="y=C4/1")], parts=[TWO, SECOND], tie=[{"from": "a", "to": "b"}])
case("10.1", "tie-from-a-note-to-itself", "A note is not joined to itself, also when a repeat brings it back.", score([bar(v="a=C4/1"), bar(v="b=C4/1")], repeat=[{"measures": ["m1", "m2"]}], tie=[{"from": "a", "to": "b"}]), replace(f"{S}/tie/0", {"from": "a", "to": "a"}), code="INVALID_TIE")
case("10.2", "tie-between-two-keys", "The ends of a tie have the same key.", score([bar(v="a=C4/2 b=C4/2")], tie=[{"from": "a", "to": "b"}]), replace(f"{V}/1/note", "D4"), at=f"{S}/tie/0")
case("10.2", "tie-to-a-cue-note", "The ends of a tie both sound or are both cue heads.", TIE, put(f"{V}/1/cue", True), at=f"{S}/tie/0")
case("10.2", "tie-into-another-part", "The ends of a tie lie in one part.", TIE, replace(f"{S}/tie/0/to", "y"), at=f"{S}/tie/0")
LINES = score([bar(v="a=C4/2 b=D4/2", w="c=E4/2 d=F4/2")], parts=TWO, glissando=[{"from": "a", "to": "b"}], voice_leading=[{"from": "a", "to": "d"}])
case("10.3", "glissando-backwards", "The start of a glissando comes strictly before its end.", LINES, replace(f"{S}/glissando/0", {"from": "b", "to": "a"}))
case("10.3", "glissando-at-one-moment", "Two heads at one moment are neither before nor after each other.", LINES, replace(f"{S}/glissando/0/to", "c"), at=f"{S}/glissando/0")
case("10.3", "voice-leading-at-one-moment", "The end of a voice-leading line is at a later moment.", LINES, replace(f"{S}/voice_leading/0/to", "c"), at=f"{S}/voice_leading/0")
ROLL = score([bar(v=["(a=C4,b=E4)/2", note("(f=D4,g=F4)/2", graces=items("(h=C4,i=E4)/8"))], w="(c=C3,d=G3)/1", x="y=C2/1")], parts=[PIANO, SECOND], arpeggio=[{"bottom": "c", "top": "b"}])
case("10.4", "arpeggio-of-two-moments", "The ends of an arpeggio stand at the same cut.", ROLL, replace(f"{S}/arpeggio/0/top", "g"), at=f"{S}/arpeggio/0")
case("10.4", "arpeggio-of-a-grace-and-a-main-note", "The ends of an arpeggio are both main heads or both graces.", ROLL, replace(f"{S}/arpeggio/0", {"bottom": "i", "top": "f"}))
case("10.4", "arpeggio-into-another-part", "The ends of an arpeggio lie in one part.", ROLL, replace(f"{S}/arpeggio/0/bottom", "y"), at=f"{S}/arpeggio/0")
case("10.4", "head-in-two-brackets", "No head is a member of two arpeggios or brackets.", ROLL, put(f"{S}/non_arpeggiate", [{"bottom": "a", "top": "b"}]), at=f"{S}/non_arpeggiate/0")
SHAKE = score([bar(v="a=C4/2 b=E4/2 (c=D4,d=F4)/4 e=C4/4"), bar(v="f=C4/1", w="g=E3/2 h=G3/2")], parts=TWO, tremolo=[{"from": "a", "to": "b", "slashes": 2}])
case("10.5", "slashes-out-of-range", "A tremolo has 1 to 8 slashes.", SHAKE, replace(f"{S}/tremolo/0/slashes", 9))
case("10.5", "strokes-not-whole", "The number of strokes is an integer.", score([bar(v="a=C4/4... r/8")], tremolo=[{"from": "a", "slashes": 3}]), replace(f"{S}/tremolo/0/slashes", 2), at=f"{S}/tremolo/0")
case("10.5", "one-item-in-two-tremolos", "An item is a member of one tremolo.", SHAKE, put(f"{S}/tremolo/-", {"from": "b", "slashes": 1}))
case("10.5", "tremolo-from-another-head", "A tremolo names the representative head of a chord.", SHAKE, put(f"{S}/tremolo/-", {"from": "d", "slashes": 1}))
case("10.5", "tremolo-of-distant-notes", "The two notes of a tremolo follow each other.", score([bar(v="a=C4/4 r/4 b=E4/4 r/4")], tremolo=[{"from": "a", "slashes": 2}]), put(f"{S}/tremolo/0/to", "b"), at=f"{S}/tremolo/0")
case("10.5", "tremolo-of-different-values", "The two notes of a tremolo have the same written value.", score([bar(v="a=C4/4 b=E4/8 r/8 r/2")], tremolo=[{"from": "a", "slashes": 2}]), put(f"{S}/tremolo/0/to", "b"), at=f"{S}/tremolo/0")
case("10.5", "tremolo-between-two-voices", "The two notes of a tremolo are in one voice.", score([bar(v="a=C4/4 r/2.", w="r/8 b=E4/4 r/2")], parts=TWO, tremolo=[{"from": "a", "slashes": 2}]), put(f"{S}/tremolo/0/to", "b"), at=f"{S}/tremolo/0")
RATIOS = lambda ratio, rest: score([bar(v=[tuplet("3:2", "C4/8 D4/8 a=E4/4"), tuplet(ratio, "b=F4/4 " + "G4/8 " * rest), "r/4"])], tremolo=[{"from": "a", "to": "b", "slashes": 2}])
case("10.5", "tremolo-between-two-ratios", "The two notes of a tremolo have the same scaling by the tuplets around them and equal durations.", RATIOS("3:2", 5), replace(f"{V}/1/tuplet", "5:4"), drop(f"{V}/1/items/5"), at=f"{S}/tremolo/0")
case("10.5", "tremolo-with-passes", "The two notes of a tremolo have no `times`.", SHAKE, put(f"{V}/0/times", [1]), at=f"{S}/tremolo/0", also_at=[f"{V}/0/times"])
case("10.5", "tremolo-of-a-cue-note", "A tremolo has no cue heads.", score([bar(v="a=C4/1")], tremolo=[{"from": "a", "slashes": 2}]), put(f"{V}/0/cue", True), at=f"{S}/tremolo/0")
PEDAL = score([bar(v="C4/1"), bar(v="D4/1")], appearance={"pedal": [{"of": "ped", "style": "bracket"}]}, pedal=[{"id": "ped", "from": "m1", "to": "m2", "kind": "damper", "part": "p", "changes": [{"at": "m1@2"}]}, {"from": "m2", "to": "m2@end", "kind": "damper", "part": "p"}])
P = f"{S}/pedal"
case("10.6", "overlapping-pedals", "Pedals of one kind in one part do not overlap.", PEDAL, replace(f"{P}/1/from", "m1@3"), at=f"{P}/1")
case("10.6", "change-at-the-end", "A change lies strictly between the ends; `m1@end` and `m2` are one moment.", PEDAL, replace(f"{P}/0/changes/0/at", "m1@end"), at=f"{P}/0/changes/0")
case("10.6", "two-changes-at-one-moment", "Changes lie at different moments.", PEDAL, put(f"{P}/0/changes/-", {"at": "m1@4/2"}))
case("10.6", "change-of-a-soft-pedal", "A soft pedal has no changes.", score([bar(v="C4/1"), bar(v="D4/1")], pedal=[{"from": "m1", "to": "m2", "kind": "soft", "part": "p"}]), put(f"{P}/0/changes", [{"at": "m1@2"}]), at=f"{P}/0/changes")
case("10.6", "unknown-pedal", "A pedal is `damper`, `sostenuto` or `soft`.", PEDAL, replace(f"{P}/1/kind", "una_corda"))
case("10.7", "unknown-octave-sign", "The sign of an octave line is one of six.", OCTAVES, replace(f"{S}/octave_line/0/sign", "8ve"))
# --- 10.8 spans at an ossia -------------------------------------------------------------------
SIDE = score([bar(v="a=C4/2 b=C4/2", x="c=C4/2 d=C4/2"), bar(v="e=D4/1")], parts=ossia("choice"), slur=[{"from": "a", "to": "b"}])
case("10.8", "slur-across-a-choice", "A slur does not join the two sides of a choice.", SIDE, replace(f"{S}/slur/0/to", "d"), at=f"{S}/slur/0")
case("10.8", "slur-out-of-a-decoration", "The ends of a slur at a decoration are on one staff.", score([bar(v="a=C4/2 b=C4/2", x="c=C4/2 d=C4/2")], parts=ossia("decoration"), slur=[{"from": "c", "to": "d"}]), replace(f"{S}/slur/0/from", "a"), at=f"{S}/slur/0")
case("10.8", "arpeggio-out-of-an-ossia", "Both ends of an arpeggio are in the same ossia.", score([bar(v="(a=C4,b=E4)/1", x="(c=G4,d=B4)/1")], parts=ossia("merge"), arpeggio=[{"bottom": "a", "top": "b"}]), replace(f"{S}/arpeggio/0/top", "d"), at=f"{S}/arpeggio/0")
case("10.8", "two-note-tremolo-in-an-ossia", "A tremolo at an ossia has one note.", score([bar(v="C4/2 r/2", x="c=C4/2 d=E4/2")], parts=ossia("merge"), tremolo=[{"from": "c", "slashes": 2}]), put(f"{S}/tremolo/0/to", "d"), at=f"{S}/tremolo/0")
case("10.8", "glissando-in-an-ossia", "A glissando does not touch an ossia.", SIDE, put(f"{S}/glissando", [{"from": "c", "to": "d"}]), at=f"{S}/glissando/0")
case("10.8", "position-line-of-an-ossia", "A position line is not scoped to an ossia.", score([bar(v="C4/1", x="E4/1")], parts=ossia("merge"), line=[{"from": "m1", "to": "m1@end", "scope": "s"}]), replace(f"{S}/line/0/scope", "o"), at=f"{S}/line/0")
case("10.8", "octave-line-beyond-the-range", "An octave line on a member staff lies in the range of the ossia.", score([bar(v="C4/1", x="E4/2")], parts=ossia("decoration"), octave_line=[{"from": "m1", "to": "m1@2", "sign": "8va", "staff": "o"}]), replace(f"{S}/octave_line/0/to", "m1@3"), at=f"{S}/octave_line/0")
OSSIA_HAIRPIN = score([bar(v="C4/1", x="E4/2")], parts=ossia("choice"), hairpin=[{"from": "m1", "to": "m1@2", "kind": "crescendo", "scope": "x"}])
OSSIA_HAIRPIN["music"]["measures"][0]["voices"]["v"] = items("C4/2 C4/2")
H = f"{S}/hairpin/0"
case("10.8", "hairpin-of-an-ossia-staff", "A hairpin is scoped to a voice of the ossia, not to its staff.", OSSIA_HAIRPIN, replace(f"{H}/scope", "o"), at=H)
case("10.8", "hairpin-beyond-the-range", "A hairpin of an ossia voice lies in the range of the ossia.", OSSIA_HAIRPIN, replace(f"{H}/to", "m1@3"), at=H)
case("10.8", "passes-of-a-hairpin-in-a-choice", "A hairpin of an ossia voice has `times` only in a merge.", OSSIA_HAIRPIN, put(f"{H}/times", [1]), at=H)
case("10.8", "passes-of-a-hairpin-of-a-replaced-voice", "A hairpin with `times` of a replaced voice does not overlap the choice.", score([bar(v="C4/2 C4/2", x="E4/2")], parts=ossia("choice"), hairpin=[{"from": "m1@2", "to": "m1@end", "kind": "crescendo", "scope": "v", "times": [1]}]),
     replace(f"{H}/from", "m1@1"), at=H)
# --- 11 routes --------------------------------------------------------------------------------
R = "/music/routes"
ENDINGS = score(FOUR, repeat=[{"measures": ["m1", "m3"], "endings": [{"measures": ["m2", "m2"], "times": [1]}, {"measures": ["m3", "m3"], "times": [2]}]}])
E = f"{R}/repeat/0/endings"
case("11.2", "rounds-zero", "A repeat is played a positive number of times.", score(FOUR, repeat=[{"measures": ["m1", "m3"], "rounds": 3}]), replace(f"{R}/repeat/0/rounds", 0), code="INVALID_ROUTE")
case("11.2", "gap-between-endings", "The endings are contiguous.", score(FOUR, repeat=[{"measures": ["m1", "m4"], "endings": [{"measures": ["m2", "m3"], "times": [1]}, {"measures": ["m4", "m4"], "times": [2]}]}]), replace(f"{E}/0/measures", ["m2", "m2"]), at=E)
case("11.2", "ending-outside-the-repeat", "The endings lie inside the repeat.", ENDINGS, replace(f"{E}/1/measures", ["m3", "m4"]), at=E)
case("11.2", "last-ending-too-short", "The last ending ends where the repeat ends.", ENDINGS, replace(f"{R}/repeat/0/measures", ["m1", "m4"]), at=E)
case("11.2", "pass-in-two-endings", "The passes of two endings do not overlap.", ENDINGS, replace(f"{E}/1/times", [1, 2]), at=E)
case("11.2", "pass-without-an-ending", "The endings cover the passes from 1 to the highest.", ENDINGS, replace(f"{E}/1/times", [3]), at=E)
SIGNED = [bar(v="a=C4/1", directions={"text": [text("sign", words="ad lib.")]}), *FOUR[1:]]
OPTIONAL = score(SIGNED, repeat=[{"measures": ["m1", "m2"], "signs": ["sign"], "rounds": "optional", "endings": [{"measures": ["m1", "m1"], "times": [1]}, {"measures": ["m2", "m2"], "times": [2]}]}])
case("11.2", "three-passes-of-an-optional-repeat", "The endings of an optional repeat have exactly the passes 1 and 2.", OPTIONAL, replace(f"{E}/1/times", [2, 3]), at=E)
case("11.2", "optional-repeat-without-signs", "An optional repeat names its signs.", OPTIONAL, drop(f"{R}/repeat/0/signs"), at=f"{R}/repeat/0", code="INVALID_CHOICE")
OPEN = score(SIGNED, repeat=[{"measures": ["m1", "m3"], "signs": ["sign"], "rounds": "open", "endings": [{"measures": ["m2", "m2"], "text": "vamp", "when": "again"}, {"measures": ["m3", "m3"], "text": "on cue", "when": "exit"}]}])
case("11.2", "exit-before-again", "In an open repeat, the ending `again` comes before `exit`.", OPEN, replace(f"{E}/0/when", "exit"), replace(f"{E}/1/when", "again"), at=E)
case("11.2", "one-ending-of-an-open-repeat", "An open repeat with endings has exactly two.", OPEN, drop(f"{E}/0"), replace(f"{E}/0/measures", ["m2", "m3"]), at=E)
case("11.2", "open-ending-without-text", "An ending of an open repeat has a text.", OPEN, drop(f"{E}/0/text"), at=f"{E}/0", code="INVALID_JSON")
case("11.2", "numbered-ending-of-an-open-repeat", "The endings of an open repeat have `when` and no `times`.", OPEN, replace(f"{E}/0", {"measures": ["m2", "m2"], "times": [1]}), at=E)
NEST = score(FOUR, repeat=[{"measures": ["m1", "m4"], "endings": [{"measures": ["m3", "m3"], "times": [1]}, {"measures": ["m4", "m4"], "times": [2]}]}, {"measures": ["m1", "m2"]}])
NEST["music"]["routes"]["repeat"].reverse()
case("11.2", "crossing-repeats", "Two repeats have no measure in common, or one lies inside the other.", score(FOUR, repeat=[{"measures": ["m1", "m2"]}, {"measures": ["m3", "m4"]}]), replace(f"{R}/repeat/1/measures", ["m2", "m3"]), at=f"{R}/repeat/1")
case("11.2", "two-repeats-of-one-range", "Two repeats do not have the same range.", score(FOUR, repeat=[{"measures": ["m1", "m2"]}, {"measures": ["m3", "m4"]}]), replace(f"{R}/repeat/1/measures", ["m1", "m2"]), at=f"{R}/repeat/1")
case("11.2", "repeat-across-an-ending", "A repeat inside another lies before its endings or in one of them.", NEST, replace(f"{R}/repeat/0/measures", ["m2", "m3"]), at=f"{R}/repeat/0")
JUMP = score([*FOUR[:3], bar(v="d=F4/2 e=G4/2")], target=[{"id": "t", "at": "m4@2", "text": "${coda}"}], jump=[{"to": {"target": "t"}, "at": "m2@end", "text": "To Coda", "times": [2]}, {"to": "start", "at": "m3@end"}])
case("11.3", "jump-without-text", "A jump to a target has a text.", JUMP, drop(f"{R}/jump/0/text"), at=f"{R}/jump/0")
case("11.3", "jump-with-an-empty-text", "The text of a jump is not empty.", JUMP, replace(f"{R}/jump/0/text", ""), code="INVALID_PRINTED_TEXT")
case("11.3", "repeats-played-again-on-the-way-forward", "`con` stands only on a return.", JUMP, put(f"{R}/jump/0/replica", "con"), at=f"{R}/jump/0")
case("11.3", "note-across-a-target", "A note does not cross the cut of a target, nor of a jump.", JUMP, replace("/music/measures/3/voices/v", items("d=F4/1")), at=f"{R}/target/0", also_at=["/music/measures/3/voices/v/0"])
case("11.3", "cue-note-across-a-jump", "A cue note does not cross the cut of a jump either.", score([bar(v="a=C4/2 b=D4/2"), bar(v="C4/1")], jump=[{"to": "end", "at": "m1@2", "times": [2]}, {"to": "start", "at": "m2@end"}]), replace(V, [note("a=C4/1", cue=True)]), at=f"{R}/jump/0", also_at=[f"{V}/0"])
case("11.3", "tuplet-across-a-target-without-a-jump", "The rule holds for every target, also one to which no jump goes.", score([bar(v=["C4/4", tuplet("2:3", "D4/8 E4/8"), "F4/4."])], target=[{"id": "t", "at": "m1@1"}]), replace(f"{R}/target/0/at", "m1@7/4"), at=f"{R}/target/0", also_at=[f"{V}/1"])
case("11.3", "unknown-destination", "A jump goes to `start`, to `end` or to a target.", score(FOUR, jump=[{"to": "start", "at": "m4@end"}]), replace(f"{R}/jump/0/to", "beginning"))
# --- 12 and 13 --------------------------------------------------------------------------------
LEFT = score([bar(v="a=C4/2 b=D4/2", w="c=E3/2 r=r/2", directions={"text": [text("vi")]}), bar(v=[note("d=E4/1", graces=items("g=D4/8"))])], parts=TWO, omissions=[{"from": "m1", "to": "m1@2", "signs": ["vi"], "voices": ["v"]}])
OM = "/music/omissions/0"
case("12.1", "omission-without-length", "The range of an omission has a positive length.", LEFT, replace(f"{OM}/to", "m1"), at=OM, code="INVALID_CHOICE")
case("12.1", "omission-without-voices", "An omission of a range names voices.", LEFT, replace(f"{OM}/voices", []), code="INVALID_CHOICE")
HEADS = score([bar(v="a=C4/2 b=D4/2", w="c=E3/2 r=r/2", directions={"text": [text("vi")]}), bar(v=[note("d=E4/1", graces=items("g=D4/8"))])], parts=TWO, omissions=[{"heads": ["a"], "signs": ["vi"]}])
case("12.1", "omission-of-a-rest", "The heads of an omission are notes.", HEADS, replace(f"{OM}/heads/0", "r"), code="INVALID_CHOICE")
case("12.1", "omission-of-a-grace", "The heads of an omission are main heads, not graces.", HEADS, replace(f"{OM}/heads/0", "g"), code="INVALID_CHOICE", at=OM)
case("12.1", "omission-of-an-ossia-voice", "The voices of an omission are ordinary voices.", score([bar(v="C4/1", x="E4/1", directions={"text": [text("vi")]})], parts=ossia("merge"), omissions=[{"from": "m1", "to": "m1@end", "signs": ["vi"], "voices": ["v"]}]), replace(f"{OM}/voices/0", "x"), code="INVALID_CHOICE", at=OM)
SONG = score([bar(v=["n1=C4/4 n2=D4/4 (n3=E4,n4=G4)/4", note("n5=F4/4", graces=items("g=E4/8"))], w="k=C3/2 r=r/2", x="y=C3/1")], parts=[TWO, SECOND], lyrics={"p": [words(["n1:Glo", "n2:ria"], "n3:in")]})
L = "/lyrics/p/0"
case("13.1", "lyrics-of-an-unknown-part", "The keys of `lyrics` are names of parts.", SONG, put("/lyrics/v", [words("n1:la")]))
for subject, rule, new in (("language-malformed", "A language tag is well-formed.", "en_GB"), ("language-variant-twice", "A language tag has no variant twice.", "de-1996-1996"), ("language-extension-twice", "A language tag has no extension twice.", "en-a-bbb-a-ccc")):
    case("13.1", subject, rule, SONG, put(f"{L}/language", new))
case("13.1", "line-without-words", "A line has words.", SONG, replace(f"{L}/words", []))
case("13.1", "word-without-syllables", "A word has syllables.", SONG, replace(f"{L}/words/1", []))
case("13.1", "syllable-on-a-rest", "A syllable stands on a note.", SONG, replace(f"{L}/words/1/0/note_id", "r"))
case("13.1", "syllable-on-a-grace", "A syllable stands on a main note, not on a grace.", SONG, replace(f"{L}/words/1/0/note_id", "g"))
case("13.1", "syllable-in-another-part", "A syllable stands on a note of its own part.", SONG, replace(f"{L}/words/1/0/note_id", "y"))
case("13.1", "syllables-out-of-order", "The syllables of a line follow the attacks of their notes.", SONG, replace(f"{L}/words/0/0/note_id", "n2"), replace(f"{L}/words/0/1/note_id", "n1"), at=f"{L}/words/0/1", reasons="found again in the notes that the line covers")
case("13.1", "two-syllables-on-one-note", "The syllables of a line stand on different notes.", SONG, replace(f"{L}/words/0/1/note_id", "n1"), at=f"{L}/words/0/1", code="INVALID_LYRIC_ORDER OVERLAPPING_LYRIC_SYLLABLES")
without("13.1", "A chord carries one syllable of a line when the syllable stands on another head than the representative one.", "Two syllables of one line on one chord are also sung at one moment (core, Section 13.4), so the file breaks two rules.")
case("13.1", "syllable-beside-an-unnamed-head", "A syllable on another head of a chord needs a name of the representative head.", score([bar(v="(n3=E4,n4=G4)/1")], lyrics={"p": [words("n4:in")]}), drop(f"{V}/0/chord/0/id"), at=f"{L}/words/0/0/note_id", free=True)
VERSES = score(FOUR, repeat=[{"measures": ["m1", "m2"]}, {"measures": ["m3", "m4"]}], lyrics={"p": [words("a:one", "b:two", times=[2], of=["m1", "m2"])]})
case("13.3", "repeat-without-all-syllables", "`of` names a repeat that contains the notes of all syllables of the line.", VERSES, replace(f"{L}/words/1/0/note_id", "c"), at=f"{L}/of")
DUET = score([bar(v="a=C4/2 b=D4/2", w="c=E3/2 d=F3/2")], parts=TWO, lyrics={"p": [words("a:one", "d:two"), words("c:three", times=[1])]})
case("13.4", "one-line-on-two-notes-at-once", "One line does not sing two syllables at one moment.", DUET, replace(f"{L}/words/1/0/note_id", "c"), at=f"{L}/words/1/0", reasons="one for each of the two lines")
case("13.4", "two-lines-on-one-note", "Two lines of one language group do not sing the same note on one pass.", score([bar(v="a=C4/2 b=D4/2")], lyrics={"p": [words("a:one", times=[1]), words("a:two", times=[2])]}), replace("/lyrics/p/1/times", [1]), at="/lyrics/p/1/words/0/0")
HYMN = score(FOUR, lyrics={"p": [words("a:one", "b:two"), words("a:three", "b:four")]})
case("13.5", "separate-strophic-sections", "Verses that share no measure with the others make separate sections.", score(FOUR, lyrics={"p": [words("a:one", "c:two"), words("a:three", "d:four")]}),
     replace("/lyrics/p", [words("a:one"), words("a:two"), words("c:three", language="de"), words("c:four", language="de")]), at="/lyrics/p/2")
case("13.5", "different-numbers-of-verses", "The parts and languages propose the same number of rounds.", score(FOUR, lyrics={"p": [words("a:one"), words("a:two"), words("a:eins", language="de"), words("a:zwei", language="de")]}),
     put("/lyrics/p/-", words("a:drei", language="de")), at="/lyrics/p/2", also_at=["/lyrics/p/4"])
without("2.5", "An implementation does not misread a file beyond its capacity.", "Capacities differ between implementations.")
without("14.1", "Rules of different rule sets are not mixed.", "This is a rule about programs; no file breaks it.")
without("3.3", "Handles of unnamed records are not written into a score.", "A handle that is written is a name like any other; a reference to one that is not written is core-3.3-unknown-reference.")
