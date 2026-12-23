use super::*;
use crate::budget::Findings;
use crate::schema::{Directions, Spans};
use crate::Document;
use crate::{input::child, ItemKind, RecordKind};

impl OssiaModel {
    pub(crate) fn validate(&self, document: &Document, route: &RouteModel, ctx: &mut Context<'_>) {
        if self.groups.is_empty() {
            return;
        }
        let index = &ctx.index;
        let mut out = Findings::default();
        let mut unreached = Vec::new();
        let mut previous = BTreeMap::<&str, &Ossia>::new();
        let mut choices: Vec<_> = self
            .groups
            .iter()
            .enumerate()
            .filter(|(_, group)| group.kind == OssiaKind::Choice)
            .collect();
        choices.sort_by_key(|(_, group)| (group.from, group.to));
        let staff_groups: BTreeMap<_, _> = self
            .by_staff
            .iter()
            .map(|(name, &group)| (index.rank(name), group))
            .collect();
        for (measure, bar) in index.measures().iter().enumerate() {
            for voice in &bar.voices {
                let group = self.by_voice.get(&voice.name).copied();
                for item in &voice.items {
                    let host = match item.grace {
                        Some(
                            crate::GraceAttachment::Before(host)
                            | crate::GraceAttachment::After(host),
                        ) => &voice.items[host],
                        _ => item,
                    };
                    let at = RouteCut {
                        measure,
                        offset: host.onset,
                    };
                    let choice = self.voice_choice(&voice.name, at, index);
                    for head in &item.heads {
                        let head_group = head
                            .position
                            .staff
                            .and_then(|staff| staff_groups.get(&staff))
                            .copied();
                        let host_group = host
                            .heads
                            .get(host.representative.unwrap_or(0))
                            .and_then(|head| head.position.staff)
                            .and_then(|staff| staff_groups.get(&staff))
                            .copied();
                        let existing = if item.grace.is_some() {
                            host_group
                        } else {
                            group
                        };
                        if head_group != existing {
                            out.push(Diagnostic::error(
                                UNSUPPORTED_OSSIA_CROSS_STAFF,
                                &head.pointer,
                                "A head cannot cross onto or out of an ossia staff",
                            ));
                        }
                        if let Some((i, false)) = choice {
                            if !self.groups[i]
                                .staves
                                .iter()
                                .any(|staff| head.position.staff == Some(index.rank(&staff.host)))
                            {
                                out.push(Diagnostic::error(
                                    UNSUPPORTED_OSSIA_CROSS_STAFF,
                                    &head.pointer,
                                    "A main item cannot leave the hosts of its ossia choice",
                                ));
                            }
                        } else if let Some(staff) =
                            head.position.staff.filter(|&staff| staff != voice.staff)
                        {
                            if choices.iter().any(|(i, group)| {
                                self.contains(*i, at, index)
                                    && group
                                        .staves
                                        .iter()
                                        .any(|row| index.rank(&row.host) == staff)
                            }) {
                                out.push(Diagnostic::error(UNSUPPORTED_OSSIA_CROSS_STAFF, &head.pointer,
                                    "An unchosen voice cannot cross onto the host of an ossia choice"));
                            }
                        }
                    }
                }
            }
        }
        for (i, group) in choices {
            for member in &group.staves {
                let prior = previous.entry(&member.host).or_insert(group);
                if prior.pointer != group.pointer
                    && group.from.joined(index) < prior.to.joined(index)
                {
                    out.push(Diagnostic::error(
                        OVERLAPPING_OSSIA_CHOICES,
                        &group.pointer,
                        "Two ossia choices overlap on a host",
                    ));
                }
                if prior.to < group.to {
                    *prior = group;
                }
            }
            let start = group.from.joined(index);
            let end = group.to.joined(index);
            let mut main = Vec::new();
            let mut other = Vec::new();
            for measure in group.from.measure..=group.to.measure {
                for voice in &index.measures()[measure].voices {
                    let selected = if self.by_voice.get(&voice.name) == Some(&i) {
                        &mut other
                    } else if group.main_voices.contains(&voice.name) {
                        &mut main
                    } else {
                        continue;
                    };
                    for item in &voice.items {
                        if item.grace.is_some() || item.kind == ItemKind::Space {
                            continue;
                        }
                        let a = RouteCut {
                            measure,
                            offset: item.onset,
                        }
                        .joined(index);
                        let b = RouteCut {
                            measure,
                            offset: item.end,
                        }
                        .joined(index);
                        if b <= start || a >= end {
                            continue;
                        }
                        if group.main_voices.contains(&voice.name) && (a < start || b > end) {
                            out.push(Diagnostic::error(
                                OSSIA_CHOICE_BOUNDARY_CROSSED,
                                item.pointer.as_str(),
                                "A main voice item crosses the choice boundary",
                            ));
                        }
                        if !item.heads.is_empty() {
                            // Only the range counts; the item is checked against each visit below.
                            selected.push((a.max(start), b.min(end)));
                        }
                    }
                }
            }
            main.sort_unstable();
            other.sort_unstable();
            let mut reached = false;
            for reading in std::iter::once(route.printed())
                .chain(route.alternative_routes().map(|(_, reading)| reading))
            {
                for (i, visit) in reading.visits.iter().enumerate() {
                    if !(group.from.measure..=group.to.measure).contains(&visit.measure) {
                        continue;
                    }
                    let a = start.max(
                        RouteCut {
                            measure: visit.measure,
                            offset: visit.from,
                        }
                        .joined(index),
                    );
                    let b = end.min(
                        RouteCut {
                            measure: visit.measure,
                            offset: visit.to,
                        }
                        .joined(index),
                    );
                    if a >= b {
                        continue;
                    }
                    let (lhs, left_split) = coverage(&main, a, b);
                    let (rhs, right_split) = coverage(&other, a, b);
                    reached |= !rhs.is_empty();
                    if left_split || right_split || lhs != rhs {
                        out.push(Diagnostic::error(
                            OSSIA_CHOICE_SLOT_MISMATCH,
                            &group.pointer,
                            format!("Ossia coverage differs or crosses a cut in visit {}", i + 1),
                        ));
                    }
                }
            }
            if !reached {
                unreached.push((group.from.measure, group.id.clone(), group.pointer.clone()));
            }
        }
        self.validate_content(document, index, &mut out);
        for (measure, id, pointer) in unreached {
            warning(
                ctx,
                OSSIA_CHOICE_UNREACHED,
                "ossia_choice_unreached",
                &pointer,
                measure,
                id,
            );
        }
        ctx.diagnostics.append(out);
    }

    fn validate_content(&self, document: &Document, index: &Index, out: &mut Findings<Diagnostic>) {
        let mut clefs = BTreeMap::<_, Vec<_>>::new();
        let music = &document.music;
        let scope_group = |scope: &str| {
            self.group_for_staff(scope)
                .or_else(|| self.by_voice.get(scope).copied())
        };
        for (measure, bar) in music.measures.iter().enumerate() {
            let path = child("/music/measures", measure);
            if let Some(context) = &bar.context {
                let clef = context
                    .clef
                    .iter()
                    .flatten()
                    .map(|row| (Some(row.staff.as_str()), row.at.as_deref()))
                    .enumerate();
                let key = context
                    .key
                    .iter()
                    .flatten()
                    .map(|row| (row.scope.as_deref(), row.at.as_deref()))
                    .enumerate();
                for (kind, i, (staff, at)) in clef
                    .map(|(i, row)| (crate::schema::ContextKind::Clef, i, row))
                    .chain(key.map(|(i, row)| (crate::schema::ContextKind::Key, i, row)))
                {
                    let Some(group) = staff.and_then(|staff| self.group_for_staff(staff)) else {
                        continue;
                    };
                    let at = index.cut_in_measure(measure, at);
                    if kind == crate::schema::ContextKind::Clef {
                        clefs.entry(group).or_default().push(at);
                    }
                    if kind == crate::schema::ContextKind::Key || !self.contains(group, at, index) {
                        out.push(Diagnostic::error(
                            UNSUPPORTED_OSSIA_CONTENT,
                            &format!("{path}/context/{}/{i}", kind.table()),
                            "Only clefs inside the ossia range are allowed",
                        ));
                    }
                }
            }
            for (i, row) in bar.barlines.iter().flatten().enumerate() {
                if row.scope.as_deref().and_then(scope_group).is_some() {
                    out.push(Diagnostic::error(
                        UNSUPPORTED_OSSIA_CONTENT,
                        &format!("{path}/barlines/{i}"),
                        "Ossia staves cannot declare barlines",
                    ));
                }
            }
            for row in bar.directions.iter().flat_map(Directions::records) {
                let Some(scope) = row.scope.or(row.staff) else {
                    continue;
                };
                let (kind, i) = (row.kind, row.row);
                let at = index.cut_in_measure(measure, row.at);
                let pointer = format!("{path}/directions/{kind}/{i}");
                if let Some(group) = scope_group(scope) {
                    if kind != crate::schema::IndicationKind::Dynamic
                        || !self.by_voice.contains_key(scope)
                        || !self.contains(group, at, index)
                        || self.groups[group].kind != OssiaKind::Merge && row.times.is_some()
                    {
                        out.push(Diagnostic::error(
                            UNSUPPORTED_OSSIA_CONTENT,
                            &pointer,
                            "An ossia direction must be a local dynamic within the ossia range",
                        ));
                    }
                } else if row.times.is_some() && self.voice_choice(scope, at, index).is_some() {
                    out.push(Diagnostic::error(
                        OSSIA_TIMES_NOT_ALLOWED,
                        &pointer,
                        "A choice's local dynamic cannot select rounds",
                    ));
                }
            }
        }
        for row in music.spans.iter().flat_map(Spans::records) {
            let (kind, i, scope) = (row.kind, row.row, row.scope);
            let scoped = scope.and_then(scope_group);
            let head = |name: &str| index.written_position(name.trim_end_matches("@end"));
            let group = |at: crate::WrittenPosition| {
                self.by_staff
                    .iter()
                    .find(|(staff, _)| at.staff == Some(index.rank(staff)))
                    .map(|(_, &i)| i)
            };
            let from = head(row.from);
            let to = row.to.and_then(head);
            let first = from.and_then(group);
            let last = to.and_then(group);
            let pointer = format!("/music/spans/{kind}/{i}");
            if kind == crate::schema::IndicationKind::Hairpin
                && row.times.is_some()
                && scope.is_some_and(|scope| {
                    self.by_main_voice.get(scope).is_some_and(|groups| {
                        groups.iter().any(|&i| {
                            let lo = RouteCut::from(index.cut(row.from).unwrap()).joined(index);
                            let hi =
                                RouteCut::from(index.cut(row.to.unwrap()).unwrap()).joined(index);
                            lo < self.groups[i].to.joined(index)
                                && self.groups[i].from.joined(index) < hi
                        })
                    })
                })
            {
                out.push(Diagnostic::error(
                    OSSIA_TIMES_NOT_ALLOWED,
                    &pointer,
                    "A choice's local hairpin cannot select rounds",
                ));
            }
            if let Some(i) = scoped.or(first).or(last) {
                let ossia = &self.groups[i];
                let local = || {
                    ossia.from.joined(index)
                        <= RouteCut::from(index.cut(row.from).unwrap()).joined(index)
                        && RouteCut::from(index.cut(row.to.unwrap()).unwrap()).joined(index)
                            <= ossia.to.joined(index)
                };
                let allowed = match kind {
                    crate::schema::IndicationKind::Tie | crate::schema::IndicationKind::Slur => {
                        let decoration = [first, last]
                            .into_iter()
                            .flatten()
                            .any(|i| self.groups[i].kind == OssiaKind::Decoration);
                        let side = |at: crate::WrittenPosition| {
                            let voice = index.measures()[at.measure]
                                .voices
                                .iter()
                                .find(|voice| Some(index.rank(&voice.name)) == at.voice)?;
                            self.voice_choice(&voice.name, at.into(), index)
                        };
                        let split = from
                            .and_then(side)
                            .zip(to.and_then(side))
                            .is_some_and(|(a, b)| a.0 == b.0 && a.1 != b.1);
                        (!decoration || from.zip(to).is_some_and(|(a, b)| a.staff == b.staff))
                            && !split
                    }
                    crate::schema::IndicationKind::OctaveLine => local(),
                    crate::schema::IndicationKind::Hairpin => {
                        local()
                            && scope.is_some_and(|name| self.by_voice.contains_key(name))
                            && (ossia.kind == OssiaKind::Merge || row.times.is_none())
                    }
                    crate::schema::IndicationKind::VoiceLeading => true,
                    crate::schema::IndicationKind::Arpeggio
                    | crate::schema::IndicationKind::NonArpeggiate => first == last,
                    crate::schema::IndicationKind::Tremolo if row.to.is_none() => true,
                    _ => false,
                };
                if !allowed {
                    let code = if kind == crate::schema::IndicationKind::Tremolo {
                        UNSUPPORTED_OSSIA_CONTENT
                    } else {
                        INVALID_OSSIA_SPAN
                    };
                    out.push(Diagnostic::error(
                        code,
                        &pointer,
                        "This span cannot connect or be scoped to an ossia here",
                    ));
                }
            }
        }
        for (i, row) in document
            .appearance
            .iter()
            .flat_map(|appearance| appearance.ossia.iter().flatten())
            .enumerate()
        {
            let Some(group) = self
                .groups
                .iter()
                .position(|g| g.id.as_deref() == Some(row.of.as_str()))
            else {
                continue;
            };
            let changes = clefs.get(&group).map_or(&[][..], Vec::as_slice);
            let invalid = if row.side == Some(crate::schema::OssiaSide::SameStaff) {
                self.groups[group].kind != OssiaKind::Choice
                    || !changes.is_empty()
                    || row.print_clef.is_some()
                    || row.print_key.is_some()
                    || row.barline_link.is_some()
            } else {
                row.print_clef == Some(false) && changes.contains(&self.groups[group].from)
            };
            if invalid {
                out.push(Diagnostic::error(
                    INVALID_OSSIA_TARGET,
                    &child("/appearance/ossia", i),
                    "The ossia appearance conflicts with its clefs or kind",
                ));
            }
        }
        for (i, row) in document
            .appearance
            .iter()
            .flat_map(|appearance| appearance.display_staff.iter().flatten())
            .enumerate()
        {
            if self.group_for_staff(&row.staff).is_none() {
                continue;
            }
            let target = index.name(&row.of).unwrap();
            let ordinal = target
                .pointer
                .rsplit('/')
                .next()
                .unwrap()
                .parse::<usize>()
                .unwrap();
            let scope = match target.kind {
                RecordKind::Dynamic => {
                    let measure: usize = target.pointer.split('/').nth(3).unwrap().parse().unwrap();
                    let directions = music.measures[measure].directions.as_ref().unwrap();
                    directions.dynamic.as_ref().unwrap()[ordinal]
                        .scope
                        .as_deref()
                }
                RecordKind::Hairpin => music.spans.as_ref().unwrap().hairpin.as_ref().unwrap()
                    [ordinal]
                    .scope
                    .as_deref(),
                _ => None,
            };
            let local = scope
                .and_then(|name| Some((name, index.name(name)?.part?)))
                .and_then(|(name, part)| {
                    music.parts[part]
                        .voices
                        .iter()
                        .find(|row| row.id.as_deref() == Some(name))
                })
                .is_some_and(|voice| voice.staff == row.staff);
            if !local {
                out.push(Diagnostic::error(
                    UNSUPPORTED_OSSIA_CONTENT,
                    &child("/appearance/display_staff", i),
                    "Only a local dynamic or hairpin may explicitly use an ossia staff",
                ));
            }
        }
    }
}

fn coverage(
    items: &[(RouteCut, RouteCut)],
    start: RouteCut,
    end: RouteCut,
) -> (Vec<(RouteCut, RouteCut)>, bool) {
    let mut union: Vec<(RouteCut, RouteCut)> = Vec::new();
    let mut split = false;
    for &(a, b) in items
        .iter()
        .take_while(|(a, _)| *a < end)
        .filter(|(_, b)| *b > start)
    {
        split |= a < start || b > end;
        let (a, b) = (a.max(start), b.min(end));
        if let Some(last) = union.last_mut().filter(|last| a <= last.1) {
            last.1 = last.1.max(b);
        } else {
            union.push((a, b));
        }
    }
    (union, split)
}
