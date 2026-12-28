//! Reads `if`, `match`, and `try`, which are expressions, and the patterns of an arm.

use super::{Gives, Parser};
use crate::ast::{Arm, Block, Expr, ExprKind, Pattern, Stat, Suffix, SuffixKind};
use crate::token::TokenKind;
use crate::{Error, Spelling};

impl Parser {
    /// Whether an `if`, a `match`, or a `try` starts here.
    pub(super) fn at_control(&self) -> bool {
        self.at_word("if") || self.at_word("match") || self.at_word("try")
    }

    pub(super) fn control(&mut self) -> Result<Expr, Error> {
        let line = self.line();
        let kind = self.nested(|parser| {
            if parser.take_word("if") {
                parser.if_()
            } else if parser.take_word("match") {
                parser.match_()
            } else {
                parser.advance();
                parser.try_()
            }
        })?;
        Ok(Expr { kind, line })
    }

    fn if_(&mut self) -> Result<ExprKind, Error> {
        let mut arms = Vec::new();
        let mut otherwise = None;
        loop {
            let condition = self.expression()?;
            arms.push((condition, self.block(Gives::Value)?));
            if !self.take_else() {
                break;
            }
            if !self.take_word("if") {
                otherwise = Some(self.block(Gives::Value)?);
                break;
            }
        }
        Ok(ExprKind::If { arms, otherwise })
    }

    fn take_else(&mut self) -> bool {
        if self.spelling == Spelling::Symbols {
            return self.take_mark(":");
        }
        self.goes_on() && self.take_word("else")
    }

    fn try_(&mut self) -> Result<ExprKind, Error> {
        let body = self.block(Gives::Value)?;
        if !(self.goes_on() && self.take_word("catch")) {
            return Err(self
                .error(format!("'catch' expected near {}", self.token().text()))
                .hint("write `try { … } catch e { … }`"));
        }
        let name = match &self.token().kind {
            TokenKind::Name(_) => Some(self.name()?),
            _ => None,
        };
        let handler = self.block(Gives::Value)?;
        Ok(ExprKind::Try {
            body,
            name,
            handler,
        })
    }

    fn match_(&mut self) -> Result<ExprKind, Error> {
        let value = Box::new(self.expression()?);
        let outer = self.context;
        self.context.brackets = 0;
        let arms = if self.spelling == Spelling::Indented {
            self.expect_mark(":")?;
            self.indented(|parser, ends| parser.arms(ends))?
        } else {
            self.expect_mark("{")?;
            let arms = self.arms(&|parser: &Self| parser.at_mark("}"))?;
            self.expect_mark("}")?;
            arms
        };
        self.context = outer;
        Ok(ExprKind::Match { value, arms })
    }

    fn arms(&mut self, ends: &dyn Fn(&Self) -> bool) -> Result<Vec<Arm>, Error> {
        let mut arms: Vec<Arm> = Vec::new();
        loop {
            while self.take_mark(";") || self.take_mark(",") {}
            if ends(self) {
                return Ok(arms);
            }
            if arms.last().is_some_and(Arm::matches_anything) {
                return Err(self
                    .error("no value reaches this arm, because the one before it matches anything")
                    .hint(
                        "a name in a pattern takes any value: compare with a variable in an `if`",
                    ));
            }
            arms.push(self.nested(Self::arm)?);
            let separated = self.at_mark(";") || self.at_mark(",") || self.on_new_line();
            if !separated && !ends(self) {
                return Err(self.unexpected());
            }
        }
    }

    fn arm(&mut self) -> Result<Arm, Error> {
        let line = self.line();
        let mut patterns = vec![self.pattern()?];
        while self.take_mark(",") {
            patterns.push(self.pattern()?);
        }
        if patterns.len() > 1 && patterns.iter().any(Pattern::names_something) {
            return Err(Error::new(
                line,
                "an arm with several patterns cannot name values",
            ));
        }
        // An `if` that filters stays a word in the spelling with symbols.
        let has_guard = self.token().is_word("if") && !self.token().symbol;
        let guard = if has_guard {
            self.advance();
            Some(self.expression()?)
        } else {
            None
        };
        self.expect_mark("=>")?;
        Ok(Arm {
            patterns,
            guard,
            body: self.arm_body()?,
            line,
        })
    }

    fn arm_body(&mut self) -> Result<Block, Error> {
        if self.spelling != Spelling::Indented {
            if self.at_mark("{") && !self.token().first {
                return self.block(Gives::Value);
            }
        } else if self.token().first {
            return self.indented(|parser, ends| parser.statements(Gives::Value, ends));
        }
        let mut stats: Vec<Stat> = vec![self.nested(Self::statement)?];
        while self.spelling == Spelling::Indented && !self.token().first && self.take_mark(";") {
            stats.push(self.nested(Self::statement)?);
        }
        Ok(Block { stats })
    }

    fn pattern(&mut self) -> Result<Pattern, Error> {
        self.nested(|parser| match parser.token().kind {
            TokenKind::Mark("(") => {
                parser.advance();
                let line = parser.line();
                let (patterns, trailing) = parser.bracketed(")", |parser| {
                    let patterns = parser.list(")", Self::pattern)?;
                    Ok((patterns, parser.tokens[parser.at - 1].is_mark(",")))
                })?;
                if patterns.len() == 1 && !trailing {
                    return Err(Error::new(
                        line,
                        "a pattern for a tuple of one value needs a comma",
                    )
                    .hint("write `(x,)`"));
                }
                Ok(Pattern::Tuple(patterns))
            }
            TokenKind::Mark("[") => {
                parser.advance();
                let patterns = parser.bracketed("]", |parser| parser.list("]", Self::pattern))?;
                Ok(Pattern::List(patterns))
            }
            TokenKind::Mark("{") => {
                parser.advance();
                let fields =
                    parser.bracketed("}", |parser| parser.list("}", Self::field_pattern))?;
                if fields.is_empty() {
                    return Err(parser.error("a pattern in braces needs a key"));
                }
                Ok(Pattern::Fields(fields))
            }
            TokenKind::Name(_) => parser.name_pattern(),
            _ => parser.constant(),
        })
    }

    fn field_pattern(&mut self) -> Result<(String, Pattern), Error> {
        if self.token_after(1).is_mark(":") {
            let key = self.any_name()?;
            self.advance();
            return Ok((key, self.pattern()?));
        }
        let name = self.name()?;
        Ok((name.clone(), Pattern::Name(name)))
    }

    /// A name, or a type and the patterns of its fields.
    fn name_pattern(&mut self) -> Result<Pattern, Error> {
        let line = self.line();
        let name = self.name()?;
        if !self.at_mark(".") && !self.at_mark("(") {
            return Ok(Pattern::Name(name));
        }
        let mut suffixes = Vec::new();
        while self.take_mark(".") {
            let kind = SuffixKind::Field(self.any_name()?);
            suffixes.push(Suffix {
                kind,
                line,
                optional: false,
            });
        }
        let base = Expr {
            kind: ExprKind::Name(name),
            line,
        };
        let value = if suffixes.is_empty() {
            base
        } else {
            Expr {
                kind: ExprKind::Chain {
                    base: Box::new(base),
                    suffixes,
                },
                line,
            }
        };
        self.expect_mark("(")?;
        let parts = self.bracketed(")", |parser| parser.list(")", Self::pattern))?;
        Ok(Pattern::Type { value, parts })
    }

    fn constant(&mut self) -> Result<Pattern, Error> {
        if matches!(
            self.token().kind,
            TokenKind::Mark("-") | TokenKind::Number(_)
        ) {
            let first = self.signed_number()?;
            if self.take_mark("..") {
                return Ok(Pattern::Range(first, self.signed_number()?));
            }
            return Ok(Pattern::Constant(first));
        }
        match self.token().kind {
            TokenKind::Word("nil" | "true" | "false") | TokenKind::String(_) => {
                Ok(Pattern::Constant(self.primary()?))
            }
            _ => Err(self.error(format!("pattern expected near {}", self.token().text()))),
        }
    }

    fn signed_number(&mut self) -> Result<Expr, Error> {
        let line = self.line();
        let negative = self.take_mark("-");
        if !matches!(self.token().kind, TokenKind::Number(_)) {
            return Err(self.error(format!("number expected near {}", self.token().text())));
        }
        let number = self.primary()?;
        Ok(if negative {
            Expr {
                kind: ExprKind::Unary {
                    op: "-",
                    value: Box::new(number),
                },
                line,
            }
        } else {
            number
        })
    }
}

impl Arm {
    fn matches_anything(&self) -> bool {
        self.guard.is_none() && matches!(self.patterns.as_slice(), [Pattern::Name(_)])
    }
}

impl Pattern {
    fn names_something(&self) -> bool {
        match self {
            Self::Name(name) => name != "_",
            Self::Constant(_) | Self::Range(..) => false,
            Self::Tuple(parts) | Self::List(parts) | Self::Type { parts, .. } => {
                parts.iter().any(Self::names_something)
            }
            Self::Fields(fields) => fields.iter().any(|(_, part)| part.names_something()),
        }
    }
}
