"""Find what a program uses of Python that the form `subset` leaves out.

That form stands for a Lunite with the syntax of Python, so CPython runs its programs, once this
module has found nothing in them that such a Lunite would lack.
"""

import ast
import builtins

MODULES = ("json", "math", "re")

# Built-in functions that reach files, the keyboard, or the compiler.
FUNCTIONS = ("open", "input", "eval", "exec", "compile", "__import__", "breakpoint")

STATEMENTS = {
    ast.Yield: "`yield` (hint: build a list, and return it)",
    ast.YieldFrom: "`yield` (hint: build a list, and return it)",
    ast.With: "`with`",
    ast.AsyncFunctionDef: "`async`",
    ast.AsyncFor: "`async`",
    ast.AsyncWith: "`async`",
    ast.Await: "`await`",
}


def refusal(program):
    """What a program uses that Lunite lacks, as a message and its line, or None."""
    try:
        nodes = list(ast.walk(ast.parse(program)))
    except (SyntaxError, ValueError):
        return None
    bound = names_of(nodes)
    errors = error_types(nodes)
    found = [(node.lineno, what) for node in nodes for what in missing(node, bound, errors)]
    if not found:
        return None
    line, what = min(found)
    return f"there is no {what}", line


def names_of(nodes):
    """The names that the program gives a value, such as a function of its own."""
    names = {node.name for node in nodes if isinstance(node, (ast.FunctionDef, ast.ClassDef))}
    names |= {node.arg for node in nodes if isinstance(node, ast.arg)}
    return names | {
        node.id for node in nodes if isinstance(node, ast.Name) and isinstance(node.ctx, ast.Store)
    }


def error_types(nodes):
    """The names of Python's exceptions, and of the program's own ones."""
    errors = {
        name
        for name, value in vars(builtins).items()
        if isinstance(value, type) and issubclass(value, BaseException)
    }
    classes = [node for node in nodes if isinstance(node, ast.ClassDef) and node.bases]
    for node in sorted(classes, key=lambda node: node.lineno):
        if all(isinstance(base, ast.Name) and base.id in errors for base in node.bases):
            errors.add(node.name)
    return errors


def missing(node, bound, errors):
    """Each thing at one place of a program that Lunite lacks."""
    if type(node) in STATEMENTS:
        yield STATEMENTS[type(node)]
    modules = []
    if isinstance(node, ast.Import):
        modules = [name.name for name in node.names]
    elif isinstance(node, ast.ImportFrom):
        modules = [node.module or "."]
    for module in modules:
        if module not in MODULES:
            yield f"module `{module}` (hint: there are only `json`, `math`, and `re`)"
    if isinstance(node, (ast.FunctionDef, ast.ClassDef)) and node.decorator_list:
        yield "decorator"
    if isinstance(node, ast.ClassDef):
        inherits = [base.id if isinstance(base, ast.Name) else "" for base in node.bases]
        if node.keywords or not errors.issuperset(inherits):
            yield "inheritance except from exceptions"
    if isinstance(node, ast.Call) and isinstance(node.func, ast.Name):
        if node.func.id in FUNCTIONS and node.func.id not in bound:
            yield f"function `{node.func.id}`"
