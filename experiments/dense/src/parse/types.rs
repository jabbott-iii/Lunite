//! Reads `type` declarations and annotations. The translation leaves annotations out, because
//! today's Lunite has no types and M17.3's test doesn't use them.

use super::{Parser, Place, Rest};
use crate::ast::{Function, Param, StatKind, Target, TypeDecl};
use crate::token::TokenKind;
use crate::{Error, Spelling};

impl Parser {
    /// Whether a type is declared here. `type` is a name everywhere else.
    pub(super) fn at_type_declaration(&self) -> bool {
        matches!(&self.token().kind, TokenKind::Name(name) if name == "type")
            && matches!(self.token_after(1).kind, TokenKind::Name(_))
            && !self.token_after(1).first
    }

    pub(super) fn type_declaration(&mut self) -> Result<StatKind, Error> {
        self.advance();
        let name = self.name()?;
        self.generics()?;
        if self.take_mark("=") {
            self.type_()?;
            return Ok(StatKind::Alias);
        }
        let (fields, _) = self.params(Rest::Refused)?;
        if let Some(Param {
            target: Target::Tuple(_) | Target::Fields(_),
            ..
        }) = fields
            .iter()
            .find(|field| !matches!(field.target, Target::Name(_)))
        {
            return Err(self.error("a field of a type is a name"));
        }
        let has_body = !self.on_new_line()
            && self.at_mark(if self.spelling == Spelling::Indented {
                ":"
            } else {
                "{"
            });
        let methods = if has_body {
            self.methods()?
        } else {
            Vec::new()
        };
        Ok(StatKind::Type(TypeDecl {
            name,
            fields,
            methods,
        }))
    }

    fn methods(&mut self) -> Result<Vec<(String, Function)>, Error> {
        self.advance();
        let outer = self.context;
        self.context.brackets = 0;
        let methods = if self.spelling == Spelling::Indented {
            self.indented(|parser, ends| parser.methods_until(ends))?
        } else {
            let methods = self.methods_until(&|parser: &Self| parser.at_mark("}"))?;
            self.expect_mark("}")?;
            methods
        };
        self.context = outer;
        Ok(methods)
    }

    fn methods_until(
        &mut self,
        ends: &dyn Fn(&Self) -> bool,
    ) -> Result<Vec<(String, Function)>, Error> {
        let mut methods = Vec::new();
        loop {
            while self.take_mark(";") {}
            if ends(self) {
                return Ok(methods);
            }
            if !self.take_word("fn") {
                return Err(self.error(format!("'fn' expected near {}", self.token().text())));
            }
            let name = self.name()?;
            self.generics()?;
            methods.push((name, self.function(Place::Statement)?));
            if !(self.at_mark(";") || self.on_new_line() || ends(self)) {
                return Err(self.unexpected());
            }
        }
    }

    /// `: type` after a name, when there is one.
    pub(super) fn annotation(&mut self) -> Result<(), Error> {
        if self.take_mark(":") {
            self.type_()
        } else {
            Ok(())
        }
    }

    /// `<A, B>` after the name of a function or a type, when there is one.
    pub(super) fn generics(&mut self) -> Result<(), Error> {
        if !self.take_mark("<") {
            return Ok(());
        }
        loop {
            self.name()?;
            if !self.take_mark(",") {
                return self.close_angle();
            }
        }
    }

    /// Reads one `>`, which may start a longer operator, such as the `>>` that closes two lists.
    fn close_angle(&mut self) -> Result<(), Error> {
        let rest = match self.token().kind {
            TokenKind::Mark(">") => {
                self.advance();
                return Ok(());
            }
            TokenKind::Mark(">>") => ">",
            TokenKind::Mark(">=") => "=",
            TokenKind::Mark(">>=") => ">=",
            _ => return self.expect_mark(">"),
        };
        self.tokens[self.at].kind = TokenKind::Mark(rest);
        Ok(())
    }

    /// Reads a type, and checks only its form.
    pub(super) fn type_(&mut self) -> Result<(), Error> {
        self.nested(|parser| {
            if parser.take_word("fn") {
                parser.expect_mark("(")?;
                parser.bracketed(")", |parser| parser.list(")", Self::type_))?;
                return parser.annotation();
            }
            loop {
                parser.basic_type()?;
                // After a `>`, the spelling with symbols reads a `?` as the start of an `if`.
                if parser.at_mark("?") || (parser.token().is_word("if") && parser.token().symbol) {
                    parser.advance();
                }
                if !parser.take_mark("|") {
                    return Ok(());
                }
            }
        })
    }

    fn basic_type(&mut self) -> Result<(), Error> {
        match self.token().kind {
            TokenKind::Word("nil" | "true" | "false") | TokenKind::String(_) => {
                self.advance();
                Ok(())
            }
            TokenKind::Mark("(") => {
                self.advance();
                self.bracketed(")", Self::type_)
            }
            TokenKind::Mark("{") => {
                self.advance();
                self.bracketed("}", |parser| {
                    parser.list("}", |parser| {
                        parser.any_name()?;
                        parser.expect_mark(":")?;
                        parser.type_()
                    })
                })?;
                Ok(())
            }
            _ => {
                self.name()?;
                while self.take_mark(".") {
                    self.any_name()?;
                }
                if !self.take_mark("<") {
                    return Ok(());
                }
                loop {
                    self.type_()?;
                    if !self.take_mark(",") {
                        return self.close_angle();
                    }
                }
            }
        }
    }
}
