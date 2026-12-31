//! The memory that compiling takes: a bound on it, which a source's compact tree gives before the
//! compiler fills a single list, and the budget that the bound is taken from.
//!
//! The resolver and the code generator fill dozens of lists, maps, and stacks, none of which can
//! say that the system refused it memory. So the compiler works out first how much they hold at
//! most, from how many statements, expressions, and other parts of each kind the tree has. It takes
//! that from what the source's tokens and its tree leave of the budget that the source was lexed
//! under, and asks the system for it. Two things grow with more than the tree's parts, so the
//! resolver takes their bytes as it finds them: the upvalues of a name used many functions in, and
//! the copies of a constant's string. An error copies the token that it is near, which may be as
//! long as the source, so the source's length is in the bound too.
//!
//! Each weight below is what the costliest source found takes for each part of its kind, rounded
//! up. The [compiler spec] gives the measurements.
//!
//! [compiler spec]: https://github.com/jabbott-iii/Lunite/blob/main/docs/specs/compiler.md#the-memory-of-compiling

use std::hint;

use lunite_syntax::compact::{ExprKind, StatKind, Vararg};
use lunite_syntax::{CompactTree, Lexed, Span};

use crate::error::{Error, ErrorKind};

/// The bytes for each function body.
const FUNCTION: u64 = 1_400;

/// The bytes for each statement.
const STATEMENT: u64 = 200;

/// The bytes for each expression.
const EXPRESSION: u64 = 100;

/// The bytes for an expression that reads a name, on top of [`EXPRESSION`].
const READ: u64 = 130;

/// The bytes for a field or an index that an expression reads, on top of [`EXPRESSION`].
const ACCESS: u64 = 250;

/// The bytes for a call, on top of its statement or its expression.
const CALL: u64 = 140;

/// The bytes for each name that a statement or a function declares.
const DECLARED_NAME: u64 = 500;

/// The bytes for each variable that an assignment assigns to.
const TARGET: u64 = 380;

/// The bytes for each branch of an `if` statement.
const BRANCH: u64 = 210;

/// The bytes for a `goto`, a `break`, or a label, on top of [`STATEMENT`].
const JUMP: u64 = 310;

/// The bytes for each field of a table constructor, each comparison of a chain, and each part of
/// an f-string.
const ELEMENT: u64 = 170;

/// The bytes for each byte of a name or a string.
const TEXT: u64 = 5;

/// The bytes for each upvalue of each function, on top of its name's.
pub(crate) const UPVALUE: u64 = 100;

/// How many copies of a constant's string each name that stands for it takes at most: the one that
/// waits until the code generator knows where the value goes, and the two that a function keeps, in
/// its list of constants and in the map that finds a constant in that list. The name in the
/// constant's declaration is counted as the others are, though it takes none.
pub(crate) const CONSTANT_COPIES: u64 = 3;

/// The bytes asked of the system on top of those taken, which no budget holds, because they are at
/// most this many whatever the source holds: about 5,500 that every source takes, up to 68,000 for
/// the stacks of a source that nests functions or blocks as deep as the parser lets it, and those
/// of a map that doubles for one element more.
const STEP: u64 = 98_304;

/// What compiling a source has taken of the budget that the source was lexed under.
#[derive(Debug)]
pub(crate) struct Budget {
    /// The budget, which an error names.
    budget: u64,
    /// The bytes of it that the source's tokens and its tree leave.
    left: u64,
    /// The bytes that the compiler has taken.
    taken: u64,
    /// The end of the source, where an error points.
    end: Span,
    /// The line of `end`.
    line: u32,
}

impl Budget {
    /// Takes what compiling the source with the tokens `lexed` and the compact tree `tree` holds at
    /// most, by the tree's parts, and returns the budget, from which the resolver takes the rest.
    pub(crate) fn new(lexed: &Lexed, tree: &CompactTree) -> Result<Self, Error> {
        let end = tree.eof();
        let mut budget = Self {
            budget: lexed.budget(),
            left: lexed.budget().saturating_sub(tree.charge()),
            taken: 0,
            end,
            line: tree.lines().line_col(end.start).0,
        };
        budget.take(bound(tree)).map(|()| budget)
    }

    /// Takes `bytes` more, or returns [`ErrorKind::OverBudget`] when the budget leaves less, and
    /// [`ErrorKind::OutOfMemory`] when the system does.
    pub(crate) fn take(&mut self, bytes: u64) -> Result<(), Error> {
        self.taken = self.taken.saturating_add(bytes);
        if self.taken > self.left {
            let budget = self.budget;
            return Err(self.refused(ErrorKind::OverBudget { budget }));
        }
        self.ask(bytes)
    }

    /// Returns [`ErrorKind::OutOfMemory`] when the system can't give every byte taken so far. The
    /// code generator fills its lists after the resolver has taken the last of them.
    pub(crate) fn ask_for_all(&self) -> Result<(), Error> {
        self.ask(self.taken)
    }

    /// Asks the system for `bytes` at once and gives them back, so that the lists they are for find
    /// room.
    fn ask(&self, bytes: u64) -> Result<(), Error> {
        let mut whole: Vec<u8> = Vec::new();
        let bytes = usize::try_from(bytes.saturating_add(STEP)).unwrap_or(usize::MAX);
        let asked = whole.try_reserve_exact(bytes);
        // The compiler may leave out an allocation that nothing looks at.
        hint::black_box(&whole);
        asked.map_err(|_| self.refused(ErrorKind::OutOfMemory))
    }

    /// Returns the error of `kind`, which points at the end of the source.
    fn refused(&self, kind: ErrorKind) -> Error {
        Error {
            kind,
            span: self.end,
            line: self.line,
            near: None,
        }
    }
}

/// Returns the most bytes that compiling the source of `tree` holds at once, apart from [`STEP`]
/// and from what the resolver takes as it finds it.
fn bound(tree: &CompactTree) -> u64 {
    let functions = tree.functions().iter().map(|function| {
        let table = usize::from(matches!(function.vararg, Some(Vararg::Named(_))));
        FUNCTION.saturating_add(each(tree[function.params].len() + table, DECLARED_NAME))
    });
    let statements = tree
        .statements()
        .iter()
        .map(|stat| STATEMENT.saturating_add(statement(tree, stat.kind)));
    let expressions = tree
        .expressions()
        .iter()
        .map(|expr| EXPRESSION.saturating_add(expression(tree, expr.kind)));
    functions
        .chain(statements)
        .chain(expressions)
        .chain([
            each(tree.parts().len(), ELEMENT),
            each(tree.text().len(), TEXT),
            u64::from(tree.eof().start),
        ])
        .fold(0, u64::saturating_add)
}

/// Returns the bytes that a statement of `kind` takes on top of [`STATEMENT`], apart from those of
/// the statements, expressions, and functions in it.
fn statement(tree: &CompactTree, kind: StatKind) -> u64 {
    match kind {
        StatKind::Assign { targets, .. } => each(tree[targets].len(), TARGET),
        StatKind::Call(_) => CALL,
        StatKind::Label(_) | StatKind::Break | StatKind::Goto(_) => JUMP,
        StatKind::If { branches, .. } => each(tree[branches].len(), BRANCH),
        StatKind::NumericFor { .. }
        | StatKind::LocalFunction { .. }
        | StatKind::GlobalFunction { .. } => DECLARED_NAME,
        StatKind::GenericFor { names, .. }
        | StatKind::Function { path: names, .. }
        | StatKind::Nonlocal(names) => each(tree[names].len(), DECLARED_NAME),
        StatKind::Local { names, .. } | StatKind::Global { names, .. } => {
            each(tree[names].len(), DECLARED_NAME)
        }
        StatKind::Do(_)
        | StatKind::While { .. }
        | StatKind::Repeat { .. }
        | StatKind::GlobalAll { .. }
        | StatKind::Return(_) => 0,
    }
}

/// Returns the bytes that an expression of `kind` takes on top of [`EXPRESSION`], apart from those
/// of the expressions and functions in it, and of the parts of an f-string.
fn expression(tree: &CompactTree, kind: ExprKind) -> u64 {
    match kind {
        ExprKind::Name(_) => READ,
        ExprKind::Field { .. } | ExprKind::Index { .. } => ACCESS,
        ExprKind::Call(_) => CALL,
        ExprKind::Compare { rest, .. } => each(tree[rest].len(), ELEMENT),
        ExprKind::Table(fields) => each(tree[fields].len(), ELEMENT),
        ExprKind::Nil
        | ExprKind::True
        | ExprKind::False
        | ExprKind::Number(_)
        | ExprKind::String(_)
        | ExprKind::Vararg
        | ExprKind::Paren(_)
        | ExprKind::Binary { .. }
        | ExprKind::Unary { .. }
        | ExprKind::Conditional { .. }
        | ExprKind::Function(_)
        | ExprKind::List(_)
        | ExprKind::Tuple(_)
        | ExprKind::FString(_) => 0,
    }
}

/// Returns the bytes of `count` parts of `weight` bytes each.
pub(crate) fn each(count: usize, weight: u64) -> u64 {
    u64::try_from(count)
        .unwrap_or(u64::MAX)
        .saturating_mul(weight)
}

#[cfg(test)]
mod tests {
    use lunite_syntax::{Limits, Origin, SourceId, lex, parse};

    use super::*;
    use crate::TopLevel;
    use crate::resolve::resolve;

    /// Returns the tokens and the compact tree of `source`, read without a budget.
    fn read(source: &str) -> (Lexed, CompactTree) {
        let bytes = source.as_bytes();
        let lexed = lex(bytes, SourceId::new(0), Origin::String, &Limits::trusted()).unwrap();
        let events = parse(bytes, &lexed).unwrap();
        let tree = CompactTree::build(bytes, &lexed, &events).unwrap();
        (lexed, tree)
    }

    /// Returns the bound of the source whose compact tree is `tree`, without the byte for each byte
    /// of the source.
    fn parts(tree: &CompactTree) -> u64 {
        bound(tree) - u64::from(tree.eof().start)
    }

    #[test]
    fn a_bound_adds_up_the_weight_of_each_part_of_the_tree() {
        let cases = [
            ("", 0),
            // An assignment: a statement, a target, a number, and the byte of `x`.
            ("x = 1", 200 + 380 + 100 + 5),
            ("x, y = 1, 2", 200 + 2 * 380 + 2 * 100 + 2 * 5),
            // A call: a statement, the call, and the read of `f`.
            ("f()", 200 + 140 + 100 + 130 + 5),
            ("return f(), a.b, a[1]", {
                let call = 100 + 140 + 100 + 130 + 5;
                let field = 100 + 250 + 100 + 130 + 2 * 5;
                let index = 100 + 250 + 100 + 130 + 5 + 100;
                200 + call + field + index
            }),
            ("::a:: goto a", 2 * (200 + 310 + 5)),
            // The `while`, the `break`, and `true`.
            ("while true do break end", 200 + 200 + 310 + 100),
            ("repeat until nil", 200 + 100),
            ("do end", 200),
            (
                "if a then elseif b then else end",
                200 + 2 * 210 + 2 * (100 + 130 + 5),
            ),
            ("for i = 0, 1 do end", 200 + 500 + 2 * 100 + 5),
            ("for k, v in a do end", 200 + 2 * 500 + 100 + 130 + 3 * 5),
            // A function statement declares each name of its path.
            ("function a.b() end", 200 + 2 * 500 + 1_400 + 2 * 5),
            (
                "local function f(p, ...t) end",
                200 + 500 + 1_400 + 2 * 500 + 3 * 5,
            ),
            ("global function f(...) end", 200 + 500 + 1_400 + 5),
            ("local a, b = 1", 200 + 2 * 500 + 100 + 2 * 5),
            ("global a, b", 200 + 2 * 500 + 2 * 5),
            ("global *", 200),
            (
                "return a < 1 <= 2",
                200 + 100 + 2 * 170 + 100 + 130 + 5 + 2 * 100,
            ),
            (
                "return {1, k = 2, [3] = 4}",
                200 + 100 + 3 * 170 + 4 * 100 + 5,
            ),
            // The parts of an f-string are its text and its fields, a format spec's among them.
            (
                "return f\"text{a:>{b}}\"",
                200 + 100 + 4 * 170 + 2 * (100 + 130 + 5) + 4 * 5 + 5,
            ),
            ("return 'text'", 200 + 100 + 4 * 5),
            ("return ...", 200 + 100),
            ("return (-1 + false)", 200 + 5 * 100),
            ("return 1 if true else 2, [1], (1, 2)", 200 + 9 * 100),
            ("return function() end", 200 + 100 + 1_400),
        ];
        for (source, expected) in cases {
            let (_, tree) = read(source);
            assert_eq!(parts(&tree), expected, "{source}");
        }
        // A `nonlocal` declaration needs a function around it, and the tree keeps the word, which
        // is a name everywhere else, among its names.
        let (_, tree) = read("local a function f() nonlocal a end");
        let function = 200 + 500 + 1_400 + 200 + 500;
        assert_eq!(parts(&tree), 200 + 500 + function + (3 + 8) * 5);
    }

    #[test]
    fn a_bound_holds_a_copy_of_the_longest_token_a_source_can_have() {
        // A comment is in no part of the tree, and neither is a numeral's text.
        let (_, tree) = read("");
        assert_eq!(bound(&tree), 0);
        let (_, tree) = read("--comment");
        assert_eq!(bound(&tree), 9);
        let (_, tree) = read("return 0x000001");
        assert_eq!(bound(&tree), 200 + 100 + 15);
    }

    #[test]
    fn takes_what_the_tokens_and_the_tree_leave_of_the_budget_and_no_byte_more() {
        let source = b"function f() end\n";
        let (_, tree) = read("function f() end\n");
        let whole = tree.charge() + bound(&tree);
        // Building the tree holds the events and the builder's own lists too, which take less than
        // compiling a function does.
        for (memory, left) in [(whole + 7, Some(7)), (whole, Some(0)), (whole - 1, None)] {
            let mut limits = Limits::default();
            limits.memory = memory;
            let lexed = lex(source, SourceId::new(0), Origin::String, &limits).unwrap();
            let events = parse(source, &lexed).unwrap();
            let tree = CompactTree::build(source, &lexed, &events).unwrap();
            let refused = Error {
                kind: ErrorKind::OverBudget { budget: memory },
                span: tree.eof(),
                line: 2,
                near: None,
            };
            match (Budget::new(&lexed, &tree), left) {
                (Ok(mut budget), Some(left)) => {
                    assert_eq!(budget.take(left), Ok(()));
                    assert_eq!(budget.ask_for_all(), Ok(()));
                    assert_eq!(budget.take(1), Err(refused));
                }
                (budget, _) => assert_eq!(budget.err(), Some(refused)),
            }
        }
    }

    /// Returns the bytes that the resolver takes for `source` on top of the bound of its tree.
    fn resolved(source: &str) -> u64 {
        let (lexed, tree) = read(source);
        let mut budget = Budget::new(&lexed, &tree).unwrap();
        resolve(
            source.as_bytes(),
            &lexed,
            &tree,
            TopLevel::Locals,
            &mut budget,
        )
        .unwrap();
        budget.taken - bound(&tree)
    }

    #[test]
    fn the_resolver_takes_the_bytes_of_each_upvalue_and_of_each_copy_of_a_constant_s_string() {
        let cases = [
            ("local abc = {} return abc", 0),
            // Each function between the variable and its use holds an upvalue of its own, however
            // often it uses the name.
            ("local abc = {} function f() return abc, abc end", 100 + 3),
            (
                "local abc = {} function f() return function() return abc end end",
                2 * (100 + 3),
            ),
            // Only a string has bytes to copy: three times for each name that stands for it, its
            // declaration's among them, and once for the value of another constant.
            ("local a <const> = 1 return a, a", 0),
            ("local a <const> = 'text' return a, a", 3 * 3 * 4),
            (
                "local a <const> = 'text' local b <const> = a",
                3 * 3 * 4 + 4,
            ),
        ];
        for (source, expected) in cases {
            assert_eq!(resolved(source), expected, "{source}");
        }
    }

    #[test]
    fn an_error_says_that_the_system_has_no_room_for_what_is_taken() {
        let (lexed, tree) = read("x = 1");
        let mut budget = Budget::new(&lexed, &tree).unwrap();
        // No system has this many bytes, which the limits of trusted code allow.
        let refused = budget.take(u64::MAX / 2).unwrap_err();
        assert_eq!(refused.kind, ErrorKind::OutOfMemory);
        assert_eq!((refused.span, refused.line), (tree.eof(), 1));
        assert_eq!(budget.ask_for_all(), Err(refused));
    }
}
