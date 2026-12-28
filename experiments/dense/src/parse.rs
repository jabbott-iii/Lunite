//! Reads the tokens of a script as a syntax tree, and refuses what the grammar refuses.

mod control;
mod expression;
mod types;

use crate::ast::{
    Block, Expr, ExprKind, Function, Param, Stat, StatKind, Suffix, SuffixKind, Target,
};
use crate::error::TOO_DEEP;
use crate::token::{Token, TokenKind};
use crate::{Error, Spelling};

/// The deepest that expressions and bodies may nest, so that no script written by hand or by a
/// model overflows a stack of 2 MiB, which each thread of a test has.
const MAX_DEPTH: u32 = 50;

/// The most operators that one chain such as `a + b + c` may have, for the same reason.
const MAX_OPERATORS: u32 = 200;

/// Reads a whole script.
pub(crate) fn script(tokens: Vec<Token>, spelling: Spelling) -> Result<Block, Error> {
    let indent = tokens.first().map_or(1, |token| token.column);
    let mut parser = Parser {
        tokens,
        at: 0,
        spelling,
        context: Context {
            brackets: 0,
            indent,
            on_header_line: false,
            in_loop: false,
            in_function: false,
        },
        depth: 0,
    };
    let block = parser.statements(Gives::Value, |parser| parser.token().kind == TokenKind::End)?;
    Ok(block)
}

/// What a body does with the value of its last statement.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Gives {
    /// It is the body's value.
    Value,
    /// Nothing, as in a loop, so a value there does nothing.
    Nothing,
}

/// What surrounds the token that the parser is at.
#[derive(Clone, Copy, Debug)]
struct Context {
    /// How many brackets are open since the innermost body started. A line break means nothing
    /// inside one.
    brackets: u32,
    /// The column of the statements of the innermost body, for bodies held by indentation.
    indent: u32,
    /// Whether the innermost body is on the line of its header, in the spelling with indentation.
    on_header_line: bool,
    in_loop: bool,
    in_function: bool,
}

struct Parser {
    tokens: Vec<Token>,
    at: usize,
    spelling: Spelling,
    context: Context,
    depth: u32,
}

impl Parser {
    fn token(&self) -> &Token {
        &self.tokens[self.at]
    }

    /// The token `ahead` places after the current one, or the last one.
    fn token_after(&self, ahead: usize) -> &Token {
        &self.tokens[(self.at + ahead).min(self.tokens.len() - 1)]
    }

    fn line(&self) -> u32 {
        self.token().line
    }

    fn advance(&mut self) {
        if self.at + 1 < self.tokens.len() {
            self.at += 1;
        }
    }

    /// Whether a line break that can end a statement comes before the current token.
    fn on_new_line(&self) -> bool {
        self.token().first && self.context.brackets == 0
    }

    fn at_mark(&self, mark: &str) -> bool {
        self.token().is_mark(mark)
    }

    /// Whether the current token is a word, spelled as the spelling in use writes it.
    fn at_word(&self, word: &str) -> bool {
        self.token().is_word(word) && self.token().symbol == self.is_symbol(word)
    }

    /// Whether the spelling with symbols replaces a word.
    fn is_symbol(&self, word: &str) -> bool {
        self.spelling == Spelling::Symbols
            && !matches!(
                word,
                "in" | "is" | "else" | "try" | "catch" | "global" | "nonlocal"
            )
            && !matches!(word, "nil" | "true" | "false")
    }

    fn take_mark(&mut self, mark: &str) -> bool {
        let found = self.at_mark(mark);
        if found {
            self.advance();
        }
        found
    }

    fn take_word(&mut self, word: &str) -> bool {
        let found = self.at_word(word);
        if found {
            self.advance();
        }
        found
    }

    fn expect_mark(&mut self, mark: &str) -> Result<(), Error> {
        if self.take_mark(mark) {
            return Ok(());
        }
        let error = self.error(format!("'{mark}' expected near {}", self.token().text()));
        Err(match (mark, &self.token().kind) {
            ("{", TokenKind::Mark("=")) => {
                error.hint("compare with `==`: an assignment has no value")
            }
            ("{", TokenKind::Mark(":")) => error.hint("a body stands between `{` and `}`"),
            _ => error,
        })
    }

    fn error(&self, message: impl Into<String>) -> Error {
        Error::new(self.line(), message)
    }

    fn unexpected(&self) -> Error {
        let token = self.token();
        let error = self.error(format!("unexpected {}", token.text()));
        match &token.kind {
            TokenKind::Word(word) if self.is_symbol(word) && !token.symbol => {
                error.hint("this language writes that word as a symbol")
            }
            TokenKind::Name(name) => match name.as_str() {
                "local" => error.hint("write `x = 1` alone: an assignment makes a local"),
                "function" | "def" => error.hint("write `fn name(x) { … }`"),
                "elif" | "elseif" => error.hint("write `else if`"),
                "end" | "then" | "do" => error.hint("a body stands between `{` and `}`"),
                _ => self.after_foreign_word(error),
            },
            TokenKind::Mark("=") => error.hint("an assignment has no value"),
            _ => self.after_foreign_word(error),
        }
    }

    /// Adds a hint to an error at a token that follows a word of another language's, which this
    /// one reads as a name.
    fn after_foreign_word(&self, error: Error) -> Error {
        let word = match self.at.checked_sub(1).map(|at| &self.tokens[at].kind) {
            Some(TokenKind::Name(name)) => name.as_str(),
            _ => return error,
        };
        match word {
            "let" | "var" | "const" | "local" => {
                error.hint("write `x = 1` alone: an assignment makes a local")
            }
            "def" | "func" | "function" => error.hint("write `fn name(x) { … }`"),
            "lambda" => error.hint("write `fn(x) x + 1`"),
            "class" | "struct" => error.hint("write `type Name(field, other = 0) { … }`"),
            "import" | "from" => {
                error.hint("write `m = require(\"name\")`; `json` and `math` are always there")
            }
            "raise" | "throw" => error.hint("write `error(\"…\")`, which raises any value"),
            "except" => error.hint("write `try { … } catch e { … }`"),
            "switch" | "case" => error.hint("write `match x { 1 => …, other => … }`"),
            "del" => error.hint("write `m.k = nil` for a map, and `xs.pop(i)` for a list"),
            _ => error,
        }
    }

    fn name(&mut self) -> Result<String, Error> {
        match &self.token().kind {
            TokenKind::Name(name) => {
                let name = name.clone();
                self.advance();
                Ok(name)
            }
            _ => Err(self.error(format!("name expected near {}", self.token().text()))),
        }
    }

    /// A name after `.`, or before the `:` of a key, where a reserved word is one too.
    fn any_name(&mut self) -> Result<String, Error> {
        if let TokenKind::Word(word) = self.token().kind
            && !self.token().symbol
        {
            self.advance();
            return Ok(word.to_owned());
        }
        self.name()
    }

    /// Reads something that can hold itself, and refuses it past the depth limit.
    fn nested<T>(&mut self, read: impl FnOnce(&mut Self) -> Result<T, Error>) -> Result<T, Error> {
        if self.depth == MAX_DEPTH {
            return Err(self.error(TOO_DEEP));
        }
        self.depth += 1;
        let result = read(self);
        self.depth -= 1;
        result
    }

    /// Reads what stands between brackets, whose opening one is already read.
    fn bracketed<T>(
        &mut self,
        close: &str,
        read: impl FnOnce(&mut Self) -> Result<T, Error>,
    ) -> Result<T, Error> {
        self.context.brackets += 1;
        let result = read(self)?;
        self.expect_mark(close)?;
        self.context.brackets -= 1;
        Ok(result)
    }

    /// Reads items between commas, up to a closing bracket, which stays.
    fn list<T>(
        &mut self,
        close: &str,
        mut read: impl FnMut(&mut Self) -> Result<T, Error>,
    ) -> Result<Vec<T>, Error> {
        let mut items = Vec::new();
        while !self.at_mark(close) {
            items.push(read(self)?);
            if !self.take_mark(",") {
                break;
            }
        }
        Ok(items)
    }

    /// Reads statements up to where `ends` says, and checks each one's place.
    fn statements(&mut self, gives: Gives, ends: impl Fn(&Self) -> bool) -> Result<Block, Error> {
        let mut stats: Vec<Stat> = Vec::new();
        loop {
            while self.take_mark(";") {}
            if ends(self) {
                break;
            }
            let by_indentation =
                self.spelling == Spelling::Indented && !self.context.on_header_line;
            if by_indentation && self.token().first && self.token().column != self.context.indent {
                return Err(self.error("this line's indentation fits no line above it"));
            }
            if let Some(last) = stats.last() {
                check_goes_on(last)?;
            }
            let stat = self.nested(Self::statement)?;
            let separated = self.at_mark(";") || self.on_new_line() || ends(self);
            if !separated {
                return Err(self.unexpected());
            }
            stats.push(stat);
        }
        if let (Gives::Nothing, Some(last)) = (gives, stats.last()) {
            check_does_something(last)?;
        }
        Ok(Block { stats })
    }

    fn statement(&mut self) -> Result<Stat, Error> {
        let line = self.line();
        let kind = if self.at_word("fn") && matches!(self.token_after(1).kind, TokenKind::Name(_)) {
            self.advance();
            let name = self.name()?;
            self.generics()?;
            let function = self.function(Place::Statement)?;
            StatKind::Function { name, function }
        } else if self.at_type_declaration() {
            self.type_declaration()?
        } else if self.at_word("for") {
            self.for_loop()?
        } else if self.take_word("while") {
            let condition = self.expression()?;
            StatKind::While {
                condition,
                body: self.loop_body()?,
            }
        } else if self.at_word("return") {
            self.return_statement()?
        } else if self.at_word("break") || self.at_word("continue") {
            self.leave_loop()?
        } else if self.at_word("global") || self.at_word("nonlocal") {
            self.declaration()?
        } else {
            self.assignment_or_expression()?
        };
        Ok(Stat { kind, line })
    }

    fn for_loop(&mut self) -> Result<StatKind, Error> {
        self.advance();
        let targets = self.targets()?;
        if self.spelling == Spelling::Symbols {
            self.expect_mark(":")?;
        } else if !self.take_word("in") {
            return Err(self.error(format!("'in' expected near {}", self.token().text())));
        }
        let values = self.expression()?;
        Ok(StatKind::For {
            targets,
            values,
            body: self.loop_body()?,
        })
    }

    fn loop_body(&mut self) -> Result<Block, Error> {
        let outer = self.context.in_loop;
        self.context.in_loop = true;
        let body = self.block(Gives::Nothing)?;
        self.context.in_loop = outer;
        Ok(body)
    }

    fn return_statement(&mut self) -> Result<StatKind, Error> {
        self.advance();
        let ends = self.on_new_line()
            || matches!(
                self.token().kind,
                TokenKind::End | TokenKind::Mark(";" | "}" | "," | ")")
            )
            || self.token().is_word("else")
            || self.token().is_word("catch");
        Ok(StatKind::Return(if ends {
            Vec::new()
        } else {
            self.values()?
        }))
    }

    fn leave_loop(&mut self) -> Result<StatKind, Error> {
        let is_break = self.at_word("break");
        if !self.context.in_loop {
            let word = if is_break { "break" } else { "continue" };
            return Err(self.error(format!("'{word}' outside a loop")));
        }
        self.advance();
        Ok(if is_break {
            StatKind::Break
        } else {
            StatKind::Continue
        })
    }

    fn declaration(&mut self) -> Result<StatKind, Error> {
        let is_global = self.at_word("global");
        self.advance();
        let mut names = vec![self.name()?];
        while self.take_mark(",") {
            names.push(self.name()?);
        }
        Ok(if is_global {
            StatKind::Global(names)
        } else {
            StatKind::Nonlocal(names)
        })
    }

    /// One value or more after `=` or `return`.
    fn values(&mut self) -> Result<Vec<Expr>, Error> {
        let mut values = vec![self.whole_expression()?];
        while self.take_mark(",") {
            values.push(self.expression()?);
        }
        Ok(values)
    }

    fn assignment_or_expression(&mut self) -> Result<StatKind, Error> {
        if let Some(places) = self.patterns_before_equals() {
            return Ok(StatKind::Assign {
                places,
                values: self.values()?,
            });
        }
        if matches!(self.token().kind, TokenKind::Name(_)) && self.token_after(1).is_mark(":") {
            let place = self.expression()?;
            self.advance();
            self.type_()?;
            self.expect_mark("=")?;
            return Ok(StatKind::Assign {
                places: vec![place],
                values: self.values()?,
            });
        }
        let first = self.whole_expression()?;
        if let Some(op) = self.compound_operator() {
            let place = place(first)?;
            self.advance();
            return Ok(StatKind::Compound {
                place,
                op,
                value: self.whole_expression()?,
            });
        }
        if !self.at_mark("=") && !self.at_mark(",") {
            return Ok(StatKind::Expr(first));
        }
        // An arm of a `match` ends with a comma too, and its caller reads that.
        if self.at_mark(",") && !self.assigns_after_commas() {
            return Ok(StatKind::Expr(first));
        }
        let mut places = vec![place(first)?];
        while self.take_mark(",") {
            places.push(self.place()?);
        }
        self.expect_mark("=")?;
        Ok(StatKind::Assign {
            places,
            values: self.values()?,
        })
    }

    fn compound_operator(&self) -> Option<&'static str> {
        match self.token().kind {
            TokenKind::Mark(mark) => mark
                .strip_suffix('=')
                .filter(|op| !matches!(*op, "" | "=" | "!" | "<" | ">")),
            _ => None,
        }
    }

    /// Whether more places and an `=` follow the comma at the current token.
    fn assigns_after_commas(&mut self) -> bool {
        let (start, context) = (self.at, self.context);
        let mut found = true;
        while found && self.take_mark(",") {
            found = self.place().is_ok();
        }
        found = found && self.at_mark("=");
        (self.at, self.context) = (start, context);
        found
    }

    /// Reads the places of an assignment that starts with a pattern, and its `=`. When there is no
    /// such assignment, reads nothing.
    fn patterns_before_equals(&mut self) -> Option<Vec<Expr>> {
        if !self.at_mark("(") && !self.at_mark("{") {
            return None;
        }
        let (start, context) = (self.at, self.context);
        let mut places = Vec::new();
        while let Ok(place) = self.place() {
            places.push(place);
            if self.take_mark("=") {
                return Some(places);
            }
            if !self.take_mark(",") {
                break;
            }
        }
        (self.at, self.context) = (start, context);
        None
    }

    /// What an assignment stores into: a variable, a field, an element, or a pattern of them.
    fn place(&mut self) -> Result<Expr, Error> {
        let line = self.line();
        if self.take_mark("{") {
            let names = self.bracketed("}", |parser| parser.list("}", Self::name))?;
            if names.is_empty() {
                return Err(Error::new(line, "a pattern in braces needs a name"));
            }
            return Ok(Expr {
                kind: ExprKind::Fields(names),
                line,
            });
        }
        if self.at_mark("(") {
            let (start, context) = (self.at, self.context);
            self.advance();
            let places =
                self.nested(|parser| parser.bracketed(")", |parser| parser.list(")", Self::place)));
            if let Ok(places) = places
                && places.len() > 1
                && !self.at_mark(".")
                && !self.at_mark("[")
            {
                return Ok(Expr {
                    kind: ExprKind::Tuple(places),
                    line,
                });
            }
            (self.at, self.context) = (start, context);
        }
        place(self.suffixed()?)
    }

    /// The names that a loop, a comprehension, or a parameter gives.
    fn targets(&mut self) -> Result<Vec<Target>, Error> {
        let mut targets = vec![self.target()?];
        while self.take_mark(",") {
            targets.push(self.target()?);
        }
        Ok(targets)
    }

    fn target(&mut self) -> Result<Target, Error> {
        if self.take_mark("(") {
            let targets = self
                .nested(|parser| parser.bracketed(")", |parser| parser.list(")", Self::target)))?;
            if targets.len() < 2 {
                return Err(self.error("a pattern in parentheses needs two names or more"));
            }
            return Ok(Target::Tuple(targets));
        }
        if self.take_mark("{") {
            let names = self.bracketed("}", |parser| parser.list("}", Self::name))?;
            if names.is_empty() {
                return Err(self.error("a pattern in braces needs a name"));
            }
            return Ok(Target::Fields(names));
        }
        Ok(Target::Name(self.name()?))
    }

    /// The parameters and the body of a function.
    fn function(&mut self, place: Place) -> Result<Function, Error> {
        let (params, rest) = self.params(Rest::Allowed)?;
        if self.spelling != Spelling::Indented && self.take_mark(":") {
            self.type_()?;
        }
        let outer = self.context;
        self.context.in_loop = false;
        self.context.in_function = true;
        let has_block = self.at_mark(if self.spelling == Spelling::Indented {
            ":"
        } else {
            "{"
        });
        let body =
            if has_block && (self.spelling != Spelling::Indented || place == Place::Statement) {
                self.block(Gives::Value)?
            } else {
                // In the spelling with indentation, a function that is a value
                // may have the `:` too.
                if has_block {
                    self.advance();
                }
                let line = self.line();
                let value = match place {
                    Place::Statement => self.whole_expression()?,
                    Place::Value => self.expression()?,
                };
                Block {
                    stats: vec![Stat {
                        kind: StatKind::Expr(value),
                        line,
                    }],
                }
            };
        self.context = outer;
        Ok(Function { params, rest, body })
    }

    fn params(&mut self, rest: Rest) -> Result<(Vec<Param>, Option<String>), Error> {
        self.expect_mark("(")?;
        let mut params: Vec<Param> = Vec::new();
        let mut rest_name = None;
        self.bracketed(")", |parser| {
            parser.list(")", |parser| {
                if rest_name.is_some() {
                    return Err(parser.error("no parameter can follow the one after `...`"));
                }
                if rest == Rest::Allowed && parser.take_mark("...") {
                    rest_name = Some(parser.name()?);
                    return parser.annotation();
                }
                let target = parser.target()?;
                parser.annotation()?;
                let default = if parser.take_mark("=") {
                    Some(parser.expression()?)
                } else {
                    None
                };
                if default.is_none() && params.last().is_some_and(|param| param.default.is_some()) {
                    return Err(
                        parser.error("a parameter without a default follows one with a default")
                    );
                }
                params.push(Param { target, default });
                Ok(())
            })
        })?;
        Ok((params, rest_name))
    }

    /// The body after a header.
    fn block(&mut self, gives: Gives) -> Result<Block, Error> {
        let outer = self.context;
        self.context.brackets = 0;
        let block = if self.spelling == Spelling::Indented {
            self.expect_mark(":")?;
            self.indented(|parser, ends| parser.statements(gives, ends))
        } else {
            if self.token().first && outer.brackets == 0 {
                return Err(self
                    .error(format!(
                        "'{{' expected before the line that starts with {}",
                        self.token().text()
                    ))
                    .hint("the `{` of a body stays on the line of its header"));
            }
            self.expect_mark("{")?;
            let block = self.statements(gives, |parser| {
                parser.at_mark("}") || parser.token().kind == TokenKind::End
            })?;
            self.expect_mark("}")?;
            Ok(block)
        }?;
        self.context = outer;
        Ok(block)
    }

    /// Reads a body held by indentation, on the rest of the line or on the deeper lines below.
    fn indented<T>(
        &mut self,
        read: impl FnOnce(&mut Self, &dyn Fn(&Self) -> bool) -> Result<T, Error>,
    ) -> Result<T, Error> {
        let outer = self.context;
        let token = self.token();
        let result = if token.first && token.column > outer.indent {
            self.context.indent = token.column;
            self.context.on_header_line = false;
            read(self, &|parser| {
                let token = parser.token();
                token.kind == TokenKind::End
                    || (token.first && token.column < parser.context.indent)
            })?
        } else if token.first || token.kind == TokenKind::End {
            return Err(self
                .error("a body expected after this line's header")
                .hint("indent the lines of a body deeper than its header"));
        } else {
            self.context.on_header_line = true;
            read(self, &|parser| {
                let token = parser.token();
                let ends = matches!(
                    token.kind,
                    TokenKind::End | TokenKind::Mark("," | ")" | "]" | "}")
                );
                ends || token.first || token.is_word("else") || token.is_word("catch")
            })?
        };
        self.context = outer;
        Ok(result)
    }

    /// Whether the current token goes on with an `if` or a `try` whose first body is read.
    fn goes_on(&self) -> bool {
        self.spelling != Spelling::Indented
            || !self.token().first
            || (self.token().column == self.context.indent && !self.context.on_header_line)
    }
}

/// Where a function stands, which decides the bodies it can have in the spelling with indentation.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Place {
    Statement,
    Value,
}

/// Whether `...name` can end the parameters.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Rest {
    Allowed,
    Refused,
}

/// Checks that an expression is something an assignment can store into.
fn place(value: Expr) -> Result<Expr, Error> {
    let line = value.line;
    match &value.kind {
        ExprKind::Name(_) | ExprKind::Fields(_) => Ok(value),
        ExprKind::Tuple(places) if places.len() > 1 => Ok(value),
        ExprKind::Chain { suffixes, .. } => {
            let optional = suffixes.iter().any(|suffix| suffix.optional);
            match suffixes.last().map(|suffix| &suffix.kind) {
                Some(SuffixKind::Field(_) | SuffixKind::Index(_)) if !optional => Ok(value),
                Some(SuffixKind::Field(_) | SuffixKind::Index(_)) => Err(Error::new(
                    line,
                    "cannot assign to a place that `?` may skip",
                )
                .hint("test for nil with an `if` first")),
                Some(SuffixKind::Slice(_)) => Err(Error::new(line, "cannot assign to a slice")),
                _ => Err(Error::new(line, "cannot assign to this expression")),
            }
        }
        _ => Err(Error::new(line, "cannot assign to this expression")),
    }
}

/// Refuses a statement that another one follows, when it never goes on or does nothing.
fn check_goes_on(stat: &Stat) -> Result<(), Error> {
    let word = match &stat.kind {
        StatKind::Return(_) => "return",
        StatKind::Break => "break",
        StatKind::Continue => "continue",
        _ => return check_does_something(stat),
    };
    Err(Error::new(
        stat.line,
        format!("code after '{word}' never runs"),
    ))
}

/// Refuses an expression that is a statement and does nothing.
fn check_does_something(stat: &Stat) -> Result<(), Error> {
    match &stat.kind {
        StatKind::Expr(value) if !does_something(value) => {
            Err(Error::new(stat.line, "this value is never used"))
        }
        _ => Ok(()),
    }
}

fn does_something(value: &Expr) -> bool {
    match &value.kind {
        ExprKind::If { .. } | ExprKind::Match { .. } | ExprKind::Try { .. } => true,
        ExprKind::And(_, right) | ExprKind::Or(_, right) | ExprKind::Coalesce(_, right) => {
            does_something(right)
        }
        ExprKind::Paren(inner) => does_something(inner),
        ExprKind::Chain { suffixes, .. } => matches!(
            suffixes.last(),
            Some(Suffix {
                kind: SuffixKind::Call(_) | SuffixKind::Propagate,
                ..
            })
        ),
        _ => false,
    }
}
