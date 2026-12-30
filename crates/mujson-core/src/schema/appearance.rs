use super::content::STAFF_POSITIONS;
use super::*;
use crate::codes::*;
use crate::{
    names::{target, RecordKind as Kind, Target},
    scalar::{Auto, Rule::*, MEASURE, NOTE, STAFF, STAFF_SCOPE, TIME_SCOPE},
    DerivationRule as By,
};

const BAD: &str = INVALID_APPEARANCE_PROPERTIES;
const REF: &str = INVALID_APPEARANCE_REFERENCE;
const ALIGN: &str = "left center right";
const BRACKETS: &str = "round square";
const ENCLOSURES: &str = "rectangle square oval circle bracket inverted_bracket triangle diamond pentagon hexagon heptagon octagon nonagon decagon none";
const HEADS: Target = target(&[Kind::Note, Kind::GraceNote], REF);
const EVENTS: Target = target(&[Kind::Note, Kind::GraceNote, Kind::Rest], REF);
const DIRS: Target = target(
    &[
        Kind::Rehearsal,
        Kind::Harmony,
        Kind::FiguredBass,
        Kind::Dynamic,
        Kind::Text,
        Kind::Tempo,
    ],
    REF,
);
const SPANS: Target = target(
    &[
        Kind::Span,
        Kind::Hairpin,
        Kind::Line,
        Kind::OctaveLine,
        Kind::Pedal,
    ],
    REF,
);
const DISPLAY: Target = target(
    &[
        Kind::Rehearsal,
        Kind::Dynamic,
        Kind::Tempo,
        Kind::Target,
        Kind::Jump,
        Kind::Span,
        Kind::Hairpin,
        Kind::Line,
        Kind::Pedal,
    ],
    REF,
);

record!(
    /// The font of a text; a field left out is inherited, and is at last normal, normal and medium.
    Font, "Font" {
    /// The style of the font.
    style [default]: Option<String> => OneOf("normal italic", BAD), Stated;
    /// The weight of the font.
    weight [default]: Option<String> => OneOf("normal bold", BAD), Stated;
    /// The size of the font.
    size [default]: Option<String> => OneOf("xx_small x_small small medium large x_large xx_large", BAD), Stated;
});

record!(
    /// The stem of a note or chord on one staff.
    StemStyle, "$record" {
    /// The note or rest concerned; for a chord, the head that carries the stem on its staff.
    of: String => Ref(EVENTS);
    /// The direction of the stem; omitted, by rule `stem_direction`.
    direction [default]: Option<StemDirection> => Derived(&[By::StemDirection]);
    color [default]: Option<String> => Color, Stated;
    size [default]: Option<NotationSize> => Stated;
});

record!(
    /// One stem shared by two items of different voices.
    SharedStemStyle, "$record" {
    /// The two notes or chords, each by its representative head.
    items: [String; 2] => RefList(NOTE);
    /// The direction of the stem; omitted, by rule `shared_stem.direction`.
    direction [default]: Option<StemDirection> => OneOf("up down", BAD), Derived(&[By::SharedStemDirection]);
    color [default]: Option<String> => Color, Stated;
    size [default]: Option<NotationSize> => Stated;
});

record!(
    /// A group of staves across parts.
    PartGroup, "$record" {
    /// The adjacent parts of the group, in written order.
    parts: Vec<String> => Count(2, usize::MAX, INVALID_PART_GROUP), RefList(target(&[Kind::Part], INVALID_PART_GROUP));
    /// The symbol before the staves.
    symbol: String => OneOf("bracket brace square", BAD);
    /// Whether the barlines run through all staves of the group.
    join_barlines [default]: Option<bool> => Default("false");
});

record!(
    /// The beam between an item and the one before.
    BeamStyle, "$record" {
    /// The note or rest concerned; for a chord, the head that carries the stem on its staff.
    of: String => Ref(EVENTS);
    /// The number of beam levels that join the item to the one before, 0 for none; omitted, by rule
    /// `beam_grouping`.
    depth [default]: Option<u32> => Int(0, 8, BAD), Derived(&[By::BeamGrouping]);
    color [default]: Option<String> => Color, Stated;
    size [default]: Option<NotationSize> => Stated;
});

record!(
    /// A partial beam.
    HookStyle, "$record" {
    /// The note or rest concerned; for a chord, the head that carries the stem on its staff.
    of: String => Ref(EVENTS);
    /// The beam level of the partial beam.
    level: u32 => Int(2, 8, BAD);
    /// The side of the stem on which it lies; omitted, by rule `beam_hooks`.
    side [default]: Option<HookSide> => Derived(&[By::BeamHooks]);
    color [default]: Option<String> => Color, Stated;
    size [default]: Option<NotationSize> => Stated;
});

record!(
    /// The accidental of a head.
    AccidentalStyle, "$record" {
    /// The pitched head.
    of: String => Ref(NOTE);
    /// Whether a courtesy accidental is printed.
    courtesy [default]: Option<bool> => Default("false");
    bracketed [default]: Option<String> => OneOf(BRACKETS, BAD);
    /// Whether the accidental is printed before or above the head.
    position [default]: Option<String> => OneOf("before above", BAD), Default("before");
    with_natural [default]: Option<bool> => Default("false");
    smufl [default]: Option<String> => Stated;
    color [default]: Option<String> => Color, Stated;
    size [default]: Option<NotationSize> => Stated;
});

record!(
    /// A printed notehead.
    NoteheadStyle, "$record" {
    /// The head.
    of: String => Ref(HEADS);
    smufl [default]: Option<String> => Stated;
    /// The shape of the notehead; omitted, by rule `notehead_shape`.
    shape [default]: Option<NoteheadShape> => Derived(&[By::NoteheadShape]);
    /// Whether the head is filled; omitted, by rule `notehead_filled`.
    filled [default]: Option<bool> => Derived(&[By::NoteheadFilled]);
    bracketed [default]: Option<String> => OneOf(BRACKETS, BAD);
    color [default]: Option<String> => Color, Stated;
    size [default]: Option<NotationSize> => Stated;
});

record!(
    /// The staff position of a rest or an unpitched head.
    PositionStyle, "$record" {
    /// The rest or unpitched head.
    of: String => Ref(EVENTS);
    /// Steps from the lowest line of the staff, which is 0; without a row, by rule
    /// `unpitched_staff_position` or left to layout.
    position: i8 => Int(STAFF_POSITIONS.0, STAFF_POSITIONS.1, BAD), Derived(&[By::UnpitchedStaffPosition]);
});

record!(
    /// A printed rest.
    RestStyle, "$record" {
    /// The rest.
    of: String => Ref(target(&[Kind::Rest], REF));
    bracketed [default]: Option<String> => OneOf(BRACKETS, BAD);
    color [default]: Option<String> => Color, Stated;
    size [default]: Option<NotationSize> => Stated;
});

record!(
    /// The augmentation dots of a head or rest.
    DotStyle, "$record" {
    /// The head or rest.
    of: String => Ref(EVENTS);
    /// The space for the dots of this head; omitted, by rule `dot_placement`.
    placement [default]: Option<Placement> => Derived(&[By::DotPlacement]);
    color [default]: Option<String> => Color, Stated;
    size [default]: Option<NotationSize> => Stated;
});

record!(
    /// The colour and size of a whole note or rest.
    EventStyle, "$record" {
    /// The note or rest.
    of: String => Ref(EVENTS);
    color [default]: Option<String> => Color;
    size [default]: Option<NotationSize> => Stated;
});

record!(
    /// The number and bracket of a tuplet.
    TupletStyle, "$record" {
    /// The first note of the tuplet; for a chord, its representative head.
    of: String => Ref(EVENTS);
    /// The level of the tuplet, counted from the outside in.
    depth: u32 => Int(1, 4, BAD);
    enclosure [default]: Option<String> => OneOf(ENCLOSURES, BAD), Default("none");
    /// Whether the first number of the ratio or the whole ratio is printed.
    number [default]: Option<String> => OneOf("actual ratio", BAD), Default("actual");
    /// The text printed in place of the number; `${auto}` inserts the number; empty, none.
    text [default]: Option<String> => Print(true, Auto::Allow, BAD), Stated;
    /// Whether the bracket is printed; omitted, by rule `tuplet_bracket`.
    print_bracket [default]: Option<bool> => Derived(&[By::TupletBracket]);
    /// The shape of the bracket; omitted, by rule `tuplet_bracket_shape`.
    bracket_shape [default]: Option<BracketShape> => Derived(&[By::TupletBracketShape]);
    /// The side of the tuplet number and bracket; omitted, by rule `tuplet_placement`.
    placement [default]: Option<Placement> => Derived(&[By::TupletPlacement]);
    color [default]: Option<String> => Color;
    size [default]: Option<NotationSize>;
    font [default]: Option<Font> => Empty;
});

record!(
    /// The printed text of a direction.
    #[derive(Default)] DirectionStyle, "$record" {
    /// The direction.
    of: String => Ref(DIRS);
    order [default]: Option<u32> => Int(1, i64::from(u32::MAX), BAD);
    alignment [default]: Option<String> => OneOf(ALIGN, BAD), Stated;
    bracketed [default]: Option<String> => OneOf(BRACKETS, BAD);
    enclosure [default]: Option<String> => OneOf(ENCLOSURES, BAD), Default("none");
    language [default]: Option<String> => Language(BAD);
    /// The side of the staff; omitted, by rule `direction_placement`.
    placement [default]: Option<Placement> => Derived(&[By::DirectionPlacement]);
    color [default]: Option<String> => Color;
    size [default]: Option<NotationSize>;
    font [default]: Option<Font> => Empty;
});

record!(
    /// The staff on which a direction, route sign or span is printed.
    DisplayStaff, "$record" {
    /// The dynamic, tempo, rehearsal mark, target, jump, hairpin, position line or pedal.
    of: String => Ref(DISPLAY);
    /// The staff; without a row, by rule `direction_display_staff`.
    staff: String => Ref(target(&[Kind::Staff, Kind::OssiaStaff], INVALID_DISPLAY_STAFF)), Derived(&[By::DirectionDisplayStaff]);
});

pub(crate) const FERMATA_PLACEMENT_POSITION: usize = 3;

record!(
    /// A printed mark.
    MarkStyle, "$mark_style" {
    /// The head, rest or barline with the mark; for a chord, its representative head.
    of: String => Ref(target(&[Kind::Note, Kind::GraceNote, Kind::Rest, Kind::Barline], REF));
    /// The kind of the mark.
    mark: MarkKind;
    order [default]: Option<u32> => Int(1, i64::from(u32::MAX), BAD);
    bracketed [default]: Option<String> => OneOf(BRACKETS, BAD);
    smufl [default]: Option<String> => Stated;
    with_natural [default]: Option<bool> => Default("false");
    /// The side of the mark; omitted, `above` for a fermata, for others by rule `mark_placement`.
    placement [default]: Option<Placement> => Derived(&[By::MarkPlacement, By::TiePlacement]);
    color [default]: Option<String> => Color;
    size [default]: Option<NotationSize>;
});

record!(
    /// A printed text of an `other_articulation`.
    #[derive(Default)] OtherArticulationStyle, "$record" {
    /// The head with the mark; for a chord, its representative head.
    of: String => Ref(EVENTS);
    /// The number of the text in the mark, counted from 1.
    entry: u32 => Int(1, i64::from(u32::MAX), BAD);
    order [default]: Option<u32> => Int(1, i64::from(u32::MAX), BAD);
    bracketed [default]: Option<String> => OneOf(BRACKETS, BAD);
    enclosure [default]: Option<String> => OneOf(ENCLOSURES, BAD), Default("none");
    /// The side of the text; omitted, by rule `mark_placement`.
    placement [default]: Option<Placement> => Derived(&[By::MarkPlacement]);
    color [default]: Option<String> => Color;
    size [default]: Option<NotationSize>;
    font [default]: Option<Font> => Empty;
});

record!(
    /// A printed fingering.
    FingeringStyle, "$record" {
    /// The head with the fingering.
    of: String => Ref(NOTE);
    /// The number of the entry in the fingering, counted from 1.
    entry: u32 => Int(1, i64::from(u32::MAX), BAD);
    bracketed [default]: Option<String> => OneOf(BRACKETS, BAD);
    enclosure [default]: Option<String> => OneOf(ENCLOSURES, BAD), Default("none");
    /// The side of the fingering.
    placement [default]: Option<Placement> => Default(Placement::Above.as_str());
    color [default]: Option<String> => Color;
    size [default]: Option<NotationSize>;
    font [default]: Option<Font> => Empty;
});

record!(
    /// A string number, printed in a circle.
    StringStyle, "$record" {
    /// The head with the `string`.
    of: String => Ref(NOTE);
    /// Whether the number is printed; omitted, by rule `string_print`.
    print [default]: Option<bool> => Derived(&[By::StringPrint]);
    bracketed [default]: Option<String> => OneOf(BRACKETS, BAD);
    enclosure [default]: Option<String> => OneOf(ENCLOSURES, BAD), Default("none");
    /// The side of the number.
    placement [default]: Option<Placement> => Default(Placement::Above.as_str());
    color [default]: Option<String> => Color;
    size [default]: Option<NotationSize>;
    font [default]: Option<Font> => Empty;
});

record!(
    /// The accidental printed with an ornament.
    OrnamentAccidentalStyle, "$record" {
    /// The head with the ornament.
    of: String => Ref(NOTE);
    /// The kind of the ornament.
    mark: MarkKind;
    /// Whether the accidental is that of the upper or the lower auxiliary note.
    auxiliary: AuxiliarySide;
    bracketed [default]: Option<String> => OneOf(BRACKETS, BAD);
    smufl [default]: Option<String> => Stated;
    /// The side of the accidental; omitted, that of its ornament.
    placement [default]: Option<Placement> => Derived(&[By::MarkPlacement]);
    color [default]: Option<String> => Color;
    size [default]: Option<NotationSize>;
});

record!(
    /// A printed syllable.
    #[derive(Default)] LyricStyle, "$record" {
    /// The head with the syllable.
    of: String => Ref(NOTE);
    /// The number of the line in the lyrics of the part, counted from 1.
    line: u32 => Int(1, i64::from(u32::MAX), BAD);
    bracketed [default]: Option<String> => OneOf(BRACKETS, BAD);
    enclosure [default]: Option<String> => OneOf(ENCLOSURES, BAD), Default("none");
    alignment [default]: Option<String> => OneOf(ALIGN, BAD), Stated;
    /// The side of the staff.
    placement [default]: Option<Placement> => Default(Placement::Below.as_str());
    color [default]: Option<String> => Color;
    size [default]: Option<NotationSize>;
    font [default]: Option<Font> => Empty;
});

record!(
    /// The printed label of a measure.
    MeasureStyle, "$record" {
    /// The measure.
    of: String => Ref(MEASURE);
    /// The label, empty for none; `${auto}` inserts the measure number. Omitted, the number of a
    /// counted measure (rule `measure_label`).
    text [default]: Option<String> => Print(true, Auto::Allow, INVALID_PRINTED_TEXT), Derived(&[By::MeasureLabel]);
    enclosure [default]: Option<String> => OneOf(ENCLOSURES, BAD), Default("none");
    color [default]: Option<String> => Color;
    size [default]: Option<NotationSize>;
    font [default]: Option<Font> => Empty;
});

record!(
    /// A printed time signature and its beat groups.
    TimeFormStyle, "$record" {
    /// The measure that writes the time signature.
    of: String => Ref(MEASURE);
    /// The part or staff concerned; omitted, the whole score. The row is about the time signature
    /// that the measure writes for this scope or the next wider one.
    scope [default]: Option<String> => Ref(TIME_SCOPE);
    /// The form of the time signature; omitted, `fraction`, or `none` in free time (rule
    /// `time_form`).
    form [default]: Option<TimeForm> => Derived(&[By::TimeForm]);
    /// The beat groups under the time signature, such as `3+3+2/8`; omitted, those that follow
    /// from its terms (rule `beat_grouping`).
    grouping [default]: Option<String> => BeatGroups, Derived(&[By::BeatGrouping]);
    alignment [default]: Option<String> => OneOf(ALIGN, BAD), Stated;
    language [default]: Option<String> => Language(BAD), Stated;
    color [default]: Option<String> => Color, Stated;
    size [default]: Option<NotationSize> => Stated;
    font [default]: Option<Font> => Empty;
});

record!(
    /// A printed clef.
    ClefStyle, "$record" {
    /// The cut of the clef: `m1` for the opening clef, `m1@0` for the clef after the barline, or a
    /// cut inside the measure.
    of: String => Position(true, REF);
    /// The staff of the clef.
    staff: String => Ref(STAFF);
    smufl [default]: Option<String> => Stated;
    color [default]: Option<String> => Color;
    size [default]: Option<NotationSize>;
});

record!(
    /// A printed key signature.
    KeyStyle, "$record" {
    /// The cut of the key signature, such as `m1`.
    of: String => Position(false, REF);
    /// The part or staff of the key signature; omitted, the whole score.
    scope [default]: Option<String> => Ref(STAFF_SCOPE);
    color [default]: Option<String> => Color;
    size [default]: Option<NotationSize>;
});

record!(
    /// A printed barline.
    BarlineStyle, "$record" {
    /// The barline.
    of: String => Ref(target(&[Kind::Barline], REF));
    color [default]: Option<String> => Color;
    size [default]: Option<NotationSize>;
});

record!(
    /// The printed line and text of a span.
    SpanStyle, "$record" {
    /// The span.
    of: String => Ref(SPANS);
    /// The label of an octave line, hammer-on or pull-off, empty for none; omitted, the octave
    /// sign, `H` or `P`.
    text [default]: Option<String> => Print(true, Auto::Allow, INVALID_PRINTED_TEXT), Stated;
    /// The pieces of the text of a position line, spread evenly along the line.
    spread [default]: Option<Vec<String>> => Count(2, usize::MAX, BAD);
    enclosure [default]: Option<String> => OneOf(ENCLOSURES, BAD), Default("none");
    language [default]: Option<String> => Language(BAD);
    /// Whether an arpeggio is drawn as one stroke across staves; omitted, by rule
    /// `arpeggio_unbroken`.
    unbroken [default]: Option<bool> => Derived(&[By::ArpeggioUnbroken]);
    /// The side of the span; omitted, by rule `slur_placement` for arcs, by rule
    /// `octave_line_placement` for octave lines, for others by rule `direction_placement`.
    placement [default]: Option<Placement> => Derived(&[By::SlurPlacement, By::OctaveLinePlacement, By::DirectionPlacement]);
    color [default]: Option<String> => Color;
    size [default]: Option<NotationSize>;
    font [default]: Option<Font> => Empty;
    line_type [default]: Option<LineType> => Stated;
    dash_length [default]: Option<String> => Ratio(false, BAD);
    space_length [default]: Option<String> => Ratio(false, BAD);
    segments [default]: Option<Vec<Segment>> => Empty;
});

record!(
    /// The printed signs of a pedal.
    PedalAppearance, "$record" {
    /// The pedal.
    of: String => Ref(target(&[Kind::Pedal], REF));
    enclosure [default]: Option<String> => OneOf(ENCLOSURES, BAD), Default("none");
    /// The side of the staff.
    placement [default]: Option<Placement> => Default(Placement::Below.as_str());
    /// How the pedal is printed; omitted, by rule `pedal_style`.
    style [default]: Option<PedalStyle> => Derived(&[By::PedalStyle]);
    /// Whether the release is printed; omitted, by rule `pedal_print_release`.
    print_release [default]: Option<bool> => Derived(&[By::PedalPrintRelease]);
    color [default]: Option<String> => Color;
    size [default]: Option<NotationSize>;
    font [default]: Option<Font> => Empty;
});

record!(
    /// One end of a position line or pedal.
    SpanEndStyle, "$record" {
    /// The position line or pedal.
    of: String => Ref(SPANS);
    /// The end concerned.
    end: SpanEndpoint;
    color [default]: Option<String> => Color;
    size [default]: Option<NotationSize>;
    /// The hook or arrow at this end of a position line.
    line_end [default]: Option<LineEnd> => Default(LineEnd::None.as_str());
});

record!(
    /// The printed arc of a tie.
    TieStyle, "$record" {
    /// The first head of the tie.
    of: String => Ref(NOTE);
    /// The second head of the tie.
    to: String => Ref(NOTE);
    /// The side of the arc; omitted, by rule `tie_placement`.
    placement [default]: Option<Placement> => Derived(&[By::TiePlacement]);
    /// Whether the start of the arc is printed; omitted, by rule `tie_start_visible`.
    print_start [default]: Option<bool> => Derived(&[By::TieStartVisible]);
    color [default]: Option<String> => Color;
    size [default]: Option<NotationSize>;
    line_type [default]: Option<LineType>;
    dash_length [default]: Option<String> => Ratio(false, BAD);
    space_length [default]: Option<String> => Ratio(false, BAD);
    segments [default]: Option<Vec<Segment>> => Empty;
});

record!(
    /// The beam of a group across two staves.
    CrossStaffBeamStyle, "$record" {
    /// The first head of the group; for a chord, its representative head.
    of: String => Ref(EVENTS);
    /// The side of the beam.
    placement [default]: Option<Placement> => Default(Placement::Above.as_str());
    color [default]: Option<String> => Color;
    size [default]: Option<NotationSize>;
});

record!(
    /// The choices for one part; a field left out has the value of `global`.
    PartStyle, "$record" {
    /// The part.
    of: String => Ref(target(&[Kind::Part], REF));
    stem_policy [default]: Option<StemPolicy> => Derived(&[By::PartNotationPolicy]);
    beam_policy [default]: Option<BeamPolicy> => Derived(&[By::PartNotationPolicy]);
    harmony_style [default]: Option<HarmonyPolicy> => Empty;
    tuplet_bracket_shape [default]: Option<BracketShape> => Derived(&[By::TupletBracketShape]);
    pedal_style [default]: Option<PedalStyle> => Derived(&[By::PedalStyle]);
    pedal_print_release [default]: Option<bool> => Derived(&[By::PedalPrintRelease]);
    multi_rest [default]: Option<MultiRestPolicy> => Derived(&[By::MultiRest]);
});

record!(
    /// The style of the chord symbols of a part; a field left out is inherited by rule
    /// `harmony_style`.
    HarmonyPolicy, "HarmonyPolicy" {
    major_seventh [default]: Option<String> => OneOf("maj7 triangle", BAD), Derived(&[By::HarmonyStyle]);
    minor [default]: Option<String> => OneOf("m minus", BAD), Derived(&[By::HarmonyStyle]);
    diminished [default]: Option<String> => OneOf("dim circle", BAD), Derived(&[By::HarmonyStyle]);
    half_diminished [default]: Option<String> => OneOf("m7b5 slashed_circle", BAD), Derived(&[By::HarmonyStyle]);
    augmented [default]: Option<String> => OneOf("aug plus", BAD), Derived(&[By::HarmonyStyle]);
    note_names [default]: Option<String> => OneOf("letters solfege", BAD), Derived(&[By::HarmonyStyle]);
});

record!(
    /// The choices for the whole score.
    GlobalStyle, "GlobalStyle" {
    stem_policy [default]: Option<StemPolicy> => Default(StemPolicy::DEFAULT.as_str());
    beam_policy [default]: Option<BeamPolicy> => Default(BeamPolicy::DEFAULT.as_str());
    harmony_style [default]: Option<GlobalHarmonyStyle> => Empty;
    tuplet_bracket_shape [default]: Option<BracketShape> => Default(BracketShape::DEFAULT.as_str());
    pedal_style [default]: Option<PedalStyle> => Default(PedalStyle::DEFAULT.as_str());
    pedal_print_release [default]: Option<bool> => Default("true");
    multi_rest [default]: Option<MultiRestPolicy> => Default(MultiRestPolicy::DEFAULT.as_str());
});

record!(
    /// The style of the chord symbols of the score.
    GlobalHarmonyStyle, "HarmonyPolicy" {
    major_seventh [default]: Option<String> => OneOf("maj7 triangle", BAD), Default("maj7");
    minor [default]: Option<String> => OneOf("m minus", BAD), Default("m");
    diminished [default]: Option<String> => OneOf("dim circle", BAD), Default("dim");
    half_diminished [default]: Option<String> => OneOf("m7b5 slashed_circle", BAD), Default("m7b5");
    augmented [default]: Option<String> => OneOf("aug plus", BAD), Default("aug");
    note_names [default]: Option<String> => OneOf("letters solfege", BAD), Default("letters");
});

record!(
    /// A printed staff.
    StaffStyle, "$record" {
    /// The staff.
    of: String => Ref(target(&[Kind::Staff, Kind::OssiaStaff], REF));
    color [default]: Option<String> => Color;
    size [default]: Option<NotationSize>;
});

record!(
    /// A printed part name.
    PartLabelStyle, "$record" {
    /// The part.
    of: String => Ref(target(&[Kind::Part], REF));
    /// Whether the name or its abbreviation is concerned.
    label: PartLabelKind;
    enclosure [default]: Option<String> => OneOf(ENCLOSURES, BAD), Default("none");
    alignment [default]: Option<String> => OneOf(ALIGN, BAD), Stated;
    language [default]: Option<String> => Language(BAD);
    color [default]: Option<String> => Color;
    size [default]: Option<NotationSize>;
    font [default]: Option<Font> => Empty;
});

record!(
    /// A printed page text.
    PageTextStyle, "$record" {
    /// The page text.
    of: String => Ref(target(&[Kind::PageText], REF));
    /// The page, counted from 1.
    page [default]: Option<u32> => Int(1, i64::from(u32::MAX), BAD), Default("1");
    /// The area of the page; omitted, by rule `page_text_area`.
    area [default]: Option<String> => OneOf("head foot", BAD), Derived(&[By::PageTextArea]);
    /// The vertical alignment in the area.
    valign [default]: Option<String> => OneOf("top middle bottom", BAD), Default("middle");
    enclosure [default]: Option<String> => OneOf(ENCLOSURES, BAD), Default("none");
    /// The horizontal alignment; omitted, by rule `page_text_alignment`.
    alignment [default]: Option<String> => OneOf(ALIGN, BAD), Derived(&[By::PageTextAlignment]);
    language [default]: Option<String> => Language(BAD);
    color [default]: Option<String> => Color;
    size [default]: Option<NotationSize>;
    font [default]: Option<Font> => Empty;
});

record!(
    /// The style of one chord symbol; a field left out is inherited by rule `harmony_style`.
    HarmonyStyle, "$record" {
    /// The chord symbol.
    of: String => Ref(target(&[Kind::Harmony], REF));
    major_seventh [default]: Option<String> => OneOf("maj7 triangle", BAD), Derived(&[By::HarmonyStyle]);
    minor [default]: Option<String> => OneOf("m minus", BAD), Derived(&[By::HarmonyStyle]);
    diminished [default]: Option<String> => OneOf("dim circle", BAD), Derived(&[By::HarmonyStyle]);
    half_diminished [default]: Option<String> => OneOf("m7b5 slashed_circle", BAD), Derived(&[By::HarmonyStyle]);
    augmented [default]: Option<String> => OneOf("aug plus", BAD), Derived(&[By::HarmonyStyle]);
    note_names [default]: Option<String> => OneOf("letters solfege", BAD), Derived(&[By::HarmonyStyle]);
});

record!(
    /// A printed figure of a figured bass.
    #[derive(Default)] BassFigureStyle, "$record" {
    /// The figured bass.
    of: String => Ref(target(&[Kind::FiguredBass], REF));
    /// The number of the figure, counted from 1.
    figure: u32 => Int(1, i64::from(u32::MAX), BAD);
    bracketed [default]: Option<String> => OneOf(BRACKETS, BAD);
    enclosure [default]: Option<String> => OneOf(ENCLOSURES, BAD), Default("none");
    language [default]: Option<String> => Language(BAD);
    /// The side of the staff; omitted, that of the figured bass (rule `direction_placement`).
    placement [default]: Option<Placement> => Derived(&[By::DirectionPlacement]);
    color [default]: Option<String> => Color;
    size [default]: Option<NotationSize>;
    font [default]: Option<Font> => Empty;
});

record!(
    /// The printed signs of a repeat.
    RepeatStyle, "$record" {
    /// The first measure of the repeat.
    of: String => Ref(MEASURE);
    /// The last measure of the repeat.
    end: String => Ref(MEASURE);
    /// Whether the start sign is printed; omitted, by rule `repeat_print_start`.
    print_start [default]: Option<bool> => Derived(&[By::RepeatPrintStart]);
    /// The wings of the repeat signs.
    repeat_wings [default]: Option<String> => OneOf("none straight curved double_straight double_curved", BAD), Default("none");
    color [default]: Option<String> => Color;
    size [default]: Option<NotationSize>;
});

record!(
    /// The printed bracket and label of an ending.
    EndingStyle, "$record" {
    /// The first measure of the ending. The row is for every ending that begins there.
    of: String => Ref(MEASURE);
    /// Whether the bracket is printed.
    print_bracket [default]: Option<bool> => Default("true");
    /// Whether the label is printed.
    print_label [default]: Option<bool> => Default("true");
    enclosure [default]: Option<String> => OneOf(ENCLOSURES, BAD), Default("none");
    alignment [default]: Option<String> => OneOf(ALIGN, BAD), Stated;
    language [default]: Option<String> => Language(BAD);
    /// The side of the staff.
    placement [default]: Option<Placement> => Default(Placement::Above.as_str());
    color [default]: Option<String> => Color;
    size [default]: Option<NotationSize>;
    font [default]: Option<Font> => Empty;
    /// The hook at the end of the bracket; omitted, by rule `ending_line_end`.
    line_end [default]: Option<LineEnd> => Derived(&[By::EndingLineEnd]);
});

record!(
    /// The printed sign or text of a target or jump.
    RouteSignStyle, "$record" {
    /// The target or jump.
    of: String => Ref(target(&[Kind::Target, Kind::Jump], REF));
    alignment [default]: Option<String> => OneOf(ALIGN, BAD), Stated;
    smufl [default]: Option<String> => Stated;
    enclosure [default]: Option<String> => OneOf(ENCLOSURES, BAD), Default("none");
    language [default]: Option<String> => Language(BAD);
    /// The side of the staff.
    placement [default]: Option<Placement> => Default(Placement::Above.as_str());
    color [default]: Option<String> => Color;
    size [default]: Option<NotationSize>;
    font [default]: Option<Font> => Empty;
});

record!(
    /// The way an ossia is printed.
    OssiaStyle, "$record" {
    /// The ossia.
    of: String => Ref(target(&[Kind::Ossia], REF));
    /// Where the ossia is printed: above or below its host, or on the same staff.
    side [default]: Option<OssiaSide> => Default(OssiaSide::Above.as_str());
    /// Whether the clef of the ossia is printed.
    print_clef [default]: Option<bool> => Default("true");
    /// Whether the key signature of the ossia is printed.
    print_key [default]: Option<bool> => Default("true");
    /// The line that links the barlines of the ossia with those of its host.
    barline_link [default]: Option<String> => OneOf("none solid dashed dotted wavy", BAD), Default("none");
    enclosure [default]: Option<String> => OneOf(ENCLOSURES, BAD), Default("none");
    color [default]: Option<String> => Color;
    size [default]: Option<NotationSize> => Default(NotationSize::Cue.as_str());
    font [default]: Option<Font> => Empty;
});

macro_rules! appearance_tables {
    ($($(#[doc = $doc:literal])+ $table:ident: $type:ident ($row:ident, $of:expr) [$($key:ident),*];)*) => {
        record!(
            /// How the score is drawn: one table for each graphic part, whose rows name the objects
            /// they style.
            #[derive(Default)] Appearance, "Appearance" {
            /// The choices for the whole score.
            global [default]: Option<GlobalStyle> => Empty;
            $($(#[doc = $doc])+ $table [default]: Option<Vec<$type>> => Empty;)*
        });

        #[derive(Clone, Copy)]
        pub(crate) enum AppearanceRow<'a> {
            $($type(&'a $type),)*
        }

        impl<'a> AppearanceRow<'a> {
            pub(crate) fn table(self) -> &'static str {
                match self { $(Self::$type(_) => stringify!($table),)* }
            }

            pub(crate) fn of(self) -> Option<&'a str> {
                match self {
                    $(Self::$type($row) => { let _ = $row; $of },)*
                }
            }

            pub(crate) fn fields(self) -> impl Iterator<Item = &'static str> + 'a {
                let fields = match self { $(Self::$type(_) => $type::FIELDS,)* };
                fields.iter().copied().filter(move |field| self.has(field))
            }

            pub(crate) fn has(self, field: &str) -> bool {
                match self { $(Self::$type(row) => row.has_field(field),)* }
            }

            pub(crate) fn subkeys(table: &str) -> &'static [&'static str] {
                match table { $(stringify!($table) => &[$(stringify!($key)),*],)* _ => &[] }
            }

            pub(crate) fn address(self) -> Vec<String> {
                let mut keys = vec![self.of().unwrap_or_default().into()];
                match self {
                    $(Self::$type(row) => {
                        let _ = row;
                        $(keys.push(serde_json::to_string(&row.$key).expect("checked style address")); )*
                    },)*
                }
                if let Self::MarkStyle(row) = self {
                    if row.mark == MarkKind::Fermata {
                        keys.push(row.placement.unwrap_or(Placement::Above).as_str().into());
                    }
                }
                keys
            }
        }

        impl Appearance {
            pub(crate) fn table(&self, name: &str) -> Vec<AppearanceRow<'_>> {
                match name {
                    $(stringify!($table) => self.$table.iter().flatten().map(AppearanceRow::$type).collect(),)*
                    _ => Vec::new(),
                }
            }

            pub(crate) fn row(&self, table: &str, i: usize) -> Option<AppearanceRow<'_>> {
                match table {
                    $(stringify!($table) => self.$table.as_ref()?.get(i).map(AppearanceRow::$type),)*
                    _ => None,
                }
            }

            /// Written names referenced by style records, keyed by their JSON pointer.
            #[doc(hidden)]
            pub fn source_targets(&self) -> impl Iterator<Item = (String, &str)> {
                std::iter::empty()$(.chain(
                    self.$table.iter().flatten().enumerate().filter_map(|(i, $row)| {
                        let _ = $row;
                        Some((format!("/appearance/{}/{i}", stringify!($table)), $of?))
                    })
                ))*
            }

            pub(crate) fn reorder(&mut self, table: &str, order: &[usize]) {
                match table {
                    $(stringify!($table) => {
                        if let Some(rows) = &mut self.$table {
                            let mut old: Vec<_> = std::mem::take(rows).into_iter().map(Some).collect();
                            rows.extend(order.iter().map(|&i| old[i].take().unwrap()));
                            if rows.is_empty() {
                                self.$table = None;
                            }
                        }
                    },)*
                    _ => {}
                }
            }
        }
    };
}

appearance_tables! {
    /// Accidentals.
    accidental: AccidentalStyle (row, Some(row.of.as_str())) [];
    /// Barlines.
    barline: BarlineStyle (row, Some(row.of.as_str())) [];
    /// Single figures of a figured bass.
    bass_figure: BassFigureStyle (row, Some(row.of.as_str())) [figure];
    /// Beams.
    beam: BeamStyle (row, Some(row.of.as_str())) [];
    /// Clefs.
    clef: ClefStyle (row, Some(row.of.as_str())) [staff];
    /// Beams of groups across two staves.
    cross_staff_beam: CrossStaffBeamStyle (row, Some(row.of.as_str())) [];
    /// Texts of directions.
    direction: DirectionStyle (row, Some(row.of.as_str())) [];
    /// The staves on which directions, route signs and spans are printed.
    display_staff: DisplayStaff (row, Some(row.of.as_str())) [];
    /// Augmentation dots.
    dot: DotStyle (row, Some(row.of.as_str())) [];
    /// Brackets and labels of endings.
    ending: EndingStyle (row, Some(row.of.as_str())) [];
    /// Whole notes and rests.
    event: EventStyle (row, Some(row.of.as_str())) [];
    /// Fingerings.
    fingering: FingeringStyle (row, Some(row.of.as_str())) [entry];
    /// Styles of single chord symbols.
    harmony_style: HarmonyStyle (row, Some(row.of.as_str())) [];
    /// Partial beams.
    hook: HookStyle (row, Some(row.of.as_str())) [level];
    /// Key signatures.
    key: KeyStyle (row, Some(row.of.as_str())) [scope];
    /// Syllables.
    lyric: LyricStyle (row, Some(row.of.as_str())) [line];
    /// Marks.
    mark: MarkStyle (row, Some(row.of.as_str())) [mark];
    /// Measure labels.
    measure: MeasureStyle (row, Some(row.of.as_str())) [];
    /// Noteheads.
    notehead: NoteheadStyle (row, Some(row.of.as_str())) [];
    /// Accidentals of ornaments.
    ornament_accidental: OrnamentAccidentalStyle (row, Some(row.of.as_str())) [mark, auxiliary];
    /// Ossias.
    ossia: OssiaStyle (row, Some(row.of.as_str())) [];
    /// Texts of `other_articulation` marks.
    other_articulation: OtherArticulationStyle (row, Some(row.of.as_str())) [entry];
    /// Page texts.
    page_text: PageTextStyle (row, Some(row.of.as_str())) [];
    /// Choices for single parts.
    part: PartStyle (row, Some(row.of.as_str())) [];
    /// Groups of staves across parts.
    part_group: PartGroup (row, None) [];
    /// Part names.
    part_label: PartLabelStyle (row, Some(row.of.as_str())) [label];
    /// Pedals.
    pedal: PedalAppearance (row, Some(row.of.as_str())) [];
    /// Staff positions of rests and unpitched heads.
    position: PositionStyle (row, Some(row.of.as_str())) [];
    /// Repeat signs.
    repeat: RepeatStyle (row, Some(row.of.as_str())) [end];
    /// Rests.
    rest: RestStyle (row, Some(row.of.as_str())) [];
    /// Signs and texts of targets and jumps.
    route_sign: RouteSignStyle (row, Some(row.of.as_str())) [];
    /// Stems shared by two items.
    shared_stem: SharedStemStyle (row, None) [];
    /// Lines and texts of spans.
    span: SpanStyle (row, Some(row.of.as_str())) [];
    /// Ends of position lines and pedals.
    span_end: SpanEndStyle (row, Some(row.of.as_str())) [end];
    /// Staves.
    staff: StaffStyle (row, Some(row.of.as_str())) [];
    /// Stems.
    stem: StemStyle (row, Some(row.of.as_str())) [];
    /// String numbers.
    string: StringStyle (row, Some(row.of.as_str())) [];
    /// Arcs of ties.
    tie: TieStyle (row, Some(row.of.as_str())) [to];
    /// Time signatures and their beat groups.
    time_form: TimeFormStyle (row, Some(row.of.as_str())) [scope];
    /// Tuplet numbers and brackets.
    tuplet: TupletStyle (row, Some(row.of.as_str())) [depth];
}

record!(
    /// A point where a span is continued in print.
    Segment, "$record" {
    /// A global cut for hairpins and position lines; for other spans a head, or `n@end` for the end
    /// of its note.
    at: String;
});

/// How a time signature is printed.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum TimeForm {
    /// A named form, written as a string.
    Name(TimeFormName),
    /// `{"interchangeable": ...}`: an interchangeable meter printed beside the time signature.
    Interchangeable(Interchangeable),
    /// `{"symbol": ...}`: a symbol printed instead of numbers.
    Symbol(TimeSymbol),
    /// `{"text": ...}`: printed text instead of numbers.
    Text(TimeText),
}

impl Wire for TimeForm {
    fn process(value: &mut Value, path: &Path, ctx: &mut Context<'_>) -> Result<()> {
        if value.is_string() {
            TimeFormName::process(value, path, ctx)
        } else if value.get("interchangeable").is_some() {
            Interchangeable::process(value, path, ctx)
        } else if value.get("symbol").is_some() {
            TimeSymbol::process(value, path, ctx)
        } else {
            TimeText::process(value, path, ctx)
        }
    }
}

record!(
    /// The form of a time signature printed with a second one.
    Interchangeable, "$record" {
    /// The other time signature, of the same length.
    interchangeable: String => Meter;
});
record!(
    /// The form of a time signature printed as a symbol.
    TimeSymbol, "$record" {
    /// The symbol, 1 to 64 characters.
    symbol: String => Plain(false, INVALID_TIME_FORM);
});
record!(
    /// The form of a time signature printed as a text.
    TimeText, "$record" {
    /// The text, 1 to 64 characters.
    text: String => Print(false, Auto::Forbid, INVALID_TIME_FORM);
});

impl SpanStyle {
    /// Constructs a record with its required fields and no optional choices.
    pub fn new(of: String) -> Self {
        Self {
            of,
            text: None,
            spread: None,
            enclosure: None,
            language: None,
            unbroken: None,
            placement: None,
            color: None,
            size: None,
            font: None,
            line_type: None,
            dash_length: None,
            space_length: None,
            segments: None,
        }
    }
}

impl MarkStyle {
    /// Constructs a record with its required fields and no optional choices.
    pub fn new(of: String, mark: MarkKind) -> Self {
        Self {
            of,
            mark,
            order: None,
            bracketed: None,
            smufl: None,
            with_natural: None,
            placement: None,
            color: None,
            size: None,
        }
    }
}

impl AccidentalStyle {
    /// Constructs a record with its required fields and no optional choices.
    pub fn new(of: String) -> Self {
        Self {
            of,
            courtesy: None,
            bracketed: None,
            position: None,
            with_natural: None,
            smufl: None,
            color: None,
            size: None,
        }
    }
}

impl FingeringStyle {
    /// Constructs a record with its required fields and no optional choices.
    pub fn new(of: String, entry: u32) -> Self {
        Self {
            of,
            entry,
            bracketed: None,
            enclosure: None,
            placement: None,
            color: None,
            size: None,
            font: None,
        }
    }
}

impl OrnamentAccidentalStyle {
    /// A stated accidental on one side of an ornament.
    pub fn new(of: String, mark: MarkKind, auxiliary: AuxiliarySide) -> Self {
        Self {
            of,
            mark,
            auxiliary,
            bracketed: None,
            smufl: None,
            placement: None,
            color: None,
            size: None,
        }
    }
}
