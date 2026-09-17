pub mod alloc;

pub use alloc::{ElaraAllocFn, GcAllocator, default_alloc_fn};

pub const GC_FIXED: u8 = 4;
