//! The conversions of Rust's collections: a `Vec` to and from a list, a `HashSet` to and from a
//! set, and a `HashMap` to and from a table (ADR-0025: lists, tuples, and sets beside tables;
//! ADR-0026). They are a module of their own because each makes or walks a collection in the
//! state's heap, which the conversions of single values never do. A collection converted for a Rust
//! function counts a work unit for each value it holds before it is walked (ADR-0107).
//!
//! Every item crosses alone, after the one before it, so that no list of them all waits in between
//! (ADR-0109: the memory limit bounds the process).

use std::collections::{HashMap, HashSet};
use std::hash::{BuildHasher, Hash};
use std::rc::Rc;

use lunite_vm::{Arenas, Handle, Heap};

use crate::copies::{ITEM, References, copying, reserve};
use crate::error::Fault;
use crate::handle::Ref;
use crate::state::{Access, Shared, State, within};
use crate::value::mismatch;
use crate::{Error, ErrorKind, FromLua, IntoLua, List, Set, Table, Type, TypeInfo, Value};

impl<T: TypeInfo> TypeInfo for Vec<T> {
    /// Returns `list<T>`. A `Vec` converts from a table's sequence too, which the type doesn't
    /// show.
    fn type_info() -> Type {
        Type::List(Box::new(T::type_info()))
    }
}

impl<T: FromLua> FromLua for Vec<T> {
    /// Converts a list, item by item, or a table's values at the keys 0 to `#t - 1`, as a list's
    /// `xs[i]` is the `Vec`'s `v[i]`. Any other value fails, a tuple included.
    fn from_lua<S: State>(value: Value, lua: &mut S) -> Result<Self, Error> {
        copying(lua, |lua| {
            let mut items = Self::new();
            match value {
                Value::List(list) => within(lua, |shared, access| {
                    list.0
                        .handle_in(shared)
                        .and_then(|list| list_items(shared, access, list).map_err(Fault::Vm))
                }),
                Value::Table(table) => within(lua, |shared, access| {
                    table
                        .0
                        .handle_in(shared)
                        .and_then(|table| table_items(shared, access, table).map_err(Fault::Vm))
                }),
                other => mismatch(&other, "Vec"),
            }
            .and_then(|values| {
                reserve(lua, &mut items, values.len()).and_then(|()| {
                    values.each(lua, |item, lua| {
                        T::from_lua(item, lua).map(|item| items.push(item))
                    })
                })
            })
            .map(|()| items)
        })
    }
}

/// Returns the items of the list `list` names.
fn list_items(
    shared: &Rc<Shared>,
    access: &mut dyn Access,
    list: Handle,
) -> Result<References, ErrorKind> {
    let len = access.heap().elements(list).map(<[_]>::len);
    len.and_then(|len| access.spend(len).map(|()| len))
        .and_then(|len| {
            let heap = access.heap();
            let mut items = Vec::new();
            shared
                .copies
                .reserve(heap, &mut items, len, ITEM)
                .and_then(|()| heap.elements(list))
                .map(|found| items.extend_from_slice(found))
                .and_then(|()| items.iter().try_for_each(|&item| heap.increment(item)))
                .map(|()| References::new(shared, items))
        })
}

/// Returns the values of the table `table` names at the keys 0 to `#t - 1`.
fn table_items(
    shared: &Rc<Shared>,
    access: &mut dyn Access,
    table: Handle,
) -> Result<References, ErrorKind> {
    let length = access.heap().table_length(table);
    // A script chooses `#t`: a few keys far apart can put it past any length that a list has.
    length
        .and_then(|length| access.spend_units(length.unsigned_abs()).map(|()| length))
        .and_then(|length| {
            let heap = access.heap();
            if length > i64::from(u32::MAX) {
                // The memory limit checks the whole length before a `usize` of 32 bits cuts it.
                heap.make_room(length.unsigned_abs().saturating_mul(ITEM))?;
            }
            let len = usize::try_from(length).unwrap_or(usize::MAX);
            let mut items = Vec::new();
            let read = shared
                .copies
                .reserve(heap, &mut items, len, ITEM)
                .and_then(|()| {
                    (0..length).try_for_each(|key| {
                        heap.table_get(table, lunite_vm::Value::Integer(key))
                            .map(|item| items.push(item))
                    })
                });
            let items = References::new(shared, items);
            read.map(|()| items)
        })
}

impl<T: IntoLua> IntoLua for Vec<T> {
    /// Returns a new list of the items, in order.
    fn into_lua<S: State>(self, lua: &mut S) -> Result<Value, Error> {
        within(lua, |shared, access| {
            let heap = access.heap();
            heap.create_list(self.len())
                .and_then(|list| Value::from_owned(shared, heap, list))
                .map_err(Fault::Vm)
                .and_then(|list| List::of(list).map_err(Fault::Api))
        })
        .and_then(|list| {
            self.into_iter()
                .try_for_each(|item| {
                    add(lua, &list.0, item, |heap, list, item| {
                        heap.list_append(list, item)
                    })
                })
                .map(|()| Value::List(list))
        })
    }
}

impl<T: TypeInfo, H> TypeInfo for HashSet<T, H> {
    /// Returns `set<T>`.
    fn type_info() -> Type {
        Type::Set(Box::new(T::type_info()))
    }
}

impl<T, H> FromLua for HashSet<T, H>
where
    T: FromLua + Eq + Hash,
    H: BuildHasher + Default,
{
    /// Converts a set, member by member. Any other value fails.
    fn from_lua<S: State>(value: Value, lua: &mut S) -> Result<Self, Error> {
        copying(lua, |lua| {
            let mut members = Self::default();
            match value {
                Value::Set(set) => within(lua, |shared, access| {
                    set.0.handle_in(shared).and_then(|set| {
                        let len = access.heap().set_len(set);
                        len.and_then(|len| access.spend(len).map(|()| len))
                            .and_then(|len| {
                                let heap = access.heap();
                                shared
                                    .copies
                                    .hash_room::<T>(heap, len)
                                    .and_then(|()| {
                                        members.try_reserve(len).map_err(ErrorKind::from)
                                    })
                                    .and_then(|()| {
                                        walk(shared, heap, len, |heap, member| {
                                            heap.set_next(set, member)
                                                .map(|next| next.map(|next| (next, None)))
                                        })
                                    })
                            })
                            .map_err(Fault::Vm)
                    })
                }),
                other => mismatch(&other, "HashSet"),
            }
            .and_then(|values| {
                values.each(lua, |member, lua| {
                    T::from_lua(member, lua).map(|member| {
                        members.insert(member);
                    })
                })
            })
            .map(|()| members)
        })
    }
}

impl<T: IntoLua, H> IntoLua for HashSet<T, H> {
    /// Returns a new set of the members. A Rust `HashSet` visits its members in an order that
    /// changes from one run to the next, and the set's order can follow it.
    fn into_lua<S: State>(self, lua: &mut S) -> Result<Value, Error> {
        within(lua, |shared, access| {
            let heap = access.heap();
            heap.create_set(self.len())
                .and_then(|set| Value::from_owned(shared, heap, set))
                .map_err(Fault::Vm)
                .and_then(|set| Set::of(set).map_err(Fault::Api))
        })
        .and_then(|set| {
            self.into_iter()
                .try_for_each(|member| {
                    add(lua, &set.0, member, |heap, set, member| {
                        heap.set_add(set, member)
                    })
                })
                .map(|()| Value::Set(set))
        })
    }
}

impl<K: TypeInfo, V: TypeInfo, H> TypeInfo for HashMap<K, V, H> {
    /// Returns `{[K]: V}`.
    fn type_info() -> Type {
        Type::Map(Box::new(K::type_info()), Box::new(V::type_info()))
    }
}

impl<K, V, H> FromLua for HashMap<K, V, H>
where
    K: FromLua + Eq + Hash,
    V: FromLua,
    H: BuildHasher + Default,
{
    /// Converts a table, entry by entry. Any other value fails.
    fn from_lua<S: State>(value: Value, lua: &mut S) -> Result<Self, Error> {
        copying(lua, |lua| {
            let mut entries = Self::default();
            match value {
                Value::Table(table) => within(lua, |shared, access| {
                    table.0.handle_in(shared).and_then(|table| {
                        let len = access.heap().table_entries(table);
                        len.and_then(|len| access.spend(len).map(|()| len))
                            .and_then(|len| {
                                let heap = access.heap();
                                shared
                                    .copies
                                    .hash_room::<(K, V)>(heap, len)
                                    .and_then(|()| {
                                        entries.try_reserve(len).map_err(ErrorKind::from)
                                    })
                                    .and_then(|()| {
                                        walk(shared, heap, len.saturating_mul(2), |heap, key| {
                                            heap.table_next(table, key).map(|next| {
                                                next.map(|(key, value)| (key, Some(value)))
                                            })
                                        })
                                    })
                            })
                            .map_err(Fault::Vm)
                    })
                }),
                other => mismatch(&other, "HashMap"),
            }
            .and_then(|values| {
                // Each key comes right before its value.
                let mut waiting = None;
                values.each(lua, |value, lua| match waiting.take() {
                    None => K::from_lua(value, lua).map(|key| waiting = Some(key)),
                    Some(key) => V::from_lua(value, lua).map(|value| {
                        entries.insert(key, value);
                    }),
                })
            })
            .map(|()| entries)
        })
    }
}

impl<K: IntoLua, V: IntoLua, H> IntoLua for HashMap<K, V, H> {
    /// Returns a new table of the entries. A Rust `HashMap` visits its entries in an order that
    /// changes from one run to the next, and the table's order can follow it.
    fn into_lua<S: State>(self, lua: &mut S) -> Result<Value, Error> {
        within(lua, |shared, access| {
            let heap = access.heap();
            heap.create_table(0, self.len())
                .and_then(|table| Value::from_owned(shared, heap, table))
                .map_err(Fault::Vm)
                .and_then(|table| Table::of(table).map_err(Fault::Api))
        })
        .and_then(|table| {
            self.into_iter()
                .try_for_each(|(key, value)| table.raw_set(lua, key, value))
                .map(|()| Value::Table(table))
        })
    }
}

/// Converts `item` into a value of `lua`'s state, and adds it to `collection` with `add`, which
/// counts its own reference to it.
fn add<S: State, T: IntoLua>(
    lua: &mut S,
    collection: &Ref,
    item: T,
    add: impl FnOnce(&mut Heap, Handle, lunite_vm::Value) -> Result<(), ErrorKind>,
) -> Result<(), Error> {
    item.into_lua(lua).and_then(|item| {
        within(lua, |shared, access| {
            let heap = access.heap();
            collection.handle_in(shared).and_then(|collection| {
                item.to_counted(shared, heap).and_then(|item| {
                    let added = add(heap, collection, item);
                    heap.release(item).and(added).map_err(Fault::Vm)
                })
            })
        })
    })
}

/// Returns the `len` values that a walk finds, which `step` takes from `nil` until it returns
/// `None`, as `next` walks a table or a set. Each step gives one or two counted references, whose
/// first is where the next step starts.
fn walk(
    shared: &Rc<Shared>,
    heap: &mut Heap,
    len: usize,
    mut step: impl FnMut(
        &mut Heap,
        lunite_vm::Value,
    ) -> Result<Option<(lunite_vm::Value, Option<lunite_vm::Value>)>, ErrorKind>,
) -> Result<References, ErrorKind> {
    let mut found = Vec::new();
    shared
        .copies
        .reserve(heap, &mut found, len, ITEM)
        .and_then(|()| {
            let mut next = step(heap, lunite_vm::Value::Nil);
            while let Ok(Some((first, second))) = next {
                found.push(first);
                found.extend(second);
                next = step(heap, first);
            }
            let found = References::new(shared, found);
            next.map(|_| found)
        })
}
