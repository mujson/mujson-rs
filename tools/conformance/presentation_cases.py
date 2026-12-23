"""Accepted scores for the directory `presentation`: (rule, branch, what it shows, score). The expected values are
those of the named rule only."""
from notation import *
from refuse_annexes import row, styled

CASES = []


def case(rule, branch, shows, document):
    CASES.append({"rule": rule, "subject": f"{rule.replace('_', '-').replace('.', '-')}-{branch}", "shows": shows, "document": document})


C = treble()
one = lambda v, **more: score([bar(**(C | {k: more.pop(k) for k in list(more) if k in ("directions", "barlines", "length", "align")}), v=v)], **more)
both = lambda v, w, **more: score([bar(**C, v=v, w=w)], parts=TWO, **more)
GLOBAL = lambda **fields: {"global": fields}
# --- policies and inherited styles ------------------------------------------------------------
case("part_notation_policy", "inherited", "Each part inherits the policies of the score; the part's own choice stands in its row.", styled(score([bar(v="C4/1")], parts=[ONE, SECOND]), **GLOBAL(stem_policy="force_up", beam_policy="none"), part=[row("q", stem_policy="force_down")]))
case("harmony_style", "inherited", "Each field is taken from the score, the part, then the chord symbol.",
     styled(score([bar(v="C4/1", directions={"harmony": [{"id": "h", "staff": "s", "value": "Cm7"}, {"staff": "s", "at": "2", "value": "Cmaj7"}]})]), **GLOBAL(harmony_style={"minor": "minus", "note_names": "solfege"}), part=[row("p", harmony_style={"note_names": "letters"})], harmony_style=[row("h", minor="m")]))
case("tuplet_bracket_shape", "inherited", "A tuplet takes the shape of its part, the part that of the score.", styled(one([tuplet("3:2", "a=C5/8 b=D5/8 c=E5/8"), "r/2."]), **GLOBAL(tuplet_bracket_shape="curved")))
case("pedal_style", "inherited", "A pedal takes the style of its part.", styled(score([bar(v="C4/1")], pedal=[{"id": "ped", "from": "m1", "to": "m1@end", "kind": "damper", "part": "p"}]), part=[row("p", pedal_style="bracket")]))
case("pedal_print_release", "inherited", "A pedal takes the choice of its part, the part that of the score.", styled(score([bar(v="C4/1")], pedal=[{"id": "ped", "from": "m1", "to": "m1@end", "kind": "damper", "part": "p"}]), **GLOBAL(pedal_print_release=False)))
case("multi_rest", "inherited", "A part inherits the policy of the score.", styled(score([bar(v="r/measure"), bar(v="r/measure")], parts=[ONE, SECOND]), **GLOBAL(multi_rest="condense"), part=[row("q", multi_rest="separate")]))
# --- time and repeats -------------------------------------------------------------------------
case("time_form", "meter-and-free-time", "A metered sign is a fraction; free time prints nothing.", score([bar(), bar(), bar(time="senza_misura", length="1"), bar(time="2/2")]))
for name, meters in (("simple", ["4/4", "3/4", "2/2", "1/8", "3/2"]), ("compound", ["6/8", "3/8", "9/8", "6/4", "12/16"]), ("in-pairs", ["5/8", "7/8", "4/8", "5/16", "2/8"]), ("additive-and-composite", ["3+2+2/8", "2/4+3/8", "3/8+3/4", "3+2/8+1/4"])):
    case("beat_grouping", name, "The beat groups of " + ", ".join(meters) + ".", score([bar(time=m) for m in meters]))
E3 = [bar(v="C4/1"), bar(v="D4/1"), bar(v="E4/1"), bar(v="F4/1")]
case("repeat_print_start", "start-and-later", "No start sign at the beginning of the piece, one everywhere else.", score(E3, repeat=[{"measures": ["m1", "m2"]}, {"measures": ["m3", "m4"]}]))
case("ending_line_end", "return-and-barline", "A hook where the repeat returns or at a double barline, else none.",
     score([bar(), bar(), bar(), bar(), bar(), bar(barlines=[{"style": "light_heavy"}])], repeat=[{"measures": ["m1", "m3"], "endings": [{"measures": ["m2", "m2"], "times": [1]}, {"measures": ["m3", "m3"], "times": [2]}]}, {"measures": ["m4", "m6"], "endings": [{"measures": ["m5", "m5"], "times": [1]}, {"measures": ["m6", "m6"], "times": [2]}]}]))
# --- heads, voices and ranks ------------------------------------------------------------------
case("shared_notehead", "same-family", "A quarter and an eighth of one pitch share a head; a half note does not share with a quarter.", both("a=C5/4 b=D5/4 c=E5/2", "d=C5/8 r/8 e=D5/2 r/4"))
case("shared_notehead", "whole-notes-and-shapes", "A whole note has a family of its own; another shape or size is not shared.", styled(score([bar(**C, v="a=C5/1", w="b=C5/2 r/2"), bar(v="c=D5/2 d=E5/2", w="e=D5/2 f=E5/2")], parts=TWO), notehead=[row("c", shape="x"), row("d", size="cue")]))
case("cross_staff_membership", "one-group", "A run of written joins over two staves is one group, owned by its first item.", styled(score([bar(**treble("s", "t"), v=["a=C5/8", note("b=C4/8", staff="t"), "c=D5/8 d=E5/8 r/2"], w="r/1")], parts=PIANO), beam=[row("b", depth=1), row("c", depth=1)]))
case("voice_rank", "active-voices", "Only voices with notes or rests on the staff in the measure are ranked.", score([bar(**C, v="C5/1", w="r/1", x="E4/1"), bar(v="C5/1", x="E4/1"), bar(w="E4/1")], parts=part(voices=(("v", "s"), ("w", "s"), ("x", "s")))))
# Voices on one staff with the ossia voice `x` printed there too.
BESIDE = lambda bars, *voices: styled(score(bars, parts=ossia("choice", voices=[(v, "s") for v in voices])), ossia=[row("os", side="same_staff")])
HIGH = BESIDE([bar(**C, v="a=A4/2 b=B4/2", x="c=E5/2 d=F5/2")], "v")
LOW = BESIDE([bar(**C, v="a=A4/2 b=B4/2", x="c=D4/2 d=E4/2")], "v")
CROSSED = BESIDE([bar(**C, v="a=E4/1", w="b=C5/2 c=D5/2", x="d=G4/2 e=A4/2"), bar(w="f=B4/1", x="g=F4/1")], "v", "w")
case("voice_rank", "higher-ossia-on-the-staff", "An ossia on the staff of its host, declared after it and higher, comes first.", HIGH)
case("voice_rank", "lower-ossia-on-the-staff", "A lower ossia comes after the voice of its host.", LOW)
case("voice_rank", "ossia-beside-crossed-voices", "The voices of the host are not declared from high to low: the ossia stands before the first that it outranks; where only the higher one is active, after it.", CROSSED)
case("voice_rank", "ossia-above-a-resting-voice", "The first voice of the host only rests: the ossia outranks every one with notes, so it stands before all.", BESIDE([bar(**C, v="r/1", w="a=A4/2 b=B4/2", x="c=E5/2 d=F5/2")], "v", "w"))
case("overlap_voice_rank", "by-pitch", "The voices are ranked by the highest note that sounds during the item, not by their declaration.", both([note("a=E4/2", marks=["staccato"]), note("b=E5/2", marks=["staccato"])], [note("c=G4/2", marks=["staccato"]), note("d=C4/2", marks=["staccato"])]))
case("voice_side", "outer-and-middle", "The highest voice above, the lowest below, a middle voice on the side of its stem; a voice alone has no side.",
     score([bar(**C, v=[note("a=G5/2", marks=["staccato"]), note("b=C5/2", marks=["staccato"])], w=[note("c=C5/2", marks=["staccato"])], x=[note("d=E4/2", marks=["staccato"])])], parts=part(voices=(("v", "s"), ("w", "s"), ("x", "s")))))
# --- staves and sides of directions -----------------------------------------------------------
KINDS = {"rehearsal": [{"id": "re", "text": "A"}], "harmony": [{"id": "ha", "staff": "t", "value": "C"}], "figured_bass": [{"id": "fi", "staff": "t", "figures": [{"number": "6"}]}], "dynamic": [{"id": "d1", "value": "p"}, {"id": "d2", "scope": "w", "at": "1", "value": "f"}, {"id": "d3", "scope": "t", "at": "2", "value": "p"}], "text": [{"id": "te", "staff": "t", "text": "arco"}], "tempo": [{"id": "mm", "bpm": 60}]}
SPANS_AT = {"hairpin": [{"id": "h1", "from": "m1", "to": "m1@2", "kind": "crescendo", "scope": "w"}], "pedal": [{"id": "ped", "from": "m1", "to": "m1@end", "kind": "damper", "part": "p"}], "line": [{"id": "li", "from": "m1", "to": "m1@2"}], "target": [{"id": "ta", "at": "m1", "text": "${segno}"}]}
case("direction_display_staff", "all-kinds", "Tempo, rehearsal and route signs on the first staff of the score, a pedal on the last of its part, the others where they are scoped.", score([bar(v="C4/1", w="C3/1", directions=KINDS)], parts=PIANO, **SPANS_AT))
case("direction_placement", "piano", "In a part of two staves dynamics, hairpins and lines go below, words, chord symbols and tempo above.", score([bar(v="C4/1", w="C3/1", directions=KINDS)], parts=PIANO, **SPANS_AT))
case("direction_placement", "singer", "In a part of one staff with lyrics, dynamics and hairpins go above.", score([bar(v="a=C4/1", directions={"dynamic": [{"id": "d1", "value": "p"}]})], hairpin=[{"id": "h1", "from": "m1", "to": "m1@2", "kind": "crescendo"}], lyrics={"p": [words("a:la")]}))
case("direction_placement", "trill-line", "A wavy line without a text at the start of a trill goes to the side of the trill.", styled(score([bar(**C, v=[note("a=C5/1", marks=["trill"])]), bar(v="b=D5/1")], line=[{"id": "tr", "from": "m1", "to": "m2"}, {"id": "li", "from": "m2", "to": "m2@end"}]), mark=[row("a", mark="trill", placement="above")], span=[row("tr", line_type="wavy"), row("li", line_type="wavy")]))
case("octave_line_placement", "up-and-down", "Upward displacement above, downward below.", score([bar(**C, v="C5/1"), bar(v="C4/1")], octave_line=[{"id": "o1", "from": "m1", "to": "m2", "sign": "8va", "staff": "s"}, {"id": "o2", "from": "m2", "to": "m2@end", "sign": "15mb", "staff": "s"}]))
case("arpeggio_unbroken", "one-and-two-staves", "One stroke when the ends are on different staves.", score([bar(v="(a=E4,b=G4)/2 (c=E4,d=G4)/2", w="(e=C3,f=G3)/2 r/2")], parts=PIANO, arpeggio=[{"id": "a1", "bottom": "e", "top": "b"}, {"id": "a2", "bottom": "c", "top": "d"}]))
# --- pitches, keys, clefs ---------------------------------------------------------------------
KEYS = lambda *key: {"context": {"clef": [{"name": "treble", "staff": "s"}], "key": [{"key": list(key)}]}}
MOVE = score([bar(context={"clef": [{"name": "treble", "staff": "s"}], "key": [{"key": ["Bb", "Eb"]}], "transpose": [{"part": "p", "transpose": "-M2"}]}, v="a=Bb3/2 b=Eb4/2"), bar(context={"transpose": [{"part": "p", "transpose": "+P1"}, ]}, v="c=C4/1")])
case("transposition_in_force", "change", "The latest interval counts; before the first it is a unison.", MOVE)
case("written_pitch", "transposed", "The written pitch is the concert pitch without the interval.", MOVE)
case("written_key_in_force", "transposed", "The concert key, moved by the interval in force; a clef change is a place of its own.", score([bar(**KEYS("Bb", "Eb"), v="a=C4/1"), bar(context={"transpose": [{"part": "p", "transpose": "-M2"}]}, v="b=C4/1"), bar(context={"clef": [{"name": "bass", "at": "2", "staff": "s"}], "key": [{"key": ["F#"]}]}, v="c=C4/2 d=C4/2")]))
case("written_key_in_force", "without-key-signature", "With `key_signature: \"none\"` there is no written key.", score([bar(**C, v="a=C4/1"), bar(context={"key": [{"key": ["F#"]}], "transpose": [{"part": "p", "transpose": "-P5", "key_signature": "none"}]}, v="b=C4/1"), bar(context={"key": [{"key": ["Bb"]}]}, v="c=C4/1")]))
case("signature_in_force", "clef-after-graces", "A clef after the graces: the grace reads the old clef, the note the new one.", score([bar(context={"clef": [{"name": "treble", "staff": "s"}, {"name": "bass", "at": "2", "staff": "s", "after_graces": True}], "key": [{"key": ["F#"]}]}, v=["a=C5/2", note("b=C3/2", graces=items("g=B4/8"))])]))
case("signature_in_force", "narrower-key", "The key of a staff wins over that of its part, and that over the key of the score.", score([bar(context={"clef": [{"name": "treble", "staff": "s"}, {"name": "bass", "staff": "t"}], "key": [{"key": ["F#"]}, {"scope": "p", "key": ["Bb"]}, {"scope": "t", "key": []}]}, v="a=C5/1", w="b=C3/1")], parts=PIANO))
case("ossia_staff_context", "host-and-own-clef", "An ossia reads the clef of its host until its own.", score([bar(context={"clef": [{"name": "treble", "staff": "s"}, {"name": "bass", "at": "2", "staff": "o"}], "key": [{"key": ["F#"]}]}, v="a=C5/1", x="b=E5/2 c=C3/2")], parts=ossia("choice")))
case("display_pitch", "octave-line", "Under an octave line the note is written an octave lower.", score([bar(**C, v="a=C6/2 b=C5/2")], octave_line=[{"from": "m1", "to": "m1@2", "sign": "8va", "staff": "s"}]))
case("unpitched_staff_position", "snare-drum", "The snare drum stands at C5.", score([bar(context={"clef": [{"name": "percussion", "staff": "s"}]}, v="a=s/1")]))
case("staff_height", "clefs", "The step above the bottom line under each clef.", score([bar(context={"clef": [{"name": n, "staff": "s"}]}, v="C4/1") for n in ("treble", "bass", "alto", "tenor", "soprano", "mezzo_soprano", "baritone_c", "baritone_f", "french_violin", "sub_bass")] + [bar(context={"clef": [{"name": "treble", "staff": "s", "octave": -1}]}, v="C4/1")]))
# --- accidentals ------------------------------------------------------------------------------
case("accidental_display", "key-and-measure", "Against the key; a sign holds in its octave to the end of the measure.", score([bar(**KEYS("F#"), v="a=F#4/4 b=F4/4 c=F4/4 d=F5/4"), bar(v="e=F4/4 f=F#4/4 g=G4/2")]))
case("accidental_display", "tie-over-the-barline", "The second note of a tie needs no sign, the next one does.", score([bar(**KEYS(), v="r/2 a=F#4/2"), bar(v="b=F#4/4 c=F#4/4 d=F4/2")], tie=[{"from": "a", "to": "b"}]))
case("accidental_display", "graces-and-voices", "A grace is read before its host; the voices of a staff share the state.", both([note("a=F#4/2", graces=items("g=F#4/8")), "b=F4/2"], "c=C#4/4 d=C4/4 e=C#4/2"))
case("accidental_display", "courtesy", "The rule gives the signs that are required. The sign that `courtesy` adds is printed too, but it is no value of the rule.", styled(score([bar(**KEYS(), v="a=F#4/1"), bar(v="b=F4/2 c=G4/2")]), accidental=[row("b", courtesy=True)]))
case("accidental_display", "return-of-a-repeat", "Each visit begins anew; what one reading needs is printed.", score([bar(**KEYS(), v="a=F4/2 b=F#4/2"), bar(v="c=F4/1")], repeat=[{"measures": ["m1", "m1"]}]))
# --- beams, stems, hooks ----------------------------------------------------------------------
case("beam_grouping", "beats", "Notes of one beat are joined; a rest and a quarter note break the beam.", one("a=C5/8 b=D5/8 c=E5/16 d=C5/16 e=D5/8 f=C5/8 r/8 g=C5/8 h=D5/8"))
case("beam_grouping", "pickup", "In a pickup the grid is counted from the end of the full measure.", score([bar(**C, length="3/2", align="right", v="a=C5/8 b=D5/8 c=E5/8"), bar(v="C5/1")]))
case("beam_grouping", "wide-range", "A run that spans more than eight steps is divided.", one("a=C4/16 b=E4/16 c=A5/16 d=C6/16 r/2."))
case("beam_grouping", "without-default-beams", "`beam_policy: \"none\"` leaves only the written joins.", styled(one("a=C5/8 b=D5/8 c=E5/8 d=C5/8 r/2"), beam=[row("d", depth=1)], **GLOBAL(beam_policy="none")))
case("beam_grouping", "graces", "Graces of one list are joined up to the smaller flag count.", one([note("a=C5/2", graces=items("g=D5/16 h=E5/16 i=D5/8")), "r/2"]))
case("beam_hooks", "ends-of-the-beam", "At the ends of a beam a hook points inward.", one("a=C5/8. b=D5/16 c=C5/16 d=D5/8. r/2"))
case("beam_hooks", "inside-a-beam", "Inside a beam a hook points to the side that completes the beat.", one("a=C5/8 b=D5/16 c=E5/16 d=C5/8 e=D5/16 f=C5/8 g=E5/16 r/8 r/4"))
case("beam_hooks", "inside-a-tuplet", "In a tuplet the end of the note against the start of the tuplet decides.", one([tuplet("3:2", "a=C5/8. b=D5/16 c=E5/8"), "r/2."]))
case("stem_direction", "one-voice", "Below the middle line up, on it and above it down; a chord by its outer notes. A whole note and a rest have no value.", score([bar(**C, v="a=A4/4 b=B4/4 (c=E4,d=D5)/4 (e=G4,f=F5)/4"), bar(v="g=C5/2 r/2"), bar(v="h=C5/1")]))
case("stem_direction", "two-voices", "With two voices on the staff the first points up and the last down.", both("a=E4/2 b=C5/2", "c=E5/2 r/2"))
case("stem_direction", "higher-ossia-on-the-staff", "The voices are taken in the order of `voice_rank`: a higher ossia on the staff of its host points up.", HIGH)
case("stem_direction", "lower-ossia-on-the-staff", "A lower ossia on the staff of its host points down.", LOW)
case("stem_direction", "beam", "Notes of one beam share the direction of its outer notes.", one("a=A4/8 b=F5/8 r/2."))
case("stem_direction", "grace", "In a single voice a grace points up.", one([note("a=C5/2", graces=items("g=E5/8")), "r/2"]))
case("stem_direction", "forced", "A forcing policy of the part wins over the rule.", styled(one("a=C5/2 b=E5/2"), **GLOBAL(stem_policy="force_up")))
case("stem_direction", "cross-staff-beam", "In a cross-staff group the upper staff points down and the lower up.", styled(score([bar(**treble("s", "t"), v=["a=C4/8", note("b=C6/8", staff="t"), "r/2."], w="r/1")], parts=PIANO), beam=[row("b", depth=1)]))
case("shared_stem.direction", "outer-heads", "The outer heads of both items decide.", styled(both("a=E5/2 b=A4/2", "c=C5/2 d=E4/2"), shared_stem=[{"items": ["a", "c"]}, {"items": ["b", "d"]}]))
# --- tuplets, marks, dots ---------------------------------------------------------------------
case("tuplet_bracket", "beamed-and-not", "No bracket when one beam covers exactly the tuplet.", one([tuplet("3:2", "a=C5/8 b=D5/8 c=E5/8"), tuplet("3:2", "d=C5/4 e=D5/4 f=E5/4"), "r/4"]))
case("tuplet_bracket", "inside-a-longer-beam", "A tuplet with a rest at its end, and a nested one inside a longer beam, print their brackets.", one([tuplet("3:2", "a=C5/8 b=D5/8 r/8"), tuplet("3:2", ["c=C5/8", tuplet("3:2", "d=C5/16 e=D5/16 f=E5/16"), "g=D5/8"]), "r/2"]))
case("tuplet_placement", "by-the-stems", "Below when all stems point down, else above.", one([tuplet("3:2", "a=C5/8 b=D5/8 c=E5/8"), tuplet("3:2", "d=E4/8 e=F4/8 f=G4/8"), tuplet("3:2", "d2=E4/4 f2=E5/8"), "r/4"]))
case("mark_placement", "three-classes", "Some marks always above, one always below, the others opposite the stem.", one([note("a=C5/4", marks=["staccato", "strong_accent", "trill", "fermata"]), note("b=E4/4", marks=["staccato", "strong_accent_down"]), note("c=C5/2", marks=["accent", "breath_mark"])]))
case("mark_placement", "two-voices", "With two voices the marks go to the side of the voice; on a whole note above.", score([bar(**C, v=[note("a=C5/1", marks=["accent"])], w=[note("b=E4/1", marks=["accent"])]), bar(v=[note("c=C5/1", marks=["accent"])])], parts=TWO))
case("stacking_order", "marks", "Articulations, technical marks, ornaments, then the fermata; a pin takes its rank.", styled(one([note("a=C5/1", marks=["staccato", "accent", "up_bow", "trill", "fermata"], fingering="1")]), mark=[row("a", mark="accent", placement="above"), row("a", mark="staccato", placement="above"), row("a", mark="fermata", order=1)]))
case("stacking_order", "directions", "Figured bass, dynamic, words, chord symbol, tempo, rehearsal mark, from the staff outward on their side.", score([bar(v="a=C4/1", directions={k: [r for r in v if "at" not in r] for k, v in KINDS.items()} | {"harmony": [{"id": "ha", "staff": "s", "value": "C"}], "figured_bass": [{"id": "fi", "staff": "s", "figures": [{"number": "6"}]}], "text": [{"id": "te", "staff": "s", "text": "arco"}, {"id": "t2", "staff": "s", "text": "poco"}]})]))
case("dot_placement", "lines-and-spaces", "In its own space for a head in a space, above the line for one on a line.", one("a=A4/4. b=B4/4. r/4"))
case("dot_placement", "two-voices", "With two voices the lower one puts the dot below the line.", both("a=D5/2. r/4", "b=G4/2. r/4"))
# --- curves -----------------------------------------------------------------------------------
case("tie_placement", "single-notes", "Opposite the stem.", score([bar(**C, v="a=C5/2 b=C5/2"), bar(v="c=E4/2 d=E4/2")], tie=[{"from": "a", "to": "b"}, {"from": "c", "to": "d"}]))
case("tie_placement", "chord", "The upper half of a chord above, the lower half below.", one("(a=E4,b=G4,c=C5)/2 (d=E4,e=G4,f=C5)/2", tie=[{"from": "a", "to": "d"}, {"from": "b", "to": "e"}, {"from": "c", "to": "f"}]))
case("tie_placement", "two-voices", "On the side of the voice.", both("a=C5/2 b=C5/2", "c=E4/2 d=E4/2", tie=[{"from": "a", "to": "b"}, {"from": "c", "to": "d"}]))
case("tie_start_visible", "two-endings", "A tie that only a jump of the route reaches shares the start stroke.", score([bar(**C, v="a=C5/1"), bar(v="b=C5/1"), bar(v="c=C5/1")], repeat=[{"measures": ["m1", "m3"], "endings": [{"measures": ["m2", "m2"], "times": [1]}, {"measures": ["m3", "m3"], "times": [2]}]}], tie=[{"from": "a", "to": "b"}, {"from": "a", "to": "c"}]))
case("slur_placement", "stems", "Opposite the stems; above when they differ.", score([bar(**C, v="a=C5/2 b=D5/2"), bar(v="c=E4/2 d=F4/2"), bar(v="e=E4/2 f=E5/2")], slur=[{"from": "a", "to": "b"}, {"from": "c", "to": "d"}, {"from": "e", "to": "f"}]))
case("slur_placement", "grace", "A slur from a grace to its host reads the stem of the grace.", one([note("a=C5/2", graces=items("g=D5/8")), "r/2"], slur=[{"from": "g", "to": "a"}]))
case("notehead_filled", "values", "Half notes and longer values are open.", score([bar(**C, v=[note("a=C5/2", graces=items("g=D5/8")), "b=C5/4 c=C5/8 r/8"]), bar(v="d=C5/1"), bar(length="8", v="e=C5/breve")]))
PAGES = score([bar(v="C4/1")], page_texts=[{"id": r, "role": r, "text": r} for r in ("title", "subtitle", "composer", "lyricist", "arranger", "rights", "part_name", "other")])
case("page_text_area", "roles", "The rights at the foot, everything else at the head.", PAGES)
case("page_text_alignment", "roles", "The composer right, lyricist and arranger left, everything else centred.", PAGES)
