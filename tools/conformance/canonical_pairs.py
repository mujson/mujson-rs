"""Pairs of a file and its canonical form. Each case: section of canonical.md, subject, what the writer
does, and the file as an author wrote it: a document, or a function that changes the canonical text.
The pairs for the tables of Sections 3 and 6 are in cut.json."""
import json

from notation import *
from refuse_annexes import row, styled

M = "/music/measures/0"
CASES = []


def case(section, subject, does, document, change=None):
    """`change` works on the canonical text; without it, the document is written as it stands."""
    CASES.append({"section": section, "subject": subject, "does": does, "document": document, "change": change})


def directions(**tables):
    return score([bar(v="a=C4/2 b=D4/2", directions=tables)])


HAIR = lambda a, b: score([bar(v="C4/1"), bar(v="D4/1")], hairpin=[{"from": a, "to": b, "kind": "crescendo"}])
# --- 2.1 to 2.4 -------------------------------------------------------------------------------
case("2.1", "rational-reduced", "A rational is reduced.", score([bar(v="C4/4 _6/4 D4/4.")]))
case("2.1", "rational-with-signs", "A rational has a positive denominator and no plus sign.", score([bar(v="C4/4 _-3/-2 _+1/2 D4/4")]))
case("2.1", "integer-as-a-fraction", "An integer is written without a denominator.", score([bar(v="C4/4 _02/1 D4/4")]))
case("2.1", "global-cut-at-zero", "The start of a measure is written as the bare name.", HAIR("m1@0", "m2@2"))
case("2.1", "global-cut-at-the-length", "A cut at the length of the measure is written `@end`.", HAIR("m1@2", "m2@4"))
case("2.1", "end-of-a-measure-kept", "The end of a measure is not rewritten as the start of the next.", HAIR("m1", "m1@8/2"))
case("2.1", "local-cut-at-the-length", "A local cut at the length of the measure is written `end`.", directions(text=[text("t", at="4")]))
case("2.1", "clef-after-the-barline", "`m@0` stays as the address of a clef after the barline.", styled(score([bar(v="C4/1", context={"clef": [{"name": "treble", "staff": "s"}, {"name": "bass", "at": "0/1", "staff": "s"}]})]), clef=[row("m1@+0", staff="s", size="cue")]))
case("2.1", "pass-list-ascending", "Pass lists are ascending.", score([bar(v=[note("C4/1", times=[3, 1])])], repeat=[{"measures": ["m1", "m1"], "rounds": 3}]))
case("2.1", "leading-zeros", "Time signatures, beat groups, ratios, pitches and intervals have no leading zeros.", styled(score([bar(v=[tuplet("03:02", "C04/8 D4/8 E4/8"), "F4/2."], context={"transpose": [{"part": "p", "transpose": "-M02"}]})], time="04/4"), time_form=[row("m1", grouping="02+2/04")]))
case("2.1", "unison-downward", "The transposition `-P1` is written `+P1`.", score([bar(v="C4/1", context={"transpose": [{"part": "p", "transpose": "-M2"}]}), bar(v="C4/1", context={"transpose": [{"part": "p", "transpose": "-P1"}]})]))
case("2.1", "ratio-not-reduced", "The ratio of a tuplet is not reduced.", score([bar(v=[tuplet("06:4", "C4/16 D4/16 E4/16 F4/16 G4/16 A4/16"), "B4/2."])]))
case("2.2", "default-cuts", "`at` equal to its default is omitted.", score([bar(v="C4/1", directions={"text": [text("t", at="0")]}, barlines=[{"at": "end", "style": "light_heavy"}])]))
case("2.2", "spaces-joined", "Consecutive spaces are added together.", score([bar(v="C4/4 _1/2 _1/2 D4/2")]))
case("2.2", "spaces-at-the-end", "Spaces at the end of a voice are omitted.", score([bar(v="C4/4 _1 _2")]))
case("2.2", "spaces-at-the-end-of-a-tuplet", "Spaces at the end of a tuplet are kept, and joined.", score([bar(v=[tuplet("3:2", "C4/8 _1/4 _3/4"), "D4/2."])]))
case("2.2", "empty-collections", "Empty optional collections are omitted.", score([bar(v=[note("C4/1", marks=[], graces=[])], w="", context={"clef": []}, directions={}, barlines=[])], parts=TWO, metadata={}, page_texts=[], appearance={"stem": []}, spans={"slur": []}, routes={}, omissions=[], lyrics={"p": []}))
case("2.2", "chord-with-one-head", "A chord with one head becomes a note with the fields and marks of both.", score([bar(v=[{"type": "2", "dots": 1, "marks": ["accent"], "chord": [{"id": "a", "note": "C4", "marks": ["up_bow"], "fingering": "1"}]}, "D4/4"])]))
case("2.2", "mark-without-parameters", "A mark object without parameters becomes the name of the kind.", score([bar(v=[note("C4/1", marks=[{"accent": {}}, {"fermata": {"shape": "normal"}}])])]))
case("2.2", "rounds-given-by-the-endings", "`rounds` equal to the count of the endings is omitted.", score([bar(v="C4/1"), bar(v="D4/1")], repeat=[{"measures": ["m1", "m2"], "rounds": 3, "endings": [{"measures": ["m1", "m1"], "times": [1, 2]}, {"measures": ["m2", "m2"], "times": [3]}]}]))
case("2.2", "unison-at-the-start", "A transposition by a unison at the start of the score is omitted.", score([bar(v="C4/1", context={"transpose": [{"part": "p", "transpose": "+P1"}]})]))
case("2.2", "unison-later", "A transposition by a unison elsewhere is kept.", score([bar(v="C4/1", context={"transpose": [{"part": "p", "transpose": "-M2"}]}), bar(v="C4/1", context={"transpose": [{"part": "p", "transpose": "+P01"}]})]))
GRACES = score([bar(v=[note("a=C4/1", graces=items("g=B3/8 h=D4/8"))])])
case("2.2", "beam-to-the-first-grace", "`depth: 0` at the first item of a grace list is omitted.", styled(GRACES, beam=[row("g", depth=0, size="cue"), row("h", depth=0)]))
case("2.2", "row-that-keeps-only-its-address", "An appearance row that keeps only its address is dropped.", styled(GRACES, beam=[row("g", depth=0)], accidental=[row("a", position="before")]))
FERMATA = score([bar(v=[note("a=C4/1", marks=["fermata"])])])
case("2.2", "label-of-a-hammer-on", "`H` for a hammer-on and `P` for a pull-off are omitted.", styled(score([bar(v="a=C4/2 b=D4/4 c=C4/4")], hammer_on=[{"id": "ho", "from": "a", "to": "b"}], pull_off=[{"id": "po", "from": "b", "to": "c"}]), span=[row("ho", text="H", color="#336699"), row("po", text="P")]))
case("2.2", "fermata-above", "The side `above` of a single fermata is omitted.", styled(FERMATA, mark=[row("a", mark="fermata", placement="above", size="large")]))
case("2.2", "fermata-on-both-sides", "With two rows for a fermata both sides are written.", styled(FERMATA, mark=[row("a", mark="fermata", placement="below"), row("a", mark="fermata", placement="above")]))
case("2.2", "bare-end-barline", "An ordinary end barline without a name, marks or appearance is omitted.", score([bar(v="C4/1", barlines=[{}]), bar(v="D4/1", barlines=[{"at": "end", "style": "regular"}])]))
case("2.2", "end-barline-that-overrides", "An ordinary end barline that overrides a wider one is kept.", score([bar(v="C4/1", x="D4/1", barlines=[{"scope": "u", "style": "regular"}, {"style": "light_heavy"}])], parts=[ONE, SECOND]))
case("2.2", "arpeggio-from-the-top", "The ends of an arpeggio are exchanged when `bottom` is above `top`.", score([bar(v="(a=C4,b=G4)/1")], arpeggio=[{"bottom": "b", "top": "a"}]))
case("2.2", "digits-beside-the-number", "Digits at the edge of a prefix or suffix move into the number.", directions(figured_bass=[{"staff": "s", "figures": [{"prefix": "#6"}, {"prefix": "b1", "number": "0", "suffix": "4+"}]}]))
case("2.2", "syllable-on-another-head", "A syllable moves to the representative head, with its row of appearance.", styled(score([bar(v="(a=C4,b=G4)/1")], lyrics={"p": [words("b:la")]}), lyric=[row("b", line=1, bracketed="round")]))
case("2.2", "fixed-defaults", "Explicit fixed defaults are omitted.", score([bar(v=[note("C4/1", dots=0, cue=False)], context={"clef": [{"name": "treble", "staff": "s", "octave": 0, "after_graces": False}]}), bar(v="D4/1")], jump=[{"to": "start", "optional": False, "at": "m2@end", "times": [1], "replica": "senza"}]))
case("2.2", "fixed-defaults-of-appearance", "Explicit fixed defaults are omitted in appearance too.", styled(score([bar(v="a=C4/1", directions={"text": [text("t")]})]), **{"global": {"stem_policy": "standard", "harmony_style": {"minor": "m"}}}, accidental=[row("a", courtesy=False, position="above")], direction=[row("t", enclosure="none", color="#336699")]))
case("2.2", "relative-defaults-kept", "Values equal to a relative default are the author's and are kept.", styled(score([bar(length="4", numbered=True, v=[note("a=C4/1", staff="s")])], parts=part(name={"value": "Horn", "text": "Horn"})), stem=[row("a", direction="none")]))
case("2.3", "colours", "Colours are in upper case, and an alpha of `FF` is omitted.", styled(score([bar(v="a=C4/2 b=D4/2")]), notehead=[row("a", color="#ff336699"), row("b", color="#80aabbcc")]))
case("2.3", "language-kept", "A language is kept as written.", styled(score([bar(v="a=C4/1", directions={"text": [text("t")]})], lyrics={"p": [words("a:la", language="EN-gb")]}), direction=[row("t", language="de-at", alignment="left")]), lambda t: t.replace('"id": "t", "staff"', '"staff": "s", "id": "t", "staff"').replace('"staff": "s", "id": "t", "staff": "s"', '"staff": "s", "id": "t"'))
for subject, written in (("integer-with-a-fraction", "120.0"), ("integer-with-an-exponent", "1.2e2"), ("trailing-zeros", "72.50"), ("decimal-with-an-exponent", "725e-1"), ("small-decimal", "0.0000015e1"), ("very-small-decimal", "0.00000125")):
    case("2.4", subject, "A tempo number has one spelling.", directions(tempo=[{"bpm": Digits(written)}]))
# --- 2.5 to 2.8 texts -------------------------------------------------------------------------
for subject, does, written in (
    ("white-space-at-the-ends", "White space at the ends of a text is omitted.", " \u00a0dolce\n"), ("white-space-at-the-edge-of-emphasis", "White space at the edge of a run stands outside the emphasis.", "*dolce *e* legato*"),
    ("runs-merged", "Adjacent runs of one emphasis are merged.", "*dolce* *assai*"), ("line-breaks", "CR LF and CR become LF.", "dolce\r\ne\rlegato"), ("inner-white-space-kept", "White space and characters without ink inside the text are kept.", " dolce  \u200be\u00a0legato"),
    ("explicit-glyph-kept", "An explicit glyph is kept, also a synonym.", " ${segnoSerpent1}")):
    case("2.5", subject, does, directions(text=[{"staff": "s", "text": written}]))
case("2.5", "escapes-in-a-text", "A literal asterisk, dollar sign and backslash are escaped, also beside markup; the text means the same when it is read again.",
     directions(text=[{"staff": "s", "text": " a\\\\b \\* $$5 $${auto}"}, {"staff": "s", "at": "1", "text": "*\\* *dolce\\*** $$ **"}, {"staff": "s", "at": "2", "text": " $$${dynamicForte}\\\\"}]))
case("2.5", "default-text-omitted", "A text of only `${auto}` is omitted.", directions(dynamic=[{"value": "p", "text": "${auto}"}], tempo=[{"text": " ${auto}", "bpm": 60}]))
case("2.5", "default-text-kept", "`${auto}` is kept in a label, at a measure, in a tuplet and on an optional cut.", styled(score([bar(v="C4/1"), bar(v=[tuplet("3:2", "a=C4/8 D4/8 E4/8"), "F4/2."], context={"label": [{"part": "p", "name": " ${auto}"}]}), bar(v="G4/1")], parts=part(name={"value": "Horn"}), jump=[{"to": "end", "optional": True, "at": "m3", "text": "${auto} "}]), measure=[row("m2", text="${auto} ")], tuplet=[row("a", depth=1, text=" ${auto}")]))
case("2.5", "empty-texts", "`\"\"` is omitted where it means the same as the omitted field, and kept elsewhere.", styled(score([bar(v="C4/1"), bar(v="D4/1")], parts=part(name={"value": "Horn", "text": "", "abbreviation": ""}), line=[{"from": "m1", "to": "m2", "text": ""}], target=[{"at": "m2", "text": ""}]), measure=[row("m1", text="")]))
case("2.5", "elisions", "The elision of a syllable is written `${lyricsElision}`.", score([bar(v="a=C4/2 b=D4/2")], lyrics={"p": [words("a:me‿un", "b:o${lyricsElisionNarrow}e")]}))
case("2.5", "spread", "The pieces of a spread are cut from the canonical text; white space belongs to the earlier piece.", styled(score([bar(v="C4/1"), bar(v="D4/1")], line=[{"id": "l", "from": "m1", "to": "m2@end", "text": "*cre scen do* "}]), span=[row("l", spread=["*cre", " scen", " do* "])]))
case("2.5", "spread-between-two-emphases", "The asterisks that close emphasis belong to the piece before.", styled(score([bar(v="C4/1"), bar(v="D4/1")], line=[{"id": "l", "from": "m1", "to": "m2@end", "text": "*cre***scen**"}]), span=[row("l", spread=["*cre*", "**scen**"])]))
case("2.7", "brackets-of-a-named-direction", "Brackets around the text of a named object move to `bracketed`.", directions(text=[text("t", words="(*pizz.*)")], dynamic=[{"id": "d", "value": "p", "text": "[${auto}]"}]))
case("2.7", "brackets-of-an-unnamed-direction", "Without a name the brackets stay in the text.", directions(text=[{"staff": "s", "text": " (pizz.)"}]))
case("2.7", "brackets-that-do-not-enclose", "Brackets that do not enclose the whole text stay.", directions(text=[text("t", words=" (a) e (b)")]))
case("2.7", "brackets-with-a-row-already", "Brackets stay when the row already sets `bracketed`.", styled(directions(text=[text("t", words=" (pizz.)")]), direction=[row("t", bracketed="square")]))
case("2.7", "brackets-of-a-syllable", "Brackets around a syllable move to its `lyric` row.", score([bar(v="a=C4/1")], lyrics={"p": [words("a:(la)")]}))
case("2.7", "brackets-of-an-articulation", "Brackets around a custom articulation move to its row.", score([bar(v=[note("a=C4/1", marks=[{"other_articulation": {"texts": ["x", "[y]"]}}])])]))
case("2.7", "brackets-of-an-articulation-of-a-chord", "The row names the representative head of the chord.", score([bar(v=[{"type": "1", "marks": [{"other_articulation": {"texts": ["(x)"]}}], "chord": items("(b=E4,a=C4)/1")[0]["chord"]}])]))
case("2.7", "brackets-of-a-figure", "Brackets as prefix and suffix of a figure move to its row.", directions(figured_bass=[{"id": "fb", "staff": "s", "figures": [{"number": "6"}, {"prefix": "(", "number": "4", "suffix": ")"}]}]))
for subject, written in (("minor-with-a-dash", "C-7"), ("major-with-a-triangle", "CΔ"), ("half-diminished", "Fø"), ("solfege", "Sol7"), ("lower-case", "bb7"), ("flat-signs", "E♭m/B♭"), ("white-space", " C7( #9 , b9 ) "), ("no-for-omit", "C(no3)"), ("no-chord", "NC")):
    case("2.8", f"chord-symbol-{subject}", "A chord symbol has one spelling.", directions(harmony=[{"staff": "s", "value": written}]))
case("2.8", "modifications-ordered", "Modifications are ordered by degree, operation and accidental.", directions(harmony=[{"staff": "s", "value": "C7(omit5,#9,add9,#11,b9)"}]))
case("2.8", "text-of-the-effective-style", "A text that the effective style prints is omitted.", directions(harmony=[{"id": "h", "staff": "s", "value": "Cm7", "text": "Cm7"}]))
case("2.8", "text-of-another-style", "A text that another style prints becomes that style.", directions(harmony=[{"id": "h", "staff": "s", "value": "CmMaj7", "text": "C-Δ7"}]))
for subject, value, written in (("diminished", "Cdim7", "C°7"), ("half-diminished", "Cm7b5", "Cø7"), ("augmented", "Caug7", "C+7")):
    case("2.8", f"text-of-the-style-{subject}", "A text that another style prints becomes that style.", directions(harmony=[{"id": "h", "staff": "s", "value": value, "text": written}]))
case("2.8", "text-of-no-chord", "`N.C.` prints itself in every style.", directions(harmony=[{"staff": "s", "value": "N.C.", "text": "N.C."}]))
case("2.8", "text-of-another-style-without-a-name", "Without a name the text stays.", directions(harmony=[{"staff": "s", "value": "Cm7", "text": " C-7"}]))
# --- 4 layout ---------------------------------------------------------------------------------
PLAIN = score([bar(v=["a=C4/4", note("b=D4/8", graces=items("B3/8 C4/8"), tail_graces=items("E4/16")), "c=E4/8", {"type": "4", "graces": items("F4/8"), "chord": items("(G4,B4)/4")[0]["chord"]}, tuplet("3:2", "C4/8 D4/8 E4/8")])], metadata={"title": "Layout"}, slur=[{"from": "a", "to": "c"}])
case("4.1", "text-of-the-file", "Indentation of two spaces, LF, one line feed at the end.", PLAIN, lambda t: t.replace("\n", "\r\n").replace("  ", "\t") + "\r\n\r\n")
case("4.1", "one-line", "The layout does not depend on that of the input.", PLAIN, lambda t: json.dumps(json.loads(t), ensure_ascii=False, separators=(",", ":")))
case("4.1", "escapes", "Strings have the shortest escapes, and characters beyond ASCII stand for themselves.", score([bar(v="C4/1")], metadata={"title": "Étude 𝄞 a/b \"c\"\\\t\n"}), lambda t: json.dumps(json.loads(t)).replace("a/b", "a\\/b").replace("\\t", "\\u0009") + "\n")
for spare in (0, 1):
    name = "x" * (100 - len('        "name": {"value": "", "abbreviation": "Hn."},') + spare)
    case("4.2", f"object-of-{100 + spare}-characters", "An object stands on one line up to 100 characters, the comma after it included.", score([bar(v="C4/1")], parts=part(name={"value": name, "abbreviation": "Hn."})), lambda t: json.dumps(json.loads(t), ensure_ascii=False))
case("4.2", "width-counts-characters", "The width counts characters, not bytes.", score([bar(v="C4/1")], parts=part(name={"value": "é" * 24 + "𝄞" * 24, "abbreviation": "Hn."})), lambda t: json.dumps(json.loads(t), ensure_ascii=False))
case("4.2", "long-record", "A record stands on one line, however long it is.", directions(text=[text("t", words="molto tranquillo e cantabile, " * 5 + "sempre")]), lambda t: json.dumps(json.loads(t), ensure_ascii=False, indent=4))
case("4.2", "lists-of-a-group", "A note, chord or tuplet writes its lists one item per line.", PLAIN, lambda t: json.dumps(json.loads(t), ensure_ascii=False, indent=2))
# --- several together -------------------------------------------------------------------------
case("1", "several-changes", "Brackets, defaults, cuts, order and spelling in one file.",
     styled(score([bar(v=[{"chord": [{"note": "C04", "id": "a"}], "type": "4"}, "_2/2 b=D4/2"], directions={"text": [{"text": "(*più *) ", "staff": "s", "id": "t", "at": "8/2"}, {"text": "arco", "staff": "s"}], "dynamic": [{"value": "f", "at": "2"}, {"value": "p", "at": "0", "text": "${auto}"}]}),
                   bar(v="c=C4/1", w="")], parts=TWO, hairpin=[{"to": "m2@4", "from": "m1@6/2", "kind": "diminuendo"}, {"from": "m1@0", "to": "m1@2", "kind": "crescendo", "niente": False}], slur=[{"from": "b", "to": "c"}, {"from": "a", "to": "b"}]),
            stem=[row("b", direction="up", color="#ff00aa00"), row("a", direction="down")]))
case("1", "canonical-file", "A canonical file is written back unchanged.", PLAIN, lambda t: t)
# --- 3 ----------------------------------------------------------------------------------------
case("3", "measures-nine-and-ten", "Rows are sorted by the place of a measure, not by its name.", score([bar(v=f"n{i}=C4/1") for i in range(1, 12)], slur=[{"from": "n10", "to": "n11"}, {"from": "n9", "to": "n10"}, {"from": "n1", "to": "n2"}], hairpin=[{"from": "m10", "to": "m11", "kind": "crescendo"}, {"from": "m9", "to": "m10", "kind": "crescendo"}]))
MEMBERS = part(staves=("s", "t"), voices=(("v", "s"), ("w", "t"), ("x", "low"), ("y", "high")), ossia=[{"kind": "merge", "staves": [{"id": "low", "host": "t"}, {"id": "high", "host": "s"}]}])
case("3", "rows-of-member-staves", "The staves of an ossia are sorted by their hosts, and with them their clefs and the ends of an arpeggio over both.", score([bar({"y": "b=E5/1"}, v="C5/1", w="C3/1", x="a=C3/1", context={"clef": [{"name": "treble", "staff": "s"}, {"name": "bass", "staff": "t"}, {"name": "alto", "staff": "low"}, {"name": "treble", "staff": "high"}]})], parts=MEMBERS, arpeggio=[{"bottom": "b", "top": "a"}]))
