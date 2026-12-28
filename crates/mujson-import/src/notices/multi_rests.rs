//! Compare source multiple-rest claims with the written rest runs before layout.
use crate::codes::*;
use mujson_core::{Diagnostic, Score, Severity};
use std::collections::{BTreeMap, BTreeSet};

pub(crate) struct Claim {
    pub(crate) part: usize,
    pub(crate) bar: usize,
    pub(crate) count: usize,
    pub(crate) location: (usize, usize),
}

pub(crate) fn report(score: &Score, claims: &[Claim], out: &mut Vec<Diagnostic>) {
    let active = claims
        .iter()
        .filter(|row| row.count >= 2)
        .map(|row| row.part)
        .collect::<BTreeSet<_>>();
    if active.is_empty() {
        return;
    }
    let part_count = score.document().music.parts.len();
    let system_breaks = BTreeSet::new();
    let full_score = (part_count > 1 && part_count == active.len())
        .then(|| score.multi_rest_groups(&(0..part_count).collect::<Vec<_>>(), &system_breaks));
    let local = active
        .into_iter()
        .map(|part| (part, score.multi_rest_groups(&[part], &system_breaks)))
        .collect::<BTreeMap<_, _>>();
    for row in claims {
        let Some(groups) = local.get(&row.part) else {
            continue;
        };
        if row.count < 2
            && !groups
                .range(..=row.bar)
                .next_back()
                .is_some_and(|(first, length)| row.bar < first + length)
        {
            continue;
        }
        if groups.get(&row.bar) != Some(&row.count)
            || full_score
                .as_ref()
                .is_some_and(|groups| groups.get(&row.bar) != Some(&row.count))
        {
            out.push(
                Diagnostic::new(
                    MUSICXML_MULTI_REST_SPLIT_LOSS,
                    Severity::Info,
                    "",
                    format!(
                        "The file asks for {} measures of rest starting at measure {}. MuJSON \
                         groups the rests differently",
                        row.count,
                        row.bar + 1
                    ),
                )
                .with_origin(mujson_core::DiagnosticOrigin::MusicXml)
                .with_location(row.location),
            );
        }
    }
}
