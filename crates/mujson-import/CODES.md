# mujson-import codes

The codes `mujson-import` reports about a MusicXML or MXL source, with their
severity and the condition behind each. They are the constants of
`mujson_import::codes`. They describe the source and the choices the importer
made; they are not codes of the MuJSON format. When the document the importer
builds is refused by `mujson-core`, the refusal uses the codes of
`mujson_core::codes` (see [`mujson-core/CODES.md`](../mujson-core/CODES.md))
with origin `imported_mujson`.

- **error** refuses the source. Codes starting with `UNSUPPORTED_` mark valid
  MusicXML that uses a feature MuJSON or this importer does not support (exit
  status 3 of the command); the others mark an invalid or ambiguous source
  (exit status 2).
- **error (capacity)** marks a source beyond a budget of the importer (the
  limits are in the crate documentation). It is not a rule of MusicXML or of
  MuJSON; the diagnostic carries `"category": "ResourceLimit"`. A score beyond
  a capacity of `mujson-core` is refused with the core's `RESOURCE_LIMIT`.
- **info** and **warning** accompany an imported score in
  `Imported::source_notices`. They report a default the importer took, source
  content it left out or interpreted, or a place a person may want to review.
  Notices report only what concerns the MuJSON score written.
- The condition is the gist of the message; the message itself names the
  details and may change. Programs match on the code.

## Refusals: invalid source

| Code | Severity | Condition |
| --- | --- | --- |
| `AMBIGUOUS_MUSICXML_CURSOR` | error | Backup/forward leaves the measure without a uniquely aligned complete voice. |
| `AMBIGUOUS_MUSICXML_TIE` | error | Several voices can supply this tie start. |
| `CONFLICTING_MEASURE_LABEL` | error | Source number conflicts with printed measure text. |
| `CONFLICTING_MUSICXML_DYNAMIC_STATES` | error | Different written dynamic states coincide. |
| `HIDDEN_MEASURE_OVERFLOW` | error | Unprinted content extends beyond the source bar and its visible notes. |
| `HIDDEN_NON_CUE_NOTE` | error | A hidden pitched note is neither a cue nor otherwise interpretable. |
| `IMPORT_IO` | error (program) | The source file could not be read or the output could not be written. |
| `INCONSISTENT_PART_MEASURES` | error | Parts must share the same measures. |
| `INCONSISTENT_PART_REPEATS` | error | Parts disagree on repeat count. |
| `INVALID_MEASURE_NUMBER` | error | Measure numbering restart is out of range. |
| `INVALID_MUSICXML_ACCIDENTAL` | error | Accidental attributes cautionary/parentheses/bracket/editorial require yes or no. |
| `INVALID_MUSICXML_APPEARANCE` | error | Dynamic cannot have both bracket forms. |
| `INVALID_MUSICXML_ATTRIBUTES` | error | Invalid `<attributes>` content, for example an invalid staff number. |
| `INVALID_MUSICXML_BARLINE` | error | Invalid barline location. |
| `INVALID_MUSICXML_BEAM` | error | Invalid `<beam>` values or a beam sequence that cannot be read. |
| `INVALID_MUSICXML_BRACKETS` | error | Printed accidental cannot have both bracket forms. |
| `INVALID_MUSICXML_CHORD` | error | Duplicate chord heads (same staff and concert spelling) are not identical, or have different source IDs (README, Conversion rules). |
| `INVALID_MUSICXML_DIRECTION` | error | Direction-type requires content. |
| `INVALID_MUSICXML_DIVISIONS` | error | Missing, non-positive or misplaced `<divisions>`. |
| `INVALID_MUSICXML_DURATION` | error | A duration that cannot be computed (overflow, inconsistent values). |
| `INVALID_MUSICXML_DYNAMICS` | error | An unknown dynamic element or an empty `<dynamics>`. |
| `INVALID_MUSICXML_ENDING` | error | An invalid `<ending>` (numbers, type, nesting). |
| `INVALID_MUSICXML_FERMATA` | error | Fermata type requires upright or inverted. |
| `INVALID_MUSICXML_GRACE` | error | Grace percentage must be between zero and 100. |
| `INVALID_MUSICXML_HARMONY` | error | Chord degree requires an integer. |
| `INVALID_MUSICXML_KEY` | error | An invalid `<key>`, or a key that cannot be transposed into a written key. |
| `INVALID_MUSICXML_LYRIC` | error | Invalid syllabic value. |
| `INVALID_MUSICXML_LYRIC_LANGUAGE` | error | lyric-language needs xml:lang. |
| `INVALID_MUSICXML_MEASURE` | error | Invalid number of measures. |
| `INVALID_MUSICXML_MEASURE_STYLE` | error | Multiple-rest requires a nonnegative integer. |
| `INVALID_MUSICXML_METER` | error | Part must establish a time signature or senza-misura. |
| `INVALID_MUSICXML_NON_ARPEGGIATE` | error | Non-arpeggiate requires exactly one bottom and one top. |
| `INVALID_MUSICXML_NOTATION` | error | An invalid `type` of a notation element. |
| `INVALID_MUSICXML_NOTE` | error | Expected one pitch, rest or unpitched element. |
| `INVALID_MUSICXML_NUMBER` | error | A number or decimal value that is not valid where it is used, for example a non-positive duration. |
| `INVALID_MUSICXML_OCTAVE_LINE` | error | An `<octave-shift>` whose start and stop cannot be matched. |
| `INVALID_MUSICXML_PAGE` | error | Expected a positive page number. |
| `INVALID_MUSICXML_PART` | error | Invalid number of Parts. |
| `INVALID_MUSICXML_PEDAL` | error | A `<pedal>` whose start, change and stop cannot be matched. |
| `INVALID_MUSICXML_PITCH` | error | An invalid `<pitch>`: a step other than A–G or an octave outside 0–9. |
| `INVALID_MUSICXML_REPEAT` | error | An invalid `<repeat>` (direction, times, matching). |
| `INVALID_MUSICXML_SHAPE` | error | An element that must occur once occurs several times or not at all. |
| `INVALID_MUSICXML_SLUR` | error | Repeated same-number stops have different semantic presentation and cannot be assigned uniquely. |
| `INVALID_MUSICXML_SOUND` | error | Invalid sound/play content or element order. |
| `INVALID_MUSICXML_SPAN` | error | A line (bracket, dashes and similar) whose start and stop cannot be matched. |
| `INVALID_MUSICXML_STAFF` | error | A staff number of zero or that is not a number. |
| `INVALID_MUSICXML_TIE` | error | A tie start without a unique connectable end. |
| `INVALID_MUSICXML_TRANSPOSE` | error | Conflicting transpositions at one written cut. |
| `INVALID_MUSICXML_TUPLET` | error | An invalid tuplet ratio or `<time-modification>`. |
| `INVALID_MUSICXML_WEDGE` | error | A `<wedge>` whose start and stop cannot be matched. |
| `INVALID_MXL` | error | An MXL archive that is not a valid ZIP container or has no readable `META-INF/container.xml` root file. |
| `INVALID_ROUTE_PASSES` | error | Expected comma-separated positive passes. |
| `INVALID_SCORE_ARTICULATION` | error | Duplicate kind on one source head. |
| `INVALID_TUPLET_COVERAGE` | error | Printed tuplet marks require a change in written time. |
| `INVALID_UTF8` | error | The MusicXML text is not valid UTF-8. |
| `INVALID_XML` | error | The input is not well-formed XML. |
| `MISSING_MUSICXML_ROUTE_RULE` | error | Printed route sign requires a matching sound rule in the same direction. |
| `MISSING_MUSICXML_ROUTE_SIGN` | error | A jump in a sound rule needs a printed sign. |
| `NOTATION_ACCIDENTAL_CONTEXT_UNAVAILABLE` | error | Cannot determine whether the accidental is required. |
| `NOTATION_ACCIDENTAL_HIDE_REQUIRED` | error | Required accidentals cannot be hidden in MusicXML. |
| `ROUTE_TARGET_MISSING` | error | The jump needs a unique named target in its direction. |
| `UNKNOWN_MUSICXML_PRIVATE_USE_FONT` | error | Private-use text requires a known SMuFL font. |
| `UNREPRESENTABLE_DURATION` | error | Cannot infer a written value from the source duration. |
| `UNVERIFIED_MUSICXML_ROUTE_EXIT` | error | The sound rule does not determine an unambiguous exit arrival; supply time-only. |
| `XML_RESOURCE_LIMIT` | error (capacity) | The XML source exceeds a budget: its size, the number of nodes, the nesting depth, or the number of parts, staves, measures or notes. |
| `MXL_RESOURCE_LIMIT` | error (capacity) | The MXL archive exceeds a budget: its size, the number of members, the size of the container description or of the uncompressed score member. |

## Refusals: unsupported source features (exit status 3)

| Code | Severity | Condition |
| --- | --- | --- |
| `UNSUPPORTED_ENDING_WITHOUT_REPEAT` | error | Ending does not belong to a repeat. |
| `UNSUPPORTED_HIDDEN_REST_MARK` | error | A fermata on a removed event needs a printed note on its staff at that time with no conflicting fermata. |
| `UNSUPPORTED_MID_MEASURE_ATTRIBUTES` | error | Divisions must be declared at a measure opening. |
| `UNSUPPORTED_MUSICXML_ACCORDION_REGISTRATION` | error | Accordion registration has no MuJSON record. |
| `UNSUPPORTED_MUSICXML_ARTICULATION` | error | Unsupported articulation. |
| `UNSUPPORTED_MUSICXML_ATTRIBUTE` | error | An attribute the importer does not support on this element (the message names it). |
| `UNSUPPORTED_MUSICXML_BEAM_SCOPE` | error | A source beam remains open at the end of its lane. |
| `UNSUPPORTED_MUSICXML_CLEF` | error | MuJSON has no such clef. |
| `UNSUPPORTED_MUSICXML_DIRECTION` | error | A direction type the importer does not support (the message names it). |
| `UNSUPPORTED_MUSICXML_ELEMENT` | error | Unsupported measure element … |
| `UNSUPPORTED_MUSICXML_FERMATA` | error | Unsupported fermata shape. |
| `UNSUPPORTED_MUSICXML_FINGERING` | error | Nested or styled fingering is outside the finite digit profile. |
| `UNSUPPORTED_MUSICXML_FORMAT` | error | Expected a partwise or timewise score. |
| `UNSUPPORTED_MUSICXML_GRACE_ATTACHMENT` | error | Grace group needs a unique printed host at its voice cut. |
| `UNSUPPORTED_MUSICXML_GRACE_CONTEXT` | error | The octave-shift separates grace notes from their main note. |
| `UNSUPPORTED_MUSICXML_GRACE_CUE` | error | A silent grace cue needs its own role; it cannot inherit the played anchor's role. |
| `UNSUPPORTED_MUSICXML_GRACE_TIMING` | error | Grace timing written as `make-time` or a non-zero `steal-time-*`, which MuJSON does not record. |
| `UNSUPPORTED_MUSICXML_GRACE_TUPLET` | error | MuJSON has no record for grace tuplets. |
| `UNSUPPORTED_MUSICXML_GUITAR_TECHNIQUE` | error | An instrument technique that has no MuJSON record. |
| `UNSUPPORTED_MUSICXML_HARMONY_DEGREE_TEXT` | error | Degree text must be completely omitted or explicitly empty on an unaltered degree. |
| `UNSUPPORTED_MUSICXML_HIDDEN_HOST` | error | Printed … on a removed event has no unique surviving host at its written staff and cut. |
| `UNSUPPORTED_MUSICXML_INTERCHANGEABLE` | error | Only a numeric signature with a numeric interchangeable signature in parentheses is supported. |
| `UNSUPPORTED_MUSICXML_KEY` | error | Key signature exceeds supported alterations. |
| `UNSUPPORTED_MUSICXML_LYRIC` | error | One lyric line requires the same time-only pass set. |
| `UNSUPPORTED_MUSICXML_LYRIC_ON_INVISIBLE_NOTE` | error | The invisible lyric anchor carries notation or sound information of its own. |
| `UNSUPPORTED_MUSICXML_MEASURE_STYLE` | error | Measure repeats, beat repeats and slash notation. |
| `UNSUPPORTED_MUSICXML_MICROTONE` | error | Fractional pitch alteration. |
| `UNSUPPORTED_MUSICXML_NON_ALIGNED_METER` | error | Parts have different actual measure extents or nominal meters; an overfull cadenza in one Part and nominal rests in another require an explicit shared measure interval. |
| `UNSUPPORTED_MUSICXML_OCTAVE_LINE` | error | Unsupported octave shift. |
| `UNSUPPORTED_MUSICXML_ORNAMENT` | error | Unsupported ornament. |
| `UNSUPPORTED_MUSICXML_PEDAL` | error | Pedal glyph … requires a unique explicit pedal endpoint or change at the same cut. |
| `UNSUPPORTED_MUSICXML_PITCH` | error | Unsupported pitch alteration. |
| `UNSUPPORTED_MUSICXML_PRINT_OBJECT` | error | Hidden … has no supported source interpretation. |
| `UNSUPPORTED_MUSICXML_SMUFL_GLYPH` | error | Unknown private-use glyph. |
| `UNSUPPORTED_MUSICXML_STAFF_LINES` | error | A staff line count other than five. |
| `UNSUPPORTED_MUSICXML_TAB` | error | Tablature staves, tuning or capo. |
| `UNSUPPORTED_MUSICXML_TECHNICAL` | error | Unsupported playing technique. |
| `UNSUPPORTED_MUSICXML_TIE_SEMANTICS` | error | A sound or print-only cue tie needs a matching endpoint of its own kind. |
| `UNSUPPORTED_MUSICXML_TRANSPOSE` | error | Only Part-wide transposition is supported. |
| `UNSUPPORTED_MUSICXML_TUPLET` | error | Overlapping numbered tuplet starts. |
| `UNSUPPORTED_MUSICXML_UNMARKED_TUPLET` | error | A time modification requires an enclosing written tuplet. |
| `UNSUPPORTED_MUSICXML_UNPRINTED_ENDING` | error | No Part prints this ending. |
| `UNSUPPORTED_MUSICXML_VERSION` | error | Supported versions are 1.0 through 4.0. |
| `UNSUPPORTED_MXL_CONTAINER` | error | An MXL archive feature the importer does not read (for example a compression method or an encrypted member). |
| `UNSUPPORTED_TUPLET_CONTENT` | error | A printed tuplet with only hidden members has no supported notation anchor. |
| `UNSUPPORTED_UNPITCHED_CLEF` | error | Percussion clef specifies a line. |
| `UNSUPPORTED_UNPITCHED_TARGET` | error | Unpitched instrument … needs a supported declaration. |
| `UNSUPPORTED_VOICE_OVERLAP` | error | Successive items in one voice overlap. |
| `UNSUPPORTED_XML_DTD` | error | A DTD internal subset or entity declaration. |
| `UNSUPPORTED_XML_ENCODING` | error | Only UTF-8 XML encoding is supported. |
| `UNSUPPORTED_XML_NAMESPACE` | error | Unexpected XML namespace. |

## Notices

| Code | Severity | Condition |
| --- | --- | --- |
| `ARPEGGIO_ENCLOSED_HEADS_INCLUDED` | info | An arpeggio between two heads also covers the heads between them. |
| `DEFAULTED_DIRECTION_SCOPE` | info | Directions without a MusicXML staff were given the part as their `scope`. |
| `DEFAULTED_REPEAT_COUNT` | info | Missing repeat count uses two passes for a repeat without endings. |
| `DEFAULTED_STAFF` | info | Notes without a staff number (or a part without a staff count) were placed on staff 1. |
| `DEFAULTED_VOICE` | info | Notes without a voice label were placed in voice 1. |
| `DISPLAY_CUES_AS_SMALL_NOTES` | warning | Small playable notes marked as cue in a single-part score were kept as played small notes. |
| `DUPLICATE_MUSICXML_LYRIC` | info | Identical duplicate syllable on this head was merged. |
| `DUPLICATE_MUSICXML_MARK` | info | An identical mark, or an equivalent SMuFL and named articulation, on the same head was merged. |
| `EMPTY_CREDIT_DROPPED` | info | Omitted a credit containing only blank words. |
| `HELD_SOUND_TIE` | info | On a route, the tied notes do not meet: the first note ends before the continuation starts. |
| `HIDDEN_CUES_REMOVED` | info | Hidden cue notes were left out. |
| `HIDDEN_KEY_CHANGE_DROPPED` | info | Omitted an unprinted key change. |
| `HIDDEN_RESTS_REMOVED` | info | Hidden rests (or notes with an invisible head that carry nothing) were left out. |
| `HIDDEN_REST_MARK_DUPLICATE` | info | Fermata on removed event retained at its position. |
| `HIDDEN_REST_MARK_MOVED` | info | Breath mark on a removed rest retained at the same cut. |
| `IGNORED_EMPTY_CREDIT_WORDS` | info | Omitted blank page-credit words. |
| `IGNORED_HIDDEN_ACCIDENTAL` | info | Ignored hidden non-required accidental. |
| `IGNORED_MUSICXML_LAYOUT` | info | Non-musical categories with partial typed coverage; unmapped properties were discarded: … |
| `IGNORED_MUSICXML_SEMANTICS` | info | MusicXML properties omitted from the import: … |
| `IGNORED_MUSICXML_SOUND_TEMPO` | info | MusicXML sound@tempo omitted at … |
| `IMPLIED_ENDING_END` | info | Unclosed final ending extends to the score end. |
| `IMPLIED_REPEAT_START` | info | The Part's backward repeat has no printed start at this cut. |
| `INDEPENDENT_MUSICXML_DURATION` | info | A hidden rest advances the MusicXML cursor by its `duration` rather than its written value. |
| `INFERRED_CROSS_VOICE_TIE` | info | The tie ends at the next note of its pitch in another voice. |
| `INFERRED_REPEAT_TIE` | info | The tie connects only on the route visits where the same pitch continues. |
| `INVISIBLE_NOTEHEAD_DROPPED` | info | This note has an invisible notehead; it is not score content and was dropped. |
| `IRREGULAR_MUSICXML_MEASURE` | info | The events of a measure extend beyond its nominal time signature; the measure keeps its actual length. |
| `MUSICXML_ANALYSIS_LABELS_DROPPED` | info | Omitted … harmonic analysis labels. |
| `MUSICXML_BEAM_ENDPOINT_LOSS` | info | A beam with an omitted endpoint leaves the surviving notes unbeamed. |
| `MUSICXML_CLEF_POSITION_LOSS` | info | The first clef on this staff establishes its opening clef. |
| `MUSICXML_CREDIT_IMAGE_LOSS` | info | Omitted a credit image. |
| `MUSICXML_CUE_LYRIC_DIVIDED` | info | The syllables at a cue note form no complete word and were kept as separate words. |
| `MUSICXML_DIRECTION_BEFORE_GRACES` | info | The direction stands before the grace notes at the same cut. |
| `MUSICXML_DIRECTION_LOSS` | info | Omitted a wavy-line stop without a written start. |
| `MUSICXML_DYNAMIC_AS_TEXT` | info | Dynamics that are not one standard sign were read as printed text. |
| `MUSICXML_DYNAMIC_TEXT_RETAINED` | info | A standard dynamic value was kept together with its custom text. |
| `MUSICXML_FEATHERED_BEAM_LOSS` | info | The standard beam retains the written durations. |
| `MUSICXML_FINGERING_STACK_LOSS` | info | The figures remain on their source head because the stack has no unique distribution. |
| `MUSICXML_FINGERING_STYLE_LOSS` | info | A finger change shares its first figure's placement. |
| `MUSICXML_FINGERING_SUBSTITUTION_LOSS` | info | A substitution without its starting digit keeps its printed figure. |
| `MUSICXML_FOLLOW_PART_CANDIDATE` | info | Printed words suggest following another part; kept as text for review. |
| `MUSICXML_FREE_TIME_CANDIDATE` | info | Printed words suggest free timing; kept as text for review. |
| `MUSICXML_GRACE_STEM_LOSS` | info | The grace uses its default stem. |
| `MUSICXML_GRACE_TUPLET_NUMBER_LOSS` | info | Omitted a tuplet-number glyph on a grace beam. |
| `MUSICXML_HARMONY_AS_TEXT` | info | Source harmony is outside the chord-symbol vocabulary and retains its inscription as text. |
| `MUSICXML_HIDDEN_DYNAMIC_TEXT_OMITTED` | info | An unprinted or blank `<dynamics>` was left out. |
| `MUSICXML_INVISIBLE_HEAD_DUPLICATE` | info | An invisible head was matched to a duplicate sounding note. |
| `MUSICXML_INVISIBLE_HEAD_LYRIC_LOSS` | info | Omitted a lyric on an invisible notehead. |
| `MUSICXML_KEY_CANCELLATION_LOSS` | info | Cancellation prints in the standard position. |
| `MUSICXML_LINE_CANDIDATE` | info | Letters spread over several notes may be one line written with letters; kept as text for review. |
| `MUSICXML_LYRIC_ELISION_LOSS` | info | Omitted a lyric with an unsupported elision. |
| `MUSICXML_LYRIC_UNDERSCORE_EXTENDER` | info | Read trailing underscores as a lyric extender. |
| `MUSICXML_METRONOME_EMPTY_RATE` | info | An empty per-minute retains its written beat and supplies no rate. |
| `MUSICXML_METRONOME_PRINT_HIDDEN` | info | An unprinted or blank `<metronome>` was left out. |
| `MUSICXML_MULTI_REST_SPLIT_LOSS` | info | Source multiple-rest(…) at measure … differs from written rest grouping. |
| `MUSICXML_MULTI_REST_STAFF_LOSS` | info | Multi-measure rest condensation is determined for the Part. |
| `MUSICXML_MULTI_REST_SYMBOLS_LOSS` | info | The multi-measure rest uses the standard glyph selection. |
| `MUSICXML_OPTIONAL_MATERIAL_CANDIDATE` | info | Optional material candidate … near a small or parenthesized note. |
| `MUSICXML_OSSIA_CANDIDATE` | info | Printed evidence suggests a score alternative or verse variant. |
| `MUSICXML_PAGE_BASELINE_LOSS` | info | Page text baseline is represented by bottom alignment. |
| `MUSICXML_PAGE_NUMBER_DROPPED` | info | Omitted a page number produced by layout. |
| `MUSICXML_PARALLEL_LYRIC_LINES` | info | A shared lyric number on simultaneous voices with distinct print positions was split into parallel lines. |
| `MUSICXML_PART_GROUP_LOSS` | info | Part-group properties that MuJSON does not record were left out. |
| `MUSICXML_PART_GROUP_NAME_LOSS` | info | The cross-Part group name or abbreviation is omitted. |
| `MUSICXML_PASS_TEXT_REVIEW` | info | Printed text names a pass whose scope needs review. |
| `MUSICXML_PASS_VARIANT_CANDIDATE` | info | Printed evidence suggests a pass variant; kept as written for review. |
| `MUSICXML_PEDAL_LAYOUT_GAP_DROPPED` | info | A break of the pedal line that is only printed is left out; the pedal is one span. |
| `MUSICXML_PEDAL_SIGN_LOSS` | info | A labelled pedal span cannot print just an end hook. |
| `MUSICXML_PRINTED_BLANK_RUN` | info | An unprinted or blank direction element or text run was left out. |
| `MUSICXML_PRINTED_RUN_POSITION_LOSS` | info | Kept independently positioned words separate. |
| `MUSICXML_PRINTED_RUN_STYLE_LOSS` | info | Several printed runs share one appearance in MuJSON; their separate styles are merged. |
| `MUSICXML_PRINTED_WORDS_MERGED` | info | Merged adjacent printed word runs into one inscription. |
| `MUSICXML_REST_LYRIC_LOSS` | info | A lyric on a rest was left out. |
| `MUSICXML_REST_NOTEHEAD_LOSS` | info | The rest uses its standard glyph. |
| `MUSICXML_ROUTE_REPRINT_DROPPED` | info | Retained one printing of the route control at the written cut. |
| `MUSICXML_SOFT_PEDAL_TEXT_CANDIDATE` | info | Printed text may indicate a soft pedal change. |
| `MUSICXML_SPARSE_LYRIC_LINE` | warning | In a score without repeats, targets and jumps, a lyric line counts as a verse and so adds a round to the repeat derived from the lyrics (rule `strophic_repeat`), but has words in fewer than half as many measures as the longest line of its language group. It may be a variant word or a remark. The message counts measures from 1 in written order. Not reported when another language group without such a line has the same number of verses. |
| `MUSICXML_STRAIGHT_CANDIDATE` | info | Printed words suggest straight rhythm; kept as text for review. |
| `MUSICXML_SWING_CANDIDATE` | info | Printed words suggest swing; kept as text for review. |
| `MUSICXML_TEMPO_RETURN_CANDIDATE` | info | Printed words suggest a return to an earlier tempo; kept as text for review. |
| `MUSICXML_TEXT_DECORATION_LOSS` | info | Unsupported … on printed text. |
| `MUSICXML_TREMOLO_PLACEMENT_LOSS` | info | Measured tremolo strokes follow the stems; the explicit placement is omitted. |
| `MUSICXML_TIED_WITHOUT_TIE` | info | Printed `<tied>` ends have no `<tie>` sound markers; the tie is kept as printed. |
| `MUSICXML_TUPLET_TYPE_GLYPH_LOSS` | info | Omitted the note-type glyphs from the tuplet label. |
| `MUSICXML_VERSION_MISMATCH` | warning | The DOCTYPE PUBLIC version and the root `version` disagree. |
| `NONCANONICAL_MUSICXML_METRONOME_RATE` | info | Metronome rate uses its canonical spelling. |
| `OVERLAPPING_SOUND_TIE` | info | On a route, the tied notes overlap: the continuation starts before the first note ends. |
| `SECTION_SPLIT_UNBALANCED` | info | A short measure has no route-adjacent partner that completes a nominal measure; its alignment is kept. |
| `SECTION_SPLIT_WITHOUT_BOUNDARY` | info | Route-adjacent short bars complete a bar away from a structural hint. |
| `SOURCE_REPAIRED` | info | The importer repaired an unambiguous defect of the source (the message names the repair). Refused when a repair would not be unambiguous. |
| `STAFF_DYNAMIC_SCOPE_PROVEN` | info | Staff scope inferred from different simultaneous sign sets on different staves. |
| `UNPRINTED_LYRIC_DROPPED` | info | Omitted an unprinted lyric. |
| `UNPRINTED_PEDAL_DROPPED` | info | An unprinted or blank `<pedal>` was left out. |
