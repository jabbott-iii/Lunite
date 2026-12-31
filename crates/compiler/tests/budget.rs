//! Tests of the budget for the memory of compiling, which is what the budget of
//! [`Limits::memory`](lunite_syntax::Limits::memory) leaves beside a source's tokens and tree
//! (ADR-0109: the process of a state is bounded).

use lunite_compiler::{Error, ErrorKind, compile, resolve};
use lunite_syntax::{CompactTree, Limits, Origin, SourceId, lex, parse};

/// Reads `source` under a budget of `memory` bytes and gives it to `pass`, or returns `None` when
/// the budget is too small to read it.
fn read_within<T>(
    source: &str,
    memory: u64,
    pass: impl FnOnce(&[u8], &lunite_syntax::Lexed, &CompactTree) -> T,
) -> Option<T> {
    let bytes = source.as_bytes();
    let mut limits = Limits::default();
    limits.memory = memory;
    let lexed = lex(bytes, SourceId::new(0), Origin::String, &limits).ok()?;
    let events = parse(bytes, &lexed).ok()?;
    let tree = CompactTree::build(bytes, &lexed, &events).ok()?;
    Some(pass(bytes, &lexed, &tree))
}

/// Returns what compiling `source` under a budget of `memory` bytes gives, or `None` when the
/// budget is too small to read it.
fn compile_within(source: &str, memory: u64) -> Option<Result<(), Error>> {
    read_within(source, memory, |bytes, lexed, tree| {
        compile(bytes, lexed, tree).map(drop)
    })
}

/// Returns the smallest budget under which `source` compiles.
fn least(source: &str) -> u64 {
    let (mut low, mut high) = (0, 1_u64 << 20);
    while low < high {
        let middle = u64::midpoint(low, high);
        if compile_within(source, middle) == Some(Ok(())) {
            high = middle;
        } else {
            low = middle + 1;
        }
    }
    low
}

/// More bytes than the compiler takes for any of the sources below on top of the bound that it
/// works out from the parts of the tree, so that a budget up to as many bytes short stops it
/// wherever it takes them.
const TAKEN_LATER: u64 = 200;

#[test]
fn a_source_compiles_within_the_least_budget_it_needs_and_a_byte_less_is_refused_at_its_end() {
    for source in [
        // The parts of the tree are all that this one takes.
        "function f() end\n",
        // Each of these takes more later: two upvalues, copies of a constant's string for its use,
        // and one more copy for the value of another constant.
        "local t = {}\nreturn function() return function() return t end end\n",
        "function f()\n  local a <const> = 'text'\n  return a\nend\n",
        "function f() end\nlocal a <const> = 'text'\nlocal b <const> = 'more' + a\n",
    ] {
        let least = least(source);
        for budget in least - TAKEN_LATER..least {
            let refused = compile_within(source, budget).and_then(Result::err);
            let error = refused.unwrap_or_else(|| panic!("{source}: {budget} bytes suffice"));
            assert_eq!(error.kind, ErrorKind::OverBudget { budget }, "{source}");
            // The error is at the end of the source, on the line after its last newline.
            let end = u32::try_from(source.len()).expect("a short source");
            let lines = u32::try_from(source.lines().count()).expect("few lines");
            assert_eq!((error.span.start, error.span.end), (end, end), "{source}");
            assert_eq!((error.line, error.near), (lines + 1, None), "{source}");
        }
        assert_eq!(compile_within(source, least + 1), Some(Ok(())), "{source}");
    }
}

#[test]
fn resolving_alone_takes_the_same_budget_as_compiling() {
    let source = "local t = {}\nreturn function() return function() return t end end\n";
    let least = least(source);
    let resolved = |memory| {
        read_within(source, memory, |bytes, lexed, tree| {
            resolve(bytes, lexed, tree).map(drop).map_err(|e| e.kind)
        })
    };
    assert_eq!(resolved(least), Some(Ok(())));
    let budget = least - 1;
    assert_eq!(
        resolved(budget),
        Some(Err(ErrorKind::OverBudget { budget }))
    );
}

#[test]
fn a_source_that_the_budget_for_reading_admits_may_be_refused_when_it_is_compiled() {
    // A function in 14 bytes takes more to compile than reading them does, so a budget that leaves
    // room to read the source, and no more, gives the compiler's error.
    let source = "function f()end ".repeat(1_000);
    let budget = 176 * u64::try_from(source.len()).expect("a short source");
    assert_eq!(compile_within(&source, budget), Some(Ok(())));
    let least = least(&source);
    let error = compile_within(&source, least - 1).expect("the budget suffices to read the source");
    assert_eq!(
        error.map_err(|error| error.kind),
        Err(ErrorKind::OverBudget { budget: least - 1 })
    );
}
