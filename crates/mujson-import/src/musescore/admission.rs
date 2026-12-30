use super::*;

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Category {
    Read,
    Layout,
    Playback,
    Lost(&'static str),
}
use Category::*;

// Font fields with a begin/end prefix are read by Face::set. A segment
// contains engraving coordinates; its parent carries the musical curve.
const SIGNS: &[(&str, Category)] = &[
    ("Accidental", Read),
    ("Arpeggio", Read),
    ("Articulation", Read),
    ("BarLine", Read),
    ("Beam", Read),
    ("BeamMode", Read),
    ("Breath", Read),
    ("Capo", Read),
    ("Channel", Playback),
    ("Chord", Read),
    ("ChordLine", Read),
    ("Clef", Read),
    ("Division", Layout),
    ("Drum", Read),
    ("Dynamic", Read),
    ("Element", Layout),
    ("Event", Playback),
    ("Events", Playback),
    ("Expression", Read),
    ("Fermata", Read),
    ("FiguredBass", Read),
    ("FiguredBassItem", Read),
    ("Fingering", Read),
    ("Fluid", Playback),
    ("Fragment", Read),
    ("FretDiagram", Lost("fret diagrams above chord symbols")),
    ("Glissando", Read),
    ("GradualTempoChange", Read),
    ("Groups", Read),
    ("HBox", Read),
    ("HairPin", Read),
    ("Harmony", Read),
    ("Hook", Layout),
    ("Image", Layout),
    ("Instance", Layout),
    ("Instrument", Read),
    ("InstrumentChange", Read),
    ("Jump", Read),
    ("KeySig", Read),
    ("LaissezVib", Read),
    ("LaissezVibSegment", Layout),
    ("LayerTag", Layout),
    ("LayoutBreak", Read),
    ("LetRing", Lost("let-ring lines")),
    ("Lyrics", Read),
    ("Marker", Read),
    ("Measure", Read),
    ("MeasureNumber", Layout),
    ("MeasureRepeat", Read),
    ("Node", Read),
    ("Note", Read),
    ("NoteDot", Read),
    ("NoteLine", Read),
    ("Number", Read),
    ("Order", Layout),
    ("Ornament", Read),
    ("Ottava", Read),
    ("PalmMute", Lost("palm-mute lines")),
    ("Parenthesis", Lost("parentheses on notes")),
    ("Part", Read),
    ("PartialLyricsLine", Read),
    ("PartialTie", Read),
    ("Path", Layout),
    ("Pedal", Read),
    ("PlayTechAnnotation", Read),
    ("RehearsalMark", Read),
    ("Rest", Read),
    ("SC4", Layout),
    ("Score", Read),
    ("Segment", Layout),
    ("Slur", Read),
    ("SlurSegment", Layout),
    ("Spanner", Read),
    ("Staff", Read),
    ("StaffText", Read),
    ("StaffType", Read),
    ("StaffTypeChange", Read),
    ("Stem", Read),
    ("StemDirection", Read),
    ("StemSlash", Layout),
    ("Sticking", Read),
    ("StringData", Read),
    ("Style", Read),
    ("Symbol", Read),
    ("Synthesizer", Playback),
    ("SystemLocks", Layout),
    ("SystemObjects", Layout),
    ("SystemText", Read),
    ("TBox", Read),
    ("TabDurationSymbol", Read),
    ("Tempo", Read),
    ("Text", Read),
    ("TextLine", Read),
    ("Tie", Read),
    ("TieSegment", Layout),
    ("TimeSig", Read),
    ("TremoloSingleChord", Read),
    ("TremoloTwoChord", Read),
    ("Trill", Read),
    ("Tuplet", Read),
    ("VBox", Read),
    ("Vibrato", Lost("vibrato lines")),
    ("Volta", Read),
    ("Zerberus", Playback),
    ("Zita1", Playback),
    ("acciaccatura", Read),
    ("accidental", Read),
    ("actualKey", Lost("key changes")),
    ("actualNotes", Read),
    ("align", Read),
    ("anchor", Read),
    ("appoggiatura", Read),
    ("autoScale", Layout),
    ("autoplace", Read),
    ("b", Read),
    ("barLineSpan", Read),
    ("barLineSpanFrom", Lost("barline starts")),
    ("barLineSpanTo", Lost("barline ends")),
    ("barre", Layout),
    ("base", Read),
    ("baseNote", Read),
    ("bass", Read),
    ("beginFontFace", Layout),
    ("beginFontSize", Read),
    ("beginFontStyle", Read),
    ("beginHookHeight", Read),
    ("beginHookType", Read),
    ("beginText", Read),
    ("beginTextAlign", Read),
    ("beginTextOffset", Layout),
    ("beginTextPlace", Layout),
    ("bold", Read),
    ("bottomGap", Layout),
    ("bottomMargin", Layout),
    ("boxAutoSize", Layout),
    ("bracket", Read),
    ("bracketType", Read),
    ("brackets", Read),
    ("breakMultiMeasureRest", Layout),
    ("breve", Read),
    ("centerBetweenStaves", Layout),
    ("channelSwitch", Playback),
    ("clef", Layout),
    ("clefToBarlinePos", Layout),
    ("color", Read),
    ("combineVoice", Layout),
    ("concertClef", Read),
    ("concertClefType", Read),
    ("concertKey", Read),
    ("concertPitch", Read),
    ("continueAt", Read),
    ("continueFontFace", Layout),
    ("continueFontSize", Layout),
    ("continueFontStyle", Layout),
    ("continueText", Read),
    ("continueTextAlign", Layout),
    ("continueTextOffset", Layout),
    ("controller", Playback),
    ("crossStaffMove", Read),
    ("currentLayer", Playback),
    ("custom", Read),
    ("cutaway", Read),
    ("dashGapLength", Layout),
    ("dashLineLength", Layout),
    ("dead", Playback),
    ("defaultClef", Read),
    ("defaultConcertClef", Read),
    ("defaultTransposingClef", Read),
    ("diagonal", Layout),
    ("digit", Read),
    ("direction", Read),
    ("distOffset", Layout),
    ("dot", Layout),
    ("dotPosition", Read),
    ("dots", Read),
    ("duration", Read),
    ("durationFontName", Layout),
    ("durationFontSize", Layout),
    ("durationFontY", Layout),
    ("durationType", Read),
    ("durations", Read),
    ("eid", Read),
    ("enableVerticalSpread", Layout),
    ("endFontFace", Layout),
    ("endFontSize", Read),
    ("endFontStyle", Read),
    ("endHookHeight", Read),
    ("endHookType", Read),
    ("endMeasure", Layout),
    ("endRepeat", Read),
    ("endText", Read),
    ("endTextAlign", Read),
    ("endTextOffset", Layout),
    ("endTuplet", Read),
    ("endings", Read),
    ("family", Layout),
    ("fixed", Layout),
    ("fixedLine", Layout),
    ("followText", Playback),
    ("font", Read),
    ("fontSize", Read),
    ("fontStyle", Read),
    ("fractions", Read),
    ("frameBgColor", Lost("background colors of framed text")),
    ("frameFgColor", Lost("colors of text borders")),
    ("framePadding", Layout),
    ("frameRound", Layout),
    ("frameType", Read),
    ("frameWidth", Layout),
    ("fret", Read),
    ("fretDiagram", Layout),
    ("fretFontName", Layout),
    ("fretFontSize", Layout),
    ("fretFontY", Layout),
    ("fretNumber", Layout),
    ("fretPosition", Read),
    ("fretPresetIdx", Layout),
    ("fretTextStyle", Layout),
    ("fretUseTextStyle", Layout),
    ("frets", Playback),
    ("gateTime", Playback),
    ("ghost", Playback),
    ("glissandoShowText", Read),
    ("glissandoStyle", Playback),
    ("grace", Read),
    ("grace16", Read),
    ("grace16after", Read),
    ("grace32", Read),
    ("grace32after", Read),
    ("grace4", Read),
    ("grace8after", Read),
    ("growLeft", Read),
    ("growRight", Read),
    ("hairpinContHeight", Layout),
    ("hairpinHeight", Layout),
    ("half", Read),
    ("harmonyInfo", Read),
    ("head", Read),
    ("headType", Read),
    ("height", Layout),
    ("hideIfEmpty", Layout),
    ("hideStavesWhenIndividuallyEmpty", Layout),
    ("hideWhenEmpty", Read),
    ("horizontalDirection", Layout),
    ("i", Read),
    ("init", Playback),
    ("instrument", Layout),
    ("instrumentId", Read),
    ("intervalAbove", Playback),
    ("irregular", Read),
    ("isCourtesy", Read),
    ("isEndMelisma", Layout),
    ("isHeader", Read),
    ("italic", Read),
    ("jumpTo", Read),
    ("keysig", Layout),
    ("label", Read),
    ("language", Read),
    ("lastSystemFillLimit", Layout),
    ("leadingSpace", Layout),
    ("leftMargin", Layout),
    ("len", Read),
    ("lengthY", Layout),
    ("line", Read),
    ("lineDistance", Layout),
    ("lineStyle", Read),
    ("lineType", Read),
    ("lineVisible", Read),
    ("lineWidth", Lost("line thickness")),
    ("lines", Read),
    ("linesThrough", Layout),
    ("linkPath", Layout),
    ("linkedMain", Layout),
    ("linkedTo", Layout),
    ("location", Read),
    ("lockAspectRatio", Layout),
    ("longName", Read),
    ("mag", Layout),
    ("marker", Layout),
    ("markerType", Read),
    ("master", Layout),
    ("maxPitchA", Layout),
    ("maxPitchP", Layout),
    ("measureNumberMode", Layout),
    ("measureRepeatCount", Read),
    ("measures", Read),
    ("mergeMatchingRests", Layout),
    ("metaTag", Read),
    ("midiChannel", Playback),
    ("midiPort", Playback),
    ("minDistance", Layout),
    ("minPitchA", Layout),
    ("minPitchP", Layout),
    ("minimStyle", Layout),
    ("mirror", Lost("noteheads moved across the stem")),
    ("mode", Read),
    ("multiMeasureRest", Read),
    ("museScore", Read),
    ("musicSymbolSize", Layout),
    ("name", Read),
    ("next", Read),
    ("no", Read),
    ("noOffset", Read),
    ("noSlope", Layout),
    ("noStem", Read),
    ("normalNotes", Read),
    ("noteheads", Read),
    ("notes", Read),
    ("numMeasures", Layout),
    ("numberType", Read),
    ("o1", Layout),
    ("o2", Layout),
    ("o3", Layout),
    ("o4", Layout),
    ("off2", Playback),
    ("offset", Read),
    ("onLines", Read),
    ("onNote", Layout),
    ("ontime", Playback),
    ("open", Layout),
    ("p1", Layout),
    ("p2", Layout),
    ("paddingToNotationAbove", Layout),
    ("paddingToNotationBelow", Layout),
    ("page-offset", Layout),
    ("panelColumn", Layout),
    ("panelRow", Layout),
    ("parentheses", Read),
    ("partialSpannerDirection", Layout),
    ("path", Layout),
    ("pause", Playback),
    ("percussionPanelColumns", Layout),
    ("pitch", Read),
    ("placement", Read),
    ("play", Playback),
    ("playRepeats", Read),
    ("playTechType", Playback),
    ("playUntil", Read),
    ("playbackVoice1", Playback),
    ("playbackVoice2", Playback),
    ("position", Layout),
    ("preferSharpFlat", Layout),
    ("prefix", Read),
    ("prev", Read),
    ("program", Playback),
    ("programRevision", Layout),
    ("programVersion", Layout),
    ("quarter", Read),
    ("rightMargin", Layout),
    ("role", Layout),
    ("root", Read),
    ("section", Read),
    ("shortName", Read),
    ("shortcut", Playback),
    ("show", Read),
    ("showCourtesyClef", Layout),
    ("showCourtesySig", Layout),
    ("showFrames", Layout),
    ("showIfSystemEmpty", Layout),
    ("showInvisible", Layout),
    ("showMargins", Layout),
    ("showRests", Layout),
    ("showStemSlash", Layout),
    ("showTabFingering", Layout),
    ("showUnprintable", Layout),
    ("sigD", Read),
    ("sigN", Read),
    ("singleNoteDynamics", Playback),
    ("size", Read),
    ("sizeIsSpatiumDependent", Layout),
    ("small", Read),
    ("snapAfter", Layout),
    ("snapBefore", Layout),
    ("snapToDynamics", Layout),
    ("soloists", Playback),
    ("span", Read),
    ("spanFromOffset", Layout),
    ("spanToOffset", Layout),
    ("spatium", Layout),
    ("staffMove", Read),
    ("startMeasure", Layout),
    ("startRepeat", Read),
    ("startWithLongNames", Layout),
    ("startWithMeasureOne", Read),
    ("staves", Read),
    ("stem", Layout),
    ("stemless", Layout),
    ("stemsDown", Layout),
    ("stemsThrough", Layout),
    ("straight", Layout),
    ("stretch", Layout),
    ("stretchD", Read),
    ("stretchN", Read),
    ("string", Read),
    (
        "strokeStyle",
        Lost("the shape of the strokes between two tremolo chords"),
    ),
    ("style", Read),
    ("sub", Lost("lowered letters")),
    ("subtype", Read),
    ("suffix", Read),
    ("sup", Lost("raised letters")),
    ("syllabic", Read),
    ("sym", Read),
    ("symbol", Read),
    ("synti", Playback),
    ("systemLock", Layout),
    ("tempo", Read),
    ("tempoChangeFactor", Playback),
    ("tempoChangeType", Playback),
    ("tempoEasingMethod", Playback),
    ("text", Read),
    ("textD", Read),
    ("textLineSpacing", Layout),
    ("textN", Read),
    ("ticks", Playback),
    ("ticks_f", Read),
    ("tiePlacement", Lost("the exact positions of tie ends")),
    ("timeStretch", Playback),
    ("timeTick", Read),
    ("timesig", Layout),
    ("topGap", Layout),
    ("topMargin", Layout),
    ("tpc", Read),
    ("tpc2", Read),
    ("track", Layout),
    ("trackName", Read),
    ("transposeChromatic", Read),
    ("transposeDiatonic", Read),
    ("transposingClef", Read),
    ("transposingClefType", Read),
    ("type", Read),
    ("u", Lost("underlining")),
    ("unsorted", Layout),
    ("up", Read),
    ("upsideDown", Read),
    ("useDrumset", Read),
    ("useNumbers", Read),
    ("userLen", Layout),
    ("userLen1", Layout),
    ("userLen2", Layout),
    ("val", Layout),
    ("veloChange", Playback),
    ("veloChangeMethod", Playback),
    ("veloChangeSpeed", Playback),
    ("velocity", Playback),
    ("visible", Read),
    ("voice", Read),
    ("voiceAssignment", Read),
    ("voices", Read),
    ("vspacerDown", Layout),
    ("vspacerFixed", Layout),
    ("vspacerUp", Layout),
    ("whole", Read),
    ("width", Layout),
    ("y1", Read),
    ("y2", Read),
    ("z", Layout),
];

#[test]
fn classification_is_unique() {
    for pair in SIGNS.windows(2) {
        assert!(pair[0].0 < pair[1].0, "{:?}", pair[1].0);
    }
}

fn category(tag: &str) -> Option<Category> {
    SIGNS
        .binary_search_by_key(&tag, |pair| pair.0)
        .ok()
        .map(|i| SIGNS[i].1)
}

// A palette can store swatches even when its text has no frame.
fn painted_frame(field: Xml<'_, '_>) -> bool {
    field.attribute("a") != Some("0")
        && field.parent_element().is_some_and(|p| {
            matches!(
                value(p, "frameType"),
                Some("1" | "2" | "rectangle" | "circle")
            )
        })
}

fn printed_stem(sign: Xml<'_, '_>) -> bool {
    sign.parent_element().is_some_and(|chord| {
        value(chord, "noStem") != Some("1")
            && child(chord, "Stem").is_none_or(|s| !super::hidden(s))
            && children(chord, "Note").any(|n| !super::hidden(n))
    })
}

fn classify(node: Xml<'_, '_>) -> Result<Category> {
    let tag = node.tag_name().name();
    let host = node.parent_element();
    let parent = host.map(|row| row.tag_name().name());
    if matches!(tag, "string" | "fretDiagram" | "dot" | "marker")
        && node
            .ancestors()
            .take(4)
            .any(|p| p.has_tag_name("FretDiagram"))
    {
        return Ok(Read);
    }
    match tag {
        "LyricsLine" if parent == Some("Spanner") => Ok(Read),
        "Spanner" => match node.attribute("type") {
            Some(
                "Tie" | "Volta" | "Slur" | "Ottava" | "Trill" | "Glissando" | "NoteLine"
                | "HairPin" | "Pedal" | "LyricsLine" | "PartialLyricsLine" | "TextLine"
                | "GradualTempoChange",
            ) => Ok(Read),
            Some(name @ ("LetRing" | "Vibrato" | "PalmMute")) => {
                Ok(category(name).expect("known line"))
            }
            _ => Err(at(
                node,
                UNSUPPORTED_MUSESCORE_ELEMENT,
                "Check the kind of line or curve at this position",
            )),
        },
        "frameBgColor" | "frameFgColor" if !painted_frame(node) => Ok(Layout),
        // A trill repeats a glyph. It has no straight stroke to set.
        "lineWidth"
            if parent == Some("Trill")
                || host.is_some_and(|p| value(p, "lineVisible") == Some("0")) =>
        {
            Ok(Layout)
        }
        // Both glyphs describe the same pair of round brackets.
        "Parenthesis"
            if parent == Some("Note")
                && host.is_some_and(|p| matches!(value(p, "parentheses"), Some("both" | "1"))) =>
        {
            Ok(Read)
        }
        "mirror" | "strokeStyle" | "tiePlacement" if matches!(node.text(), Some("auto" | "0")) => {
            Ok(Layout)
        }
        "barLineSpanFrom" | "barLineSpanTo" if node.text() == Some("0") => Ok(Layout),
        "InstrumentChange" if child(node, "Instrument").is_none() => {
            if value(node, "text").is_some_and(|v| !v.is_empty()) {
                Ok(Lost("labels of instrument changes"))
            } else {
                Ok(Playback)
            }
        }
        "StemSlash" | "Hook" if super::hidden(node) && printed_stem(node) => {
            Ok(Lost("hidden stem slashes or flags"))
        }
        "visible" if parent == Some("StaffTypeChange") => Ok(Lost("staff visibility changes")),
        _ => category(tag).ok_or_else(|| {
            at(
                node,
                UNSUPPORTED_MUSESCORE_ELEMENT,
                "Check the notation at this position. This sign is unknown",
            )
        }),
    }
}

fn check_structure(root: Xml<'_, '_>, node: Xml<'_, '_>, notes: &mut usize) -> Result<()> {
    if node.has_tag_name("MeasureRepeat")
        || node.has_tag_name("measureRepeatCount") && node.text() != Some("0")
    {
        return Err(at(
            node,
            UNSUP,
            "MuJSON cannot print measure repeats. Write out the notes",
        ));
    }
    if node.has_tag_name("Note") {
        *notes += 1;
        if *notes > common::MAX_NOTES {
            return Err(at(
                node,
                mujson_core::codes::RESOURCE_LIMIT,
                "This score has more than 262144 note heads",
            ));
        }
    }
    if !root.range().contains(&node.range().start)
        && !matches!(
            node.tag_name().name(),
            "museScore" | "programVersion" | "programRevision"
        )
    {
        return Err(at(
            node,
            UNSUPPORTED_MUSESCORE_ELEMENT,
            "Keep a single main score and its version information in this file",
        ));
    }
    let tag = node.tag_name().name();
    if node.tag_name().namespace().is_some() {
        return Err(at(
            node,
            UNSUPPORTED_MUSESCORE_ELEMENT,
            "Use a score without XML namespaces",
        ));
    }
    if tag == "PartialTie" && !super::hidden(node) {
        return Err(at(node, UNSUP, "This tie needs both ends"));
    }
    Ok(())
}

pub(super) fn check(root: Xml<'_, '_>, out: &mut Vec<Diagnostic>) -> Result<()> {
    let mut loss = BTreeMap::new();
    let mut ignored = BTreeSet::new();
    let mut reported_hidden = false;
    let mut notes = 0_usize;
    for node in root.document().descendants().filter(Node::is_element) {
        if node
            .ancestors()
            .skip(1)
            .any(|p| p.has_tag_name("Style") && p.parent_element() == Some(root))
        {
            continue;
        }
        check_structure(root, node, &mut notes)?;
        let tag = node.tag_name().name();
        if tag == "visible"
            && node.parent_element().is_some_and(super::hidden)
            && !reported_hidden
            && !node
                .parent()
                .is_some_and(|x| matches!(x.tag_name().name(), "Tuplet" | "Note" | "Chord"))
        {
            out.push(xml::notice(
                node,
                IGNORED_HIDDEN_NOTATION,
                "Left out signs that are not printed. Hidden notes are checked separately",
            ));
            reported_hidden = true;
        }
        // Some archives escape the inline text as character data.
        // Count its unsupported runs at the enclosing source line too.
        if node.first_element_child().is_none()
            && matches!(tag, "text" | "beginText" | "continueText" | "endText")
        {
            if let Some(raw) = node.text().filter(|s| s.contains('<')) {
                if let Ok(doc) = roxmltree::Document::parse(&format!("<run>{raw}</run>")) {
                    for el in doc.descendants().filter(Node::is_element) {
                        if let Some(Lost(detail)) = category(el.tag_name().name()) {
                            loss.entry(detail).or_insert((node, 0usize)).1 += 1;
                        }
                    }
                }
            }
        }
        let category = classify(node)?;
        // An invisible parent cannot lose ink. Still admit every child and
        // check the score's structure, including the notes used for playback.
        if matches!(category, Lost(_))
            && node
                .ancestors()
                .skip(1)
                .filter(|n| n.is_element())
                .any(super::hidden)
        {
            continue;
        }
        match category {
            Read => (),
            Layout | Playback => {
                if ignored.insert(category) {
                    let (code, msg) = if category == Layout {
                        (
                            IGNORED_MUSESCORE_LAYOUT,
                            "Left out page layout and automatic positioning",
                        )
                    } else {
                        (
                            IGNORED_MUSESCORE_PLAYBACK,
                            "Left out playback and mixer settings",
                        )
                    };
                    out.push(xml::notice(node, code, msg));
                }
            }
            Lost(what) => loss.entry(what).or_insert((node, 0usize)).1 += 1,
        }
    }
    for (name, (node, count)) in loss {
        out.push(xml::notice(
            node,
            MUSESCORE_PRINT_LOSS,
            format!("Left out details of the print: {name} ({count})"),
        ));
    }
    Ok(())
}
