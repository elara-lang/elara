use core::mem::size_of;
use core::ptr::NonNull;

use crate::gc::GcAllocator;
use crate::value::nan::{GcHeader, ObjType, Value};

use super::{ELARA_SHORT_STR_MAX, ObjString, STR_FLAG_HAS_HASH, STR_FLAG_INTERNED, fnv1a_hash};

pub struct InternPool {
    buckets: *mut *mut ObjString,
    capacity: usize,
    count: usize,
    hash_seed: u32,
}

impl Default for InternPool {
    fn default() -> Self {
        Self::new(0)
    }
}

impl InternPool {
    #[must_use]
    pub const fn new(hash_seed: u32) -> Self {
        Self {
            buckets: core::ptr::null_mut(),
            capacity: 0,
            count: 0,
            hash_seed,
        }
    }

    #[must_use]
    pub const fn count(&self) -> usize {
        self.count
    }

    #[must_use]
    pub const fn capacity(&self) -> usize {
        self.capacity
    }

    #[must_use]
    pub fn lookup(&self, bytes: &[u8]) -> Option<NonNull<ObjString>> {
        if self.capacity == 0 {
            return None;
        }
        let hash = fnv1a_hash(bytes, self.hash_seed);
        self.find_existing(bytes, hash)
    }

    pub fn new_string(
        &mut self,
        alloc: &mut GcAllocator,
        all_objects: &mut *mut GcHeader,
        gc_color: u8,
        bytes: &[u8],
    ) -> Option<NonNull<ObjString>> {
        if bytes.len() <= ELARA_SHORT_STR_MAX {
            self.intern_always(alloc, all_objects, gc_color, bytes)
        } else {
            let ptr = allocate_raw_string(alloc, gc_color, 0, 0, self.hash_seed, bytes)?;
            link_object(all_objects, ptr);
            Some(ptr)
        }
    }

    pub fn intern_always(
        &mut self,
        alloc: &mut GcAllocator,
        all_objects: &mut *mut GcHeader,
        gc_color: u8,
        bytes: &[u8],
    ) -> Option<NonNull<ObjString>> {
        let hash = fnv1a_hash(bytes, self.hash_seed);
        if self.capacity > 0
            && let Some(existing) = self.find_existing(bytes, hash)
        {
            return Some(existing);
        }

        if self.capacity == 0 || (self.count + 1) * 4 > self.capacity * 3 {
            let next_capacity = if self.capacity == 0 {
                64
            } else {
                self.capacity * 2
            };
            self.resize(alloc, next_capacity)?;
        }

        let flags = STR_FLAG_INTERNED | STR_FLAG_HAS_HASH;
        let ptr = allocate_raw_string(alloc, gc_color, flags, hash, self.hash_seed, bytes)?;
        link_object(all_objects, ptr);
        self.insert_unique(ptr.as_ptr(), hash);
        self.count += 1;
        Some(ptr)
    }

    pub fn index_byte(
        &mut self,
        alloc: &mut GcAllocator,
        all_objects: &mut *mut GcHeader,
        gc_color: u8,
        string: &ObjString,
        index: i64,
    ) -> Option<Value> {
        let len = i64::from(string.byte_len);
        let normalized = if index < 0 { len + index } else { index };
        if normalized < 0 || normalized >= len {
            return Some(Value::NIL);
        }
        let byte = string.as_bytes()[normalized as usize];
        let ch = self.intern_always(alloc, all_objects, gc_color, &[byte])?;
        Some(Value::from_obj(ch.cast::<GcHeader>(), ObjType::String))
    }

    /// # Safety
    ///
    /// `index` must be less than `capacity()`.
    #[must_use]
    pub unsafe fn bucket(&self, index: usize) -> *mut ObjString {
        debug_assert!(index < self.capacity);
        // SAFETY: Caller guarantees `index < capacity`.
        unsafe { *self.buckets.add(index) }
    }

    /// # Safety
    ///
    /// `index` must be less than `capacity()` and its string must already be freed.
    pub unsafe fn clear_bucket(&mut self, index: usize) {
        debug_assert!(index < self.capacity);
        // SAFETY: Caller guarantees `index < capacity` and the bucket is
        // being cleared after its string was freed by the collector.
        unsafe {
            if !(*self.buckets.add(index)).is_null() {
                *self.buckets.add(index) = core::ptr::null_mut();
                self.count = self.count.saturating_sub(1);
            }
        }
    }

    /// # Safety
    ///
    /// `string` must be a live interned string allocated by this pool.
    pub unsafe fn remove_string(&mut self, string: *mut ObjString) {
        if self.buckets.is_null() || self.capacity == 0 {
            return;
        }
        let mut found = false;
        for index in 0..self.capacity {
            // SAFETY: `index < capacity` within the bucket array.
            let entry = unsafe { *self.buckets.add(index) };
            if entry == string {
                found = true;
                break;
            }
        }
        if !found {
            return;
        }
        let mut live = Vec::with_capacity(self.count.saturating_sub(1));
        for index in 0..self.capacity {
            // SAFETY: `index < capacity` within the bucket array.
            let entry = unsafe { *self.buckets.add(index) };
            if !entry.is_null() && entry != string {
                live.push(entry);
            }
        }
        // SAFETY: The bucket array owns `capacity` pointer slots.
        unsafe { core::ptr::write_bytes(self.buckets, 0, self.capacity) };
        self.count = 0;
        for entry in live {
            // SAFETY: `entry` is a live interned string with cached hash.
            let hash = unsafe { (*entry).header.aux_hash };
            self.insert_unique(entry, hash);
            self.count += 1;
        }
    }

    pub fn clear_buckets(&mut self, alloc: &mut GcAllocator) {
        if !self.buckets.is_null() && self.capacity > 0 {
            let bytes = self.capacity * size_of::<*mut ObjString>();
            // SAFETY: `buckets` was allocated with `bytes` by this allocator.
            unsafe { alloc.free_bytes(self.buckets.cast::<u8>(), bytes) };
        }
        self.buckets = core::ptr::null_mut();
        self.capacity = 0;
        self.count = 0;
    }

    pub fn free_all(&mut self, alloc: &mut GcAllocator) {
        if self.buckets.is_null() || self.capacity == 0 {
            return;
        }
        for index in 0..self.capacity {
            // SAFETY: `index < self.capacity` within the bucket array.
            let string = unsafe { *self.buckets.add(index) };
            if !string.is_null() {
                // SAFETY: Non-null interned bucket entries reference strings
                // allocated by `allocate_raw_string` through `alloc`.
                let total = unsafe { ObjString::alloc_size((*string).byte_len as usize) };
                // SAFETY: `string` was allocated with `total` bytes by `alloc`.
                unsafe { alloc.free_bytes(string.cast::<u8>(), total) };
            }
        }
        self.clear_buckets(alloc);
    }

    fn find_existing(&self, bytes: &[u8], hash: u32) -> Option<NonNull<ObjString>> {
        let mask = self.capacity - 1;
        let mut index = (hash as usize) & mask;
        for _ in 0..self.capacity {
            // SAFETY: `index <= mask < self.capacity`.
            let entry = unsafe { *self.buckets.add(index) };
            if entry.is_null() {
                return None;
            }
            // SAFETY: A non-null bucket holds a live interned ObjString with
            // its cached hash already populated.
            unsafe {
                if (*entry).header.aux_hash == hash
                    && (*entry).byte_len as usize == bytes.len()
                    && (*entry).as_bytes() == bytes
                {
                    return NonNull::new(entry);
                }
            }
            index = (index + 1) & mask;
        }
        None
    }

    fn insert_unique(&mut self, mut string_ptr: *mut ObjString, hash: u32) {
        let mask = self.capacity - 1;
        let mut index = (hash as usize) & mask;
        let mut psl = 0usize;

        loop {
            // SAFETY: `index < self.capacity`.
            let slot = unsafe { self.buckets.add(index) };
            // SAFETY: `slot` lies within the initialized bucket array.
            let current = unsafe { *slot };
            if current.is_null() {
                // SAFETY: Empty slot accepts the string pointer.
                unsafe { *slot = string_ptr };
                return;
            }
            // SAFETY: A non-null bucket holds a live interned ObjString.
            let current_hash = unsafe { (*current).header.aux_hash };
            let current_home = (current_hash as usize) & mask;
            let current_psl = index.wrapping_sub(current_home) & mask;
            if psl > current_psl {
                // SAFETY: Robin Hood swap with a valid bucket slot.
                unsafe { *slot = string_ptr };
                string_ptr = current;
                psl = current_psl;
            }
            index = (index + 1) & mask;
            psl += 1;
        }
    }

    fn resize(&mut self, alloc: &mut GcAllocator, new_capacity: usize) -> Option<()> {
        debug_assert!(new_capacity.is_power_of_two());
        let new_bytes = new_capacity.checked_mul(size_of::<*mut ObjString>())?;
        let raw = alloc.alloc_bytes(new_bytes)?;
        let new_buckets = raw.as_ptr().cast::<*mut ObjString>();
        // SAFETY: The bucket array has space for `new_capacity` pointer slots.
        unsafe { core::ptr::write_bytes(new_buckets, 0, new_capacity) };

        let old_buckets = self.buckets;
        let old_capacity = self.capacity;
        self.buckets = new_buckets;
        self.capacity = new_capacity;

        if !old_buckets.is_null() && old_capacity > 0 {
            for index in 0..old_capacity {
                // SAFETY: `index < old_capacity` within the old bucket array.
                let string = unsafe { *old_buckets.add(index) };
                if !string.is_null() {
                    // SAFETY: Interned strings always have a cached hash.
                    let hash = unsafe { (*string).header.aux_hash };
                    self.insert_unique(string, hash);
                }
            }
            let old_bytes = old_capacity * size_of::<*mut ObjString>();
            // SAFETY: `old_buckets` was allocated with `old_bytes` by `alloc`.
            unsafe { alloc.free_bytes(old_buckets.cast::<u8>(), old_bytes) };
        }
        Some(())
    }
}

fn link_object(all_objects: &mut *mut GcHeader, string: NonNull<ObjString>) {
    // SAFETY: `string` is a freshly allocated ObjString that is not yet linked.
    unsafe {
        (*string.as_ptr()).header.next = *all_objects;
        *all_objects = string.as_ptr().cast::<GcHeader>();
    }
}

fn allocate_raw_string(
    alloc: &mut GcAllocator,
    gc_color: u8,
    flags: u8,
    aux_hash: u32,
    hash_seed: u32,
    bytes: &[u8],
) -> Option<NonNull<ObjString>> {
    let byte_len = u32::try_from(bytes.len()).ok()?;
    let total_size = ObjString::alloc_size(bytes.len());
    let raw = alloc.alloc_bytes(total_size)?;
    let string_ptr = raw.as_ptr().cast::<ObjString>();

    // SAFETY: `raw` is an 8-byte aligned allocation of `total_size` bytes,
    // large enough for the ObjString head, payload bytes, and trailing NUL.
    unsafe {
        let mut header = GcHeader::new(ObjType::String, gc_color);
        header.flags = flags;
        header.aux_hash = aux_hash;
        string_ptr.write(ObjString {
            header,
            byte_len,
            reserved: hash_seed,
        });
        let payload = string_ptr.add(1).cast::<u8>();
        if !bytes.is_empty() {
            core::ptr::copy_nonoverlapping(bytes.as_ptr(), payload, bytes.len());
        }
        *payload.add(bytes.len()) = 0;
    }

    NonNull::new(string_ptr)
}
