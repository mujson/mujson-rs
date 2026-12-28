//! The time signatures that the measures write, and the rows of `appearance.time_form` about them
//! (presentation, Section 5.1).
use crate::derivations::Inputs;
use crate::schema::{Measure, TimeFormStyle};
use crate::{Document, Index, RecordKind};

/// A time signature that a measure writes.
pub(crate) struct TimeSignature<'a> {
    /// The scopes in which a row of `time_form` is about it, from the narrowest.
    pub(crate) scopes: Vec<Option<&'a str>>,
    pub(crate) time: &'a str,
}

/// A part or staff and what is wider, up to the whole score.
pub(crate) fn wider<'a>(
    document: &'a Document,
    index: &Index,
    scope: Option<&'a str>,
) -> Vec<Option<&'a str>> {
    let mut scopes = vec![scope];
    if let Some(name) = scope.and_then(|scope| index.name(scope)) {
        if name.kind != RecordKind::Part {
            let part = name
                .part
                .and_then(|i| document.music.parts[i].id.as_deref());
            scopes.extend(part.map(Some));
        }
        scopes.push(None);
    }
    scopes
}

/// The time signature that a measure writes for the first of these scopes, or else for the next
/// one that has one there.
pub(crate) fn written<'a>(
    measure: &'a Measure,
    mut scopes: Vec<Option<&'a str>>,
) -> Option<TimeSignature<'a>> {
    let rows = || {
        let rows = measure.context.iter();
        rows.flat_map(|context| context.time.iter().flatten())
    };
    let time = |scope: Option<&str>| match scope {
        Some(scope) => rows().find(|row| row.scope == scope).map(|row| &*row.time),
        None => measure.time.as_deref(),
    };
    let (i, time) = (scopes.iter().enumerate()).find_map(|(i, &scope)| Some((i, time(scope)?)))?;
    scopes.truncate(i + 1);
    Some(TimeSignature { scopes, time })
}

impl TimeSignature<'_> {
    /// The rows about it, of which the first that writes a field gives it.
    pub(crate) fn rows<'a>(
        &self,
        input: &Inputs<'a>,
        of: Option<&str>,
    ) -> Vec<(usize, &'a TimeFormStyle)> {
        let rows = of.into_iter().flat_map(|of| input.named_styles(of));
        let rows: Vec<(_, &TimeFormStyle)> = rows.collect();
        let row = |scope: &Option<&str>| {
            let mut rows = rows.iter().copied();
            rows.find(|(_, row)| row.scope.as_deref() == *scope)
        };
        self.scopes.iter().filter_map(row).collect()
    }
}
