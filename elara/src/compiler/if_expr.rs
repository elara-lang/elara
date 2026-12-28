use crate::ast::{ElseBranch, IfExpr};

use super::{
    CompileError, CompiledBranch, CompiledElseBranch, CompiledExprKind, CompiledIf, Compiler,
    Truthiness,
};

impl Compiler {
    pub(super) fn analyze_if_expr(&mut self, if_expr: &IfExpr) -> Result<(), CompileError> {
        let compiled = self.compile_if_expr(if_expr)?;
        self.record_if(compiled);
        Ok(())
    }

    fn compile_if_expr(&mut self, if_expr: &IfExpr) -> Result<CompiledIf, CompileError> {
        self.analyze_expr(&if_expr.condition)?;
        let condition = self.compile_expr_info(&if_expr.condition)?;
        let truthiness = truthiness_of(&condition.kind);
        let then_value = self.analyze_block_value(&if_expr.then_block)?;
        let else_branch = match &if_expr.else_branch {
            Some(branch) => Some(match branch.as_ref() {
                ElseBranch::If(nested) => {
                    CompiledElseBranch::If(Box::new(self.compile_if_expr(nested)?))
                }
                ElseBranch::Block(block) => {
                    let value = self.analyze_block_value(block)?;
                    CompiledElseBranch::Block(CompiledBranch { value })
                }
            }),
            None => None,
        };
        Ok(CompiledIf {
            condition,
            truthiness,
            then_branch: CompiledBranch { value: then_value },
            else_branch,
        })
    }
}

pub(super) fn truthiness_of(kind: &CompiledExprKind) -> Truthiness {
    match kind {
        CompiledExprKind::Literal(value) | CompiledExprKind::Const(value) => {
            if value.is_truthy() {
                Truthiness::AlwaysTruthy
            } else {
                Truthiness::AlwaysFalsy
            }
        }
        _ => Truthiness::Dynamic,
    }
}
