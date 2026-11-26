mod common;

#[test]
fn default_test_state_uses_fixed_hash_seed_and_closes_cleanly() {
    let state = common::test_state();
    assert!(!state.is_null());
    let bytes = b"fixture_hash_seed";
    let value = elara::elara_val_string(state, bytes.as_ptr().cast(), bytes.len());
    assert!(!elara::elara_is_nil(value));
    // SAFETY: `state` is live and `lookup` returns an interned live string.
    let found = unsafe { (*state).pool.lookup(bytes) }.expect("interned string");
    // SAFETY: `found` points to a live interned ObjString.
    let string = unsafe { found.as_ref() };
    assert_eq!(
        string.header.aux_hash,
        elara::value::fnv1a_hash(bytes, common::TEST_HASH_SEED as u32)
    );
    assert!(string.is_interned());
    elara::elara_close(state);

    assert!(common::run_source("export const X = 1\n").is_ok());
    assert_eq!(
        common::run_source("return 1\n").unwrap_err(),
        elara::status::ElaraStatus::ErrSyntax
    );
    assert!(!common::last_source_error().is_empty());
}
