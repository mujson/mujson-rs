//! Bounds the accumulated findings before growing their storage.
use crate::codes::*;
use crate::{decode::Result, Diagnostic};

const MAX_FINDINGS: usize = 16_384;

#[derive(Debug)]
pub(crate) struct Findings<T> {
    rows: Vec<T>,
    exhausted: bool,
}

impl<T> Default for Findings<T> {
    fn default() -> Self {
        Self {
            rows: Vec::new(),
            exhausted: false,
        }
    }
}

impl<T> Findings<T> {
    pub(crate) fn push(&mut self, row: T) {
        if self.rows.len() < MAX_FINDINGS {
            self.rows.push(row);
        } else {
            self.exhausted = true;
        }
    }

    pub(crate) fn append(&mut self, other: Self) {
        for row in other.rows {
            self.push(row);
        }
        self.exhausted |= other.exhausted;
    }

    pub(crate) fn len(&self) -> usize {
        self.rows.len()
    }

    pub(crate) fn is_empty(&self) -> bool {
        self.rows.is_empty()
    }

    pub(crate) fn iter(&self) -> std::slice::Iter<'_, T> {
        self.rows.iter()
    }

    pub(crate) fn iter_mut(&mut self) -> std::slice::IterMut<'_, T> {
        self.rows.iter_mut()
    }

    pub(crate) fn finish(self) -> Result<Vec<T>> {
        if self.exhausted {
            Err(Diagnostic::error(
                RESOURCE_LIMIT,
                "",
                "Findings exceed configured capacity",
            ))
        } else {
            Ok(self.rows)
        }
    }
}
