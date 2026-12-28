//! The JSON Schema of a score file, `spec/schema/mujson.schema.json`.
//!
//! The record tables of [`crate::schema`] give the records, their fields in order, the types, the
//! vocabularies, the ranges, the fixed defaults and, in their doc comments, the descriptions. This
//! module turns them into JSON Schema and adds what the tables do not hold: the pattern of each
//! kind of string ([`pattern`]) and the conditions between the fields of one record
//! ([`conditions`]). A new union needs its own [`Describe`] and a new rule its case in
//! [`Schema::rule`]; both fail to compile without. The module is compiled for tests only.
//!
//! ```text
//! MUJSON_WRITE_SCHEMA=1 cargo test -p mujson-core --lib json_schema    # writes the file
//! cargo test -p mujson-core --lib json_schema                          # fails when it is not up to date
//! ```
use crate::harmony::{ChordQuality, ACCIDENTAL_SPELLINGS, QUALITY_SPELLINGS, SOLFEGE};
use crate::scalar::{Auto, Rule};
use crate::schema::*;
use serde_json::{json, Map, Value};

const PATH: &str = "../../spec/schema/mujson.schema.json";

/// A type that a field of a score file can have.
pub(crate) trait Describe {
    fn describe(schema: &mut Schema) -> Value;

    /// The schema of a list of these.
    fn list(schema: &mut Schema) -> Value {
        json!({"type": "array", "items": Self::describe(schema)})
    }
}

/// One line of a record table.
pub(crate) struct Field {
    pub(crate) name: &'static str,
    pub(crate) description: &'static str,
    pub(crate) required: bool,
    pub(crate) item_per_line: bool,
    pub(crate) value: Value,
    pub(crate) rules: Vec<Rule>,
}

/// The definitions of a schema: the records in the order of their first use, and the values they
/// share.
#[derive(Default)]
pub(crate) struct Schema {
    records: Map<String, Value>,
    values: Map<String, Value>,
}

fn reference(name: &str) -> Value {
    json!({"$ref": format!("#/$defs/{name}")})
}

fn merge(target: &mut Value, patch: Value) {
    match (target, patch) {
        (Value::Object(target), Value::Object(patch)) => {
            for (key, value) in patch {
                match target.get_mut(&key) {
                    Some(old) => merge(old, value),
                    None => {
                        target.insert(key, value);
                    }
                }
            }
        }
        (target, patch) => *target = patch,
    }
}

impl Schema {
    pub(crate) fn record(
        &mut self,
        name: &str,
        layout: &str,
        description: &str,
        fields: impl FnOnce(&mut Self) -> Vec<Field>,
    ) -> Value {
        if self.records.contains_key(name) {
            return reference(name);
        }
        // Holds the place while the fields are described: a tuplet contains items.
        self.records.insert(name.into(), Value::Null);
        let fields = fields(self);
        let layout = match layout {
            "$record" | "$mark_style" => "record",
            "$group" => "group",
            _ => "object",
        };
        let keys: Vec<_> = fields.iter().map(|field| field.name).collect();
        let required: Vec<_> = fields
            .iter()
            .filter(|f| f.required)
            .map(|f| f.name)
            .collect();
        let mut row = json!({
            "description": description.trim(),
            "x-layout": layout,
            "x-key-order": keys,
            "type": "object",
        });
        if !required.is_empty() {
            row["required"] = json!(required);
        }
        if keys.contains(&"of") && keys.contains(&"times") {
            row["dependentRequired"] = json!({"of": ["times"]});
        }
        row["additionalProperties"] = json!(false);
        row["properties"] = Value::Object(Map::new());
        for field in fields {
            let name = field.name;
            row["properties"][name] = self.field(field);
        }
        merge(&mut row, conditions(name));
        self.records[name] = row;
        reference(name)
    }

    pub(crate) fn vocabulary(&mut self, name: &str, words: &[&str]) -> Value {
        self.value(name, || json!({"type": "string", "enum": words}))
    }

    fn value(&mut self, name: &str, schema: impl FnOnce() -> Value) -> Value {
        if !self.values.contains_key(name) {
            self.values.insert(name.into(), schema());
        }
        reference(name)
    }

    /// A string of one of the kinds of [`pattern`].
    fn string(&mut self, kind: &str) -> Value {
        self.value(kind, || {
            let (pattern, comment) = pattern(kind);
            json!({"type": "string", "pattern": pattern, "$comment": comment})
        })
    }

    fn field(&mut self, field: Field) -> Value {
        let mut row = json!({"description": field.description.trim()});
        if field.item_per_line {
            row["x-item-per-line"] = json!(true);
        }
        let mut value = field.value;
        match field.name {
            "id" if field.rules.is_empty() => value = self.string("Name"),
            "smufl" => value = self.string("GlyphName"),
            _ => {}
        }
        for rule in &field.rules {
            self.rule(*rule, &mut value);
        }
        merge(&mut row, value);
        row
    }

    fn rule(&mut self, rule: Rule, value: &mut Value) {
        let list = value["type"] == "array";
        let text = |allow_empty: bool, auto: Auto| {
            let auto = if matches!(auto, Auto::Forbid) {
                ""
            } else {
                "WithAuto"
            };
            let empty = if allow_empty { "OrEmpty" } else { "" };
            format!("PrintedText{auto}{empty}")
        };
        let kind = match rule {
            Rule::Required(_) | Rule::Vocabulary(_) | Rule::Derived(_) | Rule::Stated => return,
            Rule::Empty => {
                value["default"] = if list { json!([]) } else { json!({}) };
                return;
            }
            Rule::Default(text) => {
                value["default"] = match value["type"].as_str() {
                    Some("boolean" | "integer" | "array") => {
                        serde_json::from_str(text).expect("a default of the field's type")
                    }
                    _ => text.into(),
                };
                return;
            }
            Rule::OneOf(words, _) => {
                value["enum"] = words.split_ascii_whitespace().collect();
                return;
            }
            Rule::Int(low, high, _) => {
                value["minimum"] = low.into();
                // The width of the field is a capacity of this crate, not a bound of the format.
                if high < i64::from(u32::MAX) {
                    value["maximum"] = high.into();
                }
                return;
            }
            Rule::Count(low, high, _) => {
                value["minItems"] = low.into();
                if high < usize::MAX {
                    value["maxItems"] = high.into();
                }
                return;
            }
            Rule::Times(_) => {
                value["minItems"] = 1.into();
                value["uniqueItems"] = true.into();
                value["items"]["minimum"] = 1.into();
                return;
            }
            Rule::Range(_) | Rule::RefList(_) => {
                value["items"] = self.string("Name");
                return;
            }
            Rule::Distinct(_) => {
                value["uniqueItems"] = true.into();
                return;
            }
            Rule::Key => {
                value["items"] = self.string("PitchClass");
                value["uniqueItems"] = true.into();
                value["maxItems"] = 7.into();
                let once = |letter| {
                    let pattern = json!({"pattern": format!("^{letter}")});
                    json!({"contains": pattern, "minContains": 0, "maxContains": 1})
                };
                value["allOf"] = "ABCDEFG".chars().map(once).collect();
                return;
            }
            Rule::Bpm => {
                value["exclusiveMinimum"] = 0.into();
                return;
            }
            Rule::Dynamic => {
                let words = crate::printed_text::dynamic_symbols()
                    .iter()
                    .map(|row| row.0);
                value["enum"] = words.collect();
                return;
            }
            Rule::Ratio(positive, _) => if positive {
                "PositiveRational"
            } else {
                "NonnegativeRational"
            }
            .into(),
            Rule::Local(code) => {
                if code == crate::codes::INVALID_DIRECTION_POSITION {
                    // Removed where the row is read, with a notice of its own.
                    value["default"] = "0".into();
                }
                "LocalCut".into()
            }
            Rule::Position(..) => "GlobalCut".into(),
            Rule::NotePoint(_, end) => if end { "NotePoint" } else { "NoteAttack" }.into(),
            Rule::Ref(_) | Rule::SamePart(_) => "Name".into(),
            Rule::InstrumentId => "InstrumentName".into(),
            Rule::Note => "NoteValue".into(),
            Rule::PitchName => "Pitch".into(),
            Rule::MetronomeValue => "MetronomeValue".into(),
            Rule::Tuplet => "TupletRatio".into(),
            Rule::Meter | Rule::BeatGroups => "TimeSignature".into(),
            Rule::Transpose => "Interval".into(),
            Rule::Harmony => "ChordSymbol".into(),
            Rule::Rules => "RuleSet".into(),
            Rule::Metadata => "Text".into(),
            Rule::Fingering => "Fingering".into(),
            Rule::Plain(..) => "PlainText".into(),
            Rule::Print(empty, auto, _) => text(empty, auto),
            Rule::Syllable(_) => text(false, Auto::Forbid),
            Rule::Color => "Color".into(),
            Rule::Language(_) => "LanguageTag".into(),
        };
        let string: String = kind;
        let Value::Object(fields) = value else {
            unreachable!("a field schema is an object")
        };
        assert_eq!(fields.remove("type"), Some("string".into()));
        fields.extend(self.string(&string).as_object().cloned().unwrap());
    }
}

macro_rules! describe {
    ($($type:ty: $schema:tt;)*) => {
        $(impl Describe for $type {
            fn describe(_: &mut Schema) -> Value { json!($schema) }
        })*
    };
}
describe! {
    bool: {"type": "boolean"};
    u8: {"type": "integer", "minimum": 0};
    u16: {"type": "integer", "minimum": 0};
    u32: {"type": "integer", "minimum": 0};
    i8: {"type": "integer"};
    i32: {"type": "integer"};
    String: {"type": "string"};
    serde_json::Number: {"type": "number"};
}

impl<T: Describe> Describe for Option<T> {
    fn describe(schema: &mut Schema) -> Value {
        T::describe(schema)
    }
}
impl<T: Describe> Describe for Vec<T> {
    fn describe(schema: &mut Schema) -> Value {
        T::list(schema)
    }
}
impl<T: Describe, const N: usize> Describe for [T; N] {
    fn describe(schema: &mut Schema) -> Value {
        let mut list = T::list(schema);
        list["minItems"] = N.into();
        list["maxItems"] = N.into();
        list
    }
}
impl<T: Describe> Describe for NamedRows<T> {
    fn describe(schema: &mut Schema) -> Value {
        json!({
            "type": "object",
            "default": {},
            "propertyNames": schema.string("Name"),
            "additionalProperties": T::describe(schema),
        })
    }
}

// The unions, which the decoder tells apart by a key or by the JSON type.
macro_rules! union {
    ($($(#[doc = $doc:literal])+ $name:ident: $($case:ty),+;)*) => {
        $(impl Describe for $name {
            fn describe(schema: &mut Schema) -> Value {
                let name = stringify!($name);
                if !schema.records.contains_key(name) {
                    schema.records.insert(name.into(), Value::Null);
                    schema.records[name] = json!({
                        "description": concat!($($doc),+).trim(),
                        "oneOf": [$(<$case>::describe(schema)),+],
                    });
                }
                reference(name)
            }
        })*
    };
}
union! {
    /// An item of a voice: a note or rest, a chord, a tuplet or a space.
    Item: Note, Chord, Tuplet, Space;
    /// A grace note or grace chord.
    Grace: GraceNote, GraceChord;
    /// An ending: of an open repeat with `when`, of every other repeat with `times`.
    Ending: CountedEnding, OpenEnding;
    /// A passage of some voices, or single notes, that may be left out.
    Omission: OmissionRange, OmissionHeads;
}

impl Describe for Rounds {
    fn describe(_: &mut Schema) -> Value {
        json!({"oneOf": [{"type": "integer", "minimum": 1}, {"enum": ["optional", "open"]}]})
    }
}
impl Describe for JumpDestination {
    fn describe(schema: &mut Schema) -> Value {
        json!({"oneOf": [{"enum": ["start", "end"]}, JumpTarget::describe(schema)]})
    }
}
impl Describe for TimeForm {
    fn describe(schema: &mut Schema) -> Value {
        json!({"oneOf": [
            TimeFormName::describe(schema),
            Interchangeable::describe(schema),
            TimeSymbol::describe(schema),
            TimeText::describe(schema),
        ]})
    }
}
impl Describe for MarkText {
    fn describe(schema: &mut Schema) -> Value {
        schema.string("PlainText")
    }
}
impl Describe for OpenString {
    fn describe(schema: &mut Schema) -> Value {
        schema.string("Pitch")
    }
}
impl Describe for LyricWord {
    fn describe(schema: &mut Schema) -> Value {
        json!({
            "description": "A word: its syllables in order.",
            "x-layout": "record",
            "type": "array",
            "minItems": 1,
            "items": Syllable::describe(schema),
        })
    }
}

impl Describe for Mark {
    fn describe(schema: &mut Schema) -> Value {
        if schema.records.contains_key("Mark") {
            return reference("Mark");
        }
        schema.records.insert("Mark".into(), Value::Null);
        let mut bare = Vec::new();
        let mut kinds = Map::new();
        for kind in mark_kinds() {
            if !kind.required_detail().is_some() {
                bare.push(kind.as_str());
            }
            let detail = match kind {
                MarkKind::Fermata => Fermata::describe(schema),
                MarkKind::OtherArticulation => OtherArticulation::describe(schema),
                MarkKind::OtherOrnament => OtherOrnament::describe(schema),
                MarkKind::Trill => Trill::describe(schema),
                MarkKind::Mordent | MarkKind::InvertedMordent => Mordent::describe(schema),
                MarkKind::Turn
                | MarkKind::InvertedTurn
                | MarkKind::DelayedTurn
                | MarkKind::DelayedInvertedTurn => Turn::describe(schema),
                MarkKind::AccidentalMark => AccidentalMark::describe(schema),
                _ => json!({"type": "object", "maxProperties": 0}),
            };
            kinds.insert(kind.as_str().into(), detail);
        }
        schema.records["Mark"] = json!({
            "description": "A mark: its kind, or an object whose only key is the kind and whose value holds the parameters.",
            "oneOf": [
                {"enum": bare},
                {
                    "type": "object",
                    "minProperties": 1,
                    "maxProperties": 1,
                    "additionalProperties": false,
                    "properties": kinds,
                },
            ],
        });
        reference("Mark")
    }

    fn list(schema: &mut Schema) -> Value {
        json!({"type": "array", "uniqueItems": true, "items": Self::describe(schema)})
    }
}

/// All kinds of marks, in their standard order.
fn mark_kinds() -> impl Iterator<Item = MarkKind> {
    let mut schema = Schema::default();
    MarkKind::describe(&mut schema);
    let words = schema.values["MarkKind"]["enum"].take();
    let words: Vec<String> = serde_json::from_value(words).unwrap();
    words.into_iter().map(|word| word.parse().unwrap())
}

/// The marks of these kinds, bare or with parameters.
fn marks(accept: impl Fn(MarkKind) -> bool) -> Value {
    let kinds: Vec<_> = mark_kinds()
        .filter(|&kind| accept(kind))
        .map(MarkKind::as_str)
        .collect();
    json!({"anyOf": [{"enum": kinds}, {"type": "object", "propertyNames": {"enum": kinds}}]})
}

/// What the format demands between the fields of one record, or of one of its fields, beyond the
/// record table: only what is short to state. The checker decides the rest.
fn conditions(record: &str) -> Value {
    let with = |field: &str, value: Value| {
        let mut row = json!({"required": [field]});
        row["properties"][field] = value;
        row
    };
    let is = |field: &str, value: Value| with(field, json!({"const": value}));
    let stemless = json!({"not": {"enum": ["maxima", "long", "breve", "1", "measure"]}});
    let not_measure = json!({"not": {"const": "measure"}});
    let not_rest = json!({"not": {"const": "rest"}});
    let text = |kind: &str| reference(&format!("PrintedText{kind}"));
    match record {
        "Document" => json!({"properties": {"format_version": {"const": crate::FORMAT_VERSION}}}),
        "Music" => json!({"properties": {
            "parts": {"minItems": 1},
            "measures": {
                "minItems": 1,
                "prefixItems": [{
                    "$ref": "#/$defs/Measure",
                    "required": ["time"],
                    "properties": {"context": {"properties": {
                        "label": {"items": {"required": ["at"]}},
                    }}},
                }],
            },
        }}),
        "Staff" => json!({
            "if": {"required": ["tablature"]},
            "then": {"properties": {"lines": {"const": 5}}},
        }),
        "PartGroup" => json!({"properties": {"parts": {"uniqueItems": true}}}),
        "SharedStemStyle" => json!({"properties": {"items": {"uniqueItems": true}}}),
        "OmissionRange" => json!({"properties": {"voices": {"uniqueItems": true}}}),
        "OmissionHeads" => json!({"properties": {"heads": {"uniqueItems": true}}}),
        "Ossia" => json!({
            "properties": {"main_voices": {"uniqueItems": true}},
            "if": {"properties": {"kind": {"not": {"const": "choice"}}}},
            "then": {"properties": {"main_voices": false}},
        }),
        "Measure" => json!({
            "if": is("time", json!("senza_misura")),
            "then": {"required": ["length"]},
        }),
        "Clef" => json!({
            "properties": {"at": reference("NonnegativeRational")},
            "allOf": [
                {
                    "if": is("name", json!("percussion")),
                    "then": {"properties": {"octave": {"const": 0}}},
                },
                {"if": is("after_graces", json!(true)), "then": {"required": ["at"]}},
            ],
        }),
        "Time" => json!({"properties": {"time": {"not": {"const": "senza_misura"}}}}),
        "TimeFormStyle" => json!({"properties": {"grouping": {"not": {"const": "senza_misura"}}}}),
        "Key" | "Transpose" | "Label" => {
            json!({"properties": {"at": reference("PositiveRational")}})
        }
        "Barline" => json!({"properties": {"marks": {
            "maxItems": 1,
            "items": marks(|kind| kind == MarkKind::Fermata),
        }}}),
        "Note" => json!({"allOf": [
            {
                "if": is("note", json!("rest")),
                "then": {"properties": {"marks": {"items": marks(|kind| {
                    matches!(kind, MarkKind::Fermata | MarkKind::BreathMark | MarkKind::Caesura)
                })}, "fingering": false, "string": false}},
                "else": {"properties": {"type": not_measure}},
            },
            {
                "if": is("type", json!("measure")),
                "then": {"properties": {"dots": {"const": 0}}},
            },
        ]}),
        "Chord" => json!({
            "$comment": "A chord with one head takes every mark at either place.",
            "properties": {"type": not_measure, "chord": {"minItems": 1}},
            "if": with("chord", json!({"minItems": 2})),
            "then": {"properties": {
                "marks": {"items": marks(|kind| !kind.per_head())},
                "chord": {"items": {"properties": {
                    "marks": {"items": marks(MarkKind::per_head)},
                }}},
            }},
        }),
        "Head" => json!({"properties": {"note": not_rest}}),
        "GraceNote" => json!({
            "properties": {"type": not_measure, "note": not_rest},
            "if": is("slash", json!(true)),
            "then": {"properties": {"type": stemless}},
        }),
        "GraceChord" => json!({
            "properties": {
                "type": not_measure,
                "marks": {"items": marks(|kind| !kind.per_head())},
                "chord": {"items": {"properties": {
                    "cue": {"const": false},
                    "marks": {"items": marks(MarkKind::per_head)},
                }}},
            },
            "if": is("slash", json!(true)),
            "then": {"properties": {"type": stemless}},
        }),
        "Tuplet" => json!({"properties": {"items": {
            "minItems": 1,
            "items": {"properties": {"type": not_measure}},
            "contains": {"not": {"required": ["space"]}},
        }}}),
        "FiguredBass" => json!({"properties": {"figures": {"minItems": 1, "maxItems": 64}}}),
        "Figure" => json!({"minProperties": 1}),
        "Dynamic" => json!({
            "if": {"required": ["return_to"]},
            "then": {"required": ["text"], "properties": {"value": false, "text": text("")}},
            "else": {"required": ["value"]},
        }),
        "Tempo" => json!({"allOf": [
            {"if": {"required": ["bpm"]}, "then": {"properties": {"equals": false}}},
            {
                "if": {"anyOf": [{"required": ["bpm"]}, {"required": ["equals"]}]},
                "then": {"properties": {"return_to": false, "text": {"pattern": with_auto()}}},
                "else": {
                    "required": ["text"],
                    "properties": {"beat": {"const": "4"}, "text": text("")},
                },
            },
        ]}),
        "Pedal" => json!({
            "if": is("kind", json!("soft")),
            "then": {"properties": {"changes": {"maxItems": 0}}},
        }),
        "Repeat" => json!({"allOf": [
            {
                "if": with("rounds", json!({"type": "string"})),
                "then": {
                    "required": ["signs"],
                    "properties": {"signs": {"minItems": 1}},
                },
            },
            {
                "if": is("rounds", json!("open")),
                "then": {"properties": {"endings": {
                    "items": reference("OpenEnding"),
                    "anyOf": [
                        {"maxItems": 0},
                        {
                            "maxItems": 2,
                            "allOf": [
                                {"contains": is("when", json!("again"))},
                                {"contains": is("when", json!("exit"))},
                            ],
                        },
                    ],
                }}},
                "else": {"properties": {"endings": {"items": reference("CountedEnding")}}},
            },
            {
                "if": is("rounds", json!("optional")),
                "then": {"properties": {"endings": {"items": {"properties": {
                    "times": {"items": {"maximum": 2}},
                }}}}},
            },
        ]}),
        "Jump" => json!({"allOf": [
            {
                "if": {"properties": {"to": {"type": "object"}}},
                "then": {"required": ["text"], "properties": {"text": text("")}},
            },
            {
                "if": is("optional", json!(true)),
                "then": {"required": ["text"], "properties": {
                    "to": {"not": {"const": "start"}},
                    "replica": {"const": "senza"},
                }},
            },
            {
                "if": {"properties": {"to": {"const": "end"}}},
                "then": {"properties": {"replica": {"const": "senza"}}},
            },
        ]}),
        "Interchangeable" => {
            json!({"properties": {"interchangeable": {"not": {"const": "senza_misura"}}}})
        }
        "AccidentalStyle" => json!({
            "if": is("with_natural", json!(true)),
            "then": {"properties": {"smufl": false}},
        }),
        "NoteheadStyle" => json!({
            "if": {"required": ["smufl"]},
            "then": {"properties": {"shape": {"enum": ["normal", "diamond"]}}},
        }),
        "OrnamentAccidentalStyle" => json!({"properties": {"mark": {"enum": [
            "trill", "turn", "delayed_turn", "inverted_turn", "delayed_inverted_turn",
            "mordent", "inverted_mordent",
        ]}}}),
        "SpanStyle" => json!({"properties": {"spread": {"items": text("")}}}),
        "MarkStyle" => json!({
            "$comment": "With `mark: \"fermata\"`, `placement` is written directly after `order`.",
            "if": is("with_natural", json!(true)),
            "then": {"properties": {"mark": {"const": "accidental_mark"}}},
        }),
        "EndingStyle" => json!({
            "if": is("print_bracket", json!(false)),
            "then": {"properties": {"print_label": {"const": true}}},
        }),
        "OssiaStyle" => json!({
            "properties": {"size": {"not": {"const": "grace_cue"}}},
            "if": is("side", json!("same_staff")),
            "then": {"properties": {
                "print_clef": {"const": true},
                "print_key": {"const": true},
                "barline_link": {"const": "none"},
            }},
        }),
        _ => json!({}),
    }
}

/// In these tables no row can stand twice: two rows for one place, address or pair of ends are
/// refused.
fn distinct_rows(schema: &mut Schema) {
    for record in ["MeasureContext", "Spans", "Appearance"] {
        let tables = schema.records[record]["properties"].as_object_mut();
        for table in tables.unwrap().values_mut() {
            if table["type"] == "array" {
                table["uniqueItems"] = true.into();
            }
        }
    }
    schema.records["Measure"]["properties"]["barlines"]["uniqueItems"] = true.into();
}

/// A row of these tables of `appearance` needs a field beside its address.
fn address_only_rows(schema: &mut Schema) {
    let tables = schema.records["Appearance"]["properties"].clone();
    for (table, list) in tables.as_object().unwrap() {
        let Some(record) = list["items"]["$ref"].as_str() else {
            continue;
        };
        if crate::appearance::address_is_content(table) {
            continue;
        }
        let row = &mut schema.records[record.trim_start_matches("#/$defs/")];
        let address = 1 + AppearanceRow::subkeys(table).len();
        if AppearanceRow::subkeys(table).contains(&"scope") {
            // The only part of an address that may be left out.
            row["if"] = json!({"required": ["scope"]});
            row["then"] = json!({"minProperties": address + 1});
            row["else"] = json!({"minProperties": address});
        } else {
            row["minProperties"] = (address + 1).into();
        }
    }
}

// The parts of the patterns. They use only what ECMAScript and most other dialects have in common.

/// White space and characters without ink, within a character class. Those beyond U+FFFF are left
/// to the checker, because dialects write them differently.
const BLANK: &str = r"\u0009\u000a\u000d\u0020\u0085\u00a0\u00ad\u034f\u061c\u115f\u1160\u1680\u17b4\u17b5\u180b-\u180f\u2000-\u200f\u2028-\u202f\u205f-\u206f\u2800\u3000\u3164\ufe00-\ufe0f\ufeff\uffa0\ufff9-\ufffb";
/// Characters that XML does not allow.
const NOT_XML: &str = r"\u0000-\u0008\u000b\u000c\u000e-\u001f\ufffe\uffff";
const PRIVATE: &str = r"\ue000-\uf8ff";
/// Escapes and glyphs of a printed text.
const MARKUP: &str = r"\$\$|\\[*\\]";
/// White space, within a character class.
const SPACE: &str =
    r"\u0009-\u000d\u0020\u0085\u00a0\u1680\u2000-\u200a\u2028\u2029\u202f\u205f\u3000";
/// A positive integer with leading zeros.
const POSITIVE: &str = "0*[1-9][0-9]*";

fn rational(zero: bool) -> String {
    let positive = format!(r"\+?{POSITIVE}(?:/\+?{POSITIVE})?|-{POSITIVE}/-{POSITIVE}");
    if zero {
        format!("{}|{positive}", zero_offset())
    } else {
        positive
    }
}

fn zero_offset() -> String {
    format!("[+-]?0+(?:/[+-]?{POSITIVE})?")
}

fn name() -> String {
    r"(?!score(?:@|$))[^@\u0000-\u0020\u007f-\u00a0\u1680\u2000-\u200a\u2028\u2029\u202f\u205f\u3000\ufffe\uffff]+".into()
}

fn printed_text(auto: bool, empty: bool) -> String {
    let glyph = if auto {
        r"\$\{[0-9A-Za-z]+\}"
    } else {
        r"\$\{(?!auto\})[0-9A-Za-z]+\}"
    };
    let visible = format!(r"(?:[^{NOT_XML}{PRIVATE}{BLANK}*$\\]|{MARKUP}|{glyph})");
    let any = format!(r"(?:[^{NOT_XML}{PRIVATE}$\\]|{MARKUP}|{glyph})");
    let text = format!("[{BLANK}*]*{visible}{any}*");
    if empty {
        format!("^(?:{text})?$")
    } else {
        format!("^{text}$")
    }
}

/// A printed text that contains `${auto}`.
fn with_auto() -> String {
    format!(r"^(?:[^$\\]|{MARKUP}|\$\{{[0-9A-Za-z]+\}})*\$\{{auto\}}")
}

fn chord_symbol() -> String {
    let any = |words: Vec<String>| format!("(?:{})", words.join("|"));
    let accidental = any(ACCIDENTAL_SPELLINGS.map(|row| row.0.into()).to_vec());
    let pitch = format!("(?:[A-Ga-g]|{}){accidental}?", SOLFEGE.join("|"));
    let mut qualities: Vec<String> = Vec::new();
    for quality in ChordQuality::ALL {
        let suffix = quality.suffix();
        if quality.minor() {
            qualities.extend(["m", "-", "min"].map(|minor| format!("{minor}{}", &suffix[1..])));
        } else if !suffix.is_empty() {
            qualities.push(suffix.into());
        }
    }
    qualities.extend(QUALITY_SPELLINGS.map(|row| row.0.replace('+', r"\+")));
    let quality = any(qualities);
    let change =
        format!("[{SPACE}]*(?:{accidental}|add{accidental}?|omit|no)[1-9][0-9]?[{SPACE}]*");
    format!(
        r"^[{SPACE}]*(?:N\.C\.?|NC|{pitch}{quality}?(?:\({change}(?:,{change})*\))?(?:/{pitch})?)[{SPACE}]*$"
    )
}

fn interval() -> String {
    let degrees = |perfect: bool| {
        (1..=71)
            .filter(|degree| matches!((degree - 1) % 7, 0 | 3 | 4) == perfect)
            .map(|degree| degree.to_string())
            .collect::<Vec<_>>()
            .join("|")
    };
    format!(
        "^[+-](?:P0*(?:{})|[Mm]0*(?:{})|(?:A{{1,120}}|d{{1,120}})0*(?:[1-9]|[1-6][0-9]|7[01]))$",
        degrees(true),
        degrees(false)
    )
}

/// The grammar of BCP 47, with the irregular tags that it lists.
fn language_tag() -> String {
    let any = "[0-9A-Za-z]";
    let private = format!("[Xx](?:-{any}{{1,8}})+");
    [
        "^(?:(?:[A-Za-z]{2,3}(?:-[A-Za-z]{3}){0,3}|[A-Za-z]{4,8})",
        "(?:-[A-Za-z]{4})?(?:-(?:[A-Za-z]{2}|[0-9]{3}))?",
        &format!("(?:-(?:{any}{{5,8}}|[0-9]{any}{{3}}))*"),
        &format!("(?:-[0-9A-WYZa-wyz](?:-{any}{{2,8}})+)*(?:-{private})?"),
        &format!("|{private}|[Ii]-[A-Za-z]{{3,8}}"),
        "|[Ee][Nn]-[Gg][Bb]-[Oo][Ee][Dd]",
        "|[Ss][Gg][Nn]-(?:[Bb][Ee]-(?:[Ff][Rr]|[Nn][Ll])|[Cc][Hh]-[Dd][Ee]))$",
    ]
    .concat()
}

/// The pattern of a kind of string, and what it means.
fn pattern(kind: &str) -> (String, &'static str) {
    const PITCH: &str = "[A-G](?:##?|bb?)?(?:0*[0-8]|-0+)|(?:C(?:##?)?|[D-GAB](?:##?|bb?)?)-0*1|B##?-0*2|(?:[C-F](?:##?|bb?)?|G(?:bb?)?|Abb)0*9";
    const PITCH_FORM: &str = "[A-G](?:##?|bb?)?-?[0-9]+";
    let of = |pattern: &str| pattern.to_owned();
    match kind {
        "Name" => (
            format!("^{}$", name()),
            "A name: no white space, no control character, no `@`, and not the word `score`.",
        ),
        "GlyphName" => (of("^[0-9A-Za-z]+$"), "The name of a SMuFL glyph."),
        "Text" => (format!("^[^{NOT_XML}]*$"), "Any text that XML can hold."),
        "PlainText" => (
            format!("^[{BLANK}]*[^{NOT_XML}{PRIVATE}{BLANK}][^{NOT_XML}{PRIVATE}]*$"),
            "A visible text without markup.",
        ),
        "PrintedText" => (
            printed_text(false, false),
            "A visible text with the markup of printed texts: `*italic*`, `**bold**`, `${glyphName}`, and `\\*`, `$$`, `\\\\` for the characters themselves.",
        ),
        "PrintedTextOrEmpty" => (
            printed_text(false, true),
            "A printed text, or the empty string.",
        ),
        "PrintedTextWithAuto" => (
            printed_text(true, false),
            "A printed text in which `${auto}` stands for the default text.",
        ),
        "PrintedTextWithAutoOrEmpty" => (
            printed_text(true, true),
            "A printed text in which `${auto}` stands for the default text, or the empty string.",
        ),
        "PositiveRational" => (
            format!("^(?:{})$", rational(false)),
            "A positive rational such as `3` or `3/2`; lengths are in quarter notes.",
        ),
        "NonnegativeRational" => (
            format!("^(?:{})$", rational(true)),
            "A rational from 0, such as `3` or `3/2`; lengths are in quarter notes.",
        ),
        "LocalCut" => (
            format!("^(?:end|{})$", rational(true)),
            "A point in the measure that holds the record: an offset in quarter notes, or `end`.",
        ),
        "GlobalCut" => (
            format!("^{}(?:@(?:end|{}))?$", name(), rational(true)),
            "A point in the score: `m` for the start of the measure named m, `m@3/2` for an offset in it, `m@end` for its end.",
        ),
        "NoteAttack" => (
            format!("^{}(?:@{})?$", name(), zero_offset()),
            "The name of a head, for its attack.",
        ),
        "NotePoint" => (
            format!("^{}(?:@(?:end|{}))?$", name(), zero_offset()),
            "The name n of a head for its attack, or `n@end` for the end of its note.",
        ),
        "InstrumentName" => (
            format!("^(?!rest$|{PITCH_FORM}$){}$", name()),
            "A name that has not the form of a pitch and is not `rest`.",
        ),
        "Pitch" => (
            format!("^(?:{PITCH})$"),
            "A concert pitch from `C-1` to `G9`, where `C4` is middle C.",
        ),
        "NoteValue" => (
            format!("^(?:{PITCH}|(?!{PITCH_FORM}$){})$", name()),
            "A concert pitch from `C-1` to `G9`, where `C4` is middle C; `rest`; or the name of an unpitched instrument.",
        ),
        "PitchClass" => (
            of("^[A-G](?:##?|bb?)?$"),
            "A letter with its accidental; the letter alone is a natural.",
        ),
        "MetronomeValue" => {
            let mut schema = Schema::default();
            WrittenValue::describe(&mut schema);
            let words = schema.values["WrittenValue"]["enum"].as_array().unwrap();
            let words = words.iter().map(|word| word.as_str().unwrap());
            let words: Vec<_> = words.filter(|&word| word != "measure").collect();
            (
                format!(r"^(?:{})\.{{0,2}}$", words.join("|")),
                "A written value with up to two dots, such as `4.`.",
            )
        }
        "TupletRatio" => (
            of("^0*(?:[1-9]|[1-5][0-9]|6[0-4]):0*(?:[1-9]|[1-5][0-9]|6[0-4])$"),
            "A ratio `actual:normal`, both from 1 to 64.",
        ),
        "TimeSignature" => {
            let units: Vec<_> = (0..=10).map(|n| (1 << n).to_string()).collect();
            let beats = "0*[1-9][0-9]{0,3}";
            let unit = format!("/0*(?:{})", units.join("|"));
            (
                format!(r"^(?:senza_misura|(?:{beats}(?:{unit})?\+){{0,15}}{beats}{unit})$"),
                "A time signature such as `4/4`, `3+2/8` or `2/4+3/8`, or `senza_misura` for free time.",
            )
        }
        "Interval" => (
            interval(),
            "A direction, a quality and a degree from 1 to 71, such as `-M2`; `+P1` is no transposition.",
        ),
        "ChordSymbol" => (
            chord_symbol(),
            "Root, quality, modifications in brackets and bass, such as `Cmaj7(b9)/E`, or `N.C.`.",
        ),
        "RuleSet" => {
            let label = "[a-z0-9](?:[a-z0-9-]*[a-z0-9])?";
            (
                format!(r"^(?:unspecified|(?:standard|{label}(?:\.{label})+)/[1-9][0-9]*)$"),
                "`standard/1`, `unspecified`, or a rule set of one's own such as `com.example.house/3`.",
            )
        }
        "Fingering" => (
            of("^(?=.{1,4096}$)[0-5](?:[ -][0-5])*$"),
            "Digits from 0 to 5, joined by hyphens for a change of finger, separated by single spaces.",
        ),
        "Color" => (
            of("^#(?:[0-9A-Fa-f]{6}|(?!00)[0-9A-Fa-f]{8})$"),
            "`#RRGGBB`, or `#AARRGGBB` with an alpha other than 00.",
        ),
        "LanguageTag" => (
            language_tag(),
            "A language tag of BCP 47, such as `de` or `zh-Hant`.",
        ),
        _ => panic!("no pattern for {kind}"),
    }
}

/// Objects and lists on one line when they fit in 100 characters.
fn render(value: &Value, indent: usize, column: usize, out: &mut String) {
    fn line(value: &Value) -> String {
        match value {
            Value::Object(fields) => {
                let fields: Vec<_> = fields
                    .iter()
                    .map(|(key, value)| format!("{}: {}", json!(key), line(value)))
                    .collect();
                format!("{{{}}}", fields.join(", "))
            }
            Value::Array(items) => {
                format!(
                    "[{}]",
                    items.iter().map(line).collect::<Vec<_>>().join(", ")
                )
            }
            scalar => scalar.to_string(),
        }
    }
    let short = line(value);
    let scalars = |items: &Vec<Value>| !items.iter().any(|v| v.is_array() || v.is_object());
    if column + short.chars().count() < 100 || value.as_array().is_some_and(scalars) {
        out.push_str(&short);
        return;
    }
    let (open, close, rows): (_, _, Vec<(String, &Value)>) = match value {
        Value::Object(fields) => {
            let rows = fields
                .iter()
                .map(|(key, v)| (format!("{}: ", json!(key)), v));
            ('{', '}', rows.collect())
        }
        Value::Array(items) => ('[', ']', items.iter().map(|v| (String::new(), v)).collect()),
        scalar => return out.push_str(&scalar.to_string()),
    };
    out.push(open);
    for (i, (key, value)) in rows.iter().enumerate() {
        out.push_str(if i == 0 { "\n" } else { ",\n" });
        out.push_str(&" ".repeat(indent + 2));
        out.push_str(key);
        render(value, indent + 2, indent + 2 + key.chars().count(), out);
    }
    out.push('\n');
    out.push_str(&" ".repeat(indent));
    out.push(close);
}

fn document() -> String {
    let version = crate::FORMAT_VERSION;
    let mut schema = Schema::default();
    let root = Document::describe(&mut schema);
    distinct_rows(&mut schema);
    address_only_rows(&mut schema);
    let mut definitions = schema.records;
    definitions.extend(schema.values);
    let mut file = json!({
        "$schema": "https://json-schema.org/draft/2020-12/schema",
        "$id": format!("https://mujson.org/schema/{version}/mujson.schema.json"),
        "title": format!("MuJSON score, format version {version}"),
        "$comment": "For editors and as a list of the fields. Every valid score validates, but not every file that validates is a valid score: only a checker decides that. This file is generated; see the README.md next to it.",
    });
    merge(&mut file, root);
    file["$defs"] = definitions.into();
    let mut out = String::new();
    render(&file, 0, 0, &mut out);
    out.push('\n');
    out
}

#[test]
fn the_schema_file_is_current() {
    let package = std::path::Path::new(env!("CARGO_MANIFEST_DIR"));
    if package.join("Cargo.toml.orig").exists() {
        return; // A package from crates.io, which does not contain the specification.
    }
    let path = package.join(PATH);
    let current = document();
    if std::env::var_os("MUJSON_WRITE_SCHEMA").is_some() {
        std::fs::write(&path, current).unwrap();
        return;
    }
    let path = path.display();
    let written = std::fs::read_to_string(path.to_string()).unwrap_or_else(|error| {
        panic!("{path}: {error}; `git submodule update --init` fetches the specification")
    });
    assert!(
        written == current,
        "{path} is not up to date: run this test with MUJSON_WRITE_SCHEMA=1"
    );
}
