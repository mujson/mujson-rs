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
SONG = [part(), part("q", ("t", "u"), (("w", "t"), ("x", "u")))]
own = lambda **scopes: [{"scope": s, "time": t} for s, t in scopes.items()]
HANDS = {"context": treble("s", "t", "u")["context"] | {"time": own(q="12/8")}}
case("time_form", "of-a-part", "The time signature of a part is a fraction too.", styled(score([bar(context={"time": own(q="12/8")}), bar(context={"time": own(q="4/4")})], parts=SONG), time_form=[row("m1", scope="p", form="common")]))
case("beat_grouping", "beside-another-time-signature", "Each staff has the groups of its own time signature; a measure that writes none has no value.", styled(score([bar(context={"time": own(q="12/8")}), bar(), bar(context={"time": own(u="5/8")})], parts=SONG), time_form=[row("m1", grouping="1+3/4")]))
case("measure_label", "counted-and-not", "The number of a counted measure; nothing for one that is not counted, also where the row prints one.", styled(score([bar(length="1", align="right"), bar(), bar(numbered=False), bar(), bar(length="1", align="right", numbered=True)]), measure=[row("m3", text="${auto}a"), row("m4", text="")]))
E3 = [bar(v="C4/1"), bar(v="D4/1"), bar(v="E4/1"), bar(v="F4/1")]
case("repeat_print_start", "start-and-later", "No start sign at the beginning of the piece, one everywhere else.", score(E3, repeat=[{"measures": ["m1", "m2"]}, {"measures": ["m3", "m4"]}]))
case("ending_line_end", "return-and-barline", "A hook where the repeat returns or at a double barline, else none.",
     score([bar(), bar(), bar(), bar(), bar(), bar(barlines=[{"style": "light_heavy"}])], repeat=[{"measures": ["m1", "m3"], "endings": [{"measures": ["m2", "m2"], "times": [1]}, {"measures": ["m3", "m3"], "times": [2]}]}, {"measures": ["m4", "m6"], "endings": [{"measures": ["m5", "m5"], "times": [1]}, {"measures": ["m6", "m6"], "times": [2]}]}]))
# --- heads, voices and ranks ------------------------------------------------------------------
case("shared_notehead", "same-family", "A quarter and an eighth of one pitch share a head; a half note does not share with a quarter.", both("a=C5/4 b=D5/4 c=E5/2", "d=C5/8 r/8 e=D5/2 r/4"))
case("shared_notehead", "whole-notes-and-shapes", "A whole note has a family of its own; another shape or size is not shared.", styled(score([bar(**C, v="a=C5/1", w="b=C5/2 r/2"), bar(v="c=D5/2 d=E5/2", w="e=D5/2 f=E5/2")], parts=TWO), notehead=[row("c", shape="x"), row("d", size="cue")]))
case("voice_rank", "active-voices", "Each item ranks the voices with notes or rests on its printed staff during its time.", score([bar(**C, v="C5/1", w="r/1", x="E4/1"), bar(v="C5/1", x="E4/1"), bar(w="E4/1")], parts=part(voices=(("v", "s"), ("w", "s"), ("x", "s")))))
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
case("overlap_voice_rank", "curves-between-voices", "A curve between two voices has no rank, whether they are of one part or of two; the other slur stays in its voice.", score([bar(v="a=E5/2 b=D5/2", w="c=E4/2 d=F4/2", x="e=E4/2 f=F4/2")], parts=[TWO, SECOND], slur=[{"from": "a", "to": "d"}, {"from": "c", "to": "d"}], pull_off=[{"from": "a", "to": "f"}]))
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
case("unpitched_staff_position", "instruments", "Each head stands at the position of its instrument.", score([bar(**PERCUSSION, v="(a=hihat,b=kick)/2 c=snare/2")], parts=DRUMS))
case("notehead_shape", "instruments", "Each head has the shape of its instrument.", score([bar(**PERCUSSION, v=[note("(a=hihat,b=kick)/2", graces=items("g=snare/8")), "r/2"])], parts=DRUMS))
case("notehead_shape", "pitched", "The head of a pitch has the usual shape.", score([bar(**C, v="a=C5/1")]))
case("staff_height", "unpitched", "The height of an unpitched head is its position, that of the instrument or its own.", styled(score([bar(**PERCUSSION, v="a=hihat/2 b=hihat/2")], parts=DRUMS), position=[row("b", position=-3)]))
case("stem_direction", "one-line", "On one line the middle of the staff is the line.", score([bar(**PERCUSSION, v="a=low/4 b=mid/4 c=high/2")], parts=part(instruments=[{"id": "low", "position": -1}, {"id": "mid", "position": 0}, {"id": "high", "position": 1}]) | {"staves": [{"id": "s", "lines": 1}]}))
case("overlap_voice_rank", "unpitched", "Of two voices with unpitched heads, the one that stands higher on the page has the first rank.", styled(score([bar(**PERCUSSION, v=[note("a=kick/2", dots=1, marks=["staccato"]), "r/4"], w=[note("b=hihat/2", dots=1, marks=["staccato"]), "r/4"])], parts=DRUMS | {"voices": TWO["voices"]}), position=[row("b", position=-1)]))
case("shared_notehead", "unpitched", "Heads of two instruments at one position share a head.", styled(score([bar(**PERCUSSION, v="a=snare/1", w="b=kick/1")], parts=DRUMS | {"voices": TWO["voices"]}), position=[row("b", position=5)]))
case("staff_height", "clefs", "The step above the bottom line under each clef.", score([bar(context={"clef": [{"name": n, "staff": "s"}]}, v="C4/1") for n in ("treble", "bass", "alto", "tenor", "soprano", "mezzo_soprano", "baritone_c", "baritone_f", "french_violin", "sub_bass")] + [bar(context={"clef": [{"name": "treble", "staff": "s", "octave": -1}]}, v="C4/1")]))
# A guitar: with the tablature `t` below its staff, and as a tablature alone.
UNDER = score([bar(**C, v=["(a=G3~4,b=G3~3)/2", note("c=F#4~1/2", graces=items("g=E4~1/8"))])], parts=tablature("s", "t"))
TWOTABS = lambda v, w, **more: score([bar(v=v, w=w, **more)], parts=tablature(voices=(("v", "s"), ("w", "s"))))
APART = score([bar(**C, v="(a=F#4~1,b=C4)/1", x="c=F#4~1/1")], parts=[ONE, tablature(voices=(("x", "u"),)) | {"id": "q", "staves": [{"id": "u", "tablature": {"strings": STRINGS}}]}])
case("fret", "of-a-staff-shown", "Every head of the staff that the tablature shows has its fret, graces included; one pitch on two strings has two.", UNDER)
case("fret", "with-a-capo", "Frets are counted from the capo; an ossia of a tablature has the same strings.", score([bar(v="a=G4~1/2 b=C5~1/2", x="c=C5~2/1")], parts=ossia("merge") | {"staves": tablature(capo=3)["staves"]}))
case("fret", "of-one-part", "The tablature of one part gives no frets to another.", APART)
case("string_print", "beside-a-tablature", "The string numbers of a staff that a tablature shows are not printed.", UNDER)
case("string_print", "without-a-tablature", "Elsewhere they are printed; a head without a string has no value, nor one on a tablature.", APART)
case("staff_height", "tablature", "On a tablature the height is that of the line of the string, whatever the pitch, the transposition and the key.", score([bar(context={"transpose": [{"part": "p", "transpose": "-P8"}]}, v="(a=E2~6,b=D4~5)/2 c=C6~1/2")], parts=tablature()))
case("written_pitch", "tablature", "A head on a tablature has no written pitch; one on a staff that a tablature shows has.", score([bar(context=C["context"] | {"transpose": [{"part": "p", "transpose": "-P8"}]}, v="a=E3~6/1"), bar(v="b=E3~6/1")], parts=tablature("s", "t")))
case("written_key_in_force", "tablature", "A tablature has no written key.", score([bar(v="a=E4~1/1"), bar(v="b=E4~1/1", context={"key": [{"key": ["F#"]}]})], parts=tablature("s", "t")))
case("shared_notehead", "tablature", "On a tablature equal frets on one string are one figure, whatever their note values.", TWOTABS("a=E4~2/2 b=E4~2/4 c=E4~2/4", "d=E4~2/4 e=G4~2/4 f=E4~3/4 g=E4~2/4"))
case("overlap_voice_rank", "tablature", "Of two voices on a tablature the one on the higher line has the first rank, not the one with the higher pitch.", TWOTABS([note("a=E5~4/2", dots=1, marks=["staccato"]), "r/4"], [note("b=E4~1/2", dots=1, marks=["staccato"]), "r/4"]))
case("accidental_display", "tablature", "A head on a tablature has no accidental, and no value.", APART)
# --- accidentals ------------------------------------------------------------------------------
case("accidental_display", "key-and-measure", "Against the key; a sign holds in its octave to the end of the measure.", score([bar(**KEYS("F#"), v="a=F#4/4 b=F4/4 c=F4/4 d=F5/4"), bar(v="e=F4/4 f=F#4/4 g=G4/2")]))
case("accidental_display", "tie-over-the-barline", "The second note of a tie needs no sign, the next one does.", score([bar(**KEYS(), v="r/2 a=F#4/2"), bar(v="b=F#4/4 c=F#4/4 d=F4/2")], tie=[{"from": "a", "to": "b"}]))
case("accidental_display", "graces-and-voices", "A grace is read before its host; the voices of a staff share the state.", both([note("a=F#4/2", graces=items("g=F#4/8")), "b=F4/2"], "c=C#4/4 d=C4/4 e=C#4/2"))
case("accidental_display", "courtesy", "The rule gives the signs that are required. The sign that `courtesy` adds is printed too, but it is no value of the rule.", styled(score([bar(**KEYS(), v="a=F#4/1"), bar(v="b=F4/2 c=G4/2")]), accidental=[row("b", courtesy=True)]))
case("accidental_display", "every-pass-written-out", "Passes that leave nothing out make no reading conditions: the signs follow written order, and the return into the middle of the measure asks for none.", score([bar(**KEYS(), v=["a=F#4/2", note("b=F#4/2", times=[1, 2])]), bar(v="c=C4/1")], target=[{"id": "sg", "at": "m1@2", "text": "${segno}"}], jump=[{"at": "m2@end", "to": {"target": "sg"}, "text": "D.S."}]))
case("accidental_display", "return-of-a-repeat", "Each visit begins anew; what one reading needs is printed.", score([bar(**KEYS(), v="a=F4/2 b=F#4/2"), bar(v="c=F4/1")], repeat=[{"measures": ["m1", "m1"]}]))
# --- beams, stems, hooks ----------------------------------------------------------------------
case("beam_grouping", "beats", "A sixteenth limits the first group to quarters. A rest breaks the second.", one("a=C5/8 b=D5/8 c=E5/16 d=C5/16 e=D5/8 f=C5/8 r/8 g=C5/8 h=D5/8"))
case("beam_grouping", "meter-limits", "Eighths fill a group. A sixteenth limits only its own run to quarters in simple time.",
     score([bar(**C, v="C5/8 " * 8), bar(v="C5/8 D5/8 E5/16 F5/16 G5/8 " + "C5/8 " * 4),
            bar(time="3/4", v="C5/4 D5/8 E5/8 F5/8 G5/8"), bar(time="2/4", v="C5/8 " * 4),
            bar(time="2/2", v="C5/16 " * 16), bar(time="6/4", v="C5/16 " * 24),
            bar(time="5/8", v="C5/8 " * 5), bar(time="7/8", v="C5/8 " * 7)]))
case("beam_grouping", "short-eighths", "Triplet eighths take less time than an eighth.", one([tuplet("3:2", "C5/8 D5/8 E5/8"), "F5/8 E5/8 r/2"]))
case("beam_grouping", "two-staves", "The voice moves to the adjacent staff and back under one beam.",
     score([bar(**treble("s", "t"), v=["C5/8", note("D5/8", staff="t"), "E5/8 F5/8 r/2"], w="r/1")], parts=PIANO))
case("stem_direction", "crossing-voices", "The voices cross without exchanging their places in declaration order.", both("A4/2 C4/2", "C4/2 A4/2"))
case("beam_grouping", "split-chord", "A chord on two staves keeps its joins on the upper staff and adds none across staves.",
     score([bar(**treble("s", "t"), v=["C5/8", {"type": "8", "chord": [head("D5"), head("F4", staff="t")]}, "E5/8 F5/8 r/2"], w="r/1")], parts=PIANO))
case("beam_grouping", "adjacent-staves", "The run uses three staves. It breaks at both staff changes and joins the two notes on the middle staff.",
     score([bar(**treble("s", "t", "u"), v=["C5/8", note("D5/8", staff="t"), note("E5/8", staff="t"), note("F5/8", staff="u"), "r/2"])], parts=part(staves=("s", "t", "u"))))
case("stem_direction", "before-grace-at-host", "Only the first grace has the staff to itself over its host note.",
     both([note("C5/2", graces=items("D5/8")), note("D5/2", graces=items("E5/8"))], "_2 A5/2"))
case("beam_grouping", "written-continuation", "The eighths would join. A written break lets the second eighth join the sixteenth on the third staff instead.",
     styled(score([bar(**treble("s", "t", "u"), v=["C5/8", note("second=D5/8", staff="t"), note("last=E5/16", staff="u"), "r/16 r/8 r/2"])], parts=part(staves=("s", "t", "u"))), beam=[row("second", depth=0), row("last", depth=1)]))
case("stem_direction", "late-entry", "The second voice enters on beat four. It counts throughout the second beam only, even when the voices cross.",
     both("C5/8 D5/8 E5/8 F5/8 C5/8 D5/8 E5/8 F5/8", "_3 G5/4"))
case("stem_direction", "written-rest", "A rest counts as the other voice, a space does not.", both("C5/2 D5/2", "_2 r/2"))
case("beam_grouping", "pickup", "In a pickup the grid is counted from the end of the full measure.", score([bar(**C, length="3/2", align="right", v="a=C5/8 b=D5/8 c=E5/8"), bar(v="C5/1")]))
case("beam_grouping", "own-time-signature", "In 12/8 under 4/4 three eighths make a beat, also in a pickup. The groups that are written for the 4/4 are for the staff in 4/4 only.",
     styled(score([bar(**HANDS, length="3/2", align="right", v="A4/8 B4/8 C5/8", w="C5/8 D5/8 E5/8 F5/8 r/16", x="r/measure"),
            bar(time="4/4", context={"time": own(q="12/8")}, v="C5/8 D5/8 E5/8 D5/8 C5/8 D5/8 E5/8 D5/8", w="C5/8 D5/8 E5/8 C5/8 D5/8 E5/8 r/2.")], parts=SONG), time_form=[row("m2", grouping="4/4")]))
EIGHTHS = "C5/8 D5/8 E5/8 D5/8 C5/8 D5/8 E5/8 D5/8"
case("beam_grouping", "written-denominator", "In 4/4 a written grouping in eighths joins the sixteenths across the quarter.",
     styled(one("C5/8 D5/16 E5/16 F5/8 r/8 r/2"), time_form=[row("m1", grouping="3+3+2/8")]))
case("beam_grouping", "unflagged-break", "A quarter ends the stretch. The sixteenths before it cannot split the three eighths after it.",
     score([bar(**C,time="3/4",v="C5/16 D5/16 E5/4 F5/8 G5/8 A5/8")]))
case("beam_grouping", "split-chord-before-sixteenths", "The sixteenths on the upper staff cut the stretch there at the quarter, even through a split chord.",
     score([bar(**treble("s", "t"), v=["C5/8 D5/8", {"type":"8","chord":[head("a=E5"),head("B4",staff="t")]}, "F5/16 G5/16 r/2"],w="r/1")],parts=PIANO))
case("beam_hooks", "beat-group-origin", "The end of the second dotted sixteenth is measured from the beat group start, even in the second quarter.",
     styled(one("r/4 a=C5/16. b=D5/16. c=E5/16 r/2"), beam=[row("b",depth=1), row("c",depth=1)]))
case("beam_hooks", "across-a-barline", "The next note is in the next measure, outside the triplet. The last sixteenth points left.",
     styled(score([bar(**C, time="1/8", v=[tuplet("3:2","a=C5/16 b=C5/16 c=C5/16")]), bar(v="d=C5/8")]),
            beam=[row("c",depth=1), row("d",depth=1)], hook=[row("c",level=2,side="right")]))
case("beam_grouping", "written-groups", "Written groups hold until the next written time signature, also when that is the same one.",
     styled(score([bar(**C, v=EIGHTHS), bar(v=EIGHTHS), bar(length="3/2", align="right", v="C5/8 D5/8 E5/8"), bar(time="4/4", v=EIGHTHS)]), time_form=[row("m1", grouping="3+3+2/8")]))
case("beam_grouping", "groups-of-one-staff", "A staff takes the groups from the narrowest row about its time signature; a time signature of its own begins without written groups.",
     styled(score([bar(**treble("s", "t", "u"), v=EIGHTHS, w=EIGHTHS, x=EIGHTHS), bar(context={"time": own(t="4/4")}, v=EIGHTHS, w=EIGHTHS, x=EIGHTHS)], parts=SONG), time_form=[row("m1", grouping="3+3+2/8"), row("m1", scope="q", form="common"), row("m1", scope="u", grouping="2+2/4")]))
case("beam_grouping", "wide-range", "A wide interval does not divide a beam.", one("a=C4/16 b=E4/16 c=A5/16 d=C6/16 r/2."))
case("beat_grouping", "beside-a-tablature", "A tablature that shows another staff has no time signature, and no value; one with heads of its own has both.", score([bar(v="a=E4~1/1", x="b=E4~1/1")], parts=[tablature("s", "t"), tablature(voices=(("x", "u"),)) | {"id": "q", "staves": [{"id": "u", "tablature": {"strings": STRINGS}}]}]))
case("beam_grouping", "tablature", "On a tablature four eighths fill half of 4/4.", score([bar(v="a=E2~6/8 b=E4~1/8 c=E2~6/8 d=E4~1/8 r/2")], parts=tablature()))
case("beam_grouping", "without-default-beams", "`beam_policy: \"none\"` leaves only the written joins.", styled(one("a=C5/8 b=D5/8 c=E5/8 d=C5/8 r/2"), beam=[row("d", depth=1)], **GLOBAL(beam_policy="none")))
case("beam_grouping", "graces", "Graces of one list are joined up to the smaller flag count.", one([note("a=C5/2", graces=items("g=D5/16 h=E5/16 i=D5/8")), "r/2"]))
case("beam_hooks", "ends-of-the-beam", "At the ends of a beam a hook points inward.", one("a=C5/8. b=D5/16 c=C5/16 d=D5/8. r/2"))
case("beam_hooks", "inside-a-beam", "Inside a beam a hook points to the side that completes the beat.", one("a=C5/8 b=D5/16 c=E5/16 d=C5/8 e=D5/16 f=C5/8 g=E5/16 r/8 r/4"))
case("beam_hooks", "own-time-signature", "The end of the note is counted in the values of the staff.", score([bar(**HANDS, v="r/1", w=["a=C5/16 b=D5/8 c=E5/16 d=C5/16 e=D5/16 f=E5/16. g=C5/32 r/4 r/2."])], parts=SONG))
case("beam_hooks", "inside-a-tuplet", "In a tuplet the end of the note against the start of the tuplet decides.", one([tuplet("3:2", "a=C5/8. b=D5/16 c=E5/8"), "r/2."]))
case("stem_direction", "one-voice", "Below the middle line up, on it and above it down; a chord by its outer notes. A whole note and a rest have no value.", score([bar(**C, v="a=A4/4 b=B4/4 (c=E4,d=D5)/4 (e=G4,f=F5)/4"), bar(v="g=C5/2 r/2"), bar(v="h=C5/1")]))
case("stem_direction", "tablature", "On a tablature the stems of a single voice point up.", score([bar(v="a=E2~6/4 b=E4~1/4 c=E4~1/8 d=G4~1/8 e=E4~1/4")], parts=tablature()))
case("stem_direction", "three-voices", "The middle voice points down even below the middle line.",
     score([bar(**C, v="a=C5/2", w="b=G4/2", x="c=C4/2")], parts=part(voices=(("v", "s"), ("w", "s"), ("x", "s")))))
case("stem_direction", "four-voices", "Only the first voice points up, even when both inner voices are low.",
     score([bar({"y": "d=D4/2"}, **C, v="a=D5/2", w="b=A4/2", x="c=F4/2")], parts=part(voices=(("v", "s"), ("w", "s"), ("x", "s"), ("y", "s")))))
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
case("tuplet_placement", "singer", "On a single staff with lyrics the number goes above even with down stems.",
     one([tuplet("3:2", "a=C5/8 b=D5/8 c=E5/8"), "r/2."], lyrics={"p": [words("a:la")]}))
case("tuplet_placement", "two-staves", "On two staves with lyrics the down stems put the number below.",
     score([bar(**treble("s", "t"), v=[tuplet("3:2", "a=C5/8 b=D5/8 c=E5/8"), "r/2."], w="r/1")], parts=PIANO, lyrics={"p": [words("a:la")]}))
case("tuplet_placement", "by-the-stems", "Below when all stems point down, else above.", one([tuplet("3:2", "a=C5/8 b=D5/8 c=E5/8"), tuplet("3:2", "d=E4/8 e=F4/8 f=G4/8"), tuplet("3:2", "d2=E4/4 f2=E5/8"), "r/4"]))
case("mark_placement", "three-classes", "Some marks always above, one always below, the others opposite the stem.", one([note("a=C5/4", marks=["staccato", "strong_accent", "trill", "fermata"]), note("b=E4/4", marks=["staccato", "strong_accent_down"]), note("c=C5/2", marks=["accent", "breath_mark"])]))
case("mark_placement", "two-voices", "With two voices the marks go to the side of the voice; on a whole note above.", score([bar(**C, v=[note("a=C5/1", marks=["accent"])], w=[note("b=E4/1", marks=["accent"])]), bar(v=[note("c=C5/1", marks=["accent"])])], parts=TWO))
case("stacking_order", "marks", "Articulations, technical marks, ornaments, then the fermata; a pin takes its rank.", styled(one([note("a=C5/1", marks=["staccato", "accent", "up_bow", "trill", "fermata"], fingering="1")]), mark=[row("a", mark="accent", placement="above"), row("a", mark="staccato", placement="above"), row("a", mark="fermata", order=1)]))
case("stacking_order", "string-numbers", "The string number is the last of the technical marks; one that is not printed takes no part.", styled(score([bar(**C, v=[note("(a=C4~3,b=G4~1)/1", marks=["staccato"])]), bar(v=[note("c=E4~1/1", marks=["harmonic", "trill"], fingering="0")])], parts=ONE), string=[row("a", print=False)]))
case("stacking_order", "directions", "Figured bass, dynamic, words, chord symbol, tempo, rehearsal mark, from the staff outward on their side.", score([bar(v="a=C4/1", directions={k: [r for r in v if "at" not in r] for k, v in KINDS.items()} | {"harmony": [{"id": "ha", "staff": "s", "value": "C"}], "figured_bass": [{"id": "fi", "staff": "s", "figures": [{"number": "6"}]}], "text": [{"id": "te", "staff": "s", "text": "arco"}, {"id": "t2", "staff": "s", "text": "poco"}]})]))
case("stacking_order", "figures-on-both-sides", "A figured bass with a figure above and one below takes a place on both sides: the chord symbol stands outside it.", styled(score([bar(v="a=C4/1", directions={"harmony": [{"id": "ha", "staff": "s", "value": "C"}], "figured_bass": [{"id": "fi", "staff": "s", "figures": [{"number": "6"}, {"number": "4"}]}]})]), bass_figure=[{"of": "fi", "figure": 2, "placement": "above"}]))
case("dot_placement", "second", "A head in the space above sends the line head's dot below.", one("(a=E4,b=F4)/2. r/4"))
case("dot_placement", "lower-second", "The lower voice chooses below, but the lower space is occupied.", both("c=D5/2. r/4", "(a=F4,b=G4)/2. r/4"))
case("dot_placement", "upper-second", "Only the dot of G moves below. E keeps the space above.", one("(a=E4,b=G4,c=A#4,d=E5)/2. r/4"))
case("dot_placement", "both-spaces", "With both spaces occupied the line head switches once.", one("(a=F4,b=G4,c=A4)/2. r/4"))
case("dot_placement", "stemless", "The second voice places its dot below even without a stem.", score([bar(**C, time="6/4", v="a=D5/1.", w="b=E4/1.")], parts=TWO))
case("dot_placement", "beam", "The other voice enters later in the same beam, so the dot on the lower voice goes below.", both("_3/4 a=C5/16 r/2.", "b=G4/8. c=F4/16 r/2."))
case("dot_placement", "grace", "The grace uses its host's time. Only the second host overlaps the other voice.",
     both("_2 a=A5/2", [note("b=C4/2", graces=items("c=E4/16.")), note("d=D4/2", graces=items("e=G4/16."))]))
case("dot_placement", "grace-on-another-staff", "The rest of the other voice is present on the staff of the grace during the host; the stem points down.",
     score([bar(**treble("s", "t"), v=[note("a=C5/1", graces=[note("b=B4/16.", staff="t")])], w="r/1")], parts=PIANO))
case("dot_placement", "lines-and-spaces", "In its own space for a head in a space, above the line for one on a line.", one("a=A4/4. b=B4/4. r/4"))
case("dot_placement", "two-voices", "With two voices the lower one puts the dot below the line.", both("a=D5/2. r/4", "b=G4/2. r/4"))
# --- curves -----------------------------------------------------------------------------------
case("tie_placement", "single-notes", "Opposite the stem.", score([bar(**C, v="a=C5/2 b=C5/2"), bar(v="c=E4/2 d=E4/2")], tie=[{"from": "a", "to": "b"}, {"from": "c", "to": "d"}]))
case("tie_placement", "chord", "The upper half of a chord above, the lower half below.", one("(a=E4,b=G4,c=C5)/2 (d=E4,e=G4,f=C5)/2", tie=[{"from": "a", "to": "d"}, {"from": "b", "to": "e"}, {"from": "c", "to": "f"}]))
case("tie_placement", "heads-at-one-height", "F and F sharp stand at one height: the higher pitch is the upper head.", one("(a=F4,b=F#4)/2 (c=F4,d=F#4)/2", tie=[{"from": "a", "to": "c"}, {"from": "b", "to": "d"}]))
case("tie_placement", "tablature-chord", "On a tablature the height of the strings counts, not the pitch.", score([bar(v="(a=A3~4,b=C4~3,c=B3~2,d=C5~1)/2 (e=A3~4,f=C4~3,g=B3~2,h=C5~1)/2")], parts=tablature(), tie=[{"from": "b", "to": "f"}, {"from": "c", "to": "g"}]))
case("tie_placement", "two-voices", "On the side of the voice.", both("a=C5/2 b=C5/2", "c=E4/2 d=E4/2", tie=[{"from": "a", "to": "b"}, {"from": "c", "to": "d"}]))
case("tie_start_visible", "two-endings", "A tie that only a jump of the route reaches shares the start stroke.", score([bar(**C, v="a=C5/1"), bar(v="b=C5/1"), bar(v="c=C5/1")], repeat=[{"measures": ["m1", "m3"], "endings": [{"measures": ["m2", "m2"], "times": [1]}, {"measures": ["m3", "m3"], "times": [2]}]}], tie=[{"from": "a", "to": "b"}, {"from": "a", "to": "c"}]))
case("slur_placement", "stems", "Opposite the stems; above when they differ.", score([bar(**C, v="a=C5/2 b=D5/2"), bar(v="c=E4/2 d=F4/2"), bar(v="e=E4/2 f=E5/2")], slur=[{"from": "a", "to": "b"}, {"from": "c", "to": "d"}, {"from": "e", "to": "f"}]))
case("slur_placement", "rest", "A rest has no stem, so the stem at the other end counts.", score([bar(**C, v="a=C5/2 r=r/2"), bar(v="q=r/2 b=E4/2")], slur=[{"from": "a", "to": "r"}, {"from": "q", "to": "b"}]))
case("slur_placement", "grace", "A slur from a grace to its host reads the stem of the grace.", one([note("a=C5/2", graces=items("g=D5/8")), "r/2"], slur=[{"from": "g", "to": "a"}]))
case("notehead_filled", "values", "Half notes and longer values are open.", score([bar(**C, v=[note("a=C5/2", graces=items("g=D5/8")), "b=C5/4 c=C5/8 r/8"]), bar(v="d=C5/1"), bar(length="8", v="e=C5/breve")]))
PAGES = score([bar(v="C4/1")], page_texts=[{"id": r, "role": r, "text": r} for r in ("title", "subtitle", "composer", "lyricist", "arranger", "rights", "part_name", "other")])
case("page_text_area", "roles", "The rights at the foot, everything else at the head.", PAGES)
case("page_text_alignment", "roles", "The composer right, lyricist and arranger left, everything else centred.", PAGES)
