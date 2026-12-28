//! Tests of the modules of script crates that `require` finds through a `Resolver` of the host's
//! own, apart from the module graph that the `lunite` crate gives it: what the resolver is asked,
//! what each of its answers makes `require` do, with `package` and without it, the cache each
//! module loads into, and the names of the host's modules that `host_modules` lists.

use std::cell::RefCell;
use std::num::NonZeroU32;
use std::rc::Rc;

use lunite_stdlib::{
    CrateModule, FileAccess, Resolver, Unresolved, add_module, add_source_module, host_modules,
    open_base, open_debug, open_package, open_require, set_resolver,
};
use lunite_vm::{Error, Hint, Limits, Owner, Value, Vm};

/// Returns the owner that `number` stands for.
fn owner(number: u32) -> Owner {
    Owner(NonZeroU32::new(number).expect("an owner's number isn't 0"))
}

/// A resolver that answers from a list, and keeps what it was asked.
#[derive(Debug, Default)]
struct Listed {
    /// Each name with its answer.
    answers: Vec<(&'static str, Result<CrateModule<'static>, Unresolved>)>,
    /// The number of the owner and the name of each question.
    asked: RefCell<Vec<(Option<u32>, Vec<u8>)>>,
}

impl Resolver for Listed {
    fn resolve(&self, from: Option<Owner>, name: &[u8]) -> Result<CrateModule<'_>, Unresolved> {
        self.asked
            .borrow_mut()
            .push((from.map(|from| from.0.get()), name.to_vec()));
        self.answers
            .iter()
            .find(|(listed, _)| listed.as_bytes() == name)
            .map_or(Err(Unresolved::NoCrate { hint: None }), |(_, answer)| {
                answer.clone()
            })
    }
}

/// The module `name` of the crate `package`, whose owner has the number `number`.
fn module(
    number: u32,
    package: &'static str,
    name: &'static str,
    source: &'static str,
) -> Result<CrateModule<'static>, Unresolved> {
    Ok(CrateModule {
        owner: owner(number),
        package,
        name,
        source: source.as_bytes(),
    })
}

/// Returns a new state with the base library and a `require` with `package` or without it, which
/// asks the resolver of `answers`, and that resolver.
fn state(
    package: bool,
    answers: Vec<(&'static str, Result<CrateModule<'static>, Unresolved>)>,
) -> (Vm, Rc<Listed>) {
    let mut vm = Vm::with_seed(1).expect("a state");
    open_base(&mut vm).expect("the base library opens");
    if package {
        open_package(&mut vm, Rc::new(FileAccess::NoFiles)).expect("the package library opens");
    } else {
        open_require(&mut vm).expect("`require` opens");
    }
    let resolver = Rc::new(Listed {
        answers,
        asked: RefCell::default(),
    });
    set_resolver(&mut vm, Rc::clone(&resolver) as Rc<dyn Resolver>).expect("the resolver is set");
    (vm, resolver)
}

/// Returns the text of each value that a call in `vm` returned, or of the error that stopped it.
fn texts(vm: &Vm, results: Result<Vec<Value>, Error>) -> Result<Vec<String>, String> {
    let text = |error: &Error| String::from_utf8_lossy(&vm.heap().error_text(error)).into_owned();
    results.map_err(|error| text(&error)).map(|results| {
        results
            .into_iter()
            .map(|value| match value {
                Value::Nil | Value::Boolean(_) => format!("{value:?}"),
                value => text(&Error::Value(value)),
            })
            .collect()
    })
}

/// Runs `source` in `vm`, and returns its [`texts`].
fn run(vm: &mut Vm, source: &str) -> Result<Vec<String>, String> {
    let chunk = vm
        .load_text(source.as_bytes(), b"=test", None)
        .expect("the source compiles");
    let results = vm.call(chunk, &[]);
    texts(vm, results)
}

/// Returns the texts `texts` as [`run`] returns the results of a chunk.
fn gives(texts: &[&str]) -> Result<Vec<String>, String> {
    Ok(texts.iter().map(ToString::to_string).collect())
}

#[test]
fn the_resolver_is_asked_for_the_code_that_calls_require() {
    let (mut vm, resolver) = state(
        false,
        vec![
            ("a", module(1, "a", "", "return require('b.c')")),
            ("b.c", module(2, "b", "c", "return pcall(require, 'd')")),
        ],
    );
    assert_eq!(
        run(&mut vm, "return (require('a'))"),
        gives(&["Boolean(false)"])
    );
    // It gets the name up to its first zero byte, and any bytes before it.
    assert_eq!(
        run(&mut vm, "return pcall(require, '\\xff.x\\0.y')"),
        gives(&["Boolean(false)", "module '\u{fffd}.x' not found"])
    );
    assert_eq!(
        *resolver.asked.borrow(),
        [
            (None, b"a".to_vec()),
            (Some(1), b"b.c".to_vec()),
            (Some(2), b"d".to_vec()),
            (None, b"\xff.x".to_vec()),
        ]
    );
}

#[test]
fn a_module_loads_once_for_its_owner_and_its_name() {
    let (mut vm, _) = state(
        false,
        vec![
            ("one", module(1, "x", "m", "return {...}")),
            ("same", module(1, "x", "m", "return 'never run'")),
            ("other", module(2, "x", "m", "return {...}")),
            // The number and the name can't run together.
            ("root", module(11, "x", "", "return {...}")),
            ("name", module(1, "x", "1", "return {...}")),
        ],
    );
    let loaded = run(
        &mut vm,
        "local one, from = require('one')
        local other = require('other')
        local root, name = require('root'), require('name')
        return one[0], one[1], from, rawequal(one, require('same')), rawequal(one, other),
            other[0], root[0], name[0], select('#', require('one'))",
    );
    assert_eq!(
        loaded,
        gives(&[
            "x.m",
            ":crate:",
            ":crate:",
            "Boolean(true)",
            "Boolean(false)",
            "x.m",
            "x",
            "x.1",
            "1"
        ])
    );
}

#[test]
fn an_answer_without_a_crate_goes_on_to_package_for_code_outside_every_crate_alone() {
    let hint = || Some("a hint".to_owned());
    let answers = || {
        vec![
            ("a", module(1, "a", "", "return pcall(require, 'loose')")),
            ("loose", Err(Unresolved::NoCrate { hint: hint() })),
            ("b.x", Err(Unresolved::NoModule { hint: hint() })),
            (
                "b.y",
                Err(Unresolved::Refused {
                    message: "not for you".to_owned(),
                }),
            ),
        ]
    };
    let (mut vm, _) = state(true, answers());
    let set = "for name in ['loose', 'a', 'b.x', 'b.y'] do package.loaded[name] = 'package' end";
    assert_eq!(run(&mut vm, set), gives(&[]));
    // The list of a state's modules holds no crate's, and hides none.
    assert_eq!(
        run(
            &mut vm,
            "return require('loose'), (require('a')), package.loaded.a, \
             select(1, pcall(require, 'b.x')), select(1, pcall(require, 'b.y'))"
        ),
        gives(&[
            "package",
            "Boolean(false)",
            "package",
            "module 'b.x' not found",
            "not for you"
        ])
    );
    // Without `package`, the search ends at the crates.
    let (mut vm, _) = state(false, answers());
    assert_eq!(
        run(&mut vm, "return require('loose')"),
        Err("test:1: module 'loose' not found".to_owned())
    );
    assert_eq!(
        run(&mut vm, "return require('b.y')"),
        Err("test:1: not for you".to_owned())
    );
}

/// Returns the hint of the error that `require(name)` raises in `vm`, and the error's kind.
fn hint(vm: &mut Vm, name: &str) -> (Option<Hint>, Error) {
    let source = format!("require('{name}')");
    let chunk = vm
        .load_text(source.as_bytes(), b"=test", None)
        .expect("the source compiles");
    let error = vm.call(chunk, &[]).expect_err("no module has the name");
    let kind = error.kind().clone();
    let runtime = error.as_runtime().expect("a runtime error");
    (runtime.hint.clone(), kind)
}

#[test]
fn a_module_not_found_has_the_resolvers_hint_unless_a_hosts_module_is_close() {
    let answers = vec![
        (
            "util",
            Err(Unresolved::NoCrate {
                hint: Some("add the crate".to_owned()),
            }),
        ),
        (
            "json.x",
            Err(Unresolved::NoModule {
                hint: Some("no such module".to_owned()),
            }),
        ),
    ];
    let (mut vm, _) = state(false, answers);
    let not_found = |name: &str| Error::ModuleNotFound {
        name: Box::from(name.as_bytes()),
        tried: None,
    };
    let text = |text: &str| Some(Hint::Text(text.into()));
    assert_eq!(
        hint(&mut vm, "util"),
        (text("add the crate"), not_found("util"))
    );
    assert_eq!(
        hint(&mut vm, "json.x"),
        (text("no such module"), not_found("json.x"))
    );
    assert_eq!(hint(&mut vm, "nothing"), (None, not_found("nothing")));
    add_module(&mut vm, b"utils", Value::Integer(1)).expect("a module");
    assert_eq!(
        hint(&mut vm, "util").0,
        Some(Hint::DidYouMean("utils".into()))
    );
}

#[test]
fn a_second_resolver_takes_the_first_ones_place_beside_the_modules_it_loaded() {
    let (mut vm, first) = state(false, vec![("a", module(1, "a", "", "return 'first'"))]);
    assert_eq!(run(&mut vm, "return (require('a'))"), gives(&["first"]));
    let second = Listed {
        answers: vec![
            ("a", module(1, "a", "", "return 'second'")),
            ("b", module(2, "b", "", "return 'second'")),
        ],
        asked: RefCell::default(),
    };
    set_resolver(&mut vm, Rc::new(second)).expect("the resolver is set");
    assert_eq!(
        run(&mut vm, "return (require('a')), (require('b'))"),
        gives(&["first", "second"])
    );
    assert_eq!(first.asked.borrow().len(), 1);
}

#[test]
fn a_module_that_the_collector_visits_stays_loaded() {
    let (mut vm, _) = state(
        false,
        vec![(
            "a",
            module(
                1,
                "a",
                "",
                "local t = {} t.itself = t t.text = 'kept' return t",
            ),
        )],
    );
    assert_eq!(run(&mut vm, "require('a')"), gives(&[]));
    assert_eq!(
        run(&mut vm, "collectgarbage() return require('a').itself.text"),
        gives(&["kept"])
    );
}

#[test]
fn a_resolver_that_passes_the_memory_limit_isnt_set() {
    let mut vm = Vm::with_seed(1).expect("a state");
    open_base(&mut vm).expect("the base library opens");
    open_require(&mut vm).expect("`require` opens");
    vm.heap_mut().set_limits(Limits::none().memory(1));
    let resolver = Listed {
        answers: vec![("a", module(1, "a", "", "return 1"))],
        asked: RefCell::default(),
    };
    let refused = set_resolver(&mut vm, Rc::new(resolver));
    assert_eq!(refused, Err(Error::MemoryLimit { limit: 1 }));
    vm.heap_mut().set_limits(Limits::none());
    // Nothing was set, so the name is one that nobody answers.
    assert_eq!(
        run(&mut vm, "return pcall(require, 'a')"),
        gives(&["Boolean(false)", "module 'a' not found"])
    );
}

/// Calls `require(name)` in a new state of `answers`, or in one without a resolver for `None`,
/// under each memory limit from the bytes the state holds upward, until one is enough, and returns
/// how many weren't. Each of those stops the call with the limit's error, and once the limit is
/// gone, the same state gives `expected`, so a refused allocation leaves nothing half done.
fn refusals(
    answers: Option<&[(&'static str, Result<CrateModule<'static>, Unresolved>)]>,
    name: &str,
    expected: &Result<Vec<String>, String>,
) -> usize {
    let source = format!("return (require('{name}'))");
    // Steps of one byte miss no allocation: the registry's names that `require` looks up one after
    // another differ in length by as little.
    for step in 0..10_000 {
        let mut vm = Vm::with_seed(1).expect("a state");
        open_base(&mut vm).expect("the base library opens");
        open_require(&mut vm).expect("`require` opens");
        if let Some(answers) = answers {
            let resolver = Listed {
                answers: answers.to_vec(),
                asked: RefCell::default(),
            };
            set_resolver(&mut vm, Rc::new(resolver)).expect("the resolver is set");
        }
        let chunk = vm
            .load_text(source.as_bytes(), b"=test", None)
            .expect("the source compiles");
        // A collection at the limit then has nothing left to free.
        vm.collect().expect("a collection");
        let limit = vm.heap().bytes() + u64::try_from(step).expect("a small number");
        vm.heap_mut().set_limits(Limits::none().memory(limit));
        let results = vm.call(chunk, &[]);
        vm.heap_mut().set_limits(Limits::none());
        if results != Err(Error::MemoryLimit { limit }) {
            assert_eq!(texts(&vm, results), *expected, "{limit}");
            return step;
        }
        assert_eq!(run(&mut vm, &source), *expected, "{limit}");
    }
    panic!("`require('{name}')` never had enough memory");
}

#[test]
fn a_require_that_the_memory_limit_stops_leaves_nothing_half_done() {
    let answers = [("a", module(1, "a", "", "return 'loaded'"))];
    assert!(refusals(Some(&answers), "a", &gives(&["loaded"])) > 1);
    // The search itself takes memory, even in a state that has no script crates.
    let not_found = Err("test:1: module 'a' not found".to_owned());
    assert!(refusals(None, "a", &not_found) > 1);
}

#[test]
fn host_modules_are_listed_in_byte_order_loaded_or_not() {
    let mut vm = Vm::with_seed(1).expect("a state");
    open_base(&mut vm).expect("the base library opens");
    open_require(&mut vm).expect("`require` opens");
    assert_eq!(host_modules(&mut vm), Ok(Vec::new()));
    for name in [&b"zeta"[..], b"alpha.b", b"\xff", b"Alpha"] {
        add_source_module(&mut vm, name, b"return {}").expect("a module");
    }
    add_module(&mut vm, b"alpha", Value::Nil).expect("a module");
    let names = [&b"Alpha"[..], b"alpha", b"alpha.b", b"zeta", b"\xff"].map(<[u8]>::to_vec);
    assert_eq!(host_modules(&mut vm), Ok(names.to_vec()));
    let before = vm.heap().bytes();
    assert_eq!(host_modules(&mut vm), Ok(names.to_vec()));
    assert_eq!(vm.heap().bytes(), before);
    assert_eq!(run(&mut vm, "require('zeta')"), gives(&[]));
    assert_eq!(host_modules(&mut vm), Ok(names.to_vec()));
}

#[test]
fn host_modules_leaves_out_a_key_that_is_not_a_name() {
    let mut vm = Vm::with_seed(1).expect("a state");
    open_base(&mut vm).expect("the base library opens");
    open_debug(&mut vm).expect("the debug library opens");
    add_module(&mut vm, b"answer", Value::Integer(42)).expect("a module");
    // Only a script that the host gives the `debug` library reaches the table of its modules.
    let changed = run(&mut vm, "debug.getregistry()._HOST_MODULES[1] = 'one'");
    assert_eq!(changed, gives(&[]));
    let before = vm.heap().bytes();
    assert_eq!(host_modules(&mut vm), Ok(vec![b"answer".to_vec()]));
    assert_eq!(vm.heap().bytes(), before);
}
