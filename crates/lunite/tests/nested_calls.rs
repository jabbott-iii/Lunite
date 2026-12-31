//! Calls that nest through Rust, as deep as the VM's limit allows, on a thread with the stack that
//! the documents give (ADR-0110: 200 nested calls in 1 MB of stack). The functions they nest
//! through are those of the library that call a script back, the instructions that do, and a
//! host's.
//!
//! This is a test program of its own, because a stack that overflows ends the whole process.

use std::io::{self, Cursor, ErrorKind, Read};

use lunite::{
    Error, Function, Limits, Loader, Lua, MetaMethod, ModuleGraph, Options, UserData,
    UserDataMethods,
};
use lunite_package::{Module, Package};
use lunite_testkit::{Input, NESTED_MODULE, on_documented_stack, wrong_nestings};

/// The script crate `nested_crate`, whose root module nests a call.
static CRATE: Package = Package::new(
    "nested_crate",
    "0.1.0",
    &[Module::exported("", NESTED_MODULE.as_bytes())],
    &[],
);

/// The loader of a state whose only file is that of the module `nested_file`.
#[derive(Debug)]
struct OneFile;

impl Loader for OneFile {
    fn open(&self, path: &[u8]) -> io::Result<Box<dyn Read>> {
        if path == b"./nested_file.lit" {
            Ok(Box::new(Cursor::new(NESTED_MODULE)))
        } else {
            Err(ErrorKind::NotFound.into())
        }
    }
}

/// A userdata that calls the functions a script gives it.
struct Caller;

impl UserData for Caller {
    const NAME: &'static str = "Caller";

    fn add_methods(methods: &mut UserDataMethods<Self>) {
        methods.add_method("call", |cx, _, f: Function| f.call::<_, _, ()>(cx, ()));
        methods.add_meta_method(MetaMethod::Call, |cx, _, f: Function| {
            f.call::<_, _, ()>(cx, ())
        });
        methods.add_meta_method(MetaMethod::Index, |cx, _, f: Function| {
            f.call::<_, _, ()>(cx, ())
        });
    }
}

/// Runs `script`, which reads `input`, in a fresh state that has what [`wrong_nestings`] asks for,
/// and returns the text that it returns.
fn run(script: &str, input: Input) -> Result<String, Error> {
    let options = Options::trusted()
        .hash_seed(0)
        .limits(Limits::none())
        .loader(OneFile);
    let mut lua = Lua::new(options)?;
    lua.set_output_sink(|_| ());
    lua.set_error_sink(|_| ());
    lua.set_input_source(input);
    lua.add_source_module("nested_host", NESTED_MODULE)?;
    lua.add_packages(ModuleGraph::of(&[&CRATE]).expect("a graph of one crate"))?;
    let globals = lua.globals()?;
    let call = lua.create_function(|cx, f: Function| f.call::<_, _, ()>(cx, ()))?;
    globals.raw_set(&mut lua, "call", call)?;
    let object = lua.create_userdata(Caller)?;
    globals.raw_set(&mut lua, "object", object)?;
    lua.load(script).name("=main").eval()
}

#[test]
fn calls_nest_up_to_the_limit_on_the_documented_stack() {
    let wrong = wrong_nestings(|name, script, input| {
        on_documented_stack(name, move || {
            run(&script, input).map_err(|error| error.to_string())
        })
    });
    assert_eq!(wrong, Vec::<String>::new());
}
