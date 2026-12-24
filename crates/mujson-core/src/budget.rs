//! Bounds the accumulated findings before growing their storage.
use crate::codes::*;
use crate::routes::Warning;
use crate::{decode::Result, Fault, Notice};

const MAX_FINDINGS: usize = 16_384;
/// The memory for the pointers and names of the findings, in bytes. In a file with common names,
/// those of all findings together take less than a hundredth.
const MAX_WEIGHT: usize = 256 << 20;

/// The memory that a finding takes with its pointers.
pub(crate) trait Weight {
    fn weight(&self) -> usize;
}

impl Weight for Notice {
    fn weight(&self) -> usize {
        let related = self.related.iter().map(|related| related.pointer.len());
        let names = [&self.measure, &self.event].into_iter().flatten();
        self.pointer.len() + related.sum::<usize>() + names.map(String::len).sum::<usize>()
    }
}

impl Weight for Warning {
    fn weight(&self) -> usize {
        let related = self.related.iter().map(|related| related.pointer.len());
        self.pointer.len() + related.sum::<usize>() + self.event.as_ref().map_or(0, String::len)
    }
}

/// A place and a text that become a notice.
impl Weight for (String, String) {
    fn weight(&self) -> usize {
        self.0.len()
    }
}

#[derive(Debug)]
pub(crate) struct Findings<T> {
    rows: Vec<T>,
    weight: usize,
    /// The findings beyond the capacity, which are only counted.
    dropped: usize,
}

impl<T> Default for Findings<T> {
    fn default() -> Self {
        Self {
            rows: Vec::new(),
            weight: 0,
            dropped: 0,
        }
    }
}

impl<T: Weight> Findings<T> {
    pub(crate) fn push(&mut self, row: T) {
        self.push_with(row.weight(), || row);
    }

    /// Makes the finding only when there is room for it.
    pub(crate) fn push_with(&mut self, weight: usize, row: impl FnOnce() -> T) {
        let room = self.rows.len() < MAX_FINDINGS && self.weight + weight <= MAX_WEIGHT;
        if room || self.rows.is_empty() {
            self.weight += weight;
            self.rows.push(row());
        } else {
            self.dropped += 1;
        }
    }

    pub(crate) fn append(&mut self, other: Self) {
        for row in other.rows {
            self.push(row);
        }
        self.dropped += other.dropped;
    }

    pub(crate) fn len(&self) -> usize {
        self.rows.len()
    }

    pub(crate) fn is_empty(&self) -> bool {
        self.rows.is_empty()
    }

    /// The number of findings, those beyond the capacity included.
    pub(crate) fn found(&self) -> usize {
        self.rows.len() + self.dropped
    }

    /// Whether no finding was dropped.
    pub(crate) fn complete(&self) -> bool {
        self.dropped == 0
    }

    /// The findings that were kept, and the number of the others.
    pub(crate) fn into_parts(self) -> (Vec<T>, usize) {
        (self.rows, self.dropped)
    }

    pub(crate) fn iter(&self) -> std::slice::Iter<'_, T> {
        self.rows.iter()
    }

    pub(crate) fn iter_mut(&mut self) -> std::slice::IterMut<'_, T> {
        self.rows.iter_mut()
    }

    pub(crate) fn finish(self) -> Result<Vec<T>> {
        if self.dropped > 0 {
            Err(Fault::new(
                RESOURCE_LIMIT,
                crate::path::Path::default(),
                format!("The checker has more notices about this file than it can hold: at most {MAX_FINDINGS}, with pointers and names of {MAX_WEIGHT} bytes together."),
            ))
        } else {
            Ok(self.rows)
        }
    }
}
