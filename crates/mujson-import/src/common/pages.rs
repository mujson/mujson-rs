use super::*;
use crate::{ImportOptions, PageTextsFromMetadata};
pub(crate) fn page_texts(metadata: &Metadata, options: ImportOptions) -> Option<Vec<PageText>> {
    if options.page_texts_from_metadata == PageTextsFromMetadata::No {
        return None;
    }
    let mut rows = Vec::new();
    let nonblank = |text: &&String| !mujson_core::blank_printed_text(text);
    if let Some(title) = metadata
        .movement_title
        .as_ref()
        .filter(nonblank)
        .or_else(|| metadata.title.as_ref().filter(nonblank))
    {
        rows.push(PageText {
            id: None,
            role: PageRole::Title,
            text: xml::text(title),
        });
    }
    if let Some((movement, work)) = metadata
        .movement_title
        .as_ref()
        .zip(metadata.title.as_ref())
    {
        if nonblank(&movement) && nonblank(&work) && movement.trim() != work.trim() {
            rows.push(PageText {
                id: None,
                role: PageRole::Subtitle,
                text: xml::text(work),
            });
        }
    }
    for creator in metadata.creators.iter().flatten() {
        let role = creator
            .role
            .as_ref()
            .map(|role| role.trim().to_ascii_lowercase());
        if let Some(role @ ("composer" | "lyricist")) =
            role.as_deref().filter(|_| nonblank(&&creator.text))
        {
            rows.push(PageText {
                id: None,
                role: role.parse().expect("supported page-text role"),
                text: xml::text(&creator.text),
            });
        }
    }
    (!rows.is_empty()).then_some(rows)
}
pub(crate) fn append(
    text: &mut mujson_core::PrintedText,
    raw: &str,
    emphasis: mujson_core::Emphasis,
) {
    let mut start = 0;
    for (offset, character) in raw.char_indices() {
        if let Some(glyph) = mujson_core::interop::printed_glyph_at(character) {
            text.push_text(&raw[start..offset], emphasis);
            text.push_glyph(glyph);
            start = offset + character.len_utf8();
        }
    }
    text.push_text(&raw[start..], emphasis);
}
