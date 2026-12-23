//! What a conformance script must print, from its twin's recorded output.

use lunite_testkit::expected_from_twin;

/// Checks that a twin's output `recorded` makes a script print `expected`.
#[track_caller]
fn gives(recorded: &[u8], expected: &[u8]) {
    assert_eq!(
        String::from_utf8_lossy(&expected_from_twin(recorded)),
        String::from_utf8_lossy(expected)
    );
}

#[test]
fn each_file_name_takes_the_extension_of_a_lunite_script() {
    gives(
        b"false\ta.lua:3: b.lua:7: oops\n\tno file './m.lua'\n\tno file './m/init.lua'\n",
        b"false\ta.lit:3: b.lit:7: oops\n\tno file './m.lit'\n\tno file './m/init.lit'\n",
    );
}

#[test]
fn an_extension_at_the_start_or_the_end_changes_too() {
    gives(b".lua", b".lit");
    gives(b".lua.lua", b".lit.lit");
    gives(b"a.lua", b"a.lit");
}

#[test]
fn every_other_byte_stays() {
    gives(b"", b"");
    gives(b".lu", b".lu");
    gives(
        b"lua .LUA .lu a Lua warning: x\n",
        b"lua .LUA .lu a Lua warning: x\n",
    );
    assert_eq!(expected_from_twin(b"\xff\0.lua\xfe"), b"\xff\0.lit\xfe");
}
