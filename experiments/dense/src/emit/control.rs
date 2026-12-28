//! Writes loops, `if`, `match`, and `try`.

use std::collections::BTreeSet;

use super::{Code, Emitter, Looping, Operand, Returns, Shape, Sink, mark, variable};
use crate::Error;
use crate::ast::{Arm, Block, Expr, ExprKind, Pattern, Target};
use crate::scope::{Meaning, Scope, assigned, target_names};

impl Emitter {
    pub(super) fn for_loop(
        &mut self,
        targets: &[Target],
        values: &Expr,
        body: &Block,
    ) -> Result<(), Error> {
        self.open_loop(targets, values)?;
        self.loop_body(body)?;
        self.scopes.leave();
        Ok(())
    }

    /// Writes the header of a `for` loop, and enters the scope of its variables. The caller writes
    /// the `end` and leaves the scope.
    pub(super) fn open_loop(&mut self, targets: &[Target], values: &Expr) -> Result<(), Error> {
        let header = self.loop_values(targets.len(), values)?;
        let (mut names, patterns) = self.names_of(targets);
        // Today's Lunite refuses an assignment to a loop's variable, so a copy takes it.
        let mut copies = Vec::new();
        for (name, target) in names.iter_mut().zip(targets) {
            if let Target::Name(target) = target
                && self.assigned.contains(target)
            {
                let copy = std::mem::replace(name, format!("__{}", self.number()));
                copies.push(format!("local {copy} = {name}; "));
            }
        }
        let first = if targets.len() > 1 { "_, " } else { "" };
        self.push(&format!("for {first}{} {header} do ", names.join(", ")));
        copies.iter().for_each(|copy| self.push(copy));
        for (name, target) in patterns {
            self.declare(target, &name);
        }
        let mut names = BTreeSet::new();
        targets
            .iter()
            .for_each(|target| target_names(target, &mut names));
        self.scopes.enter(Scope::Body(names));
        Ok(())
    }

    /// The rest of a loop's header after its variables. A loop with several of them gets a
    /// value for each at every pass, after one that only says that the loop goes on.
    fn loop_values(&mut self, count: usize, values: &Expr) -> Result<String, Error> {
        let range = match &values.kind {
            ExprKind::Range(from, to) => Some((from, to)),
            _ => None,
        };
        if let Some((from, to)) = range {
            if count > 1 {
                let message =
                    format!("expected {count} values, got 1: a range gives one integer a pass");
                return Err(Error::new(values.line, message));
            }
            let codes = self.operands(&[Operand::Expr(from), Operand::Expr(to)])?;
            let ends: Vec<String> = codes.iter().map(|code| self.range_end(code)).collect();
            return Ok(format!("= {}", ends.join(", ")));
        }
        let code = self.several_results(values)?;
        if count > 1 {
            let each = self.helper("take_each");
            return Ok(format!("in {each}({count}, {})", code.text));
        }
        let iterate = self.helper("iterate");
        Ok(format!("in {iterate}({})", code.text))
    }

    fn range_end(&mut self, code: &Code) -> String {
        if code.text.bytes().all(|byte| byte.is_ascii_digit()) {
            return code.text.clone();
        }
        format!("{}({})", self.helper("int"), code.text)
    }

    /// Writes the body of a loop, and its `end`.
    fn loop_body(&mut self, body: &Block) -> Result<(), Error> {
        let label = format!("__{}", self.number());
        let outer = std::mem::replace(&mut self.looping, Looping::Direct(label.clone()));
        self.body(body, &Sink::Discard)?;
        self.looping = outer;
        if self.continued.contains(&label) {
            self.push(&format!("::{label}:: "));
        }
        self.push("end; ");
        Ok(())
    }

    pub(super) fn while_loop(&mut self, condition: &Expr, body: &Block) -> Result<(), Error> {
        let start = self.out.len();
        let condition = self.expression(condition)?;
        let statements = self.out.split_off(start);
        if statements.is_empty() {
            self.push(&format!("while {} do ", condition.text));
        } else {
            let test = condition.operand();
            self.push(&format!(
                "while true do {statements}if not {test} then break end; "
            ));
        }
        self.loop_body(body)
    }

    pub(super) fn break_loop(&mut self) {
        match self.looping {
            Looping::Outside | Looping::Direct(_) => self.push("break; "),
            Looping::Coded => self.push("do return 2 end; "),
        }
    }

    pub(super) fn continue_loop(&mut self) {
        match self.looping.clone() {
            Looping::Direct(label) => {
                self.push(&format!("goto {label}; "));
                self.continued.insert(label);
            }
            Looping::Outside | Looping::Coded => self.push("do return 3 end; "),
        }
    }

    pub(super) fn if_into(
        &mut self,
        arms: &[(Expr, Block)],
        otherwise: Option<&Block>,
        sink: &Sink,
    ) -> Result<(), Error> {
        let mut ends = 0;
        for (at, (condition, body)) in arms.iter().enumerate() {
            let start = self.out.len();
            let condition = self.expression(condition)?;
            let statements = self.out.split_off(start);
            if at > 0 && statements.is_empty() {
                self.push("else");
            } else {
                let before = if at > 0 { "else " } else { "" };
                self.push(&format!("{before}{statements}"));
                ends += 1;
            }
            self.push(&format!("if {} then ", condition.text));
            self.body(body, sink)?;
        }
        if let Some(body) = otherwise {
            self.push("else ");
            self.body(body, sink)?;
        }
        self.push(&"end; ".repeat(ends));
        Ok(())
    }

    /// Writes a `match`: each arm in a block of its own, which leaves the whole once it has run.
    pub(super) fn match_into(
        &mut self,
        value: &Expr,
        arms: &[Arm],
        line: u32,
        sink: &Sink,
    ) -> Result<(), Error> {
        let code = self.expression(value)?;
        let value = self.keep(code).text;
        let label = format!("__{}", self.number());
        self.push("do ");
        for arm in arms {
            self.push(&mark(arm.line));
            self.arm(arm, &value, &label, sink)?;
        }
        let covers_all = arms.last().is_some_and(|arm| {
            arm.guard.is_none() && matches!(arm.patterns.as_slice(), [Pattern::Name(_)])
        });
        if !covers_all {
            let no_arm = self.helper("no_arm");
            self.push(&format!("{no_arm}({value}, {line}); "));
        }
        self.push(&format!("::{label}:: end; "));
        Ok(())
    }

    fn arm(&mut self, arm: &Arm, value: &str, label: &str, sink: &Sink) -> Result<(), Error> {
        self.push("do ");
        self.scopes.enter(Scope::Body(BTreeSet::new()));
        let mut ends = 1;
        if let [pattern] = arm.patterns.as_slice() {
            self.pattern(pattern, value, &mut ends)?;
        } else {
            // None of several patterns names a value, so only whether one matches counts.
            let found = self.temporary(Some("false")).text;
            for pattern in &arm.patterns {
                self.push(&format!("if not {found} then "));
                let mut inner = 1;
                self.pattern(pattern, value, &mut inner)?;
                self.push(&format!("{found} = true; {}", "end; ".repeat(inner)));
            }
            self.push(&format!("if {found} then "));
            ends += 1;
        }
        if let Some(guard) = &arm.guard {
            let guard = self.expression(guard)?;
            self.push(&format!("if {} then ", guard.text));
            ends += 1;
        }
        self.body(&arm.body, sink)?;
        self.push(&format!("goto {label}; {}", "end; ".repeat(ends)));
        self.scopes.leave();
        Ok(())
    }

    /// Tests a value against a pattern, and names its parts. What follows runs when it matches,
    /// inside `ends` more blocks.
    fn pattern(&mut self, pattern: &Pattern, value: &str, ends: &mut usize) -> Result<(), Error> {
        match pattern {
            Pattern::Name(name) if name == "_" => {}
            Pattern::Name(name) => {
                self.push(&format!("local {} = {value}; ", variable(name)));
                self.scopes.declare(name);
            }
            Pattern::Constant(constant) => {
                let code = self.expression(constant)?.operand();
                let op = if matches!(code.as_str(), "nil" | "true" | "false") {
                    "is"
                } else {
                    "=="
                };
                self.open(&format!("{value} {op} {code}"), ends);
            }
            Pattern::Range(from, to) => {
                let (from, to) = (self.expression(from)?.text, self.expression(to)?.text);
                let within = self.helper("in_range");
                self.open(&format!("{within}({value}, {from}, {to})"), ends);
            }
            Pattern::Tuple(parts) => self.sequence("tuple", parts, value, ends)?,
            Pattern::List(parts) => self.sequence("list", parts, value, ends)?,
            Pattern::Fields(fields) => {
                let peek = self.helper("peek");
                for (key, part) in fields {
                    let held = self
                        .temporary(Some(&format!("{peek}({value}, \"{key}\")")))
                        .text;
                    self.open(&format!("{held} is not nil"), ends);
                    self.pattern(part, &held, ends)?;
                }
            }
            Pattern::Type { value: kind, parts } => {
                let code = self.expression(kind)?;
                let kind = self.keep(code).text;
                let made_by = self.helper("made_by");
                self.open(
                    &format!("{made_by}({value}, {kind}, {})", parts.len()),
                    ends,
                );
                for (at, part) in parts.iter().enumerate() {
                    if !matches!(part, Pattern::Name(name) if name == "_") {
                        let nth = self.helper("nth");
                        let held = self.temporary(Some(&format!("{nth}({value}, {at})"))).text;
                        self.pattern(part, &held, ends)?;
                    }
                }
            }
        }
        Ok(())
    }

    fn open(&mut self, test: &str, ends: &mut usize) {
        self.push(&format!("if {test} then "));
        *ends += 1;
    }

    fn sequence(
        &mut self,
        kind: &str,
        parts: &[Pattern],
        value: &str,
        ends: &mut usize,
    ) -> Result<(), Error> {
        let type_of = self.helper("type_of");
        self.open(
            &format!(
                "{type_of}({value}) == \"{kind}\" and #{value} == {}",
                parts.len()
            ),
            ends,
        );
        for (at, part) in parts.iter().enumerate() {
            if !matches!(part, Pattern::Name(name) if name == "_") {
                let held = self.temporary(Some(&format!("{value}[{at}]"))).text;
                self.pattern(part, &held, ends)?;
            }
        }
        Ok(())
    }

    /// Writes a `try`. Its body runs in a function that `pcall` calls, whose first result says how
    /// it ended: with a value, or at a `return`, a `break`, or a `continue`.
    pub(super) fn try_into(
        &mut self,
        body: &Block,
        name: Option<&str>,
        handler: &Block,
        sink: &Sink,
    ) -> Result<(), Error> {
        let (ok, how, value) = (self.number(), self.number(), self.number());
        let (ok, how, value) = (format!("__{ok}"), format!("__{how}"), format!("__{value}"));
        let pcall = self.helper("pcall");
        self.push(&format!(
            "do local {ok}, {how}, {value} = {pcall}(function() "
        ));
        let mine: Vec<String> = assigned(body)
            .into_iter()
            .filter(|name| self.scopes.find(name) == Some(Meaning::Local))
            .map(|name| variable(&name))
            .collect();
        if !mine.is_empty() {
            self.push(&format!("nonlocal {}; ", mine.join(", ")));
        }
        let returns = std::mem::replace(&mut self.returns, Returns::Coded);
        let in_loop = if self.looping == Looping::Outside {
            Looping::Outside
        } else {
            Looping::Coded
        };
        let looping = std::mem::replace(&mut self.looping, in_loop);
        self.body(body, &Sink::TryBody)?;
        (self.returns, self.looping) = (returns, looping);
        self.push(&format!("end); if not {ok} then "));
        self.scopes
            .enter(Scope::Body(name.map(str::to_owned).into_iter().collect()));
        if let Some(name) = name {
            self.push(&format!("local {} = {how}; ", variable(name)));
        }
        self.body(handler, sink)?;
        self.scopes.leave();
        self.push(&format!("elseif {how} == 1 then "));
        self.return_value(&value);
        if self.looping != Looping::Outside {
            self.push(&format!("elseif {how} == 2 then "));
            self.break_loop();
            self.push(&format!("elseif {how} == 3 then "));
            self.continue_loop();
        }
        self.push("else ");
        if *sink != Sink::Discard {
            self.give(&Code::new(value, Shape::Constant), sink);
        }
        self.push("end; end; ");
        Ok(())
    }
}
