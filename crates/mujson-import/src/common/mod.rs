//! Rules shared by the two importers. Reader-specific traversal stays in each reader.
use crate::codes::*;
use crate::xml::{self, at, Result};
use mujson_core::schema::*;
use mujson_core::{Diagnostic, Rational};
use roxmltree::Node;
use std::collections::{BTreeMap, BTreeSet};

pub(crate) mod accidental;
pub(crate) mod copies;
pub(crate) mod doubles;
pub(crate) mod durations;
pub(crate) mod dynamics;
pub(crate) mod fingers;
pub(crate) mod heads;
pub(crate) mod names;
pub(crate) mod navigation;
pub(crate) mod notices;
pub(crate) mod pages;
pub(crate) mod percussion;
pub(crate) mod playback;
pub(crate) mod positions;
pub(crate) mod singing;
pub(crate) mod source;
pub(crate) mod words;

use names::measure_name;

pub(crate) use pages::page_texts;
pub(crate) use positions::{local, Position};
pub(crate) type Xml<'a, 'i> = Node<'a, 'i>;

pub(crate) const MAX_PARTS: usize = 256;
pub(crate) const MAX_MEASURES: usize = 16_384;
pub(crate) const MAX_NOTES: usize = 262_144;
pub(crate) const MAX_STAVES: u16 = 256;

pub(crate) fn push<T>(rows: &mut Option<Vec<T>>, row: T) {
    rows.get_or_insert_with(Vec::new).push(row);
}
pub(crate) mod tablature;
