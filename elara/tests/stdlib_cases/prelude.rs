use core::ptr::null_mut;

use elara::gc::GcAllocator;
use elara::status::ElaraStatus;
use elara::value::{GcHeader, InternPool, ObjArray, ObjType, Value, table_from_entries};
use elara::vm::{
    ELARA_CAP_SAFE_DEFAULT, ELARA_CAP_STDIO, PreludeContext, PreludeRuntime, RaisedError,
};

use super::support::{cleanup_objects, intern_value};

pub fn prelude_bindings_are_auto_available_shadowable_and_print_respects_capability() {
    super::registry::check_prelude_registry();
    let compiled = crate::common::compile_source(
        "let t = type(nil)\nlet s = tostring(true)\nlet b = bool(0)\nprint(s, b)\n",
    )
    .expect("prelude bindings compile");
    assert_eq!(compiled.binding("t").expect("t").register, Some(1));
    assert_eq!(compiled.binding("s").expect("s").register, Some(2));
    assert_eq!(compiled.binding("b").expect("b").register, Some(3));
    assert_eq!(compiled.calls.len(), 4);

    let shadowed = crate::common::compile_source(
        "let print = 1\nlet tostring = 2\nlet bool = false\nlet value = type(print)\n",
    )
    .expect("prelude names are shadowable");
    assert_eq!(shadowed.binding("print").expect("print").register, Some(1));
    assert_eq!(
        shadowed.binding("tostring").expect("tostring").register,
        Some(2)
    );
    assert_eq!(shadowed.binding("bool").expect("bool").register, Some(3));
    assert_eq!(shadowed.binding("value").expect("value").register, Some(4));

    let mut alloc = GcAllocator::new();
    let mut all_objects: *mut GcHeader = null_mut();
    let mut pool = InternPool::new(1);
    let hello = intern_value(&mut pool, &mut alloc, &mut all_objects, b"hello");
    let empty_string = intern_value(&mut pool, &mut alloc, &mut all_objects, b"");
    let empty_array =
        ObjArray::from_values(&mut alloc, &mut all_objects, 0, &[]).expect("empty array");
    let empty_array = Value::from_obj(empty_array.cast::<GcHeader>(), ObjType::Array);
    let empty_table =
        table_from_entries(&[], &mut alloc, &mut all_objects, 0).expect("empty table");
    let mut function_header = GcHeader::new(ObjType::Closure, 0);
    let function_value = Value::from_obj(
        core::ptr::NonNull::new(&raw mut function_header).expect("non-null"),
        ObjType::Closure,
    );

    let mut context = PreludeContext::new(&mut alloc, &mut all_objects, &mut pool, 0);
    let runtime = PreludeRuntime::new();
    let mut invoke = |_: Value, _: &[Value]| -> Result<Value, RaisedError> {
        panic!("unexpected metamethod invocation")
    };

    let mut output = Vec::new();
    let result = runtime
        .print_to(
            &mut context,
            &[hello, Value::from_i48(7), Value::TRUE],
            ELARA_CAP_STDIO,
            &mut output,
            &mut invoke,
        )
        .expect("print enabled");
    assert_eq!(result, Value::NIL);
    assert_eq!(output, b"hello\t7\ttrue\n");

    output.clear();
    runtime
        .print_to(&mut context, &[], ELARA_CAP_STDIO, &mut output, &mut invoke)
        .expect("zero-argument print");
    assert_eq!(output, b"\n");

    for capabilities in [0, ELARA_CAP_SAFE_DEFAULT] {
        output.clear();
        let error = runtime
            .print_to(
                &mut context,
                &[hello],
                capabilities,
                &mut output,
                &mut invoke,
            )
            .expect_err("print disabled");
        assert_eq!(error.status, ElaraStatus::ErrRuntime);
        assert_eq!(error.message, "print is disabled by sandbox capabilities");
        assert!(output.is_empty());
    }

    for (value, expected) in [
        (Value::NIL, false),
        (Value::FALSE, false),
        (Value::TRUE, true),
        (Value::from_i48(0), true),
        (Value::from_f64(0.0), true),
        (empty_string, true),
        (empty_array, true),
        (empty_table, true),
        (function_value, true),
    ] {
        assert_eq!(
            runtime
                .to_bool(&[value])
                .expect("bool conversion")
                .as_bool(),
            expected,
            "value={value:?}"
        );
    }
    for args in [vec![], vec![Value::NIL, Value::NIL]] {
        let error = runtime.to_bool(&args).expect_err("bool arity");
        assert_eq!(error.status, ElaraStatus::ErrRuntime);
        assert_eq!(error.message, "bool expects 1 argument");
    }
    cleanup_objects(&mut alloc, all_objects, &mut pool);
}
