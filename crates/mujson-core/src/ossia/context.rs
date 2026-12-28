use super::*;
use crate::{CutSide, WrittenPosition};
use serde_json::json;

/// The clef in force on an ossia staff.
#[derive(Clone, Debug, Serialize)]
pub struct OssiaClef {
    /// The clef.
    pub name: crate::schema::ClefKind,
    /// Octave shift of the clef (for example -1 for a treble clef with 8 below).
    pub octave: i8,
}

/// A written transposition: from written to sounding pitch.
#[derive(Clone, Debug, Default, Serialize)]
pub struct Transposition {
    /// Signed diatonic steps.
    pub diatonic: i16,
    /// Signed semitones.
    pub chromatic: i16,
    /// Whether the transposed staff prints no key signature.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub no_key_signature: bool,
}

impl Transposition {
    /// Canonical interval name for signed diatonic steps and semitones.
    pub fn interval_name(
        diatonic: i16,
        chromatic: i16,
    ) -> std::result::Result<String, &'static str> {
        let steps = diatonic.unsigned_abs();
        if steps > 70 {
            return Err("Unsupported interval degree");
        }
        let sign = if diatonic < 0 || diatonic == 0 && chromatic < 0 {
            -1
        } else {
            1
        };
        let adjustment =
            i32::from(chromatic) * sign - crate::Pitch::natural_semitones(steps as i16);
        let perfect = matches!(steps % 7, 0 | 3 | 4);
        let quality = match (adjustment, perfect) {
            (0, true) => "P".into(),
            (0, false) => "M".into(),
            (-1, false) => "m".into(),
            (n @ 1..=120, _) => "A".repeat(n as usize),
            (n @ -120..=-1, true) => "d".repeat((-n) as usize),
            (n @ -121..=-2, false) => "d".repeat((-n - 1) as usize),
            _ => return Err("Unsupported interval"),
        };
        Ok(format!(
            "{}{quality}{}",
            if sign < 0 { "-" } else { "+" },
            steps + 1
        ))
    }

    /// The shift in a traditional key signature's number of fifths.
    pub fn fifths_shift(diatonic: i16, chromatic: i16) -> i32 {
        i32::from(chromatic) * 7 - i32::from(diatonic) * 12
    }
}

/// The clef, key, meter and transposition in force on a staff at a point.
#[derive(Clone, Debug, Serialize)]
pub struct OssiaStaffContext {
    /// The clef, when one is in force.
    pub clef: Option<OssiaClef>,
    /// Written key in force. No row is distinct from an explicitly natural key.
    pub key: Option<Vec<String>>,
    /// The time signature in force, unless senza misura.
    pub meter: Option<String>,
    /// The transposition in force.
    pub transposition: Transposition,
}

type Changes<T> = BTreeMap<String, Vec<(WrittenPosition, T)>>;

#[derive(Debug, Default)]
pub(super) struct ContextTimeline {
    clefs: Changes<OssiaClef>,
    keys: Changes<Vec<String>>,
    transpose: Changes<Transposition>,
    parts: BTreeMap<String, String>,
    /// The ordinary staves that are tablatures, which have no written key.
    tablatures: BTreeSet<String>,
}

impl ContextTimeline {
    pub(super) fn build(music: &crate::schema::Music, index: &Index) -> Self {
        let mut context = Self::default();
        for part in &music.parts {
            let name = part.id.as_deref().unwrap_or_default();
            for staff in &part.staves {
                let Some(id) = staff.id.as_deref() else {
                    continue;
                };
                context.parts.insert(id.into(), name.into());
                if staff.tablature.is_some() {
                    context.tablatures.insert(id.into());
                }
            }
        }
        for (measure, bar) in music.measures.iter().enumerate() {
            let Some(changes) = &bar.context else {
                continue;
            };
            for clef in changes.clef.iter().flatten() {
                let cut = index.cut_in_measure(measure, clef.at.as_deref());
                let at = crate::canonical::clef_position(
                    cut.into(),
                    clef.at.as_deref(),
                    clef.after_graces,
                );
                context.clefs.entry(clef.staff.clone()).or_default().push((
                    at,
                    OssiaClef {
                        name: clef.name,
                        octave: clef.octave.unwrap_or_default(),
                    },
                ));
            }
            for key in changes.key.iter().flatten() {
                let cut = index.cut_in_measure(measure, key.at.as_deref());
                context
                    .keys
                    .entry(key.scope.clone().unwrap_or_default())
                    .or_default()
                    .push((WrittenPosition::at(measure, cut.offset), key.key.clone()));
            }
            for row in changes.transpose.iter().flatten() {
                let cut = index.cut_in_measure(measure, row.at.as_deref());
                let (diatonic, chromatic) =
                    crate::scalar::transpose_steps(&row.transpose).expect("validated interval");
                context
                    .transpose
                    .entry(row.part.clone())
                    .or_default()
                    .push((
                        WrittenPosition::at(measure, cut.offset),
                        Transposition {
                            diatonic,
                            chromatic,
                            no_key_signature: row.key_signature
                                == Some(crate::schema::KeySignaturePolicy::None),
                        },
                    ));
            }
        }
        context
    }
}

fn last<'a, T>(
    changes: &'a Changes<T>,
    name: &str,
    at: WrittenPosition,
) -> Option<&'a (WrittenPosition, T)> {
    let changes = changes.get(name)?;
    let count = changes.partition_point(|(cut, _)| *cut <= at);
    changes.get(count.checked_sub(1)?)
}

impl OssiaModel {
    pub(crate) fn transposition_at(&self, part: &str, at: WrittenPosition) -> Transposition {
        last(&self.context.transpose, part, at)
            .map(|(_, row)| row.clone())
            .unwrap_or_default()
    }

    pub(crate) fn staff_context(
        &self,
        staff: &str,
        at: WrittenPosition,
        index: &Index,
    ) -> Option<OssiaStaffContext> {
        let entry = &self.groups[self.group_for_staff(staff)?];
        let cut = RouteCut::from(at);
        let bar = index.measures().get(cut.measure)?;
        if cut.offset < crate::Rational::ZERO
            || cut.offset > bar.length
            || cut < entry.from
            || cut > entry.to
        {
            return None;
        }
        Some(self.signature_context(staff, at, index))
    }

    fn written_key_at(
        &self,
        staff: &str,
        part: &str,
        at: WrittenPosition,
        transposition: &Transposition,
    ) -> std::result::Result<Option<Vec<String>>, &'static str> {
        [
            last(&self.context.keys, "", at),
            last(&self.context.keys, part, at),
            last(&self.context.keys, staff, at),
        ]
        .into_iter()
        .flatten()
        .max_by_key(|(cut, _)| *cut)
        .map_or(Ok(None), |(_, key)| written_key(key, transposition))
    }

    pub(crate) fn check_written_keys(
        &self,
        index: &Index,
        music: &crate::schema::Music,
    ) -> crate::decode::Result<()> {
        if self.context.transpose.is_empty() {
            return Ok(());
        }
        let mut staves = BTreeMap::<_, Vec<_>>::new();
        for (staff, part) in &self.context.parts {
            if self.context.transpose.contains_key(part.as_str())
                && !self.context.tablatures.contains(staff)
            {
                staves
                    .entry(part.as_str())
                    .or_default()
                    .push(staff.as_str());
            }
        }
        for (measure, row) in music.measures.iter().enumerate() {
            let Some(context) = &row.context else {
                continue;
            };
            let keys = context
                .key
                .iter()
                .flatten()
                .map(|row| (row.at.as_deref(), row.scope.as_deref()))
                .enumerate();
            let transposes = context
                .transpose
                .iter()
                .flatten()
                .map(|row| (row.at.as_deref(), Some(row.part.as_str())))
                .enumerate();
            for (table, i, (at, scope)) in keys
                .map(|(i, row)| ("key", i, row))
                .chain(transposes.map(|(i, row)| ("transpose", i, row)))
            {
                let at = WrittenPosition::from(index.cut_in_measure(measure, at));
                for (&part, staves) in &staves {
                    let transposition = self.transposition_at(part, at);
                    if transposition.no_key_signature
                        || (transposition.diatonic, transposition.chromatic) == (0, 0)
                    {
                        continue;
                    }
                    for &staff in staves {
                        if scope.is_some() && scope != Some(part) && scope != Some(staff) {
                            continue;
                        }
                        if last(&self.context.clefs, staff, at).is_some_and(|(_, clef)| {
                            clef.name == crate::schema::ClefKind::Percussion
                        }) {
                            continue;
                        }
                        self.written_key_at(staff, part, at, &transposition).map_err(|code| {
                                crate::Fault::new(code, format!("/music/measures/{measure}/context/{table}/{i}"),
                                    "This key signature cannot be written for the transposition of the \
                                     part: it would need more than 7 accidentals, or it is not a major \
                                     or minor one.")
                            })?;
                    }
                }
            }
        }
        Ok(())
    }

    pub(crate) fn key_epoch(
        &self,
        staff: &str,
        at: WrittenPosition,
        index: &Index,
    ) -> crate::Rational {
        let host = self.playing_staff(staff);
        let part = self.context.parts.get(host).map_or("", String::as_str);
        let mut cuts: Vec<_> = ["", part, host]
            .into_iter()
            .filter_map(|scope| self.context.keys.get(scope))
            .flat_map(|changes| {
                let start = changes.partition_point(|(cut, _)| cut.measure < at.measure);
                changes[start..]
                    .iter()
                    .take_while(|(cut, _)| *cut <= at)
                    .map(|(cut, _)| *cut)
            })
            .collect();
        if let Some(changes) = self.context.transpose.get(part) {
            let start = changes.partition_point(|(cut, _)| cut.measure < at.measure);
            cuts.extend(
                changes[start..]
                    .iter()
                    .take_while(|(cut, _)| *cut <= at)
                    .map(|(cut, _)| *cut),
            );
        }
        cuts.sort_unstable();
        cuts.dedup();
        let mut prev = self
            .signature_context(
                staff,
                WrittenPosition::at(at.measure, crate::Rational::ZERO).with_side(CutSide::Left),
                index,
            )
            .key;
        let mut latest = crate::Rational::ZERO;
        for cut in cuts {
            let key = self.signature_context(staff, cut, index).key;
            if key.as_deref().unwrap_or(&[]) != prev.as_deref().unwrap_or(&[]) {
                latest = cut.offset;
            }
            prev = key;
        }
        latest
    }

    pub(crate) fn signature_context(
        &self,
        staff: &str,
        at: WrittenPosition,
        index: &Index,
    ) -> OssiaStaffContext {
        let host = self.playing_staff(staff);
        let part = self.context.parts.get(host).map_or("", String::as_str);
        let clef = last(&self.context.clefs, staff, at)
            .or_else(|| last(&self.context.clefs, host, at))
            .map(|(_, clef)| clef.clone());
        let transposition = self.transposition_at(part, at);
        let percussion = clef
            .as_ref()
            .is_some_and(|clef| clef.name == crate::schema::ClefKind::Percussion);
        let key = if percussion || self.context.tablatures.contains(host) {
            None
        } else {
            self.written_key_at(host, part, at, &transposition)
                .ok()
                .flatten()
        };
        let meter = index.measures()[at.measure].meter_on(index.rank(host));
        OssiaStaffContext {
            clef,
            key,
            meter: meter.nominal_length().map(|_| meter.to_string()),
            transposition,
        }
    }
}

/// The key-signature steps of a traditional key with `fifths` sharps (positive)
/// or flats (negative), for example `["F#", "C#"]` for 2; `None` beyond 14.
pub fn fifths_key(fifths: i32) -> Option<Vec<String>> {
    let count = fifths.unsigned_abs() as usize;
    if count > 14 {
        return None;
    }
    let order = if fifths >= 0 { "FCGDAEB" } else { "BEADGCF" };
    let alter = if fifths >= 0 { "#" } else { "b" };
    Some(
        order
            .chars()
            .take(count)
            .enumerate()
            .map(|(i, step)| {
                format!(
                    "{step}{}",
                    alter.repeat(if i < count.saturating_sub(7) { 2 } else { 1 })
                )
            })
            .collect(),
    )
}

fn written_key(
    key: &[String],
    transposition: &Transposition,
) -> std::result::Result<Option<Vec<String>>, &'static str> {
    if transposition.no_key_signature {
        return Ok(None);
    }
    if transposition.diatonic == 0 && transposition.chromatic == 0 {
        return Ok(Some(key.to_vec()));
    }
    let fifths = key
        .iter()
        .map(|pitch| crate::scalar::pitch_class(pitch).unwrap().1)
        .sum::<i32>();
    if fifths_key(fifths).as_deref() != Some(key) {
        return Err(UNSUPPORTED_NONTRADITIONAL_KEY_TRANSPOSITION);
    }
    fifths_key(
        fifths - Transposition::fifths_shift(transposition.diatonic, transposition.chromatic),
    )
    .map(Some)
    .ok_or(INVALID_KEY_SIGNATURE)
}

pub(crate) fn context_value(context: OssiaStaffContext) -> Value {
    // Match the structured signature values observed by the derivation index.
    let clef = context.clef.map(|clef| {
        let kind: String = clef
            .name
            .as_str()
            .split('_')
            .map(|word| {
                let mut letters = word.chars();
                letters.next().unwrap().to_uppercase().collect::<String>() + letters.as_str()
            })
            .collect();
        json!({"kind": kind, "octave_change": clef.octave})
    });
    let key = context.key.map(|key| {
        key.iter()
            .map(|pitch| {
                let (step, alteration) = crate::scalar::pitch_class(pitch).unwrap();
                json!([&"CDEFGAB"[step..step + 1], alteration])
            })
            .collect::<Vec<_>>()
    });
    json!([clef, key, context.meter, context.transposition])
}
