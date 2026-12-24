//! An error while the checks run. A file can have many thousands, and at most
//! [`crate::MAX_ERRORS`] are shown. What takes time or memory for each of them, which is the text
//! of its place, the line in the file and the search for a similar word, is therefore made for
//! those only, in [`Fault::select`].
use crate::budget::{Findings, Weight};
use crate::path::{offsets, Lines, Path, Place};
use crate::similar::Search;
use crate::{Diagnostic, Index, Refusal, Related, Severity, MAX_ERRORS};
use std::collections::BTreeSet;
use std::fmt;
use std::sync::Arc;

/// The memory for the pointers of a refusal, in bytes. A pointer has every key above its value, so
/// a hundred can be much longer than the file.
const MAX_POINTERS: usize = 1 << 20;

pub(crate) type Advice = Arc<dyn Fn(&Index, &mut Search) -> String + Send + Sync>;

#[derive(Clone)]
pub(crate) struct Fault {
    pub(crate) code: &'static str,
    pub(crate) place: Place,
    pub(crate) message: String,
    /// The end of the message, where making it takes a search.
    advice: Option<Advice>,
    pub(crate) related: Vec<(Place, String)>,
    /// The offsets in the file of the place and of the related ones, where the reader knows them.
    offsets: Vec<usize>,
}

impl Fault {
    pub(crate) fn new(
        code: &'static str,
        place: impl Into<Place>,
        message: impl Into<String>,
    ) -> Self {
        Self {
            code,
            place: place.into(),
            message: message.into(),
            advice: None,
            related: Vec::new(),
            offsets: Vec::new(),
        }
    }

    pub(crate) fn with_related(
        mut self,
        place: impl Into<Place>,
        message: impl Into<String>,
    ) -> Self {
        self.related.push((place.into(), message.into()));
        self
    }

    pub(crate) fn with_advice(
        mut self,
        advice: impl Fn(&Index, &mut Search) -> String + Send + Sync + 'static,
    ) -> Self {
        self.advice = Some(match self.advice {
            None => Arc::new(advice),
            Some(first) => Arc::new(move |index, search| {
                let first = first(index, search);
                first + &advice(index, search)
            }),
        });
        self
    }

    pub(crate) fn with_offsets(mut self, offsets: Vec<usize>) -> Self {
        self.offsets = offsets;
        self
    }

    pub(crate) fn places_mut(&mut self) -> impl Iterator<Item = &mut Place> {
        let related = self.related.iter_mut().map(|(place, _)| place);
        std::iter::once(&mut self.place).chain(related)
    }

    fn diagnostic(self, index: &Index, search: &mut Search) -> Diagnostic {
        let advice = self.advice.map(|advice| advice(index, search));
        let message = self.message + &advice.unwrap_or_default();
        let mut error =
            Diagnostic::new(self.code, Severity::Error, self.place.to_string(), message);
        let related = self.related.into_iter();
        error.related = related
            .map(|(place, message)| Related::new(place.to_string(), message))
            .collect();
        error
    }

    /// The refusal for these errors: in the order of the file, each once, as many as are shown.
    /// Without a text (a document built by a program) they stay in the order in which they were
    /// found.
    pub(crate) fn select(errors: Findings<Self>, text: &str, index: &Index) -> Refusal {
        let (mut errors, mut omitted) = errors.into_parts();
        let places = errors.iter().filter(|error| error.offsets.is_empty());
        let places = places.flat_map(|error| {
            let related = error.related.iter().map(|(place, _)| place);
            std::iter::once(&error.place).chain(related)
        });
        let mut found = offsets(text, places).into_iter();
        let offsets = errors.iter().map(|error| match error.offsets.as_slice() {
            [] => found.by_ref().take(1 + error.related.len()).collect(),
            known => known.iter().copied().map(Some).collect::<Vec<_>>(),
        });
        let offsets: Vec<_> = offsets.collect();
        let mut order: Vec<_> = (0..errors.len()).collect();
        order.sort_by_key(|&i| offsets[i][0]);
        let mut seen = BTreeSet::new();
        // The places of two objects under a repeated key are written alike.
        order.retain(|&i| {
            let Self {
                code,
                place,
                message,
                ..
            } = &errors[i];
            seen.insert((code, place, message, &offsets[i]))
        });

        let lines = Lines::of(text.as_bytes());
        let mut search = Search::default();
        let mut diagnostics = Vec::new();
        let mut pointers = 0;
        let found = order.len();
        for i in order {
            let blank = Self::new("", Path::default(), "");
            let error = std::mem::replace(&mut errors[i], blank).diagnostic(index, &mut search);
            let related = error.related.iter().map(|related| related.pointer.len());
            pointers += error.pointer.len() + related.sum::<usize>();
            if !diagnostics.is_empty() && pointers > MAX_POINTERS {
                break;
            }
            let mut error = error;
            let mut places = offsets[i].iter().map(|at| at.map(|at| lines.place(at)));
            error.location = places.next().flatten();
            for (related, place) in error.related.iter_mut().zip(places) {
                related.location = place;
            }
            diagnostics.push(error);
            if diagnostics.len() == MAX_ERRORS {
                break;
            }
        }
        omitted += found - diagnostics.len();
        Refusal {
            diagnostics,
            omitted,
        }
    }
}

/// A single error that is not one of a file.
impl From<Fault> for Diagnostic {
    fn from(fault: Fault) -> Self {
        fault.diagnostic(&Index::default(), &mut Search::default())
    }
}

impl From<Fault> for Refusal {
    fn from(fault: Fault) -> Self {
        Diagnostic::from(fault).into()
    }
}

impl Weight for Fault {
    fn weight(&self) -> usize {
        let related = self.related.iter().map(|(place, _)| place.weight());
        self.place.weight() + related.sum::<usize>()
    }
}

impl fmt::Debug for Fault {
    fn fmt(&self, out: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(out, "{} {} {}", self.code, self.place, self.message)
    }
}
