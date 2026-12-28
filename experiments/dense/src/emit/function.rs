//! Writes functions, and the declarations of types.

use std::collections::BTreeSet;

use super::{Emitter, Looping, Returns, Sink, mark, variable};
use crate::Error;
use crate::ast::{Block, Function, Param, Target, TypeDecl};
use crate::scope::{Meaning, Scope, names_assigned_in_try, param_names};

/// The metamethods that a type can have.
const METAMETHODS: [&str; 26] = [
    "__add",
    "__sub",
    "__mul",
    "__div",
    "__idiv",
    "__mod",
    "__pow",
    "__unm",
    "__band",
    "__bor",
    "__bxor",
    "__bnot",
    "__shl",
    "__shr",
    "__eq",
    "__lt",
    "__le",
    "__len",
    "__contains",
    "__bool",
    "__call",
    "__index",
    "__newindex",
    "__tostring",
    "__format",
    "__gc",
];

/// The parameter that comes before those that a function writes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Receiver {
    None,
    /// `self`, in a method.
    Instance,
    /// The type, in the function that makes an instance.
    Type,
}

/// What a function's header says.
struct Header<'a> {
    /// What an error calls the function.
    name: &'a str,
    receiver: Receiver,
    params: &'a [Param],
    rest: Option<&'a str>,
}

impl Emitter {
    /// A function's code after the word `function`. `name` is what an error calls it.
    pub(super) fn function(&mut self, function: &Function, name: &str) -> Result<String, Error> {
        self.function_of(function, name, Receiver::None)
    }

    fn function_of(
        &mut self,
        function: &Function,
        name: &str,
        receiver: Receiver,
    ) -> Result<String, Error> {
        let rest = function.rest.as_deref();
        let header = Header {
            name,
            receiver,
            params: &function.params,
            rest,
        };
        let body = &function.body;
        self.function_with(&header, body, |emitter| emitter.body(body, &Sink::Return))
    }

    fn function_with(
        &mut self,
        header: &Header<'_>,
        body: &Block,
        write_body: impl FnOnce(&mut Self) -> Result<(), Error>,
    ) -> Result<String, Error> {
        let mut names = param_names(header.params, header.rest);
        let first = match header.receiver {
            Receiver::None => "",
            Receiver::Instance => {
                names.insert("self".to_owned());
                "self, "
            }
            Receiver::Type => "__of, ",
        };
        let outer = (
            std::mem::take(&mut self.out),
            self.needs_block,
            std::mem::replace(&mut self.returns, Returns::Plain),
            std::mem::replace(&mut self.looping, Looping::Outside),
        );
        self.scopes.enter_function(names.clone(), body);
        self.push(&format!("({first}...) "));
        self.params(header)?;
        self.prepare_try_names(body, &names);
        write_body(self)?;
        self.push("end");
        self.scopes.leave();
        let code = std::mem::replace(&mut self.out, outer.0);
        (self.needs_block, self.returns, self.looping) = (outer.1, outer.2, outer.3);
        Ok(code)
    }

    /// Reads the arguments, checks how many there are, and fills in the defaults.
    fn params(&mut self, header: &Header<'_>) -> Result<(), Error> {
        let params = header.params;
        let targets: Vec<&Target> = params.iter().map(|param| &param.target).collect();
        let mut names = Vec::with_capacity(targets.len());
        for target in &targets {
            names.push(match target {
                Target::Name(name) => variable(name),
                Target::Tuple(_) | Target::Fields(_) => format!("__{}", self.number()),
            });
        }
        if !names.is_empty() {
            self.push(&format!("local {} = ...; ", names.join(", ")));
        }
        self.count_check(params, header.rest.is_some(), header.name);
        for (param, name) in params.iter().zip(&names) {
            if let Some(default) = &param.default {
                self.push(&format!("if {name} is nil then "));
                self.push(&mark(default.line));
                self.value_into(default, &Sink::Store(name.clone()))?;
                self.push("end; ");
            }
            if !matches!(param.target, Target::Name(_)) {
                self.declare(&param.target, name);
            }
        }
        if let Some(rest) = header.rest {
            let gather = self.helper("gather");
            let rest = variable(rest);
            self.push(&format!("local {rest} = {gather}({}, ...); ", params.len()));
        }
        Ok(())
    }

    fn count_check(&mut self, params: &[Param], has_rest: bool, name: &str) {
        let most = params.len();
        let least = params
            .iter()
            .filter(|param| param.default.is_none())
            .count();
        let count = format!("{}(\"#\", ...)", self.helper("select"));
        let wrong = match (least, has_rest) {
            (0, true) => return,
            (_, true) => format!("{count} < {least}"),
            _ if least == most => format!("{count} != {most}"),
            (0, false) => format!("{count} > {most}"),
            _ => format!("not ({least} <= {count} <= {most})"),
        };
        let miscounted = self.helper("miscounted");
        let most = if has_rest {
            "nil".to_owned()
        } else {
            most.to_string()
        };
        self.push(&format!(
            "if {wrong} then {miscounted}(\"{name}\", {least}, {most}, {count}) end; "
        ));
    }

    /// Makes the names that a function assigns only inside a `try` its own variables. The body of a
    /// `try` runs in a function of its own, which then declares them `nonlocal`.
    pub(super) fn prepare_try_names(&mut self, body: &Block, params: &BTreeSet<String>) {
        for name in names_assigned_in_try(body) {
            let is_own = self.scopes.find(&name) == Some(Meaning::Local) && !params.contains(&name);
            if is_own {
                self.push(&format!("if false then {} = nil end; ", variable(&name)));
            }
        }
    }

    pub(super) fn type_declaration(&mut self, declared: &TypeDecl, line: u32) -> Result<(), Error> {
        let fields = field_names(declared, line)?;
        check_methods(declared, &fields, line)?;
        let header = Header {
            name: &declared.name,
            receiver: Receiver::Type,
            params: &declared.fields,
            rest: None,
        };
        let maker = self.function_with(&header, &Block::default(), |emitter| {
            let new = emitter.helper("new");
            let values = fields
                .iter()
                .map(|field| format!("[\"{field}\"] = {}", variable(field)));
            let values = values.collect::<Vec<_>>().join(", ");
            emitter.push(&format!("return ({new}(__of, {{{values}}})) "));
            Ok(())
        })?;
        let methods: BTreeSet<String> = declared
            .methods
            .iter()
            .map(|(name, _)| name.clone())
            .collect();
        self.scopes.enter(Scope::Type {
            fields: fields.iter().cloned().collect(),
            methods,
        });
        let mut codes = Vec::with_capacity(declared.methods.len());
        for (name, method) in &declared.methods {
            let code = self.function_of(method, name, Receiver::Instance)?;
            codes.push(format!("[\"{name}\"] = function{code}"));
        }
        self.scopes.leave();
        let make = self.helper("type");
        let names: Vec<String> = fields.iter().map(|name| format!("\"{name}\"")).collect();
        let (names, codes) = (names.join(", "), codes.join(", "));
        let text = format!(
            "{} = {make}(\"{}\", [{names}], function{maker}, {{{codes}}}); ",
            variable(&declared.name),
            declared.name
        );
        self.push(&text);
        Ok(())
    }
}

fn field_names(declared: &TypeDecl, line: u32) -> Result<Vec<String>, Error> {
    let mut names: Vec<String> = Vec::with_capacity(declared.fields.len());
    for field in &declared.fields {
        if let Target::Name(name) = &field.target {
            if names.contains(name) {
                let message = format!("the type '{}' has two fields '{name}'", declared.name);
                return Err(Error::new(line, message));
            }
            names.push(name.clone());
        }
    }
    Ok(names)
}

fn check_methods(declared: &TypeDecl, fields: &[String], line: u32) -> Result<(), Error> {
    let mut seen = BTreeSet::new();
    for (name, _) in &declared.methods {
        let owner = &declared.name;
        if fields.contains(name) {
            let message = format!("'{name}' is both a field and a method of '{owner}'");
            return Err(Error::new(line, message));
        }
        if !seen.insert(name) {
            return Err(Error::new(
                line,
                format!("the type '{owner}' has two methods '{name}'"),
            ));
        }
        if name.starts_with("__") && !METAMETHODS.contains(&name.as_str()) {
            let error = Error::new(line, format!("a type cannot have the metamethod '{name}'"));
            return Err(match name.as_str() {
                "__init__" | "__new" | "__new__" => {
                    error.hint("name the fields in the first line, as in `type Stack(items = [])`")
                }
                _ => error,
            });
        }
    }
    Ok(())
}
