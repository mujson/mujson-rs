//! Spans written twice in the source: one of the two is kept (README, Conversion rules).
use super::*;

/// Merge every double into the first of the equal rows. Two different source IDs
/// keep both rows, which the format then refuses. Ties are paired by rules of
/// their own.
pub(super) fn merge(
    document: &mut Document,
    root: Xml<'_, '_>,
    names: &names::SourceNames<'_>,
    origins: &mut source::Origins,
    notices: &mut Vec<Diagnostic>,
) {
    // Rows that are equal as they stand hide those that are equal by their derived values.
    while merge_once(document, root, names, origins, notices) {}
}

/// Whether some rows were merged.
fn merge_once(
    document: &mut Document,
    root: Xml<'_, '_>,
    names: &names::SourceNames<'_>,
    origins: &mut source::Origins,
    notices: &mut Vec<Diagnostic>,
) -> bool {
    let found = notices.len();
    let mut doubles = BTreeMap::<_, Vec<_>>::new();
    for double in mujson_core::interop::doubled_spans(document) {
        doubles
            .entry(double.table)
            .or_default()
            .push((double.first, double.row));
    }
    if doubles.is_empty() {
        return false;
    }
    let ids: BTreeMap<_, _> = root
        .descendants()
        .filter_map(|node| Some((node.range().start, node.attribute("id")?)))
        .collect();
    let spans = document.music.spans.as_mut().expect("doubled spans");
    let mut renamed = BTreeMap::new();
    macro_rules! merge {
        ($($table:ident),+) => {$(
            if let (Some(doubles), Some(rows)) = (doubles.get(stringify!($table)), &mut spans.$table) {
                let path = concat!("/music/spans/", stringify!($table));
                let mut dropped = BTreeSet::new();
                for &(first, row) in doubles {
                    let source_id = |i: usize| {
                        let written = origins.offset(&format!("{path}/{i}"));
                        let written = written.and_then(|offset| ids.get(&offset).copied());
                        let name = rows[i].id.as_deref();
                        written.or(name.filter(|name| names.in_source(name))).map(str::to_owned)
                    };
                    let (kept, other) = (source_id(first), source_id(row));
                    let Some(source) = names.merged(kept.as_deref(), other.as_deref()) else {
                        continue;
                    };
                    let other = rows[row].id.take();
                    let name = source.map(str::to_owned);
                    let name = name.or_else(|| rows[first].id.clone()).or_else(|| other.clone());
                    // The styles of the two rows are equal: those of the first remain, or those
                    // of the other one when only that states them.
                    if let Some(id) = other {
                        renamed.insert(id, name.clone().filter(|_| rows[first].id.is_none()));
                    }
                    let old = std::mem::replace(&mut rows[first].id, name.clone());
                    if let Some(id) = old.filter(|id| Some(id) != name.as_ref()) {
                        renamed.insert(id, name);
                    }
                    dropped.insert(row);
                    let mut notice = xml::notice(
                        root,
                        SOURCE_REPAIRED,
                        concat!("Kept one copy of the repeated ", stringify!($table)),
                    );
                    notice.location = origins.location(&format!("{path}/{row}"), root);
                    notices.push(notice);
                }
                origins.retain_rows(path, rows.len(), (0..rows.len()).filter(|i| !dropped.contains(i)));
                let mut index = 0..;
                rows.retain(|_| !dropped.contains(&index.next().expect("row number")));
                for (i, row) in rows.iter().enumerate() {
                    if let Some(id) = &row.id {
                        origins.name_record(&format!("{path}/{i}"), id);
                    }
                }
            }
        )+};
    }
    merge!(
        arpeggio,
        glissando,
        hairpin,
        hammer_on,
        line,
        non_arpeggiate,
        octave_line,
        pedal,
        pull_off,
        slide,
        slur,
        tremolo,
        voice_leading
    );
    let merged = notices.len() > found;
    let Some(appearance) = &mut document.appearance else {
        return merged;
    };
    macro_rules! rename {
        ($($table:ident),+) => {$(
            if let Some(rows) = &mut appearance.$table {
                rows.retain_mut(|row| match renamed.get(&row.of) {
                    Some(Some(name)) => {
                        row.of.clone_from(name);
                        true
                    }
                    Some(None) => false,
                    None => true,
                });
            }
        )+};
    }
    rename!(display_staff, pedal, span, span_end);
    merged
}
