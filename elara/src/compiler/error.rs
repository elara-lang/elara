use core::fmt;

use crate::ast::Span;
use crate::status::ElaraStatus;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CompileError {
    pub status: ElaraStatus,
    pub message: String,
    pub line: u32,
    pub column: u32,
}

impl CompileError {
    pub(crate) fn syntax(message: impl Into<String>, span: Span) -> Self {
        Self {
            status: ElaraStatus::ErrSyntax,
            message: message.into(),
            line: span.line,
            column: span.column,
        }
    }
}

impl fmt::Display for CompileError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(&self.message)
    }
}

impl std::error::Error for CompileError {}
