use core::ffi::c_void;
use core::mem::size_of;
use core::ptr::null_mut;
use std::sync::atomic::{AtomicUsize, Ordering};

use elara::gc::GcAllocator;
use elara::status::ElaraStatus;
use elara::stdlib::{GcContext, GcModule};
use elara::value::{GcHeader, InternPool, ObjBoxedI64, ObjType, Value};

use super::support::{array_from_values, cleanup_objects, long_string};

static EMERGENCY_CALLS: AtomicUsize = AtomicUsize::new(0);

unsafe fn emergency_hook(_ud: *mut c_void) {
    EMERGENCY_CALLS.fetch_add(1, Ordering::SeqCst);
}

pub fn hard_memory_ceiling_triggers_emergency_gc_and_returns_err_oom() {
    EMERGENCY_CALLS.store(0, Ordering::SeqCst);
    let mut limited = GcAllocator::new();
    limited.mem_limit_bytes = 1;
    limited.set_emergency_gc(Some(emergency_hook), null_mut());
    assert!(limited.alloc_bytes(64).is_none());
    assert_eq!(EMERGENCY_CALLS.load(Ordering::SeqCst), 1);
    assert_eq!(limited.bytes_allocated, 0);

    let mut checked = GcAllocator::new();
    let raw = checked.alloc_bytes(16).expect("alloc 16");
    assert_eq!(checked.bytes_allocated, 16);
    // SAFETY: `raw` was allocated by `checked` with 16 bytes.
    let resized = unsafe { checked.realloc(raw.as_ptr(), 16, 32) }.expect("realloc 32");
    assert_eq!(checked.bytes_allocated, 32);
    // SAFETY: `resized` was allocated by `checked` with 32 bytes.
    unsafe { checked.free(resized.as_ptr(), 32) };
    assert_eq!(checked.bytes_allocated, 0);

    let mut alloc = GcAllocator::new();
    let mut all_objects: *mut GcHeader = null_mut();
    let mut pool = InternPool::new(1);
    let kept = long_string(&mut pool, &mut alloc, &mut all_objects, b'k');
    let root = array_from_values(&[kept], &mut alloc, &mut all_objects);

    let mut context = GcContext::new(&mut alloc, &mut all_objects, &mut pool, 0);
    let module = GcModule::new();
    context.roots.push(root);
    module.collect(&mut context, &[]).expect("baseline collect");
    let live_bytes = context.alloc.bytes_allocated;

    let _dead_string = long_string(context.pool, context.alloc, context.all_objects, b'd');
    let _dead_array = array_from_values(
        &[Value::from_i48(1), Value::from_i48(2)],
        context.alloc,
        context.all_objects,
    );
    assert!(context.alloc.bytes_allocated > live_bytes);

    let boxed_size = size_of::<ObjBoxedI64>();
    context.alloc.mem_limit_bytes = live_bytes + boxed_size;
    let boxed = context
        .allocate_boxed_i64_value(1_i64 << 50)
        .expect("emergency collect frees garbage before retry");
    assert_eq!(boxed.obj_type(), Some(ObjType::BoxedI64));
    assert_eq!(boxed.to_i64(), Some(1_i64 << 50));
    assert_eq!(context.alloc.bytes_allocated, live_bytes + boxed_size);

    context.alloc.mem_limit_bytes = 1;
    let error = context
        .allocate_boxed_i64_value(1_i64 << 51)
        .expect_err("hard ceiling returns ErrOom");
    assert_eq!(error.status, ElaraStatus::ErrOom);
    assert_eq!(error.message, "Out of memory");
    let error = context.alloc_bytes(8).expect_err("bytes over ceiling");
    assert_eq!(error.status, ElaraStatus::ErrOom);
    assert_eq!(error.message, "Out of memory");
    assert_eq!(context.alloc.bytes_allocated, live_bytes);

    context.alloc.mem_limit_bytes = 0;
    context.roots.clear();
    module.collect(&mut context, &[]).expect("collect all");
    assert_eq!(context.alloc.bytes_allocated, 0);
    assert!((*context.all_objects).is_null());

    cleanup_objects(&mut alloc, all_objects, &mut pool);
}
