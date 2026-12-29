use core::ptr::null_mut;

use elara::gc::GcAllocator;
use elara::stdlib::{GcContext, GcModule, GcPhase};
use elara::value::{GcHeader, InternPool, Value};

use super::support::{array_from_values, cleanup_objects, long_string, table_from_entries};

pub fn gc_step_respects_budget_and_reports_cycle_in_progress() {
    let mut alloc = GcAllocator::new();
    let mut all_objects: *mut GcHeader = null_mut();
    let mut pool = InternPool::new(1);

    let mut children = Vec::new();
    for index in 0..12 {
        let string = long_string(&mut pool, &mut alloc, &mut all_objects, b'a' + index);
        let child = array_from_values(
            &[string, Value::from_i48(i64::from(index))],
            &mut alloc,
            &mut all_objects,
        );
        children.push(child);
    }
    let root = array_from_values(&children, &mut alloc, &mut all_objects);
    let _dead = table_from_entries(
        &[(Value::from_i48(1), Value::from_i48(2))],
        &mut alloc,
        &mut all_objects,
    );
    let bytes_before = alloc.bytes_allocated;

    {
        let mut context = GcContext::new(&mut alloc, &mut all_objects, &mut pool, 0);
        let module = GcModule::new();
        context.roots.push(root);

        assert_eq!(
            module
                .step(&mut context, &[Value::from_i48(0)])
                .expect("first step"),
            Value::TRUE
        );
        assert_ne!(context.phase, GcPhase::Pause);
        let mut steps = 1usize;
        while module
            .step(&mut context, &[Value::from_i48(0)])
            .expect("incremental step")
            == Value::TRUE
        {
            steps += 1;
            assert!(steps < 10_000, "cycle did not complete");
        }
        assert!(steps > 1);
        assert_eq!(context.phase, GcPhase::Pause);
        assert!(context.alloc.bytes_allocated < bytes_before);
        assert!(context.work_units > 0);
        assert!(context.work_budget > 0);

        context.work_budget = 1;
        let start_work = context.work_units;
        assert_eq!(
            module
                .step(&mut context, &[Value::from_i48(1_000_000)])
                .expect("work budget step"),
            Value::TRUE
        );
        assert_ne!(context.phase, GcPhase::Pause);
        assert!(context.work_units > start_work);
    }

    let _second_dead = array_from_values(
        &[Value::from_i48(3), Value::from_i48(4)],
        &mut alloc,
        &mut all_objects,
    );
    let before_full_step = alloc.bytes_allocated;
    let mut context = GcContext::new(&mut alloc, &mut all_objects, &mut pool, 0);
    let module = GcModule::new();
    context.roots.push(root);
    assert_eq!(
        module
            .step(&mut context, &[Value::from_i48(1_000_000)])
            .expect("large budget step"),
        Value::FALSE
    );
    assert_eq!(context.phase, GcPhase::Pause);
    assert!(context.alloc.bytes_allocated < before_full_step);

    assert_eq!(
        module
            .step(&mut context, &[Value::from_i48(0), Value::from_i48(0)])
            .expect_err("step arity")
            .message,
        "gc.step expects 0 or 1 arguments"
    );
    assert_eq!(
        module
            .step(&mut context, &[Value::from_f64(1.0)])
            .expect_err("step type")
            .message,
        "gc.step expects an int"
    );

    cleanup_objects(&mut alloc, all_objects, &mut pool);
}
