use super::*;
use crate::{GraceAttachment, HeadIndex, ItemIndex, VoiceIndex};

#[derive(Debug)]
pub(super) struct ItemPasses {
    pub(super) owner: Option<usize>,
    pub(super) times: Numbers,
    /// Whether some reading reaches the item, or a tail grace of it, on another pass.
    pub(super) limited: bool,
}

/// One checked reading: a combination of route choices (its route) together
/// with a combination of content choices (ossia choices and omissions)
/// switched to their alternatives. Occurrences are numbered from one in route
/// order.
pub struct ReadingView<'a> {
    /// The route.
    pub route: &'a Reading,
    /// The route choices switched away from their defaults; empty for the
    /// printed route.
    pub switches: &'a [RouteSwitch],
    /// The content choices switched in this reading, in choice-point order;
    /// empty when every content choice takes its default.
    pub content: &'a [ChoiceKind],
    model: &'a RouteModel,
    index: &'a Index,
}

impl<'a> ReadingView<'a> {
    /// Select a written head, rest or grace at this occurrence. The result
    /// preserves cue heads as selected printed content.
    pub fn selects_head(&self, occurrence: usize, voice: &str, item: usize, head: usize) -> bool {
        let Some(visit) = occurrence
            .checked_sub(1)
            .and_then(|i| self.route.visits.get(i))
        else {
            return false;
        };
        let Some(voice) = self.index.measures()[visit.measure].voice(voice) else {
            return false;
        };
        let Some(item) = voice.items.get(item) else {
            return false;
        };
        let Some(head) = item.heads.get(head) else {
            return false;
        };
        self.selects(occurrence, visit, voice, item, head)
    }

    /// Whether a switched omission that is active on this occurrence omits the head.
    pub(crate) fn omits(&self, occurrence: usize, head: crate::index::HeadId) -> bool {
        self.active_omissions(occurrence)
            .any(|omission| omission.heads.contains(&head))
    }

    fn active_omissions(
        &self,
        occurrence: usize,
    ) -> impl Iterator<Item = &'a super::choices::Omission> + '_ {
        self.content.iter().filter_map(move |kind| match *kind {
            ChoiceKind::Omission(i)
                if self.model.omissions[i].times.is_none()
                    || self.route.omission_visits[i].contains(&occurrence) =>
            {
                Some(&self.model.omissions[i])
            }
            _ => None,
        })
    }

    pub(crate) fn selects(
        &self,
        occurrence: usize,
        visit: &Visit,
        voice: &VoiceIndex,
        item: &ItemIndex,
        head: &HeadIndex,
    ) -> bool {
        let host = match item.grace {
            Some(GraceAttachment::Before(host) | GraceAttachment::After(host)) => {
                &voice.items[host]
            }
            None => item,
        };
        let at = RouteCut {
            measure: visit.measure,
            offset: host.onset,
        };
        if !self
            .model
            .ossias
            .voice_played(&voice.name, at, self.index, self.content)
            || !self
                .model
                .item_passes
                .get(&host.pointer)
                .is_none_or(|passes| {
                    visit
                        .printed_pass(passes.owner)
                        .is_some_and(|pass| passes.times.contains(&pass))
                })
        {
            return false;
        }
        let included = match item.grace {
            Some(GraceAttachment::After(_)) => visit.from < item.onset && item.onset <= visit.to,
            _ => visit.from <= item.onset && item.onset < visit.to,
        };
        if !included {
            return false;
        }
        // A grace follows its host: it is kept while a head of the host remains.
        if item.grace.is_some() {
            host.heads.is_empty()
                || host
                    .heads
                    .iter()
                    .any(|head| !self.omits(occurrence, head.id))
        } else {
            !self.omits(occurrence, head.id)
        }
    }
}

impl RouteModel {
    /// Every checked reading: each combination of route choices (the printed
    /// route first) with each combination of content choices (the defaults
    /// first). Their number is bounded by [`MAX_CHOICE_COMBINATIONS`].
    pub(crate) fn views<'a>(
        &'a self,
        index: &'a Index,
    ) -> impl Iterator<Item = ReadingView<'a>> + 'a {
        std::iter::once((&[][..], &self.default))
            .chain(self.alternative_routes())
            .flat_map(move |(switches, route)| {
                self.content.iter().map(move |content| ReadingView {
                    route,
                    switches,
                    content,
                    model: self,
                    index,
                })
            })
    }

    /// Whether the score has conditional content (presentation, Section 8.3): a choice point, an
    /// ossia, or an item that is left out on some pass.
    pub(crate) fn has_alternate_content(&self) -> bool {
        self.item_passes.values().any(|passes| passes.limited)
            || !self.ossias.groups().is_empty()
            || !self.choices.is_empty()
    }

    pub(crate) fn has_item_passes(&self, item: &ItemIndex) -> bool {
        self.item_passes.contains_key(&item.pointer)
    }

    pub(super) fn select_omission_ranges(&mut self, index: &Index) {
        let ranges: Vec<_> = self
            .omissions
            .iter()
            .map(|omission| {
                omission
                    .times
                    .as_ref()
                    .map(|times| (omission.from.incoming(index), omission.repeat, times))
            })
            .collect();
        for reading in std::iter::once(&mut self.default)
            .chain(self.alternatives.iter_mut().map(|(_, reading)| reading))
        {
            reading.omission_visits = ranges
                .iter()
                .map(|range| {
                    range.map_or_else(BTreeSet::new, |(at, owner, times)| {
                        reading.range_visits(at, owner, times)
                    })
                })
                .collect();
        }
    }
}

impl Reading {
    fn range_visits(&self, at: RouteCut, owner: Option<usize>, times: &Numbers) -> BTreeSet<usize> {
        let breaks: BTreeSet<_> = self
            .transitions
            .iter()
            .filter(|t| !matches!(t.edge, Edge::EndingSkip { .. }))
            .map(|t| t.after_visit)
            .collect();
        let mut active = false;
        self.visits
            .iter()
            .enumerate()
            .filter_map(|(i, visit)| {
                if visit.reaches(at, true) {
                    active = visit
                        .printed_pass(owner)
                        .is_some_and(|pass| times.contains(&pass));
                }
                let selected = active.then_some(i + 1);
                active &= !breaks.contains(&(i + 1));
                selected
            })
            .collect()
    }

    /// The stretch of an occurrence: the visits of one stretch follow each
    /// other with no route transition (jump, repeat return or ending skip)
    /// between them.
    pub(crate) fn stretch(&self, occurrence: usize) -> usize {
        self.transitions
            .partition_point(|transition| transition.after_visit < occurrence)
    }

    pub(crate) fn occurrences_to(&self, measure: usize) -> impl Iterator<Item = (usize, &Visit)> {
        self.by_measure
            .get(measure)
            .into_iter()
            .flatten()
            .map(|&i| (i + 1, &self.visits[i]))
    }
}
