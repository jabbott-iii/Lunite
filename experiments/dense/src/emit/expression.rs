//! Writes expressions.

use super::{
    Code, Emitter, Looping, Shape, Sink, field_suffix, is_control, join, mark, own_field, variable,
};
use crate::Error;
use crate::ast::{Arg, Clause, Comparison, Expr, ExprKind, Field, Piece, Suffix, SuffixKind};
use crate::scope::{Meaning, for_each_child};

/// One of the values that an operation needs, in the order they are worked out.
#[derive(Clone, Copy)]
pub(super) enum Operand<'a> {
    Expr(&'a Expr),
    /// A chain without its last suffixes.
    Prefix(&'a Expr, &'a [Suffix]),
}

/// Whether code around the first suffix of a chain already tests what a `?.` or a `?[` tests.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum First {
    Untested,
    Tested,
}

impl Emitter {
    pub(super) fn expression(&mut self, value: &Expr) -> Result<Code, Error> {
        match &value.kind {
            ExprKind::Nil => Ok(Code::new("nil", Shape::Constant)),
            ExprKind::True => Ok(Code::new("true", Shape::Constant)),
            ExprKind::False => Ok(Code::new("false", Shape::Constant)),
            ExprKind::Number(text) => Ok(Code::new(text, Shape::Constant)),
            ExprKind::String(pieces) => self.string(pieces),
            ExprKind::Name(name) => self.name(name, value.line),
            ExprKind::Function(function) => {
                let code = self.function(function, "fn")?;
                Ok(Code::new(format!("function{code}"), Shape::Other))
            }
            ExprKind::If { .. } | ExprKind::Match { .. } | ExprKind::Try { .. } => {
                let result = self.temporary(None);
                self.value_into(value, &Sink::Store(result.text.clone()))?;
                Ok(result)
            }
            ExprKind::Choice {
                then,
                condition,
                otherwise,
            } => self.choice(then, condition, otherwise),
            ExprKind::Binary { op, left, right } => {
                let codes = self.operands(&[Operand::Expr(left), Operand::Expr(right)])?;
                let line = mark(value.line);
                let texts: Vec<String> = codes.iter().map(Code::operand).collect();
                Ok(Code::new(
                    texts.join(&format!(" {line}{op} ")),
                    Shape::Other,
                ))
            }
            ExprKind::Unary { op, value: inner } => {
                let code = self.expression(inner)?;
                Ok(Code::new(format!("{op} {}", code.operand()), Shape::Other))
            }
            ExprKind::And(left, right) => self.either(left, right, "and"),
            ExprKind::Or(left, right) => self.either(left, right, "or"),
            ExprKind::Coalesce(left, right) => self.coalesce(left, right),
            ExprKind::Compare { first, rest } => self.comparison(first, rest),
            ExprKind::Range(from, to) => {
                let codes = self.operands(&[Operand::Expr(from), Operand::Expr(to)])?;
                let range = self.helper("range");
                Ok(Code::new(format!("{range}({})", join(&codes)), Shape::Call))
            }
            ExprKind::Chain { base, suffixes } => self.chain(base, suffixes),
            ExprKind::Paren(inner) => self.expression(inner),
            ExprKind::List(items) => {
                let items = join(&self.expressions(items)?);
                // `[[` starts a string in today's Lunite.
                let space = if items.starts_with('[') { " " } else { "" };
                Ok(Code::new(format!("[{space}{items}]"), Shape::Other))
            }
            ExprKind::Tuple(items) => {
                let codes = self.expressions(items)?;
                let comma = if codes.len() == 1 { "," } else { "" };
                Ok(Code::new(
                    format!("({}{comma})", join(&codes)),
                    Shape::Other,
                ))
            }
            ExprKind::Map(entries) => self.map(entries),
            ExprKind::Fields(_) => Err(Error::new(value.line, "a map gives each key a value")),
            ExprKind::ListOf { item, clauses } => self.list_of(item, clauses),
            ExprKind::MapOf {
                key,
                value,
                clauses,
            } => self.map_of(key, value, clauses),
            ExprKind::Each {
                function,
                values,
                keep,
            } => {
                let codes = self.operands(&[Operand::Expr(function), Operand::Expr(values)])?;
                let each = self.helper(if *keep { "keep" } else { "each" });
                let line = mark(value.line);
                Ok(Code::new(
                    format!("{each}{line}({})", join(&codes)),
                    Shape::Call,
                ))
            }
        }
    }

    pub(super) fn expressions(&mut self, values: &[Expr]) -> Result<Vec<Code>, Error> {
        let operands: Vec<Operand<'_>> = values.iter().map(Operand::Expr).collect();
        self.operands(&operands)
    }

    /// Works out several values from left to right. When one of them writes statements, those
    /// before it move to temporary variables, which come first.
    pub(super) fn operands(&mut self, operands: &[Operand<'_>]) -> Result<Vec<Code>, Error> {
        let mut codes: Vec<Code> = Vec::with_capacity(operands.len());
        for operand in operands {
            let start = self.out.len();
            let code = match operand {
                Operand::Expr(value) => self.expression(value)?,
                Operand::Prefix(base, suffixes) => self.chain(base, suffixes)?,
            };
            if self.out.len() > start {
                let statements = self.out.split_off(start);
                codes = codes.into_iter().map(|code| self.keep(code)).collect();
                self.push(&statements);
            }
            codes.push(code);
        }
        Ok(codes)
    }

    fn name(&mut self, name: &str, line: u32) -> Result<Code, Error> {
        match self.scopes.find(name) {
            Some(Meaning::Library) if name == "args" => {
                self.uses_args = true;
                Ok(Code::new("args", Shape::Name))
            }
            Some(Meaning::Local | Meaning::Upvalue | Meaning::Global | Meaning::Library) => {
                Ok(Code::new(variable(name), Shape::Name))
            }
            Some(Meaning::Field) => Ok(Code::new(own_field(name), Shape::Name)),
            Some(Meaning::Method) => {
                let bind = self.helper("bind");
                Ok(Code::new(format!("{bind}(self, \"{name}\")"), Shape::Call))
            }
            None => Err(undeclared(name, line)),
        }
    }

    fn string(&mut self, pieces: &[Piece]) -> Result<Code, Error> {
        if let [Piece::Text(text)] = pieces {
            return Ok(Code::new(format!("\"{text}\""), Shape::Constant));
        }
        let mut values = Vec::new();
        fields_of(pieces, &mut values);
        let mut codes = self.expressions_of(&values)?.into_iter();
        let text = self.format_text(pieces, &mut codes);
        Ok(Code::new(format!("f\"{text}\""), Shape::Other))
    }

    fn expressions_of(&mut self, values: &[&Expr]) -> Result<Vec<Code>, Error> {
        let operands: Vec<Operand<'_>> = values.iter().map(|value| Operand::Expr(value)).collect();
        self.operands(&operands)
    }

    /// The text of a string with fields, as an f-string holds it.
    fn format_text(&mut self, pieces: &[Piece], codes: &mut dyn Iterator<Item = Code>) -> String {
        let mut text = String::new();
        for piece in pieces {
            match piece {
                Piece::Text(plain) => text.push_str(&double_braces(plain)),
                Piece::Field(field) => {
                    text.push_str(
                        field
                            .shown
                            .as_deref()
                            .map(double_braces)
                            .unwrap_or_default()
                            .as_str(),
                    );
                    let code = codes.next().map(|code| code.text).unwrap_or_default();
                    text.push_str(&self.field_text(field, &code, codes));
                }
            }
        }
        text
    }

    fn field_text(
        &mut self,
        field: &Field,
        code: &str,
        codes: &mut dyn Iterator<Item = Code>,
    ) -> String {
        let as_repr = field.repr || (field.shown.is_some() && field.spec.is_none());
        let value = match (as_repr, &field.spec) {
            (true, _) => format!("{}({code})", self.helper("repr")),
            (false, None) => format!("{}({code})", self.helper("str")),
            (false, Some(_)) => code.to_owned(),
        };
        match &field.spec {
            None => format!("{{({value})}}"),
            Some(spec) => {
                let mut text = String::new();
                for piece in spec {
                    match piece {
                        Piece::Text(plain) => text.push_str(plain),
                        Piece::Field(inner) => {
                            let code = codes.next().map(|code| code.text).unwrap_or_default();
                            text.push_str(&self.field_text(inner, &code, codes));
                        }
                    }
                }
                format!("{{({value}):{text}}}")
            }
        }
    }

    fn choice(&mut self, then: &Expr, condition: &Expr, otherwise: &Expr) -> Result<Code, Error> {
        if !writes_statements(then) && !writes_statements(otherwise) {
            let condition = self.expression(condition)?;
            let then = self.expression(then)?;
            let otherwise = self.expression(otherwise)?;
            let (then, condition, otherwise) =
                (then.operand(), condition.operand(), otherwise.operand());
            return Ok(Code::new(
                format!("({then} if {condition} else {otherwise})"),
                Shape::Other,
            ));
        }
        let condition = self.expression(condition)?;
        let result = self.temporary(None);
        let sink = Sink::Store(result.text.clone());
        self.push(&format!("if {} then ", condition.text));
        self.value_into(then, &sink)?;
        self.push("else ");
        self.value_into(otherwise, &sink)?;
        self.push("end; ");
        Ok(result)
    }

    /// `a and b` or `a or b`.
    fn either(&mut self, left: &Expr, right: &Expr, op: &str) -> Result<Code, Error> {
        let left = self.expression(left)?;
        if !writes_statements(right) {
            let right = self.expression(right)?;
            let text = format!("{} {op} {}", left.operand(), right.operand());
            return Ok(Code::new(text, Shape::Other));
        }
        let result = self.temporary(Some(&left.text));
        let not = if op == "or" { "not " } else { "" };
        self.push(&format!("if {not}{} then ", result.text));
        self.only_when(right, &result)?;
        Ok(result)
    }

    fn coalesce(&mut self, left: &Expr, right: &Expr) -> Result<Code, Error> {
        let left = self.expression(left)?;
        if writes_statements(right) {
            let result = self.temporary(Some(&left.text));
            self.push(&format!("if {} is nil then ", result.text));
            self.only_when(right, &result)?;
            return Ok(result);
        }
        let right = self.expression(right)?.operand();
        Ok(self.unless_nil(&left, |value| value.operand(), &right))
    }

    /// Writes the value of `right` to `result` and ends the `if` around it.
    fn only_when(&mut self, right: &Expr, result: &Code) -> Result<(), Error> {
        // The value that the variable holds must not stay when `right` gives none.
        if is_control(right) {
            self.push(&format!("{} = nil; ", result.text));
        }
        self.value_into(right, &Sink::Store(result.text.clone()))?;
        self.push("end; ");
        Ok(())
    }

    /// Code that gives `then` of a value, or `otherwise` when the value is nil.
    fn unless_nil(
        &mut self,
        value: &Code,
        then: impl FnOnce(&Code) -> String,
        otherwise: &str,
    ) -> Code {
        let text = if value.is_simple() {
            format!(
                "({} if {} is not nil else {otherwise})",
                then(value),
                value.text
            )
        } else {
            let held = Code::new(format!("{}()", self.helper("held")), Shape::Call);
            let hold = self.helper("hold");
            format!(
                "({} if {hold}({}) else {otherwise})",
                then(&held),
                value.text
            )
        };
        Code::new(text, Shape::Other)
    }

    fn comparison(&mut self, first: &Expr, rest: &[(Comparison, Expr)]) -> Result<Code, Error> {
        let plain = rest
            .iter()
            .all(|(op, _)| matches!(op, Comparison::Plain(_)));
        if plain {
            let mut operands = vec![Operand::Expr(first)];
            operands.extend(rest.iter().map(|(_, value)| Operand::Expr(value)));
            let codes = self.operands(&operands)?;
            let mut text = codes[0].operand();
            for ((op, _), code) in rest.iter().zip(&codes[1..]) {
                if let Comparison::Plain(op) = op {
                    text.push_str(&format!(" {op} {}", code.operand()));
                }
            }
            return Ok(Code::new(text, Shape::Other));
        }
        if let [(op, right)] = rest {
            return self.one_comparison(Operand::Expr(first), *op, right);
        }
        // `a < b in c` compares pairs, works each value out once, and stops at the first
        // that fails.
        let first = self.expression(first)?;
        let mut left = self.keep(first);
        let result = self.temporary(Some("true"));
        for (op, right) in rest {
            self.push(&format!("if {} then ", result.text));
            let code = self.expression(right)?;
            let right = self.keep(code);
            let test = self.test(&left, *op, &right);
            // The next pair is inside this `if`, so it sees the variable of `right`.
            self.push(&format!("{} = {}; ", result.text, test.text));
            left = right;
        }
        self.push(&"end; ".repeat(rest.len()));
        Ok(result)
    }

    fn one_comparison(
        &mut self,
        left: Operand<'_>,
        op: Comparison,
        right: &Expr,
    ) -> Result<Code, Error> {
        // `n in a..b` compares, and builds no list.
        if let (Comparison::In | Comparison::NotIn, ExprKind::Range(from, to)) =
            (op, &without_parentheses(right).kind)
        {
            let codes = self.operands(&[left, Operand::Expr(from), Operand::Expr(to)])?;
            let within = self.helper("in_range");
            let not = if op == Comparison::NotIn { "not " } else { "" };
            return Ok(Code::new(
                format!("{not}{within}({})", join(&codes)),
                Shape::Other,
            ));
        }
        let codes = self.operands(&[left, Operand::Expr(right)])?;
        Ok(self.test(&codes[0], op, &codes[1]))
    }

    fn test(&mut self, left: &Code, op: Comparison, right: &Code) -> Code {
        let constant = matches!(right.text.as_str(), "nil" | "true" | "false");
        let op = match op {
            Comparison::Plain(op) => op,
            Comparison::In => "in",
            Comparison::NotIn => "not in",
            Comparison::Is if constant => "is",
            Comparison::IsNot if constant => "is not",
            Comparison::Is | Comparison::IsNot => {
                let not = if op == Comparison::IsNot { "not " } else { "" };
                let is = self.helper("is");
                let text = format!("{not}{is}({}, {})", left.text, right.single());
                return Code::new(text, Shape::Other);
            }
        };
        Code::new(
            format!("{} {op} {}", left.operand(), right.operand()),
            Shape::Other,
        )
    }

    /// A map literal, as a call that gets the keys and values in turn.
    fn map(&mut self, entries: &[(Expr, Expr)]) -> Result<Code, Error> {
        let map = self.helper("map");
        if entries.is_empty() {
            return Ok(Code::new(format!("{map}()"), Shape::Call));
        }
        let mut values = Vec::with_capacity(entries.len() * 2);
        for (key, value) in entries {
            values.extend([key, value]);
        }
        let items = join(&self.expressions_of(&values)?);
        let space = if items.starts_with('[') { " " } else { "" };
        Ok(Code::new(format!("{map}([{space}{items}])"), Shape::Call))
    }

    fn list_of(&mut self, item: &Expr, clauses: &[Clause]) -> Result<Code, Error> {
        let result = self.temporary(Some("[]"));
        self.comprehension(clauses, &mut |emitter| {
            let code = emitter.expression(item)?;
            emitter.push(&format!("{}:append({}); ", result.text, code.single()));
            Ok(())
        })?;
        Ok(result)
    }

    fn map_of(&mut self, key: &Expr, value: &Expr, clauses: &[Clause]) -> Result<Code, Error> {
        let map = self.helper("map");
        let result = self.temporary(Some(&format!("{map}()")));
        self.comprehension(clauses, &mut |emitter| {
            let codes = emitter.operands(&[Operand::Expr(key), Operand::Expr(value)])?;
            let set = emitter.helper("set");
            emitter.push(&format!("{set}({}, {}); ", result.text, join(&codes)));
            Ok(())
        })?;
        Ok(result)
    }

    fn comprehension(
        &mut self,
        clauses: &[Clause],
        inside: &mut dyn FnMut(&mut Self) -> Result<(), Error>,
    ) -> Result<(), Error> {
        let Some((first, rest)) = clauses.split_first() else {
            return inside(self);
        };
        match first {
            Clause::For { targets, values } => {
                let outer = std::mem::replace(&mut self.looping, Looping::Outside);
                self.open_loop(targets, values)?;
                self.comprehension(rest, inside)?;
                self.scopes.leave();
                self.looping = outer;
            }
            Clause::If(condition) => {
                // The variables that a condition needs belong to one pass.
                let condition = self.expression(condition)?;
                self.push(&format!("if {} then ", condition.text));
                self.comprehension(rest, inside)?;
            }
        }
        self.push("end; ");
        Ok(())
    }

    /// The code of a call that may give several results, or of any other value.
    pub(super) fn several_results(&mut self, value: &Expr) -> Result<Code, Error> {
        let code = self.expression(value)?;
        let is_call = matches!(value.kind, ExprKind::Chain { .. });
        Ok(if is_call {
            code
        } else {
            Code::new(code.single(), Shape::Other)
        })
    }

    /// What an error calls a value: `, "local 'x'"`, or nothing when it has no name.
    pub(super) fn about(&self, base: &Expr, suffixes: &[Suffix]) -> String {
        let text = match (suffixes.last().map(|suffix| &suffix.kind), &base.kind) {
            (Some(SuffixKind::Field(name)), _) => format!("field '{name}'"),
            (None, ExprKind::Name(name)) => match self.scopes.find(name) {
                Some(Meaning::Local) => format!("local '{name}'"),
                Some(Meaning::Upvalue) => format!("upvalue '{name}'"),
                Some(Meaning::Global | Meaning::Library) => format!("global '{name}'"),
                Some(Meaning::Field | Meaning::Method) => format!("field '{name}'"),
                None => return String::new(),
            },
            _ => return String::new(),
        };
        format!(", \"{text}\"")
    }

    pub(super) fn chain(&mut self, base: &Expr, suffixes: &[Suffix]) -> Result<Code, Error> {
        // A name of the library holds what it holds: nothing needs to decide what `.` means.
        if let (
            ExprKind::Name(name),
            Some(Suffix {
                kind: SuffixKind::Field(field),
                optional: false,
                ..
            }),
        ) = (&base.kind, suffixes.first())
            && self.scopes.find(name) == Some(Meaning::Library)
            && name != "args"
        {
            let code = Code::new(format!("{name}{}", field_suffix(field)), Shape::Name);
            return self.rest_of_chain(code, base, suffixes, 1, First::Untested);
        }
        // In a method, `len()` is `self.len()`.
        if let (
            ExprKind::Name(name),
            Some(Suffix {
                kind: SuffixKind::Call(args),
                line,
                ..
            }),
        ) = (&base.kind, suffixes.first())
            && self.scopes.find(name) == Some(Meaning::Method)
        {
            let code = self.method_call(Code::new("self", Shape::Name), name, "", args, *line)?;
            return self.rest_of_chain(code, base, suffixes, 1, First::Untested);
        }
        let code = self.expression(base)?;
        self.rest_of_chain(code, base, suffixes, 0, First::Untested)
    }

    /// Goes on with a chain from the suffix at `at`, whose value so far is `code`.
    fn rest_of_chain(
        &mut self,
        mut code: Code,
        base: &Expr,
        suffixes: &[Suffix],
        mut at: usize,
        mut first: First,
    ) -> Result<Code, Error> {
        let start = at;
        while let Some(suffix) = suffixes.get(at) {
            // A helper's call holds the value before it, so its line would hide that value's own.
            if spans_lines(base, suffixes, at) && !code.is_simple() {
                code = self.keep(code);
            }
            if suffix.optional && !(at == start && first == First::Tested) {
                let end = suffixes[at..]
                    .iter()
                    .position(|suffix| matches!(suffix.kind, SuffixKind::Propagate));
                let end = end.map_or(suffixes.len(), |length| at + length);
                code = self.skip_when_nil(code, base, &suffixes[..end], at)?;
                at = end;
                first = First::Untested;
                continue;
            }
            let about = self.about(base, &suffixes[..at]);
            let line = mark(suffix.line);
            at += 1;
            code = match &suffix.kind {
                SuffixKind::Field(name) => {
                    match suffixes.get(at).map(|next| (&next.kind, next.line)) {
                        Some((SuffixKind::Call(args), line)) => {
                            at += 1;
                            self.method_call(code, name, &about, args, line)?
                        }
                        _ => self.field(&code, name, &about, suffix.line),
                    }
                }
                SuffixKind::Index(index) => {
                    let (object, index) =
                        self.with_object(code, |emitter| emitter.expression(index))?;
                    let helper = self.helper(if suffix.optional { "maybe_at" } else { "at" });
                    let (object, index) = (object.text, index.single());
                    Code::new(
                        format!("{helper}{line}({object}, {index}{about})"),
                        Shape::Call,
                    )
                }
                SuffixKind::Slice(parts) => {
                    let (object, parts) = self.with_object(code, |emitter| emitter.slice(parts))?;
                    let slice = self.helper("slice");
                    let text = format!("{slice}{line}({}, {}{about})", object.text, parts.text);
                    Code::new(text, Shape::Call)
                }
                SuffixKind::Call(args) => {
                    let (callee, args) =
                        self.with_object(code, |emitter| emitter.arguments(args))?;
                    Code::new(
                        format!("{}{line}({})", callee.callee(), args.text),
                        Shape::Call,
                    )
                }
                SuffixKind::Propagate => {
                    let kept = self.keep(code);
                    self.push(&format!("if {} is nil then ", kept.text));
                    self.return_value("nil");
                    self.push("end; ");
                    kept
                }
            };
        }
        Ok(code)
    }

    /// Works out more values after an object, which moves to a variable when they write statements.
    fn with_object(
        &mut self,
        object: Code,
        read: impl FnOnce(&mut Self) -> Result<Code, Error>,
    ) -> Result<(Code, Code), Error> {
        let start = self.out.len();
        let code = read(self)?;
        if self.out.len() == start {
            return Ok((object, code));
        }
        let statements = self.out.split_off(start);
        let object = self.keep(object);
        self.push(&statements);
        Ok((object, code))
    }

    /// The chain from a `?.` or a `?[` on, which is nil when the value before it is.
    fn skip_when_nil(
        &mut self,
        code: Code,
        base: &Expr,
        suffixes: &[Suffix],
        at: usize,
    ) -> Result<Code, Error> {
        let first = First::Tested;
        let writes = (at..suffixes.len()).any(|at| {
            spans_lines(base, suffixes, at) || suffix_values(&suffixes[at]).any(writes_statements)
        });
        if writes {
            let object = self.keep(code);
            let result = self.temporary(None);
            self.push(&format!("if {} is not nil then ", object.text));
            let value = self.rest_of_chain(object, base, suffixes, at, first)?;
            self.push(&format!("{} = {}; end; ", result.text, value.text));
            return Ok(result);
        }
        let held = if code.is_simple() {
            Code::new(code.text.clone(), Shape::Name)
        } else {
            Code::new(format!("{}()", self.helper("held")), Shape::Call)
        };
        let value = self.rest_of_chain(held, base, suffixes, at, first)?;
        Ok(self.unless_nil(&code, |_| value.operand(), "nil"))
    }

    /// Reads `object.name`.
    pub(super) fn field(&mut self, object: &Code, name: &str, about: &str, line: u32) -> Code {
        if object.text == "self" && self.scopes.is_own_field(name) {
            return Code::new(own_field(name), Shape::Name);
        }
        let get = self.helper("get");
        let text = format!("{get}{}({}, \"{name}\"{about})", mark(line), object.text);
        Code::new(text, Shape::Call)
    }

    fn method_call(
        &mut self,
        object: Code,
        name: &str,
        about: &str,
        args: &[Arg],
        line: u32,
    ) -> Result<Code, Error> {
        let method = self.helper("method");
        let line = mark(line);
        let start = self.out.len();
        let args = self.arguments(args)?;
        let comma = if args.text.is_empty() { "" } else { ", " };
        if self.out.len() == start {
            let itself = if object.is_simple() {
                object.text.clone()
            } else {
                format!("{}()", self.helper("held"))
            };
            // `method` holds the object for `held`, which runs before any argument.
            let method = if object.is_simple() {
                method
            } else {
                self.helper("method_of")
            };
            let text = format!(
                "{method}{line}({}, \"{name}\"{about})({itself}{comma}{})",
                object.text, args.text
            );
            return Ok(Code::new(text, Shape::Call));
        }
        let statements = self.out.split_off(start);
        let object = self.keep(object);
        let function = self.temporary(Some(&format!(
            "{method}{line}({}, \"{name}\"{about})",
            object.text
        )));
        self.push(&statements);
        let text = format!(
            "{}{line}({}{comma}{})",
            function.text, object.text, args.text
        );
        Ok(Code::new(text, Shape::Call))
    }

    /// The arguments of a call, as one text.
    fn arguments(&mut self, args: &[Arg]) -> Result<Code, Error> {
        let values: Vec<&Expr> = args.iter().map(|arg| &arg.value).collect();
        let codes = self.expressions_of(&values)?;
        let spreads = args.iter().filter(|arg| arg.spread).count();
        if spreads == 0 {
            return Ok(Code::new(join(&codes), Shape::Other));
        }
        if let (1, Some((last, before)), Some(Arg { spread: true, .. })) =
            (spreads, codes.split_last(), args.last())
        {
            let mut texts: Vec<String> = before.iter().map(|code| code.text.clone()).collect();
            texts.push(format!("{}({})", self.helper("spread"), last.text));
            return Ok(Code::new(texts.join(", "), Shape::Other));
        }
        let groups = codes.iter().zip(args).map(|(code, arg)| {
            if arg.spread {
                code.single()
            } else {
                format!("({},)", code.single())
            }
        });
        let groups = groups.collect::<Vec<_>>().join(", ");
        Ok(Code::new(
            format!("{}({groups})", self.helper("spread")),
            Shape::Other,
        ))
    }

    fn slice(&mut self, parts: &[Option<Expr>; 3]) -> Result<Code, Error> {
        let given: Vec<&Expr> = parts.iter().flatten().collect();
        let mut codes = self.expressions_of(&given)?.into_iter();
        let texts = parts.iter().map(|part| match part {
            Some(_) => codes.next().map(|code| code.single()).unwrap_or_default(),
            None => "nil".to_owned(),
        });
        Ok(Code::new(
            texts.collect::<Vec<_>>().join(", "),
            Shape::Other,
        ))
    }
}

fn without_parentheses(value: &Expr) -> &Expr {
    match &value.kind {
        ExprKind::Paren(inner) => without_parentheses(inner),
        _ => value,
    }
}

/// Whether the suffix at `at` stands on another line than what comes before it.
fn spans_lines(base: &Expr, suffixes: &[Suffix], at: usize) -> bool {
    let before = if at == 0 {
        base.line
    } else {
        suffixes[at - 1].line
    };
    suffixes[at].line != before
}

/// The expressions in a suffix.
fn suffix_values(suffix: &Suffix) -> impl Iterator<Item = &Expr> {
    let values: Vec<&Expr> = match &suffix.kind {
        SuffixKind::Field(_) | SuffixKind::Propagate => Vec::new(),
        SuffixKind::Index(index) => vec![index],
        SuffixKind::Slice(parts) => parts.iter().flatten().collect(),
        SuffixKind::Call(args) => args.iter().map(|arg| &arg.value).collect(),
    };
    values.into_iter()
}

/// Whether the code of an expression needs statements before it.
fn writes_statements(value: &Expr) -> bool {
    match &value.kind {
        ExprKind::If { .. }
        | ExprKind::Match { .. }
        | ExprKind::Try { .. }
        | ExprKind::ListOf { .. }
        | ExprKind::MapOf { .. } => return true,
        ExprKind::Chain { base, suffixes } => {
            let propagates = suffixes
                .iter()
                .any(|suffix| matches!(suffix.kind, SuffixKind::Propagate));
            if propagates || (0..suffixes.len()).any(|at| spans_lines(base, suffixes, at)) {
                return true;
            }
        }
        ExprKind::Compare { rest, .. } => {
            let plain = rest
                .iter()
                .all(|(op, _)| matches!(op, Comparison::Plain(_)));
            if rest.len() > 1 && !plain {
                return true;
            }
        }
        _ => {}
    }
    let mut found = false;
    for_each_child(value, &mut |child| {
        found = found || writes_statements(child)
    });
    found
}

/// The expressions in a string's fields, in the order they are worked out.
fn fields_of<'a>(pieces: &'a [Piece], values: &mut Vec<&'a Expr>) {
    for piece in pieces {
        if let Piece::Field(field) = piece {
            values.push(&field.value);
            field.spec.iter().for_each(|spec| fields_of(spec, values));
        }
    }
}

/// Doubles each brace of a string's text, as an f-string needs, but not those of `\u{…}`.
fn double_braces(text: &str) -> String {
    let mut doubled = String::with_capacity(text.len());
    let mut chars = text.chars();
    while let Some(c) = chars.next() {
        doubled.push(c);
        if c == '\\' {
            let escape = chars.next();
            doubled.extend(escape);
            if escape == Some('u') {
                doubled.extend(chars.by_ref().take_while(|c| *c != '}'));
                doubled.push('}');
            }
        } else if matches!(c, '{' | '}') {
            doubled.push(c);
        }
    }
    doubled
}

/// The error for a name that nothing declares, with a hint for one that other languages have.
fn undeclared(name: &str, line: u32) -> Error {
    let error = Error::new(line, format!("variable '{name}' not declared"));
    match name {
        "tostring" => error.hint("write `str(x)`"),
        "len" => error.hint("write `#x`"),
        "None" | "null" | "undefined" => error.hint("write `nil`"),
        "True" => error.hint("write `true`"),
        "False" => error.hint("write `false`"),
        "enumerate" => error.hint("write `xs.enum()`"),
        "sorted" => error.hint("write `xs[:].sort()`, or `xs.sort()` to sort the list itself"),
        "reversed" => error.hint("write `xs[::-1]`"),
        "zip" => error.hint("write `for i, x in xs.enum() { … ys[i] … }`"),
        "any" => error.hint("write `[x for x in xs if …]`, which is false when it is empty"),
        "all" => error.hint("write `not [x for x in xs if not …]`"),
        "filter" => error.hint("write `[x for x in xs if …]`"),
        "abs" => error.hint("write `math.abs(x)`"),
        "round" => error.hint("write `math.floor(x + 0.5)`, or `\"{x:.2f}\"` for text"),
        "int" => error.hint("write `tonumber(s)` for text, and `math.floor(x)` for a float"),
        "float" => error.hint("write `tonumber(s)` for text"),
        "isinstance" => error.hint("write `x is T` for a type, or `type(x) == \"string\"`"),
        "dict" => error.hint("write `{}`, or `map(pairs)`"),
        "repr" => error.hint("write `\"{x!r}\"`"),
        "ord" => error.hint("write `s.byte()`"),
        "chr" => error.hint("write `string.char(n)`"),
        "raise" | "throw" | "Exception" | "ValueError" | "TypeError" | "KeyError"
        | "RuntimeError" => error.hint("write `error(\"…\")`, which raises any value"),
        "pass" => error.hint("leave the body empty: `{ }`"),
        "self" | "this" => error.hint("`self` is there in the methods of a type only"),
        "console" => error.hint("write `print(x)`"),
        "select" | "unpack" => error.hint("write `...rest` for the last parameter, or `f(...xs)`"),
        "load" | "loadfile" | "dofile" => error.hint("the translator cannot load source text"),
        _ => error,
    }
}
