use core::fmt;

use crate::status::ElaraStatus;
use crate::value::Value;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct CellId(usize);

#[derive(Debug, Clone, PartialEq)]
struct Cell {
    value: Value,
    mutable: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ClosureError {
    pub status: ElaraStatus,
    pub message: String,
}

impl ClosureError {
    fn runtime(message: impl Into<String>) -> Self {
        Self {
            status: ElaraStatus::ErrRuntime,
            message: message.into(),
        }
    }
}

impl fmt::Display for ClosureError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(&self.message)
    }
}

impl std::error::Error for ClosureError {}

#[derive(Debug, Default)]
pub struct CellStore {
    cells: Vec<Cell>,
}

impl CellStore {
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    pub fn create_cell(&mut self, value: Value, mutable: bool) -> CellId {
        let id = CellId(self.cells.len());
        self.cells.push(Cell { value, mutable });
        id
    }

    #[must_use]
    pub fn read(&self, cell: CellId) -> Option<Value> {
        self.cells.get(cell.0).map(|cell| cell.value)
    }

    pub fn write(&mut self, cell: CellId, value: Value) -> Result<(), ClosureError> {
        let Some(target) = self.cells.get_mut(cell.0) else {
            return Err(ClosureError::runtime("Unknown capture cell"));
        };
        if !target.mutable {
            return Err(ClosureError::runtime("Cannot assign to immutable binding"));
        }
        target.value = value;
        Ok(())
    }

    #[must_use]
    pub fn is_mutable(&self, cell: CellId) -> Option<bool> {
        self.cells.get(cell.0).map(|cell| cell.mutable)
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct ClosureCapture {
    pub name: String,
    pub cell: CellId,
    pub mutable: bool,
}

impl ClosureCapture {
    #[must_use]
    pub fn new(name: impl Into<String>, cell: CellId, mutable: bool) -> Self {
        Self {
            name: name.into(),
            cell,
            mutable,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Default)]
pub struct ClosureValue {
    pub name: String,
    pub captures: Vec<ClosureCapture>,
}

impl ClosureValue {
    #[must_use]
    pub fn new(name: impl Into<String>, captures: Vec<ClosureCapture>) -> Self {
        Self {
            name: name.into(),
            captures,
        }
    }

    #[must_use]
    pub fn capture(&self, name: &str) -> Option<&ClosureCapture> {
        self.captures.iter().find(|capture| capture.name == name)
    }

    #[must_use]
    pub fn read_captured(&self, store: &CellStore, name: &str) -> Option<Value> {
        let capture = self.capture(name)?;
        store.read(capture.cell)
    }

    pub fn write_captured(
        &self,
        store: &mut CellStore,
        name: &str,
        value: Value,
    ) -> Result<(), ClosureError> {
        let Some(capture) = self.capture(name) else {
            return Err(ClosureError::runtime("Unknown capture cell"));
        };
        if !capture.mutable {
            return Err(ClosureError::runtime("Cannot assign to immutable binding"));
        }
        store.write(capture.cell, value)
    }
}
