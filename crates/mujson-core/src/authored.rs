//! Admission for a program-built document. Field and record rules are shared
//! with the reader, without constructing a wire document or parsing JSON text.
use crate::decode::{self, Context, Result, Wire};
use crate::input::Source;
use crate::path::Path;
use crate::scalar::Rule;
use crate::schema::{Appearance, Document, Item, NamedRows};
use crate::{Read, Refusal, FORMAT_VERSION};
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
    let source = Source {
        authored_bytes: true,
        ..Source::default()
    };
    check_from(document, source, crate::MAX_DOCUMENT_BYTES)
}

fn check_from(
    mut document: Document,
    source: Source<'_>,
    budget: usize,
) -> std::result::Result<(Read, crate::interop::SourcePaths), Refusal> {
    check_tuplet_depth(&document)?;
    if document.compact_len() > budget {
        return Err(crate::input::too_long(budget).into());
    }
    // Preserve the reader's synthesized location if a hand-built name-keyed
    // table repeats a key.
    if duplicate_keys(&document) {
        let wire = serde_json::to_vec(&document)
            .map_err(|error| decode::invalid(&Path::default(), error.to_string()))?;
        return crate::admit(&wire, false, budget).map(|read| (read, Default::default()));
    }
    if document.format_version != FORMAT_VERSION {
        return Err(decode::other_version(document.format_version).into());
    }
    let mut ctx = Context::new(source);
    let root = Path::default();
    let music = root.field("music");
    let mut rules = Value::String(std::mem::take(&mut document.derivation_rules));
    let result = Rule::Rules.apply(&mut rules, &root.field("derivation_rules"), &mut ctx);
    ctx.attempt(result);
    document.derivation_rules = rules.as_str().unwrap().into();
    normalize_optional(&mut document.metadata, &root.field("metadata"), &mut ctx)?;
    if let Some(page_texts) = &mut document.page_texts {
        normalize_list(page_texts, &root.field("page_texts"), &mut ctx)?;
        if page_texts.is_empty() {
            document.page_texts = None;
        }
    }
    normalize_list(&mut document.music.parts, &music.field("parts"), &mut ctx)?;
    normalize_list(
        &mut document.music.measures,
        &music.field("measures"),
        &mut ctx,
    )?;
    normalize_optional(&mut document.music.spans, &music.field("spans"), &mut ctx)?;
    normalize_optional(&mut document.music.routes, &music.field("routes"), &mut ctx)?;
    if let Some(omissions) = &mut document.music.omissions {
        normalize_list(omissions, &music.field("omissions"), &mut ctx)?;
        if omissions.is_empty() {
            document.music.omissions = None;
        }
    }
    if let Some(appearance) = document.appearance.take() {
        let value = normalize_wire(&appearance, &root.field("appearance"), &mut ctx)?;
        match value {
            Some(Value::Object(fields)) if fields.is_empty() => {}
            Some(value) => {
                let fields = value.as_object().into_iter().flatten();
                ctx.appearance_order
                    .extend(fields.map(|(key, _)| key.clone()));
                document.appearance =
                    Some(from_wire::<Appearance>(value, &root.field("appearance"))?);
            }
            None => document.appearance = Some(appearance),
        }
    }
    normalize_optional(&mut document.lyrics, &root.field("lyrics"), &mut ctx)?;
    if ctx.refuses() {
        let file = serde_json::to_value(&document)
            .map_err(|error| decode::invalid(&Path::default(), error.to_string()))?;
        crate::partial::check(file, &mut ctx);
        return Err(ctx.refusal());
    }
    decode::finish_with_paths(document, ctx, budget)
}

fn normalize_list<T: Wire + Serialize>(
    rows: &mut [T],
    path: &Path,
    ctx: &mut Context<'_>,
) -> Result<()> {
    for (i, row) in rows.iter_mut().enumerate() {
        let path = path.entry(i);
        if let Some(wire) = normalize_wire(row, &path, ctx)? {
            *row = from_wire(wire, &path)?;
        }
    }
    Ok(())
}

fn normalize_optional<T: Wire + Serialize>(
    row: &mut Option<T>,
    path: &Path,
    ctx: &mut Context<'_>,
) -> Result<()> {
    if let Some(value) = row {
        let Some(mut wire) = normalize_wire(value, path, ctx)? else {
            return Ok(());
        };
        *row = if Rule::Empty.apply(&mut wire, path, ctx)? {
            None
        } else {
            Some(from_wire(wire, path)?)
        };
    }
    Ok(())
}

/// None when the record has errors, which are reported; it then stays as it was.
fn normalize_wire<T: Wire + Serialize>(
    record: &T,
    path: &Path,
    ctx: &mut Context<'_>,
) -> Result<Option<Value>> {
    let before = ctx.errors();
    let mut value =
        serde_json::to_value(record).map_err(|error| decode::invalid(path, error.to_string()))?;
    let result = T::process(&mut value, path, ctx);
    ctx.attempt(result);
    Ok((ctx.errors() == before).then_some(value))
}

fn from_wire<T: Wire>(wire: Value, path: &Path) -> Result<T> {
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
    fn check_leaf(value: &Value, path: &Path, depth: usize) -> Result<()> {
        if depth >= Source::MAX_DEPTH {
            return Err(crate::input::too_deep(path));
        }
        match value {
            Value::Object(fields) => {
                for (key, value) in fields {
                    check_leaf(value, &path.key(key.as_str()), depth + 1)?;
                }
            }
            Value::Array(values) => {
                for (i, value) in values.iter().enumerate() {
                    check_leaf(value, &path.entry(i), depth + 1)?;
                }
            }
            _ => {}
        }
        Ok(())
    }

    fn walk(rows: &[Item], path: &Path, depth: usize) -> Result<()> {
        for (i, row) in rows.iter().enumerate() {
            if depth >= Source::MAX_DEPTH {
                return Err(crate::input::too_deep(&path.entry(i)));
            }
            if let Item::Tuplet(tuplet) = row {
                walk(&tuplet.items, &path.entry(i).field("items"), depth + 2)?;
            } else if depth > Source::MAX_DEPTH - 16 {
                // All remaining record variants have fixed structural depth.
                let path = path.entry(i);
                let node = serde_json::to_value(row)
                    .map_err(|error| decode::invalid(&path, error.to_string()))?;
                check_leaf(&node, &path, depth)?;
            }
        }
        Ok(())
    }
    let measures = Path::default().field("music").field("measures");
    for (measure, bar) in document.music.measures.iter().enumerate() {
        for (voice, items) in bar.voices.iter().flat_map(|rows| &rows.0) {
            let path = measures.entry(measure).field("voices").key(voice.as_str());
            walk(items, &path, FIRST_ITEM_DEPTH)?;
        }
    }
    Ok(())
}
