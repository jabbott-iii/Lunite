//! Writes a script in today's Lunite.
//!
//! An expression of the dense syntax may hold what today's Lunite writes only as statements,
//! such as a `match`. So translating an expression can first write statements, which leave
//! their result in a temporary variable, and then gives the code of the expression itself. The
//! expressions before it on the same line then move to temporary variables too, so that
//! everything still runs from left to right.
//!
//! The code holds marks that say which line of the script the text after them comes from. The last
//! step turns the marks into line breaks, so an error names the right line.

mod control;
mod expression;
mod function;

use std::collections::BTreeSet;

use crate::Error;
use crate::ast::{Block, Expr, ExprKind, Stat, StatKind, Suffix, SuffixKind, Target};
use crate::scope::{Meaning, Scopes, visit_blocks};
use expression::Operand;

/// The names that a script can use without declaring them. `library.lit` defines the ones that
/// today's Lunite lacks, and `args`, the arguments of a script, is a variable of each script.
pub const LIBRARY_NAMES: &[&str] = &[
    "args",
    "assert",
    "collectgarbage",
    "coroutine",
    "debug",
    "error",
    "format",
    "getmetatable",
    "io",
    "ipairs",
    "json",
    "list",
    "map",
    "math",
    "max",
    "min",
    "next",
    "os",
    "package",
    "pairs",
    "pcall",
    "print",
    "range",
    "rawequal",
    "rawget",
    "rawlen",
    "rawset",
    "require",
    "set",
    "setmetatable",
    "str",
    "string",
    "sum",
    "table",
    "tonumber",
    "tuple",
    "type",
    "utf8",
    "warn",
    "xpcall",
];

/// The words that today's Lunite reserves and the dense syntax doesn't.
const RESERVED_TODAY: [&str; 9] = [
    "do", "elseif", "end", "function", "goto", "local", "repeat", "then", "until",
];

/// Words of both, which after a `.` are names only in the dense syntax.
const RESERVED_IN_BOTH: [&str; 14] = [
    "and", "break", "else", "false", "for", "global", "if", "in", "is", "nil", "not", "or",
    "return", "true",
];

const MARK_START: char = '\u{1}';
const MARK_END: char = '\u{2}';

/// Translates a whole script.
pub(crate) fn script(script: &Block) -> Result<String, Error> {
    let mut emitter = Emitter {
        out: String::new(),
        scopes: Scopes::new(script, LIBRARY_NAMES),
        assigned: BTreeSet::new(),
        helpers: BTreeSet::new(),
        uses_args: false,
        numbers: 0,
        needs_block: false,
        returns: Returns::Plain,
        looping: Looping::Outside,
        continued: BTreeSet::new(),
    };
    visit_blocks(script, &mut |block| {
        for stat in &block.stats {
            match &stat.kind {
                StatKind::Assign { places, .. } => {
                    places
                        .iter()
                        .for_each(|place| place_names(place, &mut emitter.assigned));
                }
                StatKind::Compound { place, .. } => place_names(place, &mut emitter.assigned),
                StatKind::Function { name, .. } => {
                    emitter.assigned.insert(name.clone());
                }
                _ => {}
            }
        }
    });
    emitter.scopes.enter_function(BTreeSet::new(), script);
    emitter.prepare_try_names(script, &BTreeSet::new());
    emitter.body(script, &Sink::Return)?;
    // The library's table of globals, which holds its versions of the standard library's names.
    let mut code = "local _ENV = __globals; ".to_owned();
    if !emitter.helpers.is_empty() {
        let names: Vec<String> = emitter
            .helpers
            .iter()
            .map(|name| format!("__{name}"))
            .collect();
        let names = names.join(", ");
        code.push_str(&format!("local {names} = {names}; "));
    }
    if emitter.uses_args {
        code.push_str("local args = [...]; ");
    }
    code.push_str(&emitter.out);
    Ok(resolve_marks(&code))
}

/// Every name that an assignment stores into.
fn place_names(place: &Expr, names: &mut BTreeSet<String>) {
    match &place.kind {
        ExprKind::Name(name) => {
            names.insert(name.clone());
        }
        ExprKind::Fields(fields) => names.extend(fields.iter().cloned()),
        ExprKind::Tuple(places) => places.iter().for_each(|place| place_names(place, names)),
        _ => {}
    }
}

/// Turns each mark into the line breaks that bring the text after it to the mark's line.
fn resolve_marks(code: &str) -> String {
    let mut text = String::with_capacity(code.len());
    let mut line = 1;
    let mut parts = code.split(MARK_START);
    text.push_str(parts.next().unwrap_or_default());
    for part in parts {
        let (target, rest) = part.split_once(MARK_END).unwrap_or(("", part));
        let target: u32 = target.parse().unwrap_or(0);
        while line < target {
            text.push('\n');
            line += 1;
        }
        text.push_str(rest);
    }
    text.push('\n');
    text
}

fn mark(line: u32) -> String {
    format!("{MARK_START}{line}{MARK_END}")
}

/// The code of an expression.
#[derive(Clone, Debug)]
struct Code {
    text: String,
    shape: Shape,
}

/// What a piece of code is, which decides where it needs parentheses.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Shape {
    /// A literal, or a temporary variable. Nothing that runs later changes its value.
    Constant,
    /// A variable or a field of `self`.
    Name,
    /// A call, which may give several results where the last of several values stands.
    Call,
    Other,
}

impl Code {
    fn new(text: impl Into<String>, shape: Shape) -> Self {
        Self {
            text: text.into(),
            shape,
        }
    }

    /// The code as an operand of an operator.
    fn operand(&self) -> String {
        match self.shape {
            Shape::Constant | Shape::Name | Shape::Call => self.text.clone(),
            Shape::Other => format!("({})", self.text),
        }
    }

    /// The code as the last of several values, where a call must give one.
    fn single(&self) -> String {
        match self.shape {
            Shape::Call => format!("({})", self.text),
            Shape::Constant | Shape::Name | Shape::Other => self.text.clone(),
        }
    }

    /// The code as what a call calls.
    fn callee(&self) -> String {
        match self.shape {
            Shape::Name | Shape::Call => self.text.clone(),
            Shape::Constant | Shape::Other => format!("({})", self.text),
        }
    }

    /// Whether reading it twice costs nothing and gives the same value.
    fn is_simple(&self) -> bool {
        matches!(self.shape, Shape::Constant | Shape::Name)
    }
}

/// Where the value of a body goes.
#[derive(Clone, Debug, PartialEq, Eq)]
enum Sink {
    Discard,
    /// The function's result.
    Return,
    /// A temporary variable, which holds nil until then.
    Store(String),
    /// The value of a `try`'s body, which runs in a function of its own.
    TryBody,
}

/// How a `return` leaves the function that it is in.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Returns {
    Plain,
    /// From the function that holds a `try`'s body, with a code that tells its caller to return.
    Coded,
}

/// How `break` and `continue` reach their loop.
#[derive(Clone, Debug, PartialEq, Eq)]
enum Looping {
    Outside,
    /// Directly, with the label at the end of the loop's body.
    Direct(String),
    /// From the function that holds a `try`'s body, with a code.
    Coded,
}

struct Emitter {
    out: String,
    scopes: Scopes,
    /// Every name that an assignment anywhere in the script stores into.
    assigned: BTreeSet<String>,
    /// The functions of `library.lit` that the code calls, without the `__` before each.
    helpers: BTreeSet<&'static str>,
    uses_args: bool,
    /// How many temporary variables and labels there are.
    numbers: u32,
    /// Whether the statement being written made a temporary variable, which then needs a block.
    needs_block: bool,
    returns: Returns,
    looping: Looping,
    /// The labels that a `continue` goes to.
    continued: BTreeSet<String>,
}

impl Emitter {
    fn push(&mut self, text: &str) {
        self.out.push_str(text);
    }

    /// The name of a function of `library.lit`.
    fn helper(&mut self, name: &'static str) -> String {
        self.helpers.insert(name);
        format!("__{name}")
    }

    fn number(&mut self) -> u32 {
        self.numbers += 1;
        self.numbers
    }

    /// Writes a new temporary variable, with a value or with nil.
    fn temporary(&mut self, value: Option<&str>) -> Code {
        let name = format!("__{}", self.number());
        match value {
            Some(value) => self.push(&format!("local {name} = {value}; ")),
            None => self.push(&format!("local {name}; ")),
        }
        self.needs_block = true;
        Code::new(name, Shape::Constant)
    }

    /// Moves a value to a temporary variable, unless it is a constant already.
    fn keep(&mut self, code: Code) -> Code {
        match code.shape {
            Shape::Constant => code,
            Shape::Name | Shape::Call | Shape::Other => self.temporary(Some(&code.text)),
        }
    }

    /// Writes the statements of a body, whose last value goes to `sink`.
    fn body(&mut self, body: &Block, sink: &Sink) -> Result<(), Error> {
        let Some((last, rest)) = body.stats.split_last() else {
            return Ok(());
        };
        for stat in rest {
            self.stat(stat, &Sink::Discard)?;
        }
        self.stat(last, sink)
    }

    fn stat(&mut self, stat: &Stat, sink: &Sink) -> Result<(), Error> {
        self.push(&mark(stat.line));
        let start = self.out.len();
        let outer = std::mem::replace(&mut self.needs_block, false);
        self.stat_in_block(stat, sink)?;
        if self.needs_block {
            self.out.insert_str(start, "do ");
            self.push("end; ");
        }
        self.needs_block = outer;
        Ok(())
    }

    fn stat_in_block(&mut self, stat: &Stat, sink: &Sink) -> Result<(), Error> {
        match &stat.kind {
            StatKind::Assign { places, values } => self.assign(places, values, stat.line),
            StatKind::Compound { place, op, value } => self.compound(place, op, value),
            StatKind::Function { name, function } => {
                let code = self.function(function, name)?;
                if self.scopes.find(name) == Some(Meaning::Field) {
                    let field = own_field(name);
                    self.push(&format!("{field} = function{code}; "));
                } else {
                    let name = variable(name);
                    self.push(&format!("function {name}{code}; "));
                }
                Ok(())
            }
            StatKind::Type(declared) => self.type_declaration(declared, stat.line),
            StatKind::Alias => Ok(()),
            StatKind::For {
                targets,
                values,
                body,
            } => self.for_loop(targets, values, body),
            StatKind::While { condition, body } => self.while_loop(condition, body),
            StatKind::Return(values) => self.return_statement(values),
            StatKind::Break => {
                self.break_loop();
                Ok(())
            }
            StatKind::Continue => {
                self.continue_loop();
                Ok(())
            }
            StatKind::Global(names) => {
                let names: Vec<String> = names.iter().map(|name| variable(name)).collect();
                self.push(&format!("global {}; ", names.join(", ")));
                Ok(())
            }
            StatKind::Nonlocal(names) => self.nonlocal(names, stat.line),
            StatKind::Expr(value) => self.value_into(value, sink),
        }
    }

    fn nonlocal(&mut self, names: &[String], line: u32) -> Result<(), Error> {
        for name in names {
            match self.scopes.find(name) {
                Some(Meaning::Upvalue) => self.push(&format!("nonlocal {}; ", variable(name))),
                Some(Meaning::Field) => {}
                _ => {
                    let message = format!("no enclosing variable for nonlocal '{name}'");
                    return Err(Error::new(line, message));
                }
            }
        }
        Ok(())
    }

    fn return_statement(&mut self, values: &[Expr]) -> Result<(), Error> {
        match values {
            [] => self.return_value("nil"),
            [value] => {
                self.value_into(value, &Sink::Return)?;
                // An `if` without an `else`, for one, may give no value.
                if is_control(value) {
                    self.return_value("nil");
                }
            }
            _ => {
                let codes = self.expressions(values)?;
                self.return_value(&format!("({})", join(&codes)));
            }
        }
        Ok(())
    }

    fn return_value(&mut self, value: &str) {
        match self.returns {
            Returns::Plain => self.push(&format!("do return {value} end; ")),
            Returns::Coded => self.push(&format!("do return 1, {value} end; ")),
        }
    }

    /// Writes an expression whose value goes to `sink`.
    fn value_into(&mut self, value: &Expr, sink: &Sink) -> Result<(), Error> {
        match &value.kind {
            ExprKind::If { arms, otherwise } => self.if_into(arms, otherwise.as_ref(), sink),
            ExprKind::Match {
                value: matched,
                arms,
            } => self.match_into(matched, arms, value.line, sink),
            ExprKind::Try {
                body,
                name,
                handler,
            } => self.try_into(body, name.as_deref(), handler, sink),
            ExprKind::Paren(inner) => self.value_into(inner, sink),
            _ => {
                let code = self.expression(value)?;
                self.give(&code, sink);
                Ok(())
            }
        }
    }

    /// Writes a value that is worked out already to `sink`.
    fn give(&mut self, code: &Code, sink: &Sink) {
        match sink {
            Sink::Discard => match code.shape {
                Shape::Call => self.push(&format!("{}; ", code.text)),
                Shape::Constant => {}
                Shape::Name | Shape::Other => {
                    self.push(&format!("do local _ = {}; end; ", code.text))
                }
            },
            Sink::Return => self.return_value(&code.single()),
            Sink::Store(name) => self.push(&format!("{name} = {}; ", code.text)),
            Sink::TryBody => self.push(&format!("do return 0, {} end; ", code.single())),
        }
    }

    fn assign(&mut self, places: &[Expr], values: &[Expr], line: u32) -> Result<(), Error> {
        match (places, values) {
            ([place], [value]) => self.assign_one(place, value),
            (_, [value]) => {
                let code = self.several_results(value)?;
                self.take_apart(places, &code)
            }
            _ if places.len() == values.len() => {
                let codes = self.expressions(values)?;
                let names: Option<Vec<String>> =
                    places.iter().map(|place| self.plain_name(place)).collect();
                if let Some(names) = names {
                    self.push(&format!("{} = {}; ", names.join(", "), join(&codes)));
                    return Ok(());
                }
                let kept: Vec<Code> = codes.into_iter().map(|code| self.keep(code)).collect();
                for (place, code) in places.iter().zip(&kept) {
                    self.store(place, code)?;
                }
                Ok(())
            }
            _ => {
                let message = format!("expected {} values, got {}", places.len(), values.len());
                Err(Error::new(line, message))
            }
        }
    }

    /// The variable that a place is, when it is one.
    fn plain_name(&self, place: &Expr) -> Option<String> {
        match &place.kind {
            ExprKind::Name(name) => match self.scopes.find(name) {
                Some(Meaning::Field | Meaning::Method) => None,
                _ => Some(variable(name)),
            },
            _ => None,
        }
    }

    fn assign_one(&mut self, place: &Expr, value: &Expr) -> Result<(), Error> {
        let ExprKind::Chain { base, suffixes } = &place.kind else {
            let code = match (&place.kind, &value.kind) {
                (ExprKind::Name(name), ExprKind::Function(function)) => {
                    let code = self.function(function, name)?;
                    Code::new(format!("function{code}"), Shape::Other)
                }
                _ => self.expression(value)?,
            };
            return self.store(place, &code);
        };
        let Some((last, before)) = suffixes.split_last() else {
            return Ok(());
        };
        let mut operands = vec![Operand::Prefix(base, before)];
        if let SuffixKind::Index(index) = &last.kind {
            operands.push(Operand::Expr(index));
        }
        operands.push(Operand::Expr(value));
        let codes = self.operands(&operands)?;
        let about = self.about(base, before);
        match (codes.as_slice(), &last.kind) {
            ([object, value], SuffixKind::Field(name)) => {
                self.store_field(object, name, value, &about, last);
            }
            ([object, index, value], _) => {
                let set = self.helper("set");
                let line = mark(last.line);
                let (object, index, value) = (&object.text, &index.text, value.single());
                self.push(&format!("{set}{line}({object}, {index}, {value}{about}); "));
            }
            _ => {}
        }
        Ok(())
    }

    fn store_field(&mut self, object: &Code, name: &str, value: &Code, about: &str, at: &Suffix) {
        if object.text == "self" && self.scopes.is_own_field(name) {
            self.push(&format!("{} = {}; ", own_field(name), value.text));
            return;
        }
        let put = self.helper("put");
        let (line, object, value) = (mark(at.line), &object.text, value.single());
        self.push(&format!(
            "{put}{line}({object}, \"{name}\", {value}{about}); "
        ));
    }

    /// Stores a value that is worked out already.
    fn store(&mut self, place: &Expr, code: &Code) -> Result<(), Error> {
        match &place.kind {
            ExprKind::Name(name) => {
                let text = match self.scopes.find(name) {
                    Some(Meaning::Field) => own_field(name),
                    Some(Meaning::Method) => {
                        let message = format!("'{name}' is a method, so it cannot be assigned");
                        return Err(Error::new(place.line, message));
                    }
                    _ => variable(name),
                };
                self.push(&format!("{text} = {}; ", code.text));
                Ok(())
            }
            ExprKind::Tuple(places) => self.take_apart(places, code),
            ExprKind::Fields(names) => {
                let object = self.keep(code.clone());
                for name in names {
                    let get = self.helper("get");
                    let field =
                        Code::new(format!("{get}({}, \"{name}\")", object.text), Shape::Call);
                    let place = Expr {
                        kind: ExprKind::Name(name.clone()),
                        line: place.line,
                    };
                    self.store(&place, &field)?;
                }
                Ok(())
            }
            ExprKind::Chain { base, suffixes } => {
                let Some((last, before)) = suffixes.split_last() else {
                    return Ok(());
                };
                let value = self.keep(code.clone());
                let about = self.about(base, before);
                match &last.kind {
                    SuffixKind::Index(index) => {
                        let codes =
                            self.operands(&[Operand::Prefix(base, before), Operand::Expr(index)])?;
                        let set = self.helper("set");
                        let line = mark(last.line);
                        let codes = join(&codes);
                        self.push(&format!("{set}{line}({codes}, {}{about}); ", value.text));
                    }
                    SuffixKind::Field(name) => {
                        let object = self.chain(base, before)?;
                        self.store_field(&object, name, &value, &about, last);
                    }
                    _ => {}
                }
                Ok(())
            }
            _ => Ok(()),
        }
    }

    /// Stores the elements of one value, or the several results of a library's function.
    fn take_apart(&mut self, places: &[Expr], code: &Code) -> Result<(), Error> {
        let take = self.helper("take");
        let call = format!("{take}({}, {})", places.len(), code.text);
        let names: Option<Vec<String>> =
            places.iter().map(|place| self.plain_name(place)).collect();
        if let Some(names) = names {
            self.push(&format!("{} = {call}; ", names.join(", ")));
            return Ok(());
        }
        let names: Vec<String> = places
            .iter()
            .map(|_| format!("__{}", self.number()))
            .collect();
        self.needs_block = true;
        self.push(&format!("local {} = {call}; ", names.join(", ")));
        for (place, name) in places.iter().zip(names) {
            self.store(place, &Code::new(name, Shape::Constant))?;
        }
        Ok(())
    }

    fn compound(&mut self, place: &Expr, op: &str, value: &Expr) -> Result<(), Error> {
        let (object, index, about) = match &place.kind {
            ExprKind::Chain { base, suffixes } => {
                let Some((last, before)) = suffixes.split_last() else {
                    return Ok(());
                };
                let mut operands = vec![Operand::Prefix(base, before)];
                let mut codes = match &last.kind {
                    SuffixKind::Index(index) => {
                        operands.push(Operand::Expr(index));
                        self.operands(&operands)?
                    }
                    _ => self.operands(&operands)?,
                };
                let index = if codes.len() > 1 { codes.pop() } else { None };
                let Some(object) = codes.pop() else {
                    return Ok(());
                };
                let object = if object.text == "self" {
                    object
                } else {
                    self.keep(object)
                };
                let index = index.map(|index| self.keep(index));
                (object, index, self.about(base, before))
            }
            _ => (Code::new("", Shape::Name), None, String::new()),
        };
        let field = |suffix: &Suffix| match &suffix.kind {
            SuffixKind::Field(name) => Some(name.clone()),
            _ => None,
        };
        let last = match &place.kind {
            ExprKind::Chain { suffixes, .. } => suffixes.last(),
            _ => None,
        };
        let old = match (last, &index) {
            (None, _) => self.expression(place)?,
            (Some(last), Some(index)) => {
                let at = self.helper("at");
                let line = mark(last.line);
                let text = format!("{at}{line}({}, {}{about})", object.text, index.text);
                Code::new(text, Shape::Call)
            }
            (Some(last), None) => {
                let name = field(last).unwrap_or_default();
                self.field(&object, &name, &about, last.line)
            }
        };
        if op == "??" {
            self.push(&format!("if {} is nil then ", old.operand()));
        }
        let new = self.expression(value)?;
        let new = match op {
            "??" => new,
            _ => Code::new(
                format!("{} {op} {}", old.operand(), new.operand()),
                Shape::Other,
            ),
        };
        match (last, &index) {
            (None, _) => self.store(place, &new)?,
            (Some(last), Some(index)) => {
                let set = self.helper("set");
                let line = mark(last.line);
                let (object, index, new) = (&object.text, &index.text, new.single());
                self.push(&format!("{set}{line}({object}, {index}, {new}{about}); "));
            }
            (Some(last), None) => {
                let name = field(last).unwrap_or_default();
                self.store_field(&object, &name, &new, &about, last);
            }
        }
        if op == "??" {
            self.push("end; ");
        }
        Ok(())
    }

    /// Declares the names of a target as variables, and gives them their values.
    fn declare(&mut self, target: &Target, value: &str) {
        match target {
            Target::Name(name) => self.push(&format!("local {} = {value}; ", variable(name))),
            Target::Tuple(targets) => {
                let (names, patterns) = self.names_of(targets);
                let take = self.helper("take");
                let count = targets.len();
                self.push(&format!(
                    "local {} = {take}({count}, {value}); ",
                    names.join(", ")
                ));
                for (name, target) in patterns {
                    self.declare(target, &name);
                }
            }
            Target::Fields(fields) => {
                let get = self.helper("get");
                let object = format!("__{}", self.number());
                self.push(&format!("local {object} = {value}; "));
                for field in fields {
                    let name = variable(field);
                    self.push(&format!("local {name} = {get}({object}, \"{field}\"); "));
                }
            }
        }
    }

    /// A variable for each target, with those that hold a pattern still to take apart.
    fn names_of<'a>(&mut self, targets: &'a [Target]) -> (Vec<String>, Vec<(String, &'a Target)>) {
        let mut patterns = Vec::new();
        let names = targets.iter().map(|target| match target {
            Target::Name(name) => variable(name),
            Target::Tuple(_) | Target::Fields(_) => {
                self.numbers += 1;
                let name = format!("__{}", self.numbers);
                patterns.push((name.clone(), target));
                name
            }
        });
        (names.collect(), patterns)
    }
}

/// A script's variable, as today's Lunite can name it.
fn variable(name: &str) -> String {
    if RESERVED_TODAY.contains(&name) {
        format!("__{name}")
    } else {
        name.to_owned()
    }
}

/// A field of `self`, which has it for certain.
fn own_field(name: &str) -> String {
    format!("self{}", field_suffix(name))
}

/// `.name`, or `["name"]` for a word that today's Lunite reserves.
fn field_suffix(name: &str) -> String {
    if RESERVED_TODAY.contains(&name) || RESERVED_IN_BOTH.contains(&name) {
        format!("[\"{name}\"]")
    } else {
        format!(".{name}")
    }
}

/// Several values, the last of which gives only one result.
fn join(codes: &[Code]) -> String {
    let last = codes.len().saturating_sub(1);
    let texts = codes.iter().enumerate();
    let texts = texts.map(|(at, code)| {
        if at == last {
            code.single()
        } else {
            code.text.clone()
        }
    });
    texts.collect::<Vec<_>>().join(", ")
}

/// Whether an expression is written as statements that give their value to a [`Sink`].
fn is_control(value: &Expr) -> bool {
    match &value.kind {
        ExprKind::If { .. } | ExprKind::Match { .. } | ExprKind::Try { .. } => true,
        ExprKind::Paren(inner) => is_control(inner),
        _ => false,
    }
}
