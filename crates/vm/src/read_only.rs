//! The rule that no script changes the standard library (ADR-0098): the tables and entries that are
//! read-only for scripts, the stores that check them, and the names that the errors give.
//!
//! A library marks its tables, and the entries that hold it elsewhere, as it is opened. Only what a
//! script does is checked: an assignment, `rawset`, `setmetatable`, and a library function that
//! stores as an assignment does. The host and the libraries store with [`Heap::table_set`] and
//! [`Heap::set_metatable`], which check nothing. It is a module of its own because each mark is in
//! its table, while the names and the exceptions are in a list of the heap's, which only a write to
//! a marked table reads.

use crate::table::{Mode, ReadOnly, Table};
use crate::vm::is_name;
use crate::{Error, Handle, Heap, Value, number};

/// The name of the table of globals, whose entries an error names alone, as a script writes them.
const GLOBALS: &str = "_G";

/// A table that is read-only for scripts, whole or in some of its entries, as the errors name it.
#[derive(Clone, Copy, Debug)]
pub(crate) struct ReadOnlyTable {
    table: Handle,
    name: &'static str,
    /// The names of the entries of a whole table that a script may set all the same.
    settings: &'static [&'static str],
}

impl Heap {
    /// Makes the table `table` names read-only for scripts, as the table of a library is
    /// (ADR-0098): an assignment to any entry of it raises [`Error::ReadOnly`] from now on, and so
    /// do `rawset` and `setmetatable`. Errors call the table `name`, as a script would write it. A
    /// script may still set the entries that `settings` names, such as `path` in `package`, but for
    /// those that [`Heap::make_entry_read_only`] makes read-only.
    ///
    /// The host changes the table as before, with [`Heap::table_set`] and [`Heap::set_metatable`],
    /// and an entry that it adds is read-only too. Another call for the same table gives it another
    /// name and other settings.
    ///
    /// # Errors
    ///
    /// Returns [`Error::StaleHandle`] when `table` names no live table, and [`Error::OutOfMemory`]
    /// when the system refuses memory for the name.
    ///
    /// # Example
    ///
    /// ```
    /// use lunite_vm::{Error, Value, Vm};
    ///
    /// # fn main() -> Result<(), Error> {
    /// let mut vm = Vm::with_seed(1)?;
    /// let (globals, heap) = (vm.globals(), vm.heap_mut());
    /// let (package, name) = (heap.create_table(0, 2)?, heap.create_string(b"package")?);
    /// if let (Value::Table(globals), Value::Table(library)) = (globals, package) {
    ///     heap.table_set(globals, name, package)?;
    ///     heap.make_read_only(library, "package", &["path"])?;
    /// }
    /// let allowed = vm.load_text(b"package.path = 7 return package.path", b"=demo", None)?;
    /// assert_eq!(vm.call(allowed, &[])?, [Value::Integer(7)]);
    ///
    /// let refused = vm.load_text(b"package.config = 7", b"=demo", None)?;
    /// let error = vm.call(refused, &[]).unwrap_err();
    /// assert_eq!(error.kind(), &Error::ReadOnly("'package.config'".into()));
    /// assert_eq!(
    ///     vm.heap().error_text(&error),
    ///     b"demo:1: cannot set 'package.config': the standard library is read-only"
    /// );
    /// # Ok(())
    /// # }
    /// ```
    pub fn make_read_only(
        &mut self,
        table: Handle,
        name: &'static str,
        settings: &'static [&'static str],
    ) -> Result<(), Error> {
        self.list(ReadOnlyTable {
            table,
            name,
            settings,
        })
        .map(Table::make_read_only)
    }

    /// Makes the entry of `key` in the table `table` names read-only for scripts, as the global
    /// that names a library is (ADR-0098): an assignment to it, or a `rawset`, raises
    /// [`Error::ReadOnly`] from now on, and so does a `setmetatable` that would make the table's
    /// values weak. Errors call the table `name`, and an entry of the table named `_G` by its key
    /// alone. A script may still set every other entry.
    ///
    /// `key` is a string of at most 40 bytes, as every name of the library is; for any other key,
    /// or one that the table doesn't hold, no entry becomes read-only. An entry stays read-only
    /// when the host sets it to another value, until the host sets it to `nil`.
    ///
    /// # Errors
    ///
    /// Returns the errors of [`Heap::make_read_only`].
    pub fn make_entry_read_only(
        &mut self,
        table: Handle,
        key: Value,
        name: &'static str,
    ) -> Result<(), Error> {
        let short = self.short_key(key);
        let settings = self.listed(table).map_or(&[][..], |known| known.settings);
        self.list(ReadOnlyTable {
            table,
            name,
            settings,
        })
        .map(|table| {
            if let Some((key, hash)) = short {
                table.make_entry_read_only(key, hash);
            }
        })
    }

    /// Puts `new` in the list of tables that are read-only for scripts, in place of what the list
    /// says of the same table, and returns the table. A list that is full first lets go of the
    /// tables that have been freed, so it has room for at most about twice those that are live.
    fn list(&mut self, new: ReadOnlyTable) -> Result<&mut Table, Error> {
        let known = self
            .read_only
            .iter_mut()
            .find(|known| known.table == new.table);
        let listed = match known {
            Some(known) => {
                *known = new;
                Ok(())
            }
            None => self.tables.get(new.table).and_then(|_| {
                if self.read_only.len() == self.read_only.capacity() {
                    self.read_only
                        .retain(|known| self.tables.get(known.table).is_ok());
                }
                let room = self.read_only.try_reserve(1).map_err(Error::from);
                room.map(|()| self.read_only.push(new))
            }),
        };
        listed.and_then(|()| self.tables.get_mut(new.table))
    }

    /// Returns what the list of tables that are read-only for scripts says of the table `table`
    /// names, if it is there.
    fn listed(&self, table: Handle) -> Option<&ReadOnlyTable> {
        self.read_only.iter().find(|known| known.table == table)
    }

    /// Sets the value of `key` in the table `table` names to `value` for a script, as
    /// [`Heap::table_set`] does, unless the entry is read-only for scripts.
    ///
    /// # Errors
    ///
    /// Returns [`Error::ReadOnly`] for an entry that is, and the errors of [`Heap::table_set`].
    pub(crate) fn script_set(
        &mut self,
        table: Handle,
        key: Value,
        value: Value,
    ) -> Result<(), Error> {
        self.check_writable(table, key)
            .and_then(|()| self.table_set(table, key, value))
    }

    /// Returns [`Error::ReadOnly`] when no script may set the entry of `key` in the table `table`
    /// names.
    pub(crate) fn check_writable(&self, table: Handle, key: Value) -> Result<(), Error> {
        let refused = match self.read_only(table) {
            ReadOnly::Nothing => false,
            ReadOnly::Entries => self.is_entry_read_only(table, key),
            ReadOnly::Table => !self.is_setting(table, key) || self.is_entry_read_only(table, key),
        };
        if refused {
            Err(self.refused_entry(table, key))
        } else {
            Ok(())
        }
    }

    /// Gives the table `table` names the metatable `metatable`, or none, for a script, as
    /// [`Heap::set_metatable`] does, unless that would change the standard library: a library's
    /// table keeps the metatable it has, and one that holds the library in some of its entries
    /// never gets weak values, which would free each function that nothing else holds.
    ///
    /// # Errors
    ///
    /// Returns [`Error::ReadOnly`] in those two cases, and the errors of [`Heap::set_metatable`].
    pub(crate) fn script_set_metatable(
        &mut self,
        table: Handle,
        metatable: Option<Handle>,
    ) -> Result<(), Error> {
        let refused = match (self.read_only(table), metatable) {
            (ReadOnly::Table, _) => Some("the metatable of"),
            (ReadOnly::Entries, Some(metatable))
                if matches!(self.weak_mode(metatable)?, Mode::Values | Mode::Both) =>
            {
                Some("a metatable with weak values for")
            }
            (ReadOnly::Nothing | ReadOnly::Entries, _) => None,
        };
        match refused {
            Some(what) => Err(self.refused_metatable(what, table)),
            None => self.set_metatable(Value::Table(table), metatable),
        }
    }

    /// Returns what no script may change in the table `table` names, which is nothing when it names
    /// no live table.
    fn read_only(&self, table: Handle) -> ReadOnly {
        self.tables
            .get(table)
            .map_or(ReadOnly::Nothing, Table::read_only)
    }

    /// Returns whether the entry of `key` in the table `table` names is one that
    /// [`Heap::make_entry_read_only`] made read-only.
    fn is_entry_read_only(&self, table: Handle, key: Value) -> bool {
        self.short_key(key).is_some_and(|(key, hash)| {
            self.tables
                .get(table)
                .is_ok_and(|table| table.is_entry_read_only(key, hash))
        })
    }

    /// Returns whether `key` names one of the entries that a script may set in the read-only table
    /// that `table` names.
    fn is_setting(&self, table: Handle, key: Value) -> bool {
        let Value::String(key) = key else {
            return false;
        };
        let name = self.string_bytes(key).unwrap_or_default();
        self.listed(table).is_some_and(|known| {
            known
                .settings
                .iter()
                .any(|setting| setting.as_bytes() == name)
        })
    }

    /// Returns the name that errors give the table `table` names, which is empty for one that isn't
    /// in the list of read-only tables.
    fn read_only_name(&self, table: Handle) -> &'static str {
        self.listed(table).map_or("", |known| known.name)
    }

    /// Returns the error of a script that sets the entry of `key` in the table `table` names, which
    /// no script may set. It names the entry as a script writes it, or its key as `?` when that is
    /// neither a name nor a number, as PUC-Rio's messages name a field whose key they can't show.
    /// It is a function of its own so that a store that is allowed doesn't carry the code.
    #[cold]
    #[inline(never)]
    fn refused_entry(&self, table: Handle, key: Value) -> Error {
        let name = self.read_only_name(table);
        let entry = match key {
            Value::String(key) => str::from_utf8(self.string_bytes(key).unwrap_or_default())
                .ok()
                .filter(|key| is_name(key.as_bytes())),
            _ => None,
        };
        let refused = match (name, entry) {
            (GLOBALS, Some(entry)) => format!("'{entry}'"),
            (_, Some(entry)) => format!("'{name}.{entry}'"),
            (_, None) => {
                let key = number::text(key).unwrap_or_else(|| "?".to_owned());
                format!("'{name}[{key}]'")
            }
        };
        Error::ReadOnly(refused.into())
    }

    /// Returns the error of a script that gives the table `table` names a metatable that it may not
    /// have, which `what` describes.
    #[cold]
    #[inline(never)]
    fn refused_metatable(&self, what: &str, table: Handle) -> Error {
        Error::ReadOnly(format!("{what} '{}'", self.read_only_name(table)).into())
    }

    /// Returns the handle and the hash of `key` when it is a string of at most 40 bytes.
    fn short_key(&self, key: Value) -> Option<(Handle, u64)> {
        match key {
            Value::String(key) => self.strings.short_hash(key).map(|hash| (key, hash)),
            _ => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use lunite_testkit::{Config, Source};

    use super::*;
    use crate::Arenas;

    /// The names among the keys of the property test, of which the first are the settings.
    const NAMES: usize = 20;

    /// The keys of the property test: the names, and six that no entry of the library has.
    const KEYS: usize = NAMES + 6;

    /// The settings of its table, once it is closed.
    const SETTINGS: &[&str] = &["k0", "k1", "k2"];

    /// Returns a new table.
    fn table(heap: &mut Heap) -> Handle {
        heap.new_table(0, 0).unwrap()
    }

    /// Returns the string `text`.
    fn string(heap: &mut Heap, text: &str) -> Value {
        heap.create_string(text.as_bytes()).unwrap()
    }

    /// Returns a metatable whose `__mode` is `mode`.
    fn weak(heap: &mut Heap, mode: &str) -> Handle {
        let (metatable, key) = (table(heap), string(heap, "__mode"));
        let mode = string(heap, mode);
        heap.table_set(metatable, key, mode).unwrap();
        metatable
    }

    /// Returns the keys of the property test.
    fn keys(heap: &mut Heap) -> Vec<Value> {
        let names = (0..NAMES).map(|n| format!("k{n}"));
        let long = "k".repeat(SHORT + 1);
        let mut keys: Vec<Value> = names
            .chain([long])
            .map(|name| string(heap, &name))
            .collect();
        keys.extend([
            Value::Integer(0),
            Value::Integer(1),
            Value::Integer(-1),
            Value::Float(0.5),
            Value::Boolean(true),
        ]);
        keys
    }

    /// The most bytes of a string that the heap holds once, as it holds every name of the library.
    const SHORT: usize = 40;

    /// One step of the property test, on the key of a position in [`keys`].
    #[derive(Clone, Copy, Debug)]
    enum Step {
        /// A script sets the key to a value, or to `nil`.
        Script(usize, Option<i64>),
        /// The host does.
        Host(usize, Option<i64>),
        /// The host makes the key's entry read-only.
        Mark(usize),
        /// The host makes the whole table read-only, but for [`SETTINGS`].
        Close,
    }

    impl Step {
        /// Chooses a step. A table is closed in about half the cases.
        fn choose(source: &mut Source) -> Self {
            let key = usize::try_from(source.below(u64::try_from(KEYS).unwrap())).unwrap();
            let value = (source.below(4) != 0).then(|| i64::try_from(source.below(9)).unwrap());
            match source.below(100) {
                0..40 => Self::Host(key, value),
                40..75 => Self::Script(key, value),
                75..99 => Self::Mark(key),
                _ => Self::Close,
            }
        }
    }

    /// Stores as a script does in the quick loop, which tries a quick path first.
    fn script_store(heap: &mut Heap, table: Handle, key: Value, value: Value) -> Result<(), Error> {
        let quick = match key {
            _ if value == Value::Nil => false,
            Value::Integer(key) => heap.quick_store(table, key, value).is_some(),
            Value::String(key) => {
                heap.quick_store_field(table, key, value, usize::MAX)
                    .is_some()
                    || heap.quick_add(table, key, &value, usize::MAX).is_some()
            }
            _ => false,
        };
        if quick {
            Ok(())
        } else {
            heap.script_set(table, key, value)
        }
    }

    #[test]
    fn a_script_changes_every_entry_but_those_that_the_host_made_read_only() {
        let steps = |source: &mut Source| -> Vec<Step> {
            (0..source.below(120))
                .map(|_| Step::choose(source))
                .collect()
        };
        Config::default().assert(steps, |steps| {
            let mut heap = Heap::with_seed(0);
            let (keys, table) = (keys(&mut heap), table(&mut heap));
            // What the table has to hold, and which of its entries no script may set.
            let (mut values, mut marked, mut closed) = ([None; KEYS], [false; KEYS], false);
            for &step in steps {
                match step {
                    Step::Script(key, value) => {
                        let refused = marked[key] || (closed && key >= SETTINGS.len());
                        let stored = script_store(
                            &mut heap,
                            table,
                            keys[key],
                            value.map_or(Value::Nil, Value::Integer),
                        );
                        assert_eq!(matches!(stored, Err(Error::ReadOnly(_))), refused);
                        assert_eq!(stored.is_ok(), !refused, "{stored:?}");
                        if !refused {
                            values[key] = value;
                        }
                    }
                    Step::Host(key, value) => {
                        let value_or_nil = value.map_or(Value::Nil, Value::Integer);
                        heap.table_set(table, keys[key], value_or_nil).unwrap();
                        values[key] = value;
                        marked[key] &= value.is_some();
                    }
                    Step::Mark(key) => {
                        heap.make_entry_read_only(table, keys[key], "t").unwrap();
                        marked[key] |= key < NAMES && values[key].is_some();
                    }
                    Step::Close => {
                        heap.make_read_only(table, "t", SETTINGS).unwrap();
                        closed = true;
                    }
                }
                for (&key, value) in keys.iter().zip(values) {
                    let expected = value.map_or(Value::Nil, Value::Integer);
                    assert_eq!(heap.peek(table, key), Ok(expected), "{key:?} in {step:?}");
                }
            }
            true
        });
    }

    #[test]
    fn an_error_names_the_entry_as_a_script_writes_it() {
        let mut heap = Heap::with_seed(0);
        let (library, globals, loaded) = (table(&mut heap), table(&mut heap), table(&mut heap));
        let name = string(&mut heap, "string");
        for table in [globals, loaded] {
            heap.table_set(table, name, Value::Integer(1)).unwrap();
        }
        heap.make_read_only(library, "string", &[]).unwrap();
        heap.make_entry_read_only(globals, name, "_G").unwrap();
        heap.make_entry_read_only(loaded, name, "package.loaded")
            .unwrap();
        let longest = "n".repeat(64);
        let fields = [
            ("upper", "'string.upper'".to_owned()),
            (&longest, format!("'string.{longest}'")),
            // These are no names, and the last is longer than any that an error shows.
            ("two words", "'string[?]'".to_owned()),
            ("", "'string[?]'".to_owned()),
            ("\u{e9}t\u{e9}", "'string[?]'".to_owned()),
            (&"n".repeat(65), "'string[?]'".to_owned()),
        ]
        .map(|(field, shown)| (library, string(&mut heap, field), shown));
        let others = [
            (Value::Integer(-3), "'string[-3]'"),
            (Value::Float(1.5), "'string[1.5]'"),
            (Value::Boolean(true), "'string[?]'"),
            (Value::Nil, "'string[?]'"),
            (Value::Table(globals), "'string[?]'"),
        ]
        .map(|(key, shown)| (library, key, shown.to_owned()));
        let entries = [
            (globals, name, "'string'".to_owned()),
            (loaded, name, "'package.loaded.string'".to_owned()),
        ];
        let bytes = heap.create_string(b"\xff").unwrap();
        let invalid = [(library, bytes, "'string[?]'".to_owned())];
        for (table, key, shown) in fields
            .into_iter()
            .chain(others)
            .chain(entries)
            .chain(invalid)
        {
            assert_eq!(
                heap.script_set(table, key, Value::Integer(2)),
                Err(Error::ReadOnly(shown.into())),
                "{key:?}"
            );
        }
    }

    #[test]
    fn a_script_gives_no_metatable_to_a_library_and_no_weak_values_to_what_holds_it() {
        let mut heap = Heap::with_seed(0);
        let (library, globals, other) = (table(&mut heap), table(&mut heap), table(&mut heap));
        let name = string(&mut heap, "string");
        heap.table_set(globals, name, Value::Table(library))
            .unwrap();
        let (plain, methods) = (table(&mut heap), table(&mut heap));
        heap.set_metatable(Value::Table(library), Some(methods))
            .unwrap();
        heap.make_read_only(library, "string", &[]).unwrap();
        heap.make_entry_read_only(globals, name, "_G").unwrap();
        let [values, both, keys] = ["v", "kv", "k"].map(|mode| weak(&mut heap, mode));
        let refused = |shown: &str| Err(Error::ReadOnly(shown.into()));
        for metatable in [None, Some(plain), Some(values), Some(methods)] {
            assert_eq!(
                heap.script_set_metatable(library, metatable),
                refused("the metatable of 'string'")
            );
        }
        assert_eq!(heap.metatable(Value::Table(library)), Ok(Some(methods)));
        for (metatable, expected) in [
            (Some(plain), Ok(())),
            (
                Some(values),
                refused("a metatable with weak values for '_G'"),
            ),
            (Some(both), refused("a metatable with weak values for '_G'")),
            (Some(keys), Ok(())),
            (None, Ok(())),
        ] {
            let before = heap.metatable(Value::Table(globals)).unwrap();
            assert_eq!(heap.script_set_metatable(globals, metatable), expected);
            let held = if expected.is_ok() { metatable } else { before };
            assert_eq!(heap.metatable(Value::Table(globals)), Ok(held));
            // Every other table gets any.
            assert_eq!(heap.script_set_metatable(other, metatable), Ok(()));
        }
        heap.release(Value::Table(plain)).unwrap();
        for table in [globals, other] {
            let stale = heap.script_set_metatable(table, Some(plain));
            assert_eq!(stale, Err(Error::StaleHandle(plain)));
        }
    }

    #[test]
    fn a_table_without_the_entry_to_make_read_only_stays_a_script_s() {
        let mut heap = Heap::with_seed(0);
        let (globals, values) = (table(&mut heap), weak(&mut heap, "v"));
        let [gone, never] = ["gone", "never"].map(|name| string(&mut heap, name));
        for value in [Value::Integer(1), Value::Nil] {
            heap.table_set(globals, gone, value).unwrap();
        }
        for key in [gone, never, Value::Integer(0), Value::Nil] {
            heap.make_entry_read_only(globals, key, "_G").unwrap();
        }
        assert_eq!(heap.script_set_metatable(globals, Some(values)), Ok(()));
        for key in [gone, never] {
            assert_eq!(heap.script_set(globals, key, Value::Integer(2)), Ok(()));
        }
    }

    #[test]
    fn an_entry_that_a_collection_deletes_from_a_weak_table_is_a_script_s() {
        let mut heap = Heap::with_seed(0);
        let (globals, library) = (table(&mut heap), table(&mut heap));
        let name = string(&mut heap, "string");
        heap.table_set(globals, name, Value::Table(library))
            .unwrap();
        heap.make_entry_read_only(globals, name, "_G").unwrap();
        // Only the host can make the values weak, and then nothing keeps the library.
        let values = weak(&mut heap, "v");
        heap.set_metatable(Value::Table(globals), Some(values))
            .unwrap();
        heap.release(Value::Table(library)).unwrap();
        assert_eq!(heap.peek(globals, name), Ok(Value::Nil));
        heap.collect().unwrap();
        assert_eq!(heap.script_set(globals, name, Value::Integer(1)), Ok(()));
        assert_eq!(heap.peek(globals, name), Ok(Value::Integer(1)));
    }

    #[test]
    fn a_table_has_the_name_and_the_settings_of_the_last_call_that_gives_them() {
        let mut heap = Heap::with_seed(0);
        let library = table(&mut heap);
        let [path, config] = ["path", "config"].map(|name| string(&mut heap, name));
        let (one, two) = (Value::Integer(1), Value::Integer(2));
        let refused = |shown: &str| Err(Error::ReadOnly(shown.into()));
        heap.make_read_only(library, "first", &["config"]).unwrap();
        heap.make_read_only(library, "package", &["path"]).unwrap();
        assert_eq!(heap.read_only.len(), 1);
        assert_eq!(heap.script_set(library, path, one), Ok(()));
        assert_eq!(
            heap.script_set(library, config, one),
            refused("'package.config'")
        );
        // A call for one entry changes the name, and leaves the settings as they are.
        heap.make_entry_read_only(library, config, "last").unwrap();
        assert_eq!(heap.script_set(library, path, two), Ok(()));
        assert_eq!(
            heap.script_set(library, config, two),
            refused("'last.config'")
        );
        // A setting that is read-only by itself is one that no script sets.
        heap.make_entry_read_only(library, path, "last").unwrap();
        assert_eq!(heap.script_set(library, path, one), refused("'last.path'"));
        assert_eq!(heap.peek(library, path), Ok(two));
    }

    #[test]
    fn a_table_that_was_freed_is_an_error_and_leaves_a_list_that_is_full() {
        let mut heap = Heap::with_seed(0);
        let (library, name) = (table(&mut heap), string(&mut heap, "upper"));
        heap.make_read_only(library, "string", &[]).unwrap();
        let mut others = Vec::new();
        while others.len() < 10 || heap.read_only.len() < heap.read_only.capacity() {
            let other = table(&mut heap);
            heap.make_read_only(other, "other", &[]).unwrap();
            others.push(other);
        }
        let room = heap.read_only.capacity();
        for other in others {
            heap.release(Value::Table(other)).unwrap();
            let gone = Err(Error::StaleHandle(other));
            assert_eq!(heap.make_read_only(other, "other", &[]), gone);
            assert_eq!(heap.make_entry_read_only(other, name, "other"), gone);
            assert_eq!(heap.script_set(other, name, Value::Nil), gone);
        }
        let (new, never) = (table(&mut heap), table(&mut heap));
        heap.make_read_only(new, "new", &[]).unwrap();
        heap.release(Value::Table(never)).unwrap();
        let gone = Err(Error::StaleHandle(never));
        assert_eq!(heap.make_read_only(never, "never", &[]), gone);
        let listed: Vec<Handle> = heap.read_only.iter().map(|known| known.table).collect();
        assert_eq!(
            (listed, heap.read_only.capacity()),
            (vec![library, new], room)
        );
        // A new table in the place of a freed one has nothing of it.
        let other = table(&mut heap);
        assert_eq!(heap.script_set(other, name, Value::Integer(1)), Ok(()));
        assert_eq!(
            heap.script_set(library, name, Value::Nil),
            Err(Error::ReadOnly("'string.upper'".into()))
        );
    }
}
