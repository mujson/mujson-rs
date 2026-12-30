use super::*;
impl Plan {
    pub(super) fn passes(
        &self,
        doc: &mut Document,
        source: &Score,
    ) -> std::result::Result<(), Reason> {
        let Some(number) = self.verse else {
            return Ok(());
        };
        let host = doc
            .music
            .parts
            .iter()
            .find(|h| h.id.as_ref() == Some(&self.host))
            .unwrap();
        let main: BTreeSet<_> = host
            .voices
            .iter()
            .filter(|v| v.staff == self.host_staff)
            .filter_map(|v| v.id.as_deref())
            .collect();
        let first = source.readings().next().unwrap();
        for passage in &self.runs {
            for i in passage.bars.clone() {
                let visits: BTreeSet<_> = first
                    .route
                    .visits_to(i)
                    .filter_map(|v| v.printed_pass(None))
                    .collect();
                if !visits.contains(&number) || visits.len() < 2 {
                    return Err("the repeats do not reach all the verses here");
                }
                let Some(events) = &mut doc.music.measures[i].voices else {
                    continue;
                };
                for (name, items) in &mut events.0 {
                    if main.contains(name.as_str()) || passage.voices.contains(name) {
                        apply(items, number, main.contains(name.as_str()), &visits)?;
                    }
                }
            }
        }
        Ok(())
    }
}
fn apply(
    items: &mut [Item],
    n: u32,
    main: bool,
    visits: &BTreeSet<u32>,
) -> std::result::Result<(), Reason> {
    for item in items {
        let times = match item {
            Item::Note(x) => &mut x.times,
            Item::Chord(x) => &mut x.times,
            Item::Tuplet(t) => {
                apply(&mut t.items, n, main, visits)?;
                continue;
            }
            Item::Space(_) => continue,
        };
        if main {
            let row = times.get_or_insert_with(|| visits.iter().copied().collect());
            row.retain(|k| *k != n);
            if row.is_empty() {
                return Err("no other pass remains for a main note");
            }
        } else {
            *times = Some(vec![n])
        }
    }
    Ok(())
}
