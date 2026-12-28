use core::mem::size_of;

use elara::gc::GcAllocator;
use elara::value::{ELARA_SHORT_STR_MAX, GcHeader, InternPool, ObjString, ObjType, Value};

unsafe fn free_objects(alloc: &mut GcAllocator, mut current: *mut GcHeader) {
    while !current.is_null() {
        // SAFETY: `current` is a node on the intrusive all_objects list built
        // by the test's string allocations.
        let next = unsafe { (*current).next };
        let string = current.cast::<ObjString>();
        // SAFETY: Every object in the list is an ObjString allocated by the
        // InternPool through `alloc`.
        let size = unsafe { ObjString::alloc_size((*string).byte_len as usize) };
        // SAFETY: `string` was allocated with `size` bytes by `alloc`.
        unsafe { alloc.free_bytes(string.cast::<u8>(), size) };
        current = next;
    }
}

#[test]
fn dual_tier_strings_intern_short_strings_and_lazily_hash_long_strings() {
    assert_eq!(size_of::<ObjString>(), 24);

    let mut alloc = GcAllocator::new();
    let mut all_objects: *mut GcHeader = core::ptr::null_mut();
    let mut pool = InternPool::new(0x1234_5678);

    let short_a = pool
        .new_string(&mut alloc, &mut all_objects, 0, b"hello elara")
        .expect("first short string");
    let short_b = pool
        .new_string(&mut alloc, &mut all_objects, 0, b"hello elara")
        .expect("second short string");
    assert_eq!(short_a.as_ptr(), short_b.as_ptr());
    assert_eq!(pool.count(), 1);
    assert_eq!(pool.capacity(), 64);
    assert_eq!(pool.lookup(b"hello elara"), Some(short_a));
    assert_eq!(pool.lookup(b"missing"), None);
    assert_eq!(all_objects, short_a.as_ptr().cast::<GcHeader>());

    // SAFETY: `short_a` points to a live interned ObjString.
    unsafe {
        let string = short_a.as_ref();
        assert!(string.is_interned());
        assert!(string.has_hash());
        assert_ne!(string.header.aux_hash, 0);
        assert_eq!(string.reserved, 0x1234_5678);
        assert_eq!(string.as_str(), "hello elara");
    }

    let ch_zero = pool
        .index_byte(
            &mut alloc,
            &mut all_objects,
            0,
            unsafe { short_a.as_ref() },
            0,
        )
        .expect("byte 0");
    let ch_last = pool
        .index_byte(
            &mut alloc,
            &mut all_objects,
            0,
            unsafe { short_a.as_ref() },
            -1,
        )
        .expect("byte -1");
    let ch_oob = pool
        .index_byte(
            &mut alloc,
            &mut all_objects,
            0,
            unsafe { short_a.as_ref() },
            99,
        )
        .expect("byte 99");
    assert!(ch_oob.is_nil());
    // SAFETY: The returned byte strings are live interned ObjStrings.
    unsafe {
        assert_eq!((*ch_zero.as_obj().cast::<ObjString>()).as_str(), "h");
        assert_eq!((*ch_last.as_obj().cast::<ObjString>()).as_str(), "a");
    }
    assert_eq!(pool.count(), 3);

    let long_bytes = vec![b'x'; ELARA_SHORT_STR_MAX + 32];
    let long_a = pool
        .new_string(&mut alloc, &mut all_objects, 0, &long_bytes)
        .expect("long string 1");
    let long_b = pool
        .new_string(&mut alloc, &mut all_objects, 0, &long_bytes)
        .expect("long string 2");
    assert_ne!(long_a.as_ptr(), long_b.as_ptr());
    assert_eq!(pool.count(), 3);
    assert_eq!(pool.lookup(&long_bytes), None);

    // SAFETY: Both long strings are live non-interned ObjString objects.
    unsafe {
        for string in [long_a.as_ref(), long_b.as_ref()] {
            assert!(!string.is_interned());
            assert!(!string.has_hash());
            assert_eq!(string.header.aux_hash, 0);
            assert_eq!(string.header.flags, 0);
        }
    }

    let value_a = Value::from_obj(long_a.cast::<GcHeader>(), ObjType::String);
    let value_b = Value::from_obj(long_b.cast::<GcHeader>(), ObjType::String);
    assert!(value_a.val_equal(value_b));
    assert_eq!(value_a.val_hash(), value_b.val_hash());

    // SAFETY: Equality/hash computed and cached the hashes on both live strings.
    unsafe {
        assert!(long_a.as_ref().has_hash());
        assert!(long_b.as_ref().has_hash());
        assert_ne!(long_a.as_ref().header.aux_hash, 0);
        assert_ne!(long_b.as_ref().header.aux_hash, 0);
        let cached = long_a.as_ref().header.aux_hash;
        assert_eq!((*long_a.as_ptr()).ensure_hash(), cached);
    }

    let const_a = pool
        .intern_always(&mut alloc, &mut all_objects, 0, &long_bytes)
        .expect("constant long 1");
    let const_b = pool
        .intern_always(&mut alloc, &mut all_objects, 0, &long_bytes)
        .expect("constant long 2");
    assert_eq!(const_a.as_ptr(), const_b.as_ptr());
    assert_eq!(pool.count(), 4);
    assert_eq!(pool.lookup(&long_bytes), Some(const_a));
    // SAFETY: `const_a` is a live eagerly hashed interned ObjString.
    unsafe {
        assert!(const_a.as_ref().is_interned());
        assert!(const_a.as_ref().has_hash());
        assert_ne!(const_a.as_ref().header.aux_hash, 0);
    }
    assert!(value_a.val_equal(Value::from_obj(const_a.cast::<GcHeader>(), ObjType::String)));

    // SAFETY: All allocated strings are live nodes on `all_objects`.
    unsafe { free_objects(&mut alloc, all_objects) };
    pool.clear_buckets(&mut alloc);
    assert_eq!(alloc.bytes_allocated, 0);

    let mut resize_alloc = GcAllocator::new();
    let mut resize_objects: *mut GcHeader = core::ptr::null_mut();
    let mut resize_pool = InternPool::new(1);
    for index in 0..49 {
        let text = format!("s{index:02}");
        resize_pool
            .intern_always(&mut resize_alloc, &mut resize_objects, 0, text.as_bytes())
            .expect("resize pool entry");
    }
    assert_eq!(resize_pool.count(), 49);
    assert_eq!(resize_pool.capacity(), 128);
    // SAFETY: All strings are live nodes on `resize_objects`.
    unsafe { free_objects(&mut resize_alloc, resize_objects) };
    resize_pool.clear_buckets(&mut resize_alloc);
    assert_eq!(resize_alloc.bytes_allocated, 0);

    let mut limited = GcAllocator::new();
    limited.mem_limit_bytes = 32;
    assert!(limited.alloc_bytes(64).is_none());
}
