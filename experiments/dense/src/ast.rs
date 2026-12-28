//! The syntax tree, which is the same for every spelling.

/// A sequence of statements.
#[derive(Debug, Default)]
pub(crate) struct Block {
    pub(crate) stats: Vec<Stat>,
}

#[derive(Debug)]
pub(crate) struct Stat {
    pub(crate) kind: StatKind,
    pub(crate) line: u32,
}

#[derive(Debug)]
pub(crate) enum StatKind {
    Assign {
        places: Vec<Expr>,
        values: Vec<Expr>,
    },
    Compound {
        place: Expr,
        op: &'static str,
        value: Expr,
    },
    Function {
        name: String,
        function: Function,
    },
    Type(TypeDecl),
    /// `type Name = …`, which means nothing when the script runs.
    Alias,
    For {
        targets: Vec<Target>,
        values: Expr,
        body: Block,
    },
    While {
        condition: Expr,
        body: Block,
    },
    Return(Vec<Expr>),
    Break,
    Continue,
    Global(Vec<String>),
    Nonlocal(Vec<String>),
    Expr(Expr),
}

#[derive(Debug)]
pub(crate) struct TypeDecl {
    pub(crate) name: String,
    pub(crate) fields: Vec<Param>,
    pub(crate) methods: Vec<(String, Function)>,
}

#[derive(Debug)]
pub(crate) struct Function {
    pub(crate) params: Vec<Param>,
    /// The name of `...rest`.
    pub(crate) rest: Option<String>,
    pub(crate) body: Block,
}

#[derive(Debug)]
pub(crate) struct Param {
    pub(crate) target: Target,
    pub(crate) default: Option<Expr>,
}

/// What a value is given to: a new name, or a pattern that takes it apart.
#[derive(Debug)]
pub(crate) enum Target {
    Name(String),
    Tuple(Vec<Target>),
    Fields(Vec<String>),
}

#[derive(Debug)]
pub(crate) struct Expr {
    pub(crate) kind: ExprKind,
    pub(crate) line: u32,
}

#[derive(Debug)]
pub(crate) enum ExprKind {
    Nil,
    True,
    False,
    Number(String),
    String(Vec<Piece>),
    Name(String),
    Function(Box<Function>),
    If {
        arms: Vec<(Expr, Block)>,
        otherwise: Option<Block>,
    },
    /// `then if condition else otherwise`
    Choice {
        then: Box<Expr>,
        condition: Box<Expr>,
        otherwise: Box<Expr>,
    },
    Match {
        value: Box<Expr>,
        arms: Vec<Arm>,
    },
    Try {
        body: Block,
        name: Option<String>,
        handler: Block,
    },
    Binary {
        op: &'static str,
        left: Box<Expr>,
        right: Box<Expr>,
    },
    Unary {
        op: &'static str,
        value: Box<Expr>,
    },
    And(Box<Expr>, Box<Expr>),
    Or(Box<Expr>, Box<Expr>),
    /// `a ?? b`
    Coalesce(Box<Expr>, Box<Expr>),
    /// `a < b <= c`
    Compare {
        first: Box<Expr>,
        rest: Vec<(Comparison, Expr)>,
    },
    Range(Box<Expr>, Box<Expr>),
    Chain {
        base: Box<Expr>,
        suffixes: Vec<Suffix>,
    },
    Paren(Box<Expr>),
    List(Vec<Expr>),
    Tuple(Vec<Expr>),
    Map(Vec<(Expr, Expr)>),
    /// `{a, b}`, which only an assignment's left side holds
    Fields(Vec<String>),
    ListOf {
        item: Box<Expr>,
        clauses: Vec<Clause>,
    },
    MapOf {
        key: Box<Expr>,
        value: Box<Expr>,
        clauses: Vec<Clause>,
    },
    /// `f'xs` and `f?'xs`, of the spelling with symbols
    Each {
        function: Box<Expr>,
        values: Box<Expr>,
        keep: bool,
    },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Comparison {
    /// An operator that today's Lunite spells the same way.
    Plain(&'static str),
    In,
    NotIn,
    Is,
    IsNot,
}

/// A part of a string.
#[derive(Debug)]
pub(crate) enum Piece {
    /// Text, escaped as today's Lunite writes it between double quotes.
    Text(String),
    Field(Field),
}

#[derive(Debug)]
pub(crate) struct Field {
    pub(crate) value: Expr,
    /// The source text before `=`, escaped, when the field shows it.
    pub(crate) shown: Option<String>,
    pub(crate) repr: bool,
    pub(crate) spec: Option<Vec<Piece>>,
}

#[derive(Debug)]
pub(crate) struct Suffix {
    pub(crate) kind: SuffixKind,
    pub(crate) line: u32,
    /// Whether a `?` before it skips the rest of the chain when the value is nil.
    pub(crate) optional: bool,
}

#[derive(Debug)]
pub(crate) enum SuffixKind {
    Field(String),
    Index(Expr),
    Slice([Option<Expr>; 3]),
    Call(Vec<Arg>),
    /// `e?`, which returns nil from the function when `e` is nil
    Propagate,
}

#[derive(Debug)]
pub(crate) struct Arg {
    pub(crate) value: Expr,
    pub(crate) spread: bool,
}

#[derive(Debug)]
pub(crate) enum Clause {
    For { targets: Vec<Target>, values: Expr },
    If(Expr),
}

#[derive(Debug)]
pub(crate) struct Arm {
    pub(crate) patterns: Vec<Pattern>,
    pub(crate) guard: Option<Expr>,
    pub(crate) body: Block,
    pub(crate) line: u32,
}

#[derive(Debug)]
pub(crate) enum Pattern {
    /// A name, which matches anything. `_` names nothing.
    Name(String),
    Constant(Expr),
    Range(Expr, Expr),
    Tuple(Vec<Pattern>),
    List(Vec<Pattern>),
    Fields(Vec<(String, Pattern)>),
    Type {
        value: Expr,
        parts: Vec<Pattern>,
    },
}
