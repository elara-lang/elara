use crate::ast::{LoopStmt, Span, WhileStmt};

use super::if_expr::truthiness_of;
use super::{
    CompileError, CompiledLoop, CompiledLoopControl, CompiledLoopKind, Compiler, LoopControlKind,
};

impl Compiler {
    pub(super) fn analyze_while(&mut self, while_stmt: &WhileStmt) -> Result<(), CompileError> {
        self.analyze_expr(&while_stmt.condition)?;
        let condition = self.compile_expr_info(&while_stmt.condition)?;
        let truthiness = truthiness_of(&condition.kind);
        let _ = self.enter_loop(
            CompiledLoopKind::While {
                condition,
                truthiness,
            },
            while_stmt.span,
        );
        let result = self.analyze_block(&while_stmt.body);
        self.loop_stack.pop();
        result
    }

    pub(super) fn analyze_loop(&mut self, loop_stmt: &LoopStmt) -> Result<(), CompileError> {
        let _ = self.enter_loop(CompiledLoopKind::Loop, loop_stmt.span);
        let result = self.analyze_block(&loop_stmt.body);
        self.loop_stack.pop();
        result
    }

    pub(super) fn analyze_break(&mut self, span: Span) -> Result<(), CompileError> {
        self.record_loop_transfer(LoopControlKind::Break, span, "break outside loop")
    }

    pub(super) fn analyze_continue(&mut self, span: Span) -> Result<(), CompileError> {
        self.record_loop_transfer(LoopControlKind::Continue, span, "continue outside loop")
    }

    fn enter_loop(&mut self, kind: CompiledLoopKind, span: Span) -> u32 {
        let id = self.next_loop_id;
        self.next_loop_id += 1;
        let parent = self.loop_stack.last().copied();
        self.record_loop(CompiledLoop {
            id,
            parent,
            kind,
            span,
        });
        self.loop_stack.push(id);
        id
    }

    fn record_loop_transfer(
        &mut self,
        kind: LoopControlKind,
        span: Span,
        outside_message: &str,
    ) -> Result<(), CompileError> {
        let Some(target_loop) = self.loop_stack.last().copied() else {
            return Err(CompileError::syntax(outside_message, span));
        };
        self.record_loop_control(CompiledLoopControl {
            kind,
            target_loop,
            span,
        });
        Ok(())
    }
}
