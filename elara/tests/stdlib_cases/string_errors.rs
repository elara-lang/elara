use core::ptr::null_mut;

use elara::gc::GcAllocator;
use elara::status::ElaraStatus;
use elara::stdlib::{StringContext, StringError, StringModule};
use elara::value::{GcHeader, InternPool, Value};

use super::support::{cleanup_objects, intern_value};

fn assert_error<T: core::fmt::Debug>(result: Result<T, StringError>, message: &str) {
    let error = result.expect_err("expected string error");
    assert_eq!(error.status, ElaraStatus::ErrRuntime);
    assert_eq!(error.message, message);
}

fn call(
    module: &StringModule,
    context: &mut StringContext<'_>,
    function: &str,
    args: &[Value],
) -> Result<Value, StringError> {
    match function {
        "len" => module.len(args),
        "slice" => module.slice(context, args),
        "byte" => module.byte(args),
        "char" => module.char(context, args),
        "find" => module.find(args),
        "replace" => module.replace(context, args),
        "split" => module.split(context, args),
        "upper" => module.upper(context, args),
        "lower" => module.lower(context, args),
        "trim" => module.trim(context, args),
        "trim_start" => module.trim_start(context, args),
        "trim_end" => module.trim_end(context, args),
        "starts_with" => module.starts_with(args),
        "ends_with" => module.ends_with(args),
        "rep" => module.rep(context, args),
        "is_utf8" => module.is_utf8(args),
        "utf8_len" => module.utf8_len(args),
        _ => panic!("unknown string function {function}"),
    }
}

pub fn string_functions_report_exact_type_and_arity_errors() {
    let mut alloc = GcAllocator::new();
    let mut all_objects: *mut GcHeader = null_mut();
    let mut pool = InternPool::new(1);
    let abc = intern_value(&mut pool, &mut alloc, &mut all_objects, b"abc");
    let mut context = StringContext::new(&mut alloc, &mut all_objects, &mut pool, 0);
    let module = StringModule::new();

    for (function, counts, message) in [
        ("len", vec![0usize, 2], "string.len expects 1 argument"),
        ("slice", vec![1, 4], "string.slice expects 2 or 3 arguments"),
        ("byte", vec![0, 3], "string.byte expects 1 or 2 arguments"),
        ("find", vec![1, 4], "string.find expects 2 or 3 arguments"),
        ("replace", vec![2, 4], "string.replace expects 3 arguments"),
        ("split", vec![1, 3], "string.split expects 2 arguments"),
        ("upper", vec![0, 2], "string.upper expects 1 argument"),
        ("lower", vec![0, 2], "string.lower expects 1 argument"),
        ("trim", vec![0, 2], "string.trim expects 1 argument"),
        (
            "trim_start",
            vec![0, 2],
            "string.trim_start expects 1 argument",
        ),
        ("trim_end", vec![0, 2], "string.trim_end expects 1 argument"),
        (
            "starts_with",
            vec![1, 3],
            "string.starts_with expects 2 arguments",
        ),
        (
            "ends_with",
            vec![1, 3],
            "string.ends_with expects 2 arguments",
        ),
        ("rep", vec![1, 4], "string.rep expects 2 or 3 arguments"),
        ("is_utf8", vec![0, 2], "string.is_utf8 expects 1 argument"),
        ("utf8_len", vec![0, 2], "string.utf8_len expects 1 argument"),
    ] {
        for count in counts {
            let args = vec![Value::NIL; count];
            assert_error(call(&module, &mut context, function, &args), message);
        }
    }

    for function in [
        "len",
        "upper",
        "lower",
        "trim",
        "trim_start",
        "trim_end",
        "is_utf8",
        "utf8_len",
    ] {
        assert_error(
            call(&module, &mut context, function, &[Value::NIL]),
            &format!("string.{function} expects a string"),
        );
    }
    assert_error(
        call(
            &module,
            &mut context,
            "slice",
            &[Value::NIL, Value::from_i48(0)],
        ),
        "string.slice expects a string",
    );
    assert_error(
        call(
            &module,
            &mut context,
            "slice",
            &[abc, Value::from_f64(0.0), Value::from_i48(1)],
        ),
        "string.slice expects an int",
    );
    assert_error(
        call(
            &module,
            &mut context,
            "slice",
            &[abc, Value::from_i48(0), Value::NIL],
        ),
        "string.slice expects an int",
    );
    assert_error(
        call(&module, &mut context, "byte", &[Value::NIL]),
        "string.byte expects a string",
    );
    assert_error(
        call(&module, &mut context, "byte", &[abc, Value::NIL]),
        "string.byte expects an int",
    );
    assert_error(
        call(&module, &mut context, "char", &[Value::NIL]),
        "string.char expects byte values 0..=255",
    );
    assert_error(
        call(
            &module,
            &mut context,
            "char",
            &[Value::from_i48(65), Value::from_i48(256)],
        ),
        "string.char expects byte values 0..=255",
    );
    assert_error(
        call(&module, &mut context, "find", &[Value::NIL, abc]),
        "string.find expects a string",
    );
    assert_error(
        call(&module, &mut context, "find", &[abc, Value::NIL]),
        "string.find expects a string",
    );
    assert_error(
        call(&module, &mut context, "find", &[abc, abc, Value::NIL]),
        "string.find expects an int",
    );
    for args in [
        vec![Value::NIL, abc, abc],
        vec![abc, Value::NIL, abc],
        vec![abc, abc, Value::NIL],
    ] {
        assert_error(
            call(&module, &mut context, "replace", &args),
            "string.replace expects a string",
        );
    }
    assert_error(
        call(&module, &mut context, "split", &[Value::NIL, abc]),
        "string.split expects a string",
    );
    assert_error(
        call(&module, &mut context, "split", &[abc, Value::NIL]),
        "string.split expects a string",
    );
    for function in ["starts_with", "ends_with"] {
        for args in [vec![Value::NIL, abc], vec![abc, Value::NIL]] {
            assert_error(
                call(&module, &mut context, function, &args),
                &format!("string.{function} expects a string"),
            );
        }
    }
    assert_error(
        call(
            &module,
            &mut context,
            "rep",
            &[Value::NIL, Value::from_i48(2)],
        ),
        "string.rep expects a string",
    );
    assert_error(
        call(&module, &mut context, "rep", &[abc, Value::NIL]),
        "string.rep expects an int",
    );
    assert_error(
        call(
            &module,
            &mut context,
            "rep",
            &[abc, Value::from_i48(2), Value::NIL],
        ),
        "string.rep expects a string",
    );

    cleanup_objects(&mut alloc, all_objects, &mut pool);
}
