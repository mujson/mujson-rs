//! Provenance for the records emitted by the MusicXML reader.
use super::*;
use mujson_core::codes::{INVALID_PRINTED_TIE, INVALID_TIE};

#[derive(Clone, Copy)]
enum Location {
    Offset(usize),
    Coordinate((usize, usize)),
}

#[derive(Clone, Copy)]
struct Site {
    location: Location,
    mixed_cue: Option<(usize, usize)>,
}

impl Location {
    fn in_source(self, root: Xml<'_, '_>) -> (usize, usize) {
        match self {
            Self::Offset(offset) => xml::location_at(root, offset),
            Self::Coordinate(location) => location,
        }
    }
}

#[derive(Default)]
pub(crate) struct Origins {
    records: BTreeMap<String, Site>,
    names: BTreeMap<String, Site>,
    ties: BTreeMap<(String, String), usize>,
    canonical: Vec<mujson_core::interop::SourcePaths>,
    added_styles: Vec<BTreeMap<String, Site>>,
    pending_styles: BTreeMap<String, Site>,
}

impl Origins {
    pub(super) fn record(&mut self, pointer: String, name: Option<&str>, node: Xml<'_, '_>) {
        self.record_offset(pointer, name, node.range().start);
    }

    pub(super) fn record_offset(&mut self, pointer: String, name: Option<&str>, offset: usize) {
        let site = Site {
            location: Location::Offset(offset),
            mixed_cue: None,
        };
        self.records.entry(pointer).or_insert(site);
        if let Some(name) = name {
            self.names.entry(name.into()).or_insert(site);
        }
    }

    pub(super) fn tie(
        &mut self,
        index: usize,
        ends: (String, String),
        origin: crate::notices::TieOrigin,
    ) {
        self.ties.insert(ends, index);
        self.records.insert(
            format!("/music/spans/tie/{index}"),
            Site {
                location: Location::Coordinate(origin.location),
                mixed_cue: origin.mixed_cue,
            },
        );
    }

    pub(crate) fn tie_location(&self, from: &str, to: &str) -> Option<(usize, usize)> {
        let i = self.ties.get(&(from.into(), to.into()))?;
        match self.records[&format!("/music/spans/tie/{i}")].location {
            Location::Coordinate(location) => Some(location),
            Location::Offset(_) => None,
        }
    }

    pub(super) fn push<T>(
        &mut self,
        rows: &mut Option<Vec<T>>,
        table: &str,
        record: T,
        name: impl FnOnce(&T) -> Option<&str>,
        node: Xml<'_, '_>,
    ) {
        self.push_offset(rows, table, record, name, node.range().start);
    }

    pub(super) fn push_offset<T>(
        &mut self,
        rows: &mut Option<Vec<T>>,
        table: &str,
        record: T,
        name: impl FnOnce(&T) -> Option<&str>,
        offset: usize,
    ) {
        let rows = rows.get_or_insert_with(Vec::new);
        self.record_offset(format!("{table}/{}", rows.len()), name(&record), offset);
        rows.push(record);
    }

    /// Where the source element of a record begins, in bytes.
    pub(super) fn offset(&self, pointer: &str) -> Option<usize> {
        match self.records.get(pointer)?.location {
            Location::Offset(offset) => Some(offset),
            Location::Coordinate(_) => None,
        }
    }

    pub(super) fn retain_rows(
        &mut self,
        table: &str,
        old_len: usize,
        kept: impl IntoIterator<Item = usize>,
    ) {
        let sites: Vec<_> = (0..old_len)
            .map(|index| self.records.remove(&format!("{table}/{index}")))
            .collect();
        for (index, old) in kept.into_iter().enumerate() {
            if let Some(site) = sites[old] {
                self.records.insert(format!("{table}/{index}"), site);
            }
        }
    }

    pub(super) fn name_record(&mut self, pointer: &str, name: &str) {
        if let Some(&site) = self.records.get(pointer) {
            self.names.entry(name.into()).or_insert(site);
        }
    }

    pub(super) fn style(&mut self, table: &str, index: usize, location: (usize, usize)) {
        self.pending_styles.insert(
            format!("/appearance/{table}/{index}"),
            Site {
                location: Location::Coordinate(location),
                mixed_cue: None,
            },
        );
    }

    fn site(&self, pointer: &str) -> Option<Site> {
        let mut original = pointer.to_owned();
        if let Some(&site) = at_ancestor(&self.pending_styles, &original) {
            return Some(site);
        }
        for (paths, sites) in self.canonical.iter().zip(&self.added_styles).rev() {
            original = paths.original(&original);
            if let Some(&site) = at_ancestor(sites, &original) {
                return Some(site);
            }
        }
        at_ancestor(&self.records, &original).copied()
    }

    pub(crate) fn check(
        &mut self,
        document: Document,
        root: Xml<'_, '_>,
    ) -> Result<mujson_core::Read> {
        let style_targets: BTreeMap<_, _> = document
            .appearance
            .iter()
            .flat_map(Appearance::source_targets)
            .filter_map(|(pointer, name)| Some((pointer, *self.names.get(name)?)))
            .collect();
        match mujson_core::interop::check_with_source_paths(document) {
            Ok((read, paths)) => {
                self.canonical.push(paths);
                self.added_styles
                    .push(std::mem::take(&mut self.pending_styles));
                Ok(read)
            }
            Err(refusal) => {
                let mut error = crate::ImportError::from(refusal);
                for diagnostic in &mut error.diagnostics {
                    self.locate(diagnostic, root, &style_targets);
                }
                Err(error)
            }
        }
    }

    /// The source line and column of a record of the checked document.
    pub(crate) fn location(&self, pointer: &str, root: Xml<'_, '_>) -> Option<(usize, usize)> {
        self.site(pointer).map(|site| site.location.in_source(root))
    }

    pub(super) fn source_error(
        &self,
        mut diagnostic: Diagnostic,
        root: Xml<'_, '_>,
    ) -> crate::ImportError {
        self.locate(&mut diagnostic, root, &BTreeMap::new());
        crate::ImportError::from(mujson_core::Refusal::from(diagnostic))
    }

    fn locate(
        &self,
        diagnostic: &mut Diagnostic,
        root: Xml<'_, '_>,
        style_targets: &BTreeMap<String, Site>,
    ) {
        let site = self
            .site(&diagnostic.pointer)
            .or_else(|| at_ancestor(style_targets, &diagnostic.pointer).copied());
        let Some(site) = site else { return };
        diagnostic.origin = mujson_core::DiagnosticOrigin::MusicXml;
        diagnostic.location = Some(site.location.in_source(root));
        for related in &mut diagnostic.related {
            let site = self.site(&related.pointer);
            related.location = site.map(|site| site.location.in_source(root));
        }
        // A refused tie is a fault of the source, with a code of the importer.
        if diagnostic.pointer.starts_with("/music/spans/tie/")
            && matches!(diagnostic.code, INVALID_PRINTED_TIE | INVALID_TIE)
        {
            diagnostic.location = site.mixed_cue.or(diagnostic.location);
            diagnostic.code = if site.mixed_cue.is_some() || diagnostic.code == INVALID_TIE {
                UNSUPPORTED_MUSICXML_TIE_SEMANTICS
            } else {
                INVALID_MUSICXML_TIE
            };
            if let Some(message) = diagnostic
                .location
                .filter(|_| diagnostic.code == INVALID_MUSICXML_TIE)
                .and_then(|location| broken_tie(note_at(root, location)?))
            {
                diagnostic.message = message;
            }
            diagnostic.pointer.clear();
        }
    }
}

/// The note at a place of the source, or around it.
fn note_at<'a, 'i>(root: Xml<'a, 'i>, location: (usize, usize)) -> Option<Xml<'a, 'i>> {
    let elements: Vec<_> = root.descendants().filter(Xml::is_element).collect();
    let index = elements.partition_point(|row| xml::location(*row) < location);
    elements
        .get(index)?
        .ancestors()
        .find(|row| row.has_tag_name("note"))
}

/// Says with the pitches of the source why the tie that starts at a note does not reach its end.
pub(super) fn broken_tie(note: Xml<'_, '_>) -> Option<String> {
    let spelled = |note: Xml<'_, '_>| {
        let pitch = child(note, "pitch")?;
        let alter = match value(pitch, "alter") {
            Some("1") => "#",
            Some("2") => "##",
            Some("-1") => "b",
            Some("-2") => "bb",
            _ => "",
        };
        Some((
            format!("{}{alter}", value(pitch, "step")?),
            value(pitch, "octave")?.to_owned(),
        ))
    };
    let (step, octave) = spelled(note)?;
    let measure = note.parent_element()?;
    let voice = value(note, "voice");
    let mut later = note
        .next_siblings()
        .skip(1)
        .chain(
            measure
                .next_siblings()
                .skip(1)
                .flat_map(|bar| bar.children()),
        )
        .filter(|row| row.has_tag_name("note") && value(*row, "voice") == voice)
        .skip_while(|row| child(*row, "chord").is_some());
    let next = later.next()?;
    let mut heads = vec![next];
    heads.extend(later.take_while(|row| child(*row, "chord").is_some()));
    let pitches: Vec<_> = heads.into_iter().filter_map(spelled).collect();
    let same = pitches.contains(&(step.clone(), octave.clone()));
    let far = pitches
        .iter()
        .any(|(other, height)| *other == step && *height != octave);
    let reason = if pitches.is_empty() {
        "its voice goes on with a rest".to_owned()
    } else if same {
        "the next one in its voice does not begin where this note ends".to_owned()
    } else if far {
        "its voice continues with the same letter in another octave. Check the octaves \
         and any octave lines between the notes"
            .to_owned()
    } else {
        let list: Vec<_> = pitches
            .iter()
            .map(|(step, octave)| format!("{step}{octave}"))
            .collect();
        format!("its voice goes on with {}", list.join(" "))
    };
    Some(format!(
        "The tie from {step}{octave} does not reach another {step}{octave}: {reason}. A \
         tie joins a note to the next one of its pitch"
    ))
}

fn at_ancestor<'a>(sites: &'a BTreeMap<String, Site>, mut pointer: &str) -> Option<&'a Site> {
    loop {
        if let Some(site) = sites.get(pointer) {
            return Some(site);
        }
        pointer = pointer.rsplit_once('/')?.0;
    }
}

pub(super) fn escape(key: &str) -> String {
    key.replace('~', "~0").replace('/', "~1")
}
