use super::*;
use crate::codes::*;
use crate::names::{target, RecordKind as Kind, Target};
use crate::scalar::{Auto, Rule::*, NOTE, SCOPE, STAFF};
use crate::DerivationRule as By;

const TEXT: &str = INVALID_PRINTED_TEXT;
const DIR_LOCAL: crate::scalar::Rule = Local(INVALID_DIRECTION_POSITION);
const DIR_PASSES: &str = INVALID_DIRECTION_PASSES;
const ROUTE: &str = INVALID_ROUTE;
const SPAN_P: crate::scalar::Rule = Position(false, INVALID_ANCHOR_POSITION);
const PEDAL_P: crate::scalar::Rule = Position(false, INVALID_PEDAL_POSITION);
const SIGN: Target = target(&[Kind::Text, Kind::Line], INVALID_CHOICE);
const NOTE_OR_REST: Target = target(
    &[Kind::Note, Kind::GraceNote, Kind::Rest],
    INVALID_ANCHOR_EVENT,
);
const DIRECTION_STAFF: Target = target(&[Kind::Staff, Kind::OssiaStaff], INVALID_DIRECTION_SCOPE);

record!(
    /// The directions of a measure, one list for each kind.
    #[derive(Default)] Directions, "Directions" {
    /// The rehearsal marks.
    rehearsal [default]: Option<Vec<Rehearsal>> => Empty;
    /// The chord symbols.
    harmony [default]: Option<Vec<Harmony>> => Empty;
    /// The figured bass.
    figured_bass [default]: Option<Vec<FiguredBass>> => Empty;
    /// The dynamics.
    dynamic [default]: Option<Vec<Dynamic>> => Empty;
    /// The printed words.
    text [default]: Option<Vec<TextDirection>> => Empty;
    /// The tempo marks.
    tempo [default]: Option<Vec<Tempo>> => Empty;
});
record!(
    /// A rehearsal mark, for the whole score.
    Rehearsal, "$record", Rehearsal {
    id [default]: Option<String>;
    at [default]: Option<String> => DIR_LOCAL;
    /// The printed mark.
    text: String => Print(false, Auto::Forbid, TEXT);
    times [default]: Option<Vec<u32>> => Times(DIR_PASSES), Derived(&[By::PassSetTimes]);
    of [default]: Option<[String; 2]> => Range(DIR_PASSES), Derived(&[By::PassSetOf]);
});
record!(
    /// A chord symbol.
    Harmony, "$record", Harmony {
    id [default]: Option<String>;
    at [default]: Option<String> => DIR_LOCAL;
    /// The staff at which the symbol stands.
    staff: String => Required(INVALID_DIRECTION), Ref(DIRECTION_STAFF);
    /// The chord, such as `Cmaj7(b9)/E`, or `N.C.` for no chord.
    value: String => Harmony;
    /// The text printed in place of the symbol; omitted, the symbol in its style (rule
    /// `harmony_style`).
    text [default]: Option<String> => Print(false, Auto::Omit, TEXT);
    times [default]: Option<Vec<u32>> => Times(DIR_PASSES), Derived(&[By::PassSetTimes]);
    of [default]: Option<[String; 2]> => Range(DIR_PASSES), Derived(&[By::PassSetOf]);
});
record!(
    /// The figured bass at one cut.
    FiguredBass, "$record", FiguredBass {
    id [default]: Option<String>;
    at [default]: Option<String> => DIR_LOCAL;
    /// The staff at which the figures stand.
    staff: String => Required(INVALID_DIRECTION), Ref(DIRECTION_STAFF);
    times [default]: Option<Vec<u32>> => Times(DIR_PASSES), Derived(&[By::PassSetTimes]);
    of [default]: Option<[String; 2]> => Range(DIR_PASSES), Derived(&[By::PassSetOf]);
    /// The figures, from top to bottom.
    figures: Vec<Figure>;
});
record!(
    /// One figure of a figured bass.
    Figure, "$record" {
    /// The signs before the number.
    prefix [default]: Option<String> => Plain(false, INVALID_FIGURED_BASS);
    /// The number.
    number [default]: Option<String> => Plain(false, INVALID_FIGURED_BASS);
    /// The signs after the number.
    suffix [default]: Option<String> => Plain(false, INVALID_FIGURED_BASS);
    /// Whether an extension line starts, continues or stops here.
    extend [default]: Option<String> => OneOf("start continue stop", INVALID_FIGURED_BASS);
});
record!(
    /// A dynamic, which holds for its scope until the next one.
    Dynamic, "$record", Dynamic {
    id [default]: Option<String>;
    /// The earlier dynamic to which the music returns, in place of a `value`.
    return_to [default]: Option<String> => Ref(target(&[Kind::Dynamic], INVALID_DYNAMIC_RETURN));
    at [default]: Option<String> => DIR_LOCAL;
    /// The part, staff or voice concerned; omitted, the whole score.
    scope [default]: Option<String> => Ref(SCOPE);
    /// The dynamic; required without `return_to`.
    value [default]: Option<String> => Dynamic;
    /// The text printed in place of the dynamic sign; `${auto}` inserts the sign.
    text [default]: Option<String> => Print(false, Auto::Allow, TEXT);
    times [default]: Option<Vec<u32>> => Times(DIR_PASSES), Derived(&[By::PassSetTimes]);
    of [default]: Option<[String; 2]> => Range(DIR_PASSES), Derived(&[By::PassSetOf]);
});
record!(
    /// Printed words at a staff.
    TextDirection, "$record", Text {
    id [default]: Option<String>;
    at [default]: Option<String> => DIR_LOCAL;
    /// The staff at which the words stand.
    staff: String => Required(INVALID_DIRECTION), Ref(DIRECTION_STAFF);
    /// The words.
    text: String => Print(false, Auto::Forbid, TEXT);
    times [default]: Option<Vec<u32>> => Times(DIR_PASSES), Derived(&[By::PassSetTimes]);
    of [default]: Option<[String; 2]> => Range(DIR_PASSES), Derived(&[By::PassSetOf]);
});
record!(
    /// A tempo mark, for the whole score.
    Tempo, "$record", Tempo {
    id [default]: Option<String>;
    /// The earlier tempo to which the music returns.
    return_to [default]: Option<String> => Ref(target(&[Kind::Tempo], INVALID_SCORE_TEMPO_POINT));
    at [default]: Option<String> => DIR_LOCAL;
    /// The printed text; `${auto}` inserts the metronome mark, which is also the text when omitted.
    text [default]: Option<String> => Print(false, Auto::Allow, TEXT);
    /// The note value counted, or the left side of an equation of note values.
    beat [default]: Option<String> => MetronomeValue, Default("4");
    /// The number of beats per minute.
    bpm [default]: Option<serde_json::Number> => Bpm;
    /// The right side of an equation of note values, in place of `bpm`.
    equals [default]: Option<String> => MetronomeValue;
    times [default]: Option<Vec<u32>> => Times(DIR_PASSES), Derived(&[By::PassSetTimes]);
    of [default]: Option<[String; 2]> => Range(DIR_PASSES), Derived(&[By::PassSetOf]);
});

record!(
    /// The records with two ends, one list for each kind.
    #[derive(Default)] Spans, "Spans" {
    /// Chords broken from one head to another.
    arpeggio [default]: Option<Vec<Arpeggio>> => Empty;
    /// Glissandos.
    glissando [default]: Option<Vec<Glissando>> => Empty;
    /// Crescendos and diminuendos.
    hairpin [default]: Option<Vec<Hairpin>> => Empty;
    /// Hammer-ons.
    hammer_on [default]: Option<Vec<HammerOn>> => Empty;
    /// Position lines: lines on the page, with or without text.
    line [default]: Option<Vec<Line>> => Empty;
    /// Brackets around heads that are not broken.
    non_arpeggiate [default]: Option<Vec<NonArpeggiate>> => Empty;
    /// Octave lines.
    octave_line [default]: Option<Vec<OctaveLine>> => Empty;
    /// Pedals.
    pedal [default]: Option<Vec<Pedal>> => Empty;
    /// Pull-offs.
    pull_off [default]: Option<Vec<PullOff>> => Empty;
    /// Slides.
    slide [default]: Option<Vec<Slide>> => Empty;
    /// Slurs.
    slur [default]: Option<Vec<Slur>> => Empty;
    /// Ties.
    tie [default]: Option<Vec<Tie>> => Empty;
    /// Measured tremolos.
    tremolo [default]: Option<Vec<Tremolo>> => Empty;
    /// Lines that show the course of a voice.
    voice_leading [default]: Option<Vec<VoiceLeading>> => Empty;
});
record!(
    /// A tie, which joins two heads of the same key into one sound.
    Tie, "$record" {
    /// The head that sounds.
    from: String => NotePoint(NOTE, false);
    /// The head that is not struck again.
    to: String => NotePoint(NOTE, false);
});
record!(
    /// A slur.
    Slur, "$record", Span {
    id [default]: Option<String>;
    /// The head or rest where the slur starts.
    from: String => NotePoint(NOTE_OR_REST, false);
    /// The head or rest where the slur ends.
    to: String => NotePoint(NOTE_OR_REST, false);
});
record!(
    /// A line that shows the course of a voice; printed only.
    VoiceLeading, "$record", Span {
    id [default]: Option<String>;
    /// The head where the line starts.
    from: String => NotePoint(NOTE, false);
    /// The head where the line ends.
    to: String => NotePoint(NOTE, false);
});
macro_rules! labeled_span {
    ($(#[doc = $doc:literal])+ $name:ident) => {
        record!(
            $(#[doc = $doc])+
            $name, "$record", Span {
            id [default]: Option<String>;
            /// The point where the line starts: a head, or `n@end` for the end of its note.
            from: String => NotePoint(NOTE, true);
            /// The point where the line ends: a head, or `n@end` for the end of its note.
            to: String => NotePoint(NOTE, true);
            /// The printed text; empty, only the line is printed.
            text [default]: Option<String> => Print(true, Auto::Forbid, TEXT), Default("");
        });
    };
}
labeled_span!(
    /// A glissando between two points.
    Glissando
);
labeled_span!(
    /// A slide between two points.
    Slide
);
record!(
    /// A hammer-on between two points.
    HammerOn, "$record", Span {
    id [default]: Option<String>;
    /// The point where the arc starts: a head, or `n@end` for the end of its note.
    from: String => NotePoint(NOTE, true);
    /// The point where the arc ends: a head, or `n@end` for the end of its note.
    to: String => NotePoint(NOTE, true);
});
record!(
    /// A pull-off between two points.
    PullOff, "$record", Span {
    id [default]: Option<String>;
    /// The point where the arc starts: a head, or `n@end` for the end of its note.
    from: String => NotePoint(NOTE, true);
    /// The point where the arc ends: a head, or `n@end` for the end of its note.
    to: String => NotePoint(NOTE, true);
});
record!(
    /// A chord broken from one head to another.
    Arpeggio, "$record", Span {
    id [default]: Option<String>;
    /// The lowest head.
    bottom: String => Ref(NOTE);
    /// The highest head.
    top: String => Ref(NOTE);
    /// The direction of the arrow; omitted, no arrow.
    direction [default]: Option<String> => OneOf("up down", INVALID_ARPEGGIO_TARGET);
});
record!(
    /// A bracket around heads that are not broken.
    NonArpeggiate, "$record", Span {
    id [default]: Option<String>;
    /// The lowest head.
    bottom: String => Ref(NOTE);
    /// The highest head.
    top: String => Ref(NOTE);
});
record!(
    /// A measured tremolo.
    Tremolo, "$record", Span {
    id [default]: Option<String>;
    /// The first or only note; for a chord, its representative head.
    from: String => Ref(target(&[Kind::Note], INVALID_ANCHOR_EVENT));
    /// The second note; omitted, the first is repeated.
    to [default]: Option<String> => Ref(target(&[Kind::Note], INVALID_ANCHOR_EVENT));
    /// The number of slashes.
    slashes: u8 => Int(1, 8, INVALID_TREMOLO);
});
record!(
    /// A crescendo or diminuendo.
    Hairpin, "$record", Hairpin {
    id [default]: Option<String>;
    /// The global cut where the hairpin starts, such as `m2@3/2`.
    from: String => SPAN_P;
    /// The global cut where the hairpin ends.
    to: String => SPAN_P;
    /// Whether it is a crescendo or a diminuendo.
    kind: HairpinKind;
    /// The part, staff or voice concerned; omitted, the whole score.
    scope [default]: Option<String> => Ref(SCOPE);
    times [default]: Option<Vec<u32>> => Times(INVALID_HAIRPIN_TIMES), Derived(&[By::PassSetTimes]);
    of [default]: Option<[String; 2]> => Range(INVALID_HAIRPIN_TIMES), Derived(&[By::PassSetOf]);
    /// Whether it comes from silence, or goes to silence.
    niente [default]: Option<bool> => Default("false");
});
record!(
    /// A pedal, from its press to its release.
    Pedal, "$record", Pedal {
    id [default]: Option<String>;
    /// The global cut of the press, such as `m2@3/2`.
    from: String => PEDAL_P;
    /// The global cut of the release.
    to: String => PEDAL_P;
    /// The pedal.
    kind: PedalKind => Required(INVALID_PEDAL_SPAN);
    /// The part that uses the pedal.
    part: String => Ref(target(&[Kind::Part], INVALID_PEDAL_SPAN));
    /// Whether the pedal is pressed after the grace notes at its cut.
    after_graces [default]: Option<bool> => Default("false");
    /// The points where the pedal is released and pressed again.
    changes [default]: Option<Vec<PedalChange>> => Empty;
});
record!(
    /// A point where a pedal is released and pressed again.
    PedalChange, "$record", PedalChange {
    id [default]: Option<String>;
    /// The global cut of the change.
    at: String => PEDAL_P;
});
record!(
    /// An octave line; pitches are concert pitches, so it does not change what sounds.
    OctaveLine, "$record", OctaveLine {
    id [default]: Option<String>;
    /// The global cut where the line starts, such as `m2@3/2`.
    from: String => SPAN_P;
    /// The global cut where the line ends.
    to: String => SPAN_P;
    /// The displacement.
    sign: String => OneOf("8va 8vb 15ma 15mb 22ma 22mb", INVALID_OCTAVE_LINE);
    /// The staff on which the line acts.
    staff: String => Ref(STAFF);
    after_graces [default]: Option<bool> => Default("false");
});
record!(
    /// A position line: a line at a place of the score, printed only.
    Line, "$record", Line {
    id [default]: Option<String>;
    /// The global cut where the line starts, such as `m2@3/2`.
    from: String => SPAN_P;
    /// The global cut where the line ends.
    to: String => SPAN_P;
    /// The part, staff or voice concerned; omitted, the whole score.
    scope [default]: Option<String> => Ref(SCOPE);
    /// The text printed at the start of the line.
    text [default]: Option<String> => Print(true, Auto::Forbid, TEXT), Default("");
});

record!(
    /// What gives the order in which the measures are played.
    #[derive(Default)] Routes, "Routes" {
    /// The repeats, with their endings.
    repeat [default]: Option<Vec<Repeat>> => Empty;
    /// The places to which a jump can go.
    target [default]: Option<Vec<RouteTarget>> => Empty;
    /// The jumps: D.C., D.S., To Coda, Fine and optional cuts.
    jump [default]: Option<Vec<Jump>> => Empty;
});
record!(
    /// A passage that is played more than once.
    Repeat, "Repeat", Repeat {
    id [default]: Option<String>;
    /// The first and last measure of the repeat, its endings included.
    measures: [String; 2] => Range(INVALID_REPEAT);
    /// The text directions or position lines that tell the player about the choice; required for an
    /// optional or open repeat.
    signs [default]: Option<Vec<String>> => RefList(SIGN), Distinct(INVALID_CHOICE), Empty;
    /// How often the repeat is played, or `optional` or `open` for a choice of the player; omitted,
    /// 2 or the highest number of its endings (rule `repeat_rounds`).
    rounds [default]: Option<Rounds>;
    /// The endings.
    endings [default]: Option<Vec<Ending>> => Empty;
});
/// The `rounds` of a repeat: a number of rounds or a variable count.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum Rounds {
    /// A fixed number of rounds, at least 1.
    Fixed(u32),
    /// `"optional"` or `"open"`.
    Variable(VariableRounds),
}
/// A repeat whose number of rounds the performer chooses.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum VariableRounds {
    /// `"optional"`: the repeat may be skipped.
    Optional,
    /// `"open"`: the passage repeats until a cue.
    Open,
}

impl Wire for Rounds {
    fn process(value: &mut Value, path: &Path, ctx: &mut Context<'_>) -> Result<()> {
        if value.is_string() {
            OneOf("optional open", ROUTE).apply(value, path, ctx)?;
        } else {
            u32::process(value, path, ctx)?;
            Int(1, i64::from(u32::MAX), ROUTE).apply(value, path, ctx)?;
        }
        Ok(())
    }
}

/// An ending of a repeat.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum Ending {
    /// An ending played on the listed passes (`times`).
    Counted(CountedEnding),
    /// An ending of an open repeat, selected by `when`.
    Open(OpenEnding),
}
impl Wire for Ending {
    fn process(value: &mut Value, path: &Path, ctx: &mut Context<'_>) -> Result<()> {
        match (value.get("when"), value.get("times")) {
            (Some(_), None) => OpenEnding::process(value, path, ctx),
            (None, Some(_)) => CountedEnding::process(value, path, ctx),
            (Some(_), Some(_)) => Err(crate::Fault::new(
                ROUTE,
                path,
                "This ending has both \"times\" and \"when\". Write \"times\" in a repeat with a \
                 number of rounds, or \"when\" in an open one.",
            )),
            (None, None) => Err(crate::Fault::new(
                ROUTE,
                path,
                "This ending does not say when it is played. Write \"times\", such as [1], or \
                 \"when\" in an open repeat.",
            )),
        }
    }
}
record!(
    /// An ending played on the listed passes.
    CountedEnding, "$record" {
    /// The first and last measure under the bracket.
    measures: [String; 2] => Range(INVALID_ROUTE_ENDING);
    /// The printed label; omitted, the pass numbers.
    text [default]: Option<String> => Print(false, Auto::Omit, TEXT), Stated;
    /// The passes on which the ending is taken.
    times: Vec<u32> => Times(ROUTE);
});
record!(
    /// An ending of an open repeat.
    OpenEnding, "$record" {
    /// The first and last measure under the bracket.
    measures: [String; 2] => Range(INVALID_ROUTE_ENDING);
    /// The printed label.
    text: String => Print(false, Auto::Forbid, TEXT);
    /// Whether the ending is taken before playing again or on leaving the repeat.
    when: EndingWhen;
});

record!(
    /// A place to which a jump can go.
    RouteTarget, "$record", Target {
    id [default]: Option<String>;
    /// The global cut of the target, such as `m2` or `m2@end`.
    at: String => SPAN_P;
    /// The printed sign or text, such as `${segno}`.
    text [default]: Option<String> => Print(true, Auto::Forbid, TEXT), Default("");
});
record!(
    /// A jump: D.C., D.S., To Coda, Fine or an optional cut.
    Jump, "$record", Jump {
    id [default]: Option<String>;
    /// Where the music goes on: the start or end of the score, or a target.
    to: JumpDestination;
    /// Whether the jump is an optional cut, which the player may take.
    optional [default]: Option<bool> => Default("false");
    /// The global cut where the jump leaves, such as `m8@end`.
    at: String => SPAN_P;
    /// The printed words or sign; omitted, `D.C.` for `start` and `Fine` for `end`.
    text [default]: Option<String> => Print(false, Auto::Allow, TEXT), Stated;
    /// The arrivals at `at` on which the jump is taken, counted from 1.
    times [default]: Option<Vec<u32>> => Times(ROUTE), Default("[1]");
    /// Whether repeats are played again after the return (`con`) or once (`senza`).
    replica [default]: Option<RepeatReplica> => Default(RepeatReplica::Senza.as_str());
});
/// Where a jump goes: the start or end of the score, or a named target.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum JumpDestination {
    /// `"start"` or `"end"`.
    Boundary(ScoreBoundary),
    /// `{"target": ...}` naming a route target.
    Target(JumpTarget),
}
/// The start or the end of the score as a jump destination.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ScoreBoundary {
    /// `"start"`
    Start,
    /// `"end"`
    End,
}

impl Wire for JumpDestination {
    fn process(value: &mut Value, path: &Path, ctx: &mut Context<'_>) -> Result<()> {
        if value.is_string() {
            OneOf("start end", ROUTE)
                .apply(value, path, ctx)
                .map_err(|error| {
                    let written = crate::message::quote(value.as_str().unwrap_or_default());
                    error.with_advice(move |_, _| {
                        format!(" A jump to a target is written {{\"target\": {written}}}.")
                    })
                })?;
            Ok(())
        } else {
            JumpTarget::process(value, path, ctx)
        }
    }
}

record!(
    /// A target as the destination of a jump.
    JumpTarget, "$record" {
    /// The name of the target.
    target: String => Ref(target(&[Kind::Target], ROUTE));
});

/// A passage or set of heads a performer may leave out.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum Omission {
    /// A range of the score.
    Range(OmissionRange),
    /// Individual heads.
    Heads(OmissionHeads),
}
impl Wire for Omission {
    fn process(value: &mut Value, path: &Path, ctx: &mut Context<'_>) -> Result<()> {
        if value.get("heads").is_some() {
            OmissionHeads::process(value, path, ctx)
        } else if value.get("from").is_some() {
            OmissionRange::process(value, path, ctx)
        } else {
            Err(decode::invalid(
                &path.field("from"),
                "This omission does not say what may be left out. Write \"from\", \"to\" and \
                 \"voices\" for a passage, or \"heads\" for single notes.",
            ))
        }
    }
}
record!(
    /// A passage that may be left out.
    OmissionRange, "$record", Omission {
    id [default]: Option<String>;
    /// The global cut where the passage starts, such as `m5`.
    from: String => SPAN_P;
    /// The global cut where it ends, not included.
    to: String => SPAN_P;
    /// The text directions or position lines that tell the player about the choice.
    signs [default]: Option<Vec<String>> => RefList(SIGN), Distinct(INVALID_CHOICE), Empty;
    /// The ordinary voices whose notes may be left out.
    voices: Vec<String> => RefList(target(&[Kind::Voice], INVALID_CHOICE)), Count(1, usize::MAX, INVALID_CHOICE);
    times [default]: Option<Vec<u32>> => Times(INVALID_CHOICE), Derived(&[By::PassSetTimes]);
    of [default]: Option<[String; 2]> => Range(INVALID_CHOICE), Derived(&[By::PassSetOf]);
});
record!(
    /// Single notes that may be left out.
    OmissionHeads, "$record", Omission {
    id [default]: Option<String>;
    /// The heads that may be left out.
    heads: Vec<String> => RefList(target(&[Kind::Note], INVALID_CHOICE)), Count(1, usize::MAX, INVALID_CHOICE);
    /// The text directions or position lines that tell the player about the choice.
    signs [default]: Option<Vec<String>> => RefList(SIGN), Distinct(INVALID_CHOICE), Empty;
    times [default]: Option<Vec<u32>> => Times(INVALID_CHOICE), Derived(&[By::PassSetTimes]);
    of [default]: Option<[String; 2]> => Range(INVALID_CHOICE), Derived(&[By::PassSetOf]);
});

impl Slur {
    /// Constructs a record with its required fields and no optional choices.
    pub fn new(from: String, to: String) -> Self {
        Self { id: None, from, to }
    }
}

impl Arpeggio {
    /// Constructs a record with its required fields and no optional choices.
    pub fn new(bottom: String, top: String) -> Self {
        Self {
            id: None,
            bottom,
            top,
            direction: None,
        }
    }
}

impl OctaveLine {
    /// Constructs a record with its required fields and no optional choices.
    pub fn new(from: String, to: String, sign: String, staff: String) -> Self {
        Self {
            id: None,
            from,
            to,
            sign,
            staff,
            after_graces: None,
        }
    }
}
