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
- The condition says when the code appears. The message gives details and
  may change. Programs match on the code.

## MuseScore 4 input

The MuseScore reader also uses the shared accidental and route diagnostics.
`INVALID_STRING_NUMBER` identifies an invalid or conflicting string number,
a missing string in the tuning, or a fret inconsistent with the sounding pitch.
Locations in a compressed score name the main `.mscx` member and its line and column. The hidden-note
codes below and the core checks also apply.

## Refusals: invalid source

| Code | Severity | Condition |
| --- | --- | --- |
| `AMBIGUOUS_MUSICXML_CURSOR` | error | A `<backup>` or `<forward>` leads to a place that does not fit the notes of any other voice. |
| `AMBIGUOUS_MUSICXML_TIE` | error | Several voices can supply this tie start. |
| `CONFLICTING_MEASURE_LABEL` | error | A printed measure label conflicts with the measure number. |
| `CONFLICTING_MUSICXML_DYNAMIC_STATES` | error | Two different dynamics stand at the same place for the same staff. |
| `HIDDEN_MEASURE_OVERFLOW` | error | A hidden event overflows the measure and has a surviving sign or printed music after it. A trailing note left out or a hidden rest without signs is shortened with `SOURCE_REPAIRED`. |
| `HIDDEN_NON_CUE_NOTE` | error | A hidden sounding note is not a playback copy and the option for hidden notes is set to refuse it. |
| `HIDDEN_NOTE_REMOVED` | info | Left out a playback copy or a hidden note selected with `drop`. |
| `HIDDEN_NOTE_SHOWN` | info | The option to show hidden notes made a hidden note without a printed match visible. |
| `HIDDEN_NOTE_MARK_MOVED` | info | Moved a sign from a hidden note to a printed note. |
| `HIDDEN_NOTE_MARK_DROPPED` | info | A hidden note in either input lost a printed sign or lyric, or the importer removed the other end of a tie, slur, glissando or slide whose first or last sign was left out. |
| `IMPORT_IO` | error (program) | The source file could not be read or the output could not be written. |
| `INCONSISTENT_PART_MEASURES` | error | Parts have different numbers of measures, give different numbers to the same measure or disagree on the length of a measure longer than its meter. |
| `INCONSISTENT_PART_REPEATS` | error | Parts give different counts for the same repeat. |
| `INVALID_MEASURE_NUMBER` | error | Measure numbering restart is out of range. |
| `INVALID_MUSESCORE` | error | The main MuseScore score, part order, time or pitch is inconsistent. |
| `INVALID_MUSICXML_ACCIDENTAL` | error | An accidental has a cautionary, parentheses, bracket or editorial value other than yes or no. |
| `INVALID_MUSICXML_APPEARANCE` | error | An accidental has an invalid size, a font size is neither a positive point size nor a named size, or a dynamic has both brackets and parentheses. |
| `INVALID_MUSICXML_ATTRIBUTES` | error | The octave change of a clef or a chromatic, diatonic or octave value of a transposition is malformed or out of range. |
| `INVALID_MUSICXML_BARLINE` | error | A barline has an unknown location or stands in the middle before any music in the measure. |
| `INVALID_MUSICXML_BEAM` | error | Invalid `<beam>` values or a beam sequence that cannot be read. |
| `INVALID_MUSICXML_BRACKETS` | error | An accidental has both brackets and parentheses. |
| `INVALID_MUSICXML_CHORD` | error | A chord lacks a first note, contains a rest, has notes of different lengths or visibility, repeats a pitch or instrument on one staff with different details or IDs, or cannot be split into two voices sharing a stem. |
| `INVALID_MUSICXML_DIRECTION` | error | A direction without a `<direction-type>` or a rule, or an invalid value in one, for example an unknown `<beat-unit>`. |
| `INVALID_MUSICXML_DIVISIONS` | error | Divisions are zero or malformed or the importer encounters a duration before any divisions have been given. |
| `INVALID_MUSICXML_DURATION` | error | A duration is missing, malformed, out of range or inconsistent with the other lengths in the measure. This includes a note whose written length conflicts with its duration in parts with different meters. |
| `INVALID_MUSICXML_DYNAMICS` | error | A dynamic has an unknown sign or its visible signs and text are empty. |
| `INVALID_MUSICXML_ENDING` | error | An invalid `<ending>` (numbers, type, nesting). |
| `INVALID_MUSICXML_FERMATA` | error | The type of a fermata is neither upright nor inverted. |
| `INVALID_MUSICXML_GRACE` | error | The percentage of time borrowed for a grace note falls outside 0 to 100. |
| `INVALID_MUSICXML_HARMONY` | error | A chord degree is not a whole number from 0 to 255 or an inversion is not a nonnegative whole number in range. |
| `INVALID_MUSICXML_KEY` | error | A key signature has an invalid number of fifths, unequal numbers of steps and alterations, or an invalid alteration. |
| `INVALID_MUSICXML_LYRIC` | error | A syllable is marked with a value other than single, begin, middle or end. |
| `INVALID_MUSICXML_LYRIC_LANGUAGE` | error | A `<lyric-language>` lacks `xml:lang`, or a verse has conflicting languages. |
| `INVALID_MUSICXML_MEASURE` | error | The score has no measures, or a measure has no number or no length. |
| `INVALID_MUSICXML_MEASURE_STYLE` | error | A multiple rest has no whole number of measures of zero or more. |
| `INVALID_MUSICXML_METER` | error | The first measure of a part has no time signature, or a time signature has missing, misplaced or invalid values or an unknown symbol. |
| `INVALID_MUSICXML_NON_ARPEGGIATE` | error | A non-arpeggiation bracket has other than two marks, one for the bottom and one for the top. |
| `INVALID_MUSICXML_NOTATION` | error | An invalid `type` of a notation element. |
| `INVALID_MUSICXML_NOTE` | error | A note without exactly one pitch, rest or unpitched element, or an unpitched note without a usable place on the staff. |
| `INVALID_MUSICXML_NUMBER` | error | A number or decimal value that is not valid where it is used, for example a non-positive duration. |
| `INVALID_MUSICXML_OCTAVE_LINE` | error | An octave line has an invalid type, or its starts and stops do not match. |
| `INVALID_MUSICXML_PAGE` | error | A page number is not a positive whole number. |
| `INVALID_MUSICXML_PART` | error | The part list has no entries, a missing, empty or repeated ID, or a different set or order of parts from the music. |
| `INVALID_MUSICXML_PEDAL` | error | A `<pedal>` whose start, change and stop cannot be matched. |
| `INVALID_MUSICXML_PITCH` | error | A pitch has a missing or invalid step, a missing octave or one outside −2 to 11, or lies outside the writable range after transposition. |
| `INVALID_MUSICXML_REPEAT` | error | An invalid `<repeat>`: its direction or `times`, or a repeat start without an end. |
| `INVALID_MUSICXML_SHAPE` | error | An element that must occur once occurs several times or not at all. |
| `INVALID_MUSICXML_SLUR` | error | A slur joins two rests, ends at a rest that is not printed where its staff has no other single note, has no start or no stop, or can end several slurs. |
| `INVALID_MUSICXML_SOUND` | error | A playback instruction or the direction containing it has an unexpected element, a child in the wrong order or a missing or invalid value. |
| `INVALID_MUSICXML_SPAN` | error | A line (bracket, dashes and similar) whose start and stop cannot be matched. |
| `INVALID_MUSICXML_STAFF` | error | A staff number or count is zero or malformed, or a direction names a staff the part does not have. |
| `INVALID_MUSICXML_TIE` | error | A printed tie cannot be matched to an end or fails the checks for a printed tie in the imported score. |
| `INVALID_MUSICXML_TRANSPOSE` | error | A transposition lacks a chromatic value, specifies an interval MuJSON cannot name or conflicts with another transposition at the same time. |
| `INVALID_MUSICXML_TUPLET` | error | An invalid tuplet ratio or `<time-modification>`. |
| `INVALID_MUSICXML_WEDGE` | error | A `<wedge>` whose start and stop cannot be matched. |
| `INVALID_MXL` | error | An MXL archive that is not a valid ZIP container or has no readable `META-INF/container.xml` root file. |
| `INVALID_ROUTE_PASSES` | error | Pass numbers are malformed, repeated, outside the positive 32-bit range, prefixed with zero or a plus sign, or not separated by commas. |
| `INVALID_SCORE_ARTICULATION` | error | A note has two incompatible versions of the same sign. |
| `INVALID_TUPLET_COVERAGE` | error | A tuplet is marked but the notes keep their usual durations. |
| `INVALID_UTF8` | error | The MusicXML text is not valid UTF-8. |
| `INVALID_XML` | error | The input is not well-formed XML. |
| `MISSING_MUSICXML_ROUTE_RULE` | error | A printed segno or coda lacks its playback attribute, or printed jump words have no playback instruction in the same direction. |
| `MISSING_MUSICXML_ROUTE_SIGN` | error | A playback instruction for a jump or stop has no printed label. |
| `NOTATION_ACCIDENTAL_CONTEXT_UNAVAILABLE` | error | The key or the preceding notes do not establish whether an accidental is needed. |
| `ROUTE_TARGET_MISSING` | error | A jump has no matching target or more than one with the same name in the playback instructions. The importer looks for a segno before the jump and a coda after it. |
| `UNKNOWN_MUSICXML_PRIVATE_USE_FONT` | error | Text contains a private-use character whose font is unknown or is not a SMuFL font. |
| `UNREPRESENTABLE_DURATION` | error | The duration of a note and its written value with its tuplets do not agree. |
| `UNVERIFIED_MUSICXML_ROUTE_EXIT` | error | The playing order does not determine on which visit to follow Fine or To Coda. |
| `XML_RESOURCE_LIMIT` | error (capacity) | The XML source exceeds a budget: its size, the number of nodes, the nesting depth, or the number of parts, staves, measures or notes. |
| `MXL_RESOURCE_LIMIT` | error (capacity) | The MXL archive exceeds a budget: its size, the number of members, the size of the container description or of the uncompressed score member. |

## Refusals: unsupported source features (exit status 3)

| Code | Severity | Condition |
| --- | --- | --- |
| `UNSUPPORTED_ENDING_WITHOUT_REPEAT` | error | No repeat sign ends with this ending; its bracket may stop before the measure where the repeat goes back. |
| `UNSUPPORTED_HIDDEN_REST_MARK` | error | A fermata on a note or rest left out needs a printed note on its staff at that time with no conflicting fermata. |
| `UNSUPPORTED_MID_MEASURE_ATTRIBUTES` | error | A `<divisions>` element occurs away from the start of a measure. |
| `UNSUPPORTED_MUSESCORE_CONTENT` | error | A written duration, context change, tie or other feature needs a choice about the music. |
| `UNSUPPORTED_MUSESCORE_ELEMENT` | error | An unfamiliar feature occurs at this place in a MuseScore file. |
| `UNSUPPORTED_MUSESCORE_STAFF` | error | A staff has no usable tuning, changes tuning or capo, hides sounding music, or uses an unsupported clef. |
| `UNSUPPORTED_MUSESCORE_TAB` | error | A tablature repeats only some of the notes of the staff next to it, or two tablatures repeat the same music in one part. Check where the two rows diverge so the common notes do not sound twice. |
| `UNSUPPORTED_MUSESCORE_VERSION` | error | Open the older file and save it again with MuseScore 4. |
| `UNSUPPORTED_MUSICXML_ACCORDION_REGISTRATION` | error | The file specifies an accordion registration. |
| `UNSUPPORTED_MUSICXML_ARTICULATION` | error | An articulation has no corresponding mark in MuJSON. |
| `UNSUPPORTED_MUSICXML_ATTRIBUTE` | error | An element has an attribute the importer does not support there. The message names the attribute. |
| `UNSUPPORTED_MUSICXML_BEAM_SCOPE` | error | A beam remains open at the end of a voice. |
| `UNSUPPORTED_MUSICXML_CLEF` | error | The clef sign or its line is missing where required, or the combination of sign and line is outside the supported clefs. |
| `UNSUPPORTED_MUSICXML_DIRECTION` | error | A direction type the importer does not support (the message names it). |
| `UNSUPPORTED_MUSICXML_ELEMENT` | error | An element occurs where the importer cannot read it in the score or archive description. This includes a bracket or brace between staves in a part. |
| `UNSUPPORTED_MUSICXML_FERMATA` | error | A fermata shape is unknown, or a note or barline has conflicting fermata shapes or markings on the same side. |
| `UNSUPPORTED_MUSICXML_FINGERING` | error | A `<fingering>` with nested elements or attributes that MuJSON has no field for. Placement coordinates are ignored. |
| `UNSUPPORTED_MUSICXML_FORMAT` | error | The root element is neither `score-partwise` nor `score-timewise`. |
| `UNSUPPORTED_MUSICXML_GRACE_ATTACHMENT` | error | A group of grace notes has no unambiguous main note. |
| `UNSUPPORTED_MUSICXML_GRACE_CONTEXT` | error | An octave line separates grace notes from their main note. |
| `UNSUPPORTED_MUSICXML_GRACE_CUE` | error | A printed grace note is marked as a cue outside an ossia staff in a score with several parts. |
| `UNSUPPORTED_MUSICXML_GRACE_TIMING` | error | Grace timing written as `make-time` or a non-zero `steal-time-*`, which MuJSON does not record. |
| `UNSUPPORTED_MUSICXML_GRACE_TUPLET` | error | A grace note has a tuplet marking or a time modification other than one to one. |
| `UNSUPPORTED_MUSICXML_GUITAR_TECHNIQUE` | error | A playing technique of a string instrument that MuJSON has no field for, for example the fingers of the plucking hand. |
| `UNSUPPORTED_MUSICXML_HARMONY_DEGREE_TEXT` | error | The text attributes on the value and type of a chord degree are not both absent. The only exception is a chord with a complete text suffix, no symbol substitution and two empty attributes on every degree, all unaltered. |
| `UNSUPPORTED_MUSICXML_HIDDEN_HOST` | error | A sign on an omitted note or rest has no unambiguous printed note to take it, or different signs would move to different notes. |
| `UNSUPPORTED_MUSICXML_INTERCHANGEABLE` | error | An alternative time signature uses a symbol or a relationship other than numbers with the alternative in parentheses. |
| `UNSUPPORTED_MUSICXML_KEY` | error | A key given as a number of fifths falls outside the range MuJSON can write after transposition. |
| `UNSUPPORTED_MUSICXML_LYRIC` | error | Syllables of the same verse specify different passes. |
| `UNSUPPORTED_MUSICXML_LYRIC_ON_INVISIBLE_NOTE` | error | A note with an invisible head carries lyrics and signs or playback instructions of its own, or has no unique printed match of the same pitch, staff, start and rhythm in another voice without cues, ties or pass restrictions. |
| `UNSUPPORTED_MUSICXML_MEASURE_STYLE` | error | Measure repeats, beat repeats and slash notation. |
| `UNSUPPORTED_MUSICXML_MICROTONE` | error | Fractional pitch alteration. |
| `UNSUPPORTED_MUSICXML_NON_ALIGNED_METER` | error | The parts have different time signatures in one measure, and under none of them do the notes and rests of all parts end together; or a part has two in one measure, for example one for each staff. |
| `UNSUPPORTED_MUSICXML_OCTAVE_LINE` | error | An octave line has a direction other than up or down or a size other than 8, 15 or 22. |
| `UNSUPPORTED_MUSICXML_ORNAMENT` | error | An ornament has no corresponding sign in MuJSON. |
| `UNSUPPORTED_MUSICXML_PEDAL` | error | A printed pedal glyph has no unique matching pedal instruction at that time, or a pedal has neither a sign nor a bracket. |
| `UNSUPPORTED_MUSICXML_PITCH` | error | An alteration cannot be read as a whole number of semitones in range or has no spelling from double flat to double sharp. |
| `UNSUPPORTED_MUSICXML_PRINT_OBJECT` | error | The file hides a sign that cannot be hidden, a clef outside the start of an ossia, or a staff in a measure where it has notes. |
| `UNSUPPORTED_MUSICXML_SMUFL_GLYPH` | error | A music symbol has a name or private-use character MuJSON cannot read. |
| `UNSUPPORTED_MUSICXML_STAFF_LINES` | error | A staff with a clef for pitches and neither five lines nor one, a staff whose number of lines changes, or a number that is not positive. |
| `UNSUPPORTED_MUSICXML_TAB` | error | A tablature without a tuning, or whose tuning, capo or transposition changes; a staff with the clef of a tablature and another one; a transposing one without any fret; a note of a tablature without a string, with two frets, or whose pitch is not that of its fret; notes that are not quite those of the staff beside the tablature. |
| `UNSUPPORTED_MUSICXML_TECHNICAL` | error | A playing technique has no corresponding sign in MuJSON. |
| `UNSUPPORTED_MUSICXML_TIE_SEMANTICS` | error | A playback tie, a tie between silent cues or a printed tie at a grace note lacks a required matching end or sign, or a tie fails the playback checks of MuJSON. |
| `UNSUPPORTED_MUSICXML_TRANSPOSE` | error | A transposition has a staff number or a `<double>` element. |
| `UNSUPPORTED_MUSICXML_TUPLET` | error | A tuplet starts while another with the same number is still open. |
| `UNSUPPORTED_MUSICXML_UNMARKED_TUPLET` | error | A time modification implies a tuplet whose beginning and end are not marked. |
| `UNSUPPORTED_MUSICXML_UNPRINTED_ENDING` | error | No part prints this ending. |
| `UNSUPPORTED_MUSICXML_VERSION` | error | The declared version is not one of 1.0, 1.1, 2.0, 3.0, 3.1 or 4.0. |
| `UNSUPPORTED_MXL_CONTAINER` | error | An MXL archive feature the importer does not read (for example a compression method or an encrypted member). |
| `UNSUPPORTED_TUPLET_CONTENT` | error | A written tuplet has no printed notes or rests. |
| `UNSUPPORTED_UNPITCHED_CLEF` | error | Percussion clef specifies a line. |
| `UNSUPPORTED_UNPITCHED_INSTRUMENTS` | error | An unpitched note names several instruments. |
| `UNSUPPORTED_VOICE_OVERLAP` | error | A note or rest begins before the one before it in its voice has ended. |
| `UNSUPPORTED_XML_DTD` | error | A DTD internal subset or entity declaration. |
| `UNSUPPORTED_XML_ENCODING` | error | The file declares an encoding other than UTF-8. |
| `UNSUPPORTED_XML_NAMESPACE` | error | An element has a namespace. The importer accepts unqualified elements only. |

## Notices

| Code | Severity | Condition |
| --- | --- | --- |
| `ARPEGGIO_ENCLOSED_HEADS_INCLUDED` | info | The two outer notes of an arpeggio enclose other notes, which the arpeggio also covers. |
| `COMMON_TIME_SIGNATURE_CHOSEN` | info | From here the parts have different time signatures; the message names the one that gives the length of the measures. Or the source counts a measure in the time signature before, which the message names, or an offset in one of two that the source leaves open (README, Conversion rules). |
| `DEFAULTED_DIRECTION_SCOPE` | info | A direction without a staff number was applied to the whole part. |
| `DEFAULTED_REPEAT_COUNT` | info | A backward repeat has no count or endings. The importer used two passes. |
| `DEFAULTED_STAFF` | info | The first measure gives no staff count or a note has no staff number. The default is 1. |
| `DEFAULTED_VOICE` | info | A note or rest other than a grace note gives no voice. Voice 1 is the default. |
| `DISPLAY_CUES_AS_SMALL_NOTES` | warning | Small playable notes marked as cue in a single-part score were kept as played small notes. |
| `DUPLICATE_MUSICXML_LYRIC` | info | The same syllable is written twice under this note; it was kept once. |
| `DUPLICATE_MUSICXML_MARK` | info | An identical mark, or an equivalent SMuFL and named articulation, on the same head was merged. |
| `EMPTY_CREDIT_DROPPED` | info | Left out a credit containing only blank words. |
| `HELD_SOUND_TIE` | info | On a route, the tied notes do not meet: the first note ends before the continuation starts. |
| `HIDDEN_CUES_REMOVED` | info | Hidden cue notes were left out. |
| `HIDDEN_KEY_CHANGE_DROPPED` | info | The file hides a key change. The importer left it out. |
| `HIDDEN_RESTS_REMOVED` | info | Hidden rests (or notes with an invisible head that carry nothing) were left out. |
| `HIDDEN_REST_MARK_DUPLICATE` | info | An omitted note or rest has the same fermata as a printed note on the same staff at the same time. One copy was kept. |
| `HIDDEN_REST_MARK_MOVED` | info | A fermata was moved to a printed note at the same time, or a breath mark was kept where an omitted note or rest began. |
| `IGNORED_EMPTY_CREDIT_WORDS` | info | Left out blank page-credit words. |
| `IGNORED_HIDDEN_ACCIDENTAL` | info | Left out an accidental that was hidden and unnecessary. |
| `IGNORED_HIDDEN_NOTATION` | info | Hidden signs on notes, such as staccato dots or fermatas, were left out. One notice counts the signs of one kind in a part. |
| `IGNORED_HIDDEN_STAFF` | info | A staff is hidden where it has no notes. The importer kept the staff and its rests. One notice counts the places for a staff. |
| `IGNORED_MUSESCORE_LAYOUT` | info | Page layout and automatic positions were left out. |
| `MUSESCORE_PRINT_LOSS` | info | A local print setting or an instrument detail cannot be represented, a separate frame has no musical address, a sign has no printable equivalent, or only part of its inscription fits. The notice identifies what was omitted or retained. |
| `MUSESCORE_OSSIA_READ` | info | A separate staff became one or more ossias. The notice identifies both staves and the measures of each passage. |
| `MUSESCORE_WORDS_CANDIDATE` | info | The printed timing or pedal instruction remains text. Review it before playback. |
| `IGNORED_MUSESCORE_PLAYBACK` | info | Mixer settings and performance controls were left out. |
| `IGNORED_MUSICXML_LAYOUT` | info | The file contains credits, headings, layout or style settings that the importer uses in part or leaves out. The message lists them. |
| `IGNORED_MUSICXML_SEMANTICS` | info | The file contains settings the importer omits, including playback instructions, instrument details, key modes or verse labels. The message lists the omitted settings. |
| `IGNORED_MUSICXML_SOUND_TEMPO` | info | Left out the playback tempo at … |
| `IMPLIED_ENDING_END` | info | The last ending has no closing sign. Extended it to the end of the score. |
| `IMPLIED_REPEAT_START` | info | This part has a backward repeat with no printed start here. |
| `INDEPENDENT_MUSICXML_DURATION` | warning | A hidden rest other than a measure rest has no time modification and its duration differs from the length given by its note value and dots. |
| `INFERRED_CROSS_VOICE_TIE` | info | The tie ends at the next note of its pitch in another voice. |
| `INFERRED_REPEAT_TIE` | info | The tie connects only on the route visits where the same pitch continues. |
| `INVISIBLE_NOTEHEAD_DROPPED` | info | Left out this note because its notehead is invisible. |
| `IRREGULAR_MUSICXML_MEASURE` | warning | The music lasts longer than the time signature allows. |
| `JUMP_AFTER_LAST_PASS` | info | A repeat goes back where a D.C. or D.S. without `time-only` stands; as is usual in print, the jump is taken after the last pass. |
| `JUMP_AMID_REPEATS` | info | A repeat goes back where a D.C. or D.S. stands, and which of the two comes first is not certain; the jump is taken on the first arrival. |
| `MUSICXML_ACCIDENTAL_LOSS` | info | An accidental is on an unpitched note or uses a sign the importer cannot reproduce and has no explicit SMuFL glyph. The pitch was kept. |
| `MUSICXML_ANALYSIS_LABELS_DROPPED` | info | Left out the harmonic analysis labels. The message gives their number. |
| `MUSICXML_BEAM_ENDPOINT_LOSS` | info | A beam starts or ends on a hidden notehead or crosses a gap in the printed notes. The importer left out the beam or the part across the gap. |
| `MUSICXML_CLEF_POSITION_LOSS` | info | Used the first clef on this staff as its starting clef. |
| `MUSICXML_COLOR_LOSS` | info | A time signature, key signature or clef has an explicit colour other than `#000000`. The importer left out the colour. |
| `MUSICXML_CREDIT_IMAGE_LOSS` | info | A page credit contains a picture, which was left out. |
| `MUSICXML_CUE_LYRIC_DIVIDED` | info | The syllables at a cue note form no complete word and were kept as separate words. |
| `MUSICXML_DIRECTION_BEFORE_GRACES` | info | Placed the direction before the grace notes that start at the same time. |
| `MUSICXML_DIRECTION_LOSS` | info | A direction without a printable equivalent, an unmatched end of a wavy line or an overlapping start of a wavy line was left out. |
| `MUSICXML_DYNAMIC_AS_TEXT` | info | Dynamics that are not one standard sign were read as printed text. |
| `MUSICXML_DYNAMIC_TEXT_RETAINED` | info | A dynamic has a standard value and custom text. The importer kept both. |
| `MUSICXML_FEATHERED_BEAM_LOSS` | info | A feathered beam was printed as an ordinary beam. |
| `MUSICXML_FINGERING_DROPPED` | info | A fingering other than the digits 0 to 5 was left out. |
| `MUSICXML_FINGERING_STACK_LOSS` | info | Fingerings written together cannot be distributed unambiguously among the notes. The importer kept them together. |
| `MUSICXML_FINGERING_STYLE_LOSS` | info | The two numbers of a finger change have different placements. Both were given the first placement. |
| `MUSICXML_FINGERING_SUBSTITUTION_LOSS` | info | A finger change gives no starting number. The importer kept the number shown. |
| `MUSICXML_FOLLOW_PART_CANDIDATE` | info | Printed words suggest following another part; kept as text for review. |
| `MUSICXML_FREE_TIME_CANDIDATE` | info | Printed words suggest free timing; kept as text for review. |
| `MUSICXML_FRET_DIAGRAM_LOSS` | info | The fret diagram of a chord symbol was left out; the symbol is kept. |
| `MUSICXML_GRACE_STEM_LOSS` | info | The grace uses its default stem. |
| `MUSICXML_GRACE_TUPLET_NUMBER_LOSS` | info | Left out the tuplet number drawn on a beam of grace notes. |
| `MUSICXML_HARMONY_AS_TEXT` | info | MuJSON cannot write this chord symbol. Kept its printed name as text. |
| `MUSICXML_HIDDEN_DYNAMIC_TEXT_OMITTED` | info | An unprinted or empty `<dynamics>` was left out. |
| `MUSICXML_INVISIBLE_HEAD_DUPLICATE` | info | A notehead that is not printed matches the pitch and rhythm of a note in another voice on the same staff. The importer kept one copy. |
| `MUSICXML_INVISIBLE_HEAD_LYRIC_LOSS` | info | Left out a lyric on an invisible notehead. |
| `MUSICXML_KEY_CANCELLATION_LOSS` | info | The requested cancellation differs from the naturals implied by the key change or places them elsewhere. |
| `MUSICXML_LINE_CANDIDATE` | info | Letters spread over several notes may be one line written with letters; kept as text for review. |
| `MUSICXML_LYRIC_ELISION_LOSS` | info | Left out this lyric because MuJSON cannot print the sign joining its syllables. |
| `MUSICXML_LYRIC_UNDERSCORE_EXTENDER` | info | Read trailing underscores as a lyric extender. |
| `MUSICXML_METRONOME_EMPTY_RATE` | info | The metronome number is blank. Kept the beat without a tempo. |
| `MUSICXML_METRONOME_PRINT_HIDDEN` | info | An unprinted or blank `<metronome>` was left out. |
| `MUSICXML_MULTI_REST_SPLIT_LOSS` | info | The imported score groups measures of rest differently from the file. |
| `MUSICXML_MULTI_REST_STAFF_LOSS` | info | A multiple rest is specified for one staff. The importer applied it to the whole part. |
| `MUSICXML_MULTI_REST_SYMBOLS_LOSS` | info | Used the usual signs for this multi-measure rest. |
| `MUSICXML_OPTIONAL_MATERIAL_CANDIDATE` | info | Words near a small note or one in parentheses suggest optional music. They were kept as text for review. |
| `MUSICXML_OSSIA_CANDIDATE` | info | Printed signs or the part name suggest an alternative passage. The music was kept as written for review. |
| `MUSICXML_PAGE_BASELINE_LOSS` | info | Aligned the bottom of the text with the line on which the letters stand. |
| `MUSICXML_PAGE_NUMBER_DROPPED` | info | The source prints a page number calculated by the page layout. The importer left it out. |
| `MUSICXML_PARALLEL_LYRIC_LINES` | info | Two voices sing at the same time under one lyric number; each was given a line of its own. |
| `MUSICXML_PART_GROUP_LOSS` | info | Part-group properties that MuJSON does not record were left out. |
| `MUSICXML_PART_GROUP_NAME_LOSS` | info | Left out the name or abbreviation of the group of parts. |
| `MUSICXML_PASS_TEXT_REVIEW` | info | Printed words name a pass and were kept as text for review. |
| `MUSICXML_PASS_VARIANT_CANDIDATE` | info | Printed signs suggest that the music changes on another pass. They were kept as written for review. |
| `MUSICXML_PEDAL_LAYOUT_GAP_DROPPED` | info | A break of the pedal line that is only printed is left out; the pedal is one span. |
| `MUSICXML_PEDAL_SIGN_LOSS` | info | A labelled pedal span cannot print just an end hook. |
| `MUSICXML_PRINTED_BLANK_RUN` | info | Left out a blank direction or a fragment of text that prints nothing. |
| `MUSICXML_PRINTED_RUN_POSITION_LOSS` | info | Kept independently positioned words separate. |
| `MUSICXML_PRINTED_RUN_STYLE_LOSS` | info or warning | The importer used one style for text runs with different appearances (info), or used a music symbol where a dynamic gives both text and a symbol (warning). |
| `MUSICXML_PRINTED_WORDS_MERGED` | info | Joined adjacent words into one line of text. |
| `MUSICXML_REST_LYRIC_LOSS` | info | A lyric on a rest was left out. |
| `MUSICXML_REST_NOTEHEAD_LOSS` | info | Used the usual sign for this rest. |
| `MUSICXML_ROUTE_REPRINT_DROPPED` | info | One part repeats a printed jump or navigation sign at the same position with the same name, passes and inscription. Only one copy was kept. |
| `MUSICXML_SOFT_PEDAL_TEXT_CANDIDATE` | info | Printed words suggest the soft pedal and were kept as text for review. |
| `MUSICXML_SPARSE_LYRIC_LINE` | warning | In a score without repeats, targets and jumps, a lyric line counts as a verse and so adds a round to the repeat derived from the lyrics (rule `strophic_repeat`), but has words in fewer than half as many measures as the longest line of its language group. It may be a variant word or a remark. The message counts measures from 1 in written order. Not reported when another language group without such a line has the same number of verses. |
| `MUSICXML_STAFF_LINES_LOSS` | info | A staff with a clef for pitches has one line; it was read with five. Or a tablature has another number of lines than of tuned strings; it was read with a line for each string. |
| `MUSICXML_STRAIGHT_CANDIDATE` | info | Printed words suggest straight rhythm; kept as text for review. |
| `MUSICXML_SWING_CANDIDATE` | info | Printed words suggest swing; kept as text for review. |
| `MUSICXML_TABLATURE_LOSS` | info | A sign that only the tablature has, and not the staff whose notes it prints; something else that MuJSON does not print on a tablature: key signatures, octave lines, noteheads other than a cross, places of rests, frets as letters; a fret, tuning or capo of a staff that is no tablature. |
| `MUSICXML_TEMPO_RETURN_CANDIDATE` | info | Printed words suggest a return to an earlier tempo; kept as text for review. |
| `MUSICXML_TEXT_DECORATION_LOSS` | info | An underline, overline, strikethrough, superscript or subscript attribute has a value other than `0` and was left out. |
| `MUSICXML_TREMOLO_PLACEMENT_LOSS` | info | Placed the tremolo strokes according to the stems. Left out the separate position. |
| `MUSICXML_TIED_WITHOUT_TIE` | warning | A printed tie without matching playback ties was kept as printed. |
| `MUSICXML_TUPLET_TYPE_GLYPH_LOSS` | info | A tuplet number has note symbols beside it. The importer left out the symbols. |
| `MUSICXML_VERSION_MISMATCH` | warning | The DOCTYPE PUBLIC version and the root `version` disagree. |
| `NESTED_REPEATS` | info | A repeat stands inside another one and is played each time through. |
| `NONCANONICAL_MUSICXML_METRONOME_RATE` | info | Wrote the metronome number in standard form. |
| `OVERLAPPING_SOUND_TIE` | info | Two tied notes overlap on a path through the music. The continuation starts before the first note ends. |
| `PAGE_TEXT_FROM_METADATA` | info | The file has no printed title or names of its own. The importer used its metadata for the page text. |
| `SECTION_SPLIT_UNBALANCED` | warning | No adjacent measure in playing order completes a short measure, or the pickup and short final measure together do not equal one measure in either meter. Only the first such case is reported. |
| `SECTION_SPLIT_WITHOUT_BOUNDARY` | info | Two short measures form a full measure in playing order and neither end of the reported measure has a section boundary. Only the first such case is reported. |
| `RESTORED_REQUIRED_ACCIDENTAL` | info | The source hides an accidental needed to read the pitch. The score prints it. |
| `SOURCE_REPAIRED` | info | The importer repaired an unambiguous defect of the source; the message says what was changed (README, Conversion rules), for example the side given to a slur that states none beside another with the same ends. Where a repair would not be unambiguous, the source is refused. For a MuseScore drum key without a table entry, the first notice on each staff gives its measure, staff and the unnamed instrument used instead (README, MuseScore 4 input). |
| `STAFF_DYNAMIC_SCOPE_PROVEN` | info | Simultaneous dynamics differ between staves and were applied to their respective staves. |
| `STROPHIC_REPEAT_DERIVED` | info | The source has no repeat signs, but its verses make the score repeat (rule `strophic_repeat`). |
| `UNPRINTED_LYRIC_DROPPED` | info | Left out an unprinted lyric. |
| `UNPRINTED_PEDAL_DROPPED` | info | An unprinted or blank `<pedal>` was left out. |
