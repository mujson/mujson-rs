use super::*;
use crate::codes::*;
use crate::names::{target, RecordKind as Kind};
use crate::scalar::{Auto, PitchKind, Rule::*, PART, STAFF, STAFF_SCOPE};
use crate::DerivationRule as By;

const CONTEXT: &str = INVALID_CONTEXT;
const TEXT: &str = INVALID_PRINTED_TEXT;
const MAX: usize = usize::MAX;
const CONTEXT_STAFF: crate::names::Target = target(&[Kind::Staff, Kind::OssiaStaff], CONTEXT);
const CONTEXT_LOCAL: crate::scalar::Rule = Local(CONTEXT);

record!(
    /// A MuJSON score file.
    Document, "Document" {
    /// The version of the format.
    format_version: u32;
    /// The rule set that gives the values the file does not write, such as `standard/1`.
    derivation_rules: String => Rules;
    /// Data for lookup, never printed.
    metadata [default]: Option<Metadata> => Empty;
    /// The texts printed on the page, such as the title and the composer.
    page_texts [default]: Option<Vec<PageText>> => Empty;
    /// The score itself.
    music: Music;
    /// Choices about how the score is drawn; they never change what sounds.
    appearance [default]: Option<Appearance> => Empty;
    /// The lyrics: under the name of each part, its lines.
    lyrics [default]: Option<NamedRows<Vec<LyricLine>>>;
});

record!(
    /// Data for lookup and for describing versions; nothing in it is printed.
    #[derive(Default)] Metadata, "Metadata" {
    /// Remarks of the source or the author.
    remarks [default]: Option<String> => Metadata, Default("");
    /// The title of the work.
    title [default]: Option<String> => Metadata, Default("");
    /// The number of the work.
    work_number [default]: Option<String> => Metadata;
    /// The opus number.
    opus [default]: Option<String> => Metadata;
    /// The title of the movement.
    movement_title [default]: Option<String> => Metadata;
    /// The number of the movement.
    movement_number [default]: Option<String> => Metadata;
    /// The provenance that the source states about itself.
    source [default]: Option<String> => Metadata;
    /// The creators, such as the composer.
    creators [default]: Option<Vec<Creator>> => Empty;
    /// The statements of rights.
    rights [default]: Option<Vec<Rights>> => Empty;
});
record!(
    /// A creator of the work.
    Creator, "$record" {
    /// The role of the creator, such as `composer`.
    role [default]: Option<String> => Metadata;
    /// The name of the creator.
    text: String => Metadata;
});
record!(
    /// A statement of rights.
    Rights, "$record" {
    /// The kind of right.
    kind [default]: Option<String> => Metadata;
    /// The statement.
    text: String => Metadata;
});
record!(
    /// A text printed on the page, independent of `metadata`.
    PageText, "$record", PageText {
    id [default]: Option<String>;
    /// What the text is.
    role: PageRole;
    /// The printed text.
    text: String => Print(false, Auto::Forbid, TEXT);
});
record!(
    /// The content of the score.
    Music, "Music" {
    /// The parts, in score order.
    parts: Vec<Part>;
    /// The measures, in written order; the first one writes `time`.
    measures: Vec<Measure>;
    /// Ties, slurs, hairpins, pedals and other records with two ends.
    spans [default]: Option<Spans> => Empty;
    /// Repeats, endings and jumps, which give the order of play.
    routes [default]: Option<Routes> => Empty;
    /// Passages and notes that may be left out.
    omissions [default]: Option<Vec<Omission>> => Empty;
});
record!(
    /// One instrument or singer, with its staves and voices.
    Part, "Part", Part {
    /// The name of the part; a part with lyrics needs one.
    id [default]: Option<String>;
    /// How the part is called.
    name [default]: Option<PartName>;
    /// The staves, from top to bottom.
    staves: Vec<Staff> => Count(1, MAX, INVALID_SCORE);
    /// Passages printed on staves of their own beside the main ones.
    ossia [default]: Option<Vec<Ossia>> => Empty;
    /// The voices, in the order that ranks them.
    voices: Vec<Voice>;
});
record!(
    /// The name of a part.
    PartName, "PartName" {
    /// The name that identifies the part.
    value: String => Plain(false, TEXT);
    /// The full name printed on the first system; omitted, `value`.
    text [default]: Option<String> => Print(true, Auto::Omit, TEXT), Stated;
    /// The name printed on later systems; omitted, none.
    abbreviation [default]: Option<String> => Print(true, Auto::Forbid, TEXT), Default("");
});
record!(
    /// A staff of a part.
    Staff, "Staff", Staff {
    id [default]: Option<String>;
});
record!(
    /// A passage printed on its own staves beside the main ones.
    Ossia, "$record", Ossia {
    /// The name of the ossia; of a `choice`, also the name of the choice point.
    id [default]: Option<String>;
    /// `merge` is always played, `choice` is an alternative to the main notes, `decoration` is
    /// printed only.
    kind: OssiaKind;
    /// The text printed once at the start of the ossia; omitted, none.
    text [default]: Option<String> => Print(false, Auto::Forbid, TEXT);
    /// The voices that a `choice` replaces; omitted, all ordinary voices of its hosts (rule
    /// `ossia_main_voices`).
    main_voices [default]: Option<Vec<String>> => Count(1, MAX, INVALID_OSSIA_TARGET), RefList(target(&[Kind::Voice], INVALID_OSSIA_TARGET)), Derived(&[By::OssiaMainVoices]);
    /// The member staves.
    staves: Vec<OssiaStaff> => Count(1, MAX, INVALID_OSSIA_TARGET);
});
record!(
    /// A member staff of an ossia.
    OssiaStaff, "$record", OssiaStaff {
    id [default]: Option<String>;
    /// The ordinary staff of the same part beside which it is printed.
    host: String => SamePart(target(&[Kind::Staff], INVALID_OSSIA_TARGET));
});
record!(
    /// A voice of a part.
    Voice, "$record", Voice {
    /// The name of the voice, under which its items stand in each measure.
    id [default]: Option<String>;
    /// The home staff of the voice.
    staff: String => SamePart(STAFF);
});
record!(
    /// A measure: what all voices do in it.
    #[derive(Default)] Measure, "Measure", Measure {
    id [default]: Option<String>;
    /// The printed time signature, such as `6/8`; omitted, the one in force continues (rule
    /// `meter_in_force`).
    time [default]: Option<String> => Meter;
    /// The length in quarter notes; omitted, that of the time signature in force (rule
    /// `measure_duration`).
    length [default]: Option<String> => Ratio(true, INVALID_DURATION), Derived(&[By::MeasureDuration]);
    /// The number of this measure, from which numbering continues.
    number_from [default]: Option<i32>;
    /// The printed measure label; omitted, the measure number (rule `measure_number`).
    text [default]: Option<String> => Print(true, Auto::Omit, TEXT), Derived(&[By::MeasureNumber]);
    /// The beat groups, in units of the finest denominator; omitted, those of the time signature
    /// (rule `beat_grouping`).
    grouping [default]: Option<Vec<u16>> => Count(1, 16, INVALID_METER_GROUPING), Derived(&[By::BeatGrouping]);
    /// The end of the full measure at which a short measure lies.
    align [default]: Option<MeasureAlignment> => Default(MeasureAlignment::Left.as_str());
    /// Whether the measure is counted; omitted, unless it is aligned `right` (rule
    /// `measure_count`).
    numbered [default]: Option<bool> => Derived(&[By::MeasureCount]);
    /// Clefs, key signatures, transpositions and part labels.
    context [default]: Option<MeasureContext> => Empty;
    /// Under the name of each voice, its items in order.
    voices [default]: Option<NamedRows<Vec<Item>>>;
    /// Dynamics, tempo marks, words, chord symbols, figured bass and rehearsal marks.
    directions [default]: Option<Directions> => Empty;
    /// Barlines with a style, a fermata or a name; an ordinary one at the end is not written.
    barlines [default]: Option<Vec<Barline>> => Empty;
});
record!(
    /// The signs that stay in force until the next one of their kind.
    #[derive(Default)] MeasureContext, "MeasureContext" {
    /// The clefs.
    clef [default]: Option<Vec<Clef>> => Empty;
    /// The key signatures.
    key [default]: Option<Vec<Key>> => Empty;
    /// The transpositions.
    transpose [default]: Option<Vec<Transpose>> => Empty;
    /// The changes of printed part names.
    label [default]: Option<Vec<Label>> => Empty;
});
record!(
    /// A clef.
    Clef, "$record" {
    /// The clef.
    name: ClefKind;
    /// The cut inside the measure, `0` for after the barline; omitted, at the barline.
    at [default]: Option<String> => CONTEXT_LOCAL;
    /// The staff of the clef.
    staff: String => Ref(CONTEXT_STAFF);
    after_graces [default]: Option<bool> => Default("false");
    /// The octaves by which the octave mark of the clef displaces the reading, positive upward.
    octave [default]: Option<i8> => Int(-2, 2, CONTEXT), Default("0");
});
record!(
    /// A key signature.
    Key, "$record" {
    /// The cut inside the measure; omitted, at the barline.
    at [default]: Option<String> => CONTEXT_LOCAL;
    /// The part or staff concerned; omitted, the whole score.
    scope [default]: Option<String> => Ref(STAFF_SCOPE);
    /// The accidentals in printed order, as concert pitch classes such as `F#`; empty for none.
    key: Vec<String> => Key;
});
record!(
    /// A transposition of a part.
    Transpose, "$record" {
    /// The cut inside the measure; omitted, at the barline.
    at [default]: Option<String> => CONTEXT_LOCAL;
    /// The part that transposes.
    part: String => Ref(PART);
    /// The interval from written to concert pitch, such as `-M2` for a B flat clarinet.
    transpose: String => Transpose;
    /// Whether the part is written with the key signature that follows, or with none.
    key_signature [default]: Option<KeySignaturePolicy> => Default(KeySignaturePolicy::Derived.as_str());
});
record!(
    /// A change of the printed name of a part.
    Label, "$record" {
    /// The cut inside the measure; omitted, at the barline.
    at [default]: Option<String> => CONTEXT_LOCAL;
    /// The part whose name changes.
    part: String => Ref(PART);
    /// The full name printed from here on; `${auto}` inserts the name of the part.
    name: String => Print(true, Auto::Allow, TEXT);
    /// The name printed on later systems from here on; omitted, none.
    abbreviation [default]: Option<String> => Print(true, Auto::Forbid, TEXT), Default("");
});
record!(
    /// A barline with a style, a fermata or a name.
    Barline, "$record", Barline {
    id [default]: Option<String>;
    /// The cut of the barline: `end`, `0` for the left barline, or a cut inside the measure.
    at [default]: Option<String> => Local(INVALID_BARLINE), Default("end");
    /// The part or staff concerned; omitted, the whole score.
    scope [default]: Option<String> => Ref(STAFF_SCOPE);
    /// The fermata on the barline.
    marks [default]: Option<Vec<Mark>> => Empty;
    /// How the barline is drawn.
    style [default]: Option<BarlineKind> => Default(BarlineKind::Regular.as_str());
});

record!(
    /// A verse.
    LyricLine, "LyricLine" {
    /// The language of the line, a BCP 47 tag; lines in one language form a group.
    language [default]: Option<String> => Language(INVALID_LYRIC_LANGUAGE);
    /// The passes on which the line is sung; omitted, the lines of a group take turns (rule
    /// `lyric_round`).
    times [default]: Option<Vec<u32>> => Times(INVALID_LYRIC_TIMES);
    /// The first and last measure of the repeat whose passes `times` counts; omitted, the innermost
    /// one (rule `lyric_round`).
    of [default]: Option<[String; 2]> => Range(INVALID_LYRIC_TIMES);
    /// The words, each a list of syllables.
    words: Vec<LyricWord> => Count(1, MAX, INVALID_LYRIC_LINE);
});
impl Document {
    /// Every lyric line with its part and its index there.
    pub(crate) fn lyric_records(&self) -> impl Iterator<Item = (&str, usize, &LyricLine)> {
        self.lyrics
            .iter()
            .flat_map(|table| &table.0)
            .flat_map(|(part, list)| {
                let lines = list.iter().enumerate();
                lines.map(move |(i, row)| (part.as_str(), i, row))
            })
    }
}

impl LyricLine {
    pub(crate) fn syllables(&self) -> impl Iterator<Item = (usize, usize, &Syllable)> {
        self.words
            .iter()
            .enumerate()
            .flat_map(|(i, word)| word.0.iter().enumerate().map(move |(j, row)| (i, j, row)))
    }
}

record!(
    /// A syllable on one note.
    Syllable, "$record" {
    /// The note of the syllable; for a chord, its representative head.
    note_id: String => SamePart(target(&[Kind::Note], INVALID_LYRIC_TARGET));
    /// Whether an extender line is printed after the syllable.
    extender [default]: Option<bool> => Default("false");
    /// The printed syllable.
    text: String => crate::scalar::Rule::Syllable(TEXT);
});

pub(super) const POSITION_PITCH: crate::scalar::Rule = Pitch(PitchKind::Natural);

/// One lyric word: one or more syllables.
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(transparent)]
pub struct LyricWord(
    /// The syllables, at least one.
    pub Vec<Syllable>,
);

impl Serialize for LyricWord {
    fn serialize<S: serde::Serializer>(
        &self,
        serializer: S,
    ) -> std::result::Result<S::Ok, S::Error> {
        serializer.serialize_newtype_struct("$record", &self.0)
    }
}

impl Wire for LyricWord {
    fn compact_len(&self) -> usize {
        self.0.compact_len()
    }

    fn process(value: &mut Value, path: &Path, ctx: &mut Context<'_>) -> Result<()> {
        Vec::<Syllable>::process(value, path, ctx)?;
        Count(1, MAX, INVALID_LYRIC_WORD).apply(value, path, ctx)?;
        Ok(())
    }
}

#[derive(Clone, Copy, Eq, PartialEq)]
pub(crate) enum ContextKind {
    Clef,
    Key,
    Transpose,
    Label,
}

impl ContextKind {
    pub(crate) fn table(self) -> &'static str {
        match self {
            Self::Clef => "clef",
            Self::Key => "key",
            Self::Transpose => "transpose",
            Self::Label => "label",
        }
    }
}
