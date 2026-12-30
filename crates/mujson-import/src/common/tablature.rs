#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum Attack {
    Timed {
        value: &'static str,
        dots: u8,
        paired: bool,
    },
    Grace {
        dots: u8,
        after: bool,
        value: &'static str,
        slash: bool,
    },
}

/// A sounding head with the properties compared between two views.
pub(crate) struct Note<T, N> {
    pub(crate) attack: Attack,
    pub(crate) node: N,
    pub(crate) string: Option<u32>,
    pub(crate) midi: i32,
    pub(crate) cue: bool,
    pub(crate) time: T,
}

impl<T: Ord + Copy, N> Note<T, N> {
    fn onset(&self) -> (T, i32, bool) {
        (self.time, self.midi, self.cue)
    }
    fn key(&self) -> ((T, i32, bool), Attack) {
        (self.onset(), self.attack)
    }
}

/// Order each row once. For equal keys, source order breaks a tie only
/// after all the written string numbers have been paired.
pub(crate) fn order<T: Ord + Copy, N>(notes: &mut [Note<T, N>]) {
    notes.sort_by_key(Note::key)
}

enum Relation<N> {
    Same,
    Independent,
    Partial(N),
}

/// Even one common attack makes it unsafe to play both rows in full.
/// The first difference is on the tablature, or its last head if it ends early.
fn compare<T: Ord + Copy, N: Copy>(own: &[Note<T, N>], beside: &[Note<T, N>]) -> Relation<N> {
    use std::cmp::Ordering::*;
    let (mut i, mut j) = (0, 0);
    let mut shared = false;
    let mut first = None;
    while i < own.len() && j < beside.len() {
        // The same notes written plain and as a measured tremolo overlap
        // in sound even if none of their written values agree.
        shared |= own[i].onset() == beside[j].onset();
        match own[i].key().cmp(&beside[j].key()) {
            Equal => {
                shared = true;
                i += 1;
                j += 1;
                continue;
            }
            Less => {
                first.get_or_insert(own[i].node);
                i += 1;
            }
            Greater => {
                first.get_or_insert(own[i].node);
                j += 1;
            }
        }
    }
    if !shared {
        return Relation::Independent;
    }
    if i < own.len() || j < beside.len() {
        first.get_or_insert(own[i.min(own.len() - 1)].node);
    }
    first.map_or(Relation::Same, Relation::Partial)
}

type Pair<'a, T, N> = (&'a Note<T, N>, &'a Note<T, N>);

/// An independent row can sound alone. A partial match, or another
/// tablature of the same music, must never play the shared bars twice.
pub(crate) fn host<'a, K: Ord + Copy, T: Ord + Copy + 'a, N: Copy + 'a>(
    own: &[Note<T, N>],
    others: impl Iterator<Item = (K, bool, &'a [Note<T, N>])>,
    used: &mut std::collections::BTreeSet<K>,
) -> Result<Option<K>, N> {
    if own.is_empty() {
        return Ok(None);
    }
    let mut first = None;
    let mut host = None;
    for (id, tab, notes) in others {
        match compare(own, notes) {
            Relation::Independent => {}
            Relation::Partial(n) => {
                first.get_or_insert(n);
            }
            Relation::Same if tab || used.contains(&id) => return Err(own[0].node),
            Relation::Same => {
                host.get_or_insert(id);
            }
        }
    }
    if let Some(id) = host {
        used.insert(id);
        return Ok(Some(id));
    }
    if let Some(n) = first {
        return Err(n);
    }
    Ok(None)
}
pub(crate) const PARTIAL:&str="From here on the tablature and the staff beside it have different notes. Check which notes belong on both staves so they do not sound twice";

/// For two equal rows, reserve the specified strings before assigning
/// the remaining unisons. Report an actual conflict at the printed number.
pub(crate) fn pairs<'a, T: Ord + Copy, N: Copy>(
    own: &'a [Note<T, N>],
    beside: &'a [Note<T, N>],
) -> Vec<Pair<'a, T, N>> {
    let mut result = Vec::with_capacity(own.len());
    let mut start = 0;
    while start < own.len() {
        let n = own[start..].partition_point(|a| a.key() == own[start].key());
        let end = start + n;
        if n == 1 {
            result.push((&own[start], &beside[start]));
        } else {
            let mut slots = std::collections::BTreeMap::new();
            for (i, note) in own[start..end].iter().enumerate().rev() {
                slots.entry(note.string).or_insert_with(Vec::new).push(i);
            }
            let mut assignment = vec![None; n];
            let mut free = Vec::new();
            for note in &beside[start..end] {
                if let Some(i) = note
                    .string
                    .and_then(|s| slots.get_mut(&Some(s)))
                    .and_then(Vec::pop)
                {
                    assignment[i] = Some(note);
                } else {
                    free.push(note)
                }
            }
            let mut free = free.into_iter();
            for (a, b) in own[start..end].iter().zip(assignment) {
                result.push((a, b.or_else(|| free.next()).expect("same multiplicity")));
            }
        }
        start = end;
    }
    result
}

pub(crate) const LINE_COUNT: &str =
    "The line count differs from the number of tuned strings. Used one line for \
                     each string";

pub(crate) fn print_number(printed: bool, shown: bool) -> Option<bool> {
    (printed == shown).then_some(printed)
}
