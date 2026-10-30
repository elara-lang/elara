use core::ptr::null_mut;

use crate::gc::{GC_BLACK, GC_FIXED, GC_GRAY, GC_WHITE0};
use crate::value::Value;

use super::mark::{mark_children, mark_value, object_work};
use super::sweep::{free_object, is_sweepable};
use super::{GcContext, GcError, GcPhase};

impl GcContext<'_> {
    pub(super) fn collect_all(&mut self) -> Result<(), GcError> {
        self.begin_cycle();
        while !self.gray.is_empty() {
            self.propagate_one();
        }
        self.phase = GcPhase::Sweep;
        self.sweep_current = *self.all_objects;
        self.sweep_prev = null_mut();
        while !self.sweep_current.is_null() {
            self.sweep_one();
        }
        self.phase = GcPhase::Pause;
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
                self.sweep_current = *self.all_objects;
                self.sweep_prev = null_mut();
                self.phase = GcPhase::Sweep;
                if self.sweep_current.is_null() {
                    self.phase = GcPhase::Pause;
                }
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
                    (*current).gc_color = GC_WHITE0;
                }
                current = (*current).next;
            }
        }
        self.gray.clear();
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
        mark_children(header, &mut self.gray);
        if self.gray.is_empty() {
            self.phase = GcPhase::Atomic;
        }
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
        let should_free = color == GC_WHITE0 && color != GC_FIXED && is_sweepable(object_type);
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
            unsafe { (*current).gc_color = GC_WHITE0 };
            self.sweep_prev = current;
        }
        self.sweep_current = next;
        if next.is_null() {
            self.phase = GcPhase::Pause;
        }
    }
}
