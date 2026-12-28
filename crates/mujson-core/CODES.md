# mujson-core codes

The codes `mujson-core` reports, with their severity, the condition behind each,
and the sections of the [MuJSON specification](https://github.com/mujson/spec) that state the
rules. `core`, `presentation`, `canonical` and `choices` are its documents, so `core 3.6` is
Section 3.6 of [core.md](https://github.com/mujson/spec/blob/main/spec/core.md). The specification defines the rules
and the findings about the content of an accepted file (canonical 5.2); it does not define
these codes. They are this implementation's names, stable across its versions,
and they are the constants of `mujson_core::codes`.

- **Severity** is the `mujson_core::Severity` of the finding: `error` refuses the input,
  `warning` and `info` accompany an accepted score as a `Notice`.
- **error (capacity)** marks a refusal because the input exceeds a capacity of
  the implementation, not because it breaks a rule of the format (core 2.5).
  Such a diagnostic carries `"category": "ResourceLimit"`. The
  limits are listed in the crate documentation, section *Resource limits*.
- A code may be reported for several conditions; the message says which one.
  Programs match on the code, not on the message.

## Codes

| Code | Severity | Condition | Specification |
| --- | --- | --- | --- |
| `CHOICE_CROSSES_ROUTE` | error | The stretch an optional cut skips contains a repeat or ending boundary or the cut of another jump. | choices 2.4 |
| `CHOICE_SPLITS_ITEM` | error | The cut or destination of an optional cut lies inside an item or a two-note tremolo. | choices 2.4 |
| `COMPETING_OPTIONAL_CUT` | error | On an arrival that an optional cut matches, another jump at the cut also matches or a repeat returns there, in some checked reading. | choices 2.4 |
| `CONFLICTING_CHORD_APPEARANCE` | error | The appearance choices of one chord disagree (for example two stem or beam choices). | presentation 3.2 |
| `CROSSED_INTERIOR_BARLINE` | error | An item crosses an interior barline in its scope. | core 6.4 |
| `CROSSED_ROUTE_CUT` | error | A note, chord or tuplet crosses the cut of a jump or target. | core 11.3 |
| `DIRECTION_TIMES_EXCEED_ROUTE` | warning | A direction's or hairpin's passes are not reached. | choices 3.6 |
| `DUPLICATE_BARLINE_PLACE` | error | Two barlines at the same cut and scope. | core 6.4 |
| `DUPLICATE_ID` | error | A name is declared twice. | core 3.3 |
| `DUPLICATE_SPAN` | error | A span row that agrees with another one of its table in every field and in its appearance, by their effective values and names aside; also a second tie between the same two heads. | presentation 6.3 |
| `EMPTY_LOOP_BODY` | error | An open repeat with endings has no common body before its first ending. | choices 2.5 |
| `EMPTY_OSSIA_STAFF` | error | An ossia has no printed item from which its range can be derived. | core 5.3 |
| `INAPPLICABLE_HARMONY_STYLE` | error | A chord symbol style field does not apply to its chord. | presentation 4.4 |
| `INCOMPLETE_CHOICE_WORD` | error | A choice splits a lyric word: a checked reading sings a part of it that the printed reading does not. | choices 3.4 |
| `INCONSISTENT_STROPHIC_PASSES` | error | Language groups propose different strophic counts, or there are separate strophic sections. | core 13.5 |
| `INVALID_ACCIDENTAL_SMUFL` | error | An accidental glyph that does not denote the written accidental. | presentation 2.4 |
| `INVALID_ACCIDENTAL_WITH_NATURAL` | error | `with_natural` on an accidental that is not a sharp or flat. | presentation 3.1 |
| `INVALID_AFTER_GRACES` | error | `after_graces` without a qualifying before-grace at that cut. | core 6.6 |
| `INVALID_ANCHOR_EVENT` | error | A reference that must name a note or grace note (or, for a slur, a rest) names something else, or a malformed note point. | core 3.3, 3.6, 10.1, 10.5, presentation 3.1 |
| `INVALID_ANCHOR_POSITION` | error | An invalid global cut or note point, or a reference that must name a measure. | core 3.6, 10.1 |
| `INVALID_APPEARANCE_PROPERTIES` | error | An invalid or inadmissible appearance field value (for example a colour, `grace_cue` on an ossia, or a position outside −32 to 32). | presentation 3.1, 6.5, 5.2, 5.3, 1.2, 2.1, 2.2, 3.3, 3.5, 4.1, 6.4, core 3.4 |
| `INVALID_APPEARANCE_REFERENCE` | error | An appearance row whose address is invalid, duplicated or carries no choice. | presentation 1.2, 3.1, 3.2, 5.3 |
| `INVALID_APPEARANCE_SMUFL` | error | A glyph that is not an admitted synonym. | presentation 2.4 |
| `INVALID_ARPEGGIO_TARGET` | error | Arpeggio ends that do not form a group of heads in one part at one onset and side, or a head in two arpeggios. | core 10.4 |
| `INVALID_BARLINE` | error | An invalid barline row or style. | core 6.4, 3.4 |
| `INVALID_CHOICE` | error | An invalid choice point: choice points that overlap; an optional jump without text, not forward, with `con`, or with no positive length; signs that are not distinct or not associated. | choices 2.1, 2.4, 2.2, 2.3, core 3.3, 11.2, 12.1 |
| `INVALID_CHORD` | error | A chord with a rest, with fewer than two heads, or with duplicate heads that are not on two strings. | core 7.3 |
| `INVALID_CONTEXT` | error | An invalid context row (cut, scope, part reference, key accidental, a pitched clef on a staff without five lines). | core 6.5, 6.6, presentation 5.2 |
| `INVALID_DERIVATION_RULES` | error | An invalid rule-set name. | core 4.2 |
| `INVALID_DIRECTION` | error | An invalid direction value (unknown dynamic, invalid chord symbol). | core 9.2, 9.4 |
| `INVALID_DIRECTION_ORDER` | error | An invalid stacking pin on a direction. | presentation 6.1 |
| `INVALID_DIRECTION_PASSES` | error | Invalid `times`/`of` on a direction. | core 3.8 |
| `INVALID_DIRECTION_POSITION` | error | A direction row with an invalid cut or scope. | core 9.1, 3.6 |
| `INVALID_DIRECTION_SCOPE` | error | A direction scope of a level the kind does not accept. | core 3.7 |
| `INVALID_DISPLAY_STAFF` | error | A `display_staff` row for a record that does not admit one. | presentation 3.1, 6.2 |
| `INVALID_DURATION` | error | An invalid measure length or space length; a measure in free time without `length`; `align: "right"` on a measure that is not short. | core 6.1, 7.6 |
| `INVALID_DYNAMIC_RETURN` | error | A dynamic return with a value, without text, or a dynamic without value. | core 9.2 |
| `INVALID_ENCODING` | error | The input is not UTF-8. | core 3.1 |
| `INVALID_EVENT_OFFSET` | error | An item extends beyond its measure. | core 6.1 |
| `INVALID_FIGURED_BASS` | error | Invalid figures (count, empty figure, `extend`). | core 9.5, 3.12 |
| `INVALID_FINGERING` | error | An invalid fingering string, or a fingering on a rest. | core 7.7, 3.12 |
| `INVALID_GRACE_GROUP` | error | An invalid grace group, for example `slash` on a whole note or longer value. | core 7.5 |
| `INVALID_HAIRPIN_SPAN` | error | Invalid hairpin ends or kind. | core 10.1 |
| `INVALID_HAIRPIN_TIMES` | error | Invalid `times`/`of` on a hairpin. | core 3.8 |
| `INVALID_ID` | error | An invalid name, including `""`, and one of an instrument that is `rest` or has the form of a pitch. | core 3.3, 3.4, 5.4 |
| `INVALID_INSTRUMENT` | error | A `note` that is neither a pitch nor the name of an instrument of the part, or the position of an instrument outside −32 to 32. | core 5.4, 7.2 |
| `INVALID_ITEM` | error | An invalid item (written value, all-space tuplet). | core 7.1, 7.4, 3.12 |
| `INVALID_JSON` | error | Invalid JSON, duplicate keys, a missing required or unknown field, a wrong type or number of elements, `null`. | core 3.1, 3.4, 3.6, 7.1, 7.5, 8.2, 11.2, presentation 2.1, 3.1 |
| `INVALID_KEY_SIGNATURE` | error | A transposed (written) key beyond 14 sharps or flats. | presentation 5.4 |
| `INVALID_LET_RING_TARGET` | error | `let_ring` on a rest. (`let_ring` at chord level is `INVALID_MARK`.) | core 8.2 |
| `INVALID_LINE_SPREAD` | error | Spread pieces that do not reproduce the line's text at valid cuts. | presentation 3.1 |
| `INVALID_LYRIC_LANGUAGE` | error | An invalid language tag. | core 13.1 |
| `INVALID_LYRIC_LINE` | error | An invalid lyric line. | core 13.1 |
| `INVALID_LYRIC_ORDER` | error | Syllables out of written order, or two on one note. | core 13.1 |
| `INVALID_LYRIC_TARGET` | error | A syllable on a missing note, a note of another part, or a head of the wrong kind. | core 13.1 |
| `INVALID_LYRIC_TIMES` | error | Invalid `times`/`of` on a lyric line. | core 3.8, 13.3 |
| `INVALID_LYRIC_WORD` | error | An invalid word or syllable. | core 13.1 |
| `INVALID_MARK` | error | An invalid mark writing: an unknown kind, a repeated kind, a parameter the kind does not admit, a mark at the wrong chord or head level. | core 8.1, 8.2, 7.3 |
| `INVALID_MARK_ORDER` | error | An invalid stacking pin on a mark. | presentation 6.1 |
| `INVALID_MARK_TARGET` | error | A mark other than `fermata` on a barline. | core 8.1 |
| `INVALID_MARK_TEXT` | error | An invalid or empty mark text (custom articulation, custom ornament, ornament `text`). | core 8.2 |
| `INVALID_MEASURED_TREMOLO` | error | A tremolo whose members or subdivision are invalid. | core 10.5 |
| `INVALID_MEASURE_REST` | error | A whole-measure rest that does not occupy its voice's complete measure. | core 7.2 |
| `INVALID_METER_BEATS` | error | A zero numerator, or a single-numerator time signature beyond 1,024 units. | core 6.2, 3.12 |
| `INVALID_METER_BEAT_UNIT` | error | A denominator outside 1 to 1024. | core 6.2 |
| `INVALID_METER_GROUPING` | error | More than 16 numerators or more than 1,024 units in a time signature; beat groups that are not written like a time signature, do not fill theirs, or are for free time. | core 3.12, presentation 7 |
| `INVALID_NOTATED_DURATION` | error | An invalid written duration. | core 7.1, 9.3 |
| `INVALID_NOTATION_ARTICULATION` | error | An articulation on a rest other than `fermata`, `breath_mark` or `caesura`. | core 8.1 |
| `INVALID_NOTATION_BEAM` | error | A written beam depth or partial beam that cannot apply. | presentation 3.1 |
| `INVALID_NOTATION_SPAN` | error | Span ends that violate their written or routed order, or that are one head. | core 10.1, 10.3, choices 3.3, presentation 6.3 |
| `INVALID_NOTE_REPEAT_OWNER` | error | `of` without `times`, or `of` not naming a repeat containing the record. | core 3.8 |
| `INVALID_NOTE_TIMES` | error | Invalid `times` on a note, chord or rest. | core 3.8 |
| `INVALID_OCTAVE_LINE` | error | An invalid octave line. | core 10.7 |
| `INVALID_ORNAMENT_TARGET` | error | An ornament on a rest. | core 8.1 |
| `INVALID_OSSIA_SPAN` | error | A span that cannot connect to or be scoped to an ossia. | core 10.8 |
| `INVALID_OSSIA_TARGET` | error | Invalid hosts, replaced voices or appearance of an ossia; an ossia name equal to a staff name. | core 5.3, presentation 6.5 |
| `INVALID_PAGE_TEXT` | error | An invalid page text role. | core 4.4 |
| `INVALID_PART_GROUP` | error | Part groups that are not adjacent, out of order, crossing, duplicated or unknown. | presentation 3.5 |
| `INVALID_PEDAL_CHANGE_STYLE` | error | A pedal with changes not printed as `bracket` or `sign_bracket`. | presentation 4.3 |
| `INVALID_PEDAL_POSITION` | error | An invalid pedal cut. | core 10.6 |
| `INVALID_PEDAL_SPAN` | error | An invalid pedal row, including a missing `kind`. | core 10.6 |
| `INVALID_PERCUSSION_STAFF` | error | A pitched head on a staff whose clef in force is a percussion clef. | presentation 5.2 |
| `INVALID_PITCH_SPELLING` | error | A concert or written pitch outside the MIDI range, or a written one that has no spelling. | core 7.2, 5.5, presentation 5.4 |
| `INVALID_PRINTED_TEXT` | error | Invalid printed-text syntax. | core 3.10, 11.3, canonical 2.6 |
| `INVALID_PRINTED_TIE` | error | A printed tie whose ends do not connect heads of the same key. | core 10.2, choices 3.1 |
| `INVALID_RATIONAL` | error | A rational that is not well-formed. | core 3.5 |
| `INVALID_REPEAT` | error | Repeats that cross or duplicate each other; a repeat that crosses an ending boundary of the repeat around it; an invalid repeat. | core 11.2, 3.6 |
| `INVALID_REST_NOTATION` | error | `type: "measure"` on something other than a whole-measure rest, or with dots. | core 7.2 |
| `INVALID_ROUTE` | error | An invalid route record (a jump without required text, `con` on a forward jump). | core 11.2, 11.3, 3.2 |
| `INVALID_ROUTE_ENDING` | error | Endings that are not contiguous, overlap, leave passes uncovered, or do not match the repeat kind. | core 11.2 |
| `INVALID_SCOPE` | error | A scope of the wrong level, `score`, or an unknown name. | core 3.7 |
| `INVALID_SCORE` | error | No part or no measure; an invalid score structure. | core 4.1, 5.1 |
| `INVALID_SCORE_METADATA` | error | A metadata string with a character not allowed in XML, or longer than 4 MiB. | core 4.3, 3.12, 3.4 |
| `INVALID_SCORE_TEMPO_POINT` | error | An invalid tempo (`bpm`, `beat`, `equals`, text), including more than two dots on `beat` or `equals`. | core 9.3, 3.12, canonical 2.4 |
| `INVALID_SHARED_STEM` | error | A shared stem that does not join two simultaneous stemmed items in different voices on one staff. | presentation 3.6 |
| `INVALID_SLUR` | error | Slur ends in invalid order, a slur from a head to itself, or one between two rests. | core 10.3, 10.1, choices 3.2 |
| `INVALID_SOFT_PEDAL_CHANGE` | error | A soft pedal with changes. | core 10.6 |
| `INVALID_SPAN_SEGMENT` | error | A print segment or pedal change outside its span, repeated, or on a span without segmentable ends. | core 10.6, presentation 6.4 |
| `INVALID_STAFF_REFERENCE` | error | A reference that must name a staff names something else. | core 3.3, 5.2, 7.2 |
| `INVALID_STATE_RETURN` | error | A return without an earlier reachable target in the same scope. | core 9.2, 9.3, choices 3.3 |
| `INVALID_STRING_NUMBER` | error | A `string` that is not a positive integer, on a rest or an unpitched note, or twice in a chord; a note of a tablature without a `string` that the tablature has, or below its open string. | core 5.5, 7.7 |
| `INVALID_TABLATURE` | error | An invalid tablature (its strings, `capo`, `lines` beside it, or `shows`); a note where none may stand, or an unpitched one; a clef, key signature or octave line for it, or a time signature where it shows another staff. | core 5.1, 5.5, presentation 5.3 |
| `INVALID_TECHNICAL_MARK_TARGET` | error | A technical mark on a rest. | core 8.2 |
| `INVALID_TEXT_ANNOTATION` | error | An invalid text direction. | core 9.1, 3.6 |
| `INVALID_TIE` | error | A tie with no compatible pair of ends on the route, or from a head to itself. | core 10.2, 10.1, choices 3.1 |
| `INVALID_TIME_FORM` | error | A `time_form` row for a measure that writes no time signature for its scope, or a form that does not fit the time signature. | presentation 3.1, 5.1, 2.3 |
| `INVALID_TIME_SIGNATURE` | error | An invalid time signature, a first measure without `time`, or a time signature of a part or staff in free time. | core 6.1, 6.2, 3.4 |
| `INVALID_TREMOLO` | error | An invalid tremolo row. | core 10.5 |
| `INVALID_TUPLET` | error | An invalid tuplet ratio, more than 64 items in one level, or tuplets nested more than 4 levels deep. | core 7.4, 3.12 |
| `INVALID_TUPLET_BARLINE` | error | A tuplet crosses an interior barline in its scope. | core 6.4, 7.4 |
| `INVALID_TUPLET_CONTENT` | error | A tuplet whose content does not make a complete group. | core 7.4, 10.5 |
| `INVALID_UNPITCHED_STAFF` | error | An unpitched note on a staff whose clef in force is a pitched clef. | presentation 5.2 |
| `INVALID_VOICE_REFERENCE` | error | A key of a measure's `voices` that is not a declared voice name. | core 6.1 |
| `LYRIC_EXTENSION_NOT_PLAYED` | error | A choice silences a note of an extender (or its syllable) and leaves a later one. | choices 3.4 |
| `LYRIC_SLOT_CONFLICT` | error | One line sings two syllables at one moment, or two lines of one language group sing the same note. | core 13.4 |
| `LYRIC_TIMES_EXCEED_ROUTE` | warning | A syllable is sung on none of the readings for one of its listed passes. | choices 3.6 |
| `NESTED_OPEN_REPEAT` | error | An open repeat shares a measure with another repeat. | choices 2.5 |
| `NONCANONICAL_INPUT` | info | A non-canonical writing; the notice `kind` names the aspect (table below). | canonical 5.1 |
| `NOTE_TIMES_EXCEED_ROUTE` | warning | An item's passes are not reached. | choices 3.6 |
| `OMISSION_TIMES_EXCEED_ROUTE` | warning | An omission's passes are not reached. | choices 3.6 |
| `OPEN_REPEAT_NAVIGATION` | error | A jump leaves from, arrives at or passes over a cut of an open repeat. | choices 2.5 |
| `OSSIA_CHOICE_BOUNDARY_CROSSED` | error | A main item crosses the boundary of an ossia choice. | core 5.3 |
| `OSSIA_CHOICE_SLOT_MISMATCH` | error | The two sides of an ossia choice cover different durations or cuts. | choices 3.5 |
| `OSSIA_CHOICE_UNREACHED` | warning | No reading reaches an ossia choice. | choices 3.6 |
| `OSSIA_TIMES_NOT_ALLOWED` | error | `times` on an item of a choice or decoration, or on a dynamic or hairpin of a voice a choice replaces. | core 5.3, 10.8 |
| `OVERLAPPING_LYRIC_SYLLABLES` | error | Two syllables of one line on the same note. | core 13.1 |
| `OVERLAPPING_OCTAVE_LINES` | error | Octave lines on one staff overlap. | core 10.1 |
| `OVERLAPPING_OSSIA_CHOICES` | error | Two ossia choices on a common host overlap or nest. | choices 2.1 |
| `OVERLAPPING_PEDAL_SPANS` | error | Pedals of the same kind in one part overlap. | core 10.6 |
| `PERCUSSION_HAS_KEY` | error | A key signature on a staff with a percussion clef. | presentation 5.2 |
| `PRINTED_TEXT_AUTO_UNAVAILABLE` | error | `${auto}` on an object without a default text. | core 3.10 |
| `PRINTED_TEXT_VALUE_MISMATCH` | info | A printed text stands for a different value (text against value). | canonical 5.3 |
| `RESOURCE_LIMIT` | error (capacity) | The input exceeds a capacity of this implementation (see the crate documentation for the limits), musical time beyond its rationals included. Not a rule of the format. | core 2.5 |
| `SHARED_NOTEHEAD_STYLE_CONFLICT` | error | Shared noteheads with incompatible colours or brackets. | presentation 8.5 |
| `TIE_TIMES_AMBIGUOUS` | error | Competing tie ends on one visit. | choices 3.1 |
| `TIE_TIMES_EXCEED_ROUTE` | warning | A tie is not realised on some written pass. | choices 3.6 |
| `TIE_TIMES_NO_CONNECTION` | error | A tie has no selected connection. | choices 3.1 |
| `UNKNOWN_DERIVATION_RULES` | warning | A rule set other than `standard/1` and `unspecified`. | core 4.2 |
| `UNKNOWN_PRINTED_GLYPH` | error | A glyph name not in the registry. | core 3.10 |
| `UNPRINTED_COMPONENT` | info | Styling of a component that is not printed (unprinted styling). | presentation 3.1 |
| `UNREACHABLE_JUMP_POINT` | warning | Written arrival numbers of a jump or optional cut are not reached. | choices 3.6 |
| `UNREFERENCED_END_BARLINE` | info | A bare ordinary end barline, omitted (bare end barline). | canonical 2.2 |
| `UNSUPPORTED_ALTERNATING_TIME` | error | An alternating time signature. | core 6.2 |
| `UNSUPPORTED_CROSS_STAFF_BEAM_SCOPE` | error | A cross-staff beam that does not join complete onsets on two adjacent staves. | presentation 8.4 |
| `UNSUPPORTED_CROSS_STAFF_METER` | error | A head, rest or grace on a staff whose time signature is not that of the home staff of its voice. | core 6.2 |
| `UNSUPPORTED_GRACE_CONTENT` | error | Grace content that is not supported (rests, spaces, tuplets, cue, passes). | core 7.5 |
| `UNSUPPORTED_IRRATIONAL_METER` | error | A denominator that is not a power of two. | core 6.2 |
| `UNSUPPORTED_NONTRADITIONAL_KEY_TRANSPOSITION` | error | A transposition other than `+P1` applied to a concert key that is not a traditional key signature. | presentation 5.4 |
| `UNSUPPORTED_NOTATION_AUTO_SCOPE` | error | A stem choice the notation does not admit. | presentation 3.1 |
| `UNSUPPORTED_NOTATION_BEAM_SCOPE` | error | A beam choice on an item without enough flags. | presentation 3.1 |
| `UNSUPPORTED_OSSIA_CONTENT` | error | Content an ossia does not support. | core 5.3, 10.8, presentation 6.2 |
| `UNSUPPORTED_OSSIA_CROSS_STAFF` | error | A head crosses onto or out of an ossia staff, or a main item leaves the hosts of its choice. | core 5.3 |
| `UNSUPPORTED_TUPLET_SCOPE` | error | A cross-staff tuplet that does not cover two adjacent staves with complete onsets. | core 7.4 |
| `UNSUPPORTED_VERSION` | error | A format version other than 0. | core 4.1 |

## Notice kinds

Every notice has a `kind`, a lower-case refinement of its code, and a pointer
into the file as written.

**Findings about the content.** These are the findings of canonical 5.2: at most
one for a record. The pointer is that of the record or of something in it: the
`text` for *text against value*, the first head of a chord, the syllable of a
lyric line where a pass first is missing.

| Kind | Code | Severity | Finding in the specification |
| --- | --- | --- | --- |
| `printed_text_value_mismatch` | `PRINTED_TEXT_VALUE_MISMATCH` | info | Text against value |
| `unknown_derivation_rules` | `UNKNOWN_DERIVATION_RULES` | warning | Unknown rule set |
| `note_times_exceed_route` | `NOTE_TIMES_EXCEED_ROUTE` | warning | Unreachable content |
| `direction_times_exceed_route` | `DIRECTION_TIMES_EXCEED_ROUTE` | warning | Unreachable content |
| `omission_times_exceed_route` | `OMISSION_TIMES_EXCEED_ROUTE` | warning | Unreachable content |
| `tie_times_exceed_route` | `TIE_TIMES_EXCEED_ROUTE` | warning | Unreachable content |
| `lyric_times_exceed_route` | `LYRIC_TIMES_EXCEED_ROUTE` | warning | Unreachable content |
| `ossia_choice_unreached` | `OSSIA_CHOICE_UNREACHED` | warning | Unreachable content |
| `jump_times_exceed_route` | `UNREACHABLE_JUMP_POINT` | warning | Unreachable content |

**Findings about the writing.** The specification asks only whether a file is
canonical, that is, whether `write` gives back its bytes (canonical 5.1). These
notices of this implementation say more. One place can have several, and none is
given for white space between tokens or for escapes in strings, so a file without
them need not be canonical.

| Kind | Code | Severity | Reported for |
| --- | --- | --- | --- |
| `trailing_space` | `NONCANONICAL_INPUT` | info | Spaces at the end of the list of a voice. |
| `adjacent_spaces` | `NONCANONICAL_INPUT` | info | Consecutive spaces in one list. |
| `singleton_list` | `NONCANONICAL_INPUT` | info | A chord with one head. |
| `rational_spelling` | `NONCANONICAL_INPUT` | info | An unreduced or otherwise non-canonical rational. |
| `fixed_default` | `NONCANONICAL_INPUT` | info | An explicit value equal to a fixed default. |
| `zero_position_offset` | `NONCANONICAL_INPUT` | info | A zero offset written explicitly, such as `"m@0"` or `"at": "0"` where `0` is the default. |
| `empty_voice_list` | `NONCANONICAL_INPUT` | info | An empty item list of a voice in a measure. |
| `empty_collection` | `NONCANONICAL_INPUT` | info | An empty optional collection. |
| `repeat_rounds` | `NONCANONICAL_INPUT` | info | An explicit `rounds` equal to the count given by the endings. |
| `record_order` | `NONCANONICAL_INPUT` | info | Rows, list members or names (`voices`, `lyrics`) out of canonical order. |
| `field_order` | `NONCANONICAL_INPUT` | info | Fields out of canonical order: once for each record type, at the first record where it occurs. Fields that the writer omits take no part. |
| `equivalent_spelling` | `NONCANONICAL_INPUT` | info | Another spelling of the same value: a numeric end offset, a tuplet ratio, transposition, tempo number, colour or chord symbol, a chord-symbol text that a style prints, brackets written as text, a text of only `${auto}`, a mark object without parameters, exchanged ends of an arpeggio, digits in the prefix or suffix of a figure. |
| `text_blanks` | `NONCANONICAL_INPUT` | info | White space at the start or end of a text or at the edge of emphasis, or in the wrong piece of a spread text. |
| `unprinted_component` | `UNPRINTED_COMPONENT` | info | A row of `appearance` that styles something that is not printed (presentation 3.1). |
| `unreferenced_barline` | `UNREFERENCED_END_BARLINE` | info | A bare end barline, which the writer omits (canonical 2.2). |
