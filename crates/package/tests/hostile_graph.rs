//! Hostile sets of packages: each limit at its value and one past it, and shapes that would make a
//! careless walk of the dependencies overflow the stack or never end.

use lunite_package::{Dependency, GraphError, Limits, Module, ModuleGraph, Package};

/// Makes a package that lives as long as the test program, as a `static` does.
fn package(name: String, modules: Vec<Module>, dependencies: Vec<Dependency>) -> &'static Package {
    Box::leak(Box::new(Package::new(
        name.leak(),
        "0.1.0",
        modules.leak(),
        dependencies.leak(),
    )))
}

/// Makes a crate that depends on `count - 1` others, so its graph holds `count`.
fn wide(count: usize) -> &'static Package {
    let dependencies = (1..count)
        .map(|n| {
            let name: &'static str = format!("p{n}").leak();
            Dependency::new(name, package(name.to_owned(), Vec::new(), Vec::new()))
        })
        .collect();
    package("top".to_owned(), Vec::new(), dependencies)
}

/// Makes a chain of `count` crates, each depending on the next, and returns the first.
fn chain(count: usize) -> &'static Package {
    let root = || vec![Module::exported("", b"")];
    let mut first = package("link".to_owned(), root(), Vec::new());
    for _ in 1..count {
        let next = vec![Dependency::new("next", first)];
        first = package("link".to_owned(), root(), next);
    }
    first
}

/// Makes a crate of `count` modules.
fn crowded(count: usize) -> &'static Package {
    let modules = (0..count)
        .map(|n| Module::private(format!("m{n}").leak(), b""))
        .collect();
    package("crowded".to_owned(), modules, Vec::new())
}

#[test]
fn default_limits_are_the_documented_ones() {
    let limits = Limits::default();
    assert_eq!(
        (limits.packages, limits.modules, limits.name_len),
        (10_000, 10_000, 256)
    );
}

#[test]
fn graph_holds_10_000_crates_and_no_more() {
    assert!(ModuleGraph::of(&[wide(10_000)]).is_ok());
    let error = ModuleGraph::of(&[wide(10_001)]).unwrap_err();
    assert_eq!(error, GraphError::TooManyPackages { limit: 10_000 });
    assert_eq!(
        error.to_string(),
        "the graph holds more than the limit of 10000 script crates"
    );
    assert_eq!(error.hint(), None);
}

#[test]
fn crates_given_to_the_graph_count_against_the_limit() {
    let given: Vec<&'static Package> = (0..3)
        .map(|n| package(format!("p{n}"), Vec::new(), Vec::new()))
        .collect();
    let mut limits = Limits::default();
    limits.packages = 3;
    assert!(ModuleGraph::of_with(&given, &limits).is_ok());
    limits.packages = 2;
    assert_eq!(
        ModuleGraph::of_with(&given, &limits).unwrap_err(),
        GraphError::TooManyPackages { limit: 2 }
    );
}

#[test]
fn crate_that_many_share_counts_once_against_the_limit() {
    let shared = package("shared".to_owned(), Vec::new(), Vec::new());
    let dependencies = (0..100)
        .map(|n| Dependency::new(format!("d{n}").leak(), shared))
        .collect();
    let top = package("top".to_owned(), Vec::new(), dependencies);
    let mut limits = Limits::default();
    limits.packages = 2;
    assert!(ModuleGraph::of_with(&[top], &limits).is_ok());
}

#[test]
fn crate_holds_10_000_modules_and_no_more() {
    let graph = ModuleGraph::of(&[crowded(10_000)]).expect("the crate is at the limit");
    let id = graph.package("crowded").expect("the crate was given");
    assert!(graph.resolve(id, "crowded.m9999").is_ok());

    let error = ModuleGraph::of(&[crowded(10_001)]).unwrap_err();
    assert_eq!(
        error,
        GraphError::TooManyModules {
            package: "crowded".into(),
            count: 10_001,
            limit: 10_000
        }
    );
    assert_eq!(
        error.to_string(),
        "the crate `crowded` holds 10001 modules, more than the limit of 10000"
    );
    assert_eq!(error.hint(), None);
}

#[test]
fn module_name_is_256_bytes_and_no_longer() {
    let named = |len: usize| {
        let module = Module::private("a".repeat(len).leak(), b"");
        package("app".to_owned(), vec![module], Vec::new())
    };
    assert!(ModuleGraph::of(&[named(256)]).is_ok());
    let error = ModuleGraph::of(&[named(257)]).unwrap_err();
    assert_eq!(
        error,
        GraphError::ModuleNameTooLong {
            package: "app".into(),
            len: 257,
            limit: 256
        }
    );
    assert_eq!(
        error.to_string(),
        "a module name of the crate `app` is 257 bytes, more than the limit of 256"
    );
    assert_eq!(error.hint(), None);
}

#[test]
fn chain_of_100_000_crates_overflows_no_stack() {
    let mut limits = Limits::default();
    limits.packages = 100_000;
    let graph = ModuleGraph::of_with(&[chain(100_000)], &limits).expect("the chain is a graph");
    let mut last = graph.package("link").expect("the crate was given");
    let mut length = 1;
    while let Ok(next) = graph.resolve(last, "next") {
        last = next.package();
        length += 1;
    }
    assert_eq!(length, 100_000);
}

#[test]
fn layers_that_share_every_crate_below_are_walked_once() {
    // Each of 64 layers doubles the number of paths to the bottom, so a walk that followed each
    // path would take 2^64 steps.
    let mut below: Vec<&'static Package> = Vec::new();
    for _ in 0..64 {
        let layer = ["left", "right"].map(|name| {
            let dependencies = below
                .iter()
                .zip(["down_left", "down_right"])
                .map(|(&package, name)| Dependency::new(name, package))
                .collect();
            package(name.to_owned(), Vec::new(), dependencies)
        });
        below = layer.to_vec();
    }
    let mut limits = Limits::default();
    limits.packages = 128;
    assert!(ModuleGraph::of_with(&below, &limits).is_ok());
}

#[test]
fn name_of_a_megabyte_resolves_to_nothing() {
    let graph = ModuleGraph::of(&[crowded(1)]).expect("the crate is a graph");
    let id = graph.package("crowded").expect("the crate was given");
    for name in [
        "crowded.".repeat(1 << 17),
        "a".repeat(1 << 20),
        ".".repeat(1 << 20),
    ] {
        assert!(graph.resolve(id, &name).is_err());
        assert!(graph.resolve_outside(&name).is_err());
    }
}
