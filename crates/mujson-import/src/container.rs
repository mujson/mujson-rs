//! A bounded container adapter over a mature ZIP reader, not a second music parser.
use crate::codes::*;
use crate::{xml, ImportError, MAX_XML_BYTES};
use rc_zip_sync::{
    rc_zip::{
        self,
        parse::{
            CentralDirectoryFileHeader, EndOfCentralDirectory64Locator,
            EndOfCentralDirectoryRecord, LocalFileHeader, Method,
        },
        EntryKind,
    },
    ReadZip,
};
use std::{collections::BTreeSet, io::Read};
use winnow::Partial;
const CONTAINER: &str = "META-INF/container.xml";
const SCORE_MIME: &str = "application/vnd.recordare.musicxml+xml";
const MXL_MIME: &[u8] = b"application/vnd.recordare.musicxml";
const MAX_MEMBERS: usize = 4096;
const MAX_CONTAINER: usize = 256 * 1024;
const MAX_CONTAINER_NODES: u32 = 16_384;

fn invalid(message: impl Into<String>) -> ImportError {
    xml::failure(INVALID_MXL, None, message)
}
fn unsupported(message: impl Into<String>) -> ImportError {
    xml::failure(UNSUPPORTED_MXL_CONTAINER, None, message)
}
fn resource(message: impl Into<String>) -> ImportError {
    xml::failure(MXL_RESOURCE_LIMIT, None, message)
}
fn zip_error(error: rc_zip::Error) -> ImportError {
    if matches!(error, rc_zip::Error::Unsupported(_)) {
        unsupported(error.to_string())
    } else {
        invalid(error.to_string())
    }
}
fn path(name: &str, directory: bool) -> Result<(), ImportError> {
    let name = if directory {
        name.strip_suffix('/').unwrap_or(name)
    } else {
        name
    };
    if name.is_empty()
        || name.contains(['\\', '\0', ':'])
        || name
            .split('/')
            .any(|p| p.is_empty() || p == "." || p == "..")
    {
        return Err(invalid(
            "MXL paths must be unambiguous relative UTF-8 paths",
        ));
    }
    Ok(())
}
fn read_member(
    entry: &rc_zip_sync::EntryHandle<'_, &[u8]>,
    limit: usize,
) -> Result<Vec<u8>, ImportError> {
    if entry.uncompressed_size > limit as u64 {
        return Err(resource(format!(
            "Member {} exceeds its expanded limit",
            entry.name
        )));
    }
    let mut data = Vec::new();
    entry
        .reader()
        .take(limit as u64 + 1)
        .read_to_end(&mut data)
        .map_err(|e| invalid(format!("Member {}: {e}", entry.name)))?;
    if data.len() > limit {
        return Err(resource(format!(
            "Member {} exceeds its actual expanded limit",
            entry.name
        )));
    }
    if data.len() as u64 != entry.uncompressed_size || crc32fast::hash(&data) != entry.crc32 {
        return Err(invalid(format!(
            "Member {} has an invalid size or CRC32",
            entry.name
        )));
    }
    Ok(data)
}
fn root_path(text: &str) -> Result<String, ImportError> {
    let doc = xml::parse_bounded(text, MAX_CONTAINER, MAX_CONTAINER_NODES)?;
    let root = doc.root_element();
    if !root.has_tag_name("container") {
        return Err(invalid("Expected the MusicXML container element"));
    }
    xml::shape(root, &["rootfiles"], &[])?;
    reject_manifest_text(root, "container")?;
    let files = xml::required(root, "rootfiles")?;
    xml::shape(files, &["rootfile"], &[])?;
    reject_manifest_text(files, "rootfiles")?;
    let mut chosen = None;
    for (i, row) in files
        .children()
        .filter(roxmltree::Node::is_element)
        .enumerate()
    {
        xml::shape(row, &[], &["full-path", "media-type"])?;
        reject_manifest_text(row, "rootfile")?;
        let name = row
            .attribute("full-path")
            .ok_or_else(|| invalid("Every rootfile needs full-path"))?;
        path(name, false)?;
        let music = row.attribute("media-type").is_none_or(|m| m == SCORE_MIME);
        if i == 0 && !music {
            return Err(invalid("The first rootfile must identify MusicXML"));
        }
        if music && chosen.replace(name.to_owned()).is_some() {
            return Err(unsupported(
                "Multiple MusicXML rootfiles are outside this import profile",
            ));
        }
    }
    chosen.ok_or_else(|| invalid("A MusicXML rootfile is required"))
}
fn reject_manifest_text(node: roxmltree::Node<'_, '_>, element: &str) -> Result<(), ImportError> {
    if node
        .children()
        .any(|child| child.is_text() && child.text().is_some_and(|text| !text.trim().is_empty()))
    {
        let message = if element == "rootfile" {
            "rootfile is an empty marker, not text content".to_owned()
        } else {
            format!("{element} contains unexpected character data")
        };
        return Err(invalid(message));
    }
    Ok(())
}

fn member_limit() -> ImportError {
    resource(format!("MXL has more than {MAX_MEMBERS} members"))
}

pub(super) fn rootfile(bytes: &[u8]) -> Result<(String, Vec<u8>), ImportError> {
    if bytes.len() > MAX_XML_BYTES {
        return Err(resource("MXL exceeds the byte budget"));
    }
    if bytes.starts_with(b"PK\x07\x08") {
        return Err(unsupported("Multi-volume ZIP is not supported"));
    }
    // Inspect the footer through the library's public parser before allocating its index.
    let end = EndOfCentralDirectoryRecord::find_in_block(bytes)
        .ok_or_else(|| invalid("Missing or corrupt ZIP directory"))?;
    let footer = &end.inner;
    if footer.disk_nbr != 0
        || footer.dir_disk_nbr != 0
        || footer.dir_records_this_disk != footer.directory_records
    {
        return Err(unsupported("Multi-volume ZIP is not supported"));
    }
    if footer.directory_records == u16::MAX
        || footer.directory_size == u32::MAX
        || footer.directory_offset == u32::MAX
        || (end.offset as usize)
            .checked_sub(EndOfCentralDirectory64Locator::LENGTH)
            .is_some_and(|start| {
                EndOfCentralDirectory64Locator::parser(&mut Partial::new(&bytes[start..])).is_ok()
            })
    {
        return Err(unsupported(
            "ZIP64 metadata is outside this bounded container profile",
        ));
    }
    let directory = u64::from(footer.directory_offset);
    if directory
        .checked_add(u64::from(footer.directory_size))
        .is_none_or(|p| p > end.offset)
    {
        return Err(invalid("ZIP directory is outside the archive"));
    }
    if usize::from(footer.directory_records) > MAX_MEMBERS {
        return Err(member_limit());
    }
    // rc-zip locates the directory relative to the footer to account for padding.
    // Count its borrowed headers too, since the advertised count can wrap.
    let start = (end.offset - u64::from(footer.directory_size)) as usize;
    let mut headers = Partial::new(&bytes[start..]);
    if (0..=MAX_MEMBERS).all(|_| CentralDirectoryFileHeader::parser(&mut headers).is_ok()) {
        return Err(member_limit());
    }
    let archive = bytes.read_zip().map_err(zip_error)?;
    let mut names = BTreeSet::new();
    let mut ranges = vec![];
    for (i, entry) in archive.entries().enumerate() {
        if i >= MAX_MEMBERS {
            return Err(member_limit());
        }
        if !names.insert(entry.name.clone()) {
            return Err(invalid("Duplicate ZIP member identity"));
        }
        path(&entry.name, entry.kind() == EntryKind::Directory)?;
        if entry.kind() == EntryKind::Symlink {
            return Err(unsupported("MXL links are not supported"));
        }
        if entry.flags & (1 | 64 | 8192) != 0 {
            return Err(unsupported("Encrypted ZIP members are not supported"));
        }
        if !matches!(entry.method, Method::Store | Method::Deflate) {
            return Err(unsupported(
                "Only Stored and Deflate ZIP members are supported",
            ));
        }
        // Validate before the library constructs a byte-slice cursor (which otherwise can panic).
        let offset = usize::try_from(entry.header_offset)
            .ok()
            .filter(|p| *p < bytes.len())
            .ok_or_else(|| invalid("ZIP member header is outside the archive"))?;
        let mut input = Partial::new(&bytes[offset..]);
        let local = LocalFileHeader::parser(&mut input)
            .map_err(|_| invalid("Corrupt ZIP member header"))?;
        let local_name = std::str::from_utf8(&local.name)
            .map_err(|_| unsupported("Only UTF-8 ZIP member names are supported"))?;
        if local_name != entry.name || local.method != entry.method || local.flags != entry.flags {
            return Err(invalid("ZIP local and central member identities disagree"));
        }
        if local.compressed_size == u32::MAX || local.uncompressed_size == u32::MAX {
            return Err(unsupported(
                "ZIP64 members are outside this bounded container profile",
            ));
        }
        if entry.flags & 8 == 0
            && (u64::from(local.compressed_size) != entry.compressed_size
                || u64::from(local.uncompressed_size) != entry.uncompressed_size
                || local.crc32 != entry.crc32)
        {
            return Err(invalid("ZIP local and central sizes or CRC32 disagree"));
        }
        let data_start = (bytes.len() - input.len()) as u64;
        let data_end = data_start
            .checked_add(entry.compressed_size)
            .filter(|p| *p <= directory)
            .ok_or_else(|| invalid("ZIP member data is outside the local-file region"))?;
        ranges.push((entry.header_offset, data_end));
        if entry.name == "mimetype"
            && (entry.header_offset != 0
                || entry.method != Method::Store
                || !local.extra.is_empty())
        {
            return Err(invalid(
                "MXL mimetype must be the first Stored member without a local extra field",
            ));
        }
    }
    ranges.sort_unstable();
    if ranges.windows(2).any(|r| r[0].1 > r[1].0) {
        return Err(invalid("Overlapping ZIP members are ambiguous"));
    }
    if let Some(entry) = archive.entries().find(|e| e.name == "mimetype") {
        if entry.kind() != EntryKind::File || read_member(&entry, MXL_MIME.len())? != MXL_MIME {
            return Err(invalid("Incorrect MXL mimetype"));
        }
    }
    let entry = archive
        .entries()
        .find(|e| e.name == CONTAINER)
        .ok_or_else(|| invalid("Missing META-INF/container.xml"))?;
    if entry.kind() != EntryKind::File {
        return Err(invalid("container.xml must be a regular member"));
    }
    let data = read_member(&entry, MAX_CONTAINER)?;
    let text = std::str::from_utf8(&data).map_err(|_| invalid("container.xml must be UTF-8"))?;
    let name = root_path(text)?;
    let entry = archive
        .entries()
        .find(|e| e.name == name)
        .ok_or_else(|| invalid("Declared MusicXML root member is missing"))?;
    if entry.kind() != EntryKind::File {
        return Err(invalid("MusicXML root must be a regular member"));
    }
    let data = read_member(&entry, MAX_XML_BYTES)?;
    if data.starts_with(b"PK") {
        return Err(unsupported("Nested containers are not supported"));
    }
    Ok((name, data))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn refuses_character_data_at_each_manifest_level() {
        for text in [
            "<container>unexpected<rootfiles><rootfile full-path='score.xml'/></rootfiles></container>",
            "<container><rootfiles><![CDATA[unexpected]]><rootfile full-path='score.xml'/></rootfiles></container>",
            "<container><rootfiles><rootfile full-path='score.xml'>unexpected</rootfile></rootfiles></container>",
        ] {
            assert_eq!(root_path(text).unwrap_err().code(), INVALID_MXL);
        }
        let manifest = "<container>\n <rootfiles>\t<rootfile full-path='score.xml'> </rootfile></rootfiles></container>";
        assert_eq!(root_path(manifest).unwrap(), "score.xml");
    }

    fn directory(records: usize, declared: u16) -> Vec<u8> {
        let mut bytes = vec![];
        for _ in 0..records {
            bytes.extend_from_slice(b"PK\x01\x02");
            bytes.extend_from_slice(&[0; 42]);
        }
        let size = (bytes.len() as u32).to_le_bytes();
        bytes.extend_from_slice(b"PK\x05\x06");
        bytes.extend_from_slice(&[0; 4]);
        bytes.extend_from_slice(&declared.to_le_bytes());
        bytes.extend_from_slice(&declared.to_le_bytes());
        bytes.extend_from_slice(&size);
        bytes.extend_from_slice(&[0; 6]);
        bytes
    }

    #[test]
    fn enforces_the_member_budget_before_opening_the_zip_index() {
        for archive in [
            directory(1, MAX_MEMBERS as u16 + 1),
            directory(MAX_MEMBERS + 1, 1),
        ] {
            assert_eq!(rootfile(&archive).unwrap_err().code(), MXL_RESOURCE_LIMIT);
        }
    }
}
