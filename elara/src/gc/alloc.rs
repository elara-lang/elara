use core::ffi::c_void;
use core::ptr::NonNull;
use std::alloc::{Layout, alloc, dealloc, realloc};

pub type ElaraAllocFn = unsafe extern "C" fn(
    ud: *mut c_void,
    ptr: *mut c_void,
    old_size: usize,
    new_size: usize,
) -> *mut c_void;

pub type EmergencyGcFn = unsafe fn(ud: *mut c_void);

/// # Safety
///
/// `ptr` must be null or have been allocated by this allocator with `old_size` bytes.
pub unsafe extern "C" fn default_alloc_fn(
    _ud: *mut c_void,
    ptr: *mut c_void,
    old_size: usize,
    new_size: usize,
) -> *mut c_void {
    const ALIGN: usize = 8;

    if new_size == 0 {
        if !ptr.is_null()
            && old_size > 0
            && let Ok(layout) = Layout::from_size_align(old_size, ALIGN)
        {
            // SAFETY: `ptr` was allocated with `layout` by this allocator.
            unsafe { dealloc(ptr.cast::<u8>(), layout) };
        }
        return core::ptr::null_mut();
    }

    if ptr.is_null() || old_size == 0 {
        let Ok(layout) = Layout::from_size_align(new_size, ALIGN) else {
            return core::ptr::null_mut();
        };
        // SAFETY: `new_size > 0` and `layout` has valid 8-byte alignment.
        return unsafe { alloc(layout).cast::<c_void>() };
    }

    let Ok(old_layout) = Layout::from_size_align(old_size, ALIGN) else {
        return core::ptr::null_mut();
    };
    // SAFETY: `ptr` was allocated with `old_layout` and `new_size > 0`.
    unsafe { realloc(ptr.cast::<u8>(), old_layout, new_size).cast::<c_void>() }
}

#[derive(Debug)]
pub struct GcAllocator {
    pub alloc_fn: ElaraAllocFn,
    pub alloc_ud: *mut c_void,
    pub bytes_allocated: usize,
    pub mem_limit_bytes: usize,
    pub emergency_gc: Option<EmergencyGcFn>,
    pub emergency_gc_ud: *mut c_void,
    pub emergency_active: bool,
}

impl Default for GcAllocator {
    fn default() -> Self {
        Self::new()
    }
}

impl GcAllocator {
    #[must_use]
    pub fn new() -> Self {
        Self {
            alloc_fn: default_alloc_fn,
            alloc_ud: core::ptr::null_mut(),
            bytes_allocated: 0,
            mem_limit_bytes: 0,
            emergency_gc: None,
            emergency_gc_ud: core::ptr::null_mut(),
            emergency_active: false,
        }
    }

    #[must_use]
    pub fn with_custom(
        alloc_fn: ElaraAllocFn,
        alloc_ud: *mut c_void,
        mem_limit_bytes: usize,
    ) -> Self {
        Self {
            alloc_fn,
            alloc_ud,
            bytes_allocated: 0,
            mem_limit_bytes,
            emergency_gc: None,
            emergency_gc_ud: core::ptr::null_mut(),
            emergency_active: false,
        }
    }

    pub fn set_emergency_gc(&mut self, hook: Option<EmergencyGcFn>, ud: *mut c_void) {
        self.emergency_gc = hook;
        self.emergency_gc_ud = ud;
    }

    fn run_emergency_gc(&mut self) {
        let Some(hook) = self.emergency_gc else {
            return;
        };
        if self.emergency_active {
            return;
        }
        self.emergency_active = true;
        // SAFETY: The host hook is called once per allocation retry attempt.
        unsafe { hook(self.emergency_gc_ud) };
        self.emergency_active = false;
    }

    fn alloc_raw(&mut self, size: usize) -> Option<NonNull<u8>> {
        if size == 0 {
            return NonNull::new(core::ptr::dangling_mut::<u8>());
        }
        let next_bytes = self.bytes_allocated.checked_add(size)?;
        if self.mem_limit_bytes > 0 && next_bytes > self.mem_limit_bytes {
            return None;
        }

        // SAFETY: Fresh allocation request (`ptr = null`, `old_size = 0`).
        let raw = unsafe { (self.alloc_fn)(self.alloc_ud, core::ptr::null_mut(), 0, size) };
        let ptr = NonNull::new(raw.cast::<u8>())?;
        debug_assert!(
            (ptr.as_ptr() as usize) & 0x7 == 0,
            "Host allocator must return 8-byte aligned pointers"
        );
        self.bytes_allocated = next_bytes;
        Some(ptr)
    }

    pub fn alloc_bytes(&mut self, size: usize) -> Option<NonNull<u8>> {
        if let Some(ptr) = self.alloc_raw(size) {
            return Some(ptr);
        }
        if self.emergency_gc.is_none() || self.emergency_active {
            return None;
        }
        self.run_emergency_gc();
        self.alloc_raw(size)
    }

    unsafe fn realloc_raw(
        &mut self,
        ptr: *mut u8,
        old_size: usize,
        new_size: usize,
    ) -> Option<NonNull<u8>> {
        if new_size == 0 {
            // SAFETY: Caller guarantees `ptr` was allocated with `old_size`.
            unsafe { self.free_bytes(ptr, old_size) };
            return NonNull::new(core::ptr::dangling_mut::<u8>());
        }
        if ptr.is_null() || old_size == 0 {
            return self.alloc_raw(new_size);
        }

        if new_size > old_size {
            let delta = new_size - old_size;
            let next_bytes = self.bytes_allocated.checked_add(delta)?;
            if self.mem_limit_bytes > 0 && next_bytes > self.mem_limit_bytes {
                return None;
            }
        }

        // SAFETY: Caller guarantees `ptr` was allocated by this allocator with `old_size`.
        let raw =
            unsafe { (self.alloc_fn)(self.alloc_ud, ptr.cast::<c_void>(), old_size, new_size) };
        let new_ptr = NonNull::new(raw.cast::<u8>())?;
        debug_assert!(
            (new_ptr.as_ptr() as usize) & 0x7 == 0,
            "Host allocator must return 8-byte aligned pointers"
        );
        if new_size >= old_size {
            self.bytes_allocated += new_size - old_size;
        } else {
            self.bytes_allocated = self.bytes_allocated.saturating_sub(old_size - new_size);
        }
        Some(new_ptr)
    }

    /// # Safety
    ///
    /// `ptr` must be null or have been allocated by this allocator with `old_size` bytes.
    pub unsafe fn realloc_bytes(
        &mut self,
        ptr: *mut u8,
        old_size: usize,
        new_size: usize,
    ) -> Option<NonNull<u8>> {
        // SAFETY: Caller guarantees `ptr` was allocated with `old_size`.
        if let Some(new_ptr) = unsafe { self.realloc_raw(ptr, old_size, new_size) } {
            return Some(new_ptr);
        }
        if self.emergency_gc.is_none() || self.emergency_active {
            return None;
        }
        self.run_emergency_gc();
        // SAFETY: Caller guarantees `ptr` was allocated with `old_size`.
        unsafe { self.realloc_raw(ptr, old_size, new_size) }
    }

    /// # Safety
    ///
    /// `ptr` must be null or have been allocated by this allocator with `old_size` bytes.
    pub unsafe fn realloc(
        &mut self,
        ptr: *mut u8,
        old_size: usize,
        new_size: usize,
    ) -> Option<NonNull<u8>> {
        // SAFETY: Caller guarantees `ptr` was allocated with `old_size`.
        unsafe { self.realloc_bytes(ptr, old_size, new_size) }
    }

    /// # Safety
    ///
    /// `ptr` must have been allocated by this allocator with `old_size` bytes.
    pub unsafe fn free(&mut self, ptr: *mut u8, old_size: usize) {
        // SAFETY: Caller guarantees `ptr` was allocated with `old_size`.
        unsafe { self.free_bytes(ptr, old_size) };
    }

    /// # Safety
    ///
    /// `ptr` must have been allocated by this allocator with `old_size` bytes.
    pub unsafe fn free_bytes(&mut self, ptr: *mut u8, old_size: usize) {
        if ptr.is_null() || old_size == 0 {
            return;
        }
        // SAFETY: Caller guarantees `ptr` was allocated by this allocator with
        // `old_size` bytes; `new_size = 0` frees the block.
        unsafe {
            (self.alloc_fn)(self.alloc_ud, ptr.cast::<c_void>(), old_size, 0);
        }
        self.bytes_allocated = self.bytes_allocated.saturating_sub(old_size);
    }
}
