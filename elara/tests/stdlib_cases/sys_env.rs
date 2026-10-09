use core::ptr::null_mut;

use elara::gc::GcAllocator;
use elara::status::ElaraStatus;
use elara::stdlib::{SysContext, SysError, SysModule};
use elara::value::{GcHeader, InternPool, ObjType, Value};
use elara::vm::ELARA_CAP_SYS_ENV;

use super::support::{cleanup_objects, intern_value, string_bytes};

fn assert_error<T: core::fmt::Debug>(result: Result<T, SysError>, message: &str) {
    let error = result.expect_err("expected sys error");
    assert_eq!(error.status, ElaraStatus::ErrRuntime);
    assert_eq!(error.message, message);
}

pub fn sys_env_and_args_require_sys_env_capability_with_exact_messages() {
    let mut alloc = GcAllocator::new();
    let mut all_objects: *mut GcHeader = null_mut();
    let mut pool = InternPool::new(1);
    let name = intern_value(
        &mut pool,
        &mut alloc,
        &mut all_objects,
        b"ELARA_SYS_ENV_CAPABILITY_TEST",
    );
    let mut context = SysContext::new(&mut alloc, &mut all_objects, &mut pool, 0);
    let module = SysModule::new();

    assert_error(
        module.env(&mut context, &[name]),
        "sys.env requires ELARA_CAP_SYS_ENV",
    );
    assert_error(
        module.env(&mut context, &[]),
        "sys.env requires ELARA_CAP_SYS_ENV",
    );
    assert_error(
        module.args(&mut context),
        "sys.args requires ELARA_CAP_SYS_ENV",
    );
    assert!(module.clock_ns(&mut context, &[]).is_ok());
    assert!(module.version(&mut context).is_ok());

    context.capabilities = ELARA_CAP_SYS_ENV;
    assert_error(
        module.env(&mut context, &[Value::NIL]),
        "sys.env expects a string",
    );
    assert_error(module.env(&mut context, &[]), "sys.env expects 1 argument");
    assert_eq!(
        module.env(&mut context, &[name]).expect("missing env"),
        Value::NIL
    );
    let args = module.args(&mut context).expect("args with capability");
    assert!(args.is_obj_type(ObjType::Array));

    context.capabilities = 0;
    assert_error(
        module.env(&mut context, &[name]),
        "sys.env requires ELARA_CAP_SYS_ENV",
    );
    assert_error(
        module.args(&mut context),
        "sys.args requires ELARA_CAP_SYS_ENV",
    );

    cleanup_objects(&mut alloc, all_objects, &mut pool);
}

pub fn sys_env_returns_nil_for_missing_or_non_utf8_variables() {
    const PRESENT: &str = "ELARA_SYS_ENV_TEST_PRESENT_020";
    const MISSING: &str = "ELARA_SYS_ENV_TEST_MISSING_020";
    const NON_UTF8: &str = "ELARA_SYS_ENV_TEST_NON_UTF8_020";

    // SAFETY: These environment variable names are test-specific and only
    // mutated by this test.
    unsafe {
        std::env::remove_var(MISSING);
        std::env::remove_var(PRESENT);
        std::env::remove_var(NON_UTF8);
        std::env::set_var(PRESENT, "hello env");
    }
    #[cfg(unix)]
    {
        use std::ffi::OsString;
        use std::os::unix::ffi::OsStringExt;
        // SAFETY: This test-specific variable holds invalid UTF-8 bytes to
        // exercise the non-UTF-8 lookup path.
        unsafe {
            std::env::set_var(NON_UTF8, OsString::from_vec(vec![b'v', 0xff, b'x']));
        }
    }

    let mut alloc = GcAllocator::new();
    let mut all_objects: *mut GcHeader = null_mut();
    let mut pool = InternPool::new(1);
    let missing = intern_value(&mut pool, &mut alloc, &mut all_objects, MISSING.as_bytes());
    let present = intern_value(&mut pool, &mut alloc, &mut all_objects, PRESENT.as_bytes());
    let non_utf8 = intern_value(&mut pool, &mut alloc, &mut all_objects, NON_UTF8.as_bytes());
    let empty = intern_value(&mut pool, &mut alloc, &mut all_objects, b"");
    let mut context = SysContext::new(&mut alloc, &mut all_objects, &mut pool, 0);
    context.capabilities = ELARA_CAP_SYS_ENV;
    let module = SysModule::new();

    assert_eq!(
        module.env(&mut context, &[missing]).expect("missing env"),
        Value::NIL
    );
    assert_eq!(
        module.env(&mut context, &[empty]).expect("empty env name"),
        Value::NIL
    );
    let found = module.env(&mut context, &[present]).expect("present env");
    assert_eq!(string_bytes(found), b"hello env");
    #[cfg(unix)]
    assert_eq!(
        module.env(&mut context, &[non_utf8]).expect("non utf8 env"),
        Value::NIL
    );
    #[cfg(not(unix))]
    let _ = non_utf8;

    cleanup_objects(&mut alloc, all_objects, &mut pool);
    // SAFETY: These environment variable names are owned by this test.
    unsafe {
        std::env::remove_var(PRESENT);
        std::env::remove_var(MISSING);
        std::env::remove_var(NON_UTF8);
    }
}
