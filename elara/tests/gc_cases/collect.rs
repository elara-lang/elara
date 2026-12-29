use core::ptr::null_mut;

use elara::gc::GcAllocator;
use elara::stdlib::{GcContext, GcModule, GcPhase};
use elara::value::{GcHeader, InternPool, ObjArray, Value};

use super::support::{array_from_values, cleanup_objects, long_string, table_from_entries};

pub fn gc_collect_reclaims_unreachable_objects_and_bytes_used_reflects_heap() {
    let mut alloc = GcAllocator::new();
    let mut all_objects: *mut GcHeader = null_mut();
    let mut pool = InternPool::new(1);

    let keep = long_string(&mut pool, &mut alloc, &mut all_objects, b'k');
    let root = array_from_values(&[keep], &mut alloc, &mut all_objects);
    let _dead_string = long_string(&mut pool, &mut alloc, &mut all_objects, b'd');
    let _dead_array = array_from_values(
        &[Value::from_i48(1), Value::from_i48(2)],
        &mut alloc,
        &mut all_objects,
    );
    let _dead_table = table_from_entries(
        &[(Value::from_i48(7), Value::from_i48(9))],
        &mut alloc,
        &mut all_objects,
    );
    let bytes_before = alloc.bytes_allocated;
    assert!(bytes_before > 0);

    let mut context = GcContext::new(&mut alloc, &mut all_objects, &mut pool, 0);
    let module = GcModule::new();
    context.roots.push(root);
    let used_before = module
        .bytes_used(&mut context, &[])
        .expect("bytes used before");
    assert_eq!(used_before.to_i64(), Some(bytes_before as i64));

    assert_eq!(
        module.collect(&mut context, &[]).expect("collect"),
        Value::NIL
    );
    assert_eq!(context.phase, GcPhase::Pause);
    let bytes_after = context.alloc.bytes_allocated;
    assert!(bytes_after < bytes_before);
    let used_after = module
        .bytes_used(&mut context, &[])
        .expect("bytes used after");
    assert_eq!(used_after.to_i64(), Some(bytes_after as i64));

    let root_pointer = root.as_obj().cast::<ObjArray>();
    // SAFETY: `root` is a rooted live array and its data buffer has one slot.
    unsafe {
        assert_eq!(*(*root_pointer).data, keep);
    }
    // SAFETY: `all_objects` is the live object list; only root and keep remain.
    let remaining = unsafe {
        let mut count = 0usize;
        let mut current = *context.all_objects;
        while !current.is_null() {
            count += 1;
            current = (*current).next;
        }
        count
    };
    assert_eq!(remaining, 2);

    context.roots.clear();
    assert_eq!(
        module.collect(&mut context, &[]).expect("collect all"),
        Value::NIL
    );
    assert_eq!(context.alloc.bytes_allocated, 0);
    assert!((*context.all_objects).is_null());
    assert_eq!(
        module
            .bytes_used(&mut context, &[])
            .expect("bytes used empty"),
        Value::from_i48(0)
    );
    assert_eq!(
        module
            .bytes_used(&mut context, &[Value::from_i48(0)])
            .expect_err("bytes_used arity")
            .message,
        "gc.bytes_used expects 0 arguments"
    );
    assert_eq!(
        module
            .collect(&mut context, &[Value::from_i48(0)])
            .expect_err("collect arity")
            .message,
        "gc.collect expects 0 arguments"
    );

    cleanup_objects(&mut alloc, all_objects, &mut pool);
}
