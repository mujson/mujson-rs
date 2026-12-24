//! Strict JSON with source spellings and RFC 6901 pointers.
use crate::budget::Findings;
use crate::codes::*;
use crate::path::{Lines, Path};
use crate::{message, Diagnostic, Fault, Index, Refusal};
use serde::de::{MapAccess, Visitor};
use serde::Deserialize;
use serde_json::{value::RawValue, Map, Value};
use std::collections::{BTreeMap, BTreeSet};
use std::fmt;
use std::sync::Arc;

pub(crate) fn child(parent: &str, key: impl fmt::Display) -> String {
    format!(
        "{parent}/{}",
        key.to_string().replace('~', "~0").replace('/', "~1")
    )
}

#[derive(Default)]
pub(crate) struct Source<'a> {
    pub(crate) text: &'a str,
    pub(crate) authored_bytes: bool,
    // The spellings of the tempi and of the numbers the parser reads as floats.
    pub(crate) numbers: BTreeMap<Path, &'a str>,
    /// Long keys, each once, so that the paths of the numbers need not compare their text.
    pub(crate) keys: BTreeSet<Arc<str>>,
}

impl<'a> Source<'a> {
    pub(crate) const MAX_DEPTH: usize = 128;

    pub(crate) fn parse(text: &'a str) -> Result<(Value, Self), Refusal> {
        let mut source = Self {
            text,
            authored_bytes: true,
            numbers: BTreeMap::new(),
            keys: BTreeSet::new(),
        };
        let raw: &RawValue = serde_json::from_str(text).map_err(|error| {
            let at = match error.is_eof() {
                true => text.len(),
                false => Lines::of(text.as_bytes()).offset(error.line(), error.column()),
            };
            located(not_json(text, &Path::default(), &error), text, at)
        })?;
        let mut errors = Findings::default();
        let value = source.node(raw.get(), &Path::default(), 0, &mut errors);
        if !errors.is_empty() {
            return Err(Fault::select(errors, text, &Index::default()));
        }
        Ok((value, source))
    }

    /// The place of a key that the author chose.
    pub(crate) fn key(&mut self, path: &Path, key: &str) -> Path {
        const LONG: usize = 256;
        if key.len() < LONG {
            return path.key(key);
        }
        if let Some(known) = self.keys.get(key) {
            return path.key(known.clone());
        }
        let key: Arc<str> = key.into();
        self.keys.insert(key.clone());
        path.key(key)
    }

    /// The value, or null after an error. Of a repeated key the first value is read.
    fn node(
        &mut self,
        raw: &'a str,
        path: &Path,
        depth: usize,
        errors: &mut Findings<Fault>,
    ) -> Value {
        let text = self.text;
        let offset = |part: &str| part.as_ptr() as usize - text.as_ptr() as usize;
        let mut refuse = |error: Fault| {
            errors.push(error.with_offsets(vec![offset(raw)]));
            Value::Null
        };
        if depth >= Self::MAX_DEPTH {
            return refuse(too_deep(path));
        }
        if raw.starts_with('{') {
            let fields = match serde_json::from_str(raw) {
                Ok(Fields(fields)) => fields,
                Err(error) => return refuse(not_json(raw, path, &error)),
            };
            let written = fields.len();
            let mut map = Map::with_capacity(written);
            for (key, value) in fields {
                let path = self.key(path, &key);
                let value = self.node(value.get(), &path, depth + 1, errors);
                map.entry(key).or_insert(value);
            }
            if map.len() < written {
                let Fields(fields) = serde_json::from_str(raw).expect("read before");
                let mut places = BTreeMap::<_, Vec<_>>::new();
                for (key, value) in &fields {
                    places.entry(key).or_default().push(offset(value.get()));
                }
                for (key, places) in places.into_iter().filter(|(_, places)| places.len() > 1) {
                    let times = match places.len() {
                        2 => "twice".into(),
                        times => format!("{times} times"),
                    };
                    let field = message::quote(key);
                    let message = format!("This object has the field {field} {times}.");
                    let path = path.key(key.as_str());
                    let error = Fault::new(INVALID_JSON, &path, message)
                        .with_related(&path, "first written here");
                    errors.push(error.with_offsets(vec![places[1], places[0]]));
                }
            }
            Value::Object(map)
        } else if raw.starts_with('[') {
            let items: Vec<&RawValue> = match serde_json::from_str(raw) {
                Ok(items) => items,
                Err(error) => return refuse(not_json(raw, path, &error)),
            };
            let items = items.into_iter().enumerate();
            let items =
                items.map(|(i, value)| self.node(value.get(), &path.entry(i), depth + 1, errors));
            Value::Array(items.collect())
        } else {
            let value: Value = match serde_json::from_str(raw) {
                Ok(value) => value,
                // A valid JSON number that the parser cannot represent exceeds
                // the capacity of this reader (core, Section 2.5); it is not invalid JSON.
                Err(_) if json_number(raw) => {
                    let raw: String = raw.chars().take(40).collect();
                    let message =
                        format!("The number {raw} is beyond the range that this program can hold.");
                    return refuse(Fault::new(RESOURCE_LIMIT, path, message));
                }
                Err(error) => return refuse(not_json(raw, path, &error)),
            };
            let bpm = path
                .split()
                .is_some_and(|(_, step)| step.text() == Some("bpm"));
            if value.is_number() && (bpm || value.is_f64()) {
                self.numbers.insert(path.clone(), raw);
            }
            // The integer zero, which the JSON parser reads as a float.
            if raw == "-0" {
                Value::from(0)
            } else {
                value
            }
        }
    }
}

fn located(error: Fault, text: &str, offset: usize) -> Refusal {
    let place = Lines::of(text.as_bytes()).place(offset);
    Diagnostic::from(error).with_location(place).into()
}

pub(crate) fn too_deep(path: &Path) -> Fault {
    let message = format!(
        "This value lies {} levels deep in lists and objects, which is more than this program reads.",
        Source::MAX_DEPTH + 1
    );
    Fault::new(RESOURCE_LIMIT, path, message)
}

pub(crate) fn too_long(budget: usize) -> Fault {
    let message =
        format!("The score is longer than {budget} bytes, the most that this program reads.");
    Fault::new(RESOURCE_LIMIT, Path::default(), message)
}

pub(crate) fn not_utf8(bytes: &[u8], error: std::str::Utf8Error) -> Refusal {
    let at = error.valid_up_to();
    let message = format!(
        "The file is not UTF-8 text: the byte 0x{:02X} at offset {at} belongs to no character.",
        bytes[at]
    );
    let error = Fault::new(INVALID_ENCODING, Path::default(), message);
    let place = Lines::of(bytes).place(at);
    Diagnostic::from(error).with_location(place).into()
}

/// The error of the JSON parser, with the text at which it stopped.
fn not_json(text: &str, path: &Path, error: &serde_json::Error) -> Fault {
    let said = error.to_string();
    let said = said.split(" at line ").next().unwrap_or_default();
    let message = if text.starts_with('\u{feff}') {
        "The file begins with a byte order mark. Save it as UTF-8 without one.".into()
    } else if error.is_eof() {
        "The file ends before its JSON is complete.".into()
    } else {
        let meaning = match said {
            "expected value" => {
                "a value must stand here, such as a string, a number, a list or an object"
            }
            "key must be a string" => "the name of a field must stand here, in double quotes",
            "trailing characters" => "nothing may follow the end of the file's object",
            "trailing comma" => "no comma may follow the last entry",
            "expected `:`" => "a colon must follow the name of a field",
            "expected `,` or `}`" => "a comma or the closing brace must stand here",
            "expected `,` or `]`" => "a comma or the closing bracket must stand here",
            "control character (\\u0000-\\u001F) found while parsing a string" => {
                "a string cannot contain a line break or another control character"
            }
            other => other,
        };
        let line = text.split('\n').nth(error.line().saturating_sub(1));
        let from = error.column().saturating_sub(1);
        let rest = line.and_then(|line| {
            let from = (0..=from.min(line.len())).rfind(|&i| line.is_char_boundary(i))?;
            Some(line[from..].trim_end())
        });
        match rest.filter(|rest| !rest.is_empty()) {
            Some(rest) => {
                let rest: String = rest.chars().take(20).collect();
                format!("This is not JSON, at {}: {meaning}.", message::quote(&rest))
            }
            None => format!("This is not JSON: {meaning}."),
        }
    };
    Fault::new(INVALID_JSON, path, message)
}

pub(crate) struct Fields<'a>(pub(crate) Vec<(String, &'a RawValue)>);

impl<'de> Deserialize<'de> for Fields<'de> {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        struct FieldVisitor;
        impl<'de> Visitor<'de> for FieldVisitor {
            type Value = Fields<'de>;
            fn expecting(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
                formatter.write_str("a JSON object")
            }
            fn visit_map<M: MapAccess<'de>>(self, mut map: M) -> Result<Self::Value, M::Error> {
                let mut fields = Vec::new();
                while let Some(field) = map.next_entry()? {
                    fields.push(field);
                }
                Ok(Fields(fields))
            }
        }
        deserializer.deserialize_map(FieldVisitor)
    }
}

/// Whether `raw` is a number by the JSON grammar (RFC 8259, Section 6).
fn json_number(raw: &str) -> bool {
    let rest = raw.strip_prefix('-').unwrap_or(raw);
    let digits = |s: &str| s.bytes().take_while(u8::is_ascii_digit).count();
    let whole = digits(rest);
    if whole == 0 || whole > 1 && rest.starts_with('0') {
        return false;
    }
    let mut rest = &rest[whole..];
    if let Some(fraction) = rest.strip_prefix('.') {
        let n = digits(fraction);
        if n == 0 {
            return false;
        }
        rest = &fraction[n..];
    }
    if let Some(exponent) = rest.strip_prefix(['e', 'E']) {
        let exponent = exponent.strip_prefix(['+', '-']).unwrap_or(exponent);
        let n = digits(exponent);
        if n == 0 {
            return false;
        }
        rest = &exponent[n..];
    }
    rest.is_empty()
}
