use core::ptr::{NonNull, null_mut};

use elara::gc::{GC_FIXED, GcAllocator};
use elara::status::ElaraStatus;
use elara::value::{GcHeader, InternPool, ObjString, ObjType, Value};
use elara::vm::{ELARA_MAX_TRACE_FRAMES, ErrorFrame, ErrorState, TraceEntry};

fn trace_name(entry: &TraceEntry) -> &[u8] {
    // SAFETY: `fn_name` points to static or interned bytes for `fn_name_len`
    // bytes while the owning name storage is alive.
    unsafe { core::slice::from_raw_parts(entry.fn_name, entry.fn_name_len as usize) }
}

pub fn stack_trace_captures_lines_functions_native_frames_and_omitted_tail_calls() {
    let mut alloc = GcAllocator::new();
    let mut all_objects: *mut GcHeader = null_mut();
    let mut pool = InternPool::new(1);
    let main_source = pool
        .new_string(&mut alloc, &mut all_objects, 0, b"main.ela")
        .expect("main source");
    let lib_source = pool
        .new_string(&mut alloc, &mut all_objects, 0, b"lib.ela")
        .expect("lib source");
    let mut state = ErrorState::new(&mut alloc, &mut all_objects, &mut pool).expect("error state");

    let oom_ptr = state.oom_string();
    assert_eq!(oom_ptr, state.oom_string());
    // SAFETY: `oom_ptr` points to the live interned ObjString allocated by
    // ErrorState::new.
    let oom = unsafe { &*oom_ptr };
    assert_eq!(oom.as_bytes(), b"Out of memory");
    assert_eq!(oom.header.gc_color, GC_FIXED);
    assert!(oom.is_interned());
    assert_eq!(state.last_status(), ElaraStatus::Ok);
    assert_eq!(state.last_message(), Value::NIL);
    assert_eq!(state.last_error(), null_mut());
    assert_eq!(state.trace_count(), 0);

    let frames = [
        ErrorFrame::new(main_source.as_ptr(), b"main", 10, 100),
        ErrorFrame::new(lib_source.as_ptr(), b"caller", 7, 42).with_tail_calls(3),
        ErrorFrame::native(null_mut(), b"host_print", 1),
    ];
    state.capture_trace(&frames);
    assert_eq!(state.trace_count(), 3);
    let trace = state.trace();
    assert_eq!(trace.len(), 3);
    assert_eq!(trace_name(&trace[0]), b"host_print");
    assert_eq!(trace[0].is_native, 1);
    assert_eq!(trace[0].line, 0);
    assert_eq!(trace[0].pc, 0);
    assert_eq!(trace[0].omitted_tail_calls, 1);
    assert!(trace[0].source_name.is_null());
    assert_eq!(trace_name(&trace[1]), b"caller");
    assert_eq!(trace[1].source_name, lib_source.as_ptr());
    assert_eq!(trace[1].line, 7);
    assert_eq!(trace[1].pc, 42);
    assert_eq!(trace[1].omitted_tail_calls, 3);
    assert_eq!(trace[1].is_native, 0);
    assert_eq!(trace_name(&trace[2]), b"main");
    assert_eq!(trace[2].source_name, main_source.as_ptr());
    assert_eq!(trace[2].line, 10);
    assert_eq!(trace[2].pc, 100);
    assert_eq!(trace[2].omitted_tail_calls, 0);

    let message_value = Value::from_obj(
        NonNull::new(lib_source.as_ptr().cast::<GcHeader>()).expect("non-null"),
        ObjType::String,
    );
    let one_frame = [ErrorFrame::new(main_source.as_ptr(), b"entry", 1, 0)];
    state.record_error(ElaraStatus::ErrModule, message_value, &one_frame);
    assert_eq!(state.last_status(), ElaraStatus::ErrModule);
    assert_eq!(state.last_message(), message_value);
    assert_eq!(state.last_error(), lib_source.as_ptr());
    assert_eq!(state.trace_count(), 1);
    assert_eq!(trace_name(&state.trace()[0]), b"entry");
    assert!(state.trace_frames[1].fn_name.is_null());

    state.record_oom(&one_frame);
    assert_eq!(state.last_status(), ElaraStatus::ErrOom);
    assert_eq!(state.last_error(), oom_ptr);
    assert_eq!(state.last_message(), state.out_of_memory_value());

    let names: Vec<Vec<u8>> = (0..70)
        .map(|index| format!("frame{index}").into_bytes())
        .collect();
    let frames: Vec<ErrorFrame<'_>> = names
        .iter()
        .enumerate()
        .map(|(index, name)| {
            let source = if index % 2 == 0 {
                main_source.as_ptr()
            } else {
                null_mut()
            };
            ErrorFrame::new(source, name, index as u32 + 1, (index as u32) * 4)
                .with_tail_calls((index % 4) as u8)
        })
        .collect();
    state.capture_trace(&frames);
    assert_eq!(state.trace_count(), ELARA_MAX_TRACE_FRAMES);
    let trace = state.trace();
    assert_eq!(trace.len(), ELARA_MAX_TRACE_FRAMES);
    assert_eq!(trace_name(&trace[0]), b"frame69");
    assert_eq!(trace[0].line, 70);
    assert_eq!(trace[0].pc, 69 * 4);
    assert_eq!(trace[0].omitted_tail_calls, 1);
    assert!(trace[0].source_name.is_null());
    assert_eq!(trace_name(&trace[63]), b"frame6");
    assert_eq!(trace[63].line, 7);
    assert_eq!(trace[63].pc, 24);
    assert_eq!(trace[63].omitted_tail_calls, 2);
    assert_eq!(trace[63].source_name, main_source.as_ptr());

    // SAFETY: Every object on `all_objects` is an ObjString allocated through
    // `alloc` by the interning pool above.
    unsafe {
        let mut current = all_objects;
        while !current.is_null() {
            let next = (*current).next;
            if (*current).obj_type == ObjType::String {
                let string = current.cast::<ObjString>();
                let bytes = ObjString::alloc_size((*string).byte_len as usize);
                alloc.free_bytes(current.cast::<u8>(), bytes);
            }
            current = next;
        }
    }
    pool.clear_buckets(&mut alloc);
    assert_eq!(alloc.bytes_allocated, 0);
}
