//! Reads expressions, from the loosest operator to the tightest.

use super::{MAX_OPERATORS, Parser, Place};
use crate::ast::{Arg, Clause, Comparison, Expr, ExprKind, Field, Piece, Suffix, SuffixKind};
use crate::token::{Part, RawField, TokenKind};
use crate::{Error, Spelling};

/// The binary operators that group left to right, from the loosest level to the tightest.
const LEVELS: [&[&str]; 6] = [
    &["|"],
    &["^"],
    &["&"],
    &["<<", ">>"],
    &["+", "-"],
    &["*", "/", "//", "%"],
];

fn boxed(value: Expr) -> Box<Expr> {
    Box::new(value)
}

impl Parser {
    /// Reads an expression that is a whole statement, a whole right side, or a whole body, which in
    /// the spelling with indentation are the places for an `if`, a `match`, or a `try`.
    pub(super) fn whole_expression(&mut self) -> Result<Expr, Error> {
        if self.spelling == Spelling::Indented && self.at_control() {
            return self.control();
        }
        self.expression()
    }

    pub(super) fn expression(&mut self) -> Result<Expr, Error> {
        self.nested(|parser| {
            let line = parser.line();
            if parser.take_word("fn") {
                let function = Box::new(parser.function(Place::Value)?);
                return Ok(Expr {
                    kind: ExprKind::Function(function),
                    line,
                });
            }
            let then = parser.or()?;
            // In the spelling with symbols, `? c { x } : { y }` says the same.
            let is_choice = parser.spelling != Spelling::Symbols
                && parser.token().is_word("if")
                && !parser.on_new_line();
            if !is_choice {
                return Ok(then);
            }
            parser.advance();
            let condition = parser.or()?;
            if !parser.take_word("else") {
                return Err(parser.error(format!("'else' expected near {}", parser.token().text())));
            }
            let otherwise = boxed(parser.expression()?);
            let kind = ExprKind::Choice {
                then: boxed(then),
                condition: boxed(condition),
                otherwise,
            };
            Ok(Expr { kind, line })
        })
    }

    fn or(&mut self) -> Result<Expr, Error> {
        let mut left = self.and()?;
        let mut operators = 0;
        while self.at_word("or") {
            let line = self.line();
            self.count_operator(&mut operators)?;
            self.advance();
            let right = self.and()?;
            left = Expr {
                kind: ExprKind::Or(boxed(left), boxed(right)),
                line,
            };
        }
        Ok(left)
    }

    fn and(&mut self) -> Result<Expr, Error> {
        let mut left = self.not()?;
        let mut operators = 0;
        while self.at_word("and") {
            let line = self.line();
            self.count_operator(&mut operators)?;
            self.advance();
            let right = self.not()?;
            left = Expr {
                kind: ExprKind::And(boxed(left), boxed(right)),
                line,
            };
        }
        Ok(left)
    }

    fn not(&mut self) -> Result<Expr, Error> {
        let line = self.line();
        if self.take_word("not") {
            let value = boxed(self.nested(Self::not)?);
            return Ok(Expr {
                kind: ExprKind::Unary { op: "not", value },
                line,
            });
        }
        self.comparison()
    }

    fn comparison(&mut self) -> Result<Expr, Error> {
        let line = self.line();
        let first = self.coalesce()?;
        let mut rest = Vec::new();
        while let Some(comparison) = self.take_comparison() {
            rest.push((comparison, self.coalesce()?));
        }
        if rest.is_empty() {
            return Ok(first);
        }
        Ok(Expr {
            kind: ExprKind::Compare {
                first: boxed(first),
                rest,
            },
            line,
        })
    }

    /// Reads a comparison's operator. `not in` and `is not` stay words in every spelling.
    fn take_comparison(&mut self) -> Option<Comparison> {
        let next_is = |word| self.token_after(1).is_word(word) && !self.token_after(1).symbol;
        let (comparison, length) = match self.token().kind {
            TokenKind::Mark(mark @ ("<" | "<=" | ">" | ">=" | "==" | "!=")) => {
                (Comparison::Plain(mark), 1)
            }
            TokenKind::Word("in") => (Comparison::In, 1),
            TokenKind::Word("not") if !self.token().symbol && next_is("in") => {
                (Comparison::NotIn, 2)
            }
            TokenKind::Word("is") if next_is("not") => (Comparison::IsNot, 2),
            TokenKind::Word("is") => (Comparison::Is, 1),
            _ => return None,
        };
        for _ in 0..length {
            self.advance();
        }
        Some(comparison)
    }

    fn coalesce(&mut self) -> Result<Expr, Error> {
        let left = self.range()?;
        let line = self.line();
        if !self.take_mark("??") {
            return Ok(left);
        }
        let right = self.nested(Self::coalesce)?;
        Ok(Expr {
            kind: ExprKind::Coalesce(boxed(left), boxed(right)),
            line,
        })
    }

    fn range(&mut self) -> Result<Expr, Error> {
        let left = self.binary(0)?;
        let line = self.line();
        if !self.take_mark("..") {
            return Ok(left);
        }
        let right = self.binary(0)?;
        if self.at_mark("..") {
            return Err(self
                .error("a range has two ends")
                .hint("write `range(a, b, step)` for a step, and `+` to join strings"));
        }
        Ok(Expr {
            kind: ExprKind::Range(boxed(left), boxed(right)),
            line,
        })
    }

    fn binary(&mut self, level: usize) -> Result<Expr, Error> {
        let Some(operators) = LEVELS.get(level) else {
            return self.unary();
        };
        let mut left = self.binary(level + 1)?;
        let mut count = 0;
        loop {
            let token = self.token();
            let TokenKind::Mark(mark) = token.kind else {
                return Ok(left);
            };
            // A line that starts with `-x` is a new statement, and one with `- x` goes on.
            let starts_anew = mark == "-" && self.on_new_line() && !token.spaced;
            let Some(op) = operators.iter().find(|op| **op == mark && !starts_anew) else {
                return Ok(left);
            };
            let line = token.line;
            self.count_operator(&mut count)?;
            self.advance();
            let right = boxed(self.binary(level + 1)?);
            left = Expr {
                kind: ExprKind::Binary {
                    op,
                    left: boxed(left),
                    right,
                },
                line,
            };
        }
    }

    /// Counts one more operator of a chain such as `a + b + c`, each of which holds the one before.
    fn count_operator(&self, count: &mut u32) -> Result<(), Error> {
        if *count == MAX_OPERATORS {
            let error = self.error("the expression has too many operators");
            return Err(error.hint("give a part of it a name first"));
        }
        *count += 1;
        Ok(())
    }

    fn unary(&mut self) -> Result<Expr, Error> {
        let line = self.line();
        let op = match self.token().kind {
            TokenKind::Mark(mark @ ("-" | "~" | "#")) => mark,
            TokenKind::Mark("+/") => return self.fold("sum"),
            TokenKind::Mark("</") => return self.fold("min"),
            TokenKind::Mark(">/") => return self.fold("max"),
            TokenKind::Mark("+") => {
                return Err(self
                    .error("there is no unary `+`")
                    .hint("leave the `+` out"));
            }
            _ => return self.power(),
        };
        self.advance();
        let value = boxed(self.nested(Self::unary)?);
        Ok(Expr {
            kind: ExprKind::Unary { op, value },
            line,
        })
    }

    /// `+/xs`, `</xs`, or `>/xs`, as a call of the method that does the same.
    fn fold(&mut self, method: &str) -> Result<Expr, Error> {
        let line = self.line();
        self.advance();
        let base = boxed(self.nested(Self::unary)?);
        let suffix = |kind| Suffix {
            kind,
            line,
            optional: false,
        };
        let suffixes = vec![
            suffix(SuffixKind::Field(method.to_owned())),
            suffix(SuffixKind::Call(Vec::new())),
        ];
        Ok(Expr {
            kind: ExprKind::Chain { base, suffixes },
            line,
        })
    }

    fn power(&mut self) -> Result<Expr, Error> {
        let base = self.simple()?;
        let line = self.line();
        if self.take_mark("**") {
            let right = boxed(self.nested(Self::unary)?);
            return Ok(Expr {
                kind: ExprKind::Binary {
                    op: "**",
                    left: boxed(base),
                    right,
                },
                line,
            });
        }
        let keep = self.at_mark("?'");
        if keep || self.at_mark("'") {
            self.advance();
            let values = boxed(self.nested(Self::unary)?);
            return Ok(Expr {
                kind: ExprKind::Each {
                    function: boxed(base),
                    values,
                    keep,
                },
                line,
            });
        }
        Ok(base)
    }

    fn simple(&mut self) -> Result<Expr, Error> {
        if self.at_control() {
            if self.spelling == Spelling::Indented {
                return Err(self
                    .error(format!(
                        "{} inside a larger expression",
                        self.token().text()
                    ))
                    .hint("write `x if c else y`, or give its value a name first"));
            }
            return self.control();
        }
        match self.token().kind {
            TokenKind::Number(_) | TokenKind::Word("nil" | "true" | "false") => {
                let value = self.primary()?;
                if self.at_mark("(") && !self.on_new_line() {
                    return Err(self.error("this value cannot be called"));
                }
                Ok(value)
            }
            _ => self.suffixed(),
        }
    }

    pub(super) fn suffixed(&mut self) -> Result<Expr, Error> {
        let base = self.primary()?;
        let line = base.line;
        let mut suffixes = Vec::new();
        while let Some(suffix) = self.suffix()? {
            suffixes.push(suffix);
        }
        if suffixes.is_empty() {
            return Ok(base);
        }
        Ok(Expr {
            kind: ExprKind::Chain {
                base: boxed(base),
                suffixes,
            },
            line,
        })
    }

    fn suffix(&mut self) -> Result<Option<Suffix>, Error> {
        let line = self.line();
        let TokenKind::Mark(mark) = self.token().kind else {
            return Ok(None);
        };
        // On a new line, only `.`, `?.`, and `?[` go on with the value before them.
        if self.on_new_line() && !matches!(mark, "." | "?." | "?[") {
            return Ok(None);
        }
        let kind = match mark {
            "." | "?." => {
                self.advance();
                SuffixKind::Field(self.any_name()?)
            }
            "[" => {
                self.advance();
                self.bracketed("]", Self::index_or_slice)?
            }
            "?[" => {
                self.advance();
                SuffixKind::Index(self.bracketed("]", Self::expression)?)
            }
            "(" => {
                self.advance();
                SuffixKind::Call(self.bracketed(")", |parser| parser.list(")", Self::argument))?)
            }
            "?" => {
                if !self.context.in_function {
                    return Err(self.error("`?` after a value works only in a function"));
                }
                self.advance();
                SuffixKind::Propagate
            }
            _ => return Ok(None),
        };
        Ok(Some(Suffix {
            kind,
            line,
            optional: matches!(mark, "?." | "?["),
        }))
    }

    fn index_or_slice(&mut self) -> Result<SuffixKind, Error> {
        let mut parts = [None, None, None];
        let mut at = 0;
        loop {
            if !self.at_mark(":") && !self.at_mark("]") {
                parts[at] = Some(self.expression()?);
            }
            if at == 2 || !self.take_mark(":") {
                break;
            }
            at += 1;
        }
        match (at, parts) {
            (0, [Some(index), _, _]) => Ok(SuffixKind::Index(index)),
            (0, _) => Err(self.error("an index is missing")),
            (_, parts) => Ok(SuffixKind::Slice(parts)),
        }
    }

    fn argument(&mut self) -> Result<Arg, Error> {
        let spread = self.take_mark("...");
        let value = self.expression()?;
        if self.at_mark("=") {
            return Err(self
                .error("there are no named arguments")
                .hint("pass the value by its position"));
        }
        Ok(Arg { value, spread })
    }

    pub(super) fn primary(&mut self) -> Result<Expr, Error> {
        let line = self.line();
        let kind = match &self.token().kind {
            TokenKind::Word("nil") => ExprKind::Nil,
            TokenKind::Word("true") => ExprKind::True,
            TokenKind::Word("false") => ExprKind::False,
            TokenKind::Number(text) => ExprKind::Number(text.clone()),
            TokenKind::Name(name) => ExprKind::Name(name.clone()),
            TokenKind::String(parts) => {
                let parts = parts.clone();
                self.advance();
                let pieces = self.pieces(parts)?;
                return Ok(Expr {
                    kind: ExprKind::String(pieces),
                    line,
                });
            }
            TokenKind::Mark("(") => {
                self.advance();
                let kind = self.bracketed(")", Self::parenthesized)?;
                return Ok(Expr { kind, line });
            }
            TokenKind::Mark("[") => {
                self.advance();
                let kind = self.bracketed("]", Self::list_literal)?;
                return Ok(Expr { kind, line });
            }
            TokenKind::Mark("{") => {
                self.advance();
                let kind = self.bracketed("}", Self::map_literal)?;
                return Ok(Expr { kind, line });
            }
            _ => return Err(self.unexpected()),
        };
        self.advance();
        Ok(Expr { kind, line })
    }

    /// An expression in parentheses, or a tuple.
    fn parenthesized(&mut self) -> Result<ExprKind, Error> {
        if self.at_mark(")") {
            return Ok(ExprKind::Tuple(Vec::new()));
        }
        let first = self.expression()?;
        if !self.take_mark(",") {
            return Ok(ExprKind::Paren(boxed(first)));
        }
        let mut items = vec![first];
        items.extend(self.list(")", Self::expression)?);
        Ok(ExprKind::Tuple(items))
    }

    fn list_literal(&mut self) -> Result<ExprKind, Error> {
        if self.at_mark("]") {
            return Ok(ExprKind::List(Vec::new()));
        }
        let first = self.expression()?;
        if self.at_clause() {
            return Ok(ExprKind::ListOf {
                item: boxed(first),
                clauses: self.clauses()?,
            });
        }
        let mut items = vec![first];
        if self.take_mark(",") {
            items.extend(self.list("]", Self::expression)?);
        }
        Ok(ExprKind::List(items))
    }

    fn map_literal(&mut self) -> Result<ExprKind, Error> {
        if self.at_mark("}") {
            return Ok(ExprKind::Map(Vec::new()));
        }
        let bare = !self.at_mark("[");
        let is_text = matches!(
            self.token().kind,
            TokenKind::String(_) | TokenKind::Number(_)
        );
        let line = self.line();
        let (key, value) = self.entry()?;
        if self.at_clause() {
            if bare && !is_text {
                return Err(
                    Error::new(line, "every pass would give this map the same key")
                        .hint("write `[k]` for the value of `k`"),
                );
            }
            let (key, value) = (boxed(key), boxed(value));
            return Ok(ExprKind::MapOf {
                key,
                value,
                clauses: self.clauses()?,
            });
        }
        let mut entries = vec![(key, value)];
        if self.take_mark(",") {
            entries.extend(self.list("}", Self::entry)?);
        }
        Ok(ExprKind::Map(entries))
    }

    fn entry(&mut self) -> Result<(Expr, Expr), Error> {
        let line = self.line();
        let key = match &self.token().kind {
            TokenKind::Mark("[") => {
                self.advance();
                self.bracketed("]", Self::expression)?
            }
            TokenKind::Number(_) | TokenKind::String(_) => self.primary()?,
            _ => {
                let kind = ExprKind::String(vec![Piece::Text(self.any_name()?)]);
                if self.at_mark(",") || self.at_mark("}") {
                    return Err(self
                        .error("a map gives each key a value")
                        .hint("write `{a: a, b: b}` for a map, or `set([a, b])` for a set"));
                }
                Expr { kind, line }
            }
        };
        if !self.take_mark(":") {
            let error = self.error(format!("':' expected near {}", self.token().text()));
            return Err(match self.token().kind {
                TokenKind::Mark("=") => error.hint("a map is `{key: value}`"),
                _ => error,
            });
        }
        Ok((key, self.expression()?))
    }

    /// Whether a clause of a comprehension starts here. Its words stay words in every spelling.
    fn at_clause(&self) -> bool {
        self.token().is_word("for") && !self.token().symbol
    }

    fn clauses(&mut self) -> Result<Vec<Clause>, Error> {
        let mut clauses = Vec::new();
        loop {
            if self.at_clause() {
                self.advance();
                let targets = self.targets()?;
                if !self.take_word("in") {
                    return Err(self.error(format!("'in' expected near {}", self.token().text())));
                }
                clauses.push(Clause::For {
                    targets,
                    values: self.or()?,
                });
            } else if self.token().is_word("if") && !self.token().symbol {
                self.advance();
                clauses.push(Clause::If(self.or()?));
            } else {
                return Ok(clauses);
            }
        }
    }

    /// Reads the expressions in a string's fields.
    fn pieces(&mut self, parts: Vec<Part>) -> Result<Vec<Piece>, Error> {
        let mut pieces = Vec::with_capacity(parts.len());
        for part in parts {
            pieces.push(match part {
                Part::Text(text) => Piece::Text(text),
                Part::Field(field) => Piece::Field(self.nested(|parser| parser.field(field))?),
            });
        }
        Ok(pieces)
    }

    fn field(&mut self, field: RawField) -> Result<Field, Error> {
        let outer = (
            std::mem::replace(&mut self.tokens, field.tokens),
            self.at,
            self.context,
        );
        self.at = 0;
        self.context.brackets += 1;
        let value = self.expression().and_then(|value| match self.token().kind {
            TokenKind::End => Ok(value),
            _ => Err(self.unexpected()),
        });
        (self.tokens, self.at, self.context) = outer;
        let value = value.map_err(Error::in_field)?;
        let spec = field.spec.map(|parts| self.pieces(parts)).transpose()?;
        Ok(Field {
            value,
            shown: field.shown,
            repr: field.repr,
            spec,
        })
    }
}
