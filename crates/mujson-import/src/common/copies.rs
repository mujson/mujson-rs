//! Equal printed rows across a complete set of parts or staves.
use super::*;
pub(crate) fn same_barline(first: &Barline, second: &Barline) -> bool {
    first.at == second.at && first.style == second.style && first.marks == second.marks
}

pub(crate) fn common_copies<T>(
    scopes: &[&str],
    rows: &[T],
    scope: impl Fn(&T) -> Option<&str>,
    same: impl Fn(&T, &T) -> bool,
) -> Vec<Vec<usize>> {
    let part_names: BTreeSet<_> = scopes.iter().copied().collect();
    let mut groups = Vec::new();
    let mut matched = BTreeSet::new();
    for (first, row) in rows.iter().enumerate() {
        if matched.contains(&first) || scope(row).is_none_or(|name| !part_names.contains(name)) {
            continue;
        }
        let indexes: Vec<_> = rows
            .iter()
            .enumerate()
            .skip(first)
            .filter_map(|(index, candidate)| {
                scope(candidate)
                    .filter(|name| part_names.contains(name))
                    .filter(|_| same(row, candidate))
                    .map(|_| index)
            })
            .collect();
        let scopes = indexes
            .iter()
            .filter_map(|&index| scope(&rows[index]))
            .collect::<BTreeSet<_>>();
        if indexes.len() == scopes.len() && scopes == part_names {
            matched.extend(indexes.iter().copied());
            groups.push(indexes);
        }
    }
    groups
}

pub(crate) fn fold_groups<T>(
    rows: &mut Vec<T>,
    groups: Vec<Vec<usize>>,
    to_score: impl Fn(&mut T),
) -> BTreeSet<usize> {
    let mut removed = BTreeSet::new();
    for group in groups {
        to_score(&mut rows[group[0]]);
        removed.extend(group.into_iter().skip(1));
    }
    let mut index = 0;
    rows.retain(|_| {
        let keep = !removed.contains(&index);
        index += 1;
        keep
    });
    removed
}
