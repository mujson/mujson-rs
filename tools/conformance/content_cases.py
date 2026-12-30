"""Accepted scores for the directory `content`: (subject, what it shows, sections of core.md, score). The seven
worked examples of the specification are listed beside them."""
from large import large
from notation import *
from refuse_annexes import row, styled

CASES = []


def case(subject, shows, sections, document):
    CASES.append({"subject": subject, "shows": shows, "sections": sections.split(), "document": document})


bars = lambda n, **at: [bar(v=f"n{i}=C4/1") | at.get(f"m{i}", {}) for i in range(1, n + 1)]
sign = lambda name, **more: {"directions": {"text": [text(name, words="ad lib.", **more)]}}
# --- time, measures, staves -------------------------------------------------------------------
case("durations", "Written values, dots, nested tuplets, spaces, a whole-measure rest and the onsets that follow.", "7.1 7.4 7.6",
     score([bar(v=["C4/4.. D4/16", tuplet("3:2", ["E4/8", tuplet("5:4", "F4/32 G4/32 _1/8 A4/32 B4/32"), "C5/8"]), "_1/3 r/16 D5/32..."]), bar(v="r/measure"), bar(v="C4/breve", length="8"), bar(v="C4/2 D4/1024")]))
case("durations-of-a-tremolo", "The two notes of a measured tremolo have half of their written duration, also in a tuplet.", "7.1 10.5",
     score([bar(v=["a=C4/2 b=E4/2", tuplet("3:2", "c=C4/4 d=E4/4 F4/4 G4/4")])], tremolo=[{"from": "a", "to": "b", "slashes": 2}, {"from": "c", "to": "d", "slashes": 2}]))
case("meters-and-lengths", "The time signature in force, composite and additive ones, free time, short and long measures.", "6.1 6.2 14.2",
     score([bar(v="C4/1"), bar(v="C4/1"), bar(time="2/4+3/8", v="C4/2"), bar(time="3+2/8"), bar(length="4"), bar(time="senza_misura", length="7/2", v="C4/2."), bar(time="4/2"), bar(length="1/3")]))
# A singer above a piano of two staves with other time signatures.
SONG = [part(), part("q", ("rh", "lh"), (("r", "rh"), ("l", "lh")))]
own = lambda **scopes: {"context": {"time": [{"scope": s, "time": t} for s, t in scopes.items()]}}
case("two-time-signatures", "A piano in 12/8 under a voice in 4/4: its note values, tuplets, spaces and tremolos take 2/3 of their time, a whole-measure rest the measure. All positions count in 4/4. The pickup is a quarter in 4/4, a dotted quarter in 12/8.", "6.2 6.5 7.1 7.4 7.6 10.2 10.5",
     score([bar({"r": "C5/4 D5/8", "l": "r/measure"}, length="1", align="right", v="G4/4", **own(q="12/8")),
            bar({"r": ["C5/8 D5/8 E5/8", tuplet("2:3", "F5/8 G5/8"), "a=G5/4. b=A5/4. r/4."], "l": "_3/2 C3/4. c=D3/2."}, v=["G4/4", tuplet("3:2", "A4/8 B4/8 C5/8"), "d=D5/2"],
                directions={"dynamic": [{"at": "1", "scope": "q", "value": "p"}, {"at": "3/2", "scope": "v", "value": "p"}]}),
            bar({"r": "(e=D3,C5)/1.", "l": "G2/1."}, v="f=D5/1")],
           parts=SONG, tie=[{"from": "d", "to": "f"}, {"from": "c", "to": "e"}], hairpin=[{"from": "m2@3", "to": "m3@2", "kind": "crescendo", "scope": "q"}], tremolo=[{"from": "a", "to": "b", "slashes": 1}]))
case("time-signatures-in-force", "The latest writing that covers a staff holds; in one measure the staff wins over the part and the part over `time`. A new `time` ends every row, and a row can return to the time signature of the measure.", "6.2 6.5 14.2",
     score([bar({"r": "C5/2.", "l": "C3/1"}, v="C5/2.", **own(q="12/8", lh="2/2")), bar({"r": "C5/2.", "l": "C3/1"}, v="C5/2."),
            bar({"r": "C5/2.", "l": "C3/2."}, **own(q="3/2")), bar({"r": "C5/2.", "l": "C3/2."}, **own(rh="4/4")),
            bar({"r": "C5/4.", "l": "C3/4."}, time="2/4", v="C5/4."), bar({"r": "C5/4.", "l": "C3/4."}, **own(lh="6/8")), bar({"r": "C5/1", "l": "C3/2."}, time="4/4", **own(q="4/4", lh="3/4"))], parts=SONG))
case("time-signature-of-an-ossia", "The staff of an ossia has the time signature of its host, which here is not that of the measure.", "5.3 6.2 6.5 7.1 14.2",
     score([bar(v=[note("C4/1.", times=[1])], x=[note("E4/2.", times=[2]), note("F4/2.", times=[2])], **own(s="12/8")), bar(v="D4/1.")], parts=ossia("merge"), repeat=[{"measures": ["m1", "m2"]}]))
case("measure-numbers", "A pickup is measure 0; numbering starts again at `number_from`; `numbered` overrides the default.", "6.3 14.2",
     score([bar(length="1", align="right", v="C4/4"), bar(), bar(), bar(length="1"), bar(length="3", align="right"), bar(), bar(number_from=20), bar(numbered=False), bar(), bar(number_from=-1), bar(length="1", align="right", numbered=True), bar()]))
case("staves-of-heads", "The staff of heads, rests and graces: written, the home staff, or that of the representative head of the host.", "7.2 7.5 14.2",
     score([bar(v=[note("C4/4", staff="t"), "r/4", {"type": "2", "graces": [*items("B3/8"), note("D4/8", staff="s")], "chord": [{"note": "G4"}, {"note": "C4", "staff": "t"}], "tail_graces": items("(E4,G4)/8")}], w="C3/1")], parts=PIANO))
case("keys-of-pitches", "The MIDI number of pitches at the edges of the octave and of the range.", "1.3 7.2",
     score([bar(v="C4/8 Cb4/8 B#3/8 B##3/8 Fbb4/8 E##4/8 C-1/8 G9/8"), bar(v=[note("F##4/4", graces=items("Cb5/8")), "r/2."])]))
case("order-of-unpitched-heads", "Content is ordered by the positions of the instruments: the kick is the lowest note of the chord and carries its syllable and its stem, although the hi-hat is printed below it.", "7.2 7.3",
     styled(score([bar(**PERCUSSION, v="(h=hihat,k=kick)/2 r/2")], parts=DRUMS, arpeggio=[{"bottom": "k", "top": "h"}], lyrics={"p": [words("k:boom")]}), position=[row("h", position=-1)], stem=[row("k", direction="up")]))
case("unpitched-notes", "Notes that name instruments, in chords, as graces and tied. The snare drum struck in m2 sounds on; the lowest instrument stands for the chord.", "1.3 5.4 7.2 7.3 10.2 10.5",
     score([bar(v=[note("(hihat,k=kick)/4", graces=items("snare/16")), "a=snare/4 b=snare/2"]), bar(v="c=snare/2 (d=hihat,kick)/2")], parts=DRUMS, tie=[{"from": "b", "to": "c"}], tremolo=[{"from": "a", "slashes": 2}], lyrics={"p": [words("k:boom")]}))
case("tablature", "The tablature shows the heads of the staff above it, which are written and sound once. One note is struck on two strings; the lower string of the two is tied on.", "5.5 7.2 7.3 7.7 10.2 10.4",
     score([bar(v=["(a=E2~6,b=G3~4,c=G3~3)/2", {"graces": items("g=B3~3/16"), "chord": items("(e=G3~4,d=A3~3)/2")[0]["chord"], "type": "2"}])], parts=tablature("s", "t"), arpeggio=[{"bottom": "a", "top": "c"}], tie=[{"from": "b", "to": "e"}], pull_off=[{"from": "g", "to": "d"}]))
case("tablature-with-notes-of-its-own", "Two voices, rests and an ossia on a tablature; the pitches are concert pitches with a capo and a transposition too.", "5.3 5.5 7.7",
     score([bar(v=["r/4", "E5~2/4", "G4~1/2"], w="C3~5/1", x="_2 A4~1/2", context={"transpose": [{"part": "p", "transpose": "-P8"}], "key": [{"key": ["F#"]}]})], parts=ossia("merge", voices=(("v", "s"), ("w", "s"))) | {"staves": tablature(capo=3)["staves"]}))
case("representative-heads", "The representative head has the lowest spelling, not always the lowest key.", "7.3",
     score([bar(v=["(E#4,Fb4)/2", note("(a=B#4,b=Cb5)/2", graces=items("A4/8"))])], lyrics={"p": [words("a:la")]}))
case("one-head-chord", "A chord with one head reads like a note.", "7.3", score([bar(v=["(a=C4)/2", {"type": "2", "marks": ["up_bow"], "chord": [{"note": "D4", "marks": ["accent"]}]}])]))
CASES[-1]["free"] = True
# --- repeats and jumps ------------------------------------------------------------------------
case("repeat-with-endings", "Three rounds: the first ending on passes 1 and 3, the second on pass 2.", "11.2 11.4",
     score(bars(5), repeat=[{"measures": ["m1", "m4"], "endings": [{"measures": ["m3", "m3"], "times": [1]}, {"measures": ["m4", "m4"], "times": [2, 3]}]}]))
case("last-ending-taken-twice", "An ending that has a pass before the last round returns, also when it is the last one.", "11.2 11.4 14.2",
     score(bars(4), repeat=[{"measures": ["m1", "m3"], "endings": [{"measures": ["m2", "m2"], "times": [2]}, {"measures": ["m3", "m3"], "times": [1, 3]}]}]))
case("nested-repeats", "A repeat in the body and one that fills an ending of the outer repeat.", "11.2 11.4 11.5",
     score(bars(5), repeat=[{"measures": ["m1", "m2"], "rounds": 3}, {"measures": ["m1", "m5"], "endings": [{"measures": ["m3", "m4"], "times": [1]}, {"measures": ["m5", "m5"], "times": [2]}]}, {"measures": ["m3", "m4"]}]))
case("repeat-played-once", "`rounds: 1` is played once, on pass 1.", "11.2 14.2", score(bars(2), repeat=[{"measures": ["m1", "m1"], "rounds": 1}]))
case("da-capo-al-fine", "After the return the repeat is played once, on its last pass; the Fine fires on the third arrival.", "11.3 11.4",
     score(bars(4), repeat=[{"measures": ["m1", "m2"], "endings": [{"measures": ["m1", "m1"], "times": [1]}, {"measures": ["m2", "m2"], "times": [2]}]}], jump=[{"to": "end", "at": "m2@end", "times": [2]}, {"to": "start", "at": "m4@end"}]))
case("con-replica", "With `con` the repeats are played again after the return.", "11.3 11.4", score(bars(3), repeat=[{"measures": ["m1", "m2"]}], jump=[{"to": "start", "at": "m3@end", "replica": "con"}]))
case("dal-segno-al-coda", "D.S. al Coda: back to the sign, then from the second arrival at To Coda to the coda.", "11.3 11.4",
     score(bars(6), target=[{"id": "segno", "at": "m2", "text": "${segno}"}, {"id": "coda", "at": "m6", "text": "${coda}"}],
           jump=[{"to": {"target": "coda"}, "at": "m3@end", "text": "To Coda", "times": [2]}, {"to": {"target": "segno"}, "at": "m5@end", "text": "D.S. al Coda"}]))
case("jumps-inside-measures", "A jump leaves inside a measure and arrives inside another; the tail grace is played before it, the before-grace after it.", "11.3 11.4 11.5 3.9.1",
     score([bar(v=[note("a=C4/2", graces=items("B3/8"), tail_graces=items("D4/8")), note("b=E4/2", graces=items("F4/8"), tail_graces=items("G4/8"))], directions={"text": [text("x", at="2")]}),
            bar(v=[note("c=C4/2", tail_graces=items("D4/8")), note("d=E4/2", graces=items("F4/8"))]), bar(v="e=G4/1")],
           target=[{"id": "t", "at": "m1@2", "text": "${segno}"}, {"id": "u", "at": "m3"}], jump=[{"to": {"target": "t"}, "at": "m2@2", "text": "D.S."}]))
case("two-visits-to-one-measure", "A jump forward inside a measure makes two visits; outside repeats, passes count visits.", "11.4 11.5",
     score([bar(v=[note("a=C4/4", times=[1]), "b=D4/4", "c=E4/4", note("d=F4/4", times=[2]), ]), bar(v="e=G4/1")], target=[{"id": "t", "at": "m1@3"}], jump=[{"to": {"target": "t"}, "at": "m1@1", "text": "${coda}"}]))
case("two-jumps-at-one-cut", "Of several jumps at one cut, the first that matches the arrival is taken.", "11.1 11.4",
     score(bars(3), jump=[{"to": "start", "at": "m2@end", "times": [1, 2]}, {"to": "end", "at": "m2@end", "times": [2, 3]}]))
case("optional-cut", "An optional cut is not taken in the printed reading, but reaching it counts as an arrival.", "12 11.4",
     score(bars(4), target=[{"id": "t", "at": "m4"}], repeat=[{"measures": ["m1", "m1"]}], jump=[{"id": "cut", "to": {"target": "t"}, "optional": True, "at": "m2", "text": "vi-de"}, {"to": "end", "at": "m2", "text": "Fine", "times": [2]}, {"to": "start", "at": "m4@end"}]))
case("optional-repeats", "Optional repeats, with and without endings, are played twice.", "12 11.4", score(bars(5, m1=sign("s1"), m2=sign("s2")), repeat=[
    {"measures": ["m1", "m1"], "signs": ["s1"], "rounds": "optional"}, {"measures": ["m2", "m4"], "signs": ["s2"], "rounds": "optional", "endings": [{"measures": ["m3", "m3"], "times": [1]}, {"measures": ["m4", "m4"], "times": [2]}]}]))
case("open-repeat", "An open repeat with endings: `again` on pass 1, `exit` on pass 2.", "12 11.4", score(bars(4, m1=sign("vamp")), repeat=[
    {"measures": ["m1", "m3"], "signs": ["vamp"], "rounds": "open", "endings": [{"measures": ["m2", "m2"], "text": "vamp", "when": "again"}, {"measures": ["m3", "m3"], "text": "on cue", "when": "exit"}]}]))
# --- passes -----------------------------------------------------------------------------------
case("passes-of-the-outer-repeat", "`of` names the outer repeat; without it `times` counts the inner one.", "3.8 11.5 14.2",
     score([bar(v="a=C4/1"), bar(v=[note("b=D4/2", times=[2]), note("c=E4/2", times=[2], of=["m1", "m3"])], directions={"dynamic": [{"value": "p", "times": [1], "of": ["m1", "m3"]}, {"at": "2", "value": "f", "times": [2]}]}), bar(v="d=F4/1")], repeat=[{"measures": ["m1", "m3"]}, {"measures": ["m2", "m2"], "rounds": 3}]))
case("passes-at-the-end-of-a-measure", "A direction and a hairpin at `end` belong to the measure, an omission that starts there to the next one.", "3.8 11.5",
     score([bar(v="a=C4/1", directions={"text": [text("t", at="end")]}), bar(v="b=D4/1"), bar(v="c=E4/1")], repeat=[{"measures": ["m1", "m1"], "rounds": 3}], hairpin=[{"from": "m1@end", "to": "m2@2", "kind": "crescendo"}], omissions=[{"from": "m1@end", "to": "m3", "signs": ["t"], "voices": ["v"], "times": [1]}]))
case("passes-after-a-return", "After a return without `con` the repeat is on its last pass; `times` reads that pass.", "11.4 11.5", score([bar(v=[note("a=C4/2", times=[1]), note("b=D4/2", times=[2])]), bar(v="c=E4/1")], repeat=[{"measures": ["m1", "m1"]}], jump=[{"to": "start", "at": "m2@end"}]))
# --- what sounds ------------------------------------------------------------------------------
case("cue-notes", "Cue notes, cue rests and their graces are silent; a chord with one sounding head plays its graces.", "7.3 7.5 11.5",
     score([bar(v=[note("C4/4", cue=True, graces=items("B3/8")), {"type": "4", "graces": items("D4/8"), "chord": [{"note": "E4", "cue": True}, {"note": "G4"}]}, note("r/4", cue=True, graces=items("A4/8")), note("r/4", graces=items("B4/8"))])]))
case("merge-ossia", "A merge is always played; `times` divides the passes between the staves.", "5.3 11.5", score([bar(v=[note("a=C4/1", times=[1])], x=[note("b=E4/2", times=[2]), note("c=F4/2", times=[2])]), bar(v="d=D4/1")], parts=ossia("merge"), repeat=[{"measures": ["m1", "m2"]}]))
case("ossia-ranges", "The range of an ossia, from its first note to the end of its last, and the voices a choice replaces.", "5.3 14.2",
     score([bar(v="C4/1", w="C3/1", x="_1 G4/4"), bar(v="C4/1", w="C3/1"), bar(v="C4/2 C4/2", w="C3/1", x="_1 G4/4")], parts=part(staves=("s", "t"), voices=(("v", "s"), ("w", "t"), ("x", "o")), ossia=[{"id": "os", "kind": "decoration", "staves": [{"id": "o", "host": "s"}]}])))
for i, position in enumerate(("first", "middle", "last")):
    case(f"ossia-replaces-{position}-syllable",
         f"The ossia replaces the {position} syllable of a word. The others are sung in order.",
         "5.3 13.4 12", score([bar(v="a=C4/4 b=D4/4 c=E4/4 r/4", x=("", "_1 ", "_2 ")[i] + "x1=G4/4")],
                             parts=ossia("choice"), lyrics={"p": [words(["a:a", "b:mi", "c:go"]), words("x1:go")]}))
case("ossia-choice-with-listed-voices", "Only the listed voices are replaced; in the printed reading all main voices play and the ossia does not.", "5.3 12", score([bar(v="C4/1", w="G3/1", x="E4/1")], parts=ossia("choice", voices=(("v", "s"), ("w", "s")), main_voices=["v"])))
case("omission", "In the printed reading the notes of an omission are played.", "12.1", score([bar(v="a=C4/2 b=D4/2", **sign("vi")), bar(v="c=E4/1")], omissions=[{"id": "om", "heads": ["a", "b"], "signs": ["vi"]}]))
case("arpeggio-between-staves", "The ends of an arpeggio may be written from the top; it changes nothing that sounds.", "10.4", score([bar(v="(a=E4,b=G4)/1", w="(c=C3,d=G3)/1")], parts=PIANO, arpeggio=[{"bottom": "c", "top": "b", "direction": "up"}]))
# --- ties, seen through the length of syllables -----------------------------------------------
LA = lambda *names: {"p": [words(*(f"{n}:la" for n in names))]}
case("tie-over-a-repeat", "A tie from the last to the first note joins over the return of the repeat; at the end the note stands alone.", "10.2", score([bar(v="a=C4/1"), bar(v="b=C4/1"), bar(v="c=D4/1")], repeat=[{"measures": ["m1", "m2"]}], tie=[{"from": "b", "to": "a"}], lyrics=LA("b")))
case("tie-over-a-bridged-gap", "Other notes of the voice hold the key over the gap; the rest breaks the second tie.", "10.2",
     score([bar(v="a=C4/4 D4/4 b=C4/4 r/4"), bar(v="c=C4/4 r/4 d=C4/4 r/4")], tie=[{"from": "a", "to": "b"}], lyrics=LA("a", "c")))
case("tie-over-a-gap-and-a-barline", "The notes of the gap may stand on both sides of a barline.", "10.2", score([bar(v="a=C4/2 D4/2"), bar(v="E4/4 b=C4/2.")], tie=[{"from": "a", "to": "b"}], lyrics=LA("a")))
case("tie-over-a-gap-with-a-hole", "On the first pass a note of the gap is not selected, so nothing holds the key there; on the second the tie joins.", "10.2 11.5",
     score([bar(v=["a=C4/4", note("D4/4", times=[2]), "b=C4/2"])], repeat=[{"measures": ["m1", "m1"]}], tie=[{"from": "a", "to": "b"}], lyrics=LA("a")))
case("tie-from-a-grace", "A grace is tied to its host, which is tied on: the host is no new attack, and its syllable lasts as long as the tied notes.", "10.2 10.3 13.4",
     score([bar(v=[note("a=C4/2", graces=items("g=C4/8")), "b=C4/2"])], tie=[{"from": "g", "to": "a"}, {"from": "a", "to": "b"}], lyrics=LA("a")))
case("tremolo-between-two-spellings-of-a-ratio", "The two notes of a tremolo have the same scaling by the tuplets around them; `3:2` and `6:4` are equal here.", "7.1 10.5",
     score([bar(v=[tuplet("3:2", "C4/8 D4/8 a=E4/4"), tuplet("6:4", "b=F4/4 G4/8 G4/8 G4/8 G4/8 G4/8"), "r/4"])], tremolo=[{"from": "a", "to": "b", "slashes": 2}]))
case("tie-from-the-first-note-of-a-tremolo", "The first note ends with its last stroke; the strokes of the second hold the key until the tied note.", "10.2 10.5",
     score([bar(v="a=C4/1 b=E4/1"), bar(v="c=C4/1")], tremolo=[{"from": "a", "to": "b", "slashes": 1}], tie=[{"from": "a", "to": "c"}], lyrics=LA("a")))
case("tie-broken-by-another-attack", "Another voice of the part strikes the key in the gap, so the tie from `a` joins only on the second pass.", "10.2",
     score([bar(v="a=C4/4 D4/4 b=C4/2", w=["r/4", note("c=C4/4", times=[1]), "r/2"])], parts=TWO, repeat=[{"measures": ["m1", "m1"]}], tie=[{"from": "a", "to": "b"}], lyrics=LA("a")))
THREE = part(voices=(("v", "s"), ("w", "s"), ("x", "s")))
case("tie-continued-beside-another-attack", "On the first pass `c` is tied to `d` where a third voice strikes the key. The tied note is no new attack, the third voice is one, so `a` is tied to `b` only on the second pass.", "10.2",
     score([bar(v="a=C4/4 D4/4 b=C4/2", w="c=C4/4 d=C4/4 r/2", x=["r/4", note("C4/4", times=[1]), "r/2"])], parts=THREE, repeat=[{"measures": ["m1", "m1"]}], tie=[{"from": "a", "to": "b"}, {"from": "c", "to": "d"}], lyrics=LA("a")))
case("tie-into-another-voice", "A tie may lead into another voice, to a note that begins while the first still sounds.", "10.2", score([bar(v="a=C4/2 b=E4/2", w="r/4 c=C4/2 r/4")], parts=TWO, tie=[{"from": "a", "to": "c"}], lyrics=LA("a")))
case("tie-to-the-first-note-of-a-tremolo", "The tied sound, and the syllable on it, lasts until the last stroke of the first note, inside the time of the second.", "10.2 10.5 13.4",
     score([bar(v="x=C4/1"), bar(v="a=C4/1 b=E4/1")], tremolo=[{"from": "a", "to": "b", "slashes": 1}], tie=[{"from": "x", "to": "a"}], lyrics=LA("x")))
case("tie-of-a-tremolo", "The first note of a tremolo ends with its last stroke, inside the time of the second.", "10.2 10.5", score([bar(v="a=C4/1 b=E4/1"), bar(v="c=E4/1")], tremolo=[{"from": "a", "to": "b", "slashes": 1}], tie=[{"from": "b", "to": "c"}], lyrics=LA("a", "b")))
# --- lyrics -----------------------------------------------------------------------------------
case("verses-in-a-repeat", "Two verses are sung in turn, a line with its own `times` on both passes, and a single verse in another repeat every time.", "13.3 13.4",
     score([bar(v="a=C4/1"), bar(v="b=D4/1"), bar(v="c=E4/1")], repeat=[{"measures": ["m1", "m2"]}, {"measures": ["m3", "m3"]}], lyrics={"p": [words("a:one", "c:all"), words("a:two"), words("b:both", times=[1, 2])]}))
case("single-verse-twice", "A single verse under a repeat is sung every time.", "13.3", score(bars(2), repeat=[{"measures": ["m1", "m2"]}], lyrics={"p": [words("n1:la", "n2:lu")]}))
case("two-singers", "Lines in two voices are two singers; a line that changes the voice remains one.", "13.4",
     score([bar(v="a=C4/4 b=D4/4 c=E4/2", w="d=C3/2 e=D3/2")], parts=TWO, lyrics={"p": [words("a:Ah_", "e:oh"), words("d:Uh_", times=[1])]}))
case("extender-to-a-rest", "An extender runs to the last note before a rest, and to a note that its line does not sing.", "13.4 14.2", score([bar(v="a=C4/4 b=D4/4 r/4 c=E4/4"), bar(v="d=F4/2 e=G4/2")], lyrics={"p": [words("a:Ah_", "c:oh_")]}))
case("extender-over-the-end-of-a-repeat", "An extender ends at a route transition and before a note that is not selected.", "13.4", score([bar(v=["a=C4/2 b=D4/2"]), bar(v=[note("c=E4/2", times=[2]), "d=F4/2"]), bar(v="e=G4/1")], repeat=[{"measures": ["m1", "m2"]}], lyrics={"p": [words("a:Ah_")]}))
case("words-under-cue-notes", "Words under cue notes are printed and not sung, and do not count as a verse.", "13.1 13.3", score([bar(v=["a=C4/2", note("b=D4/2", cue=True)]), bar(v="c=E4/1")], repeat=[{"measures": ["m1", "m2"]}], lyrics={"p": [words("b:(cue)", language="en"), words("a:la", "b:lo", "c:lu")]}))
CASES[-1]["document"]["lyrics"]["p"][0]["words"][0][0]["text"] = "cue"
case("syllable-under-a-chord", "A syllable is sung on the lowest sounding head: here the cue head is below it.", "13.4", score([bar(v=[{"type": "1", "chord": [{"id": "a", "note": "C4", "cue": True}, {"id": "b", "note": "E4"}]}])], lyrics=LA("a")))
case("refrain-after-two-verses", "Two verses and a refrain for both, without a repeat sign.", "13.5 14.2", score(bars(4), lyrics={"p": [words("n2:one"), words("n2:two"), words("n3:all", times=[1, 2])]}))
case("one-line-continued-in-a-second", "A text that goes on in a second line makes no verses, and no repeat.", "13.5", score(bars(2), lyrics={"p": [words("n1:one"), words("n2:two")]}))
case("strophic-repeat-of-two-parts", "The verses of two parts propose the same rounds; the repeat covers both.", "13.5", score([bar(v="a=C4/1"), bar(v="b=D4/1", x="c=C3/1"), bar(v="e=E4/1", x="d=D3/1")], parts=[ONE, SECOND], lyrics={"p": [words("a:one", "b:one"), words("a:two", "b:two")], "q": [words("c:one", "d:one"), words("c:two", "d:two")]}))
case("rule-set-unspecified", "`unspecified` changes nothing for a content reader.", "4.2", score(bars(1), rules="unspecified"))
case("large-score", "400 measures with many kinds of records: for speed, and for names whose order is not that of their digits.", "3.9.2 10.2 11.4 11.5 13.4", large())
# --- worked examples of the specification: files in spec/spec/examples ----------------------
EXAMPLES = {"languages": "13.2 13.3", "lyrics": "13.4", "ossia": "5.3 7.3 7.4 13.1", "passes": "3.8 11.5", "strophic": "13.5", "ties": "10.2", "traversal": "11.4"}
