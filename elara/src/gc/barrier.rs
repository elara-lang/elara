use crate::gc::{GC_BLACK, GC_GRAY, GC_WHITE0, GC_WHITE1};
use crate::value::{GcHeader, Value};

/// # Safety
/// `parent` must be null or point to a live GC object.
pub unsafe fn gc_barrier_forward(parent: *mut GcHeader, child: Value) {
    if parent.is_null() || !child.is_obj() {
        return;
    }
    // SAFETY: `parent` and the child header are live GC objects when non-null.
    unsafe {
        if (*parent).gc_color != GC_BLACK {
            return;
        }
        let child_header = child.as_obj();
        let color = (*child_header).gc_color;
        if color == GC_WHITE0 || color == GC_WHITE1 {
            (*child_header).gc_color = GC_GRAY;
        }
    }
}

/// # Safety
/// `object` must be null or point to a live GC object.
pub unsafe fn gc_barrier_back_val(object: *mut GcHeader, child: Value) {
    if object.is_null() || !child.is_obj() {
        return;
    }
    // SAFETY: `object` and the child header are live GC objects when non-null.
    unsafe {
        if (*object).gc_color != GC_BLACK {
            return;
        }
        let child_header = child.as_obj();
        let color = (*child_header).gc_color;
        if color == GC_WHITE0 || color == GC_WHITE1 {
            (*object).gc_color = GC_GRAY;
        }
    }
}
