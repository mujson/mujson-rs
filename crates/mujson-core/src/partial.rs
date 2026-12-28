//! What is still checked in a score with errors.
//!
//! [`crate::decode`] describes the stages. After an error in the first two, this module checks
//! the names and the lengths of the voices in the parts of the score that the errors do not
//! touch. It leaves out more rather than less: an error that is reported here must exist in the
//! file whatever the repair of the others is.
use crate::decode::{self, Context};
use crate::index::VoiceOwner;
use crate::names::RecordKind;
use crate::path::{Path, Step, Tree};
use crate::schema::{Item, Measure, MeasureContext, NamedRows};
use serde::de::DeserializeOwned;
use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet};

/// The places of the errors so far.
struct Errors(Tree<bool>);

impl Errors {
    fn of(ctx: &Context<'_>) -> Self {
        let mut tree = Tree::default();
        for error in ctx.diagnostics.iter() {
            tree.at(&error.place.path()).here = true;
        }
        Self(tree)
    }

    /// Whether there is an error at the value itself.
    fn at(&self, path: &Path) -> bool {
        let steps = path.steps();
        let mut steps = steps.into_iter();
        let tree = steps.try_fold(&self.0, |tree, step| tree.within.get(&step.plain()));
        tree.is_some_and(|tree| tree.here)
    }

    /// Whether there is an error in the value or in what contains it.
    fn touch(&self, path: &Path) -> bool {
        let mut tree = &self.0;
        for step in path.steps() {
            match tree.within.get(&step.plain()) {
                _ if tree.here => return true,
                Some(within) => tree = within,
                None => return false,
            }
        }
        true
    }

    /// The names in the records of `music` that have errors, but for the parts and measures.
    fn suspects<'m>(&self, music: &'m Value) -> BTreeSet<&'m str> {
        fn walk<'m>(
            errors: &Tree<bool>,
            value: &'m Value,
            depth: usize,
            found: &mut BTreeSet<&'m str>,
        ) {
            // A table, its list and the row.
            if errors.here || depth == 3 {
                return strings(value, found);
            }
            for (step, errors) in &errors.within {
                let value = match step {
                    Step::Entry(i) => value.get(i),
                    step => step.text().and_then(|key| value.get(key)),
                };
                let apart = depth == 0 && matches!(step.text(), Some("parts" | "measures"));
                if let Some(value) = value.filter(|_| !apart) {
                    walk(errors, value, depth + 1, found);
                }
            }
        }
        let mut found = BTreeSet::new();
        let errors = self.0.within.get(&Step::Field("music"));
        if let Some(errors) = errors {
            walk(errors, music, 0, &mut found);
        }
        found
    }
}

/// The names, the emptiness of the score and the measures of a file whose records have errors.
pub(crate) fn check(mut file: Value, ctx: &mut Context<'_>) {
    if !ctx.diagnostics.complete() {
        return;
    }
    let empty = |field| file["music"][field].as_array().is_some_and(Vec::is_empty);
    let content = [empty("parts"), empty("measures")];
    if content.contains(&true) {
        ctx.check_content(content);
        return;
    }
    ctx.check_references();
    let music = file.get_mut("music").map(Value::take).unwrap_or_default();
    check_measures(&music, ctx);
}

fn strings<'v>(value: &'v Value, found: &mut BTreeSet<&'v str>) {
    match value {
        Value::String(text) => {
            found.insert(text);
        }
        Value::Object(fields) => fields.values().for_each(|value| strings(value, found)),
        Value::Array(rows) => rows.iter().for_each(|value| strings(value, found)),
        _ => {}
    }
}

/// Whether one of the names is the `id` of a record in the value.
fn declares(value: &Value, names: &BTreeSet<&str>) -> bool {
    match value {
        Value::Object(fields) => {
            let id = fields.get("id").and_then(Value::as_str);
            id.is_some_and(|id| names.contains(id))
                || fields.values().any(|value| declares(value, names))
        }
        Value::Array(rows) => rows.iter().any(|value| declares(value, names)),
        _ => false,
    }
}

/// The record at a place without errors.
fn record<T: DeserializeOwned>(value: &Value, path: &Path, ctx: &mut Context<'_>) -> Option<T> {
    let result = T::deserialize(value);
    ctx.attempt(result.map_err(|error| decode::invalid(path, error.to_string())))
}

/// The lengths of the measures and what their voices hold, where no error touches them.
pub(crate) fn check_measures(music: &Value, ctx: &mut Context<'_>) {
    if !ctx.diagnostics.complete() {
        return;
    }
    let Some(rows) = music["measures"].as_array() else {
        return;
    };
    let errors = Errors::of(ctx);
    let owners = owners(music, ctx);
    // Names in broken records outside the measures. One of them can be a tremolo, which halves
    // its notes.
    let suspects = errors.suspects(music);
    let list = Path::default().field("music").field("measures");
    let mut meter_known = true;
    let mut measures = Vec::with_capacity(rows.len());
    for (i, row) in rows.iter().enumerate() {
        let path = list.entry(i);
        let broken = |field| errors.touch(&path.field(field));
        let unknown_field = errors.at(&path)
            || row.as_object().is_none_or(|fields| {
                let known = <Measure as crate::decode::Wire>::FIELDS;
                fields.keys().any(|key| !known.contains(&key.as_str()))
            });
        let text = |field: &'static str| {
            let value = row[field].as_str().filter(|_| !broken(field));
            value.map(str::to_owned)
        };
        let time = text("time");
        // The note values of a staff with a time signature of its own have other lengths.
        let own_time = row["context"].as_object().is_some_and(|fields| {
            let known = <MeasureContext as crate::decode::Wire>::FIELDS;
            let mut fields = fields.keys().map(String::as_str);
            fields.any(|key| key == "time" || !known.contains(&key))
        });
        // A broken field can be the time signature of this measure and of those that follow.
        if own_time || time.is_none() && (unknown_field || broken("time")) {
            meter_known = false;
        } else if time.is_some() {
            meter_known = true;
        }
        if !meter_known || unknown_field || broken("length") {
            ctx.unsound_measures.insert(i);
        }
        let mut voices = Vec::new();
        for (name, items) in row["voices"].as_object().into_iter().flatten() {
            let path = path.field("voices").key(name.as_str());
            let sound = owners.contains_key(name.as_str())
                && !errors.touch(&path)
                && !declares(items, &suspects);
            let items = sound.then(|| record::<Vec<Item>>(items, &path, ctx));
            voices.extend(items.flatten().map(|items| (name.clone(), items)));
        }
        let align = row.get("align").filter(|_| !broken("align"));
        measures.push(Measure {
            id: text("id"),
            time,
            length: text("length"),
            align: align.and_then(|value| record(value, &path.field("align"), ctx)),
            voices: Some(NamedRows(voices)),
            ..Measure::default()
        });
    }
    let tremolos = music["spans"]["tremolo"].as_array().into_iter().flatten();
    let halved: BTreeSet<&str> = tremolos
        .filter_map(|row| Some([row["from"].as_str()?, row["to"].as_str()?]))
        .flatten()
        .collect();
    crate::index::build_measures(&[], &mut measures, ctx);
    crate::index::build_voices(&mut measures, &owners, &halved, ctx);
}

fn owners<'a>(music: &'a Value, ctx: &Context<'_>) -> BTreeMap<&'a str, VoiceOwner> {
    let parts = music["parts"].as_array().into_iter().flatten();
    let voices = parts.enumerate().flat_map(|(part, row)| {
        let voices = row["voices"].as_array().into_iter().flatten();
        voices.map(move |voice| (part, voice))
    });
    voices
        .filter_map(|(part, voice)| {
            let name = voice["id"].as_str()?;
            let entry = ctx.index.name(name)?;
            let owner = VoiceOwner {
                part,
                staff: ctx.index.rank(voice["staff"].as_str().unwrap_or_default()),
                voice: entry.ordinal,
            };
            (entry.kind == RecordKind::Voice).then_some((name, owner))
        })
        .collect()
}
