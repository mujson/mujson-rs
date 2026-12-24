//! Places in a document while its records are read, and the lines of its text.
use crate::input::Fields;
use serde_json::value::RawValue;
use std::borrow::Cow;
use std::cmp::Ordering;
use std::collections::BTreeMap;
use std::fmt;
use std::sync::Arc;

/// A place in the document, from the root to a value. It becomes a JSON Pointer only where one is
/// reported or stored: a pointer repeats every key above the value, and a key can be long. A
/// pointer also does not tell an entry of a list from a field whose name is a number.
#[derive(Clone, Default)]
pub(crate) struct Path(Option<Arc<Node>>);

struct Node {
    parent: Path,
    step: Step,
    /// The fields of this record that the file has elsewhere.
    moved: Vec<Moved>,
}

/// A field that the reader has moved into a record, or the entries that it has added to the end
/// of a list there.
pub(crate) struct Moved {
    pub(crate) field: &'static str,
    /// The first of the added entries; none where the whole field was moved.
    pub(crate) from_entry: Option<usize>,
    /// The field as written.
    pub(crate) written: Path,
}

#[derive(Clone)]
pub(crate) enum Step {
    /// A field of a record.
    Field(&'static str),
    /// A key that the author chose, or that the record does not have.
    Key(Arc<str>),
    /// An entry of a list, from 0.
    Entry(usize),
}

impl Step {
    /// The step of a pointer, which does not tell an entry from a key that is a number.
    pub(crate) fn of(text: &str) -> Self {
        let number = text == "0"
            || matches!(text.as_bytes(), [b'1'..=b'9', rest @ ..] if rest.len() < 20 && rest.iter().all(u8::is_ascii_digit));
        match number.then(|| text.parse()) {
            Some(Ok(i)) => Self::Entry(i),
            _ => Self::Key(text.into()),
        }
    }

    /// The same step as [`Step::of`] gives.
    pub(crate) fn plain(&self) -> Self {
        match self {
            Self::Key(text) if text.starts_with(|c: char| c.is_ascii_digit()) => Self::of(text),
            _ => self.clone(),
        }
    }

    pub(crate) fn text(&self) -> Option<&str> {
        match self {
            Self::Field(text) => Some(text),
            Self::Key(text) => Some(text),
            Self::Entry(_) => None,
        }
    }
}

impl Path {
    fn node(parent: Self, step: Step, moved: Vec<Moved>) -> Self {
        Self(Some(Arc::new(Node {
            parent,
            step,
            moved,
        })))
    }

    pub(crate) fn field(&self, name: &'static str) -> Self {
        Self::node(self.clone(), Step::Field(name), Vec::new())
    }

    pub(crate) fn key(&self, name: impl Into<Arc<str>>) -> Self {
        Self::node(self.clone(), Step::Key(name.into()), Vec::new())
    }

    pub(crate) fn entry(&self, index: usize) -> Self {
        Self::node(self.clone(), Step::Entry(index), Vec::new())
    }

    /// The same record, some fields of which were moved.
    pub(crate) fn with_moved(&self, moved: Vec<Moved>) -> Self {
        match self.split() {
            Some((parent, step)) => Self::node(parent.clone(), step.clone(), moved),
            None => self.clone(),
        }
    }

    /// The place that holds this one, and the step from there.
    pub(crate) fn split(&self) -> Option<(&Self, &Step)> {
        self.0.as_deref().map(|node| (&node.parent, &node.step))
    }

    /// The place of the same value in the file as written.
    pub(crate) fn written(&self) -> Self {
        let Some((parent, step)) = self.split() else {
            return Self::default();
        };
        let moved = |record: &Self, field: &Step, entry: Option<usize>| {
            let rows = &record.0.as_deref()?.moved;
            let row = rows.iter().find(|row| {
                field.text() == Some(row.field) && row.from_entry.is_some() == entry.is_some()
            })?;
            match (row.from_entry, entry) {
                (Some(from), Some(i)) => Some(row.written.entry(i.checked_sub(from)?)),
                _ => Some(row.written.clone()),
            }
        };
        let added = match (step, parent.split()) {
            (Step::Entry(i), Some((record, field))) => moved(record, field, Some(*i)),
            _ => None,
        };
        added
            .or_else(|| moved(parent, step, None))
            .unwrap_or_else(|| Self::node(parent.written(), step.clone(), Vec::new()))
    }

    /// This place and those that hold it, up to the root.
    pub(crate) fn ancestors(&self) -> impl Iterator<Item = &Self> {
        std::iter::successors(Some(self), |path| path.split().map(|(parent, _)| parent))
    }

    /// The steps from the root.
    pub(crate) fn steps(&self) -> Vec<&Step> {
        let steps = self.ancestors().filter_map(Self::split);
        let mut steps: Vec<_> = steps.map(|(_, step)| step).collect();
        steps.reverse();
        steps
    }

    /// The position in its list.
    pub(crate) fn position(&self) -> Option<usize> {
        match self.split()?.1 {
            Step::Entry(i) => Some(*i),
            _ => None,
        }
    }

    /// Whether these fields lead here from the root.
    fn is(&self, fields: &[&str]) -> bool {
        match (self.split(), fields) {
            (None, []) => true,
            (Some((parent, step)), [rest @ .., last]) => {
                step.text() == Some(last) && parent.is(rest)
            }
            _ => false,
        }
    }

    /// The part that holds this place in `/music/parts`.
    pub(crate) fn part(&self) -> Option<usize> {
        let mut entries = self.ancestors().filter_map(|path| match path.split()? {
            (list, Step::Entry(i)) => Some((list, *i)),
            _ => None,
        });
        entries
            .find(|(list, _)| list.is(&["music", "parts"]))
            .map(|(_, part)| part)
    }

    /// The table of appearance of which this is a row.
    pub(crate) fn appearance_table(&self) -> Option<&str> {
        let (table, Step::Entry(_)) = self.split()? else {
            return None;
        };
        let (appearance, name) = table.split()?;
        name.text().filter(|_| appearance.is(&["appearance"]))
    }
}

/// The JSON Pointer.
impl fmt::Display for Path {
    fn fmt(&self, out: &mut fmt::Formatter<'_>) -> fmt::Result {
        let Some((parent, step)) = self.split() else {
            return Ok(());
        };
        write!(out, "{parent}/")?;
        match step {
            Step::Field(name) => out.write_str(name),
            Step::Entry(i) => write!(out, "{i}"),
            Step::Key(name) => {
                for piece in name.split_inclusive(['~', '/']) {
                    match piece.strip_suffix('~') {
                        Some(piece) => write!(out, "{piece}~0")?,
                        None => match piece.strip_suffix('/') {
                            Some(piece) => write!(out, "{piece}~1")?,
                            None => out.write_str(piece)?,
                        },
                    }
                }
                Ok(())
            }
        }
    }
}

impl fmt::Debug for Path {
    fn fmt(&self, out: &mut fmt::Formatter<'_>) -> fmt::Result {
        fmt::Debug::fmt(&self.to_string(), out)
    }
}

impl Ord for Step {
    fn cmp(&self, other: &Self) -> Ordering {
        match (self, other) {
            (Self::Entry(a), Self::Entry(b)) => a.cmp(b),
            (a, b) => compare(a.text(), b.text()),
        }
    }
}

/// The key of a pointer without its escapes.
pub(crate) fn unescaped(key: &str) -> Cow<'_, str> {
    if key.contains('~') {
        key.replace("~1", "/").replace("~0", "~").into()
    } else {
        key.into()
    }
}

/// Compares keys. The places below one key share its text, so equal long texts need no reading.
fn compare(a: Option<&str>, b: Option<&str>) -> Ordering {
    match (a, b) {
        (Some(a), Some(b)) if std::ptr::eq(a, b) => Ordering::Equal,
        _ => a.cmp(&b),
    }
}

/// From the last step up, where most places differ, so that a long key above is seldom compared.
impl Ord for Path {
    fn cmp(&self, other: &Self) -> Ordering {
        match (&self.0, &other.0) {
            (Some(a), Some(b)) if Arc::ptr_eq(a, b) => Ordering::Equal,
            (Some(a), Some(b)) => (a.step.cmp(&b.step)).then_with(|| a.parent.cmp(&b.parent)),
            (a, b) => a.is_some().cmp(&b.is_some()),
        }
    }
}

macro_rules! ordered {
    ($($type:ty),*) => {$(
        impl PartialOrd for $type {
            fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
                Some(self.cmp(other))
            }
        }
        impl PartialEq for $type {
            fn eq(&self, other: &Self) -> bool {
                self.cmp(other).is_eq()
            }
        }
        impl Eq for $type {}
    )*};
}
ordered!(Path, Step);

/// The place of a finding: a path while the records are read, a pointer in the later checks, which
/// have the places of the records from the index.
#[derive(Clone, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub(crate) enum Place {
    Path(Path),
    Pointer(String),
}

impl Place {
    /// The position in its list of a record.
    pub(crate) fn position(&self) -> Option<usize> {
        match self {
            Self::Path(path) => path.position(),
            Self::Pointer(pointer) => pointer.rsplit('/').next()?.parse().ok(),
        }
    }

    /// The measure that holds a record of a measure.
    pub(crate) fn measure(&self) -> Option<usize> {
        match self {
            Self::Path(path) => {
                let mut places = path.ancestors();
                let measures = ["music", "measures"];
                places
                    .find(|path| path.split().is_some_and(|(list, _)| list.is(&measures)))?
                    .position()
            }
            Self::Pointer(pointer) => {
                let path = pointer.strip_prefix("/music/measures/")?;
                path.split('/').next()?.parse().ok()
            }
        }
    }

    /// A field of the record at this place.
    pub(crate) fn field(&self, name: &'static str) -> Self {
        match self {
            Self::Path(path) => path.field(name).into(),
            Self::Pointer(pointer) => Self::Pointer(format!("{pointer}/{name}")),
        }
    }

    pub(crate) fn path(&self) -> Path {
        match self {
            Self::Path(path) => path.clone(),
            Self::Pointer(pointer) => {
                let keys = pointer.split('/').skip(1);
                keys.fold(Path::default(), |path, key| {
                    Path::node(path, Step::of(&unescaped(key)), Vec::new())
                })
            }
        }
    }

    /// About the length of the pointer.
    pub(crate) fn length(&self) -> usize {
        match self {
            Self::Path(path) => {
                let steps = path.ancestors().filter_map(Path::split);
                steps
                    .map(|(_, step)| 1 + step.text().map_or(4, str::len))
                    .sum()
            }
            Self::Pointer(pointer) => pointer.len(),
        }
    }

    /// The memory that the text of the place takes on its own.
    pub(crate) fn weight(&self) -> usize {
        match self {
            Self::Path(_) => 0,
            Self::Pointer(pointer) => pointer.len(),
        }
    }
}

impl fmt::Display for Place {
    fn fmt(&self, out: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Path(path) => path.fmt(out),
            Self::Pointer(pointer) => out.write_str(pointer),
        }
    }
}

macro_rules! place {
    ($($type:ty => $variant:ident $(.$own:ident)?),*) => {$(
        impl From<$type> for Place {
            fn from(place: $type) -> Self {
                Self::$variant(place $(.$own())?)
            }
        }
    )*};
}
place!(
    Path => Path,
    &Path => Path.clone,
    String => Pointer,
    &String => Pointer.clone,
    &str => Pointer.to_owned
);

/// Something about some places of a document. What the places share stands there once.
#[derive(Default)]
pub(crate) struct Tree<T> {
    pub(crate) here: T,
    pub(crate) within: BTreeMap<Step, Self>,
}

impl<T: Default> Tree<T> {
    pub(crate) fn at(&mut self, path: &Path) -> &mut Self {
        path.steps().into_iter().fold(self, |tree, step| {
            tree.within.entry(step.plain()).or_default()
        })
    }
}

/// Where the values had their places before the reader moved them.
#[derive(Default)]
pub(crate) struct OriginalPaths(Tree<Option<Path>>);

impl OriginalPaths {
    pub(crate) fn resolve(&self, pointer: &str) -> String {
        let mut tree = &self.0;
        let mut found = None;
        let mut rest = pointer;
        while let Some(key) = rest.strip_prefix('/').filter(|_| !tree.within.is_empty()) {
            let key = &key[..key.find('/').unwrap_or(key.len())];
            let Some(within) = tree.within.get(&Step::of(&unescaped(key))) else {
                break;
            };
            tree = within;
            rest = &rest[1 + key.len()..];
            found = tree.here.as_ref().map(|path| (path, rest)).or(found);
        }
        found.map_or_else(
            || pointer.to_owned(),
            |(path, rest)| format!("{path}{rest}"),
        )
    }

    pub(crate) fn resolve_with_fields(&self, fields: &Self, pointer: &str) -> String {
        fields.resolve(&self.resolve(pointer))
    }

    pub(crate) fn moved(&mut self, current: &Path, original: Path) {
        self.0.at(current).here = Some(original);
    }

    /// The original place of a value that is now here.
    fn original(&self, path: &Path) -> Path {
        let mut tree = Some(&self.0);
        let mut original = Path::default();
        for step in path.steps() {
            tree = tree.and_then(|tree| tree.within.get(&step.plain()));
            let moved = tree.and_then(|tree| tree.here.clone());
            original = moved.unwrap_or_else(|| Path::node(original, step.clone(), Vec::new()));
        }
        original
    }

    /// The entries of the list have another order: each is now where its number stands.
    pub(crate) fn reorder(&mut self, list: &Path, order: &[usize]) {
        let original = self.original(list);
        let tree = self.0.at(list);
        let mut before = std::mem::take(&mut tree.within);
        for (new, &old) in order.iter().enumerate() {
            let mut entry = before.remove(&Step::Entry(old)).unwrap_or_default();
            if new != old {
                entry.here.get_or_insert_with(|| original.entry(old));
            }
            if entry.here.is_some() || !entry.within.is_empty() {
                tree.within.insert(Step::Entry(new), entry);
            }
        }
    }
}

/// The offset in the file of the value at each place, or that of the record where the place leads
/// to nothing. Reads the parts of the file that lead to them.
pub(crate) fn offsets<'a>(
    text: &str,
    places: impl Iterator<Item = &'a Place>,
) -> Vec<Option<usize>> {
    let mut wanted = Tree::<Vec<usize>>::default();
    let mut found = Vec::new();
    for (i, place) in places.enumerate() {
        wanted.at(&place.path()).here.push(i);
        found.push(None);
    }
    if !found.is_empty() {
        if let Ok(raw) = serde_json::from_str::<&RawValue>(text) {
            visit(&wanted, text, raw.get(), &mut found);
        }
    }
    found
}

fn visit(wanted: &Tree<Vec<usize>>, text: &str, raw: &str, found: &mut [Option<usize>]) {
    fn all(wanted: &Tree<Vec<usize>>, offset: usize, found: &mut [Option<usize>]) {
        for &i in &wanted.here {
            found[i] = Some(offset);
        }
        let within = wanted.within.values();
        within.for_each(|within| all(within, offset, found));
    }
    all(
        wanted,
        raw.as_ptr() as usize - text.as_ptr() as usize,
        found,
    );
    if wanted.within.is_empty() {
        return;
    }
    let mut below = |step: Step, value: &RawValue| {
        if let Some(within) = wanted.within.get(&step) {
            visit(within, text, value.get(), found);
        }
    };
    if let Ok(Fields(fields)) = serde_json::from_str(raw) {
        let fields = fields.into_iter();
        fields.for_each(|(key, value)| below(Step::of(&key), value));
    } else if let Ok(items) = serde_json::from_str::<Vec<&RawValue>>(raw) {
        let items = items.into_iter().enumerate();
        items.for_each(|(i, value)| below(Step::Entry(i), value));
    }
}

/// The offsets at which the lines of a text begin.
pub(crate) struct Lines(Vec<usize>);

impl Lines {
    pub(crate) fn of(text: &[u8]) -> Self {
        let breaks = text.iter().enumerate().filter(|(_, &byte)| byte == b'\n');
        Self(
            std::iter::once(0)
                .chain(breaks.map(|(i, _)| i + 1))
                .collect(),
        )
    }

    /// The line and column of an offset, from 1. The column counts bytes.
    pub(crate) fn place(&self, offset: usize) -> (usize, usize) {
        let line = self.0.partition_point(|&start| start <= offset);
        (line, 1 + offset - self.0[line - 1])
    }

    /// The offset of a place that the JSON parser gives. Its columns count from 1 too, but 0 is
    /// the line break before the line.
    pub(crate) fn offset(&self, line: usize, column: usize) -> usize {
        let start = self
            .0
            .get(line.saturating_sub(1))
            .copied()
            .unwrap_or_default();
        (start + column).saturating_sub(1)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_path_is_written_as_a_pointer_and_keeps_its_steps() {
        let row = Path::default().field("music").field("parts").entry(3);
        let place = row.field("voices").key("a/b~c~").entry(0);
        assert_eq!(place.to_string(), "/music/parts/3/voices/a~1b~0c~0/0");
        assert_eq!((place.part(), row.part()), (Some(3), Some(3)));
        assert!(row.key("7") != row.entry(7) && row.key("id") == row.field("id"));
        assert_eq!(Path::default().to_string(), "");
        let style = Path::default().field("appearance").key("beam");
        assert_eq!(style.entry(1).appearance_table(), Some("beam"));
        assert_eq!(style.key("1").appearance_table(), None);
    }

    #[test]
    fn moved_fields_lead_to_where_they_are_written() {
        let chord = Path::default().field("voices").key("v").entry(2);
        let head = chord.field("chord").entry(0);
        let moved = |field, from_entry| Moved {
            field,
            from_entry,
            written: head.field(field),
        };
        let note = chord.with_moved(vec![moved("graces", None), moved("marks", Some(1))]);
        let written = |path: Path| path.written().to_string();
        assert_eq!(written(note.field("type")), "/voices/v/2/type");
        assert_eq!(
            written(note.field("graces").entry(3).field("type")),
            "/voices/v/2/chord/0/graces/3/type"
        );
        assert_eq!(written(note.field("marks").entry(0)), "/voices/v/2/marks/0");
        assert_eq!(
            written(note.field("marks").entry(2)),
            "/voices/v/2/chord/0/marks/1"
        );
    }

    #[test]
    fn original_places_follow_moves_and_share_their_keys() {
        let list = Path::default().field("voices").key("7/v").field("marks");
        let head = |i| Path::default().field("chord").key("7/v").entry(i);
        let mut paths = OriginalPaths::default();
        paths.moved(&list.entry(1), head(0));
        paths.moved(&list.entry(1).field("text"), head(5));
        assert_eq!(
            paths.resolve("/voices/7~1v/marks/1/a~1b"),
            "/chord/7~1v/0/a~1b"
        );
        paths.reorder(&list, &[2, 1, 0]);
        paths.reorder(&list, &[1, 0, 2]);
        let resolved = |i| paths.resolve(&format!("/voices/7~1v/marks/{i}/x"));
        assert_eq!(resolved(0), "/chord/7~1v/0/x");
        assert_eq!(resolved(1), "/voices/7~1v/marks/2/x");
        assert_eq!(resolved(2), "/voices/7~1v/marks/0/x");
        assert_eq!(resolved(3), "/voices/7~1v/marks/3/x");
        assert_eq!(
            paths.resolve("/voices/7~1v/marks/0/text/y"),
            "/chord/7~1v/5/y"
        );

        // However many values are moved, the text of a key above them is there once.
        let key: Arc<str> = "k".repeat(1000).into();
        let list = Path::default().key(key.clone());
        let mut paths = OriginalPaths::default();
        for i in 0..100 {
            paths.moved(&list.entry(i).field("staff"), list.entry(i).field("chord"));
        }
        let within = &paths.0.within;
        assert!(within
            .keys()
            .all(|step| std::ptr::eq(step.text().unwrap(), &*key)));
        let original = within.values().next().unwrap().within[&Step::Entry(7)].within
            [&Step::Field("staff")]
            .here
            .clone()
            .unwrap();
        assert!(std::ptr::eq(original.steps()[0].text().unwrap(), &*key));
    }

    #[test]
    fn places_count_from_one() {
        let lines = Lines::of(b"{\n\n}\n");
        assert_eq!(
            [0, 1, 2, 3, 5].map(|at| lines.place(at)),
            [(1, 1), (1, 2), (2, 1), (3, 1), (4, 1)]
        );
        assert_eq!(lines.place(lines.offset(3, 0)), (2, 1));
    }
}
