//! Admission and semantic checks for the written appearance tables.
use crate::budget::Findings;
use crate::codes::*;
use crate::printed_text::{span_label, SpanLabel};
mod glyphs;
mod pins;
mod text;
pub(crate) use text::normalize as normalize_text;
mod targets;
pub use glyphs::{mark_from_glyph, PrintedMark};
pub(crate) use glyphs::{notehead_glyph, MarkSides};
pub(crate) use targets::clef_at;

use crate::decode::{Context, Result};
use crate::derivations::{presentation, Inputs};
use crate::input::child;
use crate::path::Path;
use crate::printed_text::PrintedText;
use crate::schema::{AppearanceRow, PartGroup};
use crate::Document;
use crate::{message, Fault, Index, RouteModel};
use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet};

const BAD: &str = INVALID_APPEARANCE_PROPERTIES;
const AUTO: &str = "${auto}";
const REF: &str = INVALID_APPEARANCE_REFERENCE;

struct Row<'a> {
    at: String,
    style: AppearanceRow<'a>,
    of: &'a str,
    target_path: String,
    /// What the row names, when it names a record.
    noun: Option<&'static str>,
}

impl<'a> Row<'a> {
    fn new(at: String, style: AppearanceRow<'a>, index: &Index) -> Self {
        let of = style.of().unwrap_or_default();
        let name = index.name(of);
        Self {
            at,
            style,
            of,
            target_path: name.map(|name| name.pointer()).unwrap_or_default(),
            noun: name.map(|name| name.kind.noun()),
        }
    }

    /// The object of the row in a sentence: `"r1", a rest`.
    fn object(&self) -> String {
        let name = message::quote(self.of);
        self.noun
            .map_or(name.clone(), |noun| format!("{name}, {}", message::a(noun)))
    }

    fn error(&self, code: &'static str, field: &str, message: impl Into<String>) -> Fault {
        let path = if field.is_empty() {
            self.at.clone()
        } else {
            child(&self.at, field)
        };
        Fault::new(code, &path, message)
    }

    fn require(
        &self,
        applies: bool,
        code: &'static str,
        field: &str,
        message: impl Into<String>,
    ) -> Result<()> {
        if applies {
            Ok(())
        } else {
            Err(self.error(code, field, message))
        }
    }

    /// `reason`: what has these fields, for the message when this object is something else.
    fn fields(&self, fields: &[&str], applies: bool, reason: &str) -> Result<()> {
        match fields
            .iter()
            .find(|field| !applies && self.style.has(field))
        {
            Some(field) => {
                let message = format!(
                    "{} has no meaning for {}: {reason}.",
                    message::quote(field),
                    self.object()
                );
                Err(self.error(BAD, field, message))
            }
            None => Ok(()),
        }
    }
}

/// The glyph that a row prints without `smufl` (presentation, Section 2.4), when it has one.
pub(crate) fn default_glyph<'a>(
    style: AppearanceRow<'_>,
    input: &'a Inputs<'_>,
    sides: &mut MarkSides<'a>,
) -> Option<String> {
    let row = Row::new(String::new(), style, input.index());
    glyphs::default_glyph(&row, input, sides)
}

/// Whether the address of a row in this table says all: a row may have nothing else
/// (presentation, Section 1.2).
pub(crate) fn address_is_content(table: &str) -> bool {
    matches!(
        table,
        "shared_stem" | "part_group" | "position" | "display_staff"
    )
}

/// Whether a row has nothing besides `of` and the other keys of its address.
pub(crate) fn only_address<'a>(table: &str, fields: impl IntoIterator<Item = &'a str>) -> bool {
    let keys = AppearanceRow::subkeys(table);
    fields
        .into_iter()
        .all(|field| field == "of" || keys.contains(&field))
}

pub(crate) fn check_source_row(fields: &serde_json::Map<String, Value>, path: &Path) -> Result<()> {
    let Some(table) = path.appearance_table() else {
        return Ok(());
    };
    if table == "shared_stem"
        && fields
            .get("items")
            .and_then(Value::as_array)
            .is_some_and(|items| items.len() != 2)
    {
        return Err(Fault::new(
            INVALID_SHARED_STEM,
            path,
            "\"items\" of a shared stem must have exactly 2 entries: the two notes or chords that \
             share the stem.",
        ));
    }
    if !address_is_content(table) && only_address(table, fields.keys().map(String::as_str)) {
        return Err(Fault::new(
            BAD,
            path,
            "This row only names its object and says nothing about it. Write a field for its look, \
             or leave the row out.",
        ));
    }
    Ok(())
}

pub(crate) fn check(
    document: &mut Document,
    routes: &RouteModel,
    extents: &crate::semantic::lyrics::Extents,
    ctx: &mut Context<'_>,
) -> Result<()> {
    let Some(appearance) = &document.appearance else {
        return Ok(());
    };
    let mut notices = Findings::default();
    let mut defaults = Vec::new();
    let mut spreads = Vec::new();
    // The rows are checked one by one, and then what several of them draw together.
    let mut errors = Vec::new();
    {
        let index = &ctx.index;
        let cache = crate::derivations::Cache::new(document, index);
        let input = Inputs::from_records(document, index, routes, extents, &cache);
        let mut rows_to_check = Vec::new();
        let mut seen = BTreeMap::new();
        let mut groups = BTreeMap::new();
        let mut fermatas = BTreeMap::<_, usize>::new();
        for row in appearance
            .mark
            .iter()
            .flatten()
            .filter(|row| row.mark == crate::schema::MarkKind::Fermata)
        {
            *fermatas.entry(row.of.as_str()).or_default() += 1;
        }
        for table in &ctx.appearance_order {
            for (i, style) in appearance.table(table).into_iter().enumerate() {
                let at = child(&child("/appearance", table), i);
                let row = Row::new(at, style, index);
                let alone = match style {
                    AppearanceRow::PartGroup(part) => part_group(&row, part, index, &mut groups),
                    AppearanceRow::SharedStemStyle(_) => Ok(()),
                    _ => match seen.insert((table, style.address()), row.at.clone()) {
                        Some(first) => {
                            let message = format!(
                                "This is the second row of {} for the same object, {}. Write its \
                                 fields in one row.",
                                message::quote(table),
                                row.object()
                            );
                            let error = row.error(BAD, "", message);
                            Err(error.with_related(first, "the first one is here"))
                        }
                        None => Ok(()),
                    },
                };
                let checked = alone.and_then(|()| targets::check(&row, routes, &input, index));
                if let Err(error) = checked {
                    errors.push(error);
                    continue;
                }
                if let AppearanceRow::MarkStyle(mark) = style {
                    if mark.mark == crate::schema::MarkKind::Fermata {
                        let single = fermatas[row.of] == 1;
                        if !single && mark.placement.is_none() {
                            let message = format!(
                                "The fermata of {} has two rows, one for each side. Each needs \
                                 \"placement\".",
                                message::quote(row.of)
                            );
                            errors.push(row.error(BAD, "", message));
                            continue;
                        }
                        if single && mark.placement == Some(crate::schema::Placement::Above) {
                            defaults.push((row.at.clone(), DefaultField::FermataPlacement(i)));
                        }
                    }
                }
                if let AppearanceRow::SpanStyle(span) = style {
                    // The address tells us whether this span can have a label.
                    let label = match targets::kind(&row)
                        .and_then(|kind| span_label(kind.as_str(), None))
                    {
                        Some(SpanLabel::Letter(letter)) => Some(letter),
                        _ => None,
                    };
                    if let Some(text) = span.text.as_deref() {
                        if text == AUTO || Some(text) == label {
                            let label = label.filter(|_| text != AUTO);
                            defaults.push((row.at.clone(), DefaultField::SpanText(i, label)));
                        }
                    }
                    if let Some(pieces) = &span.spread {
                        let normalized = PrintedText::spread(pieces).expect("checked spread");
                        if pieces != &normalized {
                            spreads.push((i, child(&row.at, "spread"), normalized));
                        }
                    }
                }
                rows_to_check.push(row);
            }
        }
        if errors.is_empty() {
            let rows = &rows_to_check;
            pins::check(
                rows,
                &input,
                index,
                &mut notices,
                &mut defaults,
                &mut errors,
            );
            glyphs::check(rows, &input, index, &mut notices, &mut errors);
            if rows.iter().any(|row| row.style.has("order")) {
                errors.extend(presentation::pin_faults(&input));
            }
        }
    }
    if !errors.is_empty() {
        errors.into_iter().for_each(|error| ctx.report(error));
        return Ok(());
    }
    let appearance = document.appearance.as_mut().unwrap();
    for (row, field) in defaults {
        let (at, value) = match field {
            DefaultField::FermataPlacement(_) => ("placement", Some("\"above\"")),
            DefaultField::BeamDepth(_) => ("depth", Some("0 at the first grace note")),
            DefaultField::SpanText(_, label) => ("text", label),
        };
        let at = child(&row, at);
        match value {
            Some(value) => crate::scalar::fixed_default(at, value, ctx),
            None => crate::scalar::default_text(at, ctx),
        }
        match field {
            DefaultField::FermataPlacement(i) => {
                appearance.mark.as_mut().unwrap()[i].placement = None
            }
            DefaultField::BeamDepth(i) => appearance.beam.as_mut().unwrap()[i].depth = None,
            DefaultField::SpanText(i, _) => appearance.span.as_mut().unwrap()[i].text = None,
        }
    }
    for (i, pointer, pieces) in spreads {
        ctx.notice(
            "text_blanks",
            &pointer,
            format_args!(
                "The canonical form writes the blanks between these pieces in another way."
            ),
        );
        appearance.span.as_mut().unwrap()[i].spread = Some(pieces);
    }
    ctx.locate_appearance_notices(appearance);
    for table in ctx.appearance_order.clone() {
        let rows = appearance.table(&table);
        if rows.is_empty() {
            continue;
        }
        let keep: Vec<_> = rows
            .iter()
            .enumerate()
            .filter_map(|(i, row)| {
                (address_is_content(&table) || !only_address(&table, row.fields())).then_some(i)
            })
            .collect();
        if keep.len() != rows.len() {
            ctx.reorder_records(&child("/appearance", &table), &keep);
            appearance.reorder(&table, &keep);
        }
    }
    if appearance.global.is_none()
        && ctx
            .appearance_order
            .iter()
            .all(|table| appearance.table(table).is_empty())
    {
        document.appearance = None;
    }
    for (pointer, event) in notices.finish()? {
        let object = message::quote(&event);
        let place = ctx.index.name(&event).map(|entry| entry.pointer());
        ctx.event = Some(event);
        ctx.notice_with(
            "unprinted_component",
            &pointer,
            format_args!(
                "This row describes something at {object} that is not printed, so it has no effect."
            ),
            place
                .as_deref()
                .map(|place| (place, "the object of the row")),
        );
    }
    ctx.event = None;
    Ok(())
}

enum DefaultField {
    FermataPlacement(usize),
    BeamDepth(usize),
    /// The label of a hammer-on or pull-off, or nothing for the text `${auto}`.
    SpanText(usize, Option<&'static str>),
}

fn part_group(
    row: &Row<'_>,
    part: &PartGroup,
    index: &Index,
    groups: &mut BTreeMap<usize, Vec<(usize, String)>>,
) -> Result<()> {
    let mut parts = part
        .parts
        .iter()
        .map(|name| index.name(name).unwrap().part.unwrap());
    let first = parts.next().unwrap();
    let mut last = first;
    let invalid = |message: &str| row.error(INVALID_PART_GROUP, "", message);
    for part in parts {
        if part != last + 1 {
            return Err(invalid(
                "The parts of a group must follow one another in the order of \"parts\" in \"music\".",
            ));
        }
        last = part;
    }
    for (&start, ends) in groups.range(..=last) {
        for &(end, ref other) in ends {
            let invalid = |message| invalid(message).with_related(other, "the other group");
            if start == first && end == last {
                return Err(invalid("Another group has the same parts."));
            }
            if (start < first && first <= end && end < last)
                || (first < start && start <= last && last < end)
            {
                return Err(invalid(
                    "This group has only some parts of another one. A group must lie inside the other, \
                     or beside it.",
                ));
            }
        }
    }
    groups
        .entry(first)
        .or_default()
        .push((last, row.at.clone()));
    Ok(())
}
