//! The document: [`Document`] keeps the text of a TOML file with its parsed table, and edits the
//! text so that every byte an edit doesn't touch stays as it was, comments and layout included.
//!
//! An edit works out the bytes to change from the spans the parser recorded and the way each
//! table was written, splices the text, and parses the result again, so the document's table
//! always matches its text, and an edit that would break the document fails and changes nothing.

use std::fmt;
use std::ops::Range;

use crate::value::{Entry, Origin};
use crate::writer::{write_key, write_value};
use crate::{EditError, Error, Limits, Table, Toml, parse};

/// A TOML document that keeps its text, for edits that change only what they must, such as the
/// one line of a manifest that the planned `lunaferra add` will change.
///
/// Printing a document that wasn't edited gives back its source, byte for byte. Each edit parses
/// the new text under the limits the document was read with.
///
/// # Examples
///
/// ```
/// use lunaferra_toml::{Document, Limits, Table, Toml};
///
/// let source = "[package]\nname = \"game\"  # the name\n\n\
///               [dependencies]\njson = { path = \"../json\" }\n";
/// let mut document = Document::parse(source.as_bytes(), &Limits::default())?;
/// document.set(&["package", "name"], "chess")?;
/// let mut util = Table::new();
/// util.insert("path", Toml::from("../util"));
/// document.set(&["dependencies", "util"], util)?;
/// document.remove(&["dependencies", "json"])?;
/// assert_eq!(
///     document.to_string(),
///     "[package]\nname = \"chess\"  # the name\n\n[dependencies]\nutil = { path = \"../util\" }\n"
/// );
/// # Ok::<(), Box<dyn std::error::Error>>(())
/// ```
#[derive(Clone, Debug)]
pub struct Document {
    text: String,
    table: Table,
    limits: Limits,
}

/// A table on the way to a key, with the span of its item, `0..0` for the root.
struct Level<'t> {
    table: &'t Table,
    span: Range<usize>,
}

impl Document {
    /// Reads `source` as [`parse`] does, and keeps its text for edits under the same `limits`.
    ///
    /// # Errors
    ///
    /// Returns the [`Error`] that [`parse`] gives for `source`.
    pub fn parse(source: &[u8], limits: &Limits) -> Result<Self, Error> {
        let table = parse(source, limits)?;
        Ok(Self {
            // `parse` refuses a source that isn't UTF-8, so nothing is replaced.
            text: String::from_utf8_lossy(source).into_owned(),
            table,
            limits: *limits,
        })
    }

    /// The document's table, which always matches its text.
    #[must_use]
    pub fn table(&self) -> &Table {
        &self.table
    }

    /// The document's text.
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.text
    }

    /// Sets the key that `path` names, from the root, to `value`, written on one line as the
    /// writer writes it.
    ///
    /// A key the document has gets its value's text replaced, wherever it was written. A new key
    /// goes on a line of its own after the last key of its table, or after the header of a table
    /// with no keys, or at the top for a root with none. In a table that dotted keys made, it is
    /// a dotted key from the table whose section holds them. In an inline table, it goes after
    /// the last entry. A key whose tables the document doesn't have, or has only because headers
    /// name tables inside them, goes in a new section at the end, under a header for the table
    /// that holds it.
    ///
    /// # Errors
    ///
    /// - [`EditError::EmptyPath`] if `path` is empty.
    /// - [`EditError::NotATable`] if a key on the way holds a value that isn't a table.
    /// - [`EditError::NotAValue`] if the key holds a table written as a header, or made by dotted
    ///   keys or headers, or an array of tables.
    /// - [`EditError::Parse`] if the edited document is too long or too deep for the limits.
    pub fn set(&mut self, path: &[&str], value: impl Into<Toml>) -> Result<(), EditError> {
        let (last, parents) = path.split_last().ok_or(EditError::EmptyPath)?;
        let levels = walk(&self.table, path, parents)?;
        let mut text = String::new();
        write_value(&value.into(), &mut text);
        let holder = levels.last().map_or(&self.table, |level| level.table);
        let existing = (levels.len() > parents.len())
            .then(|| holder.entry(last))
            .flatten();
        let edit = match existing {
            Some(entry) if entry.keyval.is_some() => (entry.item.span.clone(), text),
            Some(_) => {
                return Err(EditError::NotAValue {
                    key: key_path(path),
                });
            }
            None => self.insertion(&levels, path, &text),
        };
        self.apply(vec![edit])
    }

    /// Removes the key that `path` names, from the root, and returns its value, or `None` if the
    /// document doesn't have it.
    ///
    /// A key written as a value loses its lines, and the comment lines right above them. A table
    /// loses its header and every line of its keys, and so do the tables inside it. A key in an
    /// inline table loses its entry and one comma. Blank lines, and comments with a blank line
    /// after them, stay.
    ///
    /// # Errors
    ///
    /// - [`EditError::EmptyPath`] if `path` is empty.
    /// - [`EditError::NotATable`] if a key on the way holds a value that isn't a table.
    pub fn remove(&mut self, path: &[&str]) -> Result<Option<Toml>, EditError> {
        let (last, parents) = path.split_last().ok_or(EditError::EmptyPath)?;
        let levels = walk(&self.table, path, parents)?;
        let holder = levels.last().map_or(&self.table, |level| level.table);
        let found = (levels.len() > parents.len())
            .then(|| holder.entry(last))
            .flatten();
        let Some(entry) = found else {
            return Ok(None);
        };
        let value = entry.item.value.clone();
        let edits = if matches!(holder.origin, Origin::Inline | Origin::InlineDotted) {
            let owner = owner(&levels, |origin| *origin == Origin::Inline);
            let span = levels.get(owner).map_or(0..0, |level| level.span.clone());
            let table = levels.get(owner).map_or(&self.table, |level| level.table);
            let mut removed = Vec::new();
            keyvals(entry, &mut removed);
            vec![inline_without(&self.text, table, span, &removed)]
        } else {
            let mut lines = Vec::new();
            section_lines(&self.text, &self.table, entry, &mut lines);
            lines
                .into_iter()
                .map(|range| (range, String::new()))
                .collect()
        };
        // Taking out whole lines, or an entry with one comma, leaves a valid document that is no
        // longer or deeper than before, so the reparse doesn't fail.
        self.apply(edits).map(|()| Some(value))
    }

    /// The edit that adds the key `path` names, with the value whose text is `text`, where the
    /// tables in `levels`, from the root, are the ones on its way that the document has.
    fn insertion(&self, levels: &[Level<'_>], path: &[&str], text: &str) -> (Range<usize>, String) {
        let depth = levels.len() - 1;
        let table = levels.last().map_or(&self.table, |level| level.table);
        let single = path.len() - depth == 1;
        match &table.origin {
            Origin::Inline | Origin::InlineDotted => {
                let owner = owner(levels, |origin| *origin == Origin::Inline);
                let inline = levels.get(owner).map_or(&self.table, |level| level.table);
                let span = levels.get(owner).map_or(0..0, |level| level.span.clone());
                let entry = format!(
                    "{} = {text}",
                    key_path(path.get(owner..).unwrap_or_default())
                );
                match written_end(inline) {
                    Some(end) => (end..end, format!(", {entry}")),
                    None => (span, format!("{{ {entry} }}")),
                }
            }
            // A key whose tables the document doesn't have goes in a section of its own.
            _ if !single => self.section(path, text),
            // `walk` reaches no table in an array, so an `Element` table never gets here.
            Origin::Root | Origin::Header(_) | Origin::Element(_) | Origin::Dotted => {
                let owner = owner(levels, |origin| {
                    matches!(
                        origin,
                        Origin::Root | Origin::Header(_) | Origin::Element(_)
                    )
                });
                let point = match (written_end(table), &table.origin) {
                    (Some(end), _) => line_after(&self.text, end),
                    (None, Origin::Header(header) | Origin::Element(header)) => {
                        line_after(&self.text, header.end)
                    }
                    (None, _) => 0,
                };
                let key = key_path(path.get(owner..).unwrap_or_default());
                (
                    point..point,
                    self.line_at(point, format!("{key} = {text}\n")),
                )
            }
            // A table only headers made has no section to add to. A document's tables are all
            // parsed, so none was built.
            Origin::Implicit | Origin::Built => self.section(path, text),
        }
    }

    /// The edit that adds the key `path` names, with the value whose text is `text`, in a new
    /// section at the end of the document, under a header for the table that holds it.
    fn section(&self, path: &[&str], text: &str) -> (Range<usize>, String) {
        let end = self.text.len();
        let mut section = String::new();
        if !self.text.is_empty() {
            section.push_str(if self.text.ends_with('\n') {
                "\n"
            } else {
                "\n\n"
            });
        }
        let header = key_path(path.get(..path.len() - 1).unwrap_or_default());
        let key = key_path(path.get(path.len() - 1..).unwrap_or_default());
        section.push_str(&format!("[{header}]\n{key} = {text}\n"));
        (end..end, section)
    }

    /// `line`, with a newline before it if it goes at the end of a document whose last line has
    /// none.
    fn line_at(&self, point: usize, line: String) -> String {
        if point == self.text.len() && !self.text.is_empty() && !self.text.ends_with('\n') {
            format!("\n{line}")
        } else {
            line
        }
    }

    /// Replaces each range of the text with its string, parses the result, and keeps it if it
    /// parses. The ranges don't overlap.
    fn apply(&mut self, mut edits: Vec<(Range<usize>, String)>) -> Result<(), EditError> {
        edits.sort_by_key(|(range, _)| range.start);
        let mut text = String::with_capacity(self.text.len());
        let mut at = 0;
        for (range, insert) in &edits {
            text.push_str(self.text.get(at..range.start).unwrap_or_default());
            text.push_str(insert);
            at = range.end;
        }
        text.push_str(self.text.get(at..).unwrap_or_default());
        self.table = parse(text.as_bytes(), &self.limits).map_err(EditError::Parse)?;
        self.text = text;
        Ok(())
    }
}

impl fmt::Display for Document {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.text)
    }
}

/// The tables on the way to the key `path` names: the root, then the table of each of `parents`
/// that the document has, stopping at the first it doesn't.
fn walk<'t>(root: &'t Table, path: &[&str], parents: &[&str]) -> Result<Vec<Level<'t>>, EditError> {
    let mut levels = vec![Level {
        table: root,
        span: 0..0,
    }];
    let mut table = root;
    for (i, name) in parents.iter().enumerate() {
        let Some(item) = table.get(name) else {
            break;
        };
        let Toml::Table(sub) = &item.value else {
            let key = key_path(path.get(..=i).unwrap_or_default());
            return Err(EditError::NotATable { key });
        };
        table = sub;
        levels.push(Level {
            table: sub,
            span: item.span.clone(),
        });
    }
    Ok(levels)
}

/// The position in `levels` of the nearest table, from the last, whose origin `owns` accepts:
/// the table whose section or braces hold the last one's text.
fn owner(levels: &[Level<'_>], owns: impl Fn(&Origin) -> bool) -> usize {
    levels
        .iter()
        .rposition(|level| owns(&level.table.origin))
        .unwrap_or(0)
}

/// `path` as TOML writes it, each key bare if it can be, joined by dots.
fn key_path(path: &[&str]) -> String {
    let mut text = String::new();
    for (i, key) in path.iter().enumerate() {
        if i > 0 {
            text.push('.');
        }
        write_key(key, &mut text);
    }
    text
}

/// The end of the last value written in `table`'s own section or braces: its keys' values, and
/// those of the tables dotted keys made in it.
fn written_end(table: &Table) -> Option<usize> {
    table
        .entries()
        .iter()
        .filter_map(|entry| match (&entry.item.value, entry.keyval) {
            (_, Some(_)) => Some(entry.item.span.end),
            (Toml::Table(sub), None)
                if matches!(sub.origin, Origin::Dotted | Origin::InlineDotted) =>
            {
                written_end(sub)
            }
            _ => None,
        })
        .max()
}

/// Adds the range of each key and value that `entry`, inside an inline table, holds: itself, if
/// it was written after `=`, and otherwise those of the table its dotted keys made.
fn keyvals(entry: &Entry, ranges: &mut Vec<Range<usize>>) {
    match (entry.keyval, &entry.item.value) {
        (Some(start), _) => ranges.push(start..entry.item.span.end),
        (None, value) => {
            for sub in value
                .as_table()
                .into_iter()
                .flat_map(|table| table.entries())
            {
                keyvals(sub, ranges);
            }
        }
    }
}

/// The edit that takes the entries in `removed` out of the inline table `table`, whose span is
/// `span`, keeping the text between the entries that stay.
fn inline_without(
    text: &str,
    table: &Table,
    span: Range<usize>,
    removed: &[Range<usize>],
) -> (Range<usize>, String) {
    let mut all = Vec::new();
    for entry in table.entries() {
        keyvals(entry, &mut all);
    }
    all.sort_by_key(|range| range.start);
    let slice = |range: Range<usize>| text.get(range).unwrap_or_default();
    let kept: Vec<usize> = (0..all.len())
        .filter(|&i| !removed.contains(&all[i]))
        .collect();
    if kept.is_empty() {
        return (span, String::from("{}"));
    }
    let first = all.first().map_or(span.start, |range| range.start);
    let last = all.last().map_or(span.end, |range| range.end);
    let mut out = String::from(slice(span.start..first));
    for (j, &i) in kept.iter().enumerate() {
        if let Some(&previous) = j.checked_sub(1).and_then(|j| kept.get(j)) {
            out.push_str(slice(all[previous].end..all[previous + 1].start));
        }
        out.push_str(slice(all[i].clone()));
    }
    out.push_str(slice(last..span.end));
    (span, out)
}

/// Adds the line ranges that removing `entry`, in a section, takes out of `text`, whose table is
/// `root`: the lines of each key written after `=` and each header that `entry` holds, each with
/// the comment lines right above it.
fn section_lines(text: &str, root: &Table, entry: &Entry, ranges: &mut Vec<Range<usize>>) {
    if let Some(start) = entry.keyval {
        ranges.push(lines(text, root, start, entry.item.span.end));
        return;
    }
    let tables: Vec<&Table> = match &entry.item.value {
        Toml::Array(items) => items
            .iter()
            .filter_map(|item| item.value.as_table())
            .collect(),
        other => other.as_table().into_iter().collect(),
    };
    for table in tables {
        if let Origin::Header(header) | Origin::Element(header) = &table.origin {
            ranges.push(lines(text, root, header.start, header.end));
        }
        for sub in table.entries() {
            section_lines(text, root, sub, ranges);
        }
    }
}

/// The lines from the one holding `start` to the one holding `end`, with the comment lines right
/// above them, back to the line after the last thing written before `start`.
fn lines(text: &str, root: &Table, start: usize, end: usize) -> Range<usize> {
    let floor = match written_before(root, start) {
        0 => 0,
        before => line_after(text, before),
    };
    let mut first = line_start(text, start);
    while first > floor {
        let previous = line_start(text, first - 1);
        let line = text.get(previous..first).unwrap_or_default();
        if !line.trim_start_matches([' ', '\t']).starts_with('#') {
            break;
        }
        first = previous;
    }
    first..line_after(text, end)
}

/// The end of the last value or header in `table` and the tables inside it that ends at or before
/// `position`, or 0 if none does.
fn written_before(table: &Table, position: usize) -> usize {
    let mut last = match &table.origin {
        Origin::Header(header) | Origin::Element(header) if header.end <= position => header.end,
        _ => 0,
    };
    for entry in table.entries() {
        if entry.keyval.is_some() && entry.item.span.end <= position {
            last = last.max(entry.item.span.end);
        }
        let tables: Vec<&Table> = match &entry.item.value {
            Toml::Array(items) => items
                .iter()
                .filter_map(|item| item.value.as_table())
                .collect(),
            other => other.as_table().into_iter().collect(),
        };
        for sub in tables {
            last = last.max(written_before(sub, position));
        }
    }
    last
}

/// Where the line holding `position` starts.
fn line_start(text: &str, position: usize) -> usize {
    text.get(..position)
        .and_then(|before| before.rfind('\n'))
        .map_or(0, |newline| newline + 1)
}

/// Where the line after the one holding `position` starts, or the end of `text` if none does.
fn line_after(text: &str, position: usize) -> usize {
    text.get(position..)
        .and_then(|after| after.find('\n'))
        .map_or(text.len(), |newline| position + newline + 1)
}
