//! The script crates that a host installs in a state with `Lua::add_packages` (ADR-0081: packages
//! are Rust crates that hold Lunite modules). `require` follows the module graph from the crate
//! whose code calls it: a crate's modules find the crate's own modules, its dependencies' root and
//! exported ones, and the host's modules, and nothing else, and any other code finds what the
//! crates given to the graph export, before the modules of `package`. Each module runs once per
//! state for each version of its crate, in a cache that no script reaches, and a host's module
//! that would hide a crate is refused. A module reads as a host's source module does, under the
//! source length, the instruction limit, and the memory limit. `Lua::add_packages_for_tests` gives
//! the code outside every crate what a script in one crate's `tests/` finds.

use std::error::Error as _;

use lunite::{
    Error, ErrorKind, Function, GraphError, Libraries, Limit, Limits, Lua, ModuleGraph, NameError,
    Options, PackageId, Poll, RuntimeError, Table, Value,
};
use lunite_package::{Dependency, Module, Package};

/// The hash seed of every state here, so that runs repeat.
const SEED: u64 = 5;

/// The first version of `json`. Its modules count their loads in the global `loads`.
static JSON_1: Package = Package::new(
    "json",
    "1.4.0",
    &[
        Module::exported(
            "",
            b"global loads loads = loads + 1
            return {version = 1, lexer = require('json.lexer'), stream = require('json.stream')}",
        ),
        Module::private(
            "lexer",
            b"global loads loads = loads + 1 return {version = 1}",
        ),
        Module::exported(
            "stream",
            b"global loads loads = loads + 1 return {lexer = require('json.lexer')}",
        ),
    ],
    &[],
);

/// A version of `json` that isn't compatible with [`JSON_1`].
static JSON_2: Package = Package::new(
    "json",
    "2.0.0",
    &[
        Module::exported(
            "",
            b"global loads loads = loads + 1
            return {version = 2, lexer = require('json.lexer')}",
        ),
        Module::private(
            "lexer",
            b"global loads loads = loads + 1 return {version = 2}",
        ),
    ],
    &[],
);

/// A crate that depends on the first version of `json`.
static UTIL: Package = Package::new(
    "util",
    "0.2.0",
    &[
        Module::exported("", b"return {json = require('json')}"),
        // Runs the function it gets, so that a call comes from this crate's code.
        Module::exported(
            "run",
            b"return function(f, ...) local result = f(...) return result end",
        ),
        // Requires what it is asked to, for its caller.
        Module::exported("load", b"return function(name) return require(name) end"),
    ],
    &[Dependency::new("json", &JSON_1)],
);

/// The crate a host uses: it depends on `util`, and on the second version of `json`.
static GAME: Package = Package::new(
    "game",
    "0.3.1",
    &[
        Module::exported(
            "",
            b"return {json = require('json'), util = require('util')}",
        ),
        // Gives `require`'s results or its error, called from this crate's code.
        Module::exported(
            "try",
            b"return function(name) return pcall(require, name) end",
        ),
        // Runs a chunk of source text as this crate's code.
        Module::exported("eval", b"return function(source) return load(source)() end"),
        Module::private("rules", b"return {name = ..., from = select(1, ...)}"),
    ],
    &[
        Dependency::new("json", &JSON_2),
        Dependency::new("util", &UTIL),
    ],
);

/// Returns a new state with `libraries`, where the crates of `packages` are installed and the
/// global `loads` is 0.
fn with_libraries(libraries: Libraries, packages: &[&'static Package]) -> Lua {
    let options = Options::default().hash_seed(SEED).libraries(libraries);
    let mut lua = Lua::new(options).expect("a state");
    lua.globals()
        .and_then(|globals| globals.raw_set(&mut lua, "loads", 0))
        .expect("a store");
    lua.add_packages(ModuleGraph::of(packages).expect("a graph"))
        .expect("the crates are installed");
    lua
}

/// Returns a new state with the libraries every state has, where the crates of `packages` are
/// installed.
fn state(packages: &[&'static Package]) -> Lua {
    with_libraries(Libraries::SAFE, packages)
}

/// Returns a new state with `package`, whose loader opens no file, where the crates of `packages`
/// are installed.
fn with_package(packages: &[&'static Package]) -> Lua {
    with_libraries(Libraries::SAFE | Libraries::PACKAGE, packages)
}

/// Returns the runtime error that running `source`, as the chunk `=main`, raises in `lua`.
fn raised(lua: &mut Lua, source: &str) -> RuntimeError {
    match lua.load(source).name("=main").exec() {
        Err(Error::Runtime(error)) => *error,
        other => panic!("expected a runtime error, got {other:?}"),
    }
}

/// Checks that `require(name)` in the code of `game` raises `message`, which `pcall` catches there.
#[track_caller]
fn game_cannot(lua: &mut Lua, name: &str, message: &str) {
    let source = format!("return require('game.try')('{name}')");
    assert_eq!(
        lua.load(&source).eval(),
        Ok((false, message.to_owned())),
        "{name}"
    );
}

/// Checks that a state refuses `graph` or a module with `error`, whose text is `message` and whose
/// hint is `hint`.
#[track_caller]
fn refused(result: Result<(), Error>, error: NameError, message: &str, hint: &str) {
    let expected = GraphError::Name(error);
    assert_eq!(expected.hint(), Some(hint));
    let got = result.expect_err("the name is refused");
    assert_eq!(got.to_string(), message);
    assert_eq!(got, Error::Packages(Box::new(expected)));
}

/// Returns a crate named `name` that holds `modules` and depends on nothing.
fn package(name: &'static str, modules: Vec<Module>) -> &'static Package {
    Box::leak(Box::new(Package::new(name, "0.1.0", modules.leak(), &[])))
}

/// Checks that each version of `json` loads for the crate that depends on it.
#[test]
fn incompatible_versions_of_a_crate_load_side_by_side() {
    let mut lua = state(&[&GAME]);
    assert_eq!(
        lua.load(
            "local game = require('game')
            local new, old = game.json, game.util.json
            return new.version, new.lexer.version, old.version, old.lexer.version"
        )
        .eval(),
        Ok((2, 2, 1, 1))
    );
}

#[test]
fn a_module_loads_once_per_state_for_each_version_of_its_crate() {
    let mut lua = state(&[&GAME, &UTIL]);
    // `json` 1.4.0 has three modules, and `json` 2.0.0 two.
    assert_eq!(
        lua.load(
            "local game, util = require('game'), require('util')
            return rawequal(game.util, util), rawequal(game, require('game')),
                rawequal(util.json.lexer, util.json.stream.lexer),
                rawequal(util.json, require('util.load')('json')),
                rawequal(util.json.stream, require('util.load')('json.stream')), loads"
        )
        .eval(),
        Ok((true, true, true, true, true, 5))
    );
    assert_eq!(
        lua.load("local json = require('game').json return json.version, loads")
            .eval(),
        Ok((2, 5))
    );
}

#[test]
fn a_crates_code_requires_its_own_modules_its_dependencies_and_the_hosts_modules_alone() {
    let mut lua = state(&[&GAME, &UTIL]);
    lua.add_module("engine", "the host's").expect("a module");
    assert_eq!(
        lua.load(
            "local try = require('game.try')
            local names = ['game', 'game.rules', 'json', 'util', 'util.run', 'engine']
            local found = 0
            for name in names do
                if try(name) then found = found + 1 end
            end
            return found, select(1, try('engine'))"
        )
        .eval(),
        Ok((6, "the host's".to_owned()))
    );
    // A private module of a dependency, one a dependency lacks, a dependency's own dependency by a
    // name the crate doesn't use, a library, and a name that names nothing.
    let private = "module 'json.lexer' is private to crate 'json'";
    game_cannot(&mut lua, "json.lexer", private);
    for name in [
        "json.stream",
        "json.",
        "game.nothing",
        "nothing",
        "string",
        "package",
        "_G",
        "",
        ".",
        ".json",
        "game.rules.",
    ] {
        game_cannot(&mut lua, name, &format!("module '{name}' not found"));
    }
}

#[test]
fn a_crates_code_reaches_none_of_packages_modules() {
    let mut lua = with_package(&[&GAME]);
    lua.load(
        "package.loaded.stray = 'loaded'
        package.loaded['game.stray'] = 'loaded'
        package.preload.lazy = function() return 'preloaded' end
        package.searchers[2] = function() return function() return 'searched' end end",
    )
    .exec()
    .expect("the searchers are set");
    // Code outside every crate finds each one.
    assert_eq!(
        lua.load("return require('stray'), require('string') == string, require('other')")
            .eval(),
        Ok(("loaded".to_owned(), true, "searched".to_owned()))
    );
    for name in ["stray", "game.stray", "lazy", "other", "string", "package"] {
        game_cannot(&mut lua, name, &format!("module '{name}' not found"));
    }
}

#[test]
fn writes_to_package_loaded_change_no_crates_module() {
    let mut lua = with_package(&[&GAME, &UTIL]);
    // Before anything loads, and after everything has.
    let source = "for name in ['game', 'json', 'json.lexer', 'util', 'util.run', 'game.rules'] do
            package.loaded[name] = 'replaced'
            package.preload[name] = function() return 'replaced' end
        end
        local game = require('game')
        return game.json.version, game.util.json.version, rawequal(game.util, require('util')),
            type(require('util.run')), type(require('game.try')('game.rules'))";
    let kept = Ok((2, 1, true, "function".to_owned(), "boolean".to_owned()));
    assert_eq!(lua.load(source).eval(), kept);
    assert_eq!(lua.load(source).eval(), kept);
    assert_eq!(
        lua.load(
            "for name in ['game', 'json', 'util'] do package.loaded[name] = nil end
            return rawequal(require('game').util, require('util')), package.loaded.util, loads"
        )
        .eval(),
        Ok((true, Value::Nil, 5))
    );
}

#[test]
fn code_outside_every_crate_requires_what_the_given_crates_export() {
    let mut lua = state(&[&GAME]);
    assert_eq!(
        lua.load("return require('game').json.version, type(require('game.try'))")
            .eval(),
        Ok((2, "function".to_owned()))
    );
    let private = raised(&mut lua, "require('game.rules')");
    assert_eq!(
        private.message,
        b"main:1: module 'game.rules' is private to crate 'game'"
    );
    assert_eq!((private.kind(), private.hint.as_deref()), (None, None));
    // The crates that `game` depends on weren't given to the graph.
    for name in ["util", "util.run", "json"] {
        let missing = raised(&mut lua, &format!("require('{name}')"));
        assert_eq!(
            missing.message,
            format!("main:1: module '{name}' not found").as_bytes()
        );
    }
}

#[test]
fn a_hosts_module_comes_before_a_crates_and_a_crates_before_packages() {
    let mut lua = with_package(&[&GAME]);
    lua.add_module("engine", "the host's").expect("a module");
    lua.load(
        "package.loaded.engine = 'package'
        package.loaded.game = 'package'
        package.loaded['game.missing'] = 'package'
        package.loaded.json = 'package'",
    )
    .exec()
    .expect("the modules are set");
    assert_eq!(
        lua.load("return require('engine'), type(require('game')), require('json')")
            .eval(),
        Ok((
            "the host's".to_owned(),
            "table".to_owned(),
            "package".to_owned()
        ))
    );
    // A crate's name covers every module under it, so none of `package`'s stands in for one.
    let missing = raised(&mut lua, "require('game.missing')");
    assert_eq!(missing.message, b"main:1: module 'game.missing' not found");
}

#[test]
fn a_module_not_found_has_its_kind_and_a_hint_that_names_the_manifest() {
    let mut lua = state(&[&GAME]);
    let not_found = |name: &str| ErrorKind::ModuleNotFound {
        name: Box::from(name.as_bytes()),
        tried: None,
    };
    let unknown = raised(&mut lua, "require('util')");
    assert_eq!(unknown.kind(), Some(&not_found("util")));
    assert_eq!(
        unknown.hint.as_deref(),
        Some("add the script crate `util` to the host's `Cargo.toml` and to its module graph")
    );
    let lacked = raised(&mut lua, "require('game.rulse')");
    assert_eq!(lacked.kind(), Some(&not_found("game.rulse")));
    assert_eq!(
        lacked.hint.as_deref(),
        Some("the crate `game` has no module `rulse`")
    );
    // In a crate's code, the hint names the crate's own manifest.
    let undeclared = raised(
        &mut lua,
        "require('game.eval')('local x = require(\"toml\") return x')",
    );
    assert_eq!(undeclared.kind(), Some(&not_found("toml")));
    assert_eq!(
        undeclared.hint.as_deref(),
        Some("add the script crate `toml` to `[dependencies]` in the `Cargo.toml` of `game`")
    );
    // The host's closest module is the likelier fix.
    lua.add_module("utils", 1).expect("a module");
    let misspelled = raised(&mut lua, "require('util')");
    assert_eq!(misspelled.hint.as_deref(), Some("did you mean `utils`?"));
}

#[test]
fn a_module_not_found_beside_package_says_what_the_searchers_tried() {
    let mut lua = with_package(&[&GAME]);
    let missing = raised(&mut lua, "require('util')");
    let tried = "\n\tno field package.preload['util']\n\tno file './util.lit'\n\t\
                 no file './util/init.lit'";
    assert_eq!(
        String::from_utf8_lossy(&missing.message),
        format!("main:1: module 'util' not found:{tried}")
    );
    assert_eq!(
        missing.kind(),
        Some(&ErrorKind::ModuleNotFound {
            name: Box::from(&b"util"[..]),
            tried: Some(Box::from(tried.as_bytes())),
        })
    );
    assert_eq!(
        missing.hint.as_deref(),
        Some("add the script crate `util` to the host's `Cargo.toml` and to its module graph")
    );
}

#[test]
fn a_name_that_is_not_utf_8_names_no_module() {
    let mut lua = state(&[&GAME]);
    let missing = raised(&mut lua, "require('game.\\xff')");
    let Value::String(text) = &missing.value else {
        panic!("expected a string, got {:?}", missing.value);
    };
    // The kind's text shows the byte as U+FFFD, as other kinds do.
    assert_eq!(
        text.as_slice(),
        "main:1: module 'game.\u{fffd}' not found".as_bytes()
    );
    assert_eq!(
        lua.load("return pcall(require, 'game.\\xff')").eval(),
        Ok((
            Value::Boolean(false),
            Value::String(b"module 'game.\xff' not found".to_vec())
        ))
    );
    // `require` reads a name up to its first zero byte.
    assert_eq!(
        lua.load("return type(require('game\\0.rules'))").eval(),
        Ok("table".to_owned())
    );
}

#[test]
fn require_acts_for_the_crate_whose_code_calls_it_through_native_functions() {
    let mut lua = state(&[&GAME]);
    // Each gives the private module `game.rules` to the code of `game`, and its refusal to any
    // other code.
    for source in [
        // A call, a tail call, and calls that `pcall` and `xpcall` make.
        "local rules = require('game.rules') return rules",
        "return require('game.rules')",
        "return select(1, pcall(require, 'game.rules'))",
        "return select(2, pcall(pcall, require, 'game.rules'))",
        "return select(1, xpcall(require, tostring, 'game.rules'))",
        // A coroutine whose body is a function of the code, and ones that run no Lua function.
        "return select(1, coroutine.resume(coroutine.create(function()
             local rules = require('game.rules') return rules
         end)))",
        "return select(1, coroutine.resume(coroutine.create(require), 'game.rules'))",
        "return select(2, coroutine.resume(coroutine.create(pcall), require, 'game.rules'))",
        "return select(1, pcall(coroutine.wrap(coroutine.wrap(require)), 'game.rules'))",
        // A metamethod, and code that `load` makes, with a function in it.
        "return select(1, pcall(function()
             return setmetatable({}, {__index = function(_, name) return require(name) end})\
                 ['game.rules']
         end))",
        "return select(1, pcall(load('return require(\"game.rules\")')))",
        "return select(1, pcall(load('return function() return require(\"game.rules\") end')()))",
        // An error of a call that `pcall` caught leaves the caller as it was.
        "pcall(error) return select(1, pcall(require, 'game.rules'))",
    ] {
        let run: Function = lua
            .load("return require('game.eval')")
            .eval()
            .expect("the module");
        let rules: Table = run.call(&mut lua, source).expect(source);
        assert_eq!(
            rules.raw_get(&mut lua, "name"),
            Ok("game.rules".to_owned()),
            "{source}"
        );
        let refusal = match lua.load(source).name("=main").eval() {
            Ok(Value::String(message)) => String::from_utf8(message).expect("a message"),
            Err(error) => error.to_string(),
            other => panic!("{source}: {other:?}"),
        };
        assert!(
            refusal.ends_with("module 'game.rules' is private to crate 'game'"),
            "{source}: {refusal}"
        );
    }
}

#[test]
fn a_function_keeps_its_crate_wherever_it_is_called_from() {
    let mut lua = state(&[&GAME, &UTIL]);
    // `util.load` requires for its caller: `json` is the version that `util` depends on.
    assert_eq!(
        lua.load("return require('util.load')('json').version")
            .eval(),
        Ok(1)
    );
    // `util.run` calls a function of `game`, and then one of the host's chunk.
    assert_eq!(
        lua.load(
            "local run = require('util.run')
            local ok, json = run(require('game.try'), 'json')
            local eval = require('game.eval')
            local new = run(eval, 'return require(\"json\").version')
            local mine = run(function() return pcall(require, 'json') end)
            return new, mine"
        )
        .eval(),
        Ok((2, false))
    );
    // `require` itself, given to `util.run`, is called by the code of `util`.
    assert_eq!(
        lua.load("return require('util.run')(require, 'json').version")
            .eval(),
        Ok(1)
    );
    // A handle that the host keeps and calls.
    let require: Function = lua
        .load("return require('util.load')")
        .eval()
        .expect("a function");
    let json: Table = require.call(&mut lua, "json").expect("the module");
    assert_eq!(json.raw_get(&mut lua, "version"), Ok(1));
}

#[test]
fn a_rust_function_that_a_crates_code_calls_requires_for_the_crate() {
    let mut lua = state(&[&GAME]);
    let require: Function = lua.load("return require").eval().expect("a function");
    let ask = require.clone();
    let through = lua
        .create_function(move |context, name: String| ask.call::<_, _, Table>(context, name))
        .expect("a function");
    lua.globals()
        .and_then(|globals| globals.raw_set(&mut lua, "through", through))
        .expect("a store");
    assert_eq!(
        lua.load("return require('game.eval')('return through(\"game.rules\").name')")
            .eval(),
        Ok("game.rules".to_owned())
    );
    // The message has no line, since a Rust function called `require`.
    let outside = raised(&mut lua, "through('game.rules')");
    assert_eq!(
        outside.message,
        b"module 'game.rules' is private to crate 'game'"
    );
    // The host's own call comes from no code at all.
    let called = require.call::<_, _, Value>(&mut lua, "game.rules");
    assert_eq!(
        called.expect_err("the module is private").to_string(),
        "module 'game.rules' is private to crate 'game'"
    );
}

#[test]
fn a_finalizer_of_a_crates_code_requires_for_the_crate() {
    let mut lua = state(&[&GAME]);
    assert_eq!(
        lua.load(
            "global seen
            local eval = require('game.eval')
            eval('global seen setmetatable({}, {__gc = function() \
                  seen = require(\"game.rules\").name end})')
            return seen"
        )
        .eval(),
        Ok("game.rules".to_owned())
    );
}

#[test]
fn a_task_of_a_crates_code_requires_for_the_crate_after_it_yields() {
    let graph = ModuleGraph::of(&[&GAME]).expect("a graph");
    let game = graph.package("game").expect("the crate");
    let mut lua = Lua::new(Options::default().hash_seed(SEED)).expect("a state");
    lua.add_packages(graph).expect("the crates are installed");
    lua.globals()
        .and_then(|globals| globals.raw_set(&mut lua, "loads", 0))
        .expect("a store");
    let body = lua
        .load("coroutine.yield() return require('game.rules').name")
        .package(game)
        .into_function()
        .expect("a function");
    let mut task = lua.spawn(&body, ()).expect("a task");
    assert_eq!(task.resume::<_, ()>(&mut lua, ()), Ok(Poll::Yielded(())));
    assert_eq!(
        task.resume::<_, String>(&mut lua, ()),
        Ok(Poll::Done("game.rules".to_owned()))
    );
}

#[test]
fn a_chunk_of_the_hosts_belongs_to_the_crate_it_names() {
    let graph = ModuleGraph::of(&[&GAME]).expect("a graph");
    let game = graph.package("game").expect("the crate");
    let mut lua = Lua::new(Options::default().hash_seed(SEED)).expect("a state");
    let source = "return require('game.rules').name";
    // No crate is installed yet, so nothing runs.
    assert_eq!(
        lua.load(source).package(game).eval::<String>(),
        Err(Error::UnknownPackage)
    );
    lua.add_packages(graph).expect("the crates are installed");
    assert_eq!(
        lua.load(source).package(game).eval(),
        Ok("game.rules".to_owned())
    );
    let function = lua
        .load(source)
        .package(game)
        .into_function()
        .expect("a function");
    assert_eq!(function.call(&mut lua, ()), Ok("game.rules".to_owned()));
    // The same source belongs to no crate without the ID.
    assert_eq!(
        lua.load(source)
            .name("=main")
            .exec()
            .map_err(|error| error.to_string()),
        Err("main:1: module 'game.rules' is private to crate 'game'".to_owned())
    );
}

#[test]
fn a_chunk_of_a_crate_that_the_state_lacks_is_an_error() {
    // The graph of `game` holds `game`, two versions of `json`, and `util`, and the other one
    // crate alone.
    let larger = ModuleGraph::of(&[&JSON_1, &GAME]).expect("a graph");
    let second: PackageId = larger.package("game").expect("the crate");
    let mut lua = state(&[&JSON_1]);
    let missing = Err(Error::UnknownPackage);
    assert_eq!(lua.load("return 1").package(second).exec(), missing);
    assert_eq!(
        lua.load("return 1").package(second).into_function().err(),
        missing.err()
    );
    assert_eq!(
        Error::UnknownPackage.to_string(),
        "the state has no such script crate"
    );
}

#[test]
fn a_module_gets_its_whole_name_whatever_a_dependent_calls_its_crate() {
    static NAMES: Package = Package::new(
        "names",
        "1.0.0",
        &[
            Module::exported("", b"return [...]"),
            Module::exported("deep.er", b"return [...]"),
        ],
        &[],
    );
    static USER: Package = Package::new(
        "user",
        "1.0.0",
        &[Module::exported(
            "",
            b"local root, from = require('renamed')
            local deep = require('renamed.deep.er')
            return [root[0], root[1], from, deep[0], deep[1], select('#', require('renamed'))]",
        )],
        &[Dependency::new("renamed", &NAMES)],
    );
    let mut lua = state(&[&USER]);
    let names: Vec<Value> = lua.load("return require('user')").eval().expect("a list");
    let text = |text: &str| Value::String(text.into());
    assert_eq!(
        names,
        [
            text("names"),
            text(":crate:"),
            text(":crate:"),
            text("names.deep.er"),
            text(":crate:"),
            Value::Integer(1),
        ]
    );
}

#[test]
fn a_module_that_gives_nothing_loads_as_true_and_one_that_gives_false_stays_false() {
    let quiet = package(
        "quiet",
        vec![
            Module::exported("nothing", b"global loads loads = loads + 1"),
            Module::exported(
                "no",
                b"global loads loads = loads + 1 return false, 'dropped'",
            ),
        ],
    );
    let mut lua = state(&[quiet]);
    let source = "return require('quiet.nothing'), require('quiet.no'), loads";
    // The first `require` of each gives `:crate:` too, which only the last value of a list keeps.
    assert_eq!(lua.load(source).eval(), Ok((true, false, 2)));
    assert_eq!(lua.load(source).eval(), Ok((true, false, 2)));
}

#[test]
fn an_error_in_a_module_names_the_module_and_the_module_runs_again() {
    let broken = package(
        "broken",
        vec![
            Module::exported("", b"\xef\xbb\xbf# a first line that isn't code\nreturn ="),
            Module::exported("late", b"global loads\nloads = loads + 1\nerror('late')"),
        ],
    );
    let mut lua = state(&[broken]);
    let syntax = raised(&mut lua, "require('broken')");
    assert_eq!(
        String::from_utf8_lossy(&syntax.message),
        "main:1: error loading module 'broken' from crate 'broken':\n\t\
         broken:2: unexpected symbol near '='"
    );
    for loads in 1..3 {
        let late = raised(&mut lua, "require('broken.late')");
        assert_eq!(late.message, b"broken.late:3: late");
        assert_eq!(lua.load("return loads").eval(), Ok(loads));
    }
}

#[test]
fn modules_that_require_each_other_with_no_end_raise_c_stack_overflow() {
    // Each `require` runs its module with a plain call, as a host's module runs, so the 200 levels
    // of plain calls run on a thread with room for them.
    let ran = std::thread::Builder::new()
        .stack_size(16 << 20)
        .spawn(|| {
            let round = package(
                "round",
                vec![
                    Module::exported("a", b"return require('round.b')"),
                    Module::exported("b", b"return require('round.a')"),
                ],
            );
            // No module of the loop stays loaded, so the second `require` starts it again. A
            // state's values stay on its thread, so an error comes back as its message.
            state(&[round])
                .load(
                    "local _, first = pcall(require, 'round.a')
                    local ok, second = pcall(require, 'round.a')
                    return ok, first, second",
                )
                .eval::<(bool, String, String)>()
                .map_err(|error| error.to_string())
        })
        .expect("the thread starts")
        .join()
        .expect("the thread doesn't panic");
    let message = "C stack overflow".to_owned();
    assert_eq!(ran, Ok((false, message.clone(), message)));
}

#[test]
fn a_crates_modules_load_within_the_states_limits() {
    let long: &'static [u8] = vec![b' '; 100_000].leak();
    let big = package("big", vec![Module::exported("", long)]);
    let run = |limits: Limits| {
        let options = Options::default().hash_seed(SEED).limits(limits);
        let mut lua = Lua::new(options).expect("a state");
        lua.add_packages(ModuleGraph::of(&[big]).expect("a graph"))
            .expect("the crate is installed");
        lua.load("return require('big')")
            .name("=main")
            .eval::<bool>()
    };
    assert_eq!(run(Limits::default()), Ok(true));
    // Each byte of the source is a work unit as it is read, and one more as it is compiled.
    for limit in [100_000, 200_000] {
        assert_eq!(
            run(Limits::default().instructions(limit)),
            Err(Error::Limit(Limit::Instructions(limit)))
        );
    }
    assert_eq!(run(Limits::default().instructions(201_000)), Ok(true));
    // The source's own length, and one byte less.
    assert_eq!(run(Limits::default().source_len(100_000)), Ok(true));
    let refused = run(Limits::default().source_len(99_999)).expect_err("the source is too long");
    assert!(
        refused
            .to_string()
            .starts_with("main:1: error loading module 'big' from crate 'big':\n\t"),
        "{refused}"
    );
    assert_eq!(
        run(Limits::default().memory(100_000)),
        Err(Error::Limit(Limit::Memory(100_000)))
    );
}

#[test]
fn a_name_counts_a_work_unit_for_each_byte_that_the_graph_reads() {
    let run = |crates: &[&'static Package]| {
        let options = Options::default()
            .hash_seed(SEED)
            .limits(Limits::default().instructions(1_500));
        let mut lua = Lua::new(options).expect("a state");
        if !crates.is_empty() {
            lua.add_packages(ModuleGraph::of(crates).expect("a graph"))
                .expect("the crates are installed");
        }
        let name = "a".repeat(1_000);
        lua.globals()
            .and_then(|globals| globals.raw_set(&mut lua, "name", name))
            .expect("a store");
        lua.load("return (pcall(require, name))").eval::<bool>()
    };
    // `require` copies the name, a unit for each of its 1,000 bytes, before the graph reads it.
    assert_eq!(run(&[]), Ok(false));
    assert_eq!(run(&[&GAME]), Err(Error::Limit(Limit::Instructions(1_500))));
}

#[test]
fn a_hosts_module_that_a_crate_requires_first_is_outside_every_crate() {
    let mut lua = state(&[&GAME]);
    lua.add_source_module("engine", "return [pcall(require, 'game.rules')]")
        .expect("a module");
    assert_eq!(
        lua.load(
            "local _, found = require('game.try')('engine')
            return found[0], found[1], require('game.eval')('return require(\"game.rules\").name')"
        )
        .eval(),
        Ok((
            false,
            "module 'game.rules' is private to crate 'game'".to_owned(),
            "game.rules".to_owned()
        ))
    );
}

#[test]
fn a_crate_named_after_a_hosts_module_is_refused() {
    let graph = || ModuleGraph::of(&[&GAME]).expect("a graph");
    let hint = "rename the host's module, or the crate's library, with `name` under `[lib]` in \
                its `Cargo.toml`";
    for module in ["game", "game.extra", "game."] {
        let mut lua = Lua::new(Options::default().hash_seed(SEED)).expect("a state");
        lua.add_module(module, 1).expect("a module");
        refused(
            lua.add_packages(graph()),
            NameError::HostCrate {
                name: "game".into(),
                module: module.into(),
            },
            &format!("the crate `game` shares its name with the host's module `{module}`"),
            hint,
        );
        // The state has no crate, so its other modules load, and it takes a graph that fits.
        let missing = raised(&mut lua, "require('game.try')");
        assert_eq!(missing.message, b"main:1: module 'game.try' not found");
        assert_eq!(missing.hint, None);
        assert_eq!(
            lua.add_packages(ModuleGraph::of(&[&JSON_1]).expect("a graph")),
            Ok(())
        );
    }
}

#[test]
fn a_dependency_named_after_a_hosts_module_is_refused() {
    static RENAMES: Package = Package::new(
        "renames",
        "1.0.0",
        &[],
        &[Dependency::new("engine", &JSON_1)],
    );
    let mut lua = Lua::new(Options::default().hash_seed(SEED)).expect("a state");
    lua.add_source_module("engine.sound", "return {}")
        .expect("a module");
    refused(
        lua.add_packages(ModuleGraph::of(&[&RENAMES]).expect("a graph")),
        NameError::HostDependency {
            name: "engine".into(),
            dependent: "renames".into(),
            module: "engine.sound".into(),
        },
        "the dependency `engine` of the crate `renames` shares its name with the host's module \
         `engine.sound`",
        "rename the host's module, or the dependency in `Cargo.toml`: change its key under \
         `[dependencies]`, and give the package's own name with `package`",
    );
    // `game` was given, and `json` is a crate that only its dependencies name.
    let mut lua = Lua::new(Options::default().hash_seed(SEED)).expect("a state");
    lua.add_module("json", 1).expect("a module");
    refused(
        lua.add_packages(ModuleGraph::of(&[&GAME]).expect("a graph")),
        NameError::HostDependency {
            name: "json".into(),
            dependent: "game".into(),
            module: "json".into(),
        },
        "the dependency `json` of the crate `game` shares its name with the host's module `json`",
        "rename the host's module, or the dependency in `Cargo.toml`: change its key under \
         `[dependencies]`, and give the package's own name with `package`",
    );
}

#[test]
fn a_hosts_module_named_after_a_crate_is_refused_once_the_crate_is_installed() {
    let mut lua = state(&[&GAME]);
    let hidden = || NameError::HostCrate {
        name: "game".into(),
        module: "game.extra".into(),
    };
    let message = "the crate `game` shares its name with the host's module `game.extra`";
    let hint = "rename the host's module, or the crate's library, with `name` under `[lib]` in \
                its `Cargo.toml`";
    refused(lua.add_module("game.extra", 1), hidden(), message, hint);
    refused(
        lua.add_source_module("game.extra", "return 1"),
        hidden(),
        message,
        hint,
    );
    assert_eq!(
        raised(&mut lua, "require('game.extra')").message,
        b"main:1: module 'game.extra' not found"
    );
    // Any other name is free, one that isn't UTF-8 among them.
    assert_eq!(lua.add_module("games", 1), Ok(()));
    assert_eq!(lua.add_module(b"\xffgame", 2), Ok(()));
    assert_eq!(
        lua.load("return require('games') + require('\\xffgame')")
            .eval(),
        Ok(3)
    );
}

#[test]
fn a_state_takes_one_graph() {
    let mut lua = state(&[&GAME]);
    let second = ModuleGraph::of(&[&JSON_1]).expect("a graph");
    assert_eq!(
        lua.add_packages(second.clone()),
        Err(Error::PackagesInstalled)
    );
    assert_eq!(
        Error::PackagesInstalled.to_string(),
        "the state has a module graph already"
    );
    // The first one stays.
    assert_eq!(
        lua.load("return require('game').json.version, (pcall(require, 'json'))")
            .eval(),
        Ok((2, false))
    );
    // Another state has crates and modules of its own.
    let mut other = state(&[&JSON_1]);
    assert_eq!(
        other
            .load("return require('json').version, (pcall(require, 'game')), loads")
            .eval(),
        Ok((1, false, 3))
    );
}

/// Returns a new state with `libraries` for the tests of `game`, one of the crates of `packages`,
/// which are installed. The global `loads` is 0.
fn for_tests_of_game(libraries: Libraries, packages: &[&'static Package]) -> Lua {
    let graph = ModuleGraph::of(packages).expect("a graph");
    let game = graph.package("game").expect("the crate");
    let options = Options::default().hash_seed(SEED).libraries(libraries);
    let mut lua = Lua::new(options).expect("a state");
    lua.globals()
        .and_then(|globals| globals.raw_set(&mut lua, "loads", 0))
        .expect("a store");
    lua.add_packages_for_tests(graph, game)
        .expect("the crates are installed");
    lua
}

#[test]
fn a_test_sees_its_crate_and_its_dependencies_as_a_dependent_does() {
    let extra = package("extra", vec![Module::exported("", b"return 1")]);
    let mut lua = for_tests_of_game(Libraries::SAFE, &[&GAME, extra]);
    lua.add_module("engine", "the host's").expect("a module");
    // `json` is the version that `game` depends on, which no code outside a crate finds by itself.
    assert_eq!(
        lua.load(
            "return require('game').json == require('json'), require('json').version,
                require('util.run')(function() return 'ran' end), require('engine')"
        )
        .eval(),
        Ok((true, 2, "ran".to_owned(), "the host's".to_owned()))
    );
    // The crate's own code still finds its private modules.
    assert_eq!(
        lua.load("return (require('game.try')('game.rules'))")
            .eval(),
        Ok(true)
    );
    for (name, message, hint) in [
        (
            "game.rules",
            "main:1: module 'game.rules' is private to crate 'game'",
            None,
        ),
        (
            "json.lexer",
            "main:1: module 'json.lexer' is private to crate 'json'",
            None,
        ),
        (
            "game.nothing",
            "main:1: module 'game.nothing' not found",
            Some("the crate `game` has no module `nothing`"),
        ),
        // Another crate of the graph, which `game` doesn't depend on.
        (
            "extra",
            "main:1: module 'extra' not found",
            Some(
                "add the script crate `extra` to `[dev-dependencies]` in the `Cargo.toml` of `game`",
            ),
        ),
        ("string", "main:1: module 'string' not found", None),
    ] {
        let error = raised(&mut lua, &format!("require('{name}')"));
        assert_eq!(String::from_utf8_lossy(&error.message), message);
        assert_eq!(error.hint.as_deref(), hint, "{name}");
    }
}

#[test]
fn a_test_finds_packages_modules_after_the_crates_and_they_see_the_crates_as_it_does() {
    let mut lua = for_tests_of_game(Libraries::SAFE | Libraries::PACKAGE, &[&GAME]);
    lua.load(
        "package.preload.helper = function() return require('json').version end
        package.preload.json = function() return 'hidden' end
        package.preload['game.nothing'] = function() return 'hidden' end",
    )
    .exec()
    .expect("the modules are set");
    assert_eq!(
        lua.load(
            "return require('helper'), require('json').version, (pcall(require, 'game.nothing'))"
        )
        .eval(),
        Ok((2, 2, false))
    );
}

#[test]
fn a_state_for_tests_refuses_a_crate_its_graph_lacks_a_second_graph_and_a_name_the_host_has() {
    let larger = ModuleGraph::of(&[&JSON_1, &GAME]).expect("a graph");
    let second = larger.package("game").expect("the crate");
    let graph = ModuleGraph::of(&[&JSON_1]).expect("a graph");
    let json = graph.package("json").expect("the crate");
    let mut lua = Lua::new(Options::default()).expect("a state");
    assert_eq!(
        lua.add_packages_for_tests(graph.clone(), second),
        Err(Error::UnknownPackage)
    );
    lua.add_module("json", 1).expect("a module");
    let error = lua
        .add_packages_for_tests(graph.clone(), json)
        .expect_err("the host's module would hide the crate");
    assert!(matches!(error, Error::Packages(_)), "{error:?}");
    // Neither failure left the state a graph.
    let extra = package("extra", vec![Module::exported("", b"return 1")]);
    let free = ModuleGraph::of(&[extra]).expect("a graph");
    assert_eq!(lua.add_packages(free), Ok(()));

    let mut other = Lua::new(Options::default()).expect("a state");
    assert_eq!(other.add_packages_for_tests(graph.clone(), json), Ok(()));
    assert_eq!(
        other.add_packages_for_tests(graph.clone(), json),
        Err(Error::PackagesInstalled)
    );
    assert_eq!(other.add_packages(graph), Err(Error::PackagesInstalled));
}

#[test]
fn a_graph_that_cant_be_made_is_an_error_of_the_api_too() {
    static LOOSE: Package = Package::new("my-game", "0.1.0", &[], &[]);
    let install =
        |lua: &mut Lua| -> Result<(), Error> { lua.add_packages(ModuleGraph::of(&[&LOOSE])?) };
    let mut lua = Lua::new(Options::default()).expect("a state");
    let error = install(&mut lua).expect_err("no crate has such a name");
    let graph = GraphError::InvalidCrateName {
        name: "my-game".into(),
    };
    assert_eq!(error, Error::Packages(Box::new(graph.clone())));
    assert_eq!(
        error.to_string(),
        "the crate name `my-game` isn't a Lua name"
    );
    assert_eq!(
        error.source().map(ToString::to_string),
        Some(graph.to_string())
    );
    // A Rust function that returns one raises its message in the script.
    let install = lua
        .create_function(move |_, ()| -> Result<(), Error> { Err(error.clone()) })
        .expect("a function");
    assert_eq!(
        install
            .call::<_, _, ()>(&mut lua, ())
            .map_err(|error| error.to_string()),
        Err("the crate name `my-game` isn't a Lua name".to_owned())
    );
}

#[test]
fn every_library_in_package_loaded_is_a_name_that_no_crate_can_have() {
    let options = Options::default().hash_seed(SEED).libraries(Libraries::ALL);
    let mut lua = Lua::new(options).expect("a state");
    let names: Vec<String> = lua
        .load(
            "local names = [] for name in pairs(package.loaded) do names:append(name) end
            names:sort() return names",
        )
        .eval()
        .expect("the libraries' names");
    assert_eq!(names.len(), 13, "{names:?}");
    for name in names {
        let library: &'static str = name.leak();
        assert_eq!(
            ModuleGraph::of(&[package(library, Vec::new())]).err(),
            Some(GraphError::Name(NameError::ReservedCrate {
                name: library.into()
            }))
        );
    }
}

#[test]
fn a_precompiled_module_loads_only_where_the_host_granted_binary_chunks() {
    let binary = Libraries::SAFE | Libraries::BINARY_CHUNKS;
    let mut lua = Lua::new(Options::default().hash_seed(SEED).libraries(binary)).expect("a state");
    let chunk: Vec<u8> = lua
        .load("return string.dump(load('return require(\"compiled.inner\")'))")
        .eval()
        .expect("a chunk");
    let compiled = package(
        "compiled",
        vec![
            Module::exported("", chunk.leak()),
            Module::private("inner", b"return 'inner'"),
        ],
    );
    let mut granted = with_libraries(binary, &[compiled]);
    assert_eq!(
        granted.load("return require('compiled')").eval(),
        Ok("inner".to_owned())
    );
    let mut refusing = state(&[compiled]);
    assert_eq!(
        String::from_utf8_lossy(&raised(&mut refusing, "require('compiled')").message),
        "main:1: error loading module 'compiled' from crate 'compiled':\n\t\
         attempt to load a binary chunk (mode is 't')"
    );
}

#[test]
fn a_precompiled_chunk_belongs_to_the_code_that_loads_it() {
    let binary = Libraries::SAFE | Libraries::BINARY_CHUNKS;
    let mut lua = with_libraries(binary, &[&GAME]);
    // `game`'s code writes a function of its own as a chunk, and code outside the crate reads it.
    let source = "local eval = require('game.eval')
        local chunk = eval('return string.dump(function() return require(\"game.rules\") end)')
        local ok, message = pcall(load(chunk))
        return ok, 'module \\'game.rules\\' is private to crate \\'game\\'' in message";
    assert_eq!(lua.load(source).eval(), Ok((false, true)));
}
