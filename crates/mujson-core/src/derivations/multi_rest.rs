use crate::routes::{BoundaryCause, SectionBoundary};
use crate::schema::{Item, MultiRestPolicy, OssiaSide, OssiaStyle};
use crate::{NoteKind, Rational, Score};
use std::collections::{BTreeMap, BTreeSet};

impl Score {
    /// Return the eligible multiple-measure rest runs for the selected parts.
    ///
    /// The part indices and system breaks are zero-based declaration and
    /// measure indices respectively. Every selected part must permit condensation
    /// under the part and global appearance policies. Each result maps a
    /// zero-based starting measure to its run length.
    pub fn multi_rest_groups(
        &self,
        part_indices: &[usize],
        system_breaks: &BTreeSet<usize>,
    ) -> BTreeMap<usize, usize> {
        let parts = &self.document().music.parts;
        if part_indices.is_empty() || part_indices.iter().any(|&index| index >= parts.len()) {
            return BTreeMap::new();
        }
        let input = super::Inputs::new(self);
        let selected: BTreeSet<_> = part_indices.iter().copied().collect();
        let allows_condensation = |index: usize| {
            input
                .part_property(
                    parts[index].id.as_deref(),
                    |row| row.multi_rest,
                    |row| row.multi_rest,
                )
                .unwrap_or_default()
                == MultiRestPolicy::Condense
        };
        if !selected.iter().copied().all(allows_condensation) {
            return BTreeMap::new();
        }
        groups(
            self,
            &input,
            &selected,
            &self.section_boundaries(),
            system_breaks,
        )
    }
}

fn groups(
    score: &Score,
    input: &super::Inputs<'_>,
    selected: &BTreeSet<usize>,
    boundaries: &BTreeSet<SectionBoundary>,
    system_breaks: &BTreeSet<usize>,
) -> BTreeMap<usize, usize> {
    let music = &score.document().music;
    let parts: Vec<_> = selected.iter().map(|&i| &music.parts[i]).collect();
    let part_ids: BTreeSet<_> = parts.iter().filter_map(|row| row.id.as_deref()).collect();
    // A tablature that shows another staff has no rests and counts with that staff.
    let mut regular_count = 0;
    let mut staves = BTreeMap::new();
    let mut shows = Vec::new();
    for staff in parts.iter().flat_map(|part| &part.staves) {
        let name = staff.id.as_deref();
        let tablature = staff.tablature.as_ref();
        if let Some(shown) = tablature.and_then(|tablature| tablature.shows.as_deref()) {
            shows.extend(name.map(|name| (name, shown)));
            continue;
        }
        staves.extend(name.map(|name| (name, regular_count)));
        regular_count += 1;
    }
    for (name, shown) in shows {
        staves.insert(name, staves[shown]);
    }
    let mut next_staff = regular_count;
    let mut starts = vec![0; music.measures.len() + 1];
    let mut ends = vec![0; starts.len()];
    for ossia in score.routes().ossias().groups() {
        if !selected.contains(&ossia.part) {
            continue;
        }
        let same_staff = ossia
            .id
            .as_deref()
            .and_then(|id| input.named_style::<OssiaStyle>(id))
            .is_some_and(|style| style.side == Some(OssiaSide::SameStaff));
        if same_staff {
            for member in &ossia.staves {
                if let Some((id, &host)) =
                    member.id.as_deref().zip(staves.get(member.host.as_str()))
                {
                    staves.insert(id, host);
                }
            }
        } else {
            // All members print throughout the shared range, including blank bars.
            let start = ossia.from.joined(score.index()).measure;
            let end = ossia.to.joined(score.index());
            let end = end.measure + usize::from(end.offset != Rational::ZERO);
            starts[start] += ossia.staves.len();
            ends[end] += ossia.staves.len();
            for member in &ossia.staves {
                if let Some(id) = member.id.as_deref() {
                    staves.insert(id, next_staff);
                }
                next_staff += 1;
            }
        }
    }
    let voices: BTreeMap<_, _> = parts
        .iter()
        .flat_map(|row| &row.voices)
        .filter(|row| staves.contains_key(row.staff.as_str()))
        .filter_map(|row| Some((row.id.as_deref()?, row.staff.as_str())))
        .collect();
    let applies = |scope: Option<&str>| {
        scope.is_none_or(|name| {
            part_ids.contains(name) || staves.contains_key(name) || voices.contains_key(name)
        })
    };
    let doc = &music.measures;
    let mut broken = vec![false; doc.len() + 1];
    let index = score.index().measures();
    let mut eligible = vec![true; doc.len()];
    for &measure in system_breaks {
        if let Some(break_here) = broken.get_mut(measure) {
            *break_here = true;
        }
    }
    // Barlines are read below, by their scope. All other boundaries lie
    // between measures.
    for boundary in boundaries
        .iter()
        .filter(|boundary| boundary.cause != BoundaryCause::Barline)
    {
        if let Some(break_here) = broken.get_mut(boundary.cut.measure) {
            *break_here = true;
        }
    }
    let mut printed = regular_count;
    for (bar, row) in doc.iter().enumerate() {
        printed = printed + starts[bar] - ends[bar];
        let clock = &index[bar];
        broken[bar] |= row.time.is_some();
        eligible[bar] &= clock.meter.nominal_length() == Some(clock.length);
        let mut covered = BTreeSet::new();
        for (voice, items) in row.voices.iter().flat_map(|rows| &rows.0) {
            let Some(&home) = voices.get(voice.as_str()) else {
                continue;
            };
            if let [Item::Note(note)] = items.as_slice() {
                if NoteKind::of(&note.note) == NoteKind::Rest
                    && note.marks.is_none()
                    && note.graces.is_none()
                    && note.tail_graces.is_none()
                    && clock
                        .voice(voice)
                        .is_some_and(|voice| voice.end == clock.length)
                {
                    if let Some(&staff) = staves.get(note.staff.as_deref().unwrap_or(home)) {
                        covered.insert(staff);
                        continue;
                    }
                }
            }
            eligible[bar] = false;
        }
        eligible[bar] &= printed == covered.len();
        for barline in row
            .barlines
            .iter()
            .flatten()
            .filter(|row| applies(row.scope.as_deref()))
        {
            let at = score
                .index()
                .local_position(bar, barline.at.as_deref(), crate::Cut::End)
                .expect("checked barline");
            let interior = at.offset != Rational::ZERO && at.offset != clock.length;
            let shown = barline.marks.is_some()
                || barline
                    .style
                    .is_some_and(|style| style != crate::schema::BarlineKind::Regular);
            if interior {
                eligible[bar] = false;
            } else if shown {
                broken[bar + usize::from(at.offset != Rational::ZERO)] = true;
            }
        }
        let mut context = |at: Option<&str>, clef| {
            if at.is_some() {
                eligible[bar] = false;
            } else {
                broken[bar] = true;
                if clef && bar > 0 {
                    broken[bar - 1] = true;
                }
            }
        };
        if let Some(rows) = &row.context {
            for clef in rows
                .clef
                .iter()
                .flatten()
                .filter(|row| staves.contains_key(row.staff.as_str()))
            {
                context(clef.at.as_deref(), true);
            }
            for key in rows
                .key
                .iter()
                .flatten()
                .filter(|row| applies(row.scope.as_deref()))
            {
                context(key.at.as_deref(), false);
            }
            if rows
                .time
                .iter()
                .flatten()
                .any(|row| applies(Some(&row.scope)))
            {
                context(None, false);
            }
            for at in rows
                .transpose
                .iter()
                .flatten()
                .filter(|row| part_ids.contains(row.part.as_str()))
                .map(|row| row.at.as_deref())
                .chain(
                    rows.label
                        .iter()
                        .flatten()
                        .filter(|row| part_ids.contains(row.part.as_str()))
                        .map(|row| row.at.as_deref()),
                )
            {
                context(at, false);
            }
        }
        if let Some(rows) = &row.directions {
            for at in rows
                .rehearsal
                .iter()
                .flatten()
                .map(|row| row.at.as_deref())
                .chain(rows.tempo.iter().flatten().map(|row| row.at.as_deref()))
                .chain(
                    rows.text
                        .iter()
                        .flatten()
                        .filter(|row| staves.contains_key(row.staff.as_str()))
                        .map(|row| row.at.as_deref()),
                )
            {
                if at.is_none() {
                    broken[bar] = true;
                } else {
                    eligible[bar] = false;
                }
            }
            if rows
                .dynamic
                .iter()
                .flatten()
                .any(|row| applies(row.scope.as_deref()))
                || rows
                    .harmony
                    .iter()
                    .flatten()
                    .any(|row| staves.contains_key(row.staff.as_str()))
                || rows
                    .figured_bass
                    .iter()
                    .flatten()
                    .any(|row| staves.contains_key(row.staff.as_str()))
            {
                eligible[bar] = false;
            }
        }
    }
    let mut runs = BTreeMap::new();
    let mut start = 0;
    while start < doc.len() {
        if !eligible[start] {
            start += 1;
            continue;
        }
        let mut end = start + 1;
        while end < doc.len() && eligible[end] && !broken[end] {
            end += 1;
        }
        if end > start + 1 {
            runs.insert(start, end - start);
        }
        start = end;
    }
    runs
}
