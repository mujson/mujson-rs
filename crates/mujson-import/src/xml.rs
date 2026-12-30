use crate::codes::*;
use crate::{ImportError, MAX_XML_BYTES};
use mujson_core::{Diagnostic, Rational, Severity};
use roxmltree::{Document, Node, ParsingOptions};

pub(crate) type Result<T> = std::result::Result<T, ImportError>;

pub(crate) fn failure(
    code: &'static str,
    location: Option<(usize, usize)>,
    message: impl Into<String>,
) -> ImportError {
    Diagnostic::new(code, Severity::Error, "", message)
        .with_location(location)
        .into()
}

pub(crate) fn location(node: Node<'_, '_>) -> (usize, usize) {
    location_at(node, node.range().start)
}

/// Random source locations for the reader that also records positions on
/// successful input. A sparse index bounds both memory and the final scan
/// on one-line scores. Columns count Unicode scalars, not bytes.
#[derive(Default)]
pub(crate) struct Positions(Vec<(usize, usize, usize)>);
impl Positions {
    pub fn new(root: Node<'_, '_>) -> Self {
        let text = root.document().input_text();
        let mut points = vec![(0, 1, 1)];
        let mut offset = 0;
        let mut site = (1, 1);
        while text.len() - offset > 1024 {
            let mut end = offset + 1024;
            while !text.is_char_boundary(end) {
                end -= 1;
            }
            site = advance(site, &text[offset..end]);
            points.push((end, site.0, site.1));
            offset = end;
        }
        Self(points)
    }

    pub fn at(&self, n: Node<'_, '_>) -> (usize, usize) {
        let offset = n.range().start;
        let i = self.0.partition_point(|p| p.0 <= offset);
        let (start, line, column) = self.0[i - 1];
        advance((line, column), &n.document().input_text()[start..offset])
    }
}
fn advance((mut row, mut col): (usize, usize), text: &str) -> (usize, usize) {
    for c in text.chars() {
        if c == '\n' {
            row += 1;
            col = 1
        } else {
            col += 1
        }
    }
    (row, col)
}

pub(crate) fn location_at(node: Node<'_, '_>, offset: usize) -> (usize, usize) {
    let pos = node.document().text_pos_at(offset);
    (pos.row as usize, pos.col as usize)
}

pub(crate) fn at(
    node: Node<'_, '_>,
    code: &'static str,
    message: impl Into<String>,
) -> ImportError {
    failure(code, Some(location(node)), message)
}

/// The parsed value, or a refusal that quotes the value as the file spells it.
pub(crate) fn vocabulary<T>(
    node: Node<'_, '_>,
    field: &str,
    raw: &str,
    code: &'static str,
    parsed: std::result::Result<T, ()>,
) -> Result<T> {
    parsed.map_err(|()| {
        at(
            node,
            code,
            format!("MuJSON has no {field} {raw:?}. Check the spelling or choose another value"),
        )
    })
}

pub(crate) fn notice(
    node: Node<'_, '_>,
    code: &'static str,
    message: impl Into<String>,
) -> Diagnostic {
    Diagnostic::new(code, Severity::Info, "", message).with_location(location(node))
}

pub(crate) fn parse(text: &str) -> Result<(Document<'_>, Option<&str>)> {
    parse_context(text, MAX_XML_BYTES, 4_000_000, true)
}

pub(crate) fn parse_bounded(
    text: &str,
    byte_limit: usize,
    node_limit: u32,
) -> Result<Document<'_>> {
    Ok(parse_context(text, byte_limit, node_limit, false)?.0)
}

fn parse_context(
    text: &str,
    byte_limit: usize,
    node_limit: u32,
    music: bool,
) -> Result<(Document<'_>, Option<&str>)> {
    let resource = if music {
        XML_RESOURCE_LIMIT
    } else {
        MXL_RESOURCE_LIMIT
    };
    if text.len() > byte_limit {
        return Err(failure(
            resource,
            None,
            "This XML file is too large to import",
        ));
    }
    let declaration = crate::declaration::qualify(text, music)?;
    let document = Document::parse_with_options(
        text,
        ParsingOptions {
            allow_dtd: declaration.is_some(),
            nodes_limit: node_limit,
            ..ParsingOptions::default()
        },
    )
    .map_err(|error| {
        let code = match error {
            roxmltree::Error::NodesLimitReached
            | roxmltree::Error::AttributesLimitReached
            | roxmltree::Error::NamespacesLimitReached => resource,
            _ => INVALID_XML,
        };
        let pos = error.pos();
        failure(
            code,
            Some((pos.row as usize, pos.col as usize)),
            error.to_string(),
        )
    })?;
    for node in document.descendants().filter(Node::is_element) {
        if node.ancestors().take(129).count() > 128 {
            return Err(at(node, resource, "The XML elements are nested too deeply"));
        }
        if node.tag_name().namespace().is_some() {
            return Err(at(
                node,
                UNSUPPORTED_XML_NAMESPACE,
                "This XML namespace is not supported. Save the score as MusicXML without a \
                 namespace",
            ));
        }
    }
    Ok((document, declaration.and_then(|row| row.version)))
}

pub(crate) fn elements<'a, 'i>(node: Node<'a, 'i>) -> impl Iterator<Item = Node<'a, 'i>> {
    node.children().filter(Node::is_element)
}

pub(crate) fn children<'a, 'i>(
    node: Node<'a, 'i>,
    tag: &'static str,
) -> impl Iterator<Item = Node<'a, 'i>> {
    elements(node).filter(move |child| child.has_tag_name(tag))
}

pub(crate) fn child<'a, 'i>(node: Node<'a, 'i>, tag: &'static str) -> Option<Node<'a, 'i>> {
    children(node, tag).next()
}

pub(crate) fn required<'a, 'i>(node: Node<'a, 'i>, tag: &'static str) -> Result<Node<'a, 'i>> {
    let mut list = children(node, tag);
    match (list.next(), list.next()) {
        (Some(child), None) => Ok(child),
        _ => Err(at(
            node,
            INVALID_MUSICXML_SHAPE,
            format!("Write exactly one {tag} here"),
        )),
    }
}

pub(crate) fn value<'a>(node: Node<'a, '_>, tag: &'static str) -> Option<&'a str> {
    child(node, tag)
        .and_then(|node| node.text())
        .map(str::trim)
        .filter(|s| !s.is_empty())
}

pub(crate) fn decimal(node: Node<'_, '_>, code: &'static str) -> Result<Rational> {
    decimal_value(node, node.text().unwrap_or(""), code)
}

pub(crate) fn decimal_value(node: Node<'_, '_>, raw: &str, code: &'static str) -> Result<Rational> {
    let raw = raw.trim();
    let invalid = || {
        at(
            node,
            code,
            "Write a number here, using a decimal point for fractions",
        )
    };
    let mut unsigned = raw.trim_start_matches(['+', '-']).split('.');
    let whole = unsigned.next().unwrap_or_default();
    let fractional = unsigned.next().unwrap_or_default().trim_end_matches('0');
    let den = u32::try_from(fractional.len())
        .ok()
        .and_then(|digits| 10u32.checked_pow(digits))
        .ok_or_else(invalid)?;
    if unsigned.next().is_some()
        || !whole
            .bytes()
            .chain(fractional.bytes())
            .all(|byte| byte.is_ascii_digit())
        || !raw.bytes().any(|byte| byte.is_ascii_digit())
        || raw
            .get(1..)
            .is_some_and(|tail| tail.starts_with(['+', '-']))
    {
        return Err(invalid());
    }
    let sign = if raw.starts_with('-') { "-" } else { "" };
    format!("{sign}0{whole}{fractional}/{den}")
        .parse()
        .map_err(|message| at(node, code, message))
}

pub(crate) fn shape(node: Node<'_, '_>, allowed: &[&str], attributes: &[&str]) -> Result<()> {
    for child in elements(node) {
        if !allowed.contains(&child.tag_name().name()) {
            return Err(at(
                child,
                UNSUPPORTED_MUSICXML_ELEMENT,
                format!(
                    "META-INF/container.xml in this archive has an unexpected <{}> inside <{}>. \
                     Save the score again",
                    child.tag_name().name(),
                    node.tag_name().name()
                ),
            ));
        }
    }
    for attribute in node.attributes() {
        if !attributes.contains(&attribute.name()) {
            return Err(at(
                node,
                UNSUPPORTED_MUSICXML_ATTRIBUTE,
                format!(
                    "META-INF/container.xml in this archive has an unexpected {}={:?} on <{}>. \
                     Save the score again",
                    attribute.name(),
                    attribute.value(),
                    node.tag_name().name()
                ),
            ));
        }
    }
    Ok(())
}

pub(crate) fn number<T: std::str::FromStr>(
    node: Node<'_, '_>,
    tag: &'static str,
    code: &'static str,
) -> Result<Option<T>> {
    child(node, tag)
        .map(|child| {
            child.text().unwrap_or("").trim().parse().map_err(|_| {
                at(
                    child,
                    code,
                    format!(
                        "Check the number {:?} in <{tag}>",
                        child.text().unwrap_or("").trim()
                    ),
                )
            })
        })
        .transpose()
}

pub(crate) fn add(node: Node<'_, '_>, left: Rational, right: Rational) -> Result<Rational> {
    left.checked_add(right)
        .map_err(|error| at(node, INVALID_MUSICXML_DURATION, error))
}

pub(crate) fn sub(node: Node<'_, '_>, left: Rational, right: Rational) -> Result<Rational> {
    left.checked_sub(right)
        .map_err(|error| at(node, INVALID_MUSICXML_DURATION, error))
}

pub(crate) fn mul(node: Node<'_, '_>, left: Rational, right: Rational) -> Result<Rational> {
    left.checked_mul(right)
        .map_err(|error| at(node, INVALID_MUSICXML_DURATION, error))
}

pub(crate) fn div(node: Node<'_, '_>, left: Rational, right: Rational) -> Result<Rational> {
    left.checked_div(right)
        .map_err(|error| at(node, INVALID_MUSICXML_DURATION, error))
}

/// A formatting attribute of a printed run. A run of words, a rehearsal mark or a run of a credit
/// takes what it does not write from the run before it.
pub(crate) fn formatted<'a>(node: Node<'a, '_>, field: &str) -> Option<&'a str> {
    let series: &[&str] = match node.tag_name().name() {
        "words" | "symbol" => &["words", "symbol"],
        "rehearsal" => &["rehearsal"],
        "credit-words" | "credit-symbol" => &["credit-words", "credit-symbol"],
        _ => return node.attribute(field),
    };
    node.prev_siblings()
        .filter(|row| series.contains(&row.tag_name().name()))
        .find_map(|row| row.attribute(field))
}

pub(crate) fn hidden(node: Node<'_, '_>) -> bool {
    node.ancestors().any(locally_hidden)
}

pub(crate) fn locally_hidden(node: Node<'_, '_>) -> bool {
    node.attribute("print-object") == Some("no")
        || node.attribute("color").is_some_and(|ink| {
            ink.len() == 9
                && ink.starts_with("#00")
                && ink.as_bytes()[3..].iter().all(u8::is_ascii_hexdigit)
        })
}

/// An empty printed run can still supply whitespace between other runs.
pub(crate) fn blank_run(node: Node<'_, '_>, separator: bool) -> bool {
    !node.has_attribute("smufl")
        && elements(node).next().is_none()
        && mujson_core::blank_printed_text(node.text().unwrap_or(""))
        && !(separator
            && node
                .text()
                .is_some_and(|text| text.chars().all(char::is_whitespace))
            && (node.prev_sibling_element().is_some() || node.next_sibling_element().is_some()))
}

pub(crate) fn printed_lyric(note: Node<'_, '_>, lyric: Node<'_, '_>) -> bool {
    let mut runs = children(lyric, "text").peekable();
    let ink =
        runs.peek().is_none() || runs.any(|run| !locally_hidden(run) && !blank_run(run, false));
    let print = lyric
        .attribute("print-object")
        .or_else(|| note.attribute("print-lyric"));
    ink && print.map_or_else(|| !hidden(lyric), |value| value != "no")
}

/// A sign on a hidden rest or invisible head can still be printed.
pub(crate) fn printed_note_sign(note: Node<'_, '_>, sign: Node<'_, '_>) -> bool {
    stated_print(note, sign).unwrap_or_else(|| child(note, "cue").is_none() || !hidden(note))
}

/// Whether the source prints a sign, if it says so on the sign itself or on a group around it
/// within the note. The note's own hiding does not count.
pub(crate) fn stated_print(note: Node<'_, '_>, sign: Node<'_, '_>) -> Option<bool> {
    sign.ancestors()
        .take_while(|&row| row != note)
        .find_map(|row| {
            if locally_hidden(row) {
                Some(false)
            } else if row.attribute("print-object") == Some("yes") {
                Some(true)
            } else {
                None
            }
        })
}

pub(crate) fn text(raw: &str) -> String {
    let mut text = mujson_core::PrintedText::default();
    text.push_text(raw.trim(), mujson_core::Emphasis::Plain);
    text.to_string()
}

/// Compare two source notes' claims, with chord membership handled by the caller.
pub(crate) fn same_chord_head(first: Node<'_, '_>, second: Node<'_, '_>) -> bool {
    let attributes = |node: Node<'_, '_>| {
        node.attributes()
            .filter(|attr| !COORDINATES.contains(&attr.name()) && attr.name() != "id")
            .map(|attr| {
                (
                    attr.namespace().map(str::to_owned),
                    attr.name().to_owned(),
                    attr.value().to_owned(),
                )
            })
            .collect::<std::collections::BTreeSet<_>>()
    };
    if attributes(first) != attributes(second) {
        return false;
    }
    fn claims<'a, 'i>(note: Node<'a, 'i>) -> impl Iterator<Item = Node<'a, 'i>> + Clone {
        note.children()
            .filter(Node::is_element)
            .filter(|row| !matches!(row.tag_name().name(), "chord" | "pitch" | "staff" | "voice"))
    }
    let first = claims(first);
    let second = claims(second);
    first.clone().count() == second.clone().count()
        && first.zip(second).all(|(left, right)| {
            same_element(left, right)
                && left
                    .descendants()
                    .filter(Node::is_element)
                    .zip(right.descendants().filter(Node::is_element))
                    .all(|(a, b)| attributes(a) == attributes(b))
        })
}

pub(crate) const COORDINATES: [&str; 4] = ["default-x", "default-y", "relative-x", "relative-y"];

/// Compare the printed claim, excluding its source identity and placement coordinates.
pub(crate) fn same_element(first: Node<'_, '_>, second: Node<'_, '_>) -> bool {
    fn ink_attributes<'a, 'i>(
        node: Node<'a, 'i>,
    ) -> impl Iterator<Item = (Option<&'a str>, &'i str, &'a str)> {
        node.attributes()
            .filter(|attr| {
                !COORDINATES.contains(&attr.name())
                    && !matches!(
                        attr.name(),
                        "id" | "bezier-x" | "bezier-y" | "bezier-x2" | "bezier-y2"
                    )
            })
            .map(|attr| (attr.namespace(), attr.name(), attr.value()))
    }
    let same = |a: Node<'_, '_>, b: Node<'_, '_>| {
        let left = ink_attributes(a);
        let right = ink_attributes(b);
        a.tag_name() == b.tag_name()
            && a.text().map(str::trim) == b.text().map(str::trim)
            && left.collect::<std::collections::BTreeSet<_>>() == right.collect()
    };
    let mut left = first.descendants().filter(Node::is_element);
    let mut right = second.descendants().filter(Node::is_element);
    loop {
        match (left.next(), right.next()) {
            (Some(a), Some(b)) if same(a, b) => {}
            (None, None) => return true,
            _ => return false,
        }
    }
}

#[cfg(test)]
#[test]
fn indexed_coordinates_agree_on_long_lines_and_unicode() {
    let source = format!(
        "<score>{}{}{}<last/></score>",
        "<head/>".repeat(4096),
        "\u{7532}🎶\r\n".repeat(2000),
        "é".repeat(3000)
    );
    let doc = roxmltree::Document::parse(&source).unwrap();
    let index = Positions::new(doc.root_element());
    for n in doc
        .descendants()
        .filter(Node::is_element)
        .step_by(287)
        .chain(doc.descendants().next_back())
    {
        assert_eq!(index.at(n), location(n));
    }
}
