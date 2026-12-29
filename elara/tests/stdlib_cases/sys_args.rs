use core::ptr::null_mut;

use elara::compiler::check_array_write_index;
use elara::gc::GcAllocator;
use elara::status::ElaraStatus;
use elara::stdlib::{
    ArrayContext, ArrayError as StdlibArrayError, ArrayModule, SysContext, SysModule,
};
use elara::value::{
    ArrayError as ValueArrayError, GcHeader, InternPool, ObjArray, ObjType, Value, array_is_frozen,
    array_set,
};
use elara::vm::{ELARA_CAP_SYS_ENV, RaisedError};

use super::support::{cleanup_objects, string_bytes};

fn array_strings(value: Value) -> Vec<Vec<u8>> {
    assert!(value.is_obj_type(ObjType::Array));
    // SAFETY: The value tag was verified as ObjType::Array and points to a
    // live ObjArray whose data owns `len` initialized slots.
    let values = unsafe {
        let array = &*value.as_obj().cast::<ObjArray>();
        if array.data.is_null() || array.len == 0 {
            Vec::new()
        } else {
            core::slice::from_raw_parts(array.data, array.len as usize).to_vec()
        }
    };
    values.into_iter().map(string_bytes).collect()
}

fn assert_value_array_error<T: core::fmt::Debug>(
    result: Result<T, ValueArrayError>,
    message: &str,
) {
    let error = result.expect_err("expected array error");
    assert_eq!(error.status, ElaraStatus::ErrRuntime);
    assert_eq!(error.message, message);
}

fn assert_stdlib_array_error<T: core::fmt::Debug>(
    result: Result<T, StdlibArrayError>,
    message: &str,
) {
    let error = result.expect_err("expected array error");
    assert_eq!(error.status, ElaraStatus::ErrRuntime);
    assert_eq!(error.message, message);
}

pub fn sys_args_is_frozen_and_reflects_host_or_cli_arguments() {
    let mut alloc = GcAllocator::new();
    let mut all_objects: *mut GcHeader = null_mut();
    let mut pool = InternPool::new(1);
    let module = SysModule::new();

    let args = {
        let mut context = SysContext::new(&mut alloc, &mut all_objects, &mut pool, 0);
        context.capabilities = ELARA_CAP_SYS_ENV;
        context.sys_args = vec!["alpha".to_string(), "beta".to_string()];
        module.args(&mut context).expect("args")
    };
    assert_eq!(
        array_strings(args),
        vec![b"alpha".to_vec(), b"beta".to_vec()]
    );
    assert!(array_is_frozen(args).expect("args frozen flag"));

    assert_value_array_error(
        array_set(args, Value::from_i48(0), Value::from_i48(99), &mut alloc),
        "Cannot modify frozen table",
    );
    let place_error =
        check_array_write_index(args, Value::from_i48(0)).expect_err("frozen array write check");
    assert_eq!(place_error.status, ElaraStatus::ErrRuntime);
    assert_eq!(place_error.message, "Cannot modify frozen table");

    {
        let mut array_context = ArrayContext::new(&mut alloc, &mut all_objects, &mut pool, 0);
        let array_module = ArrayModule::new();
        let mut invoke = |_: Value, _: &[Value]| -> Result<Value, RaisedError> { Ok(Value::NIL) };
        assert_stdlib_array_error(
            array_module.push(&mut array_context, &[args, Value::from_i48(3)]),
            "Cannot modify frozen table",
        );
        assert_stdlib_array_error(array_module.pop(&[args]), "Cannot modify frozen table");
        assert_stdlib_array_error(
            array_module.insert(
                &mut array_context,
                &[args, Value::from_i48(0), Value::from_i48(3)],
            ),
            "Cannot modify frozen table",
        );
        assert_stdlib_array_error(
            array_module.remove(&[args, Value::from_i48(0)]),
            "Cannot modify frozen table",
        );
        assert_stdlib_array_error(array_module.clear(&[args]), "Cannot modify frozen table");
        assert_stdlib_array_error(array_module.reverse(&[args]), "Cannot modify frozen table");
        assert_stdlib_array_error(
            array_module.sort(&mut array_context, &[args], &mut invoke),
            "Cannot modify frozen table",
        );
    }
    assert_eq!(
        array_strings(args),
        vec![b"alpha".to_vec(), b"beta".to_vec()]
    );

    let updated = {
        let mut context = SysContext::new(&mut alloc, &mut all_objects, &mut pool, 0);
        context.capabilities = ELARA_CAP_SYS_ENV;
        context.sys_args = vec!["gamma".to_string()];
        module.args(&mut context).expect("updated args")
    };
    assert_eq!(array_strings(updated), vec![b"gamma".to_vec()]);
    assert!(array_is_frozen(updated).expect("updated args frozen"));

    let empty = {
        let mut context = SysContext::new(&mut alloc, &mut all_objects, &mut pool, 0);
        context.capabilities = ELARA_CAP_SYS_ENV;
        module.args(&mut context).expect("empty args")
    };
    assert!(array_strings(empty).is_empty());
    assert!(array_is_frozen(empty).expect("empty args frozen"));

    cleanup_objects(&mut alloc, all_objects, &mut pool);
}
