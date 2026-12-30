use crate::{codes::*, xml};
use mujson_core::{Diagnostic, Score, Severity};
use roxmltree::Node;
use std::collections::{BTreeMap, BTreeSet};
pub(crate) type SourceLocation = (usize, usize);
#[derive(Clone, Copy)]
pub(crate) struct TieOrigin {
    pub location: SourceLocation,
    pub mixed_cue: Option<SourceLocation>,
}
pub(crate) fn measure_notice(
    index: usize,
    code: &'static str,
    message: impl Into<String>,
) -> Diagnostic {
    Diagnostic::new(
        code,
        Severity::Info,
        format!("/music/measures/{index}"),
        message,
    )
}

pub(crate) fn short_measures(score: &Score, out: &mut Vec<Diagnostic>) {
    let short = |bar: &mujson_core::interop::MeasureTiming<'_>| {
        bar.meter
            .nominal_length()
            .is_some_and(|nominal| bar.length < nominal)
    };
    let bars = mujson_core::interop::measure_timings(score);
    if !bars.iter().any(short) {
        return;
    }
    let pairs = mujson_core::interop::short_measure_pairs(score);
    let authored_routes = score.document().music.routes.is_some();
    let mut partnered = BTreeSet::new();
    for (left, right) in pairs {
        // The source advisory uses written navigation. A return inferred from
        // alternate lyric verses is absent from the source route.
        if authored_routes || right == left + 1 {
            partnered.extend([left, right]);
        }
    }
    let boundaries: BTreeSet<_> = mujson_core::interop::section_boundaries(score)
        .into_iter()
        .filter(|section| section.cut.offset == mujson_core::Rational::ZERO)
        .map(|section| section.cut.measure)
        .collect();
    // The import report uses the first affected measure for each section advisory.
    let mut unbalanced = false;
    let mut without_boundary = false;
    for (index, bar) in bars.iter().enumerate() {
        if !short(bar) {
            continue;
        }
        if !partnered.contains(&index) {
            if unbalanced {
                continue;
            }
            unbalanced = true;
            let mut notice = measure_notice(
                index,
                SECTION_SPLIT_UNBALANCED,
                "This measure is short and no adjoining measure completes it in playing order. \
                 Kept its length",
            );
            notice.severity = Severity::Warning;
            out.push(notice);
        } else if !without_boundary
            && !boundaries.contains(&index)
            && !boundaries.contains(&(index + 1))
        {
            without_boundary = true;
            out.push(measure_notice(
                index,
                SECTION_SPLIT_WITHOUT_BOUNDARY,
                "Two short measures make a full measure in playing order. Neither end of this \
                 short measure has a section boundary",
            ));
        }
    }
    let written = &score.document().music.measures;
    if let ([first, .., last], [first_row, .., last_row]) = (bars.as_slice(), written.as_slice()) {
        let complement = first.length.checked_add(last.length).ok();
        if !unbalanced
            && short(first)
            && short(last)
            && first_row.align == Some(mujson_core::schema::MeasureAlignment::Right)
            && last_row.align != Some(mujson_core::schema::MeasureAlignment::Right)
            && complement != first.meter.nominal_length()
            && complement != last.meter.nominal_length()
        {
            let mut notice = measure_notice(
                bars.len() - 1,
                SECTION_SPLIT_UNBALANCED,
                "The last short measure and the pickup together do not fill one bar in the \
                 written meter",
            );
            notice.severity = Severity::Warning;
            out.push(notice);
        }
    }
}
pub(crate) const REPORT_LIMIT: usize = 32;
/// Keep the first locations for each code and count the rest.
pub(crate) fn shorten(root: Node<'_, '_>, notices: &mut Vec<Diagnostic>) {
    let mut counts = BTreeMap::new();
    notices.retain(|notice| {
        let count = counts.entry(notice.code).or_insert(0);
        *count += 1;
        *count <= REPORT_LIMIT
    });
    for (code, count) in counts {
        if count > REPORT_LIMIT {
            notices.push(xml::notice(
                root,
                code,
                format!(
                    "{} more occurrences of {code} ({count} in all)",
                    count - REPORT_LIMIT
                ),
            ));
        }
    }
}
