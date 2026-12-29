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

#[test]
fn assert_error_checks_exact_status_and_message() {
    common::assert_error(
        elara::status::ElaraStatus::ErrSyntax,
        "1:1: return outside function",
        "return 1\n",
    );
}

#[test]
fn compile_to_bytes_round_trips_source_through_elac() {
    let bytes = common::compile_to_bytes("export const X = 1\n");
    assert_eq!(&bytes[..8], b"\x1BELARA\0\0");
    assert!(common::run_bytes(&bytes).is_ok());
    assert_eq!(
        common::run_bytes(b"bad").unwrap_err(),
        elara::status::ElaraStatus::ErrVerify
    );
}

#[test]
fn with_temp_dir_removes_directory_even_on_panic() {
    let normal_path = common::with_temp_dir(|directory| {
        let marker = directory.join("marker.txt");
        std::fs::write(&marker, b"fixture").unwrap();
        assert!(marker.is_file());
        directory.to_path_buf()
    });
    assert!(!normal_path.exists());

    let observed = std::cell::RefCell::new(None);
    let panicked = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        common::with_temp_dir(|directory| {
            *observed.borrow_mut() = Some(directory.to_path_buf());
            panic!("intentional fixture panic");
        });
    }));
    assert!(panicked.is_err());
    let panic_path = observed.into_inner().expect("temporary path captured");
    assert!(!panic_path.exists());

    let state = common::test_state();
    common::assert_no_bytes_leak(state);
    elara::elara_close(state);
}

#[test]
fn compile_c_accepts_header_as_c99_and_cpp_with_warnings_denied() {
    let source = r#"
#include "elara.h"
int main(void) {
    elara_Config config = elara_default_config();
    (void)config;
    return ELARA_API_VERSION == elara_abi_version() ? 0 : 1;
}
"#;
    let header_dir = std::path::Path::new("elara/include");
    common::compile_c(source, header_dir, false).expect("C99 header check");
    common::compile_c(source, header_dir, true).expect("C++17 header check");
    let error = common::compile_c(
        "int main(void) { return missing_identifier; }",
        header_dir,
        false,
    )
    .expect_err("invalid source must fail");
    assert!(error.contains("missing_identifier"), "{error}");
}
