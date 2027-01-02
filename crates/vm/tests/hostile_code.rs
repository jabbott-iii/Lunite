//! Hostile-input tests of the interpreter: prototypes built by hand that break the rules the
//! bytecode verifier checks, which the compiler never emits. The interpreter must raise
//! `Error::InvalidCode`, or read `nil`, and never panic. The verifier of M3.20 refuses such code in
//! a precompiled chunk before it runs.

use lunite_bytecode::{Constant, I24, Instruction, Prototype, U24, UpvalueDesc};
use lunite_vm::{Arenas, Error, Limits, Value, Vm};

/// Returns a prototype with `code`, `constants`, and a frame of `registers` registers.
fn prototype(code: &[Instruction], constants: Vec<Constant>, registers: u8) -> Prototype {
    let mut prototype = Prototype::default();
    prototype.code = code
        .iter()
        .map(|&instruction| instruction.encode())
        .collect();
    prototype.constants = constants;
    prototype.max_registers = registers;
    prototype
}

/// Loads `prototype` in a new state, calls it, and returns its results, or the kind of the error it
/// raised, without the position the interpreter adds (ADR-0051).
///
/// It calls the function twice, which has to give the same. A new state's first loop collection is
/// due at once, so the general code runs the first instruction of the first call. The collection
/// between the calls leaves that of the second to the quick loop.
fn run(prototype: Prototype) -> Result<Vec<Value>, Error> {
    let mut vm = Vm::with_seed(0).expect("a state");
    let function = vm.load(prototype).expect("the prototype loads");
    let call = |vm: &mut Vm| vm.call(function, &[]).map_err(|error| error.kind().clone());
    let first = call(&mut vm);
    vm.collect().expect("a collection");
    assert_eq!(call(&mut vm), first);
    first
}

#[test]
fn code_that_runs_past_its_end_is_invalid() {
    let code = [Instruction::LoadNil { first: 0, count: 1 }];
    assert_eq!(
        run(prototype(&code, Vec::new(), 1)),
        Err(Error::InvalidCode)
    );
}

#[test]
fn a_word_that_decodes_to_no_instruction_is_invalid() {
    let mut undecodable = prototype(&[], Vec::new(), 1);
    // Byte 255 names no opcode.
    undecodable.code = vec![0xff];
    assert_eq!(run(undecodable), Err(Error::InvalidCode));
}

#[test]
fn loadkx_reads_its_constant_from_the_extra_word_after_it() {
    let code = [
        Instruction::LoadKx { dst: 0 },
        Instruction::Extra {
            value: U24::new(1).expect("a 24-bit operand"),
        },
        Instruction::Return1 { src: 0 },
    ];
    let constants = vec![Constant::Integer(6), Constant::Integer(7)];
    assert_eq!(
        run(prototype(&code, constants, 1)),
        Ok(vec![Value::Integer(7)])
    );
}

#[test]
fn loadkx_without_an_extra_word_after_it_is_invalid() {
    let code = [
        Instruction::LoadKx { dst: 0 },
        Instruction::Return1 { src: 0 },
    ];
    assert_eq!(
        run(prototype(&code, vec![Constant::Nil], 1)),
        Err(Error::InvalidCode)
    );
    let last = [Instruction::LoadKx { dst: 0 }];
    assert_eq!(
        run(prototype(&last, vec![Constant::Nil], 1)),
        Err(Error::InvalidCode)
    );
}

#[test]
fn an_extra_word_that_follows_no_instruction_that_takes_one_is_invalid() {
    let code = [
        Instruction::Extra {
            value: U24::new(0).expect("a 24-bit operand"),
        },
        Instruction::Return0,
    ];
    assert_eq!(
        run(prototype(&code, Vec::new(), 1)),
        Err(Error::InvalidCode)
    );
}

#[test]
fn a_jump_before_the_first_instruction_is_invalid() {
    let code = [Instruction::Jmp {
        offset: I24::new(-5).expect("a 24-bit offset"),
    }];
    assert_eq!(
        run(prototype(&code, Vec::new(), 1)),
        Err(Error::InvalidCode)
    );
}

#[test]
fn a_closure_of_a_missing_child_is_invalid() {
    let code = [
        Instruction::Closure { dst: 0, child: 3 },
        Instruction::Return0,
    ];
    assert_eq!(
        run(prototype(&code, Vec::new(), 1)),
        Err(Error::InvalidCode)
    );
}

#[test]
fn a_closure_whose_upvalue_names_a_missing_cell_is_invalid_and_frees_its_cells() {
    let mut child = prototype(&[Instruction::Return0], Vec::new(), 1);
    // The first cell is made before the second fails.
    child.upvalues = vec![UpvalueDesc::Register(0), UpvalueDesc::Upvalue(9)];
    let mut main = prototype(
        &[
            Instruction::Closure { dst: 0, child: 0 },
            Instruction::Return0,
        ],
        Vec::new(),
        1,
    );
    main.children = vec![child];
    let mut vm = Vm::with_seed(0).expect("a state");
    let function = vm.load(main).expect("the prototype loads");
    assert_eq!(vm.call(function, &[]), Err(Error::InvalidCode));
    let bytes = vm.heap().bytes();
    assert_eq!(vm.call(function, &[]), Err(Error::InvalidCode));
    assert_eq!(vm.heap().bytes(), bytes);
}

#[test]
fn an_upvalue_past_the_last_reads_nil_and_drops_what_is_written() {
    let code = [
        Instruction::LoadK {
            dst: 0,
            constant: 0,
        },
        Instruction::SetUpval { src: 0, upvalue: 5 },
        Instruction::GetUpval { dst: 1, upvalue: 5 },
        Instruction::Return {
            first: 0,
            values: 3,
        },
    ];
    let mut vm = Vm::with_seed(0).expect("a state");
    let function = vm
        .load(prototype(
            &code,
            vec![Constant::String(Box::from(&b"kept"[..]))],
            2,
        ))
        .expect("the prototype loads");
    let results = vm.call(function, &[]).expect("the call returns");
    assert_eq!(results[1], Value::Nil);
    assert!(matches!(results[0], Value::String(_)));
    vm.heap_mut().release(results[0]).expect("a release");
}

#[test]
fn a_register_past_the_frame_reads_nil_and_drops_what_is_written() {
    let code = [
        Instruction::LoadK {
            dst: 200,
            constant: 0,
        },
        Instruction::Move { dst: 0, src: 200 },
        Instruction::Return1 { src: 0 },
    ];
    let constants = vec![Constant::String(Box::from(&b"dropped"[..]))];
    let mut vm = Vm::with_seed(0).expect("a state");
    let function = vm
        .load(prototype(&code, constants, 1))
        .expect("the prototype loads");
    assert_eq!(vm.call(function, &[]), Ok(vec![Value::Nil]));
    // The copy of the string that the write dropped was released, so a second run holds no more.
    let bytes = vm.heap().bytes();
    assert_eq!(vm.call(function, &[]), Ok(vec![Value::Nil]));
    assert_eq!(vm.heap().bytes(), bytes);
}

#[test]
fn a_constant_past_the_last_reads_nil() {
    let code = [
        Instruction::LoadK {
            dst: 0,
            constant: 9,
        },
        Instruction::Return1 { src: 0 },
    ];
    assert_eq!(run(prototype(&code, Vec::new(), 1)), Ok(vec![Value::Nil]));
}

#[test]
fn a_numeric_loop_whose_state_was_overwritten_is_invalid() {
    let code = [
        Instruction::LoadI { dst: 0, value: 0 },
        Instruction::LoadI { dst: 1, value: 3 },
        Instruction::LoadI { dst: 2, value: 1 },
        Instruction::ForPrep { base: 0, skip: 1 },
        Instruction::LoadNil { first: 0, count: 1 },
        Instruction::ForLoop { base: 0, back: 2 },
        Instruction::Return0,
    ];
    assert_eq!(
        run(prototype(&code, Vec::new(), 3)),
        Err(Error::InvalidCode)
    );
}

#[test]
fn a_numeric_loop_whose_registers_are_past_the_frame_has_no_numbers_to_start_from() {
    let code = [
        Instruction::ForPrep { base: 5, skip: 0 },
        Instruction::ForLoop { base: 5, back: 1 },
        Instruction::Return0,
    ];
    assert_eq!(
        run(prototype(&code, Vec::new(), 1)),
        Err(Error::ForNotNumber {
            what: "limit",
            got: "nil"
        })
    );
}

#[test]
fn a_loop_over_a_list_whose_position_was_overwritten_ends_below_0() {
    // The compiler gives no name to the register of the position, so a script can't write it.
    let code = [
        Instruction::NewList {
            dst: 0,
            capacity: 1,
        },
        Instruction::LoadI { dst: 1, value: 7 },
        Instruction::Append { list: 0, count: 1 },
        Instruction::LoadNil { first: 1, count: 3 },
        Instruction::TForPrep { base: 0, skip: 2 },
        Instruction::AddI {
            dst: 4,
            lhs: 3,
            value: 1,
        },
        Instruction::LoadI { dst: 1, value: -1 },
        Instruction::TForCall {
            base: 0,
            results: 1,
        },
        Instruction::TForLoop { base: 0, back: 4 },
        Instruction::Return1 { src: 4 },
    ];
    let mut vm = Vm::with_seed(0).expect("a state");
    let function = vm
        .load(prototype(&code, Vec::new(), 5))
        .expect("the prototype loads");
    vm.heap_mut().set_limits(Limits::none().instructions(100));
    assert_eq!(vm.call(function, &[]), Ok(vec![Value::Integer(8)]));
}

#[test]
fn setlist_on_a_register_without_a_table_is_invalid() {
    let code = [
        Instruction::LoadNil { first: 0, count: 2 },
        Instruction::SetList { table: 0, count: 1 },
        Instruction::Extra {
            value: U24::new(0).expect("a 24-bit operand"),
        },
        Instruction::Return0,
    ];
    assert_eq!(
        run(prototype(&code, Vec::new(), 2)),
        Err(Error::InvalidCode)
    );
}

#[test]
fn setlist_on_a_table_that_no_script_changes_stores_nothing() {
    let mut code = prototype(
        &[
            Instruction::GetTabUp {
                dst: 0,
                upvalue: 0,
                key: 0,
            },
            Instruction::LoadI { dst: 1, value: 7 },
            Instruction::SetList { table: 0, count: 1 },
            Instruction::Extra {
                value: U24::new(3).expect("a 24-bit operand"),
            },
            Instruction::Return0,
        ],
        vec![Constant::String(Box::from(&b"library"[..]))],
        2,
    );
    code.upvalues = vec![UpvalueDesc::Upvalue(0)];
    let mut vm = Vm::with_seed(0).expect("a state");
    let (globals, heap) = (vm.globals(), vm.heap_mut());
    let name = heap.create_string(b"library").expect("a string");
    let (Value::Table(globals), Ok(Value::Table(library))) = (globals, heap.create_table(0, 0))
    else {
        panic!("no tables");
    };
    heap.table_set(globals, name, Value::Table(library))
        .expect("a store");
    let function = vm.load(code).expect("the prototype loads");
    let call = |vm: &mut Vm| vm.call(function, &[]).map_err(|error| error.kind().clone());
    assert_eq!(call(&mut vm), Ok(Vec::new()));

    let (fourth, heap) = (Value::Integer(3), vm.heap_mut());
    assert_eq!(heap.table_get(library, fourth), Ok(Value::Integer(7)));
    heap.table_set(library, fourth, Value::Nil)
        .expect("a store");
    heap.make_read_only(library, "library", &[])
        .expect("a live table");
    let refused = Error::ReadOnly(Box::from("'library[3]'"));
    assert_eq!(call(&mut vm), Err(refused));
    assert_eq!(vm.heap_mut().table_get(library, fourth), Ok(Value::Nil));
}

#[test]
fn reading_dots_from_a_register_without_a_table_raises_the_count_error() {
    let code = [
        Instruction::LoadNil { first: 0, count: 1 },
        Instruction::VarargTab {
            dst: 0,
            table: 0,
            results: 2,
        },
        Instruction::Return0,
    ];
    assert_eq!(
        run(prototype(&code, Vec::new(), 1)),
        Err(Error::VarargCount)
    );
}

#[test]
fn a_name_without_a_string_constant_is_a_question_mark() {
    let global = [
        Instruction::LoadI { dst: 0, value: 1 },
        Instruction::CheckGlobal { src: 0, name: 0 },
        Instruction::Return0,
    ];
    assert_eq!(
        run(prototype(&global, Vec::new(), 1)),
        Err(Error::GlobalAlreadyDefined(Box::from("?")))
    );
    let local = [
        Instruction::Unassign { first: 0, count: 1 },
        Instruction::CheckAssigned { src: 0, name: 1 },
        Instruction::Return0,
    ];
    assert_eq!(
        run(prototype(&local, vec![Constant::Integer(1)], 1)),
        Err(Error::ReadBeforeAssignment(Box::from("?")))
    );
}

#[test]
fn a_close_variable_with_no_local_in_the_debug_information_is_a_question_mark() {
    let code = [
        Instruction::LoadI { dst: 0, value: 1 },
        Instruction::Tbc { src: 0 },
        Instruction::Return0,
    ];
    assert_eq!(
        run(prototype(&code, Vec::new(), 1)),
        Err(Error::NonClosable(Box::from("?")))
    );
}

#[test]
fn a_chunk_s_upvalues_after_its_env_are_nil() {
    let mut chunk = prototype(
        &[
            Instruction::GetUpval { dst: 0, upvalue: 1 },
            Instruction::GetUpval { dst: 1, upvalue: 0 },
            Instruction::Return {
                first: 0,
                values: 3,
            },
        ],
        Vec::new(),
        2,
    );
    chunk.upvalues = vec![UpvalueDesc::Register(0), UpvalueDesc::Register(0)];
    let mut vm = Vm::with_seed(0).expect("a state");
    let function = vm.load(chunk).expect("the prototype loads");
    let results = vm.call(function, &[]).expect("the call returns");
    assert_eq!(results, [Value::Nil, vm.globals()]);
    vm.heap_mut().release(results[1]).expect("a release");
}

#[test]
fn a_stale_argument_from_the_host_is_the_internal_error_and_changes_nothing() {
    let mut vm = Vm::with_seed(0).expect("a state");
    let function = vm
        .load(prototype(&[Instruction::Return0], Vec::new(), 1))
        .expect("the prototype loads");
    // A first call grows the stack, which keeps its capacity.
    assert_eq!(vm.call(function, &[]), Ok(Vec::new()));
    let string = vm.heap_mut().create_string(b"freed").expect("a string");
    vm.heap_mut().release(string).expect("a release");
    let Value::String(handle) = string else {
        panic!("not a string");
    };
    let before = vm.heap().bytes();
    assert_eq!(
        vm.call(function, &[string]),
        Err(Error::StaleHandle(handle))
    );
    // The copy of the function pushed before the argument failed is released again. That
    // release leaves the function's count above 0, so it records the function as a candidate for
    // the loop collector, whose list counts 16 bytes for each of the 4 entries it first has room
    // for (ADR-0049); the collection that the first call's allocations ran had emptied it.
    assert_eq!(vm.heap().bytes(), before + 4 * 16);
    // A collection frees nothing the host holds, and frees the list.
    vm.collect().expect("a collection");
    assert_eq!(vm.heap().bytes(), before);
    assert_eq!(vm.call(function, &[]), Ok(Vec::new()));
}

#[test]
fn a_format_whose_spec_is_not_a_string_is_invalid() {
    let code = [
        Instruction::LoadNil { first: 0, count: 2 },
        Instruction::Format {
            dst: 0,
            value: 0,
            spec: 1,
        },
        Instruction::Return1 { src: 0 },
    ];
    assert_eq!(
        run(prototype(&code, Vec::new(), 2)),
        Err(Error::InvalidCode)
    );
}

#[test]
fn a_join_past_the_frame_writes_nil_for_each_missing_part() {
    let code = [
        Instruction::Join {
            first: 0,
            count: 255,
        },
        Instruction::Return1 { src: 0 },
    ];
    let mut vm = Vm::with_seed(0).expect("a state");
    let function = vm
        .load(prototype(&code, Vec::new(), 1))
        .expect("the prototype loads");
    let results = vm.call(function, &[]).expect("the join runs");
    let Value::String(joined) = results[0] else {
        panic!("{results:?} isn't a string");
    };
    assert_eq!(
        vm.heap().string_bytes(joined),
        Ok("nil".repeat(255).as_bytes())
    );
}

#[test]
fn operators_and_tests_on_registers_and_constants_past_the_last_read_nil() {
    let code = [
        Instruction::EqK {
            lhs: 200,
            constant: 9,
            jump_if: true,
        },
        Instruction::LoadTrue { dst: 0 },
        Instruction::Repr { dst: 1, src: 250 },
        Instruction::Return {
            first: 0,
            values: 3,
        },
    ];
    let mut vm = Vm::with_seed(0).expect("a state");
    let function = vm
        .load(prototype(&code, Vec::new(), 2))
        .expect("the prototype loads");
    let results = vm.call(function, &[]).expect("the code runs");
    // `nil == nil` is the `k` of the test, so the `LOADTRUE` after it runs; `REPR` writes the
    // `nil` it reads.
    assert_eq!(results[0], Value::Boolean(true));
    let Value::String(text) = results[1] else {
        panic!("{results:?} has no string");
    };
    assert_eq!(vm.heap().string_bytes(text), Ok(&b"nil"[..]));
    let add = [
        Instruction::AddK {
            dst: 0,
            lhs: 200,
            constant: 9,
        },
        Instruction::Return1 { src: 0 },
    ];
    assert_eq!(
        run(prototype(&add, Vec::new(), 1)),
        Err(Error::Arithmetic("nil"))
    );
}

/// Does nothing.
fn nothing(_: &mut lunite_vm::NativeCall<'_>) -> Result<(), Error> {
    Ok(())
}

#[test]
fn a_tail_call_while_a_close_variable_is_open_is_invalid() {
    let mut vm = Vm::with_seed(0).expect("a state");
    // Booleans get a `__close`, so that `true` can be a `<close>` variable.
    let heap = vm.heap_mut();
    let Value::Table(metatable) = heap.create_table(0, 1).expect("a table") else {
        unreachable!("a table");
    };
    let (name, native) = (
        heap.create_string(b"__close").expect("a string"),
        heap.create_native(nothing).expect("a native"),
    );
    heap.table_set(metatable, name, native).expect("a store");
    heap.set_metatable(Value::Boolean(true), Some(metatable))
        .expect("a metatable");
    let code = [
        Instruction::LoadTrue { dst: 0 },
        Instruction::Tbc { src: 0 },
        Instruction::TailCall { func: 1, args: 1 },
        Instruction::Return {
            first: 1,
            values: 0,
        },
    ];
    let function = vm
        .load(prototype(&code, Vec::new(), 2))
        .expect("the prototype loads");
    assert_eq!(vm.call(function, &[]), Err(Error::InvalidCode));
}

#[test]
fn append_or_tuple_on_a_value_that_isnt_a_list_is_invalid() {
    for code in [
        [
            Instruction::NewTable {
                dst: 0,
                array: 0,
                hash: 0,
            },
            Instruction::Append { list: 0, count: 1 },
            Instruction::Return0,
        ],
        [
            Instruction::LoadNil { first: 0, count: 2 },
            Instruction::Tuple { list: 0 },
            Instruction::Return0,
        ],
    ] {
        assert_eq!(
            run(prototype(&code, Vec::new(), 2)),
            Err(Error::InvalidCode)
        );
    }
}

#[test]
fn a_tuple_of_a_list_another_register_holds_copies_its_values() {
    let code = [
        Instruction::NewList {
            dst: 0,
            capacity: 1,
        },
        Instruction::LoadI { dst: 1, value: 7 },
        Instruction::Append { list: 0, count: 1 },
        Instruction::Move { dst: 1, src: 0 },
        Instruction::Tuple { list: 0 },
        Instruction::Return {
            first: 0,
            values: 3,
        },
    ];
    let mut vm = Vm::with_seed(0).expect("a state");
    let function = vm
        .load(prototype(&code, Vec::new(), 2))
        .expect("the prototype loads");
    let results = vm.call(function, &[]).expect("the code runs");
    let [Value::Tuple(tuple), Value::List(list)] = results[..] else {
        panic!("{results:?}");
    };
    let heap = vm.heap_mut();
    assert_eq!(heap.elements(tuple), Ok(&[Value::Integer(7)][..]));
    assert_eq!(heap.elements(list), Ok(&[Value::Integer(7)][..]));
    for value in results {
        heap.release(value).expect("a release");
    }
}

#[test]
fn a_test_that_no_jump_follows_runs_or_skips_the_instruction_after_it() {
    for (jump_if, expected) in [(true, 5), (false, 1)] {
        let code = [
            Instruction::LoadI { dst: 0, value: 1 },
            Instruction::LtI {
                lhs: 0,
                value: 2,
                jump_if,
            },
            Instruction::LoadI { dst: 0, value: 5 },
            Instruction::Return1 { src: 0 },
        ];
        assert_eq!(
            run(prototype(&code, Vec::new(), 1)),
            Ok(vec![Value::Integer(expected)])
        );
    }
}

#[test]
fn a_method_whose_name_is_not_a_string_is_the_element_of_that_key() {
    let code = [
        Instruction::NewTable {
            dst: 0,
            array: 0,
            hash: 0,
        },
        Instruction::LoadI { dst: 2, value: 9 },
        Instruction::SetI {
            table: 0,
            index: 3,
            src: 2,
        },
        Instruction::Method {
            dst: 1,
            object: 0,
            key: 0,
        },
        Instruction::Return1 { src: 1 },
    ];
    assert_eq!(
        run(prototype(&code, vec![Constant::Integer(3)], 3)),
        Ok(vec![Value::Integer(9)])
    );
}

#[test]
fn a_call_in_a_register_past_the_frame_gives_its_result_there() {
    // `VARARG` puts two arguments past the function's only register.
    let code = [
        Instruction::Vararg { dst: 0, results: 0 },
        Instruction::Call {
            func: 2,
            args: 1,
            results: 2,
        },
        Instruction::Move { dst: 0, src: 2 },
        Instruction::Return1 { src: 0 },
    ];
    let mut main = prototype(&code, Vec::new(), 1);
    main.is_vararg = true;
    let seven = [
        Instruction::LoadI { dst: 0, value: 7 },
        Instruction::Return1 { src: 0 },
    ];
    let mut vm = Vm::with_seed(0).expect("a state");
    let main = vm.load(main).expect("the prototype loads");
    let lua = vm
        .load(prototype(&seven, Vec::new(), 1))
        .expect("the prototype loads");
    let native = vm
        .heap_mut()
        .create_native(|call| call.push(Value::Integer(7)))
        .expect("a native function");
    // The general code runs the first instructions of a state's first call.
    for callee in [lua, lua, native] {
        let arguments = [Value::Nil, Value::Nil, callee];
        assert_eq!(vm.call(main, &arguments), Ok(vec![Value::Integer(7)]));
    }
}

#[test]
fn an_upvalue_of_a_register_that_a_call_took_over_is_the_register_of_the_callee() {
    // The compiler keeps a local that a function captured below the registers of every call.
    let mut child = prototype(
        &[
            Instruction::LoadI { dst: 1, value: 7 },
            Instruction::GetUpval { dst: 0, upvalue: 0 },
            Instruction::LoadI { dst: 2, value: 8 },
            Instruction::SetUpval { src: 2, upvalue: 0 },
            Instruction::Return {
                first: 0,
                values: 3,
            },
        ],
        Vec::new(),
        3,
    );
    child.upvalues = vec![UpvalueDesc::Register(2)];
    let mut main = prototype(
        &[
            Instruction::Closure { dst: 0, child: 0 },
            Instruction::Call {
                func: 0,
                args: 1,
                results: 3,
            },
            Instruction::Return {
                first: 0,
                values: 3,
            },
        ],
        Vec::new(),
        3,
    );
    main.children = vec![child];
    assert_eq!(run(main), Ok(vec![Value::Integer(7), Value::Integer(8)]));
}
