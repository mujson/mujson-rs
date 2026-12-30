use super::*;
#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub(crate) struct Position {
    pub(crate) bar: usize,
    pub(crate) at: Rational,
}

impl Position {
    pub(crate) fn address(
        self,
        measures: &mut [Measure],
        names: &names::SourceNames<'_>,
    ) -> String {
        let id = measures[self.bar]
            .id
            .get_or_insert_with(|| measure_name(self.bar, names));
        if self.at == Rational::ZERO {
            id.clone()
        } else {
            format!("{id}@{}", self.at)
        }
    }
}

pub(crate) fn local(offset: Rational) -> Option<String> {
    (offset != Rational::ZERO).then(|| offset.to_string())
}

/// A caller normalizes the source label and supplies the absolute number if
/// known. The position of a short bar depends on the reading order, not the format.
pub(crate) struct BarNumber {
    pub short: bool,
    pub implicit: bool,
    pub unprinted: bool,
    pub number: Option<i64>,
    pub text: Option<String>,
    pub site: (usize, usize),
}

pub(crate) fn assign_measure_numbers(
    facts: Vec<BarNumber>,
    routes: Option<&Routes>,
    measures: &mut [Measure],
) -> Result<Vec<(usize, String)>> {
    let mut labels = Vec::new();
    let short = |i: usize| facts[i].short;
    let pairs = if (0..facts.len())
        .filter(|&index| short(index))
        .take(2)
        .count()
        == 2
    {
        mujson_core::interop::authored_short_measure_pairs(measures, routes).map_err(
            |diagnostic| crate::ImportError::from(mujson_core::Refusal::from(diagnostic)),
        )?
    } else {
        BTreeSet::new()
    };
    let left: BTreeSet<_> = pairs.iter().map(|&(left, _)| left).collect();
    let right: BTreeSet<_> = pairs.iter().map(|&(_, right)| right).collect();
    let mut numbering = mujson_core::interop::MeasureNumbering::default();
    for (index, (clock, row)) in facts.into_iter().zip(measures).enumerate() {
        let closing = left.contains(&index);
        let right_aligned = clock.short && !closing && (index == 0 || right.contains(&index));
        row.align = right_aligned.then_some(MeasureAlignment::Right);
        let mut text = clock.text;
        let unnumbered = clock.unprinted;
        row.numbered = (clock.implicit || unnumbered).then_some(false);
        if !unnumbered {
            if let Some(number) = clock.number {
                if number != numbering.predicted(row, None) {
                    if row.numbered.is_none()
                        && number == numbering.predicted(row, Some(right_aligned))
                    {
                        row.numbered = Some(right_aligned);
                    } else {
                        row.number_from = Some(i32::try_from(number).map_err(|_| {
                            xml::failure(
                                INVALID_MEASURE_NUMBER,
                                Some(clock.site),
                                "The new measure number is too large to write in MuJSON",
                            )
                        })?);
                    }
                }
            }
        }
        // The source prints the number of a measure that is not implicit, also if it is not counted.
        let counted = row.numbered.unwrap_or(!right_aligned);
        if !counted && !clock.implicit && !unnumbered && text.is_none() {
            if row.number_from.is_some() {
                row.numbered = Some(true);
            } else {
                text = Some("${auto}".into());
            }
        }
        numbering.advance(row);
        // Nothing is printed at an implicit measure, which is not counted.
        if let Some(text) = text.filter(|_| !clock.implicit) {
            labels.push((index, text));
        }
    }
    Ok(labels)
}
