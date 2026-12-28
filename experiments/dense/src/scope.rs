//! Finds what each name means, and which names each function assigns.

use std::collections::BTreeSet;

use crate::ast::{
    Block, Clause, Expr, ExprKind, Function, Param, Pattern, Piece, Stat, StatKind, SuffixKind,
    Target,
};

/// What a name means where it stands.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Meaning {
    /// A variable of this function.
    Local,
    /// A variable of a function around this one.
    Upvalue,
    /// A field of the instance, in a method.
    Field,
    /// A method of the instance, in a method.
    Method,
    /// A name that some function declares `global`.
    Global,
    /// A name of the library.
    Library,
}

/// One place that gives names, from a whole function down to one pass of a loop.
#[derive(Debug)]
pub(crate) enum Scope {
    Function {
        locals: BTreeSet<String>,
        globals: BTreeSet<String>,
    },
    /// The names that a loop, a pattern, or a `catch` gives.
    Body(BTreeSet<String>),
    /// The fields and the methods that a type's methods see.
    Type {
        fields: BTreeSet<String>,
        methods: BTreeSet<String>,
    },
}

/// The scopes around the code being translated, innermost last.
#[derive(Debug)]
pub(crate) struct Scopes {
    stack: Vec<Scope>,
    /// Every name that the script declares `global`, in any function.
    globals: BTreeSet<String>,
    library: &'static [&'static str],
}

impl Scopes {
    pub(crate) fn new(script: &Block, library: &'static [&'static str]) -> Self {
        let mut globals = BTreeSet::new();
        visit_blocks(script, &mut |block| {
            for stat in &block.stats {
                if let StatKind::Global(names) = &stat.kind {
                    globals.extend(names.iter().cloned());
                }
            }
        });
        Self {
            stack: Vec::new(),
            globals,
            library,
        }
    }

    /// Enters a function with these parameters and body.
    pub(crate) fn enter_function(&mut self, params: BTreeSet<String>, body: &Block) {
        let (mut globals, mut nonlocals) = (BTreeSet::new(), BTreeSet::new());
        for stat in statements_of_function(body) {
            match &stat.kind {
                StatKind::Global(names) => globals.extend(names.iter().cloned()),
                StatKind::Nonlocal(names) => nonlocals.extend(names.iter().cloned()),
                _ => {}
            }
        }
        // In a method, a field's name is the field, so assigning it makes no local.
        let mut locals: BTreeSet<String> = assigned(body)
            .into_iter()
            .filter(|name| !globals.contains(name) && !nonlocals.contains(name))
            .filter(|name| !matches!(self.find(name), Some(Meaning::Field | Meaning::Method)))
            .collect();
        locals.extend(params);
        self.stack.push(Scope::Function { locals, globals });
    }

    pub(crate) fn enter(&mut self, scope: Scope) {
        self.stack.push(scope);
    }

    pub(crate) fn leave(&mut self) {
        self.stack.pop();
    }

    /// Adds a name to the innermost scope.
    pub(crate) fn declare(&mut self, name: &str) {
        match self.stack.last_mut() {
            Some(Scope::Body(names) | Scope::Function { locals: names, .. }) => {
                names.insert(name.to_owned());
            }
            Some(Scope::Type { .. }) | None => {}
        }
    }

    /// What a name means here, or nothing when no scope and no library function has it.
    pub(crate) fn find(&self, name: &str) -> Option<Meaning> {
        let mut here = Meaning::Local;
        for scope in self.stack.iter().rev() {
            match scope {
                Scope::Body(names) if names.contains(name) => return Some(here),
                Scope::Function { locals, .. } if locals.contains(name) => return Some(here),
                Scope::Function { globals, .. } if globals.contains(name) => {
                    return Some(Meaning::Global);
                }
                Scope::Type { fields, .. } if fields.contains(name) => return Some(Meaning::Field),
                Scope::Type { methods, .. } if methods.contains(name) => {
                    return Some(Meaning::Method);
                }
                Scope::Function { .. } => here = Meaning::Upvalue,
                Scope::Body(_) | Scope::Type { .. } => {}
            }
        }
        if self.globals.contains(name) {
            return Some(Meaning::Global);
        }
        self.library.contains(&name).then_some(Meaning::Library)
    }

    /// Whether the innermost type has a field of this name.
    pub(crate) fn is_own_field(&self, name: &str) -> bool {
        let fields = self.stack.iter().rev().find_map(|scope| match scope {
            Scope::Type { fields, .. } => Some(fields),
            Scope::Function { .. } | Scope::Body(_) => None,
        });
        fields.is_some_and(|fields| fields.contains(name))
    }
}

/// The names that a target gives.
pub(crate) fn target_names(target: &Target, names: &mut BTreeSet<String>) {
    match target {
        Target::Name(name) => {
            names.insert(name.clone());
        }
        Target::Tuple(targets) => targets
            .iter()
            .for_each(|target| target_names(target, names)),
        Target::Fields(fields) => names.extend(fields.iter().cloned()),
    }
}

/// The names that a function's parameters give.
pub(crate) fn param_names(params: &[Param], rest: Option<&str>) -> BTreeSet<String> {
    let mut names: BTreeSet<String> = rest.map(str::to_owned).into_iter().collect();
    params
        .iter()
        .for_each(|param| target_names(&param.target, &mut names));
    names
}

/// The names that a pattern gives.
fn pattern_names(pattern: &Pattern, names: &mut BTreeSet<String>) {
    match pattern {
        Pattern::Name(name) => {
            names.insert(name.clone());
        }
        Pattern::Constant(_) | Pattern::Range(..) => {}
        Pattern::Tuple(parts) | Pattern::List(parts) | Pattern::Type { parts, .. } => {
            parts.iter().for_each(|part| pattern_names(part, names));
        }
        Pattern::Fields(fields) => fields
            .iter()
            .for_each(|(_, part)| pattern_names(part, names)),
    }
}

/// The names that a body assigns, apart from those that a loop, a pattern, or a `catch` in it
/// gives. The functions in it have names of their own.
pub(crate) fn assigned(body: &Block) -> BTreeSet<String> {
    let mut walk = Assigned {
        found: BTreeSet::new(),
        hidden: Vec::new(),
    };
    walk.block(body);
    walk.found
}

struct Assigned {
    found: BTreeSet<String>,
    /// The names of each body around the code being read.
    hidden: Vec<BTreeSet<String>>,
}

impl Assigned {
    fn add(&mut self, name: &str) {
        if !self.hidden.iter().any(|names| names.contains(name)) {
            self.found.insert(name.to_owned());
        }
    }

    fn within(&mut self, names: BTreeSet<String>, read: impl FnOnce(&mut Self)) {
        self.hidden.push(names);
        read(self);
        self.hidden.pop();
    }

    fn block(&mut self, block: &Block) {
        block.stats.iter().for_each(|stat| self.stat(stat));
    }

    fn stat(&mut self, stat: &Stat) {
        match &stat.kind {
            StatKind::Assign { places, .. } => places.iter().for_each(|place| self.place(place)),
            StatKind::Compound { place, .. } => self.place(place),
            StatKind::Function { name, .. } => self.add(name),
            StatKind::Type(declared) => self.add(&declared.name),
            StatKind::For {
                targets,
                body,
                values,
            } => {
                self.expr(values);
                let mut names = BTreeSet::new();
                targets
                    .iter()
                    .for_each(|target| target_names(target, &mut names));
                self.within(names, |walk| walk.block(body));
                return;
            }
            StatKind::While { body, .. } => self.block(body),
            StatKind::Alias
            | StatKind::Return(_)
            | StatKind::Break
            | StatKind::Continue
            | StatKind::Global(_)
            | StatKind::Nonlocal(_)
            | StatKind::Expr(_) => {}
        }
        for value in stat_values(stat) {
            self.expr(value);
        }
    }

    fn place(&mut self, place: &Expr) {
        match &place.kind {
            ExprKind::Name(name) => self.add(name),
            ExprKind::Tuple(places) => places.iter().for_each(|place| self.place(place)),
            ExprKind::Fields(names) => names.iter().for_each(|name| self.add(name)),
            _ => self.expr(place),
        }
    }

    /// Reads the bodies inside an expression.
    fn expr(&mut self, value: &Expr) {
        match &value.kind {
            ExprKind::Match { value, arms } => {
                self.expr(value);
                for arm in arms {
                    let mut names = BTreeSet::new();
                    arm.patterns
                        .iter()
                        .for_each(|pattern| pattern_names(pattern, &mut names));
                    self.within(names, |walk| {
                        arm.guard.iter().for_each(|guard| walk.expr(guard));
                        walk.block(&arm.body);
                    });
                }
            }
            ExprKind::Try {
                body,
                name,
                handler,
            } => {
                self.block(body);
                self.within(name.clone().into_iter().collect(), |walk| {
                    walk.block(handler)
                });
            }
            ExprKind::If { arms, otherwise } => {
                for (condition, body) in arms {
                    self.expr(condition);
                    self.block(body);
                }
                otherwise.iter().for_each(|body| self.block(body));
            }
            _ => for_each_child(value, &mut |child| self.expr(child)),
        }
    }
}

/// The expressions of a statement, apart from those of its bodies and its places.
fn stat_values(stat: &Stat) -> Vec<&Expr> {
    match &stat.kind {
        StatKind::Assign { values, .. } | StatKind::Return(values) => values.iter().collect(),
        StatKind::Compound { value, .. } => vec![value],
        StatKind::For { values, .. } => vec![values],
        StatKind::While { condition, .. } => vec![condition],
        StatKind::Expr(value) => vec![value],
        StatKind::Function { .. }
        | StatKind::Type(_)
        | StatKind::Alias
        | StatKind::Break
        | StatKind::Continue
        | StatKind::Global(_)
        | StatKind::Nonlocal(_) => Vec::new(),
    }
}

/// Calls `read` for each expression directly inside another. Leaves out the bodies of `if`,
/// `match`, `try`, and functions, whose callers read them as bodies.
pub(crate) fn for_each_child<'a>(value: &'a Expr, read: &mut dyn FnMut(&'a Expr)) {
    match &value.kind {
        ExprKind::Nil
        | ExprKind::True
        | ExprKind::False
        | ExprKind::Number(_)
        | ExprKind::Name(_)
        | ExprKind::Fields(_)
        | ExprKind::Function(_)
        | ExprKind::Try { .. } => {}
        ExprKind::String(pieces) => for_each_field(pieces, read),
        ExprKind::If { arms, .. } => arms.iter().for_each(|(condition, _)| read(condition)),
        ExprKind::Match { value, arms } => {
            read(value);
            arms.iter()
                .filter_map(|arm| arm.guard.as_ref())
                .for_each(&mut *read);
        }
        ExprKind::Choice {
            then,
            condition,
            otherwise,
        } => {
            [then, condition, otherwise]
                .into_iter()
                .for_each(|child| read(child));
        }
        ExprKind::Binary { left, right, .. }
        | ExprKind::And(left, right)
        | ExprKind::Or(left, right)
        | ExprKind::Coalesce(left, right)
        | ExprKind::Range(left, right)
        | ExprKind::Each {
            function: left,
            values: right,
            ..
        } => {
            read(left);
            read(right);
        }
        ExprKind::Unary { value, .. } | ExprKind::Paren(value) => read(value),
        ExprKind::Compare { first, rest } => {
            read(first);
            rest.iter().for_each(|(_, value)| read(value));
        }
        ExprKind::Chain { base, suffixes } => {
            read(base);
            for suffix in suffixes {
                match &suffix.kind {
                    SuffixKind::Field(_) | SuffixKind::Propagate => {}
                    SuffixKind::Index(index) => read(index),
                    SuffixKind::Slice(parts) => parts.iter().flatten().for_each(&mut *read),
                    SuffixKind::Call(args) => args.iter().for_each(|arg| read(&arg.value)),
                }
            }
        }
        ExprKind::List(items) | ExprKind::Tuple(items) => items.iter().for_each(read),
        ExprKind::Map(entries) => entries.iter().for_each(|(key, value)| {
            read(key);
            read(value);
        }),
        ExprKind::ListOf { item, clauses } => {
            read(item);
            for_each_clause(clauses, read);
        }
        ExprKind::MapOf {
            key,
            value,
            clauses,
        } => {
            read(key);
            read(value);
            for_each_clause(clauses, read);
        }
    }
}

fn for_each_field<'a>(pieces: &'a [Piece], read: &mut dyn FnMut(&'a Expr)) {
    for piece in pieces {
        if let Piece::Field(field) = piece {
            read(&field.value);
            field
                .spec
                .iter()
                .for_each(|spec| for_each_field(spec, read));
        }
    }
}

fn for_each_clause<'a>(clauses: &'a [Clause], read: &mut dyn FnMut(&'a Expr)) {
    for clause in clauses {
        match clause {
            Clause::For { values, .. } => read(values),
            Clause::If(condition) => read(condition),
        }
    }
}

/// Every statement of a function, those in its loops and other bodies included, but not those of
/// the functions in it.
fn statements_of_function(body: &Block) -> Vec<&Stat> {
    let mut found = Vec::new();
    collect(body, Functions::LeaveOut, &mut |block| {
        found.extend(&block.stats)
    });
    found
}

/// The names that the bodies of a function's `try` expressions assign.
pub(crate) fn names_assigned_in_try(body: &Block) -> BTreeSet<String> {
    let mut names = BTreeSet::new();
    collect(body, Functions::LeaveOut, &mut |block| {
        for value in block.stats.iter().flat_map(stat_values) {
            visit_tries(value, &mut |body| names.extend(assigned(body)));
        }
    });
    names
}

/// Calls `read` with the body of each `try` in an expression, apart from those in its bodies.
fn visit_tries(value: &Expr, read: &mut dyn FnMut(&Block)) {
    if let ExprKind::Try { body, .. } = &value.kind {
        read(body);
    }
    for_each_child(value, &mut |child| visit_tries(child, read));
}

/// Calls `read` for a body and for each body inside it, those of functions included.
pub(crate) fn visit_blocks<'a>(body: &'a Block, read: &mut dyn FnMut(&'a Block)) {
    collect(body, Functions::Include, read);
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Functions {
    Include,
    LeaveOut,
}

fn collect<'a>(body: &'a Block, functions: Functions, read: &mut dyn FnMut(&'a Block)) {
    read(body);
    let of_function = |function: &'a Function, read: &mut dyn FnMut(&'a Block)| {
        if functions == Functions::Include {
            for default in function
                .params
                .iter()
                .filter_map(|param| param.default.as_ref())
            {
                collect_in_expr(default, functions, read);
            }
            collect(&function.body, functions, read);
        }
    };
    for stat in &body.stats {
        match &stat.kind {
            StatKind::For { body, .. } | StatKind::While { body, .. } => {
                collect(body, functions, read)
            }
            StatKind::Function { function, .. } => of_function(function, read),
            StatKind::Type(declared) => {
                declared
                    .methods
                    .iter()
                    .for_each(|(_, function)| of_function(function, read));
            }
            StatKind::Assign { places, .. } => {
                places
                    .iter()
                    .for_each(|place| collect_in_expr(place, functions, read));
            }
            StatKind::Compound { place, .. } => collect_in_expr(place, functions, read),
            StatKind::Alias
            | StatKind::Return(_)
            | StatKind::Break
            | StatKind::Continue
            | StatKind::Global(_)
            | StatKind::Nonlocal(_)
            | StatKind::Expr(_) => {}
        }
        for value in stat_values(stat) {
            collect_in_expr(value, functions, read);
        }
    }
}

fn collect_in_expr<'a>(value: &'a Expr, functions: Functions, read: &mut dyn FnMut(&'a Block)) {
    match &value.kind {
        ExprKind::Function(function) if functions == Functions::Include => {
            for default in function
                .params
                .iter()
                .filter_map(|param| param.default.as_ref())
            {
                collect_in_expr(default, functions, read);
            }
            collect(&function.body, functions, read);
        }
        ExprKind::If { arms, otherwise } => {
            arms.iter()
                .for_each(|(_, body)| collect(body, functions, read));
            otherwise
                .iter()
                .for_each(|body| collect(body, functions, read));
        }
        ExprKind::Match { arms, .. } => {
            arms.iter()
                .for_each(|arm| collect(&arm.body, functions, read));
        }
        ExprKind::Try { body, handler, .. } => {
            collect(body, functions, read);
            collect(handler, functions, read);
        }
        _ => {}
    }
    for_each_child(value, &mut |child| collect_in_expr(child, functions, read));
}
