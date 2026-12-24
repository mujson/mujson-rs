//! Ossia declarations, staff context and selection over route visits.
use crate::codes::*;
mod context;
mod validation;
pub(crate) use context::context_value;
pub use context::{fifths_key, OssiaClef, OssiaStaffContext, Transposition};

use crate::budget::Findings;
use crate::decode::{Context, Result};
use crate::routes::{items, Warning};
use crate::{message, ChoiceKind, ChoicePoint, Fault, Index, RouteCut, RouteModel, VoiceIndex};
use serde::Serialize;
use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet};

pub use crate::schema::OssiaKind;

/// One staff of an ossia and the ordinary staff it belongs to.
#[derive(Debug, Serialize)]
pub struct OssiaStaff {
    /// The ossia staff's written `id`, when it has one.
    pub id: Option<String>,
    /// The name of the ordinary staff the ossia staff is printed with.
    pub host: String,
}

/// A checked ossia declaration with its resolved range.
#[derive(Debug, Serialize)]
pub struct Ossia {
    /// The ossia's written `id`, when it has one.
    pub id: Option<String>,
    /// Whether the ossia merges with, replaces by choice, or decorates the main staff.
    pub kind: OssiaKind,
    /// Index of the part in `music.parts`.
    pub part: usize,
    /// Start of the ossia.
    pub from: RouteCut,
    /// End of the ossia.
    pub to: RouteCut,
    /// The ossia staves.
    pub staves: Vec<OssiaStaff>,
    /// The main voices a choice ossia replaces (explicit `main_voices`, or every
    /// named voice of the host staves).
    pub main_voices: Vec<String>,
    #[serde(skip)]
    host_voices: Option<Vec<String>>,
    pub(crate) pointer: String,
}

impl Ossia {
    /// The main voices that `main_voices` defaults to: every named voice of the host staves.
    pub fn default_main_voices(&self) -> &[String] {
        self.host_voices.as_deref().unwrap_or(&self.main_voices)
    }
}

/// The ossia declarations of a score and their lookup tables.
#[derive(Debug, Default)]
pub struct OssiaModel {
    groups: Vec<Ossia>,
    by_staff: BTreeMap<String, usize>,
    by_voice: BTreeMap<String, usize>,
    by_main_voice: BTreeMap<String, Vec<usize>>,
    context: context::ContextTimeline,
}

impl OssiaModel {
    pub(crate) fn rebase_addresses(
        &mut self,
        document: &crate::Document,
        original: &crate::path::OriginalPaths,
    ) {
        let mut pointers = BTreeMap::new();
        for (part, row) in document.music.parts.iter().enumerate() {
            for (ossia, _) in row.ossia.iter().flatten().enumerate() {
                let current = format!("/music/parts/{part}/ossia/{ossia}");
                pointers.insert(original.resolve(&current), current);
            }
        }
        for group in &mut self.groups {
            if let Some(pointer) = pointers.get(&group.pointer) {
                group.pointer.clone_from(pointer);
            }
        }
    }

    /// The ossias, in the order of the parts and their `ossia` lists.
    pub fn groups(&self) -> &[Ossia] {
        &self.groups
    }

    /// The ossia an ossia staff belongs to, as an index into [OssiaModel::groups].
    pub fn group_for_staff(&self, staff: &str) -> Option<usize> {
        self.by_staff.get(staff).copied()
    }

    /// The ordinary staff that sounds for a staff: the host of an ossia staff, or the staff itself.
    pub fn playing_staff<'a>(&'a self, staff: &'a str) -> &'a str {
        self.group_for_staff(staff)
            .and_then(|i| {
                self.groups[i]
                    .staves
                    .iter()
                    .find(|row| row.id.as_deref() == Some(staff))
            })
            .map_or(staff, |row| row.host.as_str())
    }

    pub(crate) fn build(document: &crate::Document, ctx: &mut Context<'_>) -> Result<Self> {
        let index = &ctx.index;
        let mut model = Self::default();
        for (part, row) in document.music.parts.iter().enumerate() {
            for (i, group) in row.ossia.iter().flatten().enumerate() {
                let pointer = format!("/music/parts/{part}/ossia/{i}");
                let identity = group.id.clone();
                let kind = group.kind;
                let staves: Vec<_> = group
                    .staves
                    .iter()
                    .map(|member| OssiaStaff {
                        id: member.id.clone(),
                        host: member.host.clone(),
                    })
                    .collect();
                let hosts: BTreeSet<_> = staves.iter().map(|staff| staff.host.as_str()).collect();
                let members: BTreeSet<_> = staves
                    .iter()
                    .filter_map(|staff| staff.id.as_deref())
                    .collect();
                let candidate: Vec<_> = row
                    .voices
                    .iter()
                    .filter(|voice| hosts.contains(voice.staff.as_str()))
                    .filter_map(|voice| voice.id.as_deref())
                    .collect();
                let explicit = group
                    .main_voices
                    .as_ref()
                    .map(|list| list.iter().map(String::as_str).collect::<BTreeSet<_>>());
                let main = group.main_voices.as_deref().unwrap_or_default();
                let foreign = main.iter().find(|name| !candidate.contains(&name.as_str()));
                let message = if hosts.len() != staves.len() {
                    Some("Two staves of this ossia have the same \"host\". Each needs one of its own.".into())
                } else if explicit.is_some() && kind != OssiaKind::Choice {
                    Some(format!(
                        "\"main_voices\" are the voices that an ossia of the kind \"choice\" replaces, \
                         and this one is {}.",
                        message::quote(kind.as_str())
                    ))
                } else if explicit
                    .as_ref()
                    .is_some_and(|names| names.len() != main.len())
                {
                    Some("\"main_voices\" of this ossia has a voice twice.".into())
                } else {
                    foreign.map(|name| {
                        format!(
                            "Voice {} is not on a host staff of this ossia. \"main_voices\" are voices \
                             whose \"staff\" is one of the hosts.",
                            message::quote(name)
                        )
                    })
                };
                if let Some(message) = message {
                    return Err(Fault::new(INVALID_OSSIA_TARGET, &pointer, message));
                }
                let host_voices: Vec<_> = candidate.into_iter().map(str::to_owned).collect();
                let (main_voices, host_voices) = if let Some(names) = explicit {
                    let main = host_voices
                        .iter()
                        .filter(|voice| names.contains(voice.as_str()))
                        .cloned()
                        .collect();
                    (main, Some(host_voices))
                } else {
                    (host_voices, None)
                };
                let ordinal = model.groups.len();
                for voice in &row.voices {
                    if members.contains(voice.staff.as_str()) {
                        if let Some(name) = voice.id.as_deref() {
                            model.by_voice.insert(name.into(), ordinal);
                        }
                    }
                }
                for name in members {
                    model.by_staff.insert(name.into(), ordinal);
                }
                if kind == OssiaKind::Choice {
                    for voice in &main_voices {
                        model
                            .by_main_voice
                            .entry(voice.clone())
                            .or_default()
                            .push(ordinal);
                    }
                }
                model.groups.push(Ossia {
                    id: identity,
                    kind,
                    part,
                    staves,
                    main_voices,
                    host_voices,
                    pointer,
                    from: RouteCut::default(),
                    to: RouteCut::default(),
                });
            }
        }
        let mut bounds = vec![None; model.groups.len()];
        for (measure, voice, item) in items(index) {
            if let Some(&group) = model.by_voice.get(&voice.name) {
                let from = RouteCut {
                    measure,
                    offset: item.onset,
                };
                let to = RouteCut {
                    measure,
                    offset: item.end,
                };
                let entry = &mut bounds[group];
                *entry = Some(entry.map_or((from, to), |(a, b): (RouteCut, RouteCut)| {
                    (a.min(from), b.max(to))
                }));
            }
        }
        let mut failures = Findings::default();
        for (i, group) in model.groups.iter_mut().enumerate() {
            if let Some((from, to)) = bounds[i] {
                (group.from, group.to) = (from, to);
            } else {
                let signature = document
                    .music
                    .measures
                    .iter()
                    .flat_map(|bar| bar.context.iter())
                    .flat_map(|context| context.clef.iter().flatten())
                    .any(|clef| model.by_staff.get(&clef.staff) == Some(&i));
                failures.push(Fault::new(
                    if signature {
                        UNSUPPORTED_OSSIA_CONTENT
                    } else {
                        EMPTY_OSSIA_STAFF
                    },
                    &group.pointer,
                    if signature {
                        "This ossia has a clef and no notes. Write what is played on its staves."
                    } else {
                        "This ossia is empty: no voice on its staves has a note or rest."
                    },
                ));
            }
        }
        model.context = context::ContextTimeline::build(&document.music, index);
        ctx.diagnostics.append(failures);
        Ok(model)
    }

    pub(crate) fn choices(&self) -> impl Iterator<Item = ChoicePoint> + '_ {
        self.groups
            .iter()
            .enumerate()
            .filter(|(_, group)| group.kind == OssiaKind::Choice)
            .map(|(i, group)| ChoicePoint {
                id: group.id.clone(),
                pointer: group.pointer.clone(),
                kind: ChoiceKind::Ossia(i),
                from: group.from,
                to: group.to,
                times: None,
                repeat: None,
            })
    }

    pub(crate) fn voice_is_decoration(&self, voice: &str) -> bool {
        self.by_voice
            .get(voice)
            .is_some_and(|&i| self.groups[i].kind == OssiaKind::Decoration)
    }

    pub(crate) fn voice_choice(
        &self,
        voice: &str,
        at: RouteCut,
        index: &Index,
    ) -> Option<(usize, bool)> {
        if let Some(&i) = self.by_voice.get(voice) {
            return (self.groups[i].kind == OssiaKind::Choice).then_some((i, true));
        }
        self.by_main_voice
            .get(voice)?
            .iter()
            .copied()
            .find(|&i| self.contains(i, at, index))
            .map(|i| (i, false))
    }

    fn contains(&self, group: usize, at: RouteCut, index: &Index) -> bool {
        let g = &self.groups[group];
        let at = at.joined(index);
        g.from.joined(index) <= at && at < g.to.joined(index)
    }

    pub(crate) fn restricts_times(&self, voice: &VoiceIndex, at: RouteCut, index: &Index) -> bool {
        self.voice_choice(&voice.name, at, index).is_some()
            || self
                .by_voice
                .get(&voice.name)
                .is_some_and(|&i| self.groups[i].kind == OssiaKind::Decoration)
    }

    pub(crate) fn voice_played(
        &self,
        voice: &str,
        at: RouteCut,
        index: &Index,
        switched: &[ChoiceKind],
    ) -> bool {
        if let Some((group, alternate)) = self.voice_choice(voice, at, index) {
            return alternate == switched.contains(&ChoiceKind::Ossia(group));
        }
        self.by_voice
            .get(voice)
            .is_none_or(|&i| self.groups[i].kind == OssiaKind::Merge)
    }
}
