/// Choices made when reading MusicXML. The resulting MuJSON score stores the
/// content these choices produce, not the choices themselves.
///
/// Start with `let mut options = ImportOptions::default();` and set individual
/// fields, for example `options.hidden_notes = HiddenNotes::Show;`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[non_exhaustive]
pub struct ImportOptions {
    /// What to do with hidden notes that sound and are not playback copies
    /// (`--hidden-notes`, default `refuse`).
    pub hidden_notes: HiddenNotes,
    /// Which staff a voice that moves between staves belongs to
    /// (`--voice-home-staff`, default `majority`).
    pub voice_home_staff: VoiceHomeStaff,
    /// What to do with harmonic analysis labels such as Roman numerals
    /// (`--analysis-labels`, default `drop`).
    pub analysis_labels: AnalysisLabels,
    /// How to treat a source that writes no beams at all
    /// (`--source-without-beams`, default `literal`).
    pub source_without_beams: SourceWithoutBeams,
    /// Whether to make page texts from the metadata when the source has no
    /// credits (`--page-texts-from-metadata`, default `yes`).
    pub page_texts_from_metadata: PageTextsFromMetadata,
    /// Leave out the values the source writes that the rules of MuJSON give anyway, such as
    /// ordinary stem directions and beams (`--drop-derived`, default off); see
    /// [`mujson_core::drop_derived`].
    pub drop_derived: bool,
}

/// Treatment of hidden notes that cannot be identified as playback copies.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[non_exhaustive]
pub enum HiddenNotes {
    /// Report the notes and refuse the source.
    #[default]
    Refuse,
    /// Keep the time as space.
    Drop,
    /// Print the notes.
    Show,
}

/// Whether page texts are made from metadata when the source has no `<credit>`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[non_exhaustive]
pub enum PageTextsFromMetadata {
    /// Derive ordinary page_texts from metadata when the MusicXML source has no `<credit>`.
    #[default]
    Yes,
    /// Leave page_texts empty when the MusicXML source has no `<credit>`.
    No,
}

/// How a source with no `<beam>` elements at all is read.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[non_exhaustive]
pub enum SourceWithoutBeams {
    /// Import a source with no beam elements as unbeamed.
    #[default]
    Literal,
    /// Derive beams when the entire source omits beam elements.
    Derive,
}

/// What happens to harmonic analysis labels (`<harmony>` with `<function>` or
/// `<numeral>`), which MuJSON chord symbols cannot express.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[non_exhaustive]
pub enum AnalysisLabels {
    /// Leave them out and report how many with `MUSICXML_ANALYSIS_LABELS_DROPPED`.
    #[default]
    Drop,
    /// Keep each as a harmony record whose content is the label text.
    KeepAsText,
}

/// Which staff a MusicXML voice is assigned to when its notes are on several staves.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[non_exhaustive]
pub enum VoiceHomeStaff {
    /// Use the first surviving note in MusicXML source order.
    First,
    /// Count surviving noteheads per staff. A tie uses the first note's staff.
    #[default]
    Majority,
}
