//! The words of the messages: how a value, a list of allowed values, a length or a record is said.
//!
//! A message says what is written and then what is expected, about this case. The allowed values,
//! the ranges and the descriptions come from the tables that the reader itself uses
//! ([`crate::schema`], [`crate::scalar`]); nothing here repeats them.
use crate::path::{unescaped, Path, Place, Step};
use crate::similar::Search;
use crate::{Fault, Rational};
use serde_json::Value;

/// The longest text from a file in a message, in characters.
const MAX_QUOTED: usize = 40;
/// Lists of allowed words up to this length are given in full.
const MAX_WORDS: usize = 16;
/// How many words stand for a longer list.
const SOME_WORDS: usize = 6;

/// A text of the file in double quotes, cut at a sensible length. Characters that cannot be seen
/// are written as JSON escapes.
pub(crate) fn quote(text: &str) -> String {
    let mut out = String::from("\"");
    for (i, c) in text.chars().enumerate() {
        if i == MAX_QUOTED {
            out.push('…');
            break;
        }
        match c {
            '"' | '\\' => out.extend(['\\', c]),
            _ => out.push_str(&visible(c)),
        }
    }
    out.push('"');
    out
}

/// A character, or its JSON escape when it cannot be seen.
fn visible(c: char) -> String {
    match c {
        '\n' => "\\n".into(),
        '\r' => "\\r".into(),
        '\t' => "\\t".into(),
        ' ' => c.into(),
        _ if c.is_control()
            || c.is_whitespace()
            || crate::printed_text::is_private_use(c)
            || crate::text::blank(c.encode_utf8(&mut [0; 4])) =>
        {
            let mut units = [0; 2];
            let units = c.encode_utf16(&mut units).iter();
            units.map(|unit| format!("\\u{unit:04x}")).collect()
        }
        _ => c.into(),
    }
}

/// Text for a terminal: it stays on its line and has no control characters.
pub(crate) struct Line<'a>(pub(crate) &'a str);

impl std::fmt::Display for Line<'_> {
    fn fmt(&self, out: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        self.0.chars().try_for_each(|c| out.write_str(&visible(c)))
    }
}

/// A JSON value: `the string "120"`, `the number 4`, `a list`.
pub(crate) fn value(value: &Value) -> String {
    match value {
        Value::Null => "null".into(),
        Value::Bool(value) => value.to_string(),
        Value::Number(value) => format!("the number {value}"),
        Value::String(value) => format!("the string {}", quote(value)),
        Value::Array(_) => "a list".into(),
        Value::Object(_) => "an object".into(),
    }
}

/// `a`, `a or b`, `a, b or c`.
pub(crate) fn join(items: impl IntoIterator<Item = String>, last: &str) -> String {
    let items: Vec<_> = items.into_iter().collect();
    match items.as_slice() {
        [] => String::new(),
        [one] => one.clone(),
        [rest @ .., end] => format!("{} {last} {end}", rest.join(", ")),
    }
}

/// `1 entry`, `3 entries`.
pub(crate) fn count(number: usize, one: &str, many: &str) -> String {
    format!("{number} {}", if number == 1 { one } else { many })
}

/// A musical time as in the file: `5 quarter notes`.
pub(crate) fn quarters(time: Rational) -> String {
    let noun = if time == Rational::ONE {
        "quarter note"
    } else {
        "quarter notes"
    };
    format!("{time} {noun}")
}

/// `pass 3`, `passes 1, 2 and 3`.
pub(crate) fn passes(numbers: impl IntoIterator<Item = u32>) -> String {
    let numbers: Vec<_> = numbers.into_iter().collect();
    let shown = numbers.iter().take(SOME_WORDS).map(u32::to_string);
    let more = numbers.len().saturating_sub(SOME_WORDS);
    let more = (more > 0).then(|| format!("{more} more"));
    let noun = if numbers.len() == 1 { "pass" } else { "passes" };
    format!("{noun} {}", join(shown.chain(more), "and"))
}

/// A measure in a sentence: `measure "m7"`, or by its position from 0, `measure 7`, when it has
/// no name.
pub(crate) fn measure(position: Option<usize>, name: Option<&str>) -> String {
    match (name, position) {
        (Some(name), _) => format!("measure {}", quote(name)),
        (None, Some(position)) => format!("measure {}", position + 1),
        (None, None) => "a measure".into(),
    }
}

/// Passes on which something is written to happen and that do not come: `This note is played only
/// on pass 3, but the music comes here only on passes 1 and 2.`
pub(crate) fn passes_missing<'a>(
    subject: &str,
    written: impl IntoIterator<Item = &'a u32>,
    reached: &std::collections::BTreeSet<u32>,
) -> String {
    let (come, missing): (Vec<_>, Vec<_>) =
        written.into_iter().partition(|pass| reached.contains(pass));
    let missing = passes(missing.into_iter().copied());
    let missing = if come.is_empty() {
        format!("only on {missing}")
    } else {
        format!("also on {missing}")
    };
    if reached.is_empty() {
        format!("{subject} {missing}, but the music never comes here.")
    } else {
        let reached = passes(reached.iter().copied());
        format!("{subject} {missing}, but the music comes here only on {reached}.")
    }
}

/// A noun with its article.
pub(crate) fn a(noun: &str) -> String {
    let article = if noun.starts_with(['a', 'e', 'i', 'o', 'u']) {
        "an"
    } else {
        "a"
    };
    format!("{article} {noun}")
}

/// What a path leads to: `"dots"`, or `entry 2 of "times"`, by its place in the file as written.
/// Of a pointer, which does not tell an entry from a field, the last key.
pub(crate) fn place(place: impl Into<Place>) -> String {
    let path = match place.into() {
        Place::Path(path) => path.written(),
        Place::Pointer(pointer) => {
            let key = pointer.rsplit('/').next().unwrap_or_default();
            return quote(&unescaped(key));
        }
    };
    let Some((list, step)) = path.split() else {
        return "the file".into();
    };
    match (step.text(), list.split().and_then(|(_, list)| list.text())) {
        (Some(key), _) => quote(key),
        (None, Some(list)) => format!("{} of {}", entry(step), quote(list)),
        (None, None) => entry(step),
    }
}

fn entry(step: &Step) -> String {
    match step {
        Step::Entry(i) => format!("entry {}", i + 1),
        step => step.text().map(quote).unwrap_or_default(),
    }
}

/// [`place`] at the start of a sentence.
pub(crate) fn field(path: impl Into<Place>) -> String {
    capital(&place(path))
}

fn capital(text: &str) -> String {
    let mut chars = text.chars();
    let first = chars.next().map(|c| c.to_ascii_uppercase());
    first.into_iter().chain(chars).collect()
}

/// The first clause of a description in the record tables, to follow a colon.
pub(crate) fn clause(description: &str) -> String {
    let text = description.trim();
    let end = [". ", "; "]
        .iter()
        .filter_map(|stop| text.find(stop))
        .min()
        .unwrap_or(text.len());
    let text = text[..end].trim_end_matches('.').replace('`', "\"");
    let mut chars = text.chars();
    let first = chars.next().map(|c| c.to_ascii_lowercase());
    first.into_iter().chain(chars).collect()
}

/// The error of a word that is not one of the allowed ones: `"8ve" is not a value for "sign".
/// Allowed: …`.
pub(crate) fn not_allowed(
    code: &'static str,
    written: &str,
    path: &Path,
    words: impl IntoIterator<Item = &'static str>,
) -> Fault {
    let words: Vec<_> = words.into_iter().collect();
    let error = unknown_value(code, written, path);
    let written = written.to_owned();
    error.with_advice(move |_, search| {
        let list = choices(&words, &written, search);
        let hint = nearest_hint(&written, &words, search);
        format!(" Allowed: {list}.{hint}")
    })
}

/// The first sentence of [`not_allowed`].
pub(crate) fn unknown_value(code: &'static str, written: &str, path: &Path) -> Fault {
    let message = format!("{} is not a value for {}.", quote(written), place(path));
    Fault::new(code, path, message)
}

/// The words, or of many the few nearest to the written one.
pub(crate) fn choices(words: &[&str], written: &str, search: &mut Search) -> String {
    if words.len() <= MAX_WORDS {
        return join(words.iter().map(|word| quote(word)), "and");
    }
    let mut shown = search.near(written, words.iter().copied());
    for word in words {
        if shown.len() < SOME_WORDS && !shown.contains(word) {
            shown.push(word);
        }
    }
    shown.truncate(SOME_WORDS);
    let more = words.len() - shown.len();
    let shown = shown.into_iter().map(quote);
    join(shown.chain([format!("{more} others")]), "and")
}

/// The hint at the nearest of the words, or nothing.
pub(crate) fn nearest_hint(written: &str, words: &[&str], search: &mut Search) -> String {
    let near = search.near(written, words.iter().copied());
    near.first().map_or_else(String::new, |word| hint(word))
}

/// ` Did you mean "8va"?`
pub(crate) fn hint(word: &str) -> String {
    format!(" Did you mean {}?", quote(word))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn quoted_texts_are_short_and_visible() {
        assert_eq!(quote("a\u{0}\"\u{200b}\n"), r#""a\u0000\"\u200b\n""#);
        assert_eq!(quote(&"x".repeat(100)).chars().count(), MAX_QUOTED + 3);
    }

    #[test]
    fn descriptions_become_clauses() {
        assert_eq!(
            clause("The written value, such as `4` for a quarter note."),
            "the written value, such as \"4\" for a quarter note"
        );
        assert_eq!(clause("The staff; without a row, by rule."), "the staff");
    }
}
