//! TOML values: [`Toml`], each with the bytes it came from in an [`Item`], and [`Table`], which
//! keeps its keys in order.

use std::collections::BTreeMap;
use std::fmt;
use std::ops::Range;
use std::slice;

use crate::Datetime;

/// A TOML value.
///
/// Two values are equal when they hold the same data: spans, the order of a table's keys, and the
/// form a value was written in, such as `0x1F` for 31, don't count. Floats are equal when they have
/// the same bits, or when both are NaN with the same sign, so every value equals itself and
/// `0.0` and `-0.0` differ, as their text does.
///
/// # Examples
///
/// ```
/// use lunaferra_toml::{Limits, Toml, parse};
///
/// let table = parse(b"port = 0x1F90\nhosts = ['a', 'b']\n", &Limits::default())?;
/// assert_eq!(table.get("port").map(|item| &item.value), Some(&Toml::Integer(8080)));
/// let hosts = table.get("hosts").and_then(|item| item.value.as_array()).unwrap_or_default();
/// assert_eq!(hosts.iter().filter_map(|item| item.value.as_str()).collect::<Vec<_>>(), ["a", "b"]);
/// # Ok::<(), lunaferra_toml::Error>(())
/// ```
#[derive(Clone, Debug)]
pub enum Toml {
    /// A string, from any of TOML's four kinds of string.
    String(String),
    /// An integer, from decimal, hexadecimal, octal, or binary.
    Integer(i64),
    /// A float, including the infinities and NaN.
    Float(f64),
    /// A boolean.
    Boolean(bool),
    /// A date, a time, or both.
    Datetime(Datetime),
    /// An array, written as a value or as an array of tables.
    Array(Vec<Item>),
    /// A table, written as a header, an inline table, or dotted keys, or made by a header for a
    /// table inside it.
    Table(Table),
}

impl Toml {
    /// The name TOML gives the value's type, for messages: `string`, `integer`, `float`,
    /// `boolean`, `datetime`, `array`, or `table`.
    #[must_use]
    pub fn type_name(&self) -> &'static str {
        match self {
            Self::String(_) => "string",
            Self::Integer(_) => "integer",
            Self::Float(_) => "float",
            Self::Boolean(_) => "boolean",
            Self::Datetime(_) => "datetime",
            Self::Array(_) => "array",
            Self::Table(_) => "table",
        }
    }

    /// The string, if the value is one.
    #[must_use]
    pub fn as_str(&self) -> Option<&str> {
        match self {
            Self::String(string) => Some(string),
            _ => None,
        }
    }

    /// The integer, if the value is one.
    #[must_use]
    pub fn as_integer(&self) -> Option<i64> {
        match self {
            Self::Integer(integer) => Some(*integer),
            _ => None,
        }
    }

    /// The float, if the value is one. An integer isn't.
    #[must_use]
    pub fn as_float(&self) -> Option<f64> {
        match self {
            Self::Float(float) => Some(*float),
            _ => None,
        }
    }

    /// The boolean, if the value is one.
    #[must_use]
    pub fn as_bool(&self) -> Option<bool> {
        match self {
            Self::Boolean(boolean) => Some(*boolean),
            _ => None,
        }
    }

    /// The date and time, if the value is one.
    #[must_use]
    pub fn as_datetime(&self) -> Option<Datetime> {
        match self {
            Self::Datetime(datetime) => Some(*datetime),
            _ => None,
        }
    }

    /// The array's items, if the value is an array.
    #[must_use]
    pub fn as_array(&self) -> Option<&[Item]> {
        match self {
            Self::Array(items) => Some(items),
            _ => None,
        }
    }

    /// The table, if the value is one.
    #[must_use]
    pub fn as_table(&self) -> Option<&Table> {
        match self {
            Self::Table(table) => Some(table),
            _ => None,
        }
    }

    /// The table, if the value is one, to change.
    #[must_use]
    pub fn as_table_mut(&mut self) -> Option<&mut Table> {
        match self {
            Self::Table(table) => Some(table),
            _ => None,
        }
    }
}

impl PartialEq for Toml {
    fn eq(&self, other: &Self) -> bool {
        match (self, other) {
            (Self::String(a), Self::String(b)) => a == b,
            (Self::Integer(a), Self::Integer(b)) => a == b,
            (Self::Float(a), Self::Float(b)) => {
                a.to_bits() == b.to_bits()
                    || (a.is_nan() && b.is_nan() && a.is_sign_negative() == b.is_sign_negative())
            }
            (Self::Boolean(a), Self::Boolean(b)) => a == b,
            (Self::Datetime(a), Self::Datetime(b)) => a == b,
            (Self::Array(a), Self::Array(b)) => a == b,
            (Self::Table(a), Self::Table(b)) => a == b,
            _ => false,
        }
    }
}

impl Eq for Toml {}

impl From<&str> for Toml {
    fn from(string: &str) -> Self {
        Self::String(string.to_owned())
    }
}

impl From<String> for Toml {
    fn from(string: String) -> Self {
        Self::String(string)
    }
}

impl From<i64> for Toml {
    fn from(integer: i64) -> Self {
        Self::Integer(integer)
    }
}

impl From<f64> for Toml {
    fn from(float: f64) -> Self {
        Self::Float(float)
    }
}

impl From<bool> for Toml {
    fn from(boolean: bool) -> Self {
        Self::Boolean(boolean)
    }
}

impl From<Datetime> for Toml {
    fn from(datetime: Datetime) -> Self {
        Self::Datetime(datetime)
    }
}

impl From<Table> for Toml {
    fn from(table: Table) -> Self {
        Self::Table(table)
    }
}

impl From<Vec<Item>> for Toml {
    fn from(items: Vec<Item>) -> Self {
        Self::Array(items)
    }
}

/// A value with the range of bytes it was parsed from, so a message can point at it.
///
/// The span of a value written after `=` or in an array covers its text, quotes and brackets
/// included. A table defined by a header spans the header, `[` to `]`, and each table of an array
/// of tables its own `[[` to `]]`; a table that a dotted key or a header made for a table inside
/// it spans the key that first named it. A value a program made, rather than parsed, has the
/// span `0..0`.
///
/// Two items are equal when their values are: spans don't count.
#[derive(Clone, Debug)]
pub struct Item {
    /// The value.
    pub value: Toml,
    /// The byte range it came from.
    pub span: Range<usize>,
}

impl Item {
    /// Makes an item of `value` with the span `span`.
    #[must_use]
    pub fn new(value: Toml, span: Range<usize>) -> Self {
        Self { value, span }
    }
}

impl PartialEq for Item {
    fn eq(&self, other: &Self) -> bool {
        self.value == other.value
    }
}

impl Eq for Item {}

impl From<Toml> for Item {
    /// Makes an item of `value` with the span `0..0`, as for a value a program made.
    fn from(value: Toml) -> Self {
        Self { value, span: 0..0 }
    }
}

/// A TOML table: keys, in the order they were added, each with its item and the span of the key.
///
/// Two tables are equal when they have the same keys with equal items, in any order.
///
/// # Examples
///
/// ```
/// use lunaferra_toml::{Table, Toml};
///
/// let mut table = Table::new();
/// table.insert("name", Toml::from("game"));
/// table.insert("version", Toml::from("0.3.1"));
/// assert_eq!(table.iter().map(|(key, _)| key).collect::<Vec<_>>(), ["name", "version"]);
/// assert_eq!(table.remove("name").map(|item| item.value), Some(Toml::from("game")));
/// assert_eq!(table.len(), 1);
/// ```
#[derive(Clone, Default)]
pub struct Table {
    entries: Vec<Entry>,
    /// The position of each key in `entries`, so a key is found in logarithmic time however many
    /// a table holds.
    index: BTreeMap<String, usize>,
    /// How the table was written, which the parser checks and a document's edits follow.
    pub(crate) origin: Origin,
}

/// A key of a [`Table`], with its item.
#[derive(Clone, Debug)]
pub(crate) struct Entry {
    /// The key.
    pub(crate) key: String,
    /// The span of the key where the table got it: the last part of its dotted key or header.
    pub(crate) key_span: Range<usize>,
    /// The key's item.
    pub(crate) item: Item,
    /// Where the line or inline table entry that gave the key its value starts, at the first
    /// part of its key, when the value was written after `=`; `None` for a table or an array of
    /// tables that headers or dotted keys made, and for an entry a program added.
    pub(crate) keyval: Option<usize>,
}

/// How a table was written, which decides what may add to it later.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) enum Origin {
    /// Made by a program, not parsed.
    #[default]
    Built,
    /// The root table of a document.
    Root,
    /// Made by a header for a table inside it, as `[a.b]` makes `a`. A header may still define
    /// it, and dotted keys may add to it.
    Implicit,
    /// Defined by the header with this span.
    Header(Range<usize>),
    /// A table of an array of tables, defined by the header with this span.
    Element(Range<usize>),
    /// Made, or added to, by dotted keys in a section. Only that section's dotted keys may add to
    /// it: a later section's keys start in a table that no header can define twice, so they could
    /// reach it only through a table a header defined, which dotted keys can't enter.
    Dotted,
    /// Written as an inline table, which nothing may add to once it is closed.
    Inline,
    /// Made by a dotted key inside an inline table.
    InlineDotted,
}

impl Table {
    /// Makes an empty table.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Makes an empty table written as `origin` says.
    pub(crate) fn with_origin(origin: Origin) -> Self {
        Self {
            origin,
            ..Self::default()
        }
    }

    /// The number of keys.
    #[must_use]
    pub fn len(&self) -> usize {
        self.entries.len()
    }

    /// Whether the table has no keys.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    /// The item of `key`, if the table has it.
    #[must_use]
    pub fn get(&self, key: &str) -> Option<&Item> {
        self.entry(key).map(|entry| &entry.item)
    }

    /// The item of `key`, if the table has it, to change.
    #[must_use]
    pub fn get_mut(&mut self, key: &str) -> Option<&mut Item> {
        let index = *self.index.get(key)?;
        self.entries.get_mut(index).map(|entry| &mut entry.item)
    }

    /// Whether the table has `key`.
    #[must_use]
    pub fn contains_key(&self, key: &str) -> bool {
        self.index.contains_key(key)
    }

    /// The span of `key` where the table got it, if the table has it: the last part of the
    /// dotted key or header that named it, quotes included.
    #[must_use]
    pub fn key_span(&self, key: &str) -> Option<Range<usize>> {
        self.entry(key).map(|entry| entry.key_span.clone())
    }

    /// The keys and their items, in the order the keys were added.
    #[must_use]
    pub fn iter(&self) -> Iter<'_> {
        Iter(self.entries.iter())
    }

    /// Sets `key` to `item`, and returns the item it held before. A new key goes last, and a key
    /// the table had keeps its place.
    pub fn insert(&mut self, key: impl Into<String>, item: impl Into<Item>) -> Option<Item> {
        let key = key.into();
        let item = item.into();
        match self.index.get(&key) {
            Some(&index) => self
                .entries
                .get_mut(index)
                .map(|entry| std::mem::replace(&mut entry.item, item)),
            None => {
                self.push(Entry {
                    key,
                    key_span: 0..0,
                    item,
                    keyval: None,
                });
                None
            }
        }
    }

    /// Removes `key`, and returns its item, if the table had it. The keys after it keep their
    /// order.
    pub fn remove(&mut self, key: &str) -> Option<Item> {
        let index = self.index.remove(key)?;
        let entry = self.entries.remove(index);
        for position in self.index.values_mut() {
            if *position > index {
                *position -= 1;
            }
        }
        Some(entry.item)
    }

    /// The entry of `key`, if the table has it.
    pub(crate) fn entry(&self, key: &str) -> Option<&Entry> {
        self.index
            .get(key)
            .and_then(|&index| self.entries.get(index))
    }

    /// The position of `key` among the entries, if the table has it.
    pub(crate) fn position(&self, key: &str) -> Option<usize> {
        self.index.get(key).copied()
    }

    /// The entry at `position`, to change, if there is one.
    pub(crate) fn entry_at(&mut self, position: usize) -> Option<&mut Entry> {
        self.entries.get_mut(position)
    }

    /// The entries, in order.
    pub(crate) fn entries(&self) -> &[Entry] {
        &self.entries
    }

    /// Adds `entry`, whose key the table doesn't have, last, and returns its position.
    pub(crate) fn push(&mut self, entry: Entry) -> usize {
        let position = self.entries.len();
        self.index.insert(entry.key.clone(), position);
        self.entries.push(entry);
        position
    }
}

impl fmt::Debug for Table {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_map().entries(self.iter()).finish()
    }
}

impl PartialEq for Table {
    fn eq(&self, other: &Self) -> bool {
        self.len() == other.len() && self.iter().all(|(key, item)| other.get(key) == Some(item))
    }
}

impl Eq for Table {}

impl<'a> IntoIterator for &'a Table {
    type Item = (&'a str, &'a Item);
    type IntoIter = Iter<'a>;

    fn into_iter(self) -> Iter<'a> {
        self.iter()
    }
}

/// The keys of a [`Table`] and their items, in order, from [`Table::iter`].
#[derive(Clone, Debug)]
pub struct Iter<'a>(slice::Iter<'a, Entry>);

impl<'a> Iterator for Iter<'a> {
    type Item = (&'a str, &'a Item);

    fn next(&mut self) -> Option<Self::Item> {
        self.0.next().map(|entry| (entry.key.as_str(), &entry.item))
    }
}

#[cfg(test)]
mod tests {
    use crate::{Date, Datetime, Item, Table, Toml};

    fn values() -> Vec<Toml> {
        let mut table = Table::new();
        table.insert("a", Toml::from(1));
        vec![
            Toml::from("s"),
            Toml::from(String::from("t")),
            Toml::from(7),
            Toml::from(1.5),
            Toml::from(true),
            Toml::from(Datetime::LocalDate(Date::new(2024, 1, 2).unwrap())),
            Toml::from(vec![Item::from(Toml::from(1))]),
            Toml::from(table),
        ]
    }

    #[test]
    fn names_each_type() {
        assert_eq!(
            values().iter().map(Toml::type_name).collect::<Vec<_>>(),
            [
                "string", "string", "integer", "float", "boolean", "datetime", "array", "table"
            ]
        );
    }

    #[test]
    fn gives_each_value_through_its_own_accessor_only() {
        let values = values();
        let count = |f: fn(&Toml) -> bool| values.iter().filter(|value| f(value)).count();
        assert_eq!(count(|value| value.as_str().is_some()), 2);
        assert_eq!(count(|value| value.as_integer().is_some()), 1);
        assert_eq!(count(|value| value.as_float().is_some()), 1);
        assert_eq!(count(|value| value.as_bool().is_some()), 1);
        assert_eq!(count(|value| value.as_datetime().is_some()), 1);
        assert_eq!(count(|value| value.as_array().is_some()), 1);
        assert_eq!(count(|value| value.as_table().is_some()), 1);
        assert_eq!(
            values
                .into_iter()
                .filter_map(|mut value| value.as_table_mut().map(|t| t.len()))
                .collect::<Vec<_>>(),
            [1]
        );
    }

    #[test]
    fn compares_values_by_their_data_alone() {
        let values = values();
        for (i, a) in values.iter().enumerate() {
            for (j, b) in values.iter().enumerate() {
                assert_eq!(a == b, i == j);
            }
        }
        assert_ne!(Toml::from("s"), Toml::from("t"));
        assert_ne!(Toml::from(1), Toml::from(2));
        assert_ne!(Toml::from(true), Toml::from(false));
        assert_eq!(Item::new(Toml::from(1), 3..4), Item::from(Toml::from(1)));
    }

    #[test]
    fn compares_floats_by_their_bits_and_every_nan_of_one_sign_as_equal() {
        assert_eq!(Toml::from(f64::NAN), Toml::from(f64::NAN));
        assert_eq!(Toml::from(-f64::NAN), Toml::from(-f64::NAN));
        assert_eq!(
            Toml::from(f64::NAN),
            Toml::from(f64::from_bits(0x7ff8_0000_0000_0001))
        );
        assert_ne!(Toml::from(f64::NAN), Toml::from(-f64::NAN));
        assert_ne!(Toml::from(f64::NAN), Toml::from(1.0));
        assert_ne!(Toml::from(1.0), Toml::from(f64::NAN));
        assert_ne!(Toml::from(0.0), Toml::from(-0.0));
    }

    #[test]
    fn compares_tables_by_their_keys_and_items_in_any_order() {
        let mut ab = Table::new();
        ab.insert("a", Toml::from(1));
        ab.insert("b", Toml::from(2));
        let mut ba = Table::new();
        ba.insert("b", Toml::from(2));
        ba.insert("a", Toml::from(1));
        assert_eq!(ab, ba);
        ba.insert("a", Toml::from(3));
        assert_ne!(ab, ba);
        ba.remove("b");
        assert_ne!(ab, ba);
    }

    #[test]
    fn keeps_the_order_and_places_of_keys_through_inserts_and_removals() {
        let mut table = Table::new();
        assert!(table.is_empty());
        for key in ["a", "b", "c", "d"] {
            assert_eq!(table.insert(key, Toml::from(key)), None);
        }
        let old = table.insert("b", Toml::from(2));
        assert_eq!(old.map(|item| item.value), Some(Toml::from("b")));
        assert_eq!(
            table.remove("a").map(|item| item.value),
            Some(Toml::from("a"))
        );
        assert_eq!(table.remove("a"), None);
        assert_eq!(
            table
                .iter()
                .map(|(key, item)| (key, item.value.clone()))
                .collect::<Vec<_>>(),
            [
                ("b", Toml::from(2)),
                ("c", Toml::from("c")),
                ("d", Toml::from("d"))
            ]
        );
        assert_eq!(
            table.get("d").map(|item| &item.value),
            Some(&Toml::from("d"))
        );
        table.get_mut("c").unwrap().value = Toml::from(3);
        assert_eq!(table.get("c").map(|item| &item.value), Some(&Toml::from(3)));
        assert_eq!(table.get_mut("z"), None);
        assert!(table.contains_key("d") && !table.contains_key("a"));
        assert_eq!(table.key_span("d"), Some(0..0));
        assert_eq!(table.key_span("a"), None);
        assert_eq!(
            table.remove("c").map(|item| item.value),
            Some(Toml::from(3))
        );
        assert_eq!(
            (&table).into_iter().map(|(key, _)| key).collect::<Vec<_>>(),
            ["b", "d"]
        );
        assert_eq!(
            table.get("d").map(|item| &item.value),
            Some(&Toml::from("d"))
        );
    }

    #[test]
    fn shows_a_table_as_a_map_of_its_items() {
        let mut table = Table::new();
        table.insert("a", Toml::from(true));
        assert_eq!(
            format!("{table:?}"),
            "{\"a\": Item { value: Boolean(true), span: 0..0 }}"
        );
    }
}
