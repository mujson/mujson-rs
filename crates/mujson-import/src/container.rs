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
            "A name in this archive is empty or contains a colon, backslash, null character or \
             invalid path. Use relative paths without empty, dot or double dot segments",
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
            "The file {} is too large when unpacked",
            entry.name
        )));
    }
    let mut data = Vec::new();
    entry
        .reader()
        .take(limit as u64 + 1)
        .read_to_end(&mut data)
        .map_err(|e| invalid(format!("Could not unpack {}: {e}", entry.name)))?;
    if data.len() > limit {
        return Err(resource(format!(
            "The file {} is too large when unpacked",
            entry.name
        )));
    }
    if data.len() as u64 != entry.uncompressed_size || crc32fast::hash(&data) != entry.crc32 {
        return Err(invalid(format!(
            "The size or checksum of {} is wrong. Save the score again",
            entry.name
        )));
    }
    Ok(data)
}
fn root_path(text: &str) -> Result<String, ImportError> {
    let doc = xml::parse_bounded(text, MAX_CONTAINER, MAX_CONTAINER_NODES)?;
    let root = doc.root_element();
    if !root.has_tag_name("container") {
        return Err(invalid(
            "Use container as the outer element of META-INF/container.xml in this archive",
        ));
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
            .ok_or_else(|| invalid("List the path of every score in container.xml"))?;
        path(name, false)?;
        let music = row.attribute("media-type").is_none_or(|m| m == SCORE_MIME);
        if i == 0 && !music {
            return Err(invalid("List the MusicXML score first in container.xml"));
        }
        if music && chosen.replace(name.to_owned()).is_some() {
            return Err(unsupported(
                "This archive lists several scores. Save the score you want as a single MusicXML \
                 file",
            ));
        }
    }
    chosen.ok_or_else(|| invalid("List the MusicXML score in container.xml"))
}
fn reject_manifest_text(node: roxmltree::Node<'_, '_>, element: &str) -> Result<(), ImportError> {
    if node
        .children()
        .any(|child| child.is_text() && child.text().is_some_and(|text| !text.trim().is_empty()))
    {
        let message = if element == "rootfile" {
            "The entry for a score in container.xml must have no text inside it".to_owned()
        } else {
            format!("The {element} in container.xml contains unexpected text. Save the score again")
        };
        return Err(invalid(message));
    }
    Ok(())
}

fn member_limit() -> ImportError {
    resource(format!(
        "This archive contains more than {MAX_MEMBERS} files"
    ))
}

#[cfg(test)]
pub(super) fn rootfile(bytes: &[u8]) -> Result<(String, Vec<u8>), ImportError> {
    unpack(bytes, false).map(|file| (file.name, file.data))
}

pub(crate) struct ScoreFile {
    pub name: String,
    pub data: Vec<u8>,
    pub muse: bool,
    pub style: Option<Vec<u8>>,
}

pub(crate) fn unpack(bytes: &[u8], detect: bool) -> Result<ScoreFile, ImportError> {
    if bytes.len() > MAX_XML_BYTES {
        return Err(resource("This compressed score exceeds the size limit"));
    }
    if bytes.starts_with(b"PK\x07\x08") {
        return Err(unsupported(
            "This archive is split across volumes. Save the score in a single archive",
        ));
    }
    // Inspect the footer through the library's public parser before allocating its index.
    let end = EndOfCentralDirectoryRecord::find_in_block(bytes).ok_or_else(|| {
        invalid("The list of files in this archive is missing or damaged. Save the score again")
    })?;
    let footer = &end.inner;
    if footer.disk_nbr != 0
        || footer.dir_disk_nbr != 0
        || footer.dir_records_this_disk != footer.directory_records
    {
        return Err(unsupported(
            "This archive is split across volumes. Save the score in a single archive",
        ));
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
            "Save this score as MusicXML or as a ZIP file without ZIP64",
        ));
    }
    let directory = u64::from(footer.directory_offset);
    if directory
        .checked_add(u64::from(footer.directory_size))
        .is_none_or(|p| p > end.offset)
    {
        return Err(invalid(
            "The list of files points outside this archive. Save the score again",
        ));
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
            return Err(invalid("Two files in the archive have the same name"));
        }
        path(&entry.name, entry.kind() == EntryKind::Directory)?;
        if entry.kind() == EntryKind::Symlink {
            return Err(unsupported(
                "This archive contains a link. Put the score file itself in the archive",
            ));
        }
        if entry.flags & (1 | 64 | 8192) != 0 {
            return Err(unsupported(
                "This archive contains an encrypted file. Save it without encryption",
            ));
        }
        if !matches!(entry.method, Method::Store | Method::Deflate) {
            return Err(unsupported(
                "Save the archive without compression or use Deflate",
            ));
        }
        // Validate before the library constructs a byte-slice cursor (which otherwise can panic).
        let offset = usize::try_from(entry.header_offset)
            .ok()
            .filter(|p| *p < bytes.len())
            .ok_or_else(|| {
                invalid("A file header is missing from this archive. Save the score again")
            })?;
        let mut input = Partial::new(&bytes[offset..]);
        let local = LocalFileHeader::parser(&mut input).map_err(|_| {
            invalid("A file header in this archive is damaged. Save the score again")
        })?;
        let local_name = std::str::from_utf8(&local.name).map_err(|_| {
            unsupported(
                "A file name in this archive is not in UTF-8. Save the archive with file names in \
             UTF-8",
            )
        })?;
        if local_name != entry.name || local.method != entry.method || local.flags != entry.flags {
            return Err(invalid(
                "Two descriptions of the same file in this archive disagree. Save the score \
                 again",
            ));
        }
        if local.compressed_size == u32::MAX || local.uncompressed_size == u32::MAX {
            return Err(unsupported(
                "This archive uses ZIP64. Save the score as uncompressed MusicXML",
            ));
        }
        if entry.flags & 8 == 0
            && (u64::from(local.compressed_size) != entry.compressed_size
                || u64::from(local.uncompressed_size) != entry.uncompressed_size
                || local.crc32 != entry.crc32)
        {
            return Err(invalid(
                "The archive gives two different sizes or checksums for one file. Save the score \
             again",
            ));
        }
        let data_start = (bytes.len() - input.len()) as u64;
        let data_end = data_start
            .checked_add(entry.compressed_size)
            .filter(|p| *p <= directory)
            .ok_or_else(|| {
                invalid("This archive gives the wrong position for a file. Save the score again")
            })?;
        ranges.push((entry.header_offset, data_end));
        if entry.name == "mimetype"
            && (entry.header_offset != 0
                || entry.method != Method::Store
                || !local.extra.is_empty())
        {
            return Err(invalid(
                "Put the mimetype file first in the archive, uncompressed and without extra \
                 fields in its local header",
            ));
        }
    }
    ranges.sort_unstable();
    if ranges.windows(2).any(|r| r[0].1 > r[1].0) {
        return Err(invalid(
            "Two files overlap in this archive. Save the score again as uncompressed MusicXML",
        ));
    }
    if detect {
        let mut scores = archive
            .entries()
            .filter(|e| e.name.ends_with(".mscx") && !e.name.starts_with("Excerpts/"));
        if let Some(entry) = scores.next() {
            if scores.next().is_some() || entry.kind() != EntryKind::File {
                return Err(xml::failure(
                    INVALID_MUSESCORE,
                    None,
                    "Save just one main score in the MuseScore archive",
                ));
            }
            let data = read_member(&entry, MAX_XML_BYTES)?;
            let style = archive
                .entries()
                .find(|e| e.name == "score_style.mss")
                .map(|sheet| read_member(&sheet, MAX_XML_BYTES - data.len()))
                .transpose()?;
            return Ok(ScoreFile {
                name: entry.name.to_string(),
                data,
                muse: true,
                style,
            });
        }
    }
    if let Some(entry) = archive.entries().find(|e| e.name == "mimetype") {
        if entry.kind() != EntryKind::File || read_member(&entry, MXL_MIME.len())? != MXL_MIME {
            return Err(invalid(
                "The archive gives the wrong file type. Save it as compressed MusicXML",
            ));
        }
    }
    let entry = archive
        .entries()
        .find(|e| e.name == CONTAINER)
        .ok_or_else(|| {
            invalid("The archive has no META-INF/container.xml to say where the score is. Save the score \
             again")
        })?;
    if entry.kind() != EntryKind::File {
        return Err(invalid(
            "The archive needs a file named META-INF/container.xml",
        ));
    }
    let data = read_member(&entry, MAX_CONTAINER)?;
    let text = std::str::from_utf8(&data).map_err(|_| invalid("Save container.xml in UTF-8"))?;
    let name = root_path(text)?;
    let entry = archive.entries().find(|e| e.name == name).ok_or_else(|| {
        invalid("The score listed in the archive is missing. Save the score again")
    })?;
    if entry.kind() != EntryKind::File {
        return Err(invalid("The score listed in the archive must be a file"));
    }
    let data = read_member(&entry, MAX_XML_BYTES)?;
    if data.starts_with(b"PK") {
        return Err(unsupported(
            "This archive contains another archive. Save the score as uncompressed MusicXML",
        ));
    }
    Ok(ScoreFile {
        name,
        data,
        muse: false,
        style: None,
    })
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
