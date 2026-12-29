use crate::value::{MetamethodError, MetamethodInvoker, Value, close_value};

#[derive(Debug, Clone, PartialEq)]
pub enum DeferEntry {
    Block(Value),
    Close(Value),
}

#[derive(Debug, Default)]
pub struct DeferStack {
    entries: Vec<DeferEntry>,
}

impl DeferStack {
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    pub fn push_block(&mut self, closure: Value) {
        self.entries.push(DeferEntry::Block(closure));
    }

    pub fn push_close(&mut self, value: Value) {
        self.entries.push(DeferEntry::Close(value));
    }

    #[must_use]
    pub fn len(&self) -> usize {
        self.entries.len()
    }

    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    pub fn drain(
        &mut self,
        err: Value,
        invoke: &mut MetamethodInvoker<'_>,
    ) -> Result<(), MetamethodError> {
        while let Some(entry) = self.entries.pop() {
            match entry {
                DeferEntry::Block(closure) => {
                    let _ = invoke(closure, &[])?;
                }
                DeferEntry::Close(value) => close_value(value, err, invoke)?,
            }
        }
        Ok(())
    }
}
