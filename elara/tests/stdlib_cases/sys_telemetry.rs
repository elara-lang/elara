use core::ptr::null_mut;
use std::time::{Duration, Instant};

use elara::gc::GcAllocator;
use elara::status::ElaraStatus;
use elara::stdlib::{SysContext, SysError, SysModule};
use elara::value::{GcHeader, InternPool, ObjType, Value, table_get_named};

use super::support::{cleanup_objects, intern_value, string_bytes};

fn assert_error<T: core::fmt::Debug>(result: Result<T, SysError>, message: &str) {
    let error = result.expect_err("expected sys error");
    assert_eq!(error.status, ElaraStatus::ErrRuntime);
    assert_eq!(error.message, message);
}

pub fn sys_telemetry_reports_clock_memory_gas_and_version() {
    let mut alloc = GcAllocator::new();
    let mut all_objects: *mut GcHeader = null_mut();
    let mut pool = InternPool::new(1);
    let _text = intern_value(&mut pool, &mut alloc, &mut all_objects, b"hello");
    let mut context = SysContext::new(&mut alloc, &mut all_objects, &mut pool, 0);
    let module = SysModule::new();
    let i = Value::from_i48;

    let used = module.mem_used(&mut context, &[]).expect("mem used");
    assert!(used.is_int());
    assert!(used.to_i64().expect("used int") > 0);
    assert_eq!(used.to_i64(), Some(context.alloc.bytes_allocated as i64));
    let version = module.version(&mut context).expect("version");
    assert_eq!(string_bytes(version), b"Elara 1.0.0");
    assert_eq!(SysModule::VERSION, "Elara 1.0.0");
    let used_after = module.mem_used(&mut context, &[]).expect("mem used after");
    assert_eq!(
        used_after.to_i64(),
        Some(context.alloc.bytes_allocated as i64)
    );

    let first_clock = module.clock_ns(&mut context, &[]).expect("clock first");
    assert!(first_clock.is_int());
    let first_value = first_clock.to_i64().expect("clock int");
    assert!(first_value >= 0);
    let second_clock = module.clock_ns(&mut context, &[]).expect("clock second");
    assert!(second_clock.to_i64().expect("clock int") >= first_value);

    context.started = Instant::now() - Duration::from_secs(200_000);
    let large_clock = module.clock_ns(&mut context, &[]).expect("large clock");
    assert_eq!(large_clock.obj_type(), Some(ObjType::BoxedI64));
    assert!(large_clock.to_i64().expect("large clock int") >= 200_000_000_000_000);

    assert_eq!(
        module
            .gas_remaining(&mut context, &[])
            .expect("unlimited gas"),
        i(-1)
    );
    context.gas_limit = 100;
    context.gas_remaining = 42;
    assert_eq!(
        module
            .gas_remaining(&mut context, &[])
            .expect("limited gas"),
        i(42)
    );
    context.gas_remaining = 1_i64 << 50;
    let boxed_gas = module.gas_remaining(&mut context, &[]).expect("large gas");
    assert_eq!(boxed_gas.obj_type(), Some(ObjType::BoxedI64));
    assert_eq!(boxed_gas.to_i64(), Some(1_i64 << 50));
    context.gas_limit = 0;
    context.gas_remaining = 99;
    assert_eq!(
        module
            .gas_remaining(&mut context, &[])
            .expect("unlimited gas ignores remaining"),
        i(-1)
    );

    let exports = module.exports(&mut context).expect("exports");
    assert!(exports.is_obj_type(ObjType::Table));
    let exported_version = table_get_named(exports, "version")
        .expect("version lookup")
        .expect("version field");
    assert_eq!(string_bytes(exported_version), b"Elara 1.0.0");

    assert_error(
        module.clock_ns(&mut context, &[i(0)]),
        "sys.clock_ns expects 0 arguments",
    );
    assert_error(
        module.mem_used(&mut context, &[i(0)]),
        "sys.mem_used expects 0 arguments",
    );
    assert_error(
        module.gas_remaining(&mut context, &[i(0)]),
        "sys.gas_remaining expects 0 arguments",
    );

    cleanup_objects(&mut alloc, all_objects, &mut pool);
}
