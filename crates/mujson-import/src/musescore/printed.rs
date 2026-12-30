//! Text fragments stored as a mixture of escaped markup and XML children.
use super::*;
use mujson_core::PrintedText;

fn walk(n: Xml<'_, '_>, out: &mut PrintedText, face: &mut typeface::Face) -> Result<()> {
    for piece in n.children() {
        let emphasis = typeface::emphasis(face.flags);
        if piece.is_text() {
            let raw = piece.text().unwrap_or("");
            // Indentation between child elements belongs to the XML writer.
            let ink = raw.rsplit_once('\n').map_or(raw, |(before, after)| {
                if before.trim().is_empty() {
                    after.trim_start()
                } else {
                    raw
                }
            });
            if ink.chars().any(|c| c.is_alphanumeric()) {
                let pt = face.points.unwrap_or(10.);
                let first = *face.first_points.get_or_insert(pt);
                face.mixed |= crate::common::words::relative_size(pt / 10.)
                    != crate::common::words::relative_size(first / 10.);
            }
            common::pages::append(out, ink, emphasis);
            continue;
        }
        match piece.tag_name().name() {
            "sym" => {
                let name = piece.text().unwrap_or("").trim();
                match name {
                    "noSym" => continue,
                    "space" => {
                        out.push_text(" ", emphasis);
                        continue;
                    }
                    _ => {}
                }
                let g = mujson_core::printed_glyph(name)
                    .ok_or_else(|| at(n, UNSUP, format!("Check the printed symbol {name}")))?;
                out.push_glyph(g);
                continue;
            }
            "font" => {
                if let Some(size) = piece.attribute("size").and_then(typeface::points) {
                    face.points = Some(size)
                }
                continue;
            }
            "i" | "b" => {
                let bit = if piece.has_tag_name("b") { 1 } else { 2 };
                if piece.children().next().is_none() {
                    face.flags ^= bit;
                    continue;
                }
                let old = face.flags;
                face.flags |= bit;
                walk(piece, out, face)?;
                face.flags = old;
                continue;
            }
            _ => (),
        }
        walk(piece, out, face)?;
    }
    Ok(())
}

pub(super) fn read(n: Xml<'_, '_>, face: &mut typeface::Face) -> Result<PrintedText> {
    let mut text = PrintedText::default();
    if let Some(raw) = n
        .text()
        .filter(|s| s.contains('<') && elements(n).next().is_none())
    {
        let snippet = format!("<run>{raw}</run>");
        if let Ok(doc) = roxmltree::Document::parse(&snippet) {
            walk(doc.root_element(), &mut text, face)?;
        } else {
            common::pages::append(&mut text, raw, typeface::emphasis(face.flags));
        }
    } else {
        walk(n, &mut text, face)?;
    }
    Ok(text.tidy())
}
