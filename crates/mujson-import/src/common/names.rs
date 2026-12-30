use super::*;

use std::cell::RefCell;

#[derive(Default)]
pub(crate) struct SourceNames<'a> {
    counts: BTreeMap<&'a str, usize>,
    generated: RefCell<Generated>,
    adopted: RefCell<BTreeMap<String, String>>,
}

impl<'a> SourceNames<'a> {
    pub(crate) fn from_counts(counts: BTreeMap<&'a str, usize>) -> Self {
        Self {
            counts,
            ..Self::default()
        }
    }

    pub(crate) fn authored(&self, node: Xml<'a, '_>) -> Option<&'a str> {
        node.attribute("id")
            .filter(|id| self.counts.get(id) == Some(&1))
    }

    /// Whether a name is an `id` of the source, not one made by the importer.
    pub(crate) fn in_source(&self, name: &str) -> bool {
        self.counts.contains_key(name)
    }

    /// The source ID of a record merged from two elements with these `id`s
    /// (README, Conversion rules). `None` when they carry different ones.
    pub(crate) fn merged<'b>(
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

    pub(crate) fn adopt(&self, from: &str, to: &str) {
        self.adopted.borrow_mut().insert(from.into(), to.into());
    }

    pub(crate) fn has_adopted(&self) -> bool {
        !self.adopted.borrow().is_empty()
    }

    pub(crate) fn resolve_adopted(&self, name: &mut String) {
        if let Some(adopted) = self.adopted.borrow().get(name) {
            name.clone_from(adopted);
        }
    }

    pub(crate) fn generated(&self, base: String) -> String {
        let mut generated = self.generated.borrow_mut();
        if let Some(name) = generated.by_base.get(&base) {
            return name.clone();
        }
        let name = self.unused(&mut generated, &base);
        generated.by_base.insert(base, name.clone());
        name
    }

    /// Reserve a distinct name on every call, skipping names written in the file.
    pub(crate) fn fresh(&self, base: &str) -> String {
        self.unused(&mut self.generated.borrow_mut(), base)
    }

    fn unused(&self, generated: &mut Generated, base: &str) -> String {
        let suffix = generated.next.entry(base.to_owned()).or_insert(2);
        let taken = |name: &str| {
            self.counts.contains_key(name)
                || generated.used.contains(name)
                || matches!(name, "rest" | "score")
        };
        let mut name = base.to_owned();
        while taken(&name) {
            name = format!("{base}-{suffix}");
            *suffix += 1;
        }
        generated.used.insert(name.clone());
        name
    }
}

#[derive(Default)]
struct Generated {
    next: BTreeMap<String, usize>,
    by_base: BTreeMap<String, String>,
    used: BTreeSet<String>,
}

#[derive(Clone, Copy)]
pub(crate) struct HeadName<'a> {
    pub source: Option<&'a str>,
    pub ordinal: usize,
    pub grace: bool,
}

impl HeadName<'_> {
    pub(crate) fn resolve(self, part: &str, names: &SourceNames<'_>) -> String {
        if let Some(id) = self.source {
            return id.into();
        }
        let category = if self.grace { "grace-note" } else { "n" };
        let generated = names.generated(format!("{part}-{category}{}", self.ordinal));
        let adopted = names.adopted.borrow().get(&generated).cloned();
        adopted.unwrap_or(generated)
    }
}

pub(crate) fn part_name(index: usize, names: &SourceNames<'_>) -> String {
    names.generated(format!("P{}", index + 1))
}

pub(crate) fn voice_name(part: &str, index: usize, names: &SourceNames<'_>) -> String {
    names.generated(format!("{part}-v{}", index + 1))
}

pub(crate) fn staff(part: &str, index: u16, names: &SourceNames<'_>) -> String {
    names.generated(format!("{part}-s{index}"))
}

pub(crate) fn measure_name(index: usize, names: &SourceNames<'_>) -> String {
    names.generated(format!("xml-m{}", index + 1))
}

/// Leaves out the values that the rules give anyway, and the names that the importer made only
/// for them. Returns how many values were left out.
pub(crate) fn drop_derived(
    score: &mujson_core::Score,
    names: &SourceNames<'_>,
) -> (mujson_core::Score, usize) {
    let dropped = mujson_core::drop_derived(score).expect("an imported score declares standard/1");
    let made = |name: &str| !names.in_source(name);
    let score = mujson_core::interop::drop_lost_names(score, dropped.score, made);
    (score, dropped.count)
}
