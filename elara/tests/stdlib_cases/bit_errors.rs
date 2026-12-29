use core::ptr::null_mut;

use elara::gc::GcAllocator;
use elara::status::ElaraStatus;
use elara::stdlib::{BitContext, BitError, BitModule};
use elara::value::{GcHeader, InternPool, Value};

use super::support::cleanup_objects;

fn assert_error<T: core::fmt::Debug>(result: Result<T, BitError>, message: &str) {
    let error = result.expect_err("expected bit error");
    assert_eq!(error.status, ElaraStatus::ErrRuntime);
    assert_eq!(error.message, message);
}

fn call(
    module: &BitModule,
    context: &mut BitContext<'_>,
    function: &str,
    args: &[Value],
) -> Result<Value, BitError> {
    match function {
        "band" => module.band(context, args),
        "bor" => module.bor(context, args),
        "bxor" => module.bxor(context, args),
        "bnot" => module.bnot(context, args),
        "shl" => module.shl(context, args),
        "shr" => module.shr(context, args),
        "ushr" => module.ushr(context, args),
        "rol" => module.rol(context, args),
        "ror" => module.ror(context, args),
        "count_ones" => module.count_ones(context, args),
        "leading_zeros" => module.leading_zeros(context, args),
        "trailing_zeros" => module.trailing_zeros(context, args),
        "swap_bytes" => module.swap_bytes(context, args),
        _ => panic!("unknown bit function {function}"),
    }
}

pub fn bit_functions_reject_float_and_report_exact_errors() {
    let mut alloc = GcAllocator::new();
    let mut all_objects: *mut GcHeader = null_mut();
    let mut pool = InternPool::new(1);
    let mut context = BitContext::new(&mut alloc, &mut all_objects, &mut pool, 0);
    let module = BitModule::new();
    let i = Value::from_i48;

    let binary = ["band", "bor", "bxor", "shl", "shr", "ushr", "rol", "ror"];
    let unary = [
        "bnot",
        "count_ones",
        "leading_zeros",
        "trailing_zeros",
        "swap_bytes",
    ];
    let non_ints = [
        Value::from_f64(1.0),
        Value::from_f64(f64::NAN),
        Value::NIL,
        Value::TRUE,
    ];

    for function in binary {
        for count in [0usize, 1, 3] {
            let args = vec![i(1); count];
            assert_error(
                call(&module, &mut context, function, &args),
                &format!("bit.{function} expects 2 arguments"),
            );
        }
        for value in non_ints {
            assert_error(
                call(&module, &mut context, function, &[value, i(1)]),
                &format!("bit.{function} expects int arguments"),
            );
            assert_error(
                call(&module, &mut context, function, &[i(1), value]),
                &format!("bit.{function} expects int arguments"),
            );
        }
    }

    for function in unary {
        for count in [0usize, 2] {
            let args = vec![i(1); count];
            assert_error(
                call(&module, &mut context, function, &args),
                &format!("bit.{function} expects 1 argument"),
            );
        }
        for value in non_ints {
            assert_error(
                call(&module, &mut context, function, &[value]),
                &format!("bit.{function} expects int arguments"),
            );
        }
    }

    cleanup_objects(&mut alloc, all_objects, &mut pool);
}
