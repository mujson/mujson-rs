//! Standard/1 predictions at written record addresses.
pub(crate) mod basic;
pub(crate) mod multi_rest;
pub use basic::default_page_text_area;
pub(crate) use notation::ornament_stack_groups;
pub(crate) use presentation::direction_stack_groups;
pub(crate) mod notation;
pub use notation::ornament_pattern_rank;
pub(crate) mod pitch;
pub(crate) mod presentation;
pub(crate) use pitch::check_written_pitches;
pub use pitch::lowest_line;
mod routes;

use crate::schema::{self, *};
use crate::tablature::Tablatures;
use crate::{HeadIndex, Index, ItemIndex, Rational, Score, VoiceIndex};
use serde_json::{json, Value};
use std::{collections::BTreeMap, sync::OnceLock};

type Values = Vec<Prediction>;

macro_rules! registry {
    ($($variant:ident : $name:literal => $evaluator:expr),+ $(,)?) => {
        /// The rules of the `standard/1` rule set, one per field type of the
        /// specification's derivation index.
        ///
        /// [`DerivationRule::name`] gives the name used in the specification
        /// (for example `"measure_number"`); `str::parse` accepts those names. Rules are ordered as in
        /// [`DerivationRule::ALL`].
        #[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
        #[non_exhaustive]
        pub enum DerivationRule { $(#[doc = concat!("The `", $name, "` rule.")] $variant,)+ }

        impl DerivationRule {
            /// Every rule of `standard/1`.
            pub const ALL: &[Self] = &[$(Self::$variant,)+];

            /// The rule's name in the specification.
            pub const fn name(self) -> &'static str {
                match self { $(Self::$variant => $name,)+ }
            }

            pub(crate) fn evaluate(self, input: &Inputs<'_>) -> Values {
                match self { $(Self::$variant => $evaluator(input),)+ }
            }
        }

        impl std::str::FromStr for DerivationRule {
            type Err = UnknownDerivationRule;

            fn from_str(name: &str) -> Result<Self, Self::Err> {
                match name { $($name => Ok(Self::$variant),)+ _ => Err(UnknownDerivationRule) }
            }
        }
        #[doc(hidden)]
        pub const DERIVATION_RULES: &[&str] = &[$($name),+];
    };
}

/// The error returned when parsing a name that is not a `standard/1` rule.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct UnknownDerivationRule;

impl std::fmt::Display for UnknownDerivationRule {
    fn fmt(&self, out: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        out.write_str("Unknown standard/1 derivation rule")
    }
}

impl std::error::Error for UnknownDerivationRule {}

/// Address into the checked, canonical document returned by [Score::document].
/// The empty pointer denotes the document. A written ID is supplied separately
/// when the target record has one.
///
/// Serialized as `{"pointer": ..., "name": ..., "subpart": ...}`; `name` and
/// `subpart` are left out when absent.
#[derive(Clone, Debug, Eq, PartialEq, serde::Deserialize, serde::Serialize)]
pub struct DerivationAddress {
    /// RFC 6901 pointer to the target record (or field) in [Score::document].
    pub pointer: String,
    /// The target record's written `id`, when it has one.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    /// The component of the record the value belongs to, when the value is not
    /// about the whole record.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub subpart: Option<DerivationSubpart>,
}

/// A component of the indicated record. Entry numbers, depths and levels are
/// one-based. A signature identifies the staff and musical cut of the change.
///
/// Serialized as an object tagged by `kind` (the snake-case variant name, for
/// example `{"kind": "beam_hook", "level": 2}`). Absent optional fields are
/// written as `null`.
#[derive(Clone, Debug, Eq, PartialEq, serde::Deserialize, serde::Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
#[non_exhaustive]
pub enum DerivationSubpart {
    /// A mark of the record (`"mark"`).
    Mark {
        /// The mark's kind, as written in the file.
        mark: MarkKind,
        /// One-based entry number, when several marks of this kind on the
        /// record are told apart by entry (as in `other_articulation`).
        entry: Option<usize>,
        /// The side of the record, when the value is per side.
        side: Option<Placement>,
    },
    /// The fingerings printed on one side of the record (`"fingering"`).
    Fingering {
        /// The side the fingerings are printed on.
        side: Placement,
    },
    /// The string number of the record (`"string"`).
    String,
    /// The tuplet the record starts (`"tuplet"`).
    Tuplet {
        /// One-based nesting depth; 1 is the outermost tuplet.
        depth: usize,
    },
    /// A beam hook (partial beam) of the record (`"beam_hook"`).
    BeamHook {
        /// Beam level, counted from 1 for the eighth-note beam.
        level: u32,
    },
    /// A clef, key signature or time signature in the measure's context (`"signature"`).
    Signature {
        /// The staff it applies to.
        staff: String,
        /// The offset of the change within the measure, as a rational number
        /// of quarter notes (for example `"0"` or `"3/2"`).
        offset: String,
        /// Whether the change is written after the barline (`"at": "0"`)
        /// rather than before it.
        after_barline: bool,
    },
    /// The start or end boundary of an ossia (`"ossia_boundary"`).
    OssiaBoundary {
        /// `true` for the end boundary, `false` for the start.
        end: bool,
    },
    /// The repeat that carries strophic lyrics (`"strophic_repeat"`).
    StrophicRepeat,
    /// One voice at a staff portion (`"voice"`).
    Voice {
        /// The staff the voice is ranked on, when it has a name.
        staff: Option<String>,
        /// The voice's name.
        voice: String,
    },
}

/// One derived value at its canonical written address.
///
/// The value is what the rule gives, whether or not the file also writes an
/// explicit value at the address; a written value takes precedence over it.
///
/// Serialized as `{"address": {...}, "value": ...}`. The value has the JSON
/// shape the field would have if it were written in the file (for example a
/// number for `measure_number` or `"up"` for `stem_direction`); values of
/// derive-only rules, which have no field, use the shape given for the rule in
/// the specification.
#[derive(Clone, Debug, PartialEq, serde::Serialize)]
pub struct Prediction {
    /// Where the value applies.
    pub address: DerivationAddress,
    /// The derived value.
    pub value: Value,
}

registry! {
    PartNotationPolicy: "part_notation_policy" => presentation::part_notation_policy,
    HarmonyStyle: "harmony_style" => presentation::harmony_style,
    NoteStaff: "note_staff" => basic::note_staff,
    MeasureMeter: "measure_meter" => basic::measure_meter,
    MeterInForce: "meter_in_force" => basic::meter_in_force,
    TimeForm: "time_form" => basic::time_form,
    MeasureCount: "measure_count" => basic::measure_count,
    MeasureDuration: "measure_duration" => basic::measure_duration,
    MeasureNumber: "measure_number" => basic::measure_number,
    MeasureLabel: "measure_label" => basic::measure_label,
    BeatGrouping: "beat_grouping" => basic::beat_grouping,
    GraceStaff: "grace_staff" => basic::grace_staff,
    RepeatRounds: "repeat_rounds" => routes::repeat_rounds,
    RepeatPrintStart: "repeat_print_start" => routes::repeat_print_start,
    RepeatReturns: "repeat_returns" => routes::repeat_returns,
    EndingLineEnd: "ending_line_end" => routes::ending_line_end,
    Duration: "duration" => basic::duration,
    Position: "position" => basic::position,
    OssiaRange: "ossia_range" => routes::ossia_range,
    OssiaMainVoices: "ossia_main_voices" => routes::ossia_main_voices,
    OssiaStaffContext: "ossia_staff_context" => routes::ossia_staff_context,
    SharedNotehead: "shared_notehead" => notation::shared_notehead,
    PassSetOf: "pass_set_of" => routes::pass_set_of,
    PassSetTimes: "pass_set_times" => routes::pass_set_times,
    LyricRound: "lyric_round" => routes::lyric_round,
    LyricExtenderEnd: "lyric_extender_end" => basic::lyric_extender_end,
    StrophicRepeat: "strophic_repeat" => routes::strophic_repeat,
    TranspositionInForce: "transposition_in_force" => pitch::transposition_in_force,
    VoiceRank: "voice_rank" => notation::voice_rank,
    OverlapVoiceRank: "overlap_voice_rank" => notation::overlap_voice_rank,
    DirectionDisplayStaff: "direction_display_staff" => presentation::direction_display_staff,
    OctaveLinePlacement: "octave_line_placement" => presentation::octave_line_placement,
    ArpeggioUnbroken: "arpeggio_unbroken" => presentation::arpeggio_unbroken,
    DirectionPlacement: "direction_placement" => presentation::direction_placement,
    RoutePlayOrder: "route_play_order" => routes::route_play_order,
    WrittenPitch: "written_pitch" => pitch::written_pitch,
    WrittenKeyInForce: "written_key_in_force" => pitch::written_key_in_force,
    SignatureInForce: "signature_in_force" => pitch::signature_in_force,
    DisplayPitch: "display_pitch" => pitch::display_pitch,
    UnpitchedStaffPosition: "unpitched_staff_position" => basic::unpitched_staff_position,
    StaffHeight: "staff_height" => pitch::staff_height,
    Fret: "fret" => basic::fret,
    AccidentalDisplay: "accidental_display" => pitch::accidental_display,
    BeamGrouping: "beam_grouping" => notation::beam_grouping,
    StemDirection: "stem_direction" => notation::stem_direction,
    SharedStemDirection: "shared_stem.direction" => notation::shared_stem_direction,
    BeamHooks: "beam_hooks" => notation::beam_hooks,
    TupletBracket: "tuplet_bracket" => notation::tuplet_bracket,
    TupletBracketShape: "tuplet_bracket_shape" => presentation::tuplet_bracket_shape,
    PedalStyle: "pedal_style" => presentation::pedal_style,
    PedalPrintRelease: "pedal_print_release" => presentation::pedal_print_release,
    MultiRest: "multi_rest" => presentation::multi_rest,
    VoiceSide: "voice_side" => notation::voice_side,
    MarkPlacement: "mark_placement" => notation::mark_placement,
    StringPrint: "string_print" => basic::string_print,
    StackingOrder: "stacking_order" => presentation::stacking_order,
    DotPlacement: "dot_placement" => notation::dot_placement,
    TupletPlacement: "tuplet_placement" => notation::tuplet_placement,
    TiePlacement: "tie_placement" => notation::tie_placement,
    TieStartVisible: "tie_start_visible" => notation::tie_start_visible,
    PageTextArea: "page_text_area" => basic::page_text_area,
    PageTextAlignment: "page_text_alignment" => basic::page_text_alignment,
    NoteheadFilled: "notehead_filled" => basic::notehead_filled,
    NoteheadShape: "notehead_shape" => basic::notehead_shape,
    SlurPlacement: "slur_placement" => notation::slur_placement,
}

impl Score {
    /// Evaluate one `standard/1` rule at every target it applies to. A rule with
    /// no applicable targets returns an empty vector.
    ///
    /// The score is evaluated under `standard/1` whatever its
    /// `derivation_rules` declares (see `UNKNOWN_DERIVATION_RULES`).
    pub fn derive(&self, rule: DerivationRule) -> Vec<Prediction> {
        rule.evaluate(&Inputs::new(self))
    }
}

type StylePositions = BTreeMap<&'static str, BTreeMap<String, Vec<usize>>>;
type RegisterStyles = fn(&crate::schema::Appearance, &mut StylePositions);

pub(crate) trait NamedStyle: Sized + 'static {
    const TABLE: &'static str;
    fn rows(appearance: &crate::schema::Appearance) -> &[Self];
    fn of(&self) -> &str;

    fn register(appearance: &crate::schema::Appearance, positions: &mut StylePositions) {
        for (i, row) in Self::rows(appearance).iter().enumerate() {
            positions
                .entry(Self::TABLE)
                .or_default()
                .entry(row.of().to_owned())
                .or_default()
                .push(i);
        }
    }
}

macro_rules! named_styles {
    ($($field:ident: $style:ident),* $(,)?) => {
        $(impl NamedStyle for crate::schema::$style {
            const TABLE: &'static str = stringify!($field);
            fn rows(appearance: &crate::schema::Appearance) -> &[Self] {
                appearance.$field.as_deref().unwrap_or_default()
            }
            fn of(&self) -> &str { &self.of }
        })*
        const STYLE_TABLES: &[RegisterStyles] = &[$(crate::schema::$style::register),*];
    }
}

named_styles!(
    accidental: AccidentalStyle, bass_figure: BassFigureStyle, beam: BeamStyle,
    direction: DirectionStyle, display_staff: DisplayStaff, event: EventStyle,
    fingering: FingeringStyle, mark: MarkStyle, measure: MeasureStyle, notehead: NoteheadStyle, ossia: OssiaStyle,
    other_articulation: OtherArticulationStyle, part: PartStyle, pedal: PedalAppearance,
    position: PositionStyle, span: SpanStyle, span_end: SpanEndStyle, stem: StemStyle,
    string: StringStyle, tie: TieStyle, time_form: TimeFormStyle,
);

#[derive(Debug)]
pub(crate) struct Cache {
    staves: BTreeMap<usize, String>,
    /// The number of lines of the staves that write it, and of the staves of their ossias.
    lines: BTreeMap<usize, u32>,
    tablatures: Tablatures,
    ordinary_staves: Vec<Vec<String>>,
    names: BTreeMap<String, String>,
    styles: BTreeMap<&'static str, BTreeMap<String, Vec<usize>>>,
    pitches: OnceLock<pitch::Pitches>,
    notation: OnceLock<notation::Notation>,
}

impl Cache {
    pub(crate) fn new(document: &crate::Document, index: &Index) -> Self {
        let staves = index
            .names()
            .filter_map(|(name, record)| {
                matches!(
                    record.kind,
                    crate::RecordKind::Staff | crate::RecordKind::OssiaStaff
                )
                .then_some((index.rank(name), name.to_owned()))
            })
            .collect();
        let ordinary_staves = document
            .music
            .parts
            .iter()
            .enumerate()
            .map(|(i, part)| {
                part.staves
                    .iter()
                    .enumerate()
                    .map(|(j, staff)| {
                        staff
                            .id
                            .clone()
                            .unwrap_or_else(|| format!("/music/parts/{i}/staves/{j}"))
                    })
                    .collect()
            })
            .collect();
        let mut lines = BTreeMap::new();
        for part in &document.music.parts {
            for staff in &part.staves {
                let written = staff.id.as_deref().zip(staff.lines);
                lines.extend(written.map(|(name, count)| (index.rank(name), count)));
            }
            for staff in part.ossia.iter().flatten().flat_map(|ossia| &ossia.staves) {
                let of_host = lines.get(&index.rank(&staff.host)).copied();
                let row = staff.id.as_deref().zip(of_host);
                lines.extend(row.map(|(name, count)| (index.rank(name), count)));
            }
        }
        let names = index
            .names()
            .map(|(id, name)| (name.pointer(), id.to_owned()))
            .collect();
        let mut styles = BTreeMap::new();
        if let Some(appearance) = &document.appearance {
            for register in STYLE_TABLES {
                register(appearance, &mut styles);
            }
        }
        Self {
            staves,
            lines,
            tablatures: Tablatures::new(&document.music, index),
            ordinary_staves,
            names,
            styles,
            pitches: Default::default(),
            notation: Default::default(),
        }
    }
}

pub(crate) struct Inputs<'a> {
    index: &'a Index,
    routes: &'a crate::RouteModel,
    pub(crate) document: &'a crate::Document,
    lyric_extents: &'a crate::semantic::lyrics::Extents,
    cache: &'a Cache,
}

impl<'a> Inputs<'a> {
    pub(crate) fn new(score: &'a Score) -> Self {
        Self::from_records(
            score.document(),
            score.index(),
            score.routes(),
            &score.lyric_extents,
            score
                .derivations
                .get_or_init(|| Cache::new(score.document(), score.index())),
        )
    }

    pub(crate) fn from_records(
        document: &'a crate::Document,
        index: &'a Index,
        routes: &'a crate::RouteModel,
        lyric_extents: &'a crate::semantic::lyrics::Extents,
        cache: &'a Cache,
    ) -> Self {
        Self {
            index,
            routes,
            document,
            lyric_extents,
            cache,
        }
    }

    pub(crate) fn rhythm(&self, item: &ItemIndex) -> crate::schema::RhythmicRecord<'a> {
        self.document
            .rhythm_at(&item.pointer)
            .expect("indexed rhythmic record")
    }

    pub(crate) fn head(&self, item: &ItemIndex, head: &HeadIndex) -> crate::schema::HeadRecord<'a> {
        self.rhythm(item)
            .head(head.position.head.unwrap())
            .expect("indexed head")
    }

    pub(crate) fn index(&self) -> &'a Index {
        self.index
    }

    pub(crate) fn routes(&self) -> &'a crate::RouteModel {
        self.routes
    }

    pub(crate) fn pitches(&self) -> &pitch::Pitches {
        self.cache.pitches.get_or_init(|| pitch::Pitches::new(self))
    }

    pub(crate) fn notation(&self) -> &notation::Notation {
        self.cache
            .notation
            .get_or_init(|| notation::Notation::new(self))
    }

    fn staff(&self, rank: usize) -> Option<&'a str> {
        self.cache.staves.get(&rank).map(String::as_str)
    }

    pub(crate) fn tablatures(&self) -> &'a Tablatures {
        &self.cache.tablatures
    }

    /// The height of the middle of a staff (presentation, Section 8.5).
    fn middle(&self, staff: usize) -> i64 {
        i64::from(self.cache.lines.get(&staff).copied().unwrap_or(5)) - 1
    }

    fn measure(&self, i: usize) -> DerivationAddress {
        self.address(&format!("/music/measures/{i}"))
    }

    fn address(&self, pointer: &str) -> DerivationAddress {
        self.address_as(pointer, None)
    }

    fn address_as(&self, pointer: &str, subpart: Option<DerivationSubpart>) -> DerivationAddress {
        DerivationAddress {
            pointer: pointer.into(),
            name: self.id_at(pointer).map(str::to_owned),
            subpart,
        }
    }

    pub(crate) fn id_at(&self, pointer: &str) -> Option<&'a str> {
        self.cache.names.get(pointer).map(String::as_str)
    }

    fn named_address(&self, name: &str) -> DerivationAddress {
        let pointer = self
            .index
            .name(name)
            .expect("checked derivation target")
            .pointer();
        self.address(&pointer)
    }

    pub(crate) fn style_list<T: NamedStyle>(&self) -> &'a [T] {
        self.document.appearance.as_ref().map_or(&[], T::rows)
    }

    pub(crate) fn named_styles<T: NamedStyle>(
        &self,
        name: &str,
    ) -> impl Iterator<Item = (usize, &'a T)> + use<'a, T> {
        let rows = self.style_list::<T>();
        self.cache
            .styles
            .get(T::TABLE)
            .and_then(|table| table.get(name))
            .into_iter()
            .flatten()
            .map(move |&i| (i, &rows[i]))
    }

    pub(crate) fn named_style<T: NamedStyle>(&self, name: &str) -> Option<&'a T> {
        self.named_styles(name).next().map(|(_, row)| row)
    }

    pub(crate) fn addressed_style<T: NamedStyle>(&self, pointer: &str) -> Option<&'a T> {
        self.named_style(self.id_at(pointer)?)
    }

    fn voices(&self) -> impl Iterator<Item = (usize, &'a VoiceIndex)> {
        self.index()
            .measures()
            .iter()
            .enumerate()
            .flat_map(|(m, bar)| bar.voices.iter().map(move |voice| (m, voice)))
    }

    fn items(&self) -> impl Iterator<Item = (&'a VoiceIndex, &'a ItemIndex)> {
        self.voices()
            .flat_map(|(_, voice)| voice.items.iter().map(move |item| (voice, item)))
    }

    fn heads(&self) -> impl Iterator<Item = (&'a VoiceIndex, &'a ItemIndex, &'a HeadIndex)> {
        self.items()
            .flat_map(|(voice, item)| item.heads.iter().map(move |head| (voice, item, head)))
    }
}

fn fraction(value: Rational) -> String {
    let fraction = value.to_string();
    if fraction.contains('/') {
        fraction
    } else {
        format!("{fraction}/1")
    }
}

fn prediction(address: DerivationAddress, value: Value) -> Prediction {
    Prediction { address, value }
}

fn emit(values: &mut Values, at: DerivationAddress, value: impl serde::Serialize) {
    values.push(prediction(at, json!(value)));
}
