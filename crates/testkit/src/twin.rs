//! What a conformance script must print, from the recorded output of its Lua 5.5 twin.

/// Returns what a conformance script must print when PUC-Rio Lua printed `recorded` for its twin:
/// the same bytes, with each `.lua` as `.lit`.
///
/// Each script, its modules, and the chunk files it makes end in `.lit`, and its twin's end in
/// `.lua` (ADR-0092), so where the twin's output names a file, as in `errors.lua:12:`, the
/// script's names its own, `errors.lit:12:`. Every other byte must be the same.
///
/// ```
/// use lunite_testkit::expected_from_twin;
///
/// assert_eq!(expected_from_twin(b"errors.lua:12: oops\n"), b"errors.lit:12: oops\n");
/// ```
#[must_use]
pub fn expected_from_twin(recorded: &[u8]) -> Vec<u8> {
    const TWIN: &[u8] = b".lua";
    const SCRIPT: &[u8] = b".lit";
    let mut expected = recorded.to_vec();
    for start in 0..expected.len() {
        if expected[start..].starts_with(TWIN) {
            expected[start..start + TWIN.len()].copy_from_slice(SCRIPT);
        }
    }
    expected
}
