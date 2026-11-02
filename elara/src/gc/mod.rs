pub mod alloc;
pub mod barrier;

pub use alloc::{ElaraAllocFn, GcAllocator, default_alloc_fn};
pub use barrier::{gc_barrier_back_val, gc_barrier_forward};

pub const GC_WHITE0: u8 = 0;
pub const GC_WHITE1: u8 = 1;
pub const GC_GRAY: u8 = 2;
pub const GC_BLACK: u8 = 3;
pub const GC_FIXED: u8 = 4;
