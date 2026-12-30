"""Files that break one rule of presentation.md, choices.md or canonical.md; see refuse_core.py."""
from notation import *

M = "/music/measures/0"
V = f"{M}/voices/v"
A = "/appearance"
S = "/music/spans"
R = "/music/routes"


class Document:
    def __init__(self):
        self.CASES, self.BYTES, self.WITHOUT = [], [], []

    def case(self, section, subject, rule, document, *patch, at=None, code=None, free=False, disputed=False, **more):
        self.CASES.append({"free": free, "disputed": disputed, "section": section, "subject": subject, "rule": rule, "document": document, "patch": list(patch), "at": at, "code": code} | more)

    def without(self, section, rule, reason):
        self.WITHOUT.append({"section": section, "rule": rule, "reason": reason})


presentation, choices, canonical = Document(), Document(), Document()
case = presentation.case


def styled(document, **tables):
    return document | {"appearance": tables}


def row(of, **fields):
    return {"of": of} | fields


CHORD = score([bar(v="(a=C4,b=E4)/2 c=D4/2")])
WORDS = score([bar(v="C4/1", directions={"text": [text("t")]})])
# --- 1 and 2 rows and styles ------------------------------------------------------------------
case("1.2", "two-rows-for-one-address", "There are no two rows for one address.", styled(CHORD, notehead=[row("a", shape="x")]), put(f"{A}/notehead/-", row("a", size="cue")), at=f"{A}/notehead/1", code="INVALID_APPEARANCE_PROPERTIES")
case("1.2", "row-without-a-choice", "A row has at least one field besides its address.", styled(CHORD, notehead=[row("a", shape="x")]), drop(f"{A}/notehead/0/shape"), at=f"{A}/notehead/0", code="INVALID_APPEARANCE_PROPERTIES")
case("1.2", "unknown-address", "`of` names a record that exists.", styled(CHORD, notehead=[row("a", shape="x")]), replace(f"{A}/notehead/0/of", "z"))
case("1.2", "address-of-another-kind", "`of` names a record of the type of the table.", styled(CHORD, notehead=[row("a", shape="x")]), replace(f"{A}/notehead/0/of", "v"))
case("1.2", "mark-of-a-chord-at-another-head", "A row for a whole chord addresses it by its representative head.",
     styled(score([bar(v=[{"type": "1", "marks": ["accent"], "chord": items("(a=C4,b=E4)/1")[0]["chord"]}])]), mark=[row("a", mark="accent", size="cue")]), replace(f"{A}/mark/0/of", "b"), at=f"{A}/mark/0", code="INVALID_APPEARANCE_REFERENCE INVALID_APPEARANCE_PROPERTIES")
COLOUR = styled(WORDS, direction=[row("t", color="#336699")])
case("2.1", "malformed-colour", "A colour is `#RRGGBB` or `#AARRGGBB`.", COLOUR, replace(f"{A}/direction/0/color", "red"), code="INVALID_APPEARANCE_PROPERTIES")
case("2.1", "invisible-colour", "A colour is not fully transparent.", COLOUR, replace(f"{A}/direction/0/color", "#00336699"), code="INVALID_APPEARANCE_PROPERTIES")
case("2.1", "unknown-size", "A size is `full`, `cue`, `grace_cue` or `large`.", styled(WORDS, direction=[row("t", size="large")]), replace(f"{A}/direction/0/size", "small"), code="INVALID_APPEARANCE_PROPERTIES INVALID_JSON")
case("2.1", "unknown-font-weight", "The weight of a font is `normal` or `bold`.", styled(WORDS, direction=[row("t", font={"weight": "bold"})]), replace(f"{A}/direction/0/font/weight", "heavy"), code="INVALID_APPEARANCE_PROPERTIES")
case("2.1", "unknown-enclosure", "An enclosure is one of the list.", styled(WORDS, direction=[row("t", enclosure="circle")]), replace(f"{A}/direction/0/enclosure", "cloud"), code="INVALID_APPEARANCE_PROPERTIES")
case("2.1", "font-of-a-stem", "A row has only the style fields of what its table draws.", styled(CHORD, stem=[row("a", direction="up")]), put(f"{A}/stem/0/font", {"weight": "bold"}), code="INVALID_JSON")
ARC = score([bar(v="a=C4/2 b=D4/2"), bar(v="c=E4/1")], slur=[{"id": "sl", "from": "a", "to": "c"}])
case("2.1", "negative-dash", "The length of a dash is not negative.", styled(ARC, span=[row("sl", line_type="dashed", dash_length="1")]), replace(f"{A}/span/0/dash_length", "-1"), code="INVALID_APPEARANCE_PROPERTIES INVALID_RATIONAL")
case("2.1", "enclosure-of-a-time-signature", "A `time_form` row has no `enclosure`.", styled(score([bar(v="C4/1")]), time_form=[row("m1", form="common")]), put(f"{A}/time_form/0/enclosure", "circle"), code="INVALID_JSON")
case("2.2", "unknown-bracket", "Brackets are `round` or `square`.", styled(WORDS, direction=[row("t", bracketed="round")]), replace(f"{A}/direction/0/bracketed", "curly"), code="INVALID_APPEARANCE_PROPERTIES")
case("2.2", "malformed-language", "The language of a text is a language tag.", styled(WORDS, direction=[row("t", language="it")]), replace(f"{A}/direction/0/language", "it_IT"), code="INVALID_APPEARANCE_PROPERTIES INVALID_LYRIC_LANGUAGE")
FREE = score([bar(v="C4/1", length="4")], time="senza_misura")
case("2.3", "empty-time-text", "The text of a time signature is not empty.", styled(FREE, time_form=[row("m1", form={"text": "free"})]), replace(f"{A}/time_form/0/form/text", ""), code="INVALID_TIME_FORM INVALID_PRINTED_TEXT")
case("2.3", "time-text-too-long", "The text of a time signature has at most 64 characters.", styled(FREE, time_form=[row("m1", form={"text": "x" * 64})]), replace(f"{A}/time_form/0/form/text", "x" * 65), code="INVALID_TIME_FORM INVALID_PRINTED_TEXT")
case("2.3", "time-symbol-too-long", "The symbol of a time signature has at most 64 characters.", styled(FREE, time_form=[row("m1", form={"symbol": "X"})]), replace(f"{A}/time_form/0/form/symbol", "X" * 65), code="INVALID_TIME_FORM INVALID_PRINTED_TEXT")
# --- 2.4 glyphs -------------------------------------------------------------------------------
SHARP = score([bar(**treble(), v="a=F#4/2 b=Gb4/2")])
case("2.4", "accidental-glyph", "The glyph of an accidental shows the same accidental.", styled(SHARP, accidental=[row("a", smufl="accidentalSharp")]), replace(f"{A}/accidental/0/smufl", "accidentalFlat"))
case("2.4", "accidental-glyph-with-natural", "An accidental with a natural before it has no glyph of its own.", styled(SHARP, accidental=[row("a", with_natural=True)]), put(f"{A}/accidental/0/smufl", "accidentalSharp"), at=f"{A}/accidental/0", code="INVALID_ACCIDENTAL_SMUFL INVALID_APPEARANCE_SMUFL INVALID_ACCIDENTAL_WITH_NATURAL")
case("2.4", "notehead-glyph", "The glyph of a head has the same shape and fill.", styled(CHORD, notehead=[row("a", smufl="noteheadHalf")]), replace(f"{A}/notehead/0/smufl", "noteheadBlack"))
case("2.4", "notehead-without-a-default-glyph", "A shape without a default glyph has no `smufl`.", styled(CHORD, notehead=[row("a", shape="triangle")]), put(f"{A}/notehead/0/smufl", "noteheadTriangleUpHalf"))
CLEFS = score([bar(context={"clef": [{"name": "alto", "staff": "s"}]}, v="C4/1"), bar(**treble(), v="C4/1")])
case("2.4", "clef-glyph", "The glyph of a clef belongs to its family.", styled(CLEFS, clef=[row("m1", staff="s", smufl="cClefFrench")]), replace(f"{A}/clef/0/smufl", "gClef"))
case("2.4", "clef-without-a-default-glyph", "A C clef with an octave mark, other than one octave down, has no glyph.", styled(CLEFS, clef=[row("m1", staff="s", smufl="cClef")]), put(f"{M}/context/clef/0/octave", 1), at=f"{A}/clef/0/smufl")
MARKED = score([bar(**treble(), v=[note("a=C5/2", marks=["accent", "trill", "scoop"]), "b=D5/2"])])
case("2.4", "mark-glyph", "The glyph of a mark is one of its kind.", styled(MARKED, mark=[row("a", mark="trill", smufl="ornamentTrill")]), replace(f"{A}/mark/0/smufl", "ornamentTurn"))
for mark, allowed, wrong in [
    ("staccatissimo", "articStaccatissimo", "articStaccatissimoStroke"),
    ("spiccato", "articStaccatissimoStroke", "articStaccatissimo"),
    ("spiccato", "articStaccatissimoStroke", "articStaccatissimoWedge"),
]:
    sign = score([bar(**treble(), v=[note("a=C5/1", marks=[mark])])])
    case("2.4", f"{mark}-{wrong.removeprefix('articStaccatissimo').lower() or 'plain'}",
         f"The glyph of {mark} is one of its kind.",
         styled(sign, mark=[row("a", mark=mark, placement="above", smufl=allowed+"Above")]),
         replace(f"{A}/mark/0/smufl", wrong+"Above"))
case("2.4", "mark-without-a-default-glyph", "A mark kind without a default glyph has no `smufl`.", styled(MARKED, mark=[row("a", mark="scoop", size="cue")]), put(f"{A}/mark/0/smufl", "brassScoop"))
SIGN = score([bar(v="C4/1"), bar(v="D4/1")], target=[{"id": "se", "at": "m1", "text": "${segno}"}, {"id": "x", "at": "m2"}])
case("2.4", "route-sign-glyph", "The glyph of a route sign is of the same kind.", styled(SIGN, route_sign=[row("se", smufl="segnoJapanese")]), replace(f"{A}/route_sign/0/smufl", "coda"))
# --- 3.1 the tables ---------------------------------------------------------------------------
REST = score([bar(**treble(), v=["a=C4/4", note("b=D4/8", graces=items("g=C4/8")), "c=E4/8 d=F4/4 r=r/4"])])
case("3.1", "unknown-table", "`appearance` has only the listed tables.", styled(REST, stem=[row("a", direction="up")]), put(f"{A}/flag", [row("a", size="cue")]), code="INVALID_JSON")
case("3.1", "stem-of-a-rest", "A rest has no stem direction `up` or `down`.", styled(REST, stem=[row("a", direction="up")]), replace(f"{A}/stem/0/of", "r"), at=f"{A}/stem/0")
case("3.1", "grace-without-a-stem", "The stem of a grace is not `none`.", styled(REST, stem=[row("g", direction="up")]), replace(f"{A}/stem/0/direction", "none"), at=f"{A}/stem/0")
case("3.1", "beam-deeper-than-the-flags", "The depth of a beam does not exceed the flags of the item.", styled(REST, beam=[row("c", depth=1)]), replace(f"{A}/beam/0/depth", 2), at=f"{A}/beam/0")
case("3.1", "beam-to-the-first-grace", "The first item of a grace list is joined to nothing.", styled(REST, beam=[row("g", color="#336699")]), put(f"{A}/beam/0/depth", 1), at=f"{A}/beam/0")
HOOKS = score([bar(**treble(), v="a=C5/8 b=D5/16 c=E5/16 d=C5/4 r/2")])
case("3.1", "hook-level-above-the-flags", "The level of a hook is at most the flag count.", styled(HOOKS, hook=[row("b", level=2, color="#336699")]), replace(f"{A}/hook/0/level", 3), at=f"{A}/hook/0")
case("3.1", "hook-that-is-a-full-beam", "The side of a hook is given only for an isolated level.", styled(score([bar(**treble(), v="a=C5/8. b=D5/16 r/2.")]), hook=[row("b", level=2, side="left")]), replace(V, items("a=C5/16 b=D5/16 r/8 r/2.")), at=f"{A}/hook/0")
case("3.1", "hook-toward-nothing", "A hook points at a neighbour in the beam.", styled(score([bar(**treble(), v="a=C5/8. b=D5/16 r/2.")]), hook=[row("b", level=2, side="left")]), replace(f"{A}/hook/0/side", "right"), at=f"{A}/hook/0")
case("3.1", "accidental-of-a-rest", "An `accidental` row names a pitched head.", styled(SHARP, accidental=[row("a", courtesy=True)]), replace(V, items("a=r/2 b=Gb4/2")), at=f"{A}/accidental/0/of", code="INVALID_ANCHOR_EVENT INVALID_APPEARANCE_REFERENCE")
case("3.1", "natural-before-a-natural", "`with_natural` is only for a sharp or a flat.", styled(SHARP, accidental=[row("a", with_natural=True)]), replace(f"{V}/0/note", "F4"), at=f"{A}/accidental/0/with_natural")
case("3.1", "position-of-a-pitched-note", "A `position` row names a rest or an unpitched head.", styled(REST, position=[row("r", position=4)]), replace(f"{A}/position/0/of", "a"), code="INVALID_APPEARANCE_REFERENCE")
case("3.1", "position-far-from-the-staff", "A position lies from -32 to 32.", styled(REST, position=[row("r", position=32)]), replace(f"{A}/position/0/position", 33), code="INVALID_APPEARANCE_PROPERTIES")
TUPLET = score([bar(**treble(), v=[tuplet("3:2", "a=C5/8 b=D5/8 c=E5/8"), "r/2."])])
case("3.1", "tuplet-depth-that-does-not-exist", "`depth` is a level of the tuplets at the note.", styled(TUPLET, tuplet=[row("a", depth=1, number="ratio")]), replace(f"{A}/tuplet/0/depth", 2), code="INVALID_APPEARANCE_REFERENCE")
case("3.1", "tuplet-addressed-by-another-note", "A tuplet is addressed by its first note.", styled(TUPLET, tuplet=[row("a", depth=1, number="ratio")]), replace(f"{A}/tuplet/0/of", "b"), at=f"{A}/tuplet/0", code="INVALID_APPEARANCE_REFERENCE")
case("3.1", "display-staff-of-a-slur", "Only certain records have a `display_staff` row; a slur has none.", styled(score([bar(v="a=C4/2 b=D4/2", w="C3/1")], parts=PIANO, slur=[{"id": "sl", "from": "a", "to": "b"}], hairpin=[{"id": "h", "from": "m1", "to": "m1@2", "kind": "crescendo"}]), display_staff=[row("h", staff="t")]), replace(f"{A}/display_staff/0/of", "sl"), code="INVALID_DISPLAY_STAFF INVALID_APPEARANCE_REFERENCE")
FERMATA = score([bar(**treble(), v=[note("a=C5/1", marks=["accent", "fermata"])])])
case("3.1", "two-fermata-rows-without-sides", "With two rows for a fermata, each writes its side.", styled(FERMATA, mark=[row("a", mark="fermata", placement="above", color="#336699"), row("a", mark="fermata", placement="below")]), drop(f"{A}/mark/0/placement"), at=f"{A}/mark/0", code="INVALID_APPEARANCE_PROPERTIES INVALID_APPEARANCE_REFERENCE")
case("3.1", "two-rows-for-an-accent", "Only a fermata has two rows.", styled(FERMATA, mark=[row("a", mark="accent", placement="above")]), put(f"{A}/mark/-", row("a", mark="accent", placement="below")), at=f"{A}/mark/1", code="INVALID_APPEARANCE_PROPERTIES INVALID_APPEARANCE_REFERENCE")
case("3.1", "row-for-a-mark-that-is-not-there", "`mark` names a kind that the head has.", styled(FERMATA, mark=[row("a", mark="accent", size="cue")]), replace(f"{A}/mark/0/mark", "tenuto"), code="INVALID_APPEARANCE_REFERENCE", at=f"{A}/mark/0")
case("3.1", "natural-before-an-accent", "In `mark`, `with_natural` is only for an `accidental_mark`.", styled(FERMATA, mark=[row("a", mark="accent", size="cue")]), put(f"{A}/mark/0/with_natural", True), code="INVALID_APPEARANCE_PROPERTIES INVALID_ACCIDENTAL_WITH_NATURAL")
ENTRIES = score([bar(**treble(), v=[note("a=C5/2", marks=[{"turn": {"accidental": "sharp"}}, {"other_articulation": {"texts": ["x"]}}], fingering="1 2"), "b=D5/2"])], lyrics={"p": [words("a:la")]})
case("3.1", "articulation-text-that-does-not-exist", "`entry` counts the custom articulation texts of the head.", styled(ENTRIES, other_articulation=[row("a", entry=1, size="cue")]), replace(f"{A}/other_articulation/0/entry", 2), code="INVALID_APPEARANCE_REFERENCE", at=f"{A}/other_articulation/0")
case("3.1", "string-number-of-a-head-without-one", "A `string` row names a head with a `string`.", styled(score([bar(v="a=E4~1/2 b=F4/2")]), string=[row("a", size="cue")]), replace(f"{A}/string/0/of", "b"), at=f"{A}/string/0")
case("3.1", "finger-that-does-not-exist", "`entry` counts the entries of the fingering.", styled(ENTRIES, fingering=[row("a", entry=2, size="cue")]), replace(f"{A}/fingering/0/entry", 3), code="INVALID_APPEARANCE_REFERENCE", at=f"{A}/fingering/0")
case("3.1", "ornament-accidental-that-is-not-printed", "The ornament prints the auxiliary accidental that the row names.", styled(ENTRIES, ornament_accidental=[row("a", mark="turn", auxiliary="upper", size="cue")]), replace(f"{A}/ornament_accidental/0/auxiliary", "lower"), code="INVALID_APPEARANCE_REFERENCE", at=f"{A}/ornament_accidental/0")
case("3.1", "lyric-line-that-does-not-exist", "`line` counts the lines of the part.", styled(ENTRIES, lyric=[row("a", line=1, bracketed="round")]), replace(f"{A}/lyric/0/line", 2), code="INVALID_APPEARANCE_REFERENCE", at=f"{A}/lyric/0")
TIMES = score([bar(time="4/4"), bar(), bar(time="3+2/8"), bar(time="2/4+3/8")])
case("5.1", "time-form-without-a-time-signature", "A `time_form` row names a measure that writes a time signature.", styled(TIMES, time_form=[row("m1", form="common")]), replace(f"{A}/time_form/0/of", "m2"), at=f"{A}/time_form/0")
TWOTIMES = score([bar(context={"time": [{"scope": "q", "time": "12/8"}]}), bar(time="6/4"), bar(context={"time": [{"scope": "q", "time": "6/8"}]})], parts=[ONE, SECOND])
case("5.1", "time-form-of-a-part-without-a-time-signature", "A `time_form` row names a measure that writes a time signature for its scope or a wider one.", styled(TWOTIMES, time_form=[row("m3", scope="q", form="none")]), replace(f"{A}/time_form/0/scope", "p"), at=f"{A}/time_form/0")
case("5.1", "time-form-of-the-score-beside-the-time-signature-of-a-part", "A row without `scope` is about the `time` of the measure.", styled(TWOTIMES, time_form=[row("m3", scope="q", form="none")]), drop(f"{A}/time_form/0/scope"), at=f"{A}/time_form/0")
case("3.1", "form-that-does-not-fit-the-time-signature-of-the-row", "The form fits the time signature that the row is about.", styled(TWOTIMES, time_form=[row("m1", scope="q", form={"interchangeable": "3/2"})]), replace(f"{A}/time_form/0/scope", "p"), at=f"{A}/time_form/0")
case("3.1", "common-time-of-an-additive-numerator", "`common` and `cut` are for a single term with a single numerator.", styled(TIMES, time_form=[row("m3", form="single_number")]), replace(f"{A}/time_form/0/form", "common"), at=f"{A}/time_form/0")
case("3.1", "single-number-of-a-composite", "`single_number`, `note` and `dotted_note` are for a single term.", styled(TIMES, time_form=[row("m4", form="none")]), replace(f"{A}/time_form/0/form", "single_number"), at=f"{A}/time_form/0")
case("3.1", "interchangeable-with-another-length", "An interchangeable time signature has the same nominal length.", styled(TIMES, time_form=[row("m1", form={"interchangeable": "2/2"})]), replace(f"{A}/time_form/0/form/interchangeable", "3/4"))
case("3.1", "interchangeable-with-itself", "An interchangeable time signature is another meter.", styled(TIMES, time_form=[row("m1", form={"interchangeable": "2/2"})]), replace(f"{A}/time_form/0/form/interchangeable", "4/4"))
case("3.1", "symbol-for-a-meter", "A free symbol is only for free time.", styled(FREE, time_form=[row("m1", form={"symbol": "X"})]), replace(f"{M}/time", "4/4"), drop(f"{M}/length"), at=f"{A}/time_form/0")
case("3.1", "fraction-for-free-time", "Free time has the forms `none`, `symbol` and `text`.", styled(FREE, time_form=[row("m1", form="none")]), replace(f"{A}/time_form/0/form", "fraction"), at=f"{A}/time_form/0")
case("3.1", "clef-row-that-does-not-exist", "A `clef` row names the place of a clef that is written.", styled(CLEFS, clef=[row("m2", staff="s", size="cue")]), replace(f"{A}/clef/0/of", "m2@1"), at=f"{A}/clef/0", code="INVALID_APPEARANCE_REFERENCE")
KEYED = score([bar(v="C4/1", context={"key": [{"scope": "s", "key": ["F#"]}]})])
case("3.1", "key-row-that-does-not-exist", "A `key` row names the place and the scope of a key signature that is written.", styled(KEYED, key=[row("m1", scope="s", size="cue")]), drop(f"{A}/key/0/scope"), at=f"{A}/key/0", code="INVALID_APPEARANCE_REFERENCE")
LINE = score([bar(v="C4/1"), bar(v="D4/1")], line=[{"id": "l", "from": "m1", "to": "m2@end", "text": "*cre scen do*"}])
SPREAD = styled(LINE, span=[row("l", spread=["*cre ", "scen ", "do*"])])
P = f"{A}/span/0/spread"
case("3.1", "spread-of-another-text", "The pieces of a spread are the text of the line.", SPREAD, replace(f"{P}/2", "di*"), at=P)
case("3.1", "spread-in-one-piece", "A spread has at least two pieces.", SPREAD, replace(P, ["*cre scen do*"]), at=P, code="INVALID_LINE_SPREAD INVALID_APPEARANCE_PROPERTIES INVALID_JSON")
case("3.1", "spread-with-a-blank-piece", "Each piece of a spread has visible content.", styled(score([bar(v="C4/1"), bar(v="D4/1")], line=[{"id": "l", "from": "m1", "to": "m2@end", "text": "cre  do"}]), span=[row("l", spread=["cre  ", "do"])]), replace(P, ["cre ", " ", "do"]), at=P)
case("3.1", "spread-that-cuts-the-markup", "No piece of a spread ends inside the markup.", styled(score([bar(v="C4/1"), bar(v="D4/1")], line=[{"id": "l", "from": "m1", "to": "m2@end", "text": "cre **do**"}]), span=[row("l", spread=["cre ", "**do**"])]), replace(P, ["cre *", "*do**"]), at=P)
case("3.1", "spread-without-a-text", "Only a line with a text has a spread.", SPREAD, drop(f"{S}/line/0/text"), at=P)
PEDAL = score([bar(v="C4/1"), bar(v="D4/1")], pedal=[{"id": "una", "from": "m1", "to": "m2", "kind": "soft", "part": "p"}])
case("3.1", "font-of-a-damper-pedal", "Only a soft pedal in text style has a font.", styled(PEDAL, pedal=[row("una", font={"style": "italic"})]), replace(f"{S}/pedal/0/kind", "damper"), at=f"{A}/pedal/0", code="INVALID_APPEARANCE_PROPERTIES")
case("3.1", "line-end-of-a-pedal", "`line_end` is only for a position line.", styled(PEDAL, span_end=[row("una", end="end", size="cue")]), put(f"{A}/span_end/0/line_end", "up"), code="INVALID_APPEARANCE_PROPERTIES")
case("3.1", "end-of-a-slur", "A `span_end` row names a position line or a pedal.", styled(ARC, span=[row("sl", placement="above")]), put(f"{A}/span_end", [row("sl", end="end", size="cue")]), at=f"{A}/span_end/0", code="INVALID_APPEARANCE_PROPERTIES INVALID_APPEARANCE_REFERENCE")
case("3.1", "tie-that-does-not-exist", "A `tie` row names the two ends of a tie.", styled(score([bar(v="a=C4/2 b=C4/2"), bar(v="c=C4/1")], tie=[{"from": "a", "to": "b"}]), tie=[row("a", to="b", placement="above")]), replace(f"{A}/tie/0/to", "c"), at=f"{A}/tie/0", code="INVALID_APPEARANCE_REFERENCE")
JOINED = score([bar(**treble("s", "t"), v=["a=C4/8", note("b=D4/8", staff="t"), "c=E4/8 d=F4/8 r/2"], w="r/1")], parts=PIANO)
case("3.1", "cross-staff-beam-without-one", "A `cross_staff_beam` row names the first item of a cross-staff group.", styled(JOINED, beam=[row("b", depth=1)], cross_staff_beam=[row("a", placement="below")]), replace(f"{A}/cross_staff_beam/0/of", "c"), at=f"{A}/cross_staff_beam/0", code="INVALID_APPEARANCE_REFERENCE")
PAGE = score([bar(v="C4/1")], parts=part(name={"value": "Horn", "abbreviation": "Hn."}), page_texts=[{"id": "ti", "role": "title", "text": "Study"}])
case("3.1", "two-rows-for-one-label", "The name and the abbreviation of a part have at most one row each.", styled(PAGE, part_label=[row("p", label="name", size="cue")]), put(f"{A}/part_label/-", row("p", label="name", color="#336699")), at=f"{A}/part_label/1", code="INVALID_APPEARANCE_REFERENCE INVALID_APPEARANCE_PROPERTIES")
case("3.1", "page-zero", "Pages are counted from 1.", styled(PAGE, page_text=[row("ti", page=2)]), replace(f"{A}/page_text/0/page", 0), code="INVALID_APPEARANCE_PROPERTIES")
FIGURED = score([bar(v="C4/1", directions={"figured_bass": [{"id": "fb", "staff": "s", "figures": [{"number": "6"}, {"number": "4"}]}]})])
case("3.1", "figure-that-does-not-exist", "`figure` counts the figures of the figured bass.", styled(FIGURED, bass_figure=[row("fb", figure=2, size="cue")]), replace(f"{A}/bass_figure/0/figure", 3), code="INVALID_APPEARANCE_REFERENCE", at=f"{A}/bass_figure/0")
ENDED = score([bar(v="C4/1"), bar(v="D4/1"), bar(v="E4/1")], repeat=[{"measures": ["m1", "m3"], "endings": [{"measures": ["m2", "m2"], "times": [1]}, {"measures": ["m3", "m3"], "times": [2]}]}])
case("3.1", "repeat-row-with-another-range", "A `repeat` row names the first and the last measure of a repeat.", styled(ENDED, repeat=[row("m1", end="m3", repeat_wings="curved")]), replace(f"{A}/repeat/0/end", "m2"), at=f"{A}/repeat/0", code="INVALID_APPEARANCE_REFERENCE")
case("3.1", "ending-with-nothing-printed", "An ending prints its bracket or its label.", styled(ENDED, ending=[row("m2", print_bracket=False)]), put(f"{A}/ending/0/print_label", False), at=f"{A}/ending/0", code="INVALID_APPEARANCE_PROPERTIES")
case("3.1", "sign-that-is-not-printed", "A `route_sign` row names a target or jump that prints something.", styled(SIGN, route_sign=[row("se", size="cue")]), replace(f"{A}/route_sign/0/of", "x"), at=f"{A}/route_sign/0", code="INVALID_APPEARANCE_REFERENCE INVALID_APPEARANCE_PROPERTIES")
# --- 3.2 to 3.6 -------------------------------------------------------------------------------
case("3.2", "stem-addressed-by-another-head", "A stem is addressed by the lowest head of its staff.", styled(CHORD, stem=[row("a", direction="up")]), replace(f"{A}/stem/0/of", "b"), at=f"{A}/stem/0", code="INVALID_APPEARANCE_REFERENCE")
DIVIDED = score([bar(**treble("s", "t"), v=["(a=C4,b=E4)/16", {"type": "16", "chord": [{"id": "c", "note": "D4"}, {"id": "d", "note": "F4"}]}, "r/8 r/2."], w="r/1")], parts=PIANO)
DIVIDED["music"]["measures"][0]["voices"]["v"][0]["chord"][0]["staff"] = "t"
DIVIDED["music"]["measures"][0]["voices"]["v"][1]["chord"][0]["staff"] = "t"
case("3.2", "two-depths-for-one-item", "The beam rows of one item agree on the depth.", styled(DIVIDED, beam=[row("d", depth=0), row("c", depth=0)]), replace(f"{A}/beam/1/depth", 1), at=f"{A}/beam/1", code="CONFLICTING_CHORD_APPEARANCE")
case("3.3", "unknown-shape", "The shape of a head is one of the list.", styled(CHORD, notehead=[row("a", shape="x")]), replace(f"{A}/notehead/0/shape", "star"), code="INVALID_APPEARANCE_PROPERTIES INVALID_JSON")
BAND = score([bar()], parts=[part(own, (f"s{own}",), ()) for own in "pqrs"])
GROUP = styled(BAND, part_group=[{"parts": ["p", "q"], "symbol": "bracket"}, {"parts": ["r", "s"], "symbol": "brace"}])
case("3.5", "group-of-one-part", "A group has at least two parts.", GROUP, replace(f"{A}/part_group/0/parts", ["p"]))
case("3.5", "group-of-distant-parts", "The parts of a group are adjacent.", GROUP, replace(f"{A}/part_group/0/parts", ["p", "r"]), drop(f"{A}/part_group/1"), at=f"{A}/part_group/0")
case("3.5", "group-out-of-order", "The parts of a group stand in written order.", GROUP, replace(f"{A}/part_group/0/parts", ["q", "p"]), at=f"{A}/part_group/0")
case("3.5", "crossing-groups", "Two groups are disjoint, or one contains the other.", GROUP, replace(f"{A}/part_group/1/parts", ["q", "r"]), at=f"{A}/part_group/1")
case("3.5", "two-groups-of-the-same-parts", "Two groups do not have the same parts.", GROUP, replace(f"{A}/part_group/1/parts", ["p", "q"]), at=f"{A}/part_group/1")
case("3.5", "unknown-group-symbol", "The symbol of a group is `bracket`, `brace` or `square`.", GROUP, replace(f"{A}/part_group/0/symbol", "line"), code="INVALID_APPEARANCE_PROPERTIES")
SHARED = score([bar(**treble(), v="a=E5/2 b=D5/2", w="c=C5/2 d=B4/8 e=A4/8 f=B4/4")], parts=TWO)
case("3.6", "shared-stem-at-two-moments", "The items of a shared stem have the same attack.", styled(SHARED, shared_stem=[{"items": ["a", "c"], "direction": "up"}]), replace(f"{A}/shared_stem/0/items/1", "f"), at=f"{A}/shared_stem/0/items")
presentation.without("3.6", "The items of a shared stem are in different voices.", "Two items of one voice are never attacked together, so the file also breaks the rule of the same attack (presentation-3.6-shared-stem-at-two-moments).")
case("3.6", "shared-stem-of-a-whole-note", "The items of a shared stem have stems.", styled(score([bar(**treble(), v="a=E5/2 b=D5/2", w="c=C5/2 r/2")], parts=TWO), shared_stem=[{"items": ["a", "c"]}]), replace(f"{M}/voices/w", items("c=C5/1")), at=f"{A}/shared_stem/0/items")
case("3.6", "shared-stem-with-a-beamed-note", "The items of a shared stem are not beamed.", styled(SHARED, beam=[row("e", depth=1)], shared_stem=[{"items": ["a", "c"], "direction": "up"}]), replace(f"{A}/shared_stem/0/items", ["b", "d"]))
case("3.6", "shared-stem-with-a-stem-row", "An item of a shared stem has no stem of its own.", styled(SHARED, shared_stem=[{"items": ["a", "c"], "direction": "up"}]), put(f"{A}/stem", [row("a", size="cue")]), at=f"{A}/stem/0", code="INVALID_SHARED_STEM INVALID_APPEARANCE_REFERENCE INVALID_APPEARANCE_PROPERTIES")
# --- 4 policies -------------------------------------------------------------------------------
case("4.1", "unknown-policy", "A policy has one of its values.", styled(CHORD, **{"global": {"stem_policy": "force_up"}}), replace(f"{A}/global/stem_policy", "force_left"), code="INVALID_APPEARANCE_PROPERTIES INVALID_JSON")
case("4.3", "pedal-changes-without-a-bracket", "A pedal with changes is printed with a bracket.", styled(score([bar(v="C4/1"), bar(v="D4/1")], pedal=[{"id": "ped", "from": "m1", "to": "m2", "kind": "damper", "part": "p", "changes": [{"at": "m1@2"}]}]), pedal=[row("ped", style="bracket")]), replace(f"{A}/pedal/0/style", "sign"), at=f"{S}/pedal/0")
SYMBOL = score([bar(v="C4/1", directions={"harmony": [{"id": "h", "staff": "s", "value": "Cm7"}]})])
case("4.4", "style-field-that-does-not-apply", "A field of a chord symbol's own style applies to its chord.", styled(SYMBOL, harmony_style=[row("h", minor="minus")]), put(f"{A}/harmony_style/0/major_seventh", "triangle"))
# --- 5 staves ---------------------------------------------------------------------------------
DRUM = score([bar(context={"clef": [{"name": "percussion", "staff": "s"}]}, v="a=snare/2 r/2")], parts=DRUMS)
case("5.2", "pitched-note-under-a-percussion-clef", "A pitched note does not stand under a percussion clef.", DRUM, replace(f"{V}/0/note", "C5"), at="/music/parts/0/staves/0")
case("5.2", "drum-under-a-treble-clef", "An unpitched note does not stand under a pitched clef.", DRUM, replace(f"{M}/context/clef/0/name", "treble"), at="/music/parts/0/staves/0")
case("5.2", "key-signature-of-a-percussion-staff", "A staff with a percussion clef has no key signature of its own.", DRUM, put(f"{M}/context/key", [{"scope": "s", "key": ["F#"]}]), at="/music/parts/0/staves/0")
case("5.2", "pitched-clef-on-one-line", "A pitched clef needs five lines.", score([bar(**treble("s"))]), put("/music/parts/0/staves/0/lines", 1), at=f"{M}/context/clef/0")
case("5.2", "pitched-clef-of-an-ossia-on-one-line", "A member staff of an ossia has the lines of its host.", score([bar(context={"clef": [{"name": "percussion", "staff": "s"}, {"name": "percussion", "staff": "o"}]}, v="snare/1", x="snare/1")], parts=ossia("choice") | {"instruments": DRUMS["instruments"], "staves": [{"id": "s", "lines": 1}]}), replace(f"{M}/context/clef/1/name", "treble"), at=f"{M}/context/clef/1", reasons="the clef and the unpitched note under it")
HORN = score([bar(context={"transpose": [{"part": "p", "transpose": "-A1"}]}, v="A##3/1")])
TAB = score([bar(v="a=E4~1/1")], parts=tablature())
case("5.3", "clef-of-a-tablature", "A tablature has no clef.", TAB, put(f"{M}/context", treble()["context"]), at=f"{M}/context/clef/0")
case("5.3", "key-signature-of-a-tablature", "A tablature has no key signature of its own.", TAB, put(f"{M}/context", {"key": [{"scope": "s", "key": ["F#"]}]}), at=f"{M}/context/key/0")
case("5.3", "octave-line-of-a-tablature", "A tablature has no octave line.", TAB, put("/music/spans", {"octave_line": [{"from": "m1", "to": "m1@end", "sign": "8va", "staff": "s"}]}), at="/music/spans/octave_line/0")
case("5.3", "time-signature-of-a-tablature-that-shows-a-staff", "A tablature that shows another staff has no time signature.", score([bar(v="a=E4~1/1")], parts=tablature("s", "t")), put(f"{M}/context", {"time": [{"scope": "t", "time": "4/4"}]}), at=f"{M}/context/time/0")
case("5.3", "time-form-of-a-tablature-that-shows-a-staff", "A tablature that shows another staff has no time signature.", styled(score([bar(v="a=E4~1/1")], parts=tablature("s", "t")), time_form=[row("m1", scope="s", form="common")]), replace(f"{A}/time_form/0/scope", "t"), at=f"{A}/time_form/0")
case("5.3", "accidental-on-a-tablature", "No accidentals are printed on a tablature.", TAB, put(A, {"accidental": [row("a", courtesy=True)]}), at=f"{A}/accidental/0")
case("5.3", "string-number-on-a-tablature", "No string numbers are printed on a tablature.", TAB, put(A, {"string": [row("a", print=True)]}), at=f"{A}/string/0")
case("5.3", "diamond-on-a-tablature", "A head on a tablature is a fret or a cross.", styled(TAB, notehead=[row("a", shape="x")]), replace(f"{A}/notehead/0/shape", "diamond"), at=f"{A}/notehead/0")
case("5.3", "filled-head-on-a-tablature", "A fret is not filled or open.", TAB, put(A, {"notehead": [row("a", filled=False)]}), at=f"{A}/notehead/0")
case("5.3", "glyph-of-a-head-on-a-tablature", "A fret has no glyph of a notehead.", TAB, put(A, {"notehead": [row("a", smufl="noteheadWhole")]}), at=f"{A}/notehead/0")
case("5.4", "written-triple-sharp", "The written pitch has at most two sharps or two flats.", score([bar(context={"transpose": [{"part": "p", "transpose": "-A1"}]}, v="B4/1")]), replace(f"{V}/0/note", "B##4"))
case("5.4", "written-pitch-too-high", "The MIDI number of the written pitch is at most 127.", score([bar(context={"transpose": [{"part": "p", "transpose": "-P8"}]}, v="G8/1")]), replace(f"{V}/0/note", "A8"))
TRANSPOSED = score([bar(context={"key": [{"key": ["F#"]}], "transpose": [{"part": "p", "transpose": "-M2"}]}, v="C4/1")])
case("5.4", "key-that-is-not-traditional", "A key signature that is transposed is a traditional one.", TRANSPOSED, replace(f"{M}/context/key/0/key", ["F#", "Bb"]), at=f"{M}/context/key/0")
case("5.4", "written-key-too-large", "A written key has at most 14 sharps or flats.", TRANSPOSED, replace(f"{M}/context/key/0/key", ["F#", "C#", "G#", "D#", "A#", "E#", "B#"]), replace(f"{M}/context/transpose/0/transpose", "-AA2"), at=f"{M}/context", code="INVALID_KEY_SIGNATURE")
# --- 6 signs and spans ------------------------------------------------------------------------
PINS = score([bar(v="C4/1", directions={"text": [text("t1"), text("t2", words="more")], "tempo": [{"id": "te", "at": "2", "text": "rit."}]})])
case("6.1", "pin-in-a-group-of-one", "A pin stands in a group of at least two.", styled(PINS, direction=[row("t1", order=1)]), replace(f"{A}/direction/0/of", "te"), at=f"{A}/direction/0/order")
case("6.1", "two-pins-on-one-rank", "Two pins do not have the same rank.", styled(PINS, direction=[row("t1", order=2), row("t2", order=1)]), replace(f"{A}/direction/1/order", 2))
case("6.1", "rank-beyond-the-group", "The rank of a pin is at most the number of items.", styled(PINS, direction=[row("t1", order=2)]), replace(f"{A}/direction/0/order", 3))
case("6.1", "mark-rank-beyond-the-group", "The rank of a pin is at most the number of marks on the side.", styled(FERMATA, mark=[row("a", mark="accent", order=2)]), replace(f"{A}/mark/0/order", 3))
SIDE = score([bar(v="C4/1", x="E4/1", directions={"dynamic": [{"id": "dy", "scope": "x", "value": "p"}], "tempo": [{"id": "te", "bpm": 60}]}), bar(v="D4/1")], parts=ossia("choice", staves=("s", "t")))
case("6.2", "tempo-on-an-ossia-staff", "Only a dynamic or hairpin of an ossia voice is printed on its staff.", styled(SIDE, display_staff=[row("te", staff="t")]), replace(f"{A}/display_staff/0/staff", "o"), at=f"{A}/display_staff/0", code="UNSUPPORTED_OSSIA_CONTENT")
CUT = styled(score([bar(v="C4/1"), bar(v="D4/1")], line=[{"id": "l", "from": "m2", "to": "m2"}]), span=[row("l", line_type="wavy")])
case("6.3", "single-cut-with-two-addresses", "A line at a single cut has the same address at both ends.", CUT, replace(f"{S}/line/0/from", "m1@end"), at=f"{S}/line/0", code="INVALID_NOTATION_SPAN", finder="content reader")
case("6.3", "single-cut-with-a-solid-line", "A line at a single cut is wavy.", CUT, replace(f"{A}/span/0/line_type", "solid"), at=f"{S}/line/0", code="INVALID_NOTATION_SPAN")
case("6.3", "single-cut-without-a-name", "A line at a single cut has a name.", CUT, drop(f"{S}/line/0/id"), drop(A), at=f"{S}/line/0", code="INVALID_NOTATION_SPAN", breaks_too="presentation 6.3: a line at a single cut is wavy, which only a row for its name can say")
DOUBLE = "A span is not written twice."
NOTES2 = lambda **tables: score([bar(v="a=C4/2 b=C4/2")], **tables)
case("6.3", "tie-twice", "There are no two ties with the same ends.", NOTES2(tie=[{"from": "a", "to": "b"}]), put(f"{S}/tie/-", {"from": "a", "to": "b"}), code="DUPLICATE_SPAN")
case("6.3", "slur-twice", DOUBLE, NOTES2(slur=[{"from": "a", "to": "b"}]), put(f"{S}/slur/-", {"from": "a", "to": "b"}), code="DUPLICATE_SPAN")
case("6.3", "span-twice-with-two-names", "A span is not written twice; names do not count.", NOTES2(hairpin=[{"id": "h", "from": "m1", "to": "m1@2", "kind": "crescendo"}]), put(f"{S}/hairpin/-", {"id": "i", "from": "m1", "to": "m1@2", "kind": "crescendo"}), code="DUPLICATE_SPAN")
case("6.3", "slur-twice-by-its-side", "A slur written on the side that another one with the same ends has anyway is the same slur.", styled(score([bar(**treble(), v="a=E4/2 b=F4/2")], slur=[{"id": "x", "from": "a", "to": "b"}, {"from": "a", "to": "b"}]), span=[row("x", placement="above")]), replace(f"{A}/span/0/placement", "below"), at=f"{S}/slur/1", code="DUPLICATE_SPAN")
case("6.3", "span-twice-with-one-appearance", "Two slurs with the same ends and the same rows of appearance are one slur written twice.", styled(NOTES2(slur=[{"id": "x", "from": "a", "to": "b"}, {"id": "y", "from": "a", "to": "b"}]), span=[row("x", placement="above"), row("y", placement="below")]), replace(f"{A}/span/1/placement", "above"), at=f"{S}/slur/1", code="DUPLICATE_SPAN")
SEGMENTS = styled(score([bar(v="a=C4/2 b=D4/2"), bar(v="c=E4/1")], slur=[{"id": "sl", "from": "a", "to": "c"}], octave_line=[{"id": "o", "from": "m1", "to": "m2", "sign": "8va", "staff": "s"}]), span=[row("sl", segments=[{"at": "b"}])])
G = f"{A}/span/0/segments"
case("6.4", "segments-of-an-octave-line", "An octave line has no print segments.", SEGMENTS, replace(f"{A}/span/0", row("o", segments=[{"at": "m1@2"}])), at=G, code="INVALID_APPEARANCE_PROPERTIES")
case("6.4", "segment-at-the-end", "A segment lies strictly inside its span.", SEGMENTS, replace(f"{G}/0/at", "c"), at=G)
case("6.4", "two-segments-at-one-place", "The cuts of the segments are distinct.", SEGMENTS, put(f"{G}/-", {"at": "b"}))
case("6.4", "segment-of-the-wrong-kind", "The segments of a slur are note points.", SEGMENTS, replace(f"{G}/0/at", "m1@2"), code="INVALID_SPAN_SEGMENT INVALID_ANCHOR_EVENT")
OWN = score([bar(v="C4/1", x="E4/1"), bar(v="D4/1")], parts=ossia("choice"))
GLISS = styled(score([bar(v="a=C4/2 b=D4/2")], slide=[{"id": "sd", "from": "a", "to": "b"}], hammer_on=[{"id": "ho", "from": "a", "to": "b"}]), span=[row("ho", text="T")])
case("3.1", "text-of-a-slide-in-appearance", "`text` in a `span` row is for octave lines, hammer-ons and pull-offs.", GLISS, replace(f"{A}/span/0/of", "sd"), at=f"{A}/span/0", code="INVALID_APPEARANCE_PROPERTIES")
case("3.1", "default-text-of-a-slur", "A slur prints no text, so there is no default text for `${auto}` either.", styled(ARC, span=[row("sl", placement="above")]), put(f"{A}/span/0/text", "${auto}"), at=f"{A}/span/0", code="INVALID_APPEARANCE_PROPERTIES")
case("6.5", "ossia-in-grace-size", "The size of an ossia is not `grace_cue`.", styled(OWN, ossia=[row("os", size="full")]), replace(f"{A}/ossia/0/size", "grace_cue"))
case("6.5", "hidden-clef-of-an-ossia", "An ossia with a clef of its own at its start prints it.", styled(score([bar(v="C4/1", x="E4/1", context={"clef": [{"name": "treble", "staff": "s"}, {"name": "bass", "staff": "o"}]}), bar(v="D4/1")], parts=ossia("choice")), ossia=[row("os", side="below")]), put(f"{A}/ossia/0/print_clef", False), at=f"{A}/ossia/0", code="INVALID_OSSIA_TARGET INVALID_APPEARANCE_PROPERTIES")
case("6.5", "merge-on-the-same-staff", "Only a choice is printed on the staff of its host.", styled(score([bar(v="C4/1", x="E4/1")], parts=ossia("merge")), ossia=[row("os", side="below")]), replace(f"{A}/ossia/0/side", "same_staff"), at=f"{A}/ossia/0", code="INVALID_OSSIA_TARGET INVALID_APPEARANCE_PROPERTIES")
SAME = styled(OWN, ossia=[row("os", side="same_staff")])
case("6.5", "clef-of-an-ossia-on-the-same-staff", "An ossia on the staff of its host has no clef of its own.", SAME, put(f"{M}/context", {"clef": [{"name": "bass", "staff": "o"}]}), at=f"{A}/ossia/0", code="INVALID_OSSIA_TARGET INVALID_APPEARANCE_PROPERTIES")
case("6.5", "link-of-an-ossia-on-the-same-staff", "An ossia on the staff of its host has no barline link.", SAME, put(f"{A}/ossia/0/barline_link", "dashed"), at=f"{A}/ossia/0", code="INVALID_OSSIA_TARGET INVALID_APPEARANCE_PROPERTIES")
# --- 8 ----------------------------------------------------------------------------------------
THREE = part(staves=("s", "t", "u"), voices=(("v", "s"),))
GROUPS = styled(score([bar(v="C4/1")]), time_form=[row("m1", grouping="3+3+2/8")])
case("7", "groups-of-another-sum", "The beat groups are together as long as the time signature.", GROUPS, replace(f"{A}/time_form/0/grouping", "3+3+3/8"))
case("7", "group-of-zero", "A beat group is a positive integer.", GROUPS, replace(f"{A}/time_form/0/grouping", "3+0+3+2/8"))
case("7", "groups-without-a-unit", "Beat groups are written like a time signature.", GROUPS, replace(f"{A}/time_form/0/grouping", "3+3+2"))
case("7", "groups-in-free-time", "Free time has no beat groups.", styled(FREE, time_form=[row("m1", form="none")]), put(f"{A}/time_form/0/grouping", "4/4"))
case("7", "groups-of-the-measure-for-a-part-in-another-time-signature", "The groups are as long as the time signature that the row is about.", styled(TWOTIMES, time_form=[row("m1", grouping="2+2/4")]), put(f"{A}/time_form/0/scope", "q"), at=f"{A}/time_form/0")
case("8.4", "cross-staff-beam-over-distant-staves", "A cross-staff group lies on two adjacent staves.", styled(score([bar(**treble("s", "t", "u"), v=["a=C4/8", note("b=D4/8", staff="t"), "r/2."])], parts=THREE), beam=[row("b", depth=1)]), replace(f"{V}/1/staff", "u"), at=V, code="UNSUPPORTED_CROSS_STAFF_BEAM_SCOPE")
case("8.4", "cross-staff-beam-with-a-divided-chord", "Each item of a cross-staff group has its heads on one staff.", styled(score([bar(**treble("s", "t"), v=["b=D4/8", {"type": "8", "chord": [{"id": "a", "note": "C4", "staff": "t"}, {"id": "e", "note": "E4", "staff": "t"}]}, "r/2."], w="r/1")], parts=PIANO), beam=[row("a", depth=1)]), drop(f"{V}/1/chord/1/staff"), at=V, code="UNSUPPORTED_CROSS_STAFF_BEAM_SCOPE")
case("8.5", "one-head-in-two-colours", "Heads that are printed as one do not have different colours.", styled(score([bar(**treble(), v="a=C5/4 r/2.", w="b=C5/4 r/2.")], parts=TWO), notehead=[row("a", color="#336699"), row("b", color="#336699")]), replace(f"{A}/notehead/1/color", "#993333"), at=f"{A}/notehead")
presentation.without("3.1", "A rest does not make a beam deeper for an earlier item through a hook.", "The rule limits how a program computes the capacity of a rest; every file that shows it also breaks a rule on beam depths or hook levels.")
presentation.without("3.2", "The hook rows of one level of one item agree on the side.", "Two portions of one item with an isolated level each need a chord on two staves inside a beam; the file would be the same as for the depth of the beam (presentation-3.2-two-depths-for-one-item) with another field.")
presentation.without("6.5", "A beam does not cross the boundary of an ossia.", "Beams join items of one voice, and a voice belongs to one side; no file can write it.")

# --- choices.md -------------------------------------------------------------------------------
case = choices.case
SIGNS = {"directions": {"text": [text("vi", words="vi-"), text("de", at="2", words="-de")]}}
O = "/music/omissions"
FIVE = [bar(v="a=C4/2 b=D4/2", w="k=C3/1", **SIGNS), bar(v="c=E4/2 d=F4/2", w="l=D3/1"), bar(v="e=G4/1", w="m=E3/1"), bar(v="f=A4/1", w="n=F3/1")]
RANGE = score(FIVE, parts=TWO, omissions=[{"from": "m1", "to": "m2", "signs": ["vi"], "voices": ["v"]}, {"from": "m2", "to": "m3", "signs": ["vi"], "voices": ["v"]}])
case("2.1", "overlapping-choices", "The ranges of two choice points do not overlap.", RANGE, replace(f"{O}/0/to", "m2@2"), at=f"{O}/1")
case("2.1", "overlapping-ossia-choices", "Two ossia choices with a host in common do not overlap.", score([bar() | {"voices": {"v": items("C4/2 D4/2"), "x": items("E4/2"), "y": items("_2 G4/2")}}],
     parts=part(voices=(("v", "s"), ("x", "o"), ("y", "o2")), ossia=[{"kind": "choice", "staves": [{"id": "o", "host": "s"}]}, {"kind": "choice", "staves": [{"id": "o2", "host": "s"}]}])), replace(f"{M}/voices/y", items("G4/2 G4/2")), at="/music/parts/0/ossia/1")
WIDE = score(FIVE, parts=TWO, omissions=[{"from": "m1", "to": "m2", "signs": ["vi"], "voices": ["v", "w"]}])
case("2.2", "several-voices-inside-a-measure", "An omission over several voices starts and ends at measure boundaries.", score([bar(v="a=C4/2 b=D4/2", w="k=C3/2 l=D3/2", **SIGNS), bar(v="E4/1")], parts=TWO, omissions=[{"from": "m1", "to": "m2", "signs": ["vi"], "voices": ["v", "w"]}]), replace(f"{O}/0/to", "m1@2"), at=f"{O}/0")
case("2.2", "voice-twice", "The voices of an omission are distinct.", WIDE, replace(f"{O}/0/voices", ["v", "v"]), at=f"{O}/0")
case("2.2", "omission-that-splits-a-note", "An omission does not split a note.", score([bar(v="a=C4/2 b=D4/2", **SIGNS), bar(v="E4/1")], omissions=[{"from": "m1", "to": "m1@2", "signs": ["vi"], "voices": ["v"]}]), replace(f"{O}/0/to", "m1@3"), at=f"{O}/0")
case("2.2", "omission-without-notes", "An omission contains at least one sounding head.", score([bar(v="a=C4/2 b=D4/2", **SIGNS), bar(v="E4/1")], omissions=[{"from": "m1", "to": "m1@2", "signs": ["vi"], "voices": ["v"]}]), replace(f"{V}/0/note", "rest"), at=f"{O}/0")
LIST = score([bar(v="a=C4/2 b=D4/2", w=[note("k=C3/1", cue=True)], **SIGNS), bar(v="c=E4/1", w="l=E3/1")], parts=TWO, omissions=[{"heads": ["a", "b"], "signs": ["vi"]}])
case("2.2", "heads-of-two-voices", "The heads of an omission are of one voice.", LIST, replace(f"{O}/0/heads/1", "l"), at=f"{O}/0")
case("2.2", "head-twice", "The heads of an omission are distinct.", LIST, replace(f"{O}/0/heads/1", "a"), at=f"{O}/0")
case("2.2", "omission-of-a-cue-note", "The heads of an omission sound.", LIST, replace(f"{O}/0/heads", ["k"]), at=f"{O}/0")
case("2.2", "half-of-a-tremolo", "A two-note tremolo is omitted with both notes or neither.", score([bar(v="a=C4/2 b=E4/2 r/2", **SIGNS)], tremolo=[{"from": "a", "to": "b", "slashes": 2}], omissions=[{"heads": ["a", "b"], "signs": ["vi"]}]), drop(f"{O}/0/heads/1"), at=f"{O}/0")
case("2.2", "repeat-that-does-not-cover-the-omission", "`of` names a repeat that covers the whole omission.", score(FIVE, parts=TWO, repeat=[{"measures": ["m1", "m1"]}], omissions=[{"heads": ["a", "b"], "signs": ["vi"], "times": [1], "of": ["m1", "m1"]}]), replace(f"{O}/0/heads/1", "c"), at=f"{O}/0")
case("2.2", "omission-that-the-page-does-not-show", "Without signs, every head of an omission is small or in brackets.", styled(score([bar(v="a=C4/2 b=D4/2")], omissions=[{"heads": ["a", "b"]}]), notehead=[row("a", bracketed="round"), row("b", size="cue")]), drop(f"{A}/notehead/1"), at=f"{O}/0")
case("2.3", "sign-twice", "The names in `signs` are distinct.", WIDE, put(f"{O}/0/signs/-", "vi"), at=f"{O}/0")
case("2.3", "sign-twice-at-a-fixed-repeat", "The names in `signs` are distinct, also at a repeat without a choice.", score(FIVE, parts=TWO, repeat=[{"measures": ["m1", "m2"], "signs": ["vi"]}]), put(f"{R}/repeat/0/signs/-", "vi"))
case("2.3", "sign-after-the-choice", "A sign does not begin after the end of the choice.", score([FIVE[0], bar(v="c=E4/2 d=F4/2", w="l=D3/1"), bar(v="e=G4/1", w="m=E3/1", directions={"text": [text("late", at="2")]})], parts=TWO, omissions=[{"from": "m1", "to": "m2", "signs": ["vi"], "voices": ["v"]}]), replace(f"{O}/0/signs/0", "late"), at=f"{O}/0")
case("2.3", "sign-long-before-the-choice", "A sign does not end long before the choice.", score(FIVE, parts=TWO, omissions=[{"from": "m1", "to": "m2", "signs": ["vi"], "voices": ["v"]}]), replace(f"{O}/0/from", "m4"), replace(f"{O}/0/to", "m4@end"), at=f"{O}/0")
case("2.3", "sign-at-another-staff", "The sign of an omission applies to a voice of the omission.", score([bar(v="a=C4/1", w="k=C3/1", directions={"text": [text("up"), text("low", staff="t")]})], parts=PIANO, omissions=[{"heads": ["a"], "signs": ["up"]}]), replace(f"{O}/0/signs/0", "low"), at=f"{O}/0")
SKIP = score([bar(v="a=C4/1"), bar(v="b=D4/2 c=E4/2"), bar(v="d=F4/1"), bar(v="e=G4/1")], target=[{"id": "t", "at": "m4"}], jump=[{"to": {"target": "t"}, "optional": True, "at": "m2", "text": "vi-de"}])
J = f"{R}/jump/0"
case("2.4", "optional-cut-backwards", "An optional cut goes forward.", SKIP, replace(f"{R}/target/0/at", "m1"), at=J)
case("2.4", "optional-cut-that-splits-a-tremolo", "An optional cut does not leave inside a two-note tremolo.", score([bar(v="a=C4/2 b=E4/2 r/2"), bar(v="c=C4/1")], target=[{"id": "t", "at": "m2"}], tremolo=[{"from": "a", "to": "b", "slashes": 2}], jump=[{"to": {"target": "t"}, "optional": True, "at": "m1@2", "text": "vi-de"}]), replace(f"{J}/at", "m1@1"), at=J)
case("2.4", "optional-cut-that-splits-a-rest", "An optional cut does not leave inside a rest.", score([bar(v="a=C4/2 r/2"), bar(v="c=C4/1")], target=[{"id": "t", "at": "m2"}], jump=[{"to": {"target": "t"}, "optional": True, "at": "m1@2", "text": "vi-de"}]), replace(f"{J}/at", "m1@3"), at=J)
case("2.4", "optional-cut-over-a-repeat", "The passage that an optional cut skips has no repeat boundary.", SKIP, put(f"{R}/repeat", [{"measures": ["m2", "m2"]}]), at=J)
case("2.4", "optional-cut-over-another-jump", "The passage that an optional cut skips has no cut of another jump.", SKIP, put(f"{R}/jump/-", {"to": "end", "at": "m2@end", "times": [2]}), at=J)
case("2.4", "optional-cut-that-skips-nothing", "The passage that an optional cut skips has a positive length.", SKIP, replace(f"{J}/at", "m3@end"), at=J)
case("2.4", "optional-cut-against-a-jump", "On an arrival of an optional cut, no other jump leaves there.", score([bar(v="a=C4/1"), bar(v="b=D4/1"), bar(v="d=F4/1")], jump=[{"to": "end", "optional": True, "at": "m2", "text": "vi-de"}, {"to": "end", "at": "m2", "times": [2]}]), replace(f"{R}/jump/1/times", [1]), at=J)
case("2.4", "optional-cut-against-a-repeat", "On an arrival of an optional cut, no repeat returns there.", score([bar(v="a=C4/1"), bar(v="b=D4/1")], repeat=[{"measures": ["m1", "m1"]}], jump=[{"to": "end", "optional": True, "at": "m1@end", "text": "vi-de", "times": [2]}]), drop(f"{J}/times"), at=J)
OPEN = score([bar(v="a=C4/1", directions={"text": [text("vamp")]}), bar(v="b=D4/1"), bar(v="c=E4/1"), bar(v="d=F4/1"), bar(v="e=G4/1")],
             repeat=[{"measures": ["m1", "m3"], "signs": ["vamp"], "rounds": "open", "endings": [{"measures": ["m2", "m2"], "text": "vamp", "when": "again"}, {"measures": ["m3", "m3"], "text": "on cue", "when": "exit"}]}])
case("2.5", "open-repeat-without-a-body", "The first ending of an open repeat does not begin at its first measure.", OPEN, replace(f"{R}/repeat/0/measures", ["m2", "m3"]), at=f"{R}/repeat/0")
case("2.5", "open-repeat-inside-another", "An open repeat shares no measure with another repeat.", OPEN, put(f"{R}/repeat/-", {"measures": ["m1", "m4"]}), at=R)
case("2.5", "jump-over-an-open-repeat", "No jump leaves from, arrives at or passes over an open repeat.", OPEN, put(f"{R}/jump", [{"to": "start", "at": "m4@end"}]), at=R)
TIES = score([bar(v="a=C4/2 b=C4/2"), bar(v="c=C4/2 d=D4/2")], tie=[{"from": "a", "to": "b"}])
case("3.1", "tie-that-never-connects", "A tie connects in some reading.", TIES, replace(f"{S}/tie/0/to", "c"), at=f"{S}/tie/0")
case("3.1", "tie-over-another-attack", "A tie connects in some reading: here another attack of the key stands between its ends, beside a tied note that does not hide it.", score([bar(v="a=C4/4 D4/4 b=C4/2", w="c=C4/4 d=C4/4 r/2", x="r/4 D4/4 r/2")], parts=part(voices=(("v", "s"), ("w", "s"), ("x", "s"))), tie=[{"from": "a", "to": "b"}, {"from": "c", "to": "d"}]), replace(f"{M}/voices/x/1/note", "C4"), at="/music/spans/tie/0")
case("3.1", "tie-of-cue-notes-that-never-connects", "A tie of cue notes is joined in written order or in some reading.", score([bar(v=[note("a=C4/2", cue=True), note("b=C4/2", cue=True)]), bar(v=[note("c=C4/1", cue=True)])], tie=[{"from": "a", "to": "b"}]), replace(f"{S}/tie/0/to", "c"), at=f"{S}/tie/0")
case("3.1", "two-ties-to-one-note", "Ties do not compete for a note when one of them has an end with `times`.", score([bar(v=[note("a=C4/1", times=[1])], w="b=C4/1"), bar(v="c=C4/1")], parts=TWO, repeat=[{"measures": ["m1", "m1"]}], tie=[{"from": "b", "to": "c"}]),
     put(f"{S}/tie/0", {"from": "a", "to": "c"}), replace(f"{V}/0/times", [2]), at="/music/measures/1/voices/v/0")
case("3.2", "slur-backwards-without-a-repeat", "A slur backwards is played in some reading.", score([bar(v="a=C4/1"), bar(v="b=D4/1")], repeat=[{"measures": ["m1", "m2"]}], slur=[{"from": "b", "to": "a"}]), drop(R), at=f"{S}/slur/0")
case("3.3", "line-that-is-never-reached", "Some reading reaches the start of a position line before its end.", score([bar(v="a=C4/1"), bar(v="b=D4/1"), bar(v="c=E4/1")], line=[{"from": "m1", "to": "m2"}], jump=[{"to": "end", "at": "m2@end"}]), replace(f"{S}/line/0", {"from": "m3", "to": "m3@end"}))
case("3.3", "return-to-a-dynamic-that-is-never-played", "Some reading plays the dynamic to return to.", score([bar(v="C4/1", directions={"dynamic": [{"id": "d", "value": "p"}, {"return_to": "d", "at": "2", "text": "come prima"}]})]), put(f"{M}/directions/dynamic/0/times", [2]), at=f"{M}/directions/dynamic/1")
case("3.4", "word-that-a-choice-splits", "A choice does not split a word.", score([bar(v="a=C4/2 b=D4/2", **SIGNS)], omissions=[{"heads": ["a", "b"], "signs": ["vi"]}], lyrics={"p": [words(["a:Glo", "b:ria"])]}), drop(f"{O}/0/heads/1"), at="/lyrics/p/0/words/0")
case("3.4", "word-on-two-independent-ossias", "Choosing only one of two ossias must not leave half a word on it.",
     score([bar({"y":"_2 b=F4/2"}, v="C4/2 D4/2", x="a=E4/2")],
           parts=part(voices=(("v","s"), ("x","o"), ("y","other")), ossia=[
               {"id": name, "kind": "choice", "staves": [{"id": staff, "host": "s"}]}
               for name, staff in (("left","o"), ("right","other"))]),
           lyrics={"p": [words("a:la", "b:la")]}),
     replace("/lyrics/p/0/words", words(["a:la", "b:la"])["words"]), at="/lyrics/p/0/words/0/0")
case("3.4", "extender-that-a-choice-breaks", "No later note of an extender sounds when a choice silences an earlier one.", score([bar(v="a=C4/4 b=D4/4 c=E4/2", **SIGNS)], omissions=[{"heads": ["b", "c"], "signs": ["vi"]}], lyrics={"p": [words("a:Ah_")]}), drop(f"{O}/0/heads/1"), at="/lyrics/p/0/words/0/0")
case("3.5", "sides-of-different-lengths", "The two sides of an ossia choice cover the same time.", score([bar(v="C4/2 D4/2", x="E4/2 F4/4 G4/4")], parts=ossia("choice")), replace(f"{M}/voices/x", items("E4/2 _1 G4/4")), at="/music/parts/0/ossia/0")
choices.without("2.4", "An optional cut does not write `replica: \"con\"`.", "An optional cut goes forward, and `con` on a jump that is no return is already a breach of core, Section 11.3.")
choices.without("1.2", "The number of checked readings.", "It is a matter of capacity (core, Section 2.5), not a rule.")
choices.without("4", "A check does not relate more than two rounds of an open repeat.", "This is a requirement on the checks of the format, not on files.")

# --- canonical.md -----------------------------------------------------------------------------
case = canonical.case
TEMPO = score([bar(v="C4/1", directions={"tempo": [{"bpm": 66}]})])


case("2.4", "bpm-that-is-not-the-shortest-decimal", "A `bpm` that is not an integer is exactly the shortest decimal of its binary64 value.", TEMPO, replace(f"{M}/directions/tempo/0/bpm", Digits("1234567890123.45678")), code="INVALID_SCORE_TEMPO_POINT", finder="writer")
case("2.6", "text-too-long", "A printed text has at most 4,096 bytes in its canonical spelling.", styled(WORDS, direction=[row("t", size="cue")]), replace(f"{M}/directions/text/0/text", "é" * 2048 + "x"), code="INVALID_PRINTED_TEXT", finder="writer")
canonical.without("1", "What a writer does.", "These are rules about programs: the directory `canonical` holds pairs of files for them.")
