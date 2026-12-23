//! The canonical line layout (canonical, Section 4).
use serde::{ser, Serialize};
use serde_json::{Error, Value};

/// The widest one-line form of an object that is not a record.
const LINE_WIDTH: usize = 100;

#[derive(Default)]
struct Output {
    text: Option<String>,
    length: usize,
    column: usize,
}

impl Output {
    fn push_str(&mut self, text: &str) {
        self.length += text.len();
        self.column = text.rsplit_once('\n').map_or_else(
            || self.column + text.chars().count(),
            |(_, tail)| tail.chars().count(),
        );
        if let Some(output) = &mut self.text {
            output.push_str(text);
        }
    }

    fn push(&mut self, character: char) {
        self.push_str(character.encode_utf8(&mut [0; 4]));
    }
}

enum Node {
    Scalar(Value),
    Array(Vec<Node>),
    Object(Vec<(String, Node)>),
    Record(Box<Node>),
    Group(Vec<(String, Node)>),
    /// A group list: one item per line in its group.
    Items(Vec<Node>),
}

/// Serialize a group list (`#[serde(serialize_with = "…::items")]`).
pub(crate) fn items<S: ser::Serializer, T: Serialize>(
    list: &[T],
    serializer: S,
) -> Result<S::Ok, S::Error> {
    serializer.serialize_newtype_struct("$items", list)
}
impl Node {
    /// Whether the one-line form has at most `budget` characters, which it consumes.
    fn fits(&self, budget: &mut usize) -> Result<bool, Error> {
        fn take(budget: &mut usize, width: usize) -> bool {
            let fits = width <= *budget;
            *budget = budget.saturating_sub(width);
            fits
        }
        let separators = |count: usize| 2 + 2 * count.saturating_sub(1);
        match self {
            Self::Scalar(value) => Ok(take(budget, scalar(value)?.chars().count())),
            Self::Record(value) => value.fits(budget),
            Self::Array(items) | Self::Items(items) => {
                if !take(budget, separators(items.len())) {
                    return Ok(false);
                }
                for item in items {
                    if !item.fits(budget)? {
                        return Ok(false);
                    }
                }
                Ok(true)
            }
            Self::Object(fields) | Self::Group(fields) => {
                if !take(budget, separators(fields.len())) {
                    return Ok(false);
                }
                for (key, value) in fields {
                    if !take(budget, serde_json::to_string(key)?.chars().count() + 2)
                        || !value.fits(budget)?
                    {
                        return Ok(false);
                    }
                }
                Ok(true)
            }
        }
    }

    /// `tail`: the characters that follow on the same line when this value
    /// is not the last of its list or object, i.e. its comma.
    fn render(
        &self,
        depth: usize,
        inline: bool,
        tail: usize,
        out: &mut Output,
    ) -> Result<(), Error> {
        match self {
            Self::Object(fields) => {
                let inline = inline || {
                    let mut budget = LINE_WIDTH.saturating_sub(out.column + tail);
                    self.fits(&mut budget)?
                };
                render_object(fields, depth, inline, out)?;
            }
            Self::Scalar(value) => out.push_str(&scalar(value)?),
            Self::Record(value) => value.render(depth, true, 0, out)?,
            Self::Group(fields) if !inline => {
                out.push('{');
                for (i, (key, value)) in fields.iter().enumerate() {
                    if i != 0 {
                        out.push_str(", ");
                    }
                    out.push_str(&serde_json::to_string(key)?);
                    out.push_str(": ");
                    value.render(depth, !matches!(value, Node::Items(_)), 0, out)?;
                }
                out.push('}');
            }
            Self::Group(fields) => {
                out.push('{');
                for (i, (key, value)) in fields.iter().enumerate() {
                    if i != 0 {
                        out.push_str(", ");
                    }
                    out.push_str(&serde_json::to_string(key)?);
                    out.push_str(": ");
                    value.render(depth, true, 0, out)?;
                }
                out.push('}');
            }
            Self::Items(items) => Node::render_list(items, depth, inline, out)?,
            Self::Array(items) => {
                let inline = inline || items.iter().all(|n| matches!(n, Node::Scalar(_)));
                Node::render_list(items, depth, inline, out)?;
            }
        }
        Ok(())
    }

    fn render_list(
        items: &[Node],
        depth: usize,
        inline: bool,
        out: &mut Output,
    ) -> Result<(), Error> {
        out.push('[');
        for (i, item) in items.iter().enumerate() {
            separator(i, depth, inline, out);
            item.render(depth + 1, inline, comma(i, items.len()), out)?;
        }
        close(items.is_empty(), depth, inline, ']', out);
        Ok(())
    }
}
fn render_object(
    fields: &[(String, Node)],
    depth: usize,
    inline: bool,
    out: &mut Output,
) -> Result<(), Error> {
    out.push('{');
    for (i, (key, value)) in fields.iter().enumerate() {
        separator(i, depth, inline, out);
        out.push_str(&serde_json::to_string(key)?);
        out.push_str(": ");
        value.render(depth + 1, inline, comma(i, fields.len()), out)?;
    }
    close(fields.is_empty(), depth, inline, '}', out);
    Ok(())
}
/// The width of the comma after item `index` of `len` on its line.
fn comma(index: usize, len: usize) -> usize {
    usize::from(index + 1 < len)
}
fn separator(index: usize, depth: usize, inline: bool, out: &mut Output) {
    if index != 0 {
        out.push(',');
    }
    if inline {
        if index != 0 {
            out.push(' ');
        }
    } else {
        out.push('\n');
        out.push_str(&"  ".repeat(depth + 1));
    }
}
fn close(empty: bool, depth: usize, inline: bool, end: char, out: &mut Output) {
    if !empty && !inline {
        out.push('\n');
        out.push_str(&"  ".repeat(depth));
    }
    out.push(end);
}
fn render(value: &impl Serialize, output: &mut Output) -> Result<(), Error> {
    let node = value.serialize(Layout)?;
    node.render(0, false, 0, output)?;
    output.push('\n');
    Ok(())
}

pub(crate) fn write(value: &impl Serialize) -> Result<String, Error> {
    let mut output = Output {
        text: Some(String::new()),
        ..Output::default()
    };
    render(value, &mut output)?;
    Ok(output.text.unwrap())
}

pub(crate) fn size(value: &impl Serialize) -> Result<usize, Error> {
    let mut output = Output::default();
    render(value, &mut output)?;
    Ok(output.length)
}

struct Layout;
macro_rules! scalar {
    ($($method:ident($ty:ty)),* $(,)?) => {$ (
        fn $method(self, value: $ty) -> Result<Node, Error> {
            serde_json::value::Serializer.$method(value).map(Node::Scalar)
        }
    )*};
}
impl ser::Serializer for Layout {
    type Ok = Node;
    type Error = Error;
    type SerializeSeq = Items;
    type SerializeTuple = Items;
    type SerializeTupleStruct = Items;
    type SerializeTupleVariant = VariantItems;
    type SerializeMap = Fields;
    type SerializeStruct = Fields;
    type SerializeStructVariant = VariantFields;
    scalar!(
        serialize_bool(bool),
        serialize_i8(i8),
        serialize_i16(i16),
        serialize_i32(i32),
        serialize_i64(i64),
        serialize_i128(i128),
        serialize_u8(u8),
        serialize_u16(u16),
        serialize_u32(u32),
        serialize_u64(u64),
        serialize_u128(u128),
        serialize_f32(f32),
        serialize_f64(f64),
        serialize_char(char),
        serialize_str(&str),
        serialize_bytes(&[u8])
    );
    fn serialize_none(self) -> Result<Node, Error> {
        self.serialize_unit()
    }
    fn serialize_some<T: Serialize + ?Sized>(self, value: &T) -> Result<Node, Error> {
        value.serialize(self)
    }
    fn serialize_unit(self) -> Result<Node, Error> {
        Ok(Node::Scalar(Value::Null))
    }
    fn serialize_unit_struct(self, _: &'static str) -> Result<Node, Error> {
        self.serialize_unit()
    }
    fn serialize_unit_variant(
        self,
        _: &'static str,
        _: u32,
        variant: &'static str,
    ) -> Result<Node, Error> {
        self.serialize_str(variant)
    }
    fn serialize_newtype_struct<T: Serialize + ?Sized>(
        self,
        name: &'static str,
        value: &T,
    ) -> Result<Node, Error> {
        let node = value.serialize(self)?;
        Ok(match (name, node) {
            ("$record", node) => Node::Record(Box::new(node)),
            ("$items", Node::Array(items)) => Node::Items(items),
            (_, node) => node,
        })
    }
    fn serialize_newtype_variant<T: Serialize + ?Sized>(
        self,
        _: &'static str,
        _: u32,
        variant: &'static str,
        value: &T,
    ) -> Result<Node, Error> {
        Ok(Node::Object(vec![(variant.into(), value.serialize(self)?)]))
    }
    fn serialize_seq(self, len: Option<usize>) -> Result<Items, Error> {
        Ok(Items(Vec::with_capacity(len.unwrap_or(0))))
    }
    fn serialize_tuple(self, len: usize) -> Result<Items, Error> {
        self.serialize_seq(Some(len))
    }
    fn serialize_tuple_struct(self, _: &'static str, len: usize) -> Result<Items, Error> {
        self.serialize_tuple(len)
    }
    fn serialize_tuple_variant(
        self,
        _: &'static str,
        _: u32,
        name: &'static str,
        len: usize,
    ) -> Result<VariantItems, Error> {
        Ok(VariantItems(name, self.serialize_tuple(len)?))
    }
    fn serialize_map(self, len: Option<usize>) -> Result<Fields, Error> {
        Ok(Fields {
            rows: Vec::with_capacity(len.unwrap_or(0)),
            key: None,
            record: false,
            mark_style: false,
            group: false,
        })
    }
    fn serialize_struct(self, name: &'static str, len: usize) -> Result<Fields, Error> {
        let mut fields = self.serialize_map(Some(len))?;
        fields.mark_style = name == "$mark_style";
        fields.record = name == "$record" || fields.mark_style;
        fields.group = name == "$group";
        Ok(fields)
    }
    fn serialize_struct_variant(
        self,
        _: &'static str,
        _: u32,
        name: &'static str,
        len: usize,
    ) -> Result<VariantFields, Error> {
        Ok(VariantFields(name, self.serialize_struct("", len)?))
    }
    fn collect_str<T: std::fmt::Display + ?Sized>(self, value: &T) -> Result<Node, Error> {
        self.serialize_str(&value.to_string())
    }
}
struct Items(Vec<Node>);
impl ser::SerializeSeq for Items {
    type Ok = Node;
    type Error = Error;
    fn serialize_element<T: Serialize + ?Sized>(&mut self, value: &T) -> Result<(), Error> {
        self.0.push(value.serialize(Layout)?);
        Ok(())
    }
    fn end(self) -> Result<Node, Error> {
        Ok(Node::Array(self.0))
    }
}
macro_rules! items {
    ($trait:ident, $method:ident) => {
        impl ser::$trait for Items {
            type Ok = Node;
            type Error = Error;
            fn $method<T: Serialize + ?Sized>(&mut self, value: &T) -> Result<(), Error> {
                ser::SerializeSeq::serialize_element(self, value)
            }
            fn end(self) -> Result<Node, Error> {
                ser::SerializeSeq::end(self)
            }
        }
    };
}
items!(SerializeTuple, serialize_element);
items!(SerializeTupleStruct, serialize_field);
struct VariantItems(&'static str, Items);
impl ser::SerializeTupleVariant for VariantItems {
    type Ok = Node;
    type Error = Error;
    fn serialize_field<T: Serialize + ?Sized>(&mut self, value: &T) -> Result<(), Error> {
        ser::SerializeSeq::serialize_element(&mut self.1, value)
    }
    fn end(self) -> Result<Node, Error> {
        Ok(Node::Object(vec![(
            self.0.into(),
            ser::SerializeSeq::end(self.1)?,
        )]))
    }
}
struct Fields {
    rows: Vec<(String, Node)>,
    key: Option<String>,
    record: bool,
    mark_style: bool,
    group: bool,
}
impl Fields {
    fn push(&mut self, key: String, value: Node) -> Result<(), Error> {
        self.rows.push((key, value));
        Ok(())
    }
    fn finish(mut self) -> Node {
        if self.mark_style
            && self.rows.iter().any(|(key, value)| {
                key == "mark" && matches!(value, Node::Scalar(value) if value == "fermata")
            })
        {
            if let Some(at) = self.rows.iter().position(|(key, _)| key == "placement") {
                let placement = self.rows.remove(at);
                let position = crate::schema::FERMATA_PLACEMENT_POSITION
                    - usize::from(!self.rows.iter().any(|(key, _)| key == "order"));
                self.rows.insert(position, placement);
            }
        }
        if self.group {
            return Node::Group(self.rows);
        }
        let node = Node::Object(self.rows);
        if self.record {
            Node::Record(Box::new(node))
        } else {
            node
        }
    }
}
impl ser::SerializeMap for Fields {
    type Ok = Node;
    type Error = Error;
    fn serialize_key<T: Serialize + ?Sized>(&mut self, key: &T) -> Result<(), Error> {
        self.key = Some(match serde_json::to_value(key)? {
            Value::String(s) => s,
            Value::Number(n) => n.to_string(),
            _ => return Err(ser::Error::custom("JSON object keys must be strings")),
        });
        Ok(())
    }
    fn serialize_value<T: Serialize + ?Sized>(&mut self, value: &T) -> Result<(), Error> {
        let key = self
            .key
            .take()
            .ok_or_else(|| <Error as ser::Error>::custom("Missing map key"))?;
        self.push(key, value.serialize(Layout)?)
    }
    fn end(self) -> Result<Node, Error> {
        Ok(self.finish())
    }
}
impl ser::SerializeStruct for Fields {
    type Ok = Node;
    type Error = Error;
    fn serialize_field<T: Serialize + ?Sized>(
        &mut self,
        key: &'static str,
        value: &T,
    ) -> Result<(), Error> {
        self.push(key.into(), value.serialize(Layout)?)
    }
    fn end(self) -> Result<Node, Error> {
        Ok(self.finish())
    }
}
struct VariantFields(&'static str, Fields);
impl ser::SerializeStructVariant for VariantFields {
    type Ok = Node;
    type Error = Error;
    fn serialize_field<T: Serialize + ?Sized>(
        &mut self,
        key: &'static str,
        value: &T,
    ) -> Result<(), Error> {
        ser::SerializeStruct::serialize_field(&mut self.1, key, value)
    }
    fn end(self) -> Result<Node, Error> {
        Ok(Node::Object(vec![(self.0.into(), self.1.finish())]))
    }
}

pub(crate) fn optional_items<S: ser::Serializer, T: Serialize>(
    list: &Option<Vec<T>>,
    serializer: S,
) -> Result<S::Ok, S::Error> {
    match list {
        Some(list) => items(list, serializer),
        None => serializer.serialize_none(),
    }
}

/// A scalar in its canonical spelling (canonical, Section 4.1). Numbers are spelled
/// here, not by the JSON library: integers in decimal and the only
/// non-integer, `bpm`, by [`crate::scalar::decimal_spelling`].
fn scalar(value: &serde_json::Value) -> Result<String, Error> {
    Ok(match value {
        serde_json::Value::Number(number) => {
            if let Some(n) = number.as_u64() {
                n.to_string()
            } else if let Some(n) = number.as_i64() {
                n.to_string()
            } else {
                crate::scalar::decimal_spelling(number.as_f64().expect("finite number"))
            }
        }
        other => serde_json::to_string(other)?,
    })
}
