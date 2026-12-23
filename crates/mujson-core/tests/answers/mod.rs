//! The answers of this crate in the form that the README of the conformance suite describes.
//! `tests/conformance.rs` compares them with the suite, and the program
//! `examples/conformance.rs` gives them to the runner of the suite.
pub mod content;

use mujson_core::{DerivationRule, Score};
use serde_json::{json, Map, Value};

/// The kinds of finding of canonical.md, Section 5.2, by the code of the crate.
pub fn finding(code: &str) -> Option<&'static str> {
    match code {
        "PRINTED_TEXT_VALUE_MISMATCH" => Some("text against value"),
        "UNKNOWN_DERIVATION_RULES" => Some("unknown rule set"),
        "UNREACHABLE_JUMP_POINT" | "OSSIA_CHOICE_UNREACHED" => Some("unreachable content"),
        _ => code
            .ends_with("_TIMES_EXCEED_ROUTE")
            .then_some("unreachable content"),
    }
}

/// The values of a rule, `{at, part?, value}`.
pub fn derived(score: &Score, rule: DerivationRule) -> Vec<Value> {
    let rows = score.derive(rule).into_iter().map(|row| {
        let mut value = json!({"at": row.address.pointer});
        if let Some(part) = &row.address.subpart {
            let mut part = json!(part);
            part.as_object_mut().unwrap().retain(|_, v| !v.is_null());
            value["part"] = part;
        }
        value["value"] = public(rule.name(), &plain(&row.value));
        value
    });
    rows.collect()
}

/// A derived value in which every address is a pointer.
fn plain(value: &Value) -> Value {
    match value {
        Value::Object(row) if row.contains_key("pointer") => row["pointer"].clone(),
        Value::Object(row) => {
            let fields = row.iter().map(|(key, value)| (key.clone(), plain(value)));
            Value::Object(fields.collect::<Map<_, _>>())
        }
        Value::Array(rows) => rows.iter().map(plain).collect(),
        scalar => scalar.clone(),
    }
}

/// A value of the crate in the form of the suite.
fn public(rule: &str, value: &Value) -> Value {
    let sign = |alter: &Value| ["bb", "b", "", "#", "##"][(alter.as_i64().unwrap() + 2) as usize];
    let key = |rows: &Value| match rows.as_array() {
        Some(rows) => rows
            .iter()
            .map(|row| format!("{}{}", row[0].as_str().unwrap(), sign(&row[1])))
            .collect(),
        None => Value::Null,
    };
    let clef = |row: &Value| match row["kind"].as_str() {
        Some(kind) => {
            let mut name = String::new();
            for c in kind.chars() {
                if c.is_uppercase() && !name.is_empty() {
                    name.push('_');
                }
                name.extend(c.to_lowercase());
            }
            json!({"clef": name, "octave": row["octave_change"]})
        }
        None => json!({"clef": null}),
    };
    let rank = |value: &Value| json!({"rank": value[0].as_u64().unwrap() + 1, "voices": value[1]});
    match rule {
        "part_notation_policy" => {
            json!({"stem_policy": value["stem"], "beam_policy": value["beam"]})
        }
        "voice_rank" | "overlap_voice_rank" if !value.is_null() => rank(value),
        "voice_side" => value
            .as_str()
            .map_or(Value::Null, |side| json!(side.to_lowercase())),
        "transposition_in_force" => {
            json!({"steps": value["diatonic"], "semitones": value["chromatic"]})
        }
        "written_key_in_force" => key(&value[1]),
        "signature_in_force" => {
            let mut result = clef(&value[0]);
            result["key"] = key(&value[1]);
            result
        }
        "ossia_staff_context" => {
            let mut result = clef(&value[1]);
            result["key"] = key(&value[2]);
            result["time"] = value[3].clone();
            result["steps"] = value[4]["diatonic"].clone();
            result["semitones"] = value[4]["chromatic"].clone();
            result
        }
        "display_pitch" => {
            let step = value[0].as_str().unwrap();
            json!(format!("{step}{}{}", sign(&value[1]), value[2]))
        }
        "accidental_display" => match value["alter"].as_i64() {
            Some(alter) => {
                let signs = ["flat_flat", "flat", "natural", "sharp", "double_sharp"];
                json!(signs[(alter + 2) as usize])
            }
            None => Value::Null,
        },
        "beam_hooks" => value["side"].clone(),
        "stacking_order" => {
            let row = value.as_array().unwrap();
            let last = row.last().unwrap().as_u64().unwrap();
            json!(last + u64::from(row.len() != 3))
        }
        _ => value.clone(),
    }
}
