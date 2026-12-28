use super::*;
use mujson_core::codes::*;
use std::cell::RefCell;

pub(crate) struct SourceNames<'a> {
    counts: BTreeMap<&'a str, usize>,
    generated: RefCell<Generated>,
    adopted: RefCell<BTreeMap<String, String>>,
}

impl<'a> SourceNames<'a> {
    pub(super) fn read(root: Xml<'a, '_>, out: &mut Output) -> Self {
        let mut counts = BTreeMap::new();
        for node in root.descendants().filter(Node::is_element) {
            if matches!(
                node.tag_name().name(),
                "part" | "instrument" | "midi-instrument"
            ) {
                continue;
            }
            if let Some(id) = node.attribute("id") {
                if mujson_core::valid_record_name(id) {
                    *counts.entry(id).or_default() += 1;
                } else {
                    let mut notice =
                        xml::notice(node, INVALID_ID, "MuJSON cannot use this ID. Left it out");
                    notice.severity = mujson_core::Severity::Warning;
                    out.notices.push(notice);
                }
            }
        }
        Self {
            counts,
            generated: RefCell::default(),
            adopted: RefCell::default(),
        }
    }

    pub(super) fn authored(&self, node: Xml<'a, '_>) -> Option<&'a str> {
        node.attribute("id")
            .filter(|id| self.counts.get(id) == Some(&1))
    }

    /// Whether a name is an `id` of the source, not one made by the importer.
    pub(super) fn in_source(&self, name: &str) -> bool {
        self.counts.contains_key(name)
    }

    /// The source ID of a record merged from two elements with these `id`s
    /// (README, Conversion rules). `None` when they carry different ones.
    pub(super) fn merged<'b>(
        &self,
        first: Option<&'b str>,
        second: Option<&'b str>,
    ) -> Option<Option<&'b str>> {
        let both = first.zip(second);
        if both.is_some_and(|(first, second)| first != second) {
            return None;
        }
        let copies = 1 + usize::from(both.is_some());
        let id = first.or(second);
        Some(id.filter(|id| self.counts.get(id) == Some(&copies)))
    }

    pub(super) fn merge_heads(
        &self,
        part: &str,
        prior: &mut rhythm::SourceHead<'a, '_>,
        other: Xml<'a, '_>,
        out: &mut Output,
    ) -> Result<()> {
        let first = prior.xml.attribute("id").or(prior.name.source);
        let source = self.merged(first, other.attribute("id")).ok_or_else(|| {
            at(
                other,
                INVALID_MUSICXML_CHORD,
                "The same notehead in this chord has two different IDs. Give it one ID",
            )
        })?;
        if let (None, Some(source)) = (prior.name.source, source) {
            let from = prior.name.resolve(part, self);
            self.adopted
                .borrow_mut()
                .insert(from.clone(), source.into());
            prior.name.source = Some(source);
            if let Some(rows) = out.ornament_sources.remove(&from) {
                out.ornament_sources.insert(source.into(), rows);
            }
        }
        Ok(())
    }

    pub(super) fn has_adopted(&self) -> bool {
        !self.adopted.borrow().is_empty()
    }

    pub(super) fn resolve_adopted(&self, name: &mut String) {
        if let Some(adopted) = self.adopted.borrow().get(name) {
            name.clone_from(adopted);
        }
    }

    pub(super) fn generated(&self, base: String) -> String {
        let mut generated = self.generated.borrow_mut();
        if let Some(name) = generated.by_base.get(&base) {
            return name.clone();
        }
        let name = self.unused(&mut generated, &base);
        generated.by_base.insert(base, name.clone());
        name
    }

    /// A name for an instrument, another one on every call.
    pub(super) fn fresh(&self, base: &str) -> String {
        self.unused(&mut self.generated.borrow_mut(), base)
    }

    fn unused(&self, generated: &mut Generated, base: &str) -> String {
        let taken = |name: &str| {
            self.counts.contains_key(name)
                || generated.used.contains(name)
                || matches!(name, "rest" | "score")
        };
        let mut name = base.to_owned();
        let mut suffix = 2;
        while taken(&name) {
            name = format!("{base}-{suffix}");
            suffix += 1;
        }
        generated.used.insert(name.clone());
        name
    }
}

#[derive(Default)]
struct Generated {
    by_base: BTreeMap<String, String>,
    used: BTreeSet<String>,
}

#[derive(Clone, Copy)]
pub(super) struct HeadName<'a> {
    pub source: Option<&'a str>,
    pub ordinal: usize,
    pub grace: bool,
}

impl HeadName<'_> {
    pub(super) fn resolve(self, part: &str, names: &SourceNames<'_>) -> String {
        if let Some(id) = self.source {
            return id.into();
        }
        let category = if self.grace { "grace-note" } else { "n" };
        let generated = names.generated(format!("{part}-{category}{}", self.ordinal));
        let adopted = names.adopted.borrow().get(&generated).cloned();
        adopted.unwrap_or(generated)
    }
}
