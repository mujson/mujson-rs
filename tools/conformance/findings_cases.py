"""Accepted scores for the directory `findings`: (subject, what it shows, score, [(record, kind)])."""
from notation import *
from refuse_annexes import row, styled

UNREACHED, AGAINST, RULES = "unreachable content", "text against value", "unknown rule set"
M = "/music/measures/0"
CASES = []


def case(subject, shows, document, *found):
    CASES.append({"subject": subject, "shows": shows, "document": document, "findings": [{"at": at, "kind": kind} for at, kind in found]})


TWICE = {"repeat": [{"measures": ["m1", "m1"]}]}
case("unreached-note", "A note on pass 3 of two.", score([bar(v=["C4/2", note("D4/2", times=[1, 3])])], **TWICE), (f"{M}/voices/v/1", UNREACHED))
case("unreached-chord-and-rest", "A chord on pass 3 of two, and a rest whose pass 2 is a second visit that does not come.", score([bar(v=[{"type": "1", "times": [3], "chord": items("(C4,E4)/1")[0]["chord"]}]), bar(v=[note("r/1", times=[2])])], **TWICE), (f"{M}/voices/v/0", UNREACHED), ("/music/measures/1/voices/v/0", UNREACHED))
case("unreached-direction", "A dynamic on pass 3 of two.", score([bar(v="C4/1", directions={"dynamic": [{"value": "p"}, {"at": "2", "value": "f", "times": [3]}]})], **TWICE), (f"{M}/directions/dynamic/1", UNREACHED))
case("unreached-hairpin", "A hairpin on pass 2 of a measure that is visited once.", score([bar(v="C4/1")], hairpin=[{"from": "m1", "to": "m1@2", "kind": "crescendo", "times": [2]}]), ("/music/spans/hairpin/0", UNREACHED))
case("unreached-tie", "A tie to a note that no reading selects.", score([bar(v="a=C4/1"), bar(v=[note("b=C4/1", times=[2])])], tie=[{"from": "a", "to": "b"}]), ("/music/measures/1/voices/v/0", UNREACHED), ("/music/spans/tie/0", UNREACHED))
case("unreached-jump", "A Fine on the first arrival after a D.C. on the same arrival, and a Fine whose arrival does not come.", score([bar(v="a=C4/1"), bar(v="b=D4/1")], jump=[{"to": "end", "at": "m1@end", "times": [3]}, {"to": "start", "at": "m2@end"}, {"to": "end", "at": "m2@end"}]), ("/music/routes/jump/0", UNREACHED), ("/music/routes/jump/2", UNREACHED))
case("unreached-omission", "An omission on pass 3 of two.", score([bar(v="a=C4/1", directions={"text": [text("vi")]})], omissions=[{"heads": ["a"], "signs": ["vi"], "times": [3]}], **TWICE), ("/music/omissions/0", UNREACHED))
case("unreached-ossia", "An ossia choice in a measure that a jump leaves out.", score([bar(v="C4/1"), bar(v="D4/1", x="E4/1"), bar(v="F4/1")], parts=ossia("choice"), jump=[{"to": "end", "at": "m1@end"}]), ("/music/parts/0/ossia/0", UNREACHED))
case("unreached-verse", "A third verse under a repeat of two rounds.", score([bar(v="a=C4/1")], lyrics={"p": [words("a:one"), words("a:two"), words("a:three")]}, **TWICE), ("/lyrics/p/2", UNREACHED))
case("reached-only-by-a-choice", "What only another reading reaches is no finding: here the open repeat may be played three times.", score([bar(v=["C4/2", note("D4/2", times=[3])], directions={"text": [text("vamp")]})], repeat=[{"measures": ["m1", "m1"], "signs": ["vamp"], "rounds": "open"}]))
case("reached-by-the-third-round-of-a-vamp", "The number of rounds that the readings try comes from every written pass, here from a lyric line; on pass 4 no note is left to sing.", score([bar(v=["a=C4/2", note("b=D4/2", times=[1, 2, 3])], directions={"text": [text("vamp")]})], repeat=[{"measures": ["m1", "m1"], "signs": ["vamp"], "rounds": "open"}],
     lyrics={"p": [words("a:three", times=[3]), words("b:four", times=[4])]}), ("/lyrics/p/1", UNREACHED))
case("dynamic-against-its-value", "The sign in the text is another dynamic; a sign that only holds one is not.", score([bar(v="C4/1", directions={"dynamic": [{"value": "p", "text": "${dynamicForte} subito"}, {"at": "2", "value": "p", "text": "${dynamicPiano} subito"}]})]), (f"{M}/directions/dynamic/0", AGAINST))
case("chord-symbol-against-its-value", "The text reads as another chord.", score([bar(v="C4/1", directions={"harmony": [{"staff": "s", "value": "C7", "text": "C9"}, {"staff": "s", "at": "2", "value": "C7", "text": "blues"}]})]), (f"{M}/directions/harmony/0", AGAINST))
case("chord-symbol-in-brackets", "One pair of brackets around the text of an unnamed chord symbol is no part of the chord.", score([bar(v="C4/1", directions={"harmony": [{"staff": "s", "value": "C7", "text": "(C9)"}, {"staff": "s", "at": "2", "value": "C7", "text": "(C7)"}, {"staff": "s", "at": "3", "value": "C7", "text": "((C9))"}]})]), (f"{M}/directions/harmony/0", AGAINST))
case("ending-against-its-passes", "The label names other passes than `times`.", score([bar(v="C4/1"), bar(v="D4/1")], repeat=[{"measures": ["m1", "m2"], "endings": [{"measures": ["m1", "m1"], "text": "1., 3.", "times": [1]}, {"measures": ["m2", "m2"], "text": "last time", "times": [2]}]}]), ("/music/routes/repeat/0/endings/0", AGAINST))
case("jump-against-its-destination", "The words D.C. at a jump to the end.", score([bar(v="C4/1"), bar(v="D4/1")], jump=[{"to": "end", "at": "m1@end", "text": "*D.C.*", "times": [2]}, {"to": "start", "at": "m2@end"}]), ("/music/routes/jump/0", AGAINST))
case("unknown-rule-set", "Another rule set than `standard/1`.", score([bar(v="C4/1")], rules="com.example.house/2"), ("", RULES))
case("rule-set-unspecified", "`unspecified` is no finding.", score([bar(v="C4/1")], rules="unspecified"))
