use super::*;
use crate::codes::*;

wire_enum!(StemPolicy, INVALID_APPEARANCE_PROPERTIES, {
    Standard => "standard",
    ForceUp => "force_up",
    ForceDown => "force_down",
});
impl StemPolicy {
    pub(crate) const DEFAULT: Self = Self::Standard;
}

impl Default for StemPolicy {
    fn default() -> Self {
        Self::DEFAULT
    }
}

wire_enum!(BeamPolicy, INVALID_APPEARANCE_PROPERTIES, {
    Standard => "standard",
    None => "none",
});
impl BeamPolicy {
    pub(crate) const DEFAULT: Self = Self::Standard;
}

impl Default for BeamPolicy {
    fn default() -> Self {
        Self::DEFAULT
    }
}

wire_enum!(BracketShape, INVALID_APPEARANCE_PROPERTIES, {
    Straight => "straight",
    Curved => "curved",
});
impl BracketShape {
    pub(crate) const DEFAULT: Self = Self::Straight;
}

impl Default for BracketShape {
    fn default() -> Self {
        Self::DEFAULT
    }
}

wire_enum!(MultiRestPolicy, INVALID_APPEARANCE_PROPERTIES, {
    Separate => "separate",
    Condense => "condense",
});
impl MultiRestPolicy {
    pub(crate) const DEFAULT: Self = Self::Separate;
}

impl Default for MultiRestPolicy {
    fn default() -> Self {
        Self::DEFAULT
    }
}

wire_enum!(PedalStyle, INVALID_APPEARANCE_PROPERTIES, {
    Sign => "sign",
    Bracket => "bracket",
    SignBracket => "sign_bracket",
});
impl PedalStyle {
    pub(crate) const DEFAULT: Self = Self::Sign;
}

impl Default for PedalStyle {
    fn default() -> Self {
        Self::DEFAULT
    }
}

wire_enum!(Placement, INVALID_APPEARANCE_PROPERTIES, {
    Above => "above",
    Below => "below",
});

impl Placement {
    pub(crate) fn opposite(self) -> Self {
        match self {
            Self::Above => Self::Below,
            Self::Below => Self::Above,
        }
    }

    pub(crate) fn display_name(self) -> &'static str {
        match self {
            Self::Above => "Above",
            Self::Below => "Below",
        }
    }
}

wire_enum!(HookSide, INVALID_APPEARANCE_PROPERTIES, {
    Left => "left",
    Right => "right",
});

wire_enum!(OssiaSide, INVALID_APPEARANCE_PROPERTIES, {
    Above => "above",
    Below => "below",
    SameStaff => "same_staff",
});
impl OssiaSide {
    pub(crate) const DEFAULT: Self = Self::Above;
}

impl Default for OssiaSide {
    fn default() -> Self {
        Self::DEFAULT
    }
}

wire_enum!(OssiaKind, INVALID_OSSIA_TARGET, {
    Merge => "merge",
    Choice => "choice",
    Decoration => "decoration",
});

wire_enum!(PedalKind, INVALID_PEDAL_SPAN, {
    Damper => "damper",
    Soft => "soft",
    Sostenuto => "sostenuto",
});

wire_enum!(HairpinKind, INVALID_HAIRPIN_SPAN, {
    Crescendo => "crescendo",
    Diminuendo => "diminuendo",
});

wire_enum!(LineType, INVALID_APPEARANCE_PROPERTIES, {
    Solid => "solid",
    Dashed => "dashed",
    Dotted => "dotted",
    Wavy => "wavy",
});

// Declaration order is the standard stacking order.
wire_enum!(MarkKind, INVALID_APPEARANCE_PROPERTIES, {
    Staccato => "staccato",
    Staccatissimo => "staccatissimo",
    Tenuto => "tenuto",
    DetachedLegato => "detached_legato",
    Spiccato => "spiccato",
    Accent => "accent",
    StrongAccent => "strong_accent",
    StrongAccentDown => "strong_accent_down",
    Stress => "stress",
    Unstress => "unstress",
    SoftAccent => "soft_accent",
    UpBow => "up_bow",
    DownBow => "down_bow",
    OpenString => "open_string",
    SnapPizzicato => "snap_pizzicato",
    ThumbPosition => "thumb_position",
    Stopped => "stopped",
    Harmonic => "harmonic",
    String => "string",
    Trill => "trill",
    Turn => "turn",
    DelayedTurn => "delayed_turn",
    InvertedTurn => "inverted_turn",
    DelayedInvertedTurn => "delayed_inverted_turn",
    VerticalTurn => "vertical_turn",
    InvertedVerticalTurn => "inverted_vertical_turn",
    Shake => "shake",
    Mordent => "mordent",
    InvertedMordent => "inverted_mordent",
    Schleifer => "schleifer",
    Haydn => "haydn",
    AccidentalMark => "accidental_mark",
    OtherOrnament => "other_ornament",
    Scoop => "scoop",
    Plop => "plop",
    Doit => "doit",
    Falloff => "falloff",
    BreathMark => "breath_mark",
    Caesura => "caesura",
    OtherArticulation => "other_articulation",
    Fermata => "fermata",
    LetRing => "let_ring",
});

impl MarkKind {
    pub(crate) fn rank(self) -> usize {
        self as usize
    }

    pub(crate) fn is_ornament(self) -> bool {
        (Self::Trill..=Self::OtherOrnament).contains(&self)
    }

    pub(crate) fn per_head(self) -> bool {
        (Self::UpBow..=Self::OtherOrnament).contains(&self) || self == Self::LetRing
    }

    /// The side of a mark that always goes above or always below. `None`: the side follows the
    /// voice side and the stem.
    pub(crate) fn constant_side(self) -> Option<Placement> {
        match self {
            Self::StrongAccent | Self::BreathMark | Self::Caesura | Self::Fermata => {
                Some(Placement::Above)
            }
            Self::StrongAccentDown => Some(Placement::Below),
            kind => kind.per_head().then_some(Placement::Above),
        }
    }

    /// What the mark must say besides its name, if anything, and an example.
    pub(crate) fn required_detail(self) -> Option<(&'static str, &'static str)> {
        Some(match self {
            Self::String => ("a number", r#"{"string":{"number":1}}"#),
            Self::AccidentalMark => (
                "an accidental",
                r#"{"accidental_mark":{"accidental":"sharp"}}"#,
            ),
            Self::OtherArticulation => ("a text", r#"{"other_articulation":{"texts":["sec"]}}"#),
            Self::OtherOrnament => ("a text", r#"{"other_ornament":{"text":"tr"}}"#),
            _ => return None,
        })
    }
}

wire_enum!(StemDirection, INVALID_APPEARANCE_PROPERTIES, {
    Up => "up",
    Down => "down",
    None => "none",
});

wire_enum!(LineEnd, INVALID_APPEARANCE_PROPERTIES, {
    Up => "up",
    Down => "down",
    Both => "both",
    Arrow => "arrow",
    None => "none",
});

wire_enum!(SpanEndpoint, INVALID_APPEARANCE_PROPERTIES, {
    Start => "start",
    End => "end",
});

wire_enum!(AuxiliarySide, INVALID_APPEARANCE_PROPERTIES, {
    Upper => "upper",
    Lower => "lower",
});

wire_enum!(PartLabelKind, INVALID_APPEARANCE_PROPERTIES, {
    Name => "name",
    Abbreviation => "abbreviation",
});

wire_enum!(MeasureAlignment, INVALID_JSON, {
    Left => "left",
    Right => "right",
});

wire_enum!(BarlineKind, INVALID_BARLINE, {
    Regular => "regular",
    Dotted => "dotted",
    Dashed => "dashed",
    Heavy => "heavy",
    LightLight => "light_light",
    LightHeavy => "light_heavy",
    HeavyLight => "heavy_light",
    HeavyHeavy => "heavy_heavy",
    Tick => "tick",
    Short => "short",
    None => "none",
});

wire_enum!(ClefKind, INVALID_CONTEXT, {
    Treble => "treble",
    Bass => "bass",
    Alto => "alto",
    Tenor => "tenor",
    Percussion => "percussion",
    Soprano => "soprano",
    MezzoSoprano => "mezzo_soprano",
    BaritoneC => "baritone_c",
    BaritoneF => "baritone_f",
    FrenchViolin => "french_violin",
    SubBass => "sub_bass",
});

wire_enum!(KeySignaturePolicy, INVALID_CONTEXT, {
    Derived => "derived",
    None => "none",
});

wire_enum!(FermataShape, INVALID_MARK, {
    Normal => "normal",
    VeryShort => "very_short",
    Short => "short",
    Long => "long",
    VeryLong => "very_long",
});

wire_enum!(EndingWhen, INVALID_ROUTE, {
    Again => "again",
    Exit => "exit",
});

wire_enum!(RepeatReplica, INVALID_ROUTE, {
    Senza => "senza",
    Con => "con",
});

wire_enum!(PageRole, INVALID_PAGE_TEXT, {
    Title => "title",
    Subtitle => "subtitle",
    Composer => "composer",
    Lyricist => "lyricist",
    Arranger => "arranger",
    Rights => "rights",
    PartName => "part_name",
    Other => "other",
});

// The power-of-two values run from longest to shortest. Measure depends on the meter.
wire_enum!(WrittenValue, INVALID_ITEM, {
    Maxima => "maxima",
    Long => "long",
    Breve => "breve",
    Whole => "1",
    Half => "2",
    Quarter => "4",
    Eighth => "8",
    Sixteenth => "16",
    ThirtySecond => "32",
    SixtyFourth => "64",
    OneTwentyEighth => "128",
    TwoFiftySixth => "256",
    FiveHundredTwelfth => "512",
    OneThousandTwentyFourth => "1024",
    Measure => "measure",
});

wire_enum!(TimeFormName, INVALID_TIME_FORM, {
    Fraction => "fraction",
    Common => "common",
    Cut => "cut",
    SingleNumber => "single_number",
    Note => "note",
    DottedNote => "dotted_note",
    None => "none",
});

wire_enum!(NoteheadShape, INVALID_APPEARANCE_PROPERTIES, {
    Slash => "slash",
    Triangle => "triangle",
    Diamond => "diamond",
    Square => "square",
    Cross => "cross",
    X => "x",
    CircleX => "circle_x",
    InvertedTriangle => "inverted_triangle",
    ArrowDown => "arrow_down",
    ArrowUp => "arrow_up",
    Circled => "circled",
    Slashed => "slashed",
    BackSlashed => "back_slashed",
    Normal => "normal",
    Cluster => "cluster",
    CircleDot => "circle_dot",
    LeftTriangle => "left_triangle",
    Rectangle => "rectangle",
    Do => "do",
    Re => "re",
    Mi => "mi",
    Fa => "fa",
    FaUp => "fa_up",
    So => "so",
    La => "la",
    Ti => "ti",
});

wire_enum!(NotationSize, INVALID_APPEARANCE_PROPERTIES, {
    Full => "full",
    Cue => "cue",
    GraceCue => "grace_cue",
    Large => "large",
});
