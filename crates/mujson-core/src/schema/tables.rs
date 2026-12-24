use super::*;
use crate::codes::*;
use crate::names::{Owner, RecordKind, Target};

/// A JSON object keyed by declared score names, in declaration order.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct NamedRows<T>(pub Vec<(String, T)>);

impl<T: Serialize> Serialize for NamedRows<T> {
    fn serialize<S: serde::Serializer>(
        &self,
        serializer: S,
    ) -> std::result::Result<S::Ok, S::Error> {
        serializer.collect_map(self.0.iter().map(|(key, value)| (key, value)))
    }
}

impl<'de, T: Deserialize<'de>> Deserialize<'de> for NamedRows<T> {
    fn deserialize<D: serde::Deserializer<'de>>(
        deserializer: D,
    ) -> std::result::Result<Self, D::Error> {
        struct RowsVisitor<T>(std::marker::PhantomData<T>);
        impl<'de, T: Deserialize<'de>> serde::de::Visitor<'de> for RowsVisitor<T> {
            type Value = NamedRows<T>;
            fn expecting(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                formatter.write_str("a name-keyed object")
            }
            fn visit_map<M: serde::de::MapAccess<'de>>(
                self,
                mut map: M,
            ) -> std::result::Result<Self::Value, M::Error> {
                let mut rows = Vec::new();
                while let Some(row) = map.next_entry()? {
                    rows.push(row);
                }
                Ok(NamedRows(rows))
            }
        }
        deserializer.deserialize_map(RowsVisitor(std::marker::PhantomData))
    }
}

fn named_len<T: Wire>(rows: &NamedRows<T>) -> usize {
    decode::object_len(
        rows.0
            .iter()
            .map(|(key, value)| (decode::quoted_len(key), value.compact_len())),
    )
}

fn table<T: Wire>(
    value: &mut Value,
    path: &Path,
    ctx: &mut Context<'_>,
    target: Target,
) -> Result<()> {
    let rows = decode::object(value, path)?;
    let voices = target.kinds == [RecordKind::Voice];
    let mut empty = Vec::new();
    for (name, list) in rows.iter_mut() {
        let path = ctx.source.key(path, name);
        ctx.reference(name, &path, target, Owner::Any);
        let part = ctx.index.name(name).and_then(|entry| entry.part);
        let previous = std::mem::replace(&mut ctx.part, part);
        let result = T::process(list, &path, ctx);
        ctx.attempt_records::<T>(result, list, &path);
        ctx.part = previous;
        if list.as_array().is_some_and(Vec::is_empty) {
            ctx.notice(
                if voices {
                    "empty_voice_list"
                } else {
                    "empty_collection"
                },
                &path,
                format_args!(
                    "The list of {} is empty and can be left out.",
                    crate::message::quote(name)
                ),
            );
            empty.push(name.clone());
        }
    }
    for name in empty {
        rows.shift_remove(&name);
    }
    if !voices && !rows.keys().map(|name| ctx.index.rank(name)).is_sorted() {
        ctx.notice(
            "record_order",
            path,
            format_args!("The parts are in another order here than in \"parts\"."),
        );
        let mut ordered: Vec<_> = std::mem::take(rows).into_iter().collect();
        ordered.sort_by_key(|(name, _)| ctx.index.rank(name));
        rows.extend(ordered);
    }
    Ok(())
}

impl Wire for NamedRows<Vec<Item>> {
    const KINDS: Kinds = Vec::<Item>::KINDS;

    fn compact_len(&self) -> usize {
        named_len(self)
    }

    fn process(value: &mut Value, path: &Path, ctx: &mut Context<'_>) -> Result<()> {
        table::<Vec<Item>>(
            value,
            path,
            ctx,
            crate::names::target(&[RecordKind::Voice], INVALID_VOICE_REFERENCE),
        )
    }
}
impl Wire for NamedRows<Vec<LyricLine>> {
    const KINDS: Kinds = Vec::<LyricLine>::KINDS;

    fn compact_len(&self) -> usize {
        named_len(self)
    }

    fn process(value: &mut Value, path: &Path, ctx: &mut Context<'_>) -> Result<()> {
        table::<Vec<LyricLine>>(
            value,
            path,
            ctx,
            crate::names::target(&[RecordKind::Part], INVALID_LYRIC_TARGET),
        )
    }
}
