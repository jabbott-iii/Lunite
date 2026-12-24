//! Property tests on generated packages: a graph is made exactly when every rule for names holds,
//! and then each name means to each crate what a search of the packages themselves says, so no
//! crate reaches a module it shouldn't. The output of `cargo metadata` for the same crates gives
//! the same graph, or the same error, and each crate the same `src/scripts.rs`, whatever order its
//! files are listed in. Nothing panics.

mod memory;

use std::collections::{HashMap, HashSet};
use std::io;
use std::path::Path;

use lunite_package::{
    Dependency, Files, Limits, ManifestErrorKind, MetadataError, Module, ModuleGraph, ModuleRef,
    Package, PackageId, RequireError,
};
use lunite_testkit::{Config, Source};

use memory::Memory;

/// The names of crates and dependencies, few enough that two crates often share one.
const CRATES: [&str; 4] = ["a", "b", "c", "d"];
/// Names that no crate can have.
const BAD_CRATES: [&str; 4] = ["string", "x-y", "a.b", ""];
/// The names of modules.
const MODULES: [&str; 6] = ["", "a", "b", "a.b", "b.a", "end"];
/// Names that no module can have.
const BAD_MODULES: [&str; 4] = ["x-y", "a.", ".a", "a..b"];

/// A package to make, whose dependencies are earlier ones in its list.
#[derive(Clone, Debug)]
struct Plan {
    name: &'static str,
    modules: Vec<(&'static str, bool)>,
    dependencies: Vec<(&'static str, usize)>,
}

/// The packages of a graph, and which of them to give it.
#[derive(Clone, Debug)]
struct Case {
    plans: Vec<Plan>,
    given: Vec<usize>,
}

/// Chooses an index below `len`, which must not be 0.
fn index(source: &mut Source, len: usize) -> usize {
    usize::try_from(source.below(len as u64)).expect("an index into a short list fits")
}

/// Chooses a name of `good`, or about once in 40 times one of `bad`.
fn name(source: &mut Source, good: &[&'static str], bad: &[&'static str]) -> &'static str {
    let from = if source.below(40) == 39 { bad } else { good };
    from[index(source, from.len())]
}

/// Builds from one to eight packages with up to four modules and four dependencies each. A name
/// that a list already holds is dropped nine times in ten, so that most cases make a graph.
fn case(source: &mut Source) -> Case {
    let mut plans: Vec<Plan> = Vec::new();
    while plans.is_empty() || (plans.len() < 8 && source.below(4) > 0) {
        let own = name(source, &CRATES, &BAD_CRATES);
        let mut modules: Vec<(&'static str, bool)> = Vec::new();
        for _ in 0..source.below(5) {
            let module = (name(source, &MODULES, &BAD_MODULES), source.below(2) == 1);
            let held = modules.iter().any(|&(held, _)| held == module.0);
            if !held || source.below(10) == 9 {
                modules.push(module);
            }
        }
        let mut dependencies: Vec<(&'static str, usize)> = Vec::new();
        for _ in 0..source.below(5) {
            if plans.is_empty() {
                break;
            }
            let dependency = (
                name(source, &CRATES, &BAD_CRATES),
                index(source, plans.len()),
            );
            let held = dependency.0 == own || dependencies.iter().any(|d| d.0 == dependency.0);
            if !held || source.below(10) == 9 {
                dependencies.push(dependency);
            }
        }
        plans.push(Plan {
            name: own,
            modules,
            dependencies,
        });
    }
    // The last package reaches the most others.
    let mut given = vec![plans.len() - 1];
    while source.below(3) == 2 {
        given.push(index(source, plans.len()));
    }
    Case { plans, given }
}

/// Makes the packages of `case`. Each lives as long as the test program, as a `static` does. The
/// source of a module is its package's place in the list, a space, and its name.
fn packages(case: &Case) -> Vec<&'static Package> {
    let mut made: Vec<&'static Package> = Vec::new();
    for (place, plan) in case.plans.iter().enumerate() {
        let modules: Vec<Module> = plan
            .modules
            .iter()
            .map(|&(name, exported)| {
                let source = format!("{place} {name}").into_bytes().leak();
                if exported {
                    Module::exported(name, source)
                } else {
                    Module::private(name, source)
                }
            })
            .collect();
        let dependencies: Vec<Dependency> = plan
            .dependencies
            .iter()
            .map(|&(name, place)| Dependency::new(name, made[place]))
            .collect();
        made.push(Box::leak(Box::new(Package::new(
            plan.name,
            "0.1.0",
            modules.leak(),
            dependencies.leak(),
        ))));
    }
    made
}

/// The places of the packages that `case` gives the graph, and of all they depend on.
fn reached(case: &Case) -> HashSet<usize> {
    let mut reached = HashSet::new();
    let mut waiting = case.given.clone();
    while let Some(place) = waiting.pop() {
        if reached.insert(place) {
            waiting.extend(case.plans[place].dependencies.iter().map(|&(_, to)| to));
        }
    }
    reached
}

/// Whether every rule for names holds in `case`.
fn is_valid(case: &Case) -> bool {
    let unique = |names: &[&str]| names.iter().collect::<HashSet<_>>().len() == names.len();
    let given: HashSet<usize> = case.given.iter().copied().collect();
    let given: Vec<&str> = given.iter().map(|&place| case.plans[place].name).collect();
    unique(&given)
        && reached(case).iter().all(|&place| {
            let plan = &case.plans[place];
            let mut crates = vec![plan.name];
            crates.extend(plan.dependencies.iter().map(|&(name, _)| name));
            let modules: Vec<&str> = plan.modules.iter().map(|&(name, _)| name).collect();
            crates.iter().all(|name| CRATES.contains(name))
                && modules.iter().all(|name| MODULES.contains(name))
                && unique(&crates)
                && unique(&modules)
        })
}

/// What a name should mean: the module at a place, by its source, or the kind of error.
#[derive(Debug, PartialEq)]
enum Meaning {
    Module(Vec<u8>),
    UnknownCrate,
    UnknownModule,
    Private,
}

/// Works out what `name` means to a caller that sees `crates`, by a search of the plans, where
/// `from` is the caller's own place.
fn meaning(case: &Case, crates: &[(&str, usize)], from: Option<usize>, name: &str) -> Meaning {
    let mut parts = name.splitn(2, '.');
    let namespace = parts.next().unwrap_or_default();
    let module = parts.next();
    let Some(&(_, place)) = crates.iter().find(|(known, _)| *known == namespace) else {
        return Meaning::UnknownCrate;
    };
    let found = case.plans[place]
        .modules
        .iter()
        .find(|(held, _)| *held == module.unwrap_or_default() && module != Some(""));
    match found {
        None => Meaning::UnknownModule,
        Some(&(held, exported)) if held.is_empty() || exported || from == Some(place) => {
            Meaning::Module(format!("{place} {held}").into_bytes())
        }
        Some(_) => Meaning::Private,
    }
}

/// What the graph said a name means.
fn said(found: Result<ModuleRef<'_>, RequireError>) -> Meaning {
    match found {
        Ok(module) => Meaning::Module(module.source().to_vec()),
        Err(RequireError::UnknownCrate { .. }) => Meaning::UnknownCrate,
        Err(RequireError::UnknownModule { .. }) => Meaning::UnknownModule,
        Err(RequireError::Private { .. }) => Meaning::Private,
        Err(error) => panic!("an error the model doesn't know: {error:?}"),
    }
}

/// Whether files can hold the modules of `case`: no file is a module of a bad name, and a name that
/// a package gives two modules has a place for each in `a.lit` and `a/init.lit`, but the root
/// module has one place.
fn has_files(case: &Case) -> bool {
    case.plans.iter().all(|plan| {
        plan.modules.iter().all(|&(name, _)| {
            let held = plan.modules.iter().filter(|module| module.0 == name);
            let places = if name.is_empty() { 1 } else { 2 };
            MODULES.contains(&name) && held.count() <= places
        })
    })
}

/// Writes what `cargo metadata` prints for a workspace of the packages of `case`, whose members are
/// the given ones, with the files of each. Each package has the name `p` and its place, and each
/// dependency a key of its own.
fn metadata(case: &Case) -> (String, Memory) {
    let mut files = Memory::default();
    let mut packages = Vec::new();
    let mut nodes = Vec::new();
    for (place, plan) in case.plans.iter().enumerate() {
        let folder = format!("/p{place}");
        // A crate can have no modules, but its folder is there.
        files.add(&folder, "lib.rs", b"");
        let mut exports = Vec::new();
        for (at, &(name, exported)) in plan.modules.iter().enumerate() {
            let path = name.replace('.', "/");
            let first = plan.modules[..at].iter().all(|module| module.0 != name);
            let path = match (name, first) {
                ("", _) => "init.lit".to_owned(),
                (_, true) => format!("{path}.lit"),
                (_, false) => format!("{path}/init.lit"),
            };
            files.add(&folder, &path, format!("{place} {name}").as_bytes());
            if exported {
                exports.push(format!("\"{name}\""));
            }
        }
        let mut declared = vec![r#"{"name": "lunite-package"}"#.to_owned()];
        let mut resolved = vec![
            r#"{"name": "lunite_package", "pkg": "lunite", "dep_kinds": [{"kind": null}]}"#
                .to_owned(),
        ];
        for (name, to) in &plan.dependencies {
            declared.push(format!(r#"{{"name": "p{to}", "rename": "{name}"}}"#));
            resolved.push(format!(
                r#"{{"name": "{name}", "pkg": "p{to}", "dep_kinds": [{{"kind": null}}]}}"#
            ));
        }
        let (name, exports) = (plan.name, exports.join(", "));
        let (declared, resolved) = (declared.join(", "), resolved.join(", "));
        packages.push(format!(
            r#"{{"id": "p{place}", "name": "p{place}", "version": "0.1.0",
                "manifest_path": "{folder}/Cargo.toml",
                "targets": [{{"kind": ["lib"], "name": "{name}"}}],
                "metadata": {{"lunite": {{"exports": [{exports}]}}}},
                "dependencies": [{declared}]}}"#
        ));
        nodes.push(format!(r#"{{"id": "p{place}", "deps": [{resolved}]}}"#));
    }
    let version = env!("CARGO_PKG_VERSION");
    packages.push(format!(
        r#"{{"id": "lunite", "name": "lunite-package", "version": "{version}",
            "manifest_path": "/lunite/Cargo.toml", "targets": [], "metadata": null,
            "dependencies": []}}"#
    ));
    let members: Vec<String> = case.given.iter().map(|at| format!("\"p{at}\"")).collect();
    let (packages, nodes, members) = (packages.join(", "), nodes.join(", "), members.join(", "));
    let json = format!(
        r#"{{"packages": [{packages}], "workspace_members": [{members}],
            "resolve": {{"nodes": [{nodes}]}}}}"#
    );
    (json, files)
}

/// Files that are listed in another order for each seed.
struct Shuffled {
    files: Memory,
    seed: u64,
}

impl Files for Shuffled {
    fn list(&mut self, folder: &Path) -> io::Result<Vec<String>> {
        let mut paths = self.files.list(folder)?;
        let mut source = Source::from_seed(self.seed);
        for last in (1..paths.len()).rev() {
            paths.swap(last, index(&mut source, last + 1));
        }
        Ok(paths)
    }

    fn read(&mut self, folder: &Path, path: &str) -> io::Result<Vec<u8>> {
        self.files.read(folder, path)
    }
}

/// The lines of `src/scripts.rs` that the modules and the dependencies of `plan` make, worked out
/// from the plan alone.
fn listed(plan: &Plan) -> Vec<String> {
    let mut modules = plan.modules.clone();
    modules.sort_unstable();
    let mut dependencies = plan.dependencies.clone();
    dependencies.sort_unstable();
    let modules = modules.iter().map(|&(name, exported)| {
        let path = if name.is_empty() {
            "init.lit".to_owned()
        } else {
            format!("{}.lit", name.replace('.', "/"))
        };
        let kind = if name.is_empty() || exported {
            "exported"
        } else {
            "private"
        };
        format!("        Module::{kind}(\"{name}\", include_bytes!(\"{path}\")),")
    });
    let dependencies = dependencies
        .iter()
        .map(|(name, _)| format!("        Dependency::new(\"{name}\", &::{name}::PACKAGE),"));
    modules.chain(dependencies).collect()
}

/// Every name worth asking for: each crate and module name that a case uses, and broken ones.
fn questions() -> Vec<String> {
    let mut names = vec![String::new(), ".".to_owned(), "zz".to_owned()];
    for namespace in CRATES.iter().chain(&BAD_CRATES) {
        names.push((*namespace).to_owned());
        for module in MODULES.iter().chain(&BAD_MODULES) {
            names.push(format!("{namespace}.{module}"));
        }
    }
    names
}

/// The ID of each reached package, by its place. A walk from the given ones finds them, through a
/// module of each that its dependent can require, so a package with none is left out.
fn ids(case: &Case, graph: &ModuleGraph) -> HashMap<usize, PackageId> {
    let mut ids = HashMap::new();
    let mut waiting: Vec<(usize, PackageId)> = case
        .given
        .iter()
        .filter_map(|&place| Some((place, graph.package(case.plans[place].name)?)))
        .collect();
    while let Some((place, id)) = waiting.pop() {
        if ids.insert(place, id).is_none() {
            for &(name, to) in &case.plans[place].dependencies {
                let found = MODULES.iter().find_map(|module| {
                    let name = if module.is_empty() {
                        name.to_owned()
                    } else {
                        format!("{name}.{module}")
                    };
                    graph.resolve(id, &name).ok()
                });
                waiting.extend(found.map(|module| (to, module.package())));
            }
        }
    }
    ids
}

#[test]
fn packages_make_a_graph_when_every_rule_for_names_holds() {
    let config = Config::default().with_cases(2_000);
    config.assert(case, |case: &Case| {
        let packages = packages(case);
        let given: Vec<&'static Package> = case.given.iter().map(|&at| packages[at]).collect();
        ModuleGraph::of(&given).is_ok() == is_valid(case)
    });
}

#[test]
fn every_name_means_what_a_search_of_the_packages_says() {
    let config = Config::default().with_cases(1_000);
    let questions = questions();
    config.assert(case, |case: &Case| {
        let packages = packages(case);
        let given: Vec<&'static Package> = case.given.iter().map(|&at| packages[at]).collect();
        let Ok(graph) = ModuleGraph::of(&given) else {
            return Ok(());
        };
        let outside: Vec<(&str, usize)> = case
            .given
            .iter()
            .map(|&place| (case.plans[place].name, place))
            .collect();
        let mut callers = vec![(None, outside)];
        let ids = ids(case, &graph);
        for &place in ids.keys() {
            let plan = &case.plans[place];
            let mut crates = plan.dependencies.clone();
            crates.push((plan.name, place));
            callers.push((Some(place), crates));
        }
        for (from, crates) in &callers {
            for name in &questions {
                let found = match from {
                    Some(place) => graph.resolve(ids[place], name),
                    None => graph.resolve_outside(name),
                };
                let (said, expected) = (said(found), meaning(case, crates, *from, name));
                if said != expected {
                    return Err(format!(
                        "from {from:?}, `{name}` means {said:?}, not {expected:?}"
                    ));
                }
            }
        }
        Ok(())
    });
}

#[test]
fn metadata_gives_the_graph_or_the_error_that_the_packages_give() {
    let config = Config::default().with_cases(2_000);
    let questions = questions();
    config.assert(case, |case: &Case| {
        if !has_files(case) {
            return Ok(());
        }
        let packages = packages(case);
        let given: Vec<&'static Package> = case.given.iter().map(|&at| packages[at]).collect();
        let (json, mut files) = metadata(case);
        let made = ModuleGraph::from_metadata(json.as_bytes(), &mut files, &Limits::default());
        let (host, tools) = match (ModuleGraph::of(&given), made) {
            (Ok(host), Ok(tools)) => (host, tools),
            (Err(expected), Err(MetadataError::Manifest(error)))
                if *error.kind() == ManifestErrorKind::Graph(expected.clone()) =>
            {
                return Ok(());
            }
            (host, tools) => return Err(format!("{host:?} in a host, and {tools:?} in the tools")),
        };
        let (host_ids, tool_ids) = (ids(case, &host), ids(case, &tools));
        for name in &questions {
            let mut answers = vec![(host.resolve_outside(name), tools.resolve_outside(name))];
            for (place, &id) in &host_ids {
                answers.push((host.resolve(id, name), tools.resolve(tool_ids[place], name)));
            }
            for (host, tools) in answers {
                let same = match (&host, &tools) {
                    (Ok(host), Ok(tools)) => {
                        (host.name(), host.source()) == (tools.name(), tools.source())
                    }
                    (Err(host), Err(tools)) => host == tools,
                    _ => false,
                };
                if !same {
                    return Err(format!("`{name}` means {host:?} and {tools:?}"));
                }
            }
        }
        Ok(())
    });
}

#[test]
fn a_crate_gives_the_same_scripts_file_whatever_order_its_files_are_listed_in() {
    let config = Config::default().with_cases(1_000);
    let shuffled = |source: &mut Source| (case(source), source.below(u64::MAX));
    config.assert(shuffled, |(case, seed): &(Case, u64)| {
        if !has_files(case) || !is_valid(case) {
            return Ok(());
        }
        let (json, mut files) = metadata(case);
        let limits = Limits::default();
        let first = ModuleGraph::from_metadata(json.as_bytes(), &mut files, &limits);
        let mut files = Shuffled { files, seed: *seed };
        let second = ModuleGraph::from_metadata(json.as_bytes(), &mut files, &limits);
        let (Ok(first), Ok(second)) = (first, second) else {
            return Err("a valid case makes no graph".to_owned());
        };
        let reached = reached(case);
        for (place, plan) in case.plans.iter().enumerate() {
            let folder = format!("/p{place}");
            let text = |graph: &ModuleGraph| {
                let package = graph.package_in(Path::new(&folder))?;
                graph.scripts_file(package)
            };
            let (first, second) = (text(&first), text(&second));
            if first != second {
                return Err(format!("{first:?} and then {second:?}"));
            }
            if first.is_some() != reached.contains(&place) {
                return Err(format!("the graph has the wrong crates: {first:?}"));
            }
            let text = first.unwrap_or_default();
            let lines: Vec<&str> = text
                .lines()
                .filter(|line| line.starts_with("        "))
                .collect();
            if !text.is_empty() && lines != listed(plan) {
                return Err(format!("{text} for {plan:?}"));
            }
        }
        Ok(())
    });
}

#[test]
fn generated_packages_make_graphs_and_errors_of_each_kind() {
    let cases: Vec<Case> = (0..1_000)
        .map(|seed| case(&mut Source::from_seed(seed)))
        .collect();
    let valid = cases.iter().filter(|case| is_valid(case)).count();
    let shared = cases
        .iter()
        .filter(|case| is_valid(case))
        .filter(|case| {
            let reached = reached(case);
            let names: HashSet<&str> = reached.iter().map(|&at| case.plans[at].name).collect();
            names.len() < reached.len()
        })
        .count();
    assert!((400..=900).contains(&valid), "{valid} of 1,000 are valid");
    assert!(shared >= 50, "{shared} graphs hold two crates of one name");
    let with_files: Vec<&Case> = cases.iter().filter(|case| has_files(case)).collect();
    let broken = with_files.iter().filter(|case| !is_valid(case)).count();
    assert!(broken >= 100, "{broken} broken cases have files");
    assert!(
        with_files.len() >= broken + 400,
        "{} have files",
        with_files.len()
    );
}
