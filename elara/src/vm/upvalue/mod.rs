use crate::value::{GcHeader, Value};

#[repr(C, align(8))]
pub struct ObjUpvalue {
    pub header: GcHeader,
    pub location: *mut Value,
    pub closed: Value,
    pub next_open: *mut ObjUpvalue,
    pub stack_idx: u32,
    pub reserved: u32,
}

impl ObjUpvalue {
    pub const CLOSED_STACK_IDX: u32 = u32::MAX;
}
