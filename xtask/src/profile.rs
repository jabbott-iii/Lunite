//! What `lunite` does while it runs a script, from samples of its stack that Linux's `perf` takes
//! 4,000 times a second. `cargo xtask bench` reads two things from them that `lunite` couldn't
//! measure itself without slowing the script down: the share of the time that reference counting
//! takes, and the length of the longest loop collection.
//!
//! `perf record` saves the samples of a run, and `perf script` writes them as text. For each
//! sample, that is a line with its time in seconds, a line for each function on the stack, from the
//! innermost out, and an empty line. [`Profile::from_samples`] looks in each stack for the names of
//! a few functions of `lunite-vm`. The compiler copies most of these into their callers (it inlines
//! them), so `perf` has to name inlined functions too, which it can do for the program in
//! [`Lunite::profiled`](crate::cargo::Lunite::profiled).

use std::ffi::OsString;
use std::fs::{self, File};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use crate::error::Error;
use crate::process;

/// The functions of `lunite-vm` that update reference counts, and then those that record candidates
/// for the loop collector. What they call is a part of that work, except for [`FREEING`].
const COUNTING: [&str; 16] = [
    "retain",
    "retain_both",
    "undo_retain",
    "increment",
    "shed",
    "shed_leaf",
    "shed_marked",
    "decrement",
    "decrement_counted",
    "decrement_value",
    "decrement_cell",
    "decrement_object",
    "record",
    "shed_to_candidate",
    "has_room_for_candidate",
    "make_room_for_candidate",
];

/// The function that takes a string out of the table of short strings. The `decrement` that leaves
/// a string without references calls it, but it is a part of freeing the string.
const FREEING: &str = "remove";

/// The function that runs a loop collection.
const COLLECTING: &str = "collect_loops";

/// How many recordings `perf script` reads at the same time. Each keeps a processor busy for about
/// two seconds.
const AT_ONCE: usize = 6;

/// What the samples of a run say about the work of the heap.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct Profile {
    /// The share of the samples, from 0 to 1, in which the program was updating reference counts or
    /// recording candidates for the loop collector.
    pub(crate) counting: f64,
    /// The share of the samples in which it was running a loop collection.
    pub(crate) collecting: f64,
    /// The length of the longest loop collection in milliseconds, to about 0.25 ms, the time
    /// between two samples. Two collections with no sample between them count as one.
    pub(crate) longest: f64,
}

/// What the program was doing when `perf` took a sample.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Work {
    Counting,
    Collecting,
    Other,
}

/// The arguments of `perf` that record the samples of the program named after them, and save them
/// in `data`.
///
/// They leave out what happens in the kernel, because Linux lets a user without special rights
/// record only the user's own programs, and they keep `perf` from saving a copy of the program in
/// `~/.debug`.
pub(crate) fn recorder(data: &Path) -> Vec<OsString> {
    let options = "record --quiet --no-buildid-cache --all-user --user-callchains \
                   --call-graph fp --freq 4000 --output";
    options
        .split(' ')
        .map(OsString::from)
        .chain([data.into(), OsString::from("--")])
        .collect()
}

/// Reads the profile in each of `recordings`, the files that `perf record` saved. `perf script`
/// writes the text of each to a file beside it, whose name ends in `.txt`.
///
/// # Errors
///
/// Returns [`Error::Save`] when a text can't be written, [`Error::Start`] or [`Error::Failed`] when
/// `perf script` can't start or fails, [`Error::Read`] when a text can't be read, and
/// [`Error::Output`] when one names no inlined function.
pub(crate) fn read(recordings: &[PathBuf]) -> Result<Vec<Profile>, Error> {
    recordings
        .chunks(AT_ONCE)
        .map(read_together)
        .collect::<Result<Vec<_>, _>>()
        .map(|profiles| profiles.concat())
}

/// Reads the profile in each of `recordings`, as [`read`] does, all at the same time.
fn read_together(recordings: &[PathBuf]) -> Result<Vec<Profile>, Error> {
    let mut commands = Vec::with_capacity(recordings.len());
    for data in recordings {
        let path = data.with_extension("txt");
        let text = File::create(&path).map_err(|source| Error::Save { path, source })?;
        let mut command = Command::new("perf");
        command
            .args(["script", "--fields", "time,ip,sym", "--ns", "--input"])
            .arg(data)
            .stdout(text)
            .stderr(Stdio::inherit());
        commands.push(command);
    }
    process::run_together("perf script", &mut commands)?;
    recordings
        .iter()
        .map(|data| {
            let path = data.with_extension("txt");
            fs::read_to_string(&path)
                .map_err(|source| Error::Read { path, source })
                .and_then(|text| Profile::from_samples(&text))
        })
        .collect()
}

impl Profile {
    /// Counts the samples in `text`, as `perf script` writes them.
    fn from_samples(text: &str) -> Result<Profile, Error> {
        let samples: Vec<(f64, Work)> = text.split("\n\n").filter_map(sample).collect();
        if samples.is_empty() || !text.contains(" (inlined)") {
            return Err(Error::Output {
                program: "perf script",
                problem: "no samples with inlined functions, which a `perf` built without libdw \
                          doesn't name"
                    .to_owned(),
            });
        }
        Ok(Profile {
            counting: share(&samples, Work::Counting),
            collecting: share(&samples, Work::Collecting),
            longest: longest_collection(&samples) * 1_000.0,
        })
    }
}

/// Returns the share of `samples`, from 0 to 1, in which the program was doing `wanted`.
fn share(samples: &[(f64, Work)], wanted: Work) -> f64 {
    let (mut matching, mut all) = (0.0, 0.0);
    for (_, work) in samples {
        all += 1.0;
        if *work == wanted {
            matching += 1.0;
        }
    }
    matching / all
}

/// Returns the length in seconds of the longest row of `samples` in which the program was running a
/// loop collection. Each sample stands for the time from halfway to the one before it to halfway to
/// the one after it.
fn longest_collection(samples: &[(f64, Work)]) -> f64 {
    let (mut longest, mut length) = (0.0_f64, 0.0);
    for window in samples.windows(3) {
        length = match window {
            [(before, _), (_, Work::Collecting), (after, _)] => length + (after - before) / 2.0,
            _ => 0.0,
        };
        longest = longest.max(length);
    }
    longest
}

/// Returns the time in seconds of the sample that `block` describes, and what the program was doing
/// then, or `None` when `block` isn't a sample, as after the last one.
fn sample(block: &str) -> Option<(f64, Work)> {
    let (time, stack) = block.split_once(':')?;
    time.trim().parse().ok().map(|time| (time, work(stack)))
}

/// Returns what the program was doing when its stack was `stack`.
fn work(stack: &str) -> Work {
    let functions: Vec<&str> = stack.lines().map(function).collect();
    let counts = || {
        functions
            .iter()
            .take_while(|name| **name != FREEING)
            .any(|name| COUNTING.contains(name))
    };
    if functions.contains(&COLLECTING) {
        Work::Collecting
    } else if counts() {
        Work::Counting
    } else {
        Work::Other
    }
}

/// Returns the name of the function in `frame`, a line with its address and its symbol, without its
/// path and its generic arguments.
fn function(frame: &str) -> &str {
    let symbol = frame
        .trim_start()
        .split_once(' ')
        .map_or("", |(_, symbol)| symbol);
    match symbol.strip_suffix(" (inlined)") {
        // `Vec::retain`, which isn't about counts, shows three generic arguments here, and the
        // functions of `lunite-vm` that this looks for at most one.
        Some(inlined) if inlined.contains(',') => "",
        // Such as `shed<lunite_vm::table::Table>`.
        Some(inlined) => inlined.split('<').next().unwrap_or_default(),
        // Such as `<lunite_vm::heap::Heap>::decrement_value`.
        None => symbol.rsplit("::").next().unwrap_or_default(),
    }
}

#[cfg(test)]
mod tests {
    use std::fs;
    use std::path::Path;

    use super::{
        COLLECTING, COUNTING, FREEING, Profile, Work, function, longest_collection, sample, work,
    };

    /// Returns a stack as `perf script` writes it, with `functions` from the innermost out.
    fn stack(functions: &[&str]) -> String {
        functions
            .iter()
            .map(|function| format!("\t    55d0c0a1b2c3 {function}\n"))
            .collect()
    }

    #[test]
    fn names_the_function_of_a_frame_without_its_path_and_generic_arguments() {
        for (symbol, name) in [
            ("shed (inlined)", "shed"),
            ("shed<lunite_vm::table::Table> (inlined)", "shed"),
            (
                "<lunite_vm::heap::Heap>::decrement_value",
                "decrement_value",
            ),
            (
                "<lunite_vm::arena::Arena<lunite_vm::string::Str>>::increment",
                "increment",
            ),
            (
                "retain<u32, alloc::alloc::Global, lunite_compiler::resolve::{closure_env#0}> \
                 (inlined)",
                "",
            ),
            ("main", "main"),
            ("[unknown]", "[unknown]"),
        ] {
            assert_eq!(function(&format!("\t    55d0c0a1b2c3 {symbol}")), name);
        }
        assert_eq!(function(""), "");
    }

    #[test]
    fn a_stack_with_a_counting_function_is_counting() {
        for name in COUNTING {
            let inlined = stack(&["find_mut (inlined)", &format!("{name} (inlined)"), "main"]);
            assert_eq!(work(&inlined), Work::Counting, "{name}");
        }
        assert_eq!(
            work(&stack(&["<lunite_vm::vm::Vm>::run_quickly", "main"])),
            Work::Other
        );
    }

    #[test]
    fn taking_a_dying_string_out_of_its_table_is_not_counting() {
        let decrement = "<lunite_vm::string::Strings>::decrement";
        assert_eq!(
            work(&stack(&["walk (inlined)", "remove (inlined)", decrement])),
            Work::Other
        );
        assert_eq!(
            work(&stack(&["get (inlined)", decrement, "remove (inlined)"])),
            Work::Counting
        );
    }

    #[test]
    fn everything_in_a_loop_collection_is_collecting() {
        let collecting = stack(&[
            "retain (inlined)",
            "remove (inlined)",
            "collect_loops (inlined)",
            "<lunite_vm::heap::Heap>::collect_on_schedule",
        ]);
        assert_eq!(work(&collecting), Work::Collecting);
    }

    #[test]
    fn reads_the_time_and_the_work_of_a_sample() {
        let block = format!(
            "1097448.559773182: \n{}",
            stack(&["shed (inlined)", "main"])
        );
        assert_eq!(
            sample(&block),
            Some((1_097_448.559_773_182, Work::Counting))
        );
        assert_eq!(sample("\n"), None);
        assert_eq!(sample("soon: \n"), None);
    }

    #[test]
    fn the_longest_collection_lasts_from_halfway_before_it_to_halfway_after_it() {
        let samples = [
            (0.0, Work::Other),
            (1.0, Work::Collecting),
            (2.0, Work::Counting),
            (4.0, Work::Collecting),
            (5.0, Work::Collecting),
            (7.0, Work::Other),
            (8.0, Work::Other),
        ];
        // From 3, halfway between 2 and 4, to 6, halfway between 5 and 7.
        assert_eq!(longest_collection(&samples), 3.0);
        assert_eq!(longest_collection(&samples[..3]), 1.0);
        assert_eq!(longest_collection(&samples[5..]), 0.0);
    }

    #[test]
    fn a_profile_holds_the_shares_and_the_longest_collection() {
        let blocks = [
            ("10.000", stack(&["retain (inlined)", "main"])),
            ("10.001", stack(&["collect_loops (inlined)", "main"])),
            ("10.002", stack(&["collect_loops (inlined)", "main"])),
            ("10.003", stack(&["main"])),
            ("10.004", stack(&["main"])),
        ];
        let text: String = blocks
            .iter()
            .map(|(time, stack)| format!("{time}: \n{stack}\n"))
            .collect();
        let profile = Profile::from_samples(&text).unwrap();
        assert_eq!((profile.counting, profile.collecting), (0.2, 0.4));
        assert_eq!(format!("{:.6}", profile.longest), "2.000000");
    }

    #[test]
    fn refuses_a_text_without_samples_or_without_inlined_functions() {
        let no_time = stack(&["shed (inlined)", "main"]);
        let not_inlined = format!("10.000: \n{}\n", stack(&["main"]));
        for text in [no_time, not_inlined] {
            assert_eq!(
                Profile::from_samples(&text).unwrap_err().to_string(),
                "unexpected output from `perf script`: no samples with inlined functions, which a \
                 `perf` built without libdw doesn't name"
            );
        }
    }

    #[test]
    fn the_functions_it_looks_for_are_in_the_vm() {
        let folder = Path::new(env!("CARGO_MANIFEST_DIR")).join("../crates/vm/src");
        let source: String = fs::read_dir(folder)
            .unwrap()
            .map(|entry| entry.unwrap().path())
            .filter(|path| path.is_file())
            .map(|path| fs::read_to_string(path).unwrap())
            .collect();
        for name in COUNTING.iter().chain([&FREEING, &COLLECTING]) {
            assert!(source.contains(&format!("fn {name}(")), "{name}");
        }
    }
}
