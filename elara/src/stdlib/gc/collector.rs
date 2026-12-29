use core::ptr::null_mut;

use crate::gc::{GC_BLACK, GC_FIXED, GC_GRAY};
use crate::value::{ObjType, Value};

use super::mark::{mark_children, mark_header, mark_value, object_work};
use super::sweep::{free_object, is_sweepable};
use super::{GcContext, GcError, GcPhase};

impl GcContext<'_> {
    pub fn free_all_gc_objects(&mut self) {
        self.gray.clear();
        self.gray_again.clear();
        self.weak_tables.clear();
        self.sweep_current = null_mut();
        self.sweep_prev = null_mut();
        self.phase = GcPhase::Pause;
        let mut current = *self.all_objects;
        while !current.is_null() {
            // SAFETY: `current` is a live object on the object list.
            let next = unsafe { (*current).next };
            *self.all_objects = next;
            free_object(self, current);
            current = next;
        }
    }

    pub(super) fn collect_all(&mut self) -> Result<(), GcError> {
        self.begin_cycle();
        while !self.gray.is_empty() {
            self.propagate_one();
        }
        self.finish_atomic();
        while !self.sweep_current.is_null() {
            self.sweep_one();
        }
        self.phase = GcPhase::Pause;
        self.update_threshold();
        Ok(())
    }

    pub(super) fn advance_one(&mut self) -> Result<(), GcError> {
        match self.phase {
            GcPhase::Pause => {
                self.begin_cycle();
            }
            GcPhase::Propagate => {
                self.propagate_one();
            }
            GcPhase::Atomic => {
                self.finish_atomic();
            }
            GcPhase::Sweep => {
                self.sweep_one();
            }
        }
        Ok(())
    }

    fn begin_cycle(&mut self) {
        // Every object on the list has an initialized GcHeader.
        let mut current = *self.all_objects;
        while !current.is_null() {
            // SAFETY: `current` is a live object on the list.
            unsafe {
                if (*current).gc_color != GC_FIXED {
                    (*current).gc_color = self.current_white;
                }
                current = (*current).next;
            }
        }
        self.gray.clear();
        self.gray_again.clear();
        self.weak_tables.clear();
        let roots: Vec<Value> = [
            &self.roots,
            &self.fiber_roots,
            &self.module_roots,
            &self.error_roots,
            &self.type_roots,
            &self.compiler_roots,
            &self.host_roots,
        ]
        .into_iter()
        .flat_map(|group| group.iter().copied())
        .collect();
        for value in roots {
            mark_value(value, &mut self.gray);
        }
        self.sweep_current = null_mut();
        self.sweep_prev = null_mut();
        self.phase = GcPhase::Propagate;
    }

    fn propagate_one(&mut self) {
        let Some(header) = self.gray.pop() else {
            self.phase = GcPhase::Atomic;
            return;
        };
        self.work_units = self.work_units.saturating_add(object_work(header));
        // SAFETY: Gray entries are live objects from the object list.
        unsafe {
            if (*header).gc_color == GC_GRAY {
                (*header).gc_color = GC_BLACK;
            }
        }
        mark_children(header, &mut self.gray, &mut self.weak_tables);
        if self.gray.is_empty() {
            self.phase = GcPhase::Atomic;
        }
    }

    fn finish_atomic(&mut self) {
        loop {
            let fibers: Vec<*mut crate::value::GcHeader> = self
                .fiber_roots
                .iter()
                .filter_map(|value| {
                    if value.is_obj_type(ObjType::Fiber) {
                        Some(value.as_obj())
                    } else {
                        None
                    }
                })
                .collect();
            for fiber in fibers {
                // SAFETY: Fiber root pointers are live GC objects.
                unsafe {
                    if (*fiber).gc_color == GC_BLACK {
                        mark_children(fiber, &mut self.gray, &mut self.weak_tables);
                    }
                }
            }
            for header in self.gray_again.drain(..) {
                mark_header(header, &mut self.gray);
            }
            if self.gray.is_empty() && self.gray_again.is_empty() {
                let mut barrier_gray = null_mut();
                let mut current = *self.all_objects;
                while !current.is_null() {
                    // SAFETY: `current` is a live object on the object list.
                    unsafe {
                        if (*current).gc_color == GC_GRAY {
                            barrier_gray = current;
                            break;
                        }
                        current = (*current).next;
                    }
                }
                if barrier_gray.is_null() {
                    break;
                }
                self.gray.push(barrier_gray);
            }
            while let Some(header) = self.gray.pop() {
                // SAFETY: Gray entries are live objects from the object list.
                unsafe {
                    if (*header).gc_color == GC_GRAY {
                        (*header).gc_color = GC_BLACK;
                    }
                }
                mark_children(header, &mut self.gray, &mut self.weak_tables);
            }
        }

        let white = self.current_white;
        while let Some(table) = self.weak_tables.pop() {
            if !table.is_null() {
                crate::value::table::evict_weak_entries(table, white);
            }
        }
        self.current_white ^= 1;
        self.sweep_current = *self.all_objects;
        self.sweep_prev = null_mut();
        self.phase = if self.sweep_current.is_null() {
            self.update_threshold();
            GcPhase::Pause
        } else {
            GcPhase::Sweep
        };
    }

    fn update_threshold(&mut self) {
        self.gc_threshold = (self.alloc.bytes_allocated / 100) * self.pause_multiplier as usize;
    }

    fn sweep_one(&mut self) {
        let current = self.sweep_current;
        if current.is_null() {
            self.phase = GcPhase::Pause;
            return;
        }
        // SAFETY: `current` is a live object on the object list.
        let (next, color, object_type) =
            unsafe { ((*current).next, (*current).gc_color, (*current).obj_type) };
        let other_white = self.current_white ^ 1;
        let should_free = color == other_white && color != GC_FIXED && is_sweepable(object_type);
        if should_free {
            if self.sweep_prev.is_null() {
                *self.all_objects = next;
            } else {
                // SAFETY: `sweep_prev` is the previous live object on the list.
                unsafe { (*self.sweep_prev).next = next };
            }
            free_object(self, current);
        } else {
            // SAFETY: `current` is a live object on the object list.
            unsafe {
                if (*current).gc_color != GC_FIXED {
                    (*current).gc_color = self.current_white;
                }
            }
            self.sweep_prev = current;
        }
        self.sweep_current = next;
        if next.is_null() {
            self.update_threshold();
            self.phase = GcPhase::Pause;
        }
    }
}
