//! Strict JSON with source spellings and RFC 6901 pointers.
use crate::codes::*;
use crate::{Diagnostic, Refusal};
use serde::de::{MapAccess, Visitor};
use serde::Deserialize;
use serde_json::{value::RawValue, Map, Value};
use std::collections::{BTreeMap, BTreeSet};
use std::fmt;

pub(crate) fn child(parent: &str, key: impl fmt::Display) -> String {
    format!(
        "{parent}/{}",
        key.to_string().replace('~', "~0").replace('/', "~1")
    )
}

/// Sparse provenance for paths whose array slots move during normalization.
#[derive(Default)]
pub(crate) struct OriginalPaths(BTreeMap<String, String>);

impl OriginalPaths {
    pub(crate) fn resolve(&self, pointer: &str) -> String {
        let mut prefix = pointer;
        loop {
            if let Some(original) = self.0.get(prefix) {
                return format!("{original}{}", &pointer[prefix.len()..]);
            }
            let Some((parent, _)) = prefix.rsplit_once('/') else {
                return pointer.to_owned();
            };
            prefix = parent;
        }
    }

    pub(crate) fn resolve_with_fields(&self, fields: &Self, pointer: &str) -> String {
        fields.resolve(&self.resolve(pointer))
    }

    pub(crate) fn moved(&mut self, current: &str, original: &str) {
        self.0.insert(current.into(), original.into());
    }

    pub(crate) fn reorder(&mut self, path: &str, order: &[usize]) {
        let mut paths = Vec::new();
        for (new, &old) in order.iter().enumerate() {
            let from = child(path, old);
            let to = child(path, new);
            paths.push((to.clone(), self.resolve(&from)));
            let prefix = format!("{from}/");
            paths.extend(
                self.0
                    .range(prefix.clone()..)
                    .take_while(|(key, _)| key.starts_with(&prefix))
                    .map(|(key, original)| {
                        (format!("{to}{}", &key[from.len()..]), original.clone())
                    }),
            );
        }
        let prefix = format!("{path}/");
        let previous: Vec<_> = self
            .0
            .range(prefix.clone()..)
            .take_while(|(key, _)| key.starts_with(&prefix))
            .map(|(key, _)| key.clone())
            .collect();
        for key in previous {
            self.0.remove(&key);
        }
        self.0.extend(paths);
    }
}

#[derive(Default)]
pub(crate) struct Source<'a> {
    text: &'a str,
    pub(crate) authored_bytes: bool,
    // The spellings of the tempi and of the numbers the parser reads as floats.
    pub(crate) numbers: BTreeMap<String, &'a str>,
}

impl<'a> Source<'a> {
    pub(crate) const MAX_DEPTH: usize = 128;

    pub(crate) fn parse(text: &'a str) -> Result<(Value, Self), Refusal> {
        let mut source = Self {
            text,
            authored_bytes: true,
            numbers: BTreeMap::new(),
        };
        let raw: &RawValue = serde_json::from_str(text).map_err(|error| {
            let mut diagnostic = Diagnostic::error(INVALID_JSON, "", error.to_string());
            diagnostic.location = Some((error.line(), error.column()));
            Refusal::from(diagnostic)
        })?;
        let value = source.node(raw.get(), "", 0)?;
        Ok((value, source))
    }

    fn node(&mut self, raw: &'a str, path: &str, depth: usize) -> Result<Value, Refusal> {
        let invalid = |message| {
            let mut diagnostic = Diagnostic::error(INVALID_JSON, path, message);
            diagnostic.location = Some(self.location(raw));
            Refusal::from(diagnostic)
        };
        if depth >= Self::MAX_DEPTH {
            return Err(Diagnostic::error(
                RESOURCE_LIMIT,
                path,
                "JSON nesting exceeds the reading budget",
            )
            .into());
        }
        if raw.starts_with('{') {
            let Fields(fields) =
                serde_json::from_str(raw).map_err(|error| invalid(format!("{error}")))?;
            let mut names = BTreeSet::new();
            for (key, value) in &fields {
                if !names.insert(key) {
                    let mut diagnostic = Diagnostic::error(
                        INVALID_JSON,
                        &child(path, key),
                        format!("Duplicate JSON key {key:?}"),
                    );
                    diagnostic.location = Some(self.location(value.get()));
                    return Err(diagnostic.into());
                }
            }
            let mut map = Map::with_capacity(fields.len());
            for (key, value) in fields {
                let value = self.node(value.get(), &child(path, &key), depth + 1)?;
                map.insert(key, value);
            }
            Ok(Value::Object(map))
        } else if raw.starts_with('[') {
            let items: Vec<&RawValue> =
                serde_json::from_str(raw).map_err(|error| invalid(format!("{error}")))?;
            items
                .into_iter()
                .enumerate()
                .map(|(i, value)| self.node(value.get(), &child(path, i), depth + 1))
                .collect::<Result<Vec<_>, _>>()
                .map(Value::Array)
        } else {
            let value: Value = serde_json::from_str(raw).map_err(|error| {
                // A valid JSON number that the parser cannot represent exceeds
                // the capacity of this reader (core, Section 2.5); it is not invalid JSON.
                if json_number(raw) {
                    Refusal::from(Diagnostic::error(
                        RESOURCE_LIMIT,
                        path,
                        "Number exceeds the capacity of this reader",
                    ))
                } else {
                    invalid(format!("{error}"))
                }
            })?;
            if value.is_number() && (path.ends_with("/bpm") || value.is_f64()) {
                self.numbers.insert(path.into(), raw);
            }
            // The integer zero, which the JSON parser reads as a float.
            Ok(if raw == "-0" { Value::from(0) } else { value })
        }
    }

    fn location(&self, raw: &str) -> (usize, usize) {
        let prefix = &self.text.as_bytes()[..raw.as_ptr() as usize - self.text.as_ptr() as usize];
        let line = 1 + prefix.iter().filter(|&&byte| byte == b'\n').count();
        let column = 1 + prefix
            .rsplit(|&byte| byte == b'\n')
            .next()
            .unwrap_or_default()
            .len();
        (line, column)
    }
}

struct Fields<'a>(Vec<(String, &'a RawValue)>);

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
