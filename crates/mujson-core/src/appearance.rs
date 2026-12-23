//! Admission and semantic checks for the written appearance tables.
use crate::budget::Findings;
use crate::codes::*;
mod glyphs;
mod pins;
mod text;
pub(crate) use text::normalize as normalize_text;
mod targets;
pub(crate) use glyphs::notehead_glyph;
pub(crate) use targets::clef_at;

use crate::decode::{Context, Result};
use crate::derivations::{presentation, Inputs};
use crate::input::child;
use crate::printed_text::PrintedText;
use crate::schema::{AppearanceRow, PartGroup};
use crate::Document;
use crate::{Diagnostic, Index, RouteModel};
use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet};

const BAD: &str = INVALID_APPEARANCE_PROPERTIES;
const REF: &str = INVALID_APPEARANCE_REFERENCE;

struct Row<'a> {
    at: String,
    style: AppearanceRow<'a>,
    of: &'a str,
    target_path: &'a str,
}

impl Row<'_> {
    fn error(&self, code: &'static str, field: &str, message: &'static str) -> Diagnostic {
        let path = if field.is_empty() {
            self.at.clone()
        } else {
            child(&self.at, field)
        };
        Diagnostic::error(code, &path, message)
    }

    fn require(
        &self,
        applies: bool,
        code: &'static str,
        field: &str,
        message: &'static str,
    ) -> Result<()> {
        if applies {
            Ok(())
        } else {
            Err(self.error(code, field, message))
        }
    }

    fn fields(&self, fields: &[&str], applies: bool) -> Result<()> {
        for &field in fields {
            self.require(
                applies || !self.style.has(field),
                BAD,
                field,
                "This field does not apply to the addressed graphic",
            )?;
        }
        Ok(())
    }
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
pub(crate) fn only_address(table: &str, fields: &serde_json::Map<String, Value>) -> bool {
    fields
        .keys()
        .all(|field| field == "of" || AppearanceRow::subkeys(table).contains(&field.as_str()))
}

pub(crate) fn check_source_row(fields: &serde_json::Map<String, Value>, path: &str) -> Result<()> {
    if let Some((table, i)) = path
        .strip_prefix("/appearance/")
        .and_then(|path| path.split_once('/'))
    {
        if i.parse::<usize>().is_ok() {
            if table == "shared_stem"
                && fields
                    .get("items")
                    .and_then(Value::as_array)
                    .is_some_and(|items| items.len() != 2)
            {
                return Err(Diagnostic::error(
                    INVALID_SHARED_STEM,
                    path,
                    "A shared stem needs exactly two items",
                ));
            }
            if !address_is_content(table) && only_address(table, fields) {
                return Err(Diagnostic::error(
                    BAD,
                    path,
                    "An appearance address needs a style or choice",
                ));
            }
        }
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
    {
        let index = &ctx.index;
        let cache = crate::derivations::Cache::new(document, index);
        let input = Inputs::from_records(document, index, routes, extents, &cache);
        let mut rows_to_check = Vec::new();
        let mut seen = BTreeSet::new();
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
                let of = style.of().unwrap_or_default();
                let target_path = index.name(of).map_or("", |name| name.pointer.as_str());
                let row = Row {
                    at,
                    style,
                    of,
                    target_path,
                };
                match style {
                    AppearanceRow::PartGroup(part) => part_group(&row, part, index, &mut groups)?,
                    AppearanceRow::SharedStemStyle(_) => {}
                    _ => row.require(
                        seen.insert((table, style.address())),
                        BAD,
                        "",
                        "Two appearance rows address the same graphic",
                    )?,
                }
                targets::check(&row, routes, &input, index)?;
                if let AppearanceRow::MarkStyle(mark) = style {
                    if mark.mark == crate::schema::MarkKind::Fermata {
                        let single = fermatas[of] == 1;
                        row.require(
                            single || mark.placement.is_some(),
                            BAD,
                            "",
                            "Each of two fermata rows requires its placement",
                        )?;
                        if single && mark.placement == Some(crate::schema::Placement::Above) {
                            defaults.push((row.at.clone(), DefaultField::FermataPlacement(i)));
                        }
                    }
                }
                if let AppearanceRow::SpanStyle(span) = style {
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
        pins::check(&rows_to_check, &input, index, &mut notices, &mut defaults)?;
        glyphs::check(&rows_to_check, &input, index, &mut notices)?;
        if rows_to_check.iter().any(|row| row.style.has("order")) {
            presentation::check_pins(&input)?;
        }
    }
    let appearance = document.appearance.as_mut().unwrap();
    for (row, field) in defaults {
        ctx.notice("fixed_default", &child(&row, field.name()));
        match field {
            DefaultField::FermataPlacement(i) => {
                appearance.mark.as_mut().unwrap()[i].placement = None
            }
            DefaultField::BeamDepth(i) => appearance.beam.as_mut().unwrap()[i].depth = None,
        }
    }
    for (i, pointer, pieces) in spreads {
        ctx.notice("text_blanks", &pointer);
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
                let keys = AppearanceRow::subkeys(&table);
                (matches!(
                    table.as_str(),
                    "shared_stem" | "part_group" | "position" | "display_staff"
                ) || row
                    .fields()
                    .any(|field| field != "of" && !keys.contains(&field)))
                .then_some(i)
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
        ctx.event = Some(event);
        ctx.notice("unprinted_component", &pointer);
    }
    ctx.event = None;
    Ok(())
}

enum DefaultField {
    FermataPlacement(usize),
    BeamDepth(usize),
}

impl DefaultField {
    fn name(&self) -> &'static str {
        match self {
            Self::FermataPlacement(_) => "placement",
            Self::BeamDepth(_) => "depth",
        }
    }
}

fn part_group(
    row: &Row<'_>,
    part: &PartGroup,
    index: &Index,
    groups: &mut BTreeMap<usize, Vec<usize>>,
) -> Result<()> {
    let mut parts = part
        .parts
        .iter()
        .map(|name| index.name(name).unwrap().part.unwrap());
    let first = parts.next().unwrap();
    let mut last = first;
    let invalid = || {
        row.error(
            INVALID_PART_GROUP,
            "",
            "Groups require consecutive Parts and may only be disjoint or nested",
        )
    };
    for part in parts {
        if part != last + 1 {
            return Err(invalid());
        }
        last = part;
    }
    for (&start, ends) in groups.range(..=last) {
        if ends.iter().any(|&end| {
            (start == first && end == last)
                || (start < first && first <= end && end < last)
                || (first < start && start <= last && last < end)
        }) {
            return Err(invalid());
        }
    }
    groups.entry(first).or_default().push(last);
    Ok(())
}
