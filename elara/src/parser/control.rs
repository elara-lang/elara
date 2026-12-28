use crate::ast::{
    ElseBranch, ForBindings, ForStmt, IfExpr, LoopStmt, MatchArm, MatchArmBody, MatchExpr, Stmt,
    StmtKind, WhileStmt,
};
use crate::lexer::TokenKind;

use super::{ParseError, Parser};

impl<'a> Parser<'a> {
    pub(super) fn parse_if_expr(&mut self) -> Result<IfExpr, ParseError> {
        let start = self.expect(TokenKind::KwIf, "'if'")?;
        let condition = Box::new(self.parse_expression()?);
        self.skip_newlines();
        let then_block = self.parse_block()?;
        let else_branch = if self.eat(TokenKind::KwElse) {
            self.skip_newlines();
            if self.check(TokenKind::KwIf) {
                Some(Box::new(ElseBranch::If(Box::new(self.parse_if_expr()?))))
            } else {
                Some(Box::new(ElseBranch::Block(self.parse_block()?)))
            }
        } else {
            None
        };
        let end = self.previous;
        Ok(IfExpr {
            condition,
            then_block,
            else_branch,
            span: self.span_from_tokens(&start, &end),
        })
    }

    pub(super) fn parse_while_statement(&mut self) -> Result<Stmt, ParseError> {
        let start = self.expect(TokenKind::KwWhile, "'while'")?;
        let condition = Box::new(self.parse_expression()?);
        self.skip_newlines();
        let body = self.parse_block()?;
        let end = self.previous;
        let span = self.span_from_tokens(&start, &end);
        Ok(Stmt {
            kind: StmtKind::While(Box::new(WhileStmt {
                condition,
                body,
                span,
            })),
            span,
        })
    }

    pub(super) fn parse_loop_statement(&mut self) -> Result<Stmt, ParseError> {
        let start = self.expect(TokenKind::KwLoop, "'loop'")?;
        self.skip_newlines();
        let body = self.parse_block()?;
        let end = self.previous;
        let span = self.span_from_tokens(&start, &end);
        Ok(Stmt {
            kind: StmtKind::Loop(Box::new(LoopStmt { body, span })),
            span,
        })
    }

    pub(super) fn parse_for_statement(&mut self) -> Result<Stmt, ParseError> {
        let start = self.expect(TokenKind::KwFor, "'for'")?;
        let bindings_start = self.current;
        let first = self.parse_pattern()?;
        let mut patterns = vec![first];
        if self.eat(TokenKind::Comma) {
            self.skip_newlines();
            patterns.push(self.parse_pattern()?);
        }
        let bindings_end = self.previous;
        let bindings = ForBindings {
            patterns,
            span: self.span_from_tokens(&bindings_start, &bindings_end),
        };
        self.expect(TokenKind::KwIn, "'in'")?;
        let iterable = Box::new(self.parse_for_iterable()?);
        self.skip_newlines();
        let body = self.parse_block()?;
        let end = self.previous;
        let span = self.span_from_tokens(&start, &end);
        Ok(Stmt {
            kind: StmtKind::For(Box::new(ForStmt {
                bindings,
                iterable,
                body,
                span,
            })),
            span,
        })
    }

    pub(super) fn parse_match_expr(&mut self) -> Result<MatchExpr, ParseError> {
        let start = self.expect(TokenKind::KwMatch, "'match'")?;
        let subject = Box::new(self.parse_expression()?);
        self.skip_newlines();
        self.expect(TokenKind::LBrace, "'{'")?;
        self.skip_newlines();

        let mut arms = Vec::new();
        while !self.check(TokenKind::RBrace) {
            if self.check(TokenKind::Eof) {
                return Err(self.syntax_error("'}'"));
            }

            let arm_start = self.current;
            let pattern = self.parse_pattern()?;
            self.skip_newlines();
            let guard = if self.eat(TokenKind::KwIf) {
                self.skip_newlines();
                Some(Box::new(self.parse_expression()?))
            } else {
                None
            };
            self.skip_newlines();
            self.expect(TokenKind::FatArrow, "'=>'")?;
            self.skip_newlines();
            let body = if self.check(TokenKind::LBrace) {
                MatchArmBody::Block(self.parse_block()?)
            } else {
                MatchArmBody::Expr(Box::new(self.parse_expression()?))
            };
            let arm_end = self.previous;
            arms.push(MatchArm {
                pattern,
                guard,
                body,
                span: self.span_from_tokens(&arm_start, &arm_end),
            });

            self.skip_newlines();
            if self.eat(TokenKind::Comma) {
                self.skip_newlines();
            } else if !self.check(TokenKind::RBrace) {
                return Err(self.syntax_error("',' or '}' after match arm"));
            }
        }

        let end = self.expect(TokenKind::RBrace, "'}'")?;
        Ok(MatchExpr {
            subject,
            arms,
            span: self.span_from_tokens(&start, &end),
        })
    }
}
