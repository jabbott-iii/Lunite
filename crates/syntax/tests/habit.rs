//! Tests of the notes and fixes for Python's syntax (ADR-0083), through the public API: each form of
//! `elif`, `def`, and a `:` at the end of a header that causes an error, the exact source that its
//! fix gives, and the near misses, which get neither.

use lunite_syntax::{
    Diagnostic, Edit, Event, Habit, HabitKind, Limits, Origin, SourceId, Span, SyntaxTree,
    diagnostics, lex, parse,
};

const ELSEIF: &str = "did you mean `elseif`?";
const FUNCTION: &str = "did you mean `function`?";

/// Returns the diagnostics of `source`.
fn diagnosed(source: &str) -> Vec<Diagnostic> {
    let source = source.as_bytes();
    let lexed = lex(source, SourceId::new(0), Origin::String, &Limits::default())
        .expect("each test's source is short");
    let events = parse(source, &lexed).expect("the source reads within the budget");
    diagnostics(&lexed, &events)
}

/// Returns `source` with `edit` made.
fn edited(source: &str, edit: &Edit) -> String {
    let start = usize::try_from(edit.span.start).expect("small");
    let end = usize::try_from(edit.span.end).expect("small");
    let text = std::str::from_utf8(&edit.text).expect("UTF-8");
    format!("{}{text}{}", &source[..start], &source[end..])
}

/// Returns the message, the notes, and the source that the fix gives, of the first error of
/// `source`, which must have one fix.
fn first_fixed(source: &str) -> (String, Vec<String>, String) {
    let found = diagnosed(source);
    let first = found
        .first()
        .unwrap_or_else(|| panic!("{source:?} has no error"));
    let [fix] = first.fixes.as_slice() else {
        panic!("one fix for {source:?}: {first:?}");
    };
    let [edit] = fix.edits.as_slice() else {
        panic!("one edit for {source:?}: {fix:?}");
    };
    (
        first.message.clone(),
        first.notes.clone(),
        edited(source, edit),
    )
}

/// Checks that the first error of each source has the message, the note, and the fixed source
/// beside it, and that the fixed source has no error.
fn check_each(cases: &[(&str, &str, &str, &str)]) {
    for (source, message, note, fixed) in cases {
        assert_eq!(
            first_fixed(source),
            (
                (*message).to_owned(),
                vec![(*note).to_owned()],
                (*fixed).to_owned()
            ),
            "{source:?}"
        );
        assert_eq!(diagnosed(fixed), [], "{fixed:?}");
    }
}

/// Checks that each source has the first message beside it, and that no error of it has a note or
/// a fix.
fn check_no_habit(cases: &[(&str, &str)]) {
    for (source, message) in cases {
        let found = diagnosed(source);
        assert_eq!(
            found.first().map(|first| first.message.as_str()),
            Some(*message),
            "{source:?}"
        );
        for diagnostic in found {
            assert_eq!(diagnostic.notes, [""; 0], "{source:?}");
            assert_eq!(diagnostic.fixes, [], "{source:?}");
        }
    }
}

#[test]
fn suggests_elseif_for_elif_before_each_form_of_condition() {
    let cases = [
        ("a", "syntax error near 'a'"),
        ("not a", "syntax error near 'not'"),
        ("#a > 0", "syntax error near '#'"),
        ("-a", "syntax error near '-'"),
        ("1 == a", "syntax error near '1'"),
        ("nil is a", "syntax error near 'nil'"),
        ("(a)", "unexpected symbol near 'then'"),
        ("(a) == b", "unexpected symbol near '=='"),
        ("(a) and b", "unexpected symbol near 'and'"),
        ("(a) in b", "unexpected symbol near 'in'"),
        ("(a).b", "syntax error near 'then'"),
        ("'a' in b", "unexpected symbol near 'in'"),
        ("{} == a", "unexpected symbol near '=='"),
        ("[1] == a", "syntax error near '=='"),
        ("f'{a}' == b", "syntax error near 'f''"),
        ("function() end == a", "syntax error near 'function'"),
    ];
    for (condition, message) in cases {
        let source = format!("if x then y() elif {condition} then z() end");
        let fixed = format!("if x then y() elseif {condition} then z() end");
        check_each(&[(&source, message, ELSEIF, &fixed)]);
    }
}

#[test]
fn suggests_elseif_for_elif_in_every_block_that_an_elseif_may_end() {
    check_each(&[
        (
            "if x then\nelif a then\n  z()\nend\n",
            "syntax error near 'a'",
            ELSEIF,
            "if x then\nelseif a then\n  z()\nend\n",
        ),
        (
            "if x then\n  y()\nelseif w then\n  z()\nelif a then\n  z()\nelse\n  y()\nend\n",
            "syntax error near 'a'",
            ELSEIF,
            "if x then\n  y()\nelseif w then\n  z()\nelseif a then\n  z()\nelse\n  y()\nend\n",
        ),
        // An `if` that follows an expression, which the parser starts reading as a conditional
        // expression.
        (
            "y = x\nif x then\n  y = 1\nelif a then\n  y = 2\nend\n",
            "syntax error near 'a'",
            ELSEIF,
            "y = x\nif x then\n  y = 1\nelseif a then\n  y = 2\nend\n",
        ),
        // After statements with blocks of their own.
        (
            "if x then\n  while y do z() end\n  if y then z() end\nelif (a) then\nend\n",
            "unexpected symbol near 'then'",
            ELSEIF,
            "if x then\n  while y do z() end\n  if y then z() end\nelseif (a) then\nend\n",
        ),
        // The block of the function before `==` isn't the `if` statement's.
        (
            "if x then elif (function() y() end) then end",
            "unexpected symbol near 'then'",
            ELSEIF,
            "if x then elseif (function() y() end) then end",
        ),
    ]);
}

#[test]
fn suggests_elseif_for_elif_after_a_return_which_ends_the_block() {
    check_each(&[
        (
            "if x then\n  return 1\nelif a then\n  return 2\nend\n",
            "'end' expected (to close 'if' at line 1) near 'elif'",
            ELSEIF,
            "if x then\n  return 1\nelseif a then\n  return 2\nend\n",
        ),
        (
            "if x then return 1 elif (a) then return 2 end",
            "'end' expected near 'elif'",
            ELSEIF,
            "if x then return 1 elseif (a) then return 2 end",
        ),
        // A `return` with no value takes the `elif` after it as its value.
        (
            "if x then\n  y()\nelseif w then\n  return\nelif a then\n  z()\nend\n",
            "'end' expected (to close 'if' at line 1) near 'a'",
            ELSEIF,
            "if x then\n  y()\nelseif w then\n  return\nelseif a then\n  z()\nend\n",
        ),
        (
            "if x then\n  return\nelif (a) == b then\n  z()\nend\n",
            "'end' expected (to close 'if' at line 1) near 'then'",
            ELSEIF,
            "if x then\n  return\nelseif (a) == b then\n  z()\nend\n",
        ),
        (
            "if x then return elif a then z() end",
            "'end' expected near 'a'",
            ELSEIF,
            "if x then return elseif a then z() end",
        ),
    ]);
}

#[test]
fn suggests_elseif_before_the_colon_of_the_same_line() {
    let source = "if x then\n  y()\nelif (a):\n  y = 1\nend\n";
    let (message, notes, fixed) = first_fixed(source);
    assert_eq!(message, "function arguments expected near '='");
    assert_eq!(notes, [ELSEIF]);
    // The next error of the fixed source is the `:`.
    let (message, notes, fixed) = first_fixed(&fixed);
    assert_eq!(message, "function arguments expected near '='");
    assert_eq!(
        notes,
        ["write `then` in place of the `:` at the end of line 3"]
    );
    assert_eq!(fixed, "if x then\n  y()\nelseif (a) then\n  y = 1\nend\n");
    assert_eq!(diagnosed(&fixed), []);

    for source in [
        "if x then\n  y()\nelif (a):\n  return 1\nend\n",
        "if x then\n  return\nelif (a):\n  return 1\nend\n",
    ] {
        let (message, notes, fixed) = first_fixed(source);
        assert_eq!(message, "<name> expected near 'return'", "{source:?}");
        assert_eq!(notes, [ELSEIF], "{source:?}");
        assert_eq!(fixed, source.replace("elif", "elseif"));
    }
}

#[test]
fn suggests_nothing_for_an_elif_that_no_elseif_can_replace() {
    check_no_habit(&[
        // Outside the block after a `then`.
        ("elif a then y() end", "syntax error near 'a'"),
        (
            "while x do elif a then y() end end",
            "syntax error near 'a'",
        ),
        (
            "if x then while y do elif a end end",
            "syntax error near 'a'",
        ),
        ("if x then y() else elif a end", "syntax error near 'a'"),
        (
            "if x then f = function() elif a end end",
            "syntax error near 'a'",
        ),
        // After an `else`, or in a block that `end` closes for another statement.
        (
            "if x then y() else return 1 elif a then z() end",
            "'end' expected near 'elif'",
        ),
        (
            "if x then while y do return 1 elif a end end",
            "'end' expected near 'elif'",
        ),
        // A variable of that name.
        ("if x then elif = = 1 end", "unexpected symbol near '='"),
        ("if x then elif.a b() end", "syntax error near 'b'"),
        ("if x then elif, a b() end", "'=' expected near 'b'"),
        (
            "if x then elif:a b() end",
            "function arguments expected near 'b'",
        ),
        (
            "if x then return 1 elif = 2 end",
            "'end' expected near 'elif'",
        ),
        // An error between the brackets of a call, or after another statement.
        ("if x then elif(a b) end", "')' expected near 'b'"),
        ("if x then elif(a) y() ) end", "unexpected symbol near ')'"),
        // A `return` of what a function of that name gives.
        (
            "if x then return elif(a) y() end",
            "'end' expected near 'y'",
        ),
        (
            "if x then\n  return\n  elif.a b()\nend",
            "'end' expected (to close 'if' at line 1) near 'b'",
        ),
        // The `return` is a function's, not the `if` statement's.
        (
            "if x then y(function()\n  return\n  elif(a)\nend) until z",
            "'end' expected (to close 'if' at line 1) near 'until'",
        ),
    ]);
}

#[test]
fn suggests_nothing_for_an_elif_where_a_bracket_must_close() {
    // The `(` is what lacks its end, not the `if`. The `elif` itself is the next error.
    let found = diagnosed("if f(1\nelif a then y() end");
    let notes: Vec<_> = found
        .iter()
        .map(|found| (found.message.as_str(), found.notes.concat()))
        .collect();
    assert_eq!(
        notes,
        [
            (
                "')' expected (to close '(' at line 1) near 'elif'",
                String::new()
            ),
            ("syntax error near 'a'", ELSEIF.to_owned()),
        ]
    );
}

#[test]
fn suggests_function_for_def_before_a_name() {
    check_each(&[
        (
            "def f(x) return x end",
            "syntax error near 'f'",
            FUNCTION,
            "function f(x) return x end",
        ),
        (
            "x = 1\ndef t.f()\n  y()\nend\n",
            "syntax error near 't'",
            FUNCTION,
            "x = 1\nfunction t.f()\n  y()\nend\n",
        ),
        (
            "if x then\n  def f()\n    y()\n  end\nend\n",
            "syntax error near 'f'",
            FUNCTION,
            "if x then\n  function f()\n    y()\n  end\nend\n",
        ),
    ]);
}

#[test]
fn suggests_nothing_for_a_def_that_no_name_follows() {
    check_no_habit(&[
        ("def", "syntax error near <eof>"),
        ("def 1", "syntax error near '1'"),
        ("def.x y()", "syntax error near 'y'"),
        ("def = = 1", "unexpected symbol near '='"),
        ("defs f(x)", "syntax error near 'f'"),
        ("x = def f(x) y y", "syntax error near 'y'"),
    ]);
}

#[test]
fn writes_then_for_the_colon_that_ends_an_if_or_elseif_line() {
    let line = |line| format!("write `then` in place of the `:` at the end of line {line}");
    let (one, two, three) = (line(1), line(2), line(3));
    check_each(&[
        // The condition and the next line read as the method call `x:print("a")`.
        (
            "local x = true\nif x:\n  print(\"a\")\nend\n",
            "'then' expected near 'end'",
            &two,
            "local x = true\nif x then\n  print(\"a\")\nend\n",
        ),
        (
            "if x:\n  y = 1\nend\n",
            "function arguments expected near '='",
            &one,
            "if x then\n  y = 1\nend\n",
        ),
        (
            "if x:\n  return 1\nend\n",
            "<name> expected near 'return'",
            &one,
            "if x then\n  return 1\nend\n",
        ),
        (
            "if x == 1:\n  y()\nend\n",
            "'then' expected near ':'",
            &one,
            "if x == 1 then\n  y()\nend\n",
        ),
        (
            "if f(x, [1]) :  -- a comment\n  y()\n  z()\nend\n",
            "'then' expected near 'z'",
            &one,
            "if f(x, [1]) then  -- a comment\n  y()\n  z()\nend\n",
        ),
        (
            "if x\t :\r\n  y()\r\nend\r\n",
            "'then' expected near 'end'",
            &one,
            "if x then\r\n  y()\r\nend\r\n",
        ),
        (
            "if x then\n  y()\nelseif a.b:\n  z()\nend\n",
            "'then' expected near 'end'",
            &three,
            "if x then\n  y()\nelseif a.b then\n  z()\nend\n",
        ),
        // A `:` of a method call that doesn't end its line comes first.
        (
            "if x:ok():\n  y()\nend\n",
            "'then' expected near 'end'",
            &one,
            "if x:ok() then\n  y()\nend\n",
        ),
        // The condition goes on over an `if` in the block, up to the `else` that it lacks.
        (
            "if x:\n  y()\n  if a then\n    z()\n  end\nend\n",
            "'else' expected near 'then'",
            &one,
            "if x then\n  y()\n  if a then\n    z()\n  end\nend\n",
        ),
        // A conditional expression is part of the condition.
        (
            "if a if b else c:\n  y()\nend\n",
            "'then' expected near 'end'",
            &one,
            "if a if b else c then\n  y()\nend\n",
        ),
        // The `if` follows an expression, so the parser starts it as a conditional expression.
        (
            "y = f()\nif x:\n  y = 1\nend\n",
            "function arguments expected near '='",
            &two,
            "y = f()\nif x then\n  y = 1\nend\n",
        ),
        (
            "local y = a if b else c\nif x:\n  y()\nend\n",
            "'then' expected near 'end'",
            &two,
            "local y = a if b else c\nif x then\n  y()\nend\n",
        ),
        (
            "repeat y() until z\nif x is nil:\n  y()\nend\n",
            "'then' expected near ':'",
            &two,
            "repeat y() until z\nif x is nil then\n  y()\nend\n",
        ),
    ]);
}

#[test]
fn writes_do_for_the_colon_that_ends_a_while_or_for_line() {
    let note = "write `do` in place of the `:` at the end of line 1";
    check_each(&[
        (
            "while x:\n  y()\nend\n",
            "'do' expected near 'end'",
            note,
            "while x do\n  y()\nend\n",
        ),
        (
            "while true:\n  y()\nend\n",
            "'do' expected near ':'",
            note,
            "while true do\n  y()\nend\n",
        ),
        (
            "for i in xs:\n  print(i)\n  n = n + i\nend\n",
            "'do' expected near 'n'",
            note,
            "for i in xs do\n  print(i)\n  n = n + i\nend\n",
        ),
        (
            "for k, v in pairs(t):\n  n = n + v\nend\n",
            "function arguments expected near '='",
            note,
            "for k, v in pairs(t) do\n  n = n + v\nend\n",
        ),
        (
            "for i = 0, 10:\n  print(i)\nend\n",
            "'do' expected near ':'",
            note,
            "for i = 0, 10 do\n  print(i)\nend\n",
        ),
        (
            "for i = 0, n, 2 :\n  print(i)\nend\n",
            "'do' expected near ':'",
            note,
            "for i = 0, n, 2 do\n  print(i)\nend\n",
        ),
    ]);
}

#[test]
fn finds_a_colon_that_ends_the_source() {
    for source in ["if x:", "if x:\n", "if x: -- a comment"] {
        let (message, notes, fixed) = first_fixed(source);
        assert_eq!(message, "<name> expected near <eof>", "{source:?}");
        assert_eq!(
            notes,
            ["write `then` in place of the `:` at the end of line 1"],
            "{source:?}"
        );
        assert_eq!(fixed, source.replace(':', " then"));
    }
}

#[test]
fn removes_the_colon_that_ends_an_else_line_or_a_functions_parameters() {
    let parameters = |line| {
        format!("remove the `:` at the end of line {line}: a function's parameters take none")
    };
    let (one, two) = (parameters(1), parameters(2));
    check_each(&[
        (
            "if x then\n  y()\nelse:\n  z()\nend\n",
            "unexpected symbol near ':'",
            "remove the `:` at the end of line 3: `else` takes none",
            "if x then\n  y()\nelse\n  z()\nend\n",
        ),
        (
            "if x then\n  y()\nelse : -- a comment\n  z = 1\nend\n",
            "unexpected symbol near ':'",
            "remove the `:` at the end of line 3: `else` takes none",
            "if x then\n  y()\nelse -- a comment\n  z = 1\nend\n",
        ),
        (
            "function f(x):\n  return x\nend\n",
            "unexpected symbol near ':'",
            &one,
            "function f(x)\n  return x\nend\n",
        ),
        (
            "local function f() :\n  return 1\nend\n",
            "unexpected symbol near ':'",
            &one,
            "local function f()\n  return 1\nend\n",
        ),
        (
            "y = 1\nlocal f = function(...):\n  return ...\nend\n",
            "unexpected symbol near ':'",
            &two,
            "y = 1\nlocal f = function(...)\n  return ...\nend\n",
        ),
        (
            "g(1,\n  function():\n  return 1\nend)\n",
            "unexpected symbol near ':'",
            &two,
            "g(1,\n  function()\n  return 1\nend)\n",
        ),
    ]);
}

#[test]
fn suggests_nothing_for_a_colon_that_ends_no_header() {
    check_no_habit(&[
        // A `:` with more on its line.
        ("if x: y() end", "'then' expected near 'end'"),
        ("if x == 1: y() end", "'then' expected near ':'"),
        ("while x:y() z() end", "'do' expected near 'z'"),
        ("if x then y() else: z() end", "unexpected symbol near ':'"),
        ("function f(x): return x end", "unexpected symbol near ':'"),
        // A method call over two lines, inside brackets or outside a header.
        ("if f(x:\n  y()) z() end", "'then' expected near 'z'"),
        (
            "if f(x:\n  y) then z() end",
            "function arguments expected near ')'",
        ),
        ("x:\n  y() z z", "syntax error near 'z'"),
        ("return a if x:\n  y() z", "'else' expected near 'z'"),
        (
            "z = a if x else y:\n  b c()",
            "function arguments expected near 'c'",
        ),
        // A header that lacks more than its end.
        ("for x:\n  y()\nend\n", "'=' or 'in' expected near ':'"),
        ("for i = 0:\n  y()\nend\n", "',' expected near ':'"),
        // A block that Python doesn't have, and a `:` that isn't its first token.
        ("do:\n  y()\nend\n", "unexpected symbol near ':'"),
        ("if x then:\n  y()\nend\n", "unexpected symbol near ':'"),
        ("function f() y(); :\n end", "unexpected symbol near ':'"),
        ("if x then else ; :\n end", "unexpected symbol near ':'"),
    ]);
}

#[test]
fn gives_each_mistake_of_a_file_its_own_note_once() {
    let source = "\
if a:
  return 1
elif b then
  x = 2
end
def f(x):
  y()
end
while c:
  y()
end
";
    let found: Vec<(u32, Vec<String>)> = diagnosed(source)
        .into_iter()
        .filter(|diagnostic| !diagnostic.notes.is_empty())
        .map(|diagnostic| (diagnostic.span.start, diagnostic.notes))
        .collect();
    let at = |text: &str| u32::try_from(source.find(text).expect("in the source")).expect("small");
    assert_eq!(
        found,
        [
            (
                at("return 1"),
                vec!["write `then` in place of the `:` at the end of line 1".to_owned()]
            ),
            (at("elif"), vec![ELSEIF.to_owned()]),
            (at("f(x)"), vec![FUNCTION.to_owned()]),
            (
                at("end\n") + u32::try_from(source.len() - 4).expect("small") - at("end\n"),
                vec!["write `do` in place of the `:` at the end of line 9".to_owned()]
            ),
        ]
    );
}

#[test]
fn reports_one_colon_once_for_all_the_errors_of_its_header() {
    let messages_and_notes = |source| -> Vec<(String, String)> {
        diagnosed(source)
            .into_iter()
            .map(|diagnostic| (diagnostic.message, diagnostic.notes.concat()))
            .collect()
    };
    let note = "write `then` in place of the `:` at the end of line 1".to_owned();
    let no_else = "'else' expected near 'z'".to_owned();
    // Each `if` lacks its `else` at `z`, and the parser goes on from the `else` after it.
    assert_eq!(
        messages_and_notes("if x:\n  a() if b z else c if d z else e then\nend\n"),
        [
            (no_else.clone(), note.clone()),
            (no_else.clone(), String::new())
        ]
    );
    // The `:` comes after the first error.
    assert_eq!(
        messages_and_notes("if a if b z else x:\n  y()\nend\n"),
        [
            (no_else, String::new()),
            ("'then' expected near 'end'".to_owned(), note)
        ]
    );
}

#[test]
fn finds_the_colon_of_a_header_that_holds_functions_with_errors_of_their_own() {
    let source = "\
if x:
  f(function()
    while y:
      a = 1
    end
  end)
  b = 2
end
";
    let notes: Vec<(String, Vec<String>)> = diagnosed(source)
        .into_iter()
        .map(|diagnostic| (diagnostic.message, diagnostic.notes))
        .collect();
    let message = "function arguments expected near '='".to_owned();
    assert_eq!(
        notes,
        [
            (
                message,
                vec!["write `do` in place of the `:` at the end of line 3".to_owned()]
            ),
            (
                "'then' expected near 'b'".to_owned(),
                vec!["write `then` in place of the `:` at the end of line 1".to_owned()]
            ),
        ]
    );
    // A `:` in the body of a function that the header holds outside brackets isn't the header's.
    check_no_habit(&[(
        "if function()\n  x:\n  y()\nend z then end",
        "'then' expected near 'z'",
    )]);
}

#[test]
fn reads_elif_and_def_as_names_in_a_source_with_no_error() {
    for source in [
        "def = print",
        "def(\"x\")",
        "local elif = 1",
        "if x then elif(1) end",
        "if x then elif = 2 end",
        "def.f(elif)",
        "if x:\n  ok() then y() end",
        "function t:\n  f()\nend",
    ] {
        assert_eq!(diagnosed(source), [], "{source:?}");
    }
}

#[test]
fn keeps_the_kind_message_line_and_span_of_the_error() {
    let source = b"if x:\n  y()\nend\n";
    let lexed = lex(source, SourceId::new(3), Origin::String, &Limits::default()).expect("short");
    let events = parse(source, &lexed).expect("the source reads within the budget");
    let errors: Vec<_> = events
        .iter()
        .filter_map(|event| match event {
            Event::Error(error) => Some(&**error),
            _ => None,
        })
        .collect();
    let [error] = errors.as_slice() else {
        panic!("one error: {errors:?}");
    };
    let span = |start, end| Span {
        source: SourceId::new(3),
        start,
        end,
    };
    assert_eq!(error.message(), b"'then' expected near 'end'");
    assert_eq!((error.line, error.span), (3, span(12, 15)));
    assert_eq!(
        error.habit,
        Some(Box::new(Habit {
            kind: HabitKind::ColonForThen,
            span: span(4, 5),
            line: 1,
        }))
    );
    let diagnostic = error.diagnostic();
    assert_eq!(diagnostic.span, span(12, 15));
    assert_eq!(diagnostic.fixes[0].message, "replace ':' with 'then'");
    assert_eq!(
        diagnostic.fixes[0].edits,
        [Edit {
            span: span(4, 5),
            text: b" then".to_vec(),
        }]
    );
    let tree = SyntaxTree::build(source, &lexed, &events).expect("a tree");
    assert_eq!(tree.root().text(), source);
}

#[test]
fn names_the_word_that_each_fix_writes() {
    for (source, message) in [
        ("if x then elif a then end", "replace 'elif' with 'elseif'"),
        ("def f() end", "replace 'def' with 'function'"),
        ("if x:\n y()\nend", "replace ':' with 'then'"),
        ("while x:\n y()\nend", "replace ':' with 'do'"),
        ("if x then else:\nend", "remove ':'"),
        ("function f():\nend", "remove ':'"),
    ] {
        assert_eq!(diagnosed(source)[0].fixes[0].message, message, "{source:?}");
    }
}
