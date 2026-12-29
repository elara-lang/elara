use core::ptr::null_mut;
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};

use elara::gc::{GC_FIXED, GcAllocator};
use elara::stdlib::{GcContext, GcModule};
use elara::value::{GcHeader, InternPool, ObjType, ObjUserdata, UserdataDescriptor, Value};

use super::support::{cleanup_objects, long_string};

static FINALIZER_CALLS: AtomicUsize = AtomicUsize::new(0);
static FINALIZER_SIZE: AtomicUsize = AtomicUsize::new(0);
static FINALIZER_SUM: AtomicU64 = AtomicU64::new(0);

unsafe fn finalize(data: *mut u8, size: usize) {
    let bytes = if data.is_null() || size == 0 {
        &[][..]
    } else {
        // SAFETY: The finalizer contract guarantees `data` owns `size` bytes.
        unsafe { core::slice::from_raw_parts(data, size) }
    };
    let sum: u64 = bytes.iter().map(|byte| u64::from(*byte)).sum();
    FINALIZER_SIZE.store(size, Ordering::SeqCst);
    FINALIZER_SUM.store(sum, Ordering::SeqCst);
    FINALIZER_CALLS.fetch_add(1, Ordering::SeqCst);
}

pub fn gc_sweeps_long_and_interned_strings_from_unified_all_objects_and_clears_intern_pool() {
    let mut alloc = GcAllocator::new();
    let mut all_objects: *mut GcHeader = null_mut();
    let mut pool = InternPool::new(1);

    let interned_bytes = b"interned-key";
    let interned = pool
        .new_string(&mut alloc, &mut all_objects, 0, interned_bytes)
        .expect("interned string");
    // SAFETY: `interned` is a live newly allocated ObjString.
    assert!(unsafe { (*interned.as_ptr()).is_interned() });
    assert!(pool.lookup(interned_bytes).is_some());
    let _long = long_string(&mut pool, &mut alloc, &mut all_objects, b'l');
    let bytes_before = alloc.bytes_allocated;

    {
        let mut context = GcContext::new(&mut alloc, &mut all_objects, &mut pool, 0);
        let module = GcModule::new();
        module.collect(&mut context, &[]).expect("collect strings");
        assert!((*context.all_objects).is_null());
        assert!(context.pool.lookup(interned_bytes).is_none());
        assert!(context.alloc.bytes_allocated < bytes_before);
        assert_eq!(
            context.gc_threshold,
            (context.alloc.bytes_allocated / 100) * context.pause_multiplier as usize
        );
    }

    cleanup_objects(&mut alloc, all_objects, &mut pool);
}

pub fn userdata_finalizers_run_once_before_free_during_sweep() {
    FINALIZER_CALLS.store(0, Ordering::SeqCst);
    FINALIZER_SIZE.store(0, Ordering::SeqCst);
    FINALIZER_SUM.store(0, Ordering::SeqCst);
    let mut alloc = GcAllocator::new();
    let mut all_objects: *mut GcHeader = null_mut();
    let mut pool = InternPool::new(1);

    let descriptor = UserdataDescriptor {
        type_tag: 7,
        finalize: Some(finalize),
        trace: None,
    };
    let userdata =
        ObjUserdata::new(&mut alloc, &mut all_objects, 0, 8, descriptor).expect("userdata");
    // SAFETY: The new userdata owns an 8-byte zero-initialized payload.
    unsafe {
        let payload = (*userdata.as_ptr()).payload;
        let bytes = [1u8, 2, 3, 4, 5, 6, 7, 8];
        core::ptr::copy_nonoverlapping(bytes.as_ptr(), payload, bytes.len());
    }

    let fixed_descriptor = UserdataDescriptor {
        type_tag: 9,
        finalize: Some(finalize),
        trace: None,
    };
    let fixed = ObjUserdata::new(&mut alloc, &mut all_objects, GC_FIXED, 4, fixed_descriptor)
        .expect("fixed userdata");
    let fixed_value = Value::from_obj(fixed.cast::<GcHeader>(), ObjType::Userdata);
    let bytes_before = alloc.bytes_allocated;

    {
        let mut context = GcContext::new(&mut alloc, &mut all_objects, &mut pool, 0);
        let module = GcModule::new();
        module.collect(&mut context, &[]).expect("collect userdata");
        assert_eq!(FINALIZER_CALLS.load(Ordering::SeqCst), 1);
        assert_eq!(FINALIZER_SIZE.load(Ordering::SeqCst), 8);
        assert_eq!(FINALIZER_SUM.load(Ordering::SeqCst), 36);
        assert!(context.alloc.bytes_allocated < bytes_before);

        // SAFETY: `all_objects` is the live object list after sweeping.
        let remaining: Vec<*mut GcHeader> = unsafe {
            let mut pointers = Vec::new();
            let mut current = *context.all_objects;
            while !current.is_null() {
                pointers.push(current);
                current = (*current).next;
            }
            pointers
        };
        assert!(remaining.contains(&fixed_value.as_obj()));
        assert!(!remaining.contains(&userdata.as_ptr().cast::<GcHeader>()));
        assert_eq!(FINALIZER_CALLS.load(Ordering::SeqCst), 1);

        module.collect(&mut context, &[]).expect("second collect");
        assert_eq!(FINALIZER_CALLS.load(Ordering::SeqCst), 1);
        assert_eq!(FINALIZER_SUM.load(Ordering::SeqCst), 36);
    }

    cleanup_objects(&mut alloc, all_objects, &mut pool);
}
