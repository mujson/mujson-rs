//! Admission for a program-built document. Field and record rules are shared
//! with the reader, without constructing a wire document or parsing JSON text.
use crate::codes::*;
use crate::decode::{self, Context, Result, Wire};
use crate::input::{child, Source};
use crate::scalar::Rule;
use crate::schema::{Appearance, Document, Item, NamedRows};
use crate::{Diagnostic, Read, Refusal, FORMAT_VERSION};
use serde::Serialize;
use serde_json::Value;
use std::collections::BTreeSet;

pub(crate) fn check(document: Document, budget: usize) -> std::result::Result<Read, Refusal> {
    check_with_paths(document, budget).map(|(read, _)| read)
}

pub(crate) fn check_with_paths(
    document: Document,
    budget: usize,
) -> std::result::Result<(Read, crate::interop::SourcePaths), Refusal> {
    check_from(document, Source::default(), budget)
}

/// The same with the notices about what the canonical form writes otherwise.
pub(crate) fn check_with_rewritings(
    document: Document,
) -> std::result::Result<(Read, crate::interop::SourcePaths), Refusal> {
    let mut source = Source::default();
    source.authored_bytes = true;
    check_from(document, source, crate::MAX_DOCUMENT_BYTES)
}

fn check_from(
    mut document: Document,
    source: Source<'_>,
    budget: usize,
) -> std::result::Result<(Read, crate::interop::SourcePaths), Refusal> {
    check_tuplet_depth(&document)?;
    if document.compact_len() > budget {
        return Err(
            Diagnostic::error(RESOURCE_LIMIT, "", "Document exceeds the byte budget").into(),
        );
    }
    // Preserve the reader's synthesized location if a hand-built name-keyed
    // table repeats a key.
    if duplicate_keys(&document) {
        let wire = serde_json::to_vec(&document)
            .map_err(|error| decode::invalid("", error.to_string()))?;
        return crate::admit(&wire, false, budget).map(|read| (read, Default::default()));
    }
    if document.format_version != FORMAT_VERSION {
        return Err(Diagnostic::error(
            UNSUPPORTED_VERSION,
            "/format_version",
            format!("Unsupported format version {}", document.format_version),
        )
        .into());
    }
    let mut ctx = Context::new(source);
    let mut rules = Value::String(std::mem::take(&mut document.derivation_rules));
    Rule::Rules.apply(&mut rules, "/derivation_rules", &mut ctx)?;
    document.derivation_rules = rules.as_str().unwrap().into();
    normalize_optional(&mut document.metadata, "/metadata", &mut ctx)?;
    if let Some(page_texts) = &mut document.page_texts {
        normalize_list(page_texts, "/page_texts", &mut ctx)?;
        if page_texts.is_empty() {
            document.page_texts = None;
        }
    }
    normalize_list(&mut document.music.parts, "/music/parts", &mut ctx)?;
    normalize_list(&mut document.music.measures, "/music/measures", &mut ctx)?;
    normalize_optional(&mut document.music.spans, "/music/spans", &mut ctx)?;
    normalize_optional(&mut document.music.routes, "/music/routes", &mut ctx)?;
    if let Some(omissions) = &mut document.music.omissions {
        normalize_list(omissions, "/music/omissions", &mut ctx)?;
        if omissions.is_empty() {
            document.music.omissions = None;
        }
    }
    if let Some(appearance) = document.appearance.take() {
        let value = normalize_wire(&appearance, "/appearance", &mut ctx)?;
        if let Some(fields) = value.as_object().filter(|fields| !fields.is_empty()) {
            ctx.appearance_order.extend(fields.keys().cloned());
            document.appearance = Some(from_wire::<Appearance>(value, "/appearance")?);
        }
    }
    normalize_optional(&mut document.lyrics, "/lyrics", &mut ctx)?;
    decode::finish_with_paths(document, ctx, budget)
}

fn normalize_list<T: Wire + Serialize>(
    rows: &mut [T],
    path: &str,
    ctx: &mut Context<'_>,
) -> Result<()> {
    for (i, row) in rows.iter_mut().enumerate() {
        let path = child(path, i);
        *row = from_wire(normalize_wire(row, &path, ctx)?, &path)?;
    }
    Ok(())
}

fn normalize_optional<T: Wire + Serialize>(
    row: &mut Option<T>,
    path: &str,
    ctx: &mut Context<'_>,
) -> Result<()> {
    if let Some(value) = row {
        let mut wire = normalize_wire(value, path, ctx)?;
        *row = if Rule::Empty.apply(&mut wire, path, ctx)? {
            None
        } else {
            Some(from_wire(wire, path)?)
        };
    }
    Ok(())
}

fn normalize_wire<T: Wire + Serialize>(
    record: &T,
    path: &str,
    ctx: &mut Context<'_>,
) -> Result<Value> {
    let mut value =
        serde_json::to_value(record).map_err(|error| decode::invalid(path, error.to_string()))?;
    T::process(&mut value, path, ctx).map_err(|error| ctx.source_error(error))?;
    Ok(value)
}

fn from_wire<T: Wire>(wire: Value, path: &str) -> Result<T> {
    serde_json::from_value(wire).map_err(|error| decode::invalid(path, error.to_string()))
}

fn duplicate_keys(document: &Document) -> bool {
    fn duplicate<T>(rows: &NamedRows<T>) -> bool {
        let mut names = BTreeSet::new();
        !rows.0.iter().all(|(name, _)| names.insert(name))
    }
    document.lyrics.as_ref().is_some_and(duplicate)
        || document
            .music
            .measures
            .iter()
            .any(|bar| bar.voices.as_ref().is_some_and(duplicate))
}

fn check_tuplet_depth(document: &Document) -> Result<()> {
    const FIRST_ITEM_DEPTH: usize = 6;
    fn check_leaf(value: &Value, path: &str, depth: usize) -> Result<()> {
        if depth >= Source::MAX_DEPTH {
            return Err(depth_error(path));
        }
        match value {
            Value::Object(fields) => {
                for (key, value) in fields {
                    check_leaf(value, &child(path, key), depth + 1)?;
                }
            }
            Value::Array(values) => {
                for (i, value) in values.iter().enumerate() {
                    check_leaf(value, &child(path, i), depth + 1)?;
                }
            }
            _ => {}
        }
        Ok(())
    }

    fn depth_error(path: &str) -> Diagnostic {
        Diagnostic::error(
            RESOURCE_LIMIT,
            path,
            "JSON nesting exceeds the reading budget",
        )
    }

    fn walk(rows: &[Item], path: &str, depth: usize) -> Result<()> {
        for (i, row) in rows.iter().enumerate() {
            if depth >= Source::MAX_DEPTH {
                return Err(depth_error(&child(path, i)));
            }
            if let Item::Tuplet(tuplet) = row {
                walk(&tuplet.items, &child(&child(path, i), "items"), depth + 2)?;
            } else if depth > Source::MAX_DEPTH - 16 {
                // All remaining record variants have fixed structural depth.
                let path = child(path, i);
                let node = serde_json::to_value(row)
                    .map_err(|error| decode::invalid(&path, error.to_string()))?;
                check_leaf(&node, &path, depth)?;
            }
        }
        Ok(())
    }
    for (measure, bar) in document.music.measures.iter().enumerate() {
        for (voice, items) in bar.voices.iter().flat_map(|rows| &rows.0) {
            let path = child(&format!("/music/measures/{measure}/voices"), voice);
            walk(items, &path, FIRST_ITEM_DEPTH)?;
        }
    }
    Ok(())
}
