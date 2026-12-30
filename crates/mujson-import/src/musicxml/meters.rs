//! The time signature of each measure where the parts have different ones.
//!
//! Such a score has common barlines. One of the signatures gives the length of the measures, and
//! a part with another one writes its notes in values of its own: three eighths of 6/8 fill the
//! beat that is a quarter of the 2/4 beside it. Writers of MusicXML give the notes of such a part
//! the durations of its own signature, but rests, backups and forwards the time that they take in
//! the score. So the written values decide, and the common signature is the one under which all
//! parts of every measure end together.
//!
//! A writer may also count on in the length of the measures before where all parts change their
//! signature one by one; then the rests, backups and forwards are converted to the new one.
use super::*;
use rounding::{near, raw_duration, written_duration};

#[derive(Default)]
pub(super) struct Meters {
    bars: BTreeMap<usize, Shared>,
    /// By source offset, the time that notes and movements of the cursor take, for the parts
    /// that `durations` names.
    durations: BTreeMap<usize, Rational>,
}

/// How a measure is read in which the durations of the source are not all the time they take.
struct Shared {
    meter: Meter,
    /// Per part, what its note values are multiplied by.
    scales: Vec<Rational>,
    /// What the rests and movements of the source, and the other distances in it, are multiplied by:
    /// not 1 where it counts in the length of another time signature than `meter`.
    conversion: Rational,
    /// Whether the source counts rests like notes here.
    whole: bool,
}

/// What a part has in force at the start of a measure.
struct Cell<'a, 'i> {
    content: Xml<'a, 'i>,
    divisions: u32,
    meter: Meter,
}

/// The measures under a time signature that can be the common one.
struct Fit<'a, 'i> {
    /// In how many measures the source counts rests and movements in this signature, and how many
    /// have its length.
    weight: (usize, usize),
    bars: Vec<Shared>,
    durations: BTreeMap<usize, Rational>,
    /// The first note whose duration is another than its written value gives.
    wrong: Option<Xml<'a, 'i>>,
    /// The time signature that the source counts the last measure in, and the measures that it does
    /// not count in the common one.
    counted: Meter,
    converted: Vec<(usize, Meter)>,
}

/// One reading of a measure.
#[derive(Default)]
struct Reading<'a, 'i> {
    /// The times that are not the durations of the source.
    durations: BTreeMap<usize, Rational>,
    wrong: Option<Xml<'a, 'i>>,
}

impl Meters {
    pub(super) fn read(
        parts: &[(Xml<'_, '_>, CellNodes<'_, '_>)],
        notices: &mut Vec<Diagnostic>,
    ) -> Result<Self> {
        let mut meters = Self::default();
        let rows: Option<Vec<_>> = parts.iter().map(|(_, cells)| in_force(cells)).collect();
        // A part without a time signature, or with a wrong one, is reported where it is read.
        let Some(rows) = rows else {
            return Ok(meters);
        };
        let staves: Vec<_> = parts.iter().map(|(_, cells)| staff_count(cells)).collect();
        let bars: Vec<Vec<_>> = (0..rows[0].len())
            .map(|bar| rows.iter().map(|part| &part[bar]).collect())
            .collect();
        let differ = |bar: &[&Cell<'_, '_>]| bar.iter().any(|part| part.meter != bar[0].meter);
        let mut counted = None;
        let mut first = 0;
        for run in bars.chunk_by(|a, b| a.iter().zip(b).all(|(a, b)| a.meter == b.meter)) {
            if differ(&run[0]) || counted.is_some() {
                counted = meters.share(first, run, &staves, counted, notices)?;
                if let Some(meter) = meters.common(first).filter(|_| differ(&run[0])) {
                    notices.push(xml::notice(
                        run[0][0].content,
                        COMMON_TIME_SIGNATURE_CHOSEN,
                        format!(
                            "From here the parts have different time signatures; {meter} is taken for the \
                             length of the measures"
                        ),
                    ));
                }
            }
            first += run.len();
        }
        Ok(meters)
    }

    /// Finds the common time signature of consecutive measures in which each part keeps its own.
    /// Of several, it is the one that the source counts more measures in, then the one that more
    /// measures fill, then the one of most staves, then the one of the first part.
    fn share(
        &mut self,
        first: usize,
        bars: &[Vec<&Cell<'_, '_>>],
        staves: &[usize],
        counted: Option<Meter>,
        notices: &mut Vec<Diagnostic>,
    ) -> Result<Option<Meter>> {
        let own: Vec<_> = bars[0].iter().map(|cell| &cell.meter).collect();
        let mut best = None;
        for (part, &meter) in own.iter().enumerate() {
            if own[..part].contains(&meter) {
                continue;
            }
            let Some(fit) = Fit::read(meter, bars, counted.as_ref()) else {
                continue;
            };
            let same = own.iter().zip(staves).filter(|(other, _)| **other == meter);
            let weight = (fit.weight, same.map(|(_, staves)| staves).sum::<usize>());
            if best.as_ref().is_none_or(|(old, _)| weight > *old) {
                best = Some((weight, fit));
            }
        }
        let Some((_, fit)) = best else {
            return Ok(None);
        };
        if let Some(note) = fit.wrong {
            return Err(at(
                note,
                INVALID_MUSICXML_DURATION,
                "This note has a different length from its written value, and the parts have \
                 different time signatures. Check the duration and time signature of this part",
            ));
        }
        for (bar, meter) in fit.converted {
            notices.push(xml::notice(
                bars[bar][0].content,
                COMMON_TIME_SIGNATURE_CHOSEN,
                format!(
                    "The file counts this measure in {meter}, the previous time signature. \
                     Converted the rests and the positions of the other signs"
                ),
            ));
        }
        self.bars.extend((first..).zip(fit.bars));
        self.durations.extend(fit.durations);
        Ok(Some(fit.counted))
    }

    pub(super) fn common(&self, bar: usize) -> Option<&Meter> {
        self.bars.get(&bar).map(|shared| &shared.meter)
    }

    pub(super) fn scale(&self, part: usize, bar: usize) -> Rational {
        let shared = self.bars.get(&bar);
        shared.map_or(Rational::ONE, |shared| shared.scales[part])
    }

    /// What a distance in the source, such as the offset of a direction, is multiplied by, and
    /// whether that is certain: notes and rests of this part can count in its own signature.
    pub(super) fn conversion(&self, part: usize, bar: usize) -> (Rational, bool) {
        self.bars.get(&bar).map_or((Rational::ONE, true), |shared| {
            let certain = !shared.whole || shared.scales[part] == shared.conversion;
            (shared.conversion, certain)
        })
    }

    /// The times by source offset, where the durations of this part are not the time they take.
    pub(super) fn durations(&self, part: usize, bar: usize) -> Option<&BTreeMap<usize, Rational>> {
        let shared = self.bars.get(&bar)?;
        let changed = shared.conversion != Rational::ONE || shared.scales[part] != Rational::ONE;
        changed.then_some(&self.durations)
    }
}

fn in_force<'a, 'i>(cells: &CellNodes<'a, 'i>) -> Option<Vec<Cell<'a, 'i>>> {
    let (mut divisions, mut meter) = (0, None);
    let cell = |&(_, content): &(Xml<'a, 'i>, Xml<'a, 'i>)| {
        let start = divisions;
        let mut time = None;
        for row in children(content, "attributes") {
            if let Some(raw) = value(row, "divisions") {
                divisions = raw.parse().ok()?;
            }
            time = time.or_else(|| child(row, "time"));
        }
        if let Some(time) = time {
            meter = Some(context::meter(time).ok()?);
        }
        Some(Cell {
            content,
            divisions: start,
            meter: meter.clone()?,
        })
    };
    cells.iter().map(cell).collect()
}

fn staff_count(cells: &CellNodes<'_, '_>) -> usize {
    let blocks = cells
        .iter()
        .flat_map(|&(_, content)| children(content, "attributes"));
    let counts = blocks.filter_map(|row| value(row, "staves")?.parse().ok());
    counts.max().unwrap_or(1)
}

impl<'a, 'i> Fit<'a, 'i> {
    fn read(common: &Meter, bars: &[Vec<&Cell<'a, 'i>>], before: Option<&Meter>) -> Option<Self> {
        let nominal = common.nominal_length()?;
        let scale = |cell: &&Cell<'_, '_>| nominal.checked_div(cell.meter.nominal_length()?).ok();
        let scales: Vec<_> = bars[0].iter().map(scale).collect::<Option<_>>()?;
        let mut fit = Self {
            weight: (0, 0),
            bars: Vec::new(),
            durations: BTreeMap::new(),
            wrong: None,
            counted: common.clone(),
            converted: Vec::new(),
        };
        // Signatures of one length need no conversion.
        let alike = scales.iter().all(|&scale| scale == Rational::ONE);
        let mut before = before.filter(|before| before.nominal_length() != Some(nominal));
        for (i, bar) in bars.iter().enumerate() {
            let (counted, whole, conversion, (length, reading)) = if alike && before.is_none() {
                let reading = (nominal, Reading::default());
                (common, false, Rational::ONE, reading)
            } else {
                let ways = [Some(common), before].into_iter().flatten();
                let ways = ways.flat_map(|counted| [(counted, false), (counted, true)]);
                let mut readings = ways.filter_map(|(counted, whole)| {
                    let conversion = nominal.checked_div(counted.nominal_length()?).ok()?;
                    let reading = length(bar, nominal, &scales, conversion, whole)?;
                    Some((counted, whole, conversion, reading))
                });
                // The first in which the durations of the notes are those of their written values.
                let first = readings.next()?;
                let sound =
                    |reading: &(_, _, _, (_, Reading<'_, '_>))| reading.3 .1.wrong.is_none();
                if sound(&first) {
                    first
                } else {
                    readings.find(sound).unwrap_or(first)
                }
            };
            if conversion == Rational::ONE {
                before = None;
            } else {
                fit.converted.push((i, counted.clone()));
            }
            fit.counted = counted.clone();
            fit.wrong = fit.wrong.or(reading.wrong);
            fit.weight.0 += usize::from(conversion == Rational::ONE && !whole);
            fit.weight.1 += usize::from(length == nominal);
            fit.durations.extend(reading.durations);
            fit.bars.push(Shared {
                meter: common.clone(),
                scales: scales.clone(),
                conversion,
                whole,
            });
        }
        Some(fit)
    }
}

/// The length of a measure in which all parts end together, and how it is read then.
fn length<'a, 'i>(
    bar: &[&Cell<'a, 'i>],
    nominal: Rational,
    scales: &[Rational],
    conversion: Rational,
    whole: bool,
) -> Option<(Rational, Reading<'a, 'i>)> {
    let mut reading = Reading::default();
    let mut ends = Vec::new();
    for (cell, &scale) in bar.iter().zip(scales) {
        ends.push(cell.extent(nominal, scale, conversion, whole, &mut reading)?);
    }
    let length = ends.iter().map(|&(end, _)| end).max()?;
    let together = ends.iter().all(|&(_, reach)| reach >= length);
    together.then_some((length, reading))
}

impl<'a, 'i> Cell<'a, 'i> {
    /// Where the notes and rests of the part end in a measure, and up to where it is filled: by
    /// every voice, when the times are not the durations of the source. With `whole`, the source
    /// counts rests like notes, and a backup by the durations of all before it leads to the start.
    fn extent(
        &self,
        nominal: Rational,
        scale: Rational,
        conversion: Rational,
        whole: bool,
        reading: &mut Reading<'a, 'i>,
    ) -> Option<(Rational, Rational)> {
        let mut divisions = self.divisions;
        let as_written = scale == Rational::ONE && conversion == Rational::ONE;
        let exact = if as_written {
            rounding::prove(self.content, divisions, Some(nominal), &mut Vec::new())
        } else {
            BTreeMap::new()
        };
        let (mut cursor, mut end) = (Rational::ZERO, Rational::ZERO);
        let (mut voice, mut voices) = (None, BTreeMap::new());
        // The sum of the durations as they are written.
        let mut sum = Rational::ZERO;
        let mut leader = Rational::ZERO;
        // The time that the written value of a note takes, and whether its duration is that of the
        // value in the signature of the part or in the one that the source counts in.
        let time_of = |row| written_duration(row)?.checked_mul(scale).ok();
        let agrees = |row, divisions| {
            let raw = raw_duration(row, divisions)?;
            let counted = time_of(row)?.checked_div(conversion).ok()?;
            let is = |time| near(raw, time, divisions, 1);
            Some(is(written_duration(row)?) || is(counted))
        };
        for row in elements(self.content) {
            let start = row.range().start;
            let raw = |divisions| {
                let exact = exact.get(&start).copied();
                exact.or_else(|| raw_duration(row, divisions))
            };
            let time = match row.tag_name().name() {
                "attributes" => {
                    if let Some(value) = value(row, "divisions") {
                        divisions = value.parse().ok()?;
                    }
                    continue;
                }
                "backup" => {
                    let raw = raw(divisions)?;
                    sum = sum.checked_sub(raw).ok()?;
                    let step = if whole && sum == Rational::ZERO {
                        cursor
                    } else {
                        raw.checked_mul(conversion).ok()?
                    };
                    cursor = cursor.checked_sub(step).ok()?;
                    voice = None;
                    step
                }
                "forward" => {
                    let raw = raw(divisions)?;
                    sum = sum.checked_add(raw).ok()?;
                    let step = raw.checked_mul(conversion).ok()?;
                    cursor = cursor.checked_add(step).ok()?;
                    step
                }
                "note" if child(row, "grace").is_some() => continue,
                "note" if child(row, "chord").is_some() => {
                    if !as_written && (!agrees(row, divisions)? || time_of(row)? != leader) {
                        reading.wrong.get_or_insert(row);
                    }
                    leader
                }
                "note" => {
                    let raw = raw(divisions)?;
                    let kind = child(row, "type");
                    leader = match child(row, "rest") {
                        None if as_written => raw,
                        None => {
                            if !agrees(row, divisions)? {
                                reading.wrong.get_or_insert(row);
                            }
                            time_of(row)?
                        }
                        Some(rest)
                            if rest.attribute("measure") != Some("yes") && kind.is_some() =>
                        {
                            let written = written_duration(row)?;
                            let time = written.checked_mul(scale).ok()?;
                            let counted = time.checked_div(conversion).ok()?;
                            let expected = if whole { written } else { counted };
                            if near(raw, expected, divisions, 1) {
                                time
                            } else if xml::hidden(row) {
                                raw.checked_mul(conversion).ok()?
                            } else {
                                return None;
                            }
                        }
                        Some(_) => raw.checked_mul(conversion).ok()?,
                    };
                    sum = sum.checked_add(raw).ok()?;
                    cursor = cursor.checked_add(leader).ok()?;
                    end = cursor.max(end);
                    voice = Some(value(row, "voice").unwrap_or("1"));
                    leader
                }
                _ => continue,
            };
            if cursor < Rational::ZERO {
                return None;
            }
            if let Some(voice) = voice {
                let reach: &mut Rational = voices.entry(voice).or_default();
                *reach = cursor.max(*reach);
            }
            if !as_written {
                reading.durations.insert(start, time);
            }
        }
        let reach = if as_written {
            voices.into_values().max()
        } else {
            voices.into_values().min()
        };
        Some((end, reach.unwrap_or(cursor)))
    }
}
