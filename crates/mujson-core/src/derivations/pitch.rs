use crate::codes::*;
mod accidentals;
pub(crate) use accidentals::{accidental_display, requirements as accidental_requirements};

use super::*;
use crate::routes::RouteCut;
use crate::{CutSide, OssiaStaffContext, WrittenPosition};
use std::collections::BTreeSet;

use crate::Pitch;

impl Pitch {
    fn value(self) -> Value {
        json!([self.letter(), self.alter, self.octave()])
    }
}

#[derive(Debug)]
pub(crate) struct HeadPitch {
    pub context: OssiaStaffContext,
    pub written: Option<Pitch>,
    pub displayed: Option<Pitch>,
    /// The pitch as which the printed head is compared with others: its written pitch, or that of
    /// the position of an unpitched head, its own or its instrument's (presentation, Section 5.2),
    /// or of the line of a string (Section 5.3).
    pub level: Option<Pitch>,
    pub height: Option<i16>,
}

type Octaves = BTreeMap<usize, Vec<(WrittenPosition, WrittenPosition, i16)>>;

#[derive(Debug)]
pub(crate) struct Pitches {
    pub heads: BTreeMap<String, HeadPitch>,
}

pub(super) fn octave_shift(sign: &str) -> i16 {
    let count = if sign.starts_with("22") {
        3
    } else if sign.starts_with("15") {
        2
    } else {
        1
    };
    if sign.ends_with('b') {
        count
    } else {
        -count
    }
}

fn octave_lines(input: &Inputs<'_>) -> Octaves {
    let mut result = Octaves::new();
    for row in input
        .document
        .music
        .spans
        .iter()
        .flat_map(|spans| spans.octave_line.iter().flatten())
    {
        let index = input.index();
        let side = if row.after_graces == Some(true) {
            CutSide::AfterGraces
        } else {
            CutSide::At
        };
        let start = index.cut(&row.from).unwrap().with_side(side);
        let end = index.cut(&row.to).unwrap();
        let staff = index.rank(&row.staff);
        result
            .entry(staff)
            .or_default()
            .push((start, end, octave_shift(&row.sign)));
    }
    for list in result.values_mut() {
        list.sort_unstable_by_key(|(start, _, _)| *start);
    }
    result
}

fn cut_only(at: WrittenPosition) -> WrittenPosition {
    WrittenPosition::at(at.measure, at.offset).with_side(at.side)
}

/// The diatonic number of the lowest line under a pitched clef without an octave.
pub fn lowest_line(clef: crate::schema::ClefKind) -> Option<i16> {
    Some(match clef {
        crate::schema::ClefKind::Treble => 30,
        crate::schema::ClefKind::Bass => 18,
        crate::schema::ClefKind::Alto => 24,
        crate::schema::ClefKind::Tenor => 22,
        crate::schema::ClefKind::Soprano => 28,
        crate::schema::ClefKind::MezzoSoprano => 26,
        crate::schema::ClefKind::BaritoneC | crate::schema::ClefKind::BaritoneF => 20,
        crate::schema::ClefKind::FrenchViolin => 32,
        crate::schema::ClefKind::SubBass => 16,
        crate::schema::ClefKind::Percussion => return None,
    })
}

fn height(context: &OssiaStaffContext, diatonic: i16) -> Option<i16> {
    let clef = context.clef.as_ref()?;
    Some(diatonic - lowest_line(clef.name)? - 7 * i16::from(clef.octave))
}

impl Pitches {
    pub(super) fn new(input: &Inputs<'_>) -> Self {
        let octaves = octave_lines(input);
        let positions: BTreeMap<_, _> = input
            .style_list::<PositionStyle>()
            .iter()
            .map(|row| (row.of.as_str(), row.position))
            .collect();
        let index = input.index();
        let ossias = input.routes.ossias();
        let mut heads = BTreeMap::new();
        for (_, item, head) in input.heads() {
            let at = cut_only(head.position);
            let staff = head.position.staff.unwrap();
            let staff_name = input.staff(staff).unwrap_or_default();
            let context = ossias.signature_context(staff_name, at, index);
            let tablature = input.tablatures().own(staff);
            let written = head
                .pitch
                .filter(|_| tablature.is_none())
                .map(|pitch| pitch.written(&context.transposition));
            let displayed = written.map(|mut pitch| {
                let shift = octaves
                    .get(&staff)
                    .and_then(|lines| {
                        let i = lines.partition_point(|(start, _, _)| *start <= at);
                        let (_, end, shift) = lines.get(i.checked_sub(1)?)?;
                        (at < *end).then_some(*shift)
                    })
                    .unwrap_or(0);
                pitch.diatonic += 7 * shift;
                pitch
            });
            let instrument = index.instruments.get(input.head(item, head).note);
            let position = instrument.map(|row| {
                let own = input
                    .id_at(&head.pointer)
                    .and_then(|name| positions.get(name));
                own.copied().unwrap_or(row.position)
            });
            let line = tablature
                .zip(head.string)
                .map(|(tablature, string)| tablature.height(string));
            let position = position.or(line);
            let height = position
                .map(i16::from)
                .or_else(|| displayed.and_then(|pitch| height(&context, pitch.diatonic)));
            heads.insert(
                head.pointer.clone(),
                HeadPitch {
                    context,
                    written,
                    displayed,
                    level: written.or(position.map(Pitch::at_position)),
                    height,
                },
            );
        }
        Self { heads }
    }
}

fn head_values(input: &Inputs<'_>, value: impl Fn(&HeadPitch) -> Option<Value>) -> Values {
    input
        .heads()
        .filter_map(|(_, _, head)| {
            Some(prediction(
                input.address(&head.pointer),
                value(input.pitches().heads.get(head.pointer.as_str())?)?,
            ))
        })
        .collect()
}

pub(super) fn written_pitch(input: &Inputs<'_>) -> Values {
    head_values(input, |head| Some(json!(head.written?.spelling())))
}

pub(super) fn display_pitch(input: &Inputs<'_>) -> Values {
    head_values(input, |head| Some(head.displayed?.value()))
}

pub(super) fn staff_height(input: &Inputs<'_>) -> Values {
    head_values(input, |head| Some(json!(head.height?)))
}

pub(super) fn transposition_in_force(input: &Inputs<'_>) -> Values {
    head_values(input, |head| Some(json!(head.context.transposition)))
}

pub(super) fn signature_in_force(input: &Inputs<'_>) -> Values {
    head_values(input, |head| {
        let encoded = crate::ossia::context_value(head.context.clone());
        Some(json!([encoded[0], encoded[1]]))
    })
}

/// A signature slot of a staff: its cut, the staff, and whether it is the slot
/// after the barline (`at: "0"`).
type Signature<'a> = (RouteCut, &'a str, bool);

/// The slots at which a clef, a key or a written key changed by a
/// transposition is written for a staff.
fn signature_changes<'a>(input: &'a Inputs<'_>) -> BTreeSet<Signature<'a>> {
    let mut changes = BTreeSet::new();
    for (measure, bar) in input.document.music.measures.iter().enumerate() {
        let Some(context) = &bar.context else {
            continue;
        };
        for row in context.clef.iter().flatten() {
            let cut = input.index().cut_in_measure(measure, row.at.as_deref());
            let staff = row.staff.as_str();
            let post_barline = row.at.as_deref() == Some("0");
            if measure == 0 && row.at.is_none() {
                continue;
            }
            changes.insert((cut, staff, post_barline));
        }
        let keys = context
            .key
            .iter()
            .flatten()
            .map(|row| (row.at.as_deref(), row.scope.as_deref(), false));
        let transpose = context
            .transpose
            .iter()
            .flatten()
            .map(|row| (row.at.as_deref(), Some(row.part.as_str()), true));
        for (at, scope, transpose) in keys.chain(transpose) {
            let cut = input.index().cut_in_measure(measure, at);
            if measure == 0 && cut.offset == Rational::ZERO {
                continue;
            }
            for part in &input.document.music.parts {
                for staff in part.staves.iter().filter_map(|staff| staff.id.as_deref()) {
                    if scope.is_some() && scope != part.id.as_deref() && scope != Some(staff) {
                        continue;
                    }
                    if transpose {
                        let at = WrittenPosition::from(cut);
                        let model = input.routes.ossias();
                        let before = model.signature_context(
                            staff,
                            at.with_side(CutSide::Left),
                            input.index(),
                        );
                        let after = model.signature_context(staff, at, input.index());
                        if before.key == after.key {
                            continue;
                        }
                    }
                    changes.insert((cut, staff, false));
                }
            }
        }
    }
    changes
}

pub(super) fn written_key_in_force(input: &Inputs<'_>) -> Values {
    let mut result = Vec::new();
    for row in signature_changes(input) {
        let (cut, staff, after_barline) = row;
        // The value once every row of the slot has taken effect: the opening
        // slot is read at the barline, every other slot at the main notes.
        let opening = cut.offset == Rational::ZERO && !after_barline;
        let at =
            WrittenPosition::from(cut).with_side(if opening { CutSide::At } else { CutSide::Main });
        let context = input
            .routes
            .ossias()
            .signature_context(staff, at, input.index());
        let key = crate::ossia::context_value(context);
        let name = signature_address(input, row);
        emit(
            &mut result,
            name,
            json!([
                {"measure_id": input.measure(cut.measure), "offset": cut.offset},
                key[1],
            ]),
        );
    }
    result
}

fn signature_address(
    input: &Inputs<'_>,
    (cut, staff, after_barline): Signature<'_>,
) -> DerivationAddress {
    let path = format!("/music/measures/{}", cut.measure);
    input.address_as(
        &path,
        Some(DerivationSubpart::Signature {
            staff: staff.into(),
            offset: cut.offset.to_string(),
            after_barline,
        }),
    )
}

/// A pitch that may have no spelling in the format: its step and octave, and the alteration.
fn written_shape(pitch: crate::Pitch) -> String {
    let note = format!("{}{}", pitch.letter(), pitch.octave());
    match pitch.alteration() {
        0 => note,
        by => format!("{note} altered by {by:+} semitones"),
    }
}

pub(crate) fn check_written_pitches(
    music: &Music,
    index: &Index,
    routes: &crate::RouteModel,
) -> crate::decode::Result<()> {
    let tablatures = Tablatures::new(music, index);
    if !music
        .measures
        .iter()
        .flat_map(|bar| bar.context.iter())
        .any(|context| {
            context
                .transpose
                .as_ref()
                .is_some_and(|rows| !rows.is_empty())
        })
    {
        return Ok(());
    }
    for (m, bar) in index.measures().iter().enumerate() {
        for voice in &bar.voices {
            for item in &voice.items {
                for head in &item.heads {
                    let at = head.position;
                    let on_tablature = tablatures.own(at.staff.expect("indexed staff")).is_some();
                    let Some(pitch) = head.pitch.filter(|_| !on_tablature) else {
                        continue;
                    };
                    let part = music.parts[at.part.unwrap()]
                        .id
                        .as_deref()
                        .unwrap_or_default();
                    let transpose = routes.ossias().transposition_at(part, cut_only(at));
                    if (transpose.diatonic, transpose.chromatic) == (0, 0) {
                        continue;
                    }
                    if !pitch.written(&transpose).valid_written() {
                        return Err(crate::Fault::new(
                            INVALID_PITCH_SPELLING, format!("{}/note", head.pointer),
                            format!(
                                "This pitch is written {} for the transposing part, and that is out of \
                                 range or needs more than a double accidental, in {}.",
                                written_shape(pitch.written(&transpose)),
                                index.describe(m)
                            ),
                        ));
                    }
                }
            }
        }
    }
    Ok(())
}
