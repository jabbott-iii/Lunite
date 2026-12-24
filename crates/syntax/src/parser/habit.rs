//! Python's syntax where Lunite has syntax of its own: [`Habit`], which a
//! [`ParseError`](crate::ParseError) holds when `elif`, `def`, or a `:` at the end of a block's
//! header caused it (ADR-0083: Python's syntax gets a hint and a fix, beside a message that doesn't
//! change). A module of its own because the parser looks for these only once it has found an
//! error: `elif` and `def` are ordinary names, so a source with no error never reaches this code,
//! apart from the [`Scope`] that says where to look.

use super::{ParseErrorKind, Parser, closes, opens};
use crate::diagnostic::{Edit, Fix};
use crate::{Span, TokenKind};

use HabitKind as H;
use ParseErrorKind as E;
use TokenKind as T;

/// Python's syntax that caused a syntax error, where Lunite writes something else.
///
/// [`ParseError::diagnostic`](crate::ParseError::diagnostic) adds [`Habit::note`] and
/// [`Habit::fix`] to the error's diagnostic. The error's message, line, and span are the same as
/// without it.
///
/// # Examples
///
/// ```
/// use lunite_syntax::{HabitKind, Limits, Origin, SourceId, lex, parse, Event};
///
/// # fn main() -> Result<(), Box<dyn std::error::Error>> {
/// let source = b"if x:\n  print(x)\nend\n";
/// let lexed = lex(source, SourceId::new(0), Origin::String, &Limits::default())?;
/// let events = parse(source, &lexed)?;
/// let error = events.iter().find_map(|event| match event {
///     Event::Error(error) => Some(error),
///     _ => None,
/// });
/// let error = error.ok_or("a syntax error")?;
/// assert_eq!(error.to_string(), "'then' expected near 'end'");
/// assert_eq!(error.line, 3);
/// let habit = error.habit.as_deref().ok_or("a habit of Python's")?;
/// assert_eq!((habit.kind, habit.line), (HabitKind::ColonForThen, 1));
/// assert_eq!(habit.note(), "write `then` in place of the `:` at the end of line 1");
/// # Ok(())
/// # }
/// ```
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Habit {
    /// What Python's syntax is.
    pub kind: HabitKind,
    /// The bytes that the fix replaces: the name `elif` or `def`, or the `:` and the spaces and
    /// tabs right before it.
    pub span: Span,
    /// The line of the name or of the `:`, which can come before the error's line.
    pub line: u32,
}

/// The kinds of [`Habit`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum HabitKind {
    /// `elif` in an `if` statement, for `elseif`.
    Elif,
    /// `def` before a function's name, for `function`.
    Def,
    /// A `:` that ends a line after the condition of an `if` or an `elseif`, for `then`.
    ColonForThen,
    /// A `:` that ends a line after the condition of a `while` or the values of a `for`, for
    /// `do`.
    ColonForDo,
    /// A `:` that ends a line after `else`, after which nothing belongs.
    ColonAfterElse,
    /// A `:` that ends a line after a function's parameters, after which nothing belongs.
    ColonAfterParameters,
}

impl Habit {
    /// Returns the note that says what to write instead, such as "did you mean `elseif`?".
    ///
    /// The note for a `:` names its line, because the error can be at a token on a later one.
    #[must_use]
    pub fn note(&self) -> String {
        let line = self.line;
        match self.kind {
            H::Elif => "did you mean `elseif`?".to_owned(),
            H::Def => "did you mean `function`?".to_owned(),
            H::ColonForThen => {
                format!("write `then` in place of the `:` at the end of line {line}")
            }
            H::ColonForDo => format!("write `do` in place of the `:` at the end of line {line}"),
            H::ColonAfterElse => {
                format!("remove the `:` at the end of line {line}: `else` takes none")
            }
            H::ColonAfterParameters => {
                format!(
                    "remove the `:` at the end of line {line}: a function's parameters take none"
                )
            }
        }
    }

    /// Returns the edit that writes Lunite's syntax in place of Python's.
    #[must_use]
    pub fn fix(&self) -> Fix {
        let (message, text) = match self.kind {
            H::Elif => ("replace 'elif' with 'elseif'", "elseif"),
            H::Def => ("replace 'def' with 'function'", "function"),
            // The span takes in the blanks before the `:`, and `if x:` has none, so the word brings
            // the space it needs.
            H::ColonForThen => ("replace ':' with 'then'", " then"),
            H::ColonForDo => ("replace ':' with 'do'", " do"),
            H::ColonAfterElse | H::ColonAfterParameters => ("remove ':'", ""),
        };
        Fix {
            message: message.to_owned(),
            edits: vec![Edit {
                span: self.span,
                text: text.as_bytes().to_vec(),
            }],
        }
    }
}

/// What a block belongs to, as far as a [`Habit`] in it needs to know.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Holder {
    /// An `if` or an `elseif`, after its `then`: the only blocks that an `elseif` may end.
    Then,
    /// An `else`.
    Else,
    /// A function.
    Function,
    /// Any other statement, or the main chunk.
    Other,
}

/// Where the parser is in the innermost block, by the positions of tokens, so that once it finds an
/// error, it can look for the [`Habit`] that caused it.
#[derive(Clone, Copy, Debug)]
pub(super) struct Scope {
    /// What the block belongs to.
    holder: Holder,
    /// The first token of the statement before the current one, or in the block's first
    /// statement, of that statement itself.
    before: usize,
    /// The first token of the statement that the parser is in, or read last.
    statement: usize,
    /// The first token of the header that the parser is in, or read last: the statement's own, or
    /// a later `elseif`, `else`, or `if` of it.
    header: usize,
    /// The token up to which the parser has looked for a `:` that ends a header's line, so that it
    /// gives one `:` to one error only.
    looked_up_to: usize,
}

/// How many times over the parser may look at a source's tokens again, in all, to find the `:` that
/// ends a header's line.
///
/// The headers of a block share no tokens, so each block's errors take at most one look at each of
/// its tokens. But a header can hold a function, whose block can hold a header that holds
/// another, so without this limit, an error in each of 97 nested functions' headers would take 97
/// looks at the tokens of the innermost.
const LOOKS_PER_TOKEN: usize = 8;

/// Returns how many tokens the parser may look at again in a source of `tokens` tokens.
pub(super) const fn looks(tokens: usize) -> usize {
    tokens.saturating_mul(LOOKS_PER_TOKEN)
}

impl Scope {
    /// Returns the scope of a block that `holder` holds, whose first token is at `start`.
    pub(super) const fn new(holder: Holder, start: usize) -> Self {
        Self {
            holder,
            before: start,
            statement: start,
            header: start,
            looked_up_to: start,
        }
    }

    /// Goes on to the block's next statement, whose first token is at `start`.
    pub(super) const fn start_statement(&mut self, start: usize) {
        self.before = self.statement;
        self.statement = start;
        self.header = start;
    }

    /// Returns the position of the first token of the statement read last.
    pub(super) const fn last_statement(&self) -> usize {
        self.statement
    }

    /// Goes on to the header that the token at `start` starts, in the current statement.
    pub(super) const fn start_header(&mut self, start: usize) {
        self.header = start;
    }

    /// Goes on to the statement that the last header starts: an `if` that the parser read as part
    /// of the statement before it.
    pub(super) const fn start_statement_at_header(&mut self) {
        self.start_statement(self.header);
    }
}

/// Returns whether a token of `kind` can start an expression, and so a condition.
const fn starts_expression(kind: TokenKind) -> bool {
    matches!(
        kind,
        T::Nil
            | T::True
            | T::False
            | T::Integer
            | T::Float
            | T::String
            | T::FStringStart
            | T::DotDotDot
            | T::Function
            | T::Name
            | T::LeftParen
            | T::LeftBracket
            | T::LeftBrace
            | T::Not
            | T::Minus
            | T::Plus
            | T::Tilde
            | T::Hash
            | T::Error
    )
}

impl Parser<'_> {
    /// Returns the habit of Python's that caused an error of `kind` at the current token, if one
    /// did.
    ///
    /// An error between brackets has none: each habit is outside them, so the error is about what
    /// they hold.
    pub(super) fn habit(&mut self, kind: &ParseErrorKind) -> Option<Habit> {
        if self.in_brackets {
            return None;
        }
        let Scope {
            before, statement, ..
        } = self.scope;
        match kind {
            // `elif x then` and `def f(x)`: a name that starts a statement, then another token.
            E::SyntaxError => self.def().or_else(|| self.elif_statement(statement)),
            // `elif (x) then`: a call, and then a token that starts no statement.
            E::UnexpectedSymbol if self.pos == statement => self
                .colon_before_block()
                .or_else(|| self.elif_statement(before)),
            // `if x:` and a statement on the next line, whose first name reads as a method's.
            E::Expected(T::Name) | E::FunctionArgumentsExpected => self
                .elif_statement(statement)
                .or_else(|| self.colon_in_header()),
            E::Expected(T::Then | T::Do | T::Else) => self.colon_in_header(),
            // `return x` ends a block, so an `elif` after it comes where `end` must.
            E::Expected(T::End)
            | E::Unclosed {
                expected: T::End, ..
            } => self.elif_after_return(),
            _ => None,
        }
    }

    /// Returns the habit `def`, when the current statement starts with that name and the current
    /// token is a name right after it.
    fn def(&self) -> Option<Habit> {
        let start = self.scope.statement;
        let named = self.pos == start.saturating_add(1) && self.at(T::Name);
        (named && self.is_name(start, b"def")).then(|| self.name_habit(H::Def, start))
    }

    /// Returns the habit `elif`, when the statement that starts at `start` is in the block of an
    /// `if` or an `elseif` and has it, as [`Parser::elif_of`] says.
    fn elif_statement(&self, start: usize) -> Option<Habit> {
        if self.scope.holder != Holder::Then {
            return None;
        }
        self.elif_of(start)
    }

    /// Returns the habit `elif`, when the block of an `if` statement that has no `else` has just
    /// ended, at a token that isn't its `end`, and either that token is the `elif`, as after
    /// `return x`, or the block's last statement has it.
    fn elif_after_return(&self) -> Option<Habit> {
        if !matches!(self.token_at(self.scope.header).kind, T::If | T::Elseif) {
            return None;
        }
        self.elif_of(self.pos)
            .or_else(|| self.elif_of(self.last_ended))
    }

    /// Returns the habit `elif` of the statement that starts at `start`, when it starts with that
    /// name and what follows can start a condition.
    ///
    /// A `return` with no value takes an `elif` on the next line as its value, so the `elif` may
    /// also come after a `return`, when it starts a line or the error is right after it: in
    /// `return elif(x)`, it is a function's name.
    fn elif_of(&self, start: usize) -> Option<Habit> {
        let mut at = start;
        if self.token_at(start).kind == T::Return {
            at = start.saturating_add(1);
            if !self.starts_line(at) && self.pos != at.saturating_add(1) {
                return None;
            }
        }
        // An `=` after the name assigns to a variable of that name.
        let condition = starts_expression(self.token_at(at.saturating_add(1)).kind);
        (condition && self.is_name(at, b"elif")).then(|| self.name_habit(H::Elif, at))
    }

    /// Returns the habit of a `:` that is the first token of the block of an `else` or a
    /// function, when it is the current token and ends its line.
    fn colon_before_block(&self) -> Option<Habit> {
        let kind = match self.scope.holder {
            Holder::Else => H::ColonAfterElse,
            Holder::Function => H::ColonAfterParameters,
            Holder::Then | Holder::Other => return None,
        };
        (self.scope.before == self.pos && self.at(T::Colon) && self.ends_line(self.pos))
            .then(|| self.colon_habit(kind, self.pos))
    }

    /// Returns the habit of the first `:` that ends its line outside brackets in the header that
    /// the parser is in, up to the current token, when the header is one that `then` or `do` ends.
    ///
    /// It goes back only to the token where it last started in this block, since it found the first
    /// `:` before that one, or none, and it finds nothing once it has looked at as many tokens as
    /// [`LOOKS_PER_TOKEN`] allows.
    fn colon_in_header(&mut self) -> Option<Habit> {
        let kind = match self.token_at(self.scope.header).kind {
            T::If | T::Elseif => H::ColonForThen,
            T::While | T::For => H::ColonForDo,
            _ => return None,
        };
        let from = self.scope.header.max(self.scope.looked_up_to);
        self.scope.looked_up_to = self.pos;
        let looks = self.pos.saturating_sub(from);
        self.looks_left = self.looks_left.checked_sub(looks)?;
        let mut found = None;
        let mut depth = 0_u32;
        for at in (from..self.pos).rev() {
            let kind = self.token_at(at).kind;
            if closes(kind) {
                depth = depth.saturating_add(1);
            } else if opens(kind) {
                depth = depth.saturating_sub(1);
            } else if kind == T::Function && depth == 0 {
                // The `:` found can be in the function's body, which has headers of its own.
                found = None;
            } else if kind == T::Colon && depth == 0 && self.ends_line(at) {
                found = Some(at);
            }
        }
        let current = (self.at(T::Colon) && self.ends_line(self.pos)).then_some(self.pos);
        found.or(current).map(|at| self.colon_habit(kind, at))
    }

    /// Returns whether the token at `at` is the name `name`.
    fn is_name(&self, at: usize, name: &[u8]) -> bool {
        self.text(self.token_at(at)) == name
    }

    /// Returns whether the token at `at` ends its line: the next one starts on a later line, or is
    /// the end of the source.
    fn ends_line(&self, at: usize) -> bool {
        let next = at.saturating_add(1);
        self.token_at(next).kind == T::Eof || self.starts_line(next)
    }

    /// Returns the habit `kind` of the name at `at`.
    fn name_habit(&self, kind: HabitKind, at: usize) -> Habit {
        let token = self.token_at(at);
        Habit {
            kind,
            span: token.span,
            line: self.end_line(token),
        }
    }

    /// Returns the habit `kind` of the `:` at `at`, whose span takes in the spaces and tabs right
    /// before it, so that the fix leaves none at the end of the line.
    fn colon_habit(&self, kind: HabitKind, at: usize) -> Habit {
        let token = self.token_at(at);
        let start = crate::lexer::index(token.span.start);
        let blanks = self
            .source
            .iter()
            .take(start)
            .rev()
            .take_while(|&&byte| matches!(byte, b' ' | b'\t'))
            .count();
        let blanks = u32::try_from(blanks).unwrap_or(0);
        Habit {
            kind,
            span: Span {
                start: token.span.start.saturating_sub(blanks),
                ..token.span
            },
            line: self.end_line(token),
        }
    }
}
