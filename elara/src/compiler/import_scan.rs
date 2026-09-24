use crate::ast::{ImportStmt, StmtKind};
use crate::lexer::{Lexer, Token, TokenKind};
use crate::parser::parse_module;

use super::CompileError;

pub(super) fn parse_top_level_imports(source: &str) -> Result<Vec<ImportStmt>, CompileError> {
    let mut lexer = Lexer::new(source);
    let mut imports = Vec::new();
    let mut brace_depth = 0u32;
    let mut start: Option<(usize, u32)> = None;
    loop {
        let token = lexer.next_token();
        match token.kind {
            TokenKind::Eof => {
                if let Some((begin, line)) = start {
                    imports.extend(parse_snippet(source, begin, source.len(), line)?);
                }
                break;
            }
            TokenKind::LBrace => brace_depth += 1,
            TokenKind::RBrace => brace_depth = brace_depth.saturating_sub(1),
            _ => {}
        }
        if start.is_none() && brace_depth == 0 && token.kind == TokenKind::KwImport {
            start = Some((token_offset(source, &token), token.line));
            continue;
        }
        if let Some((begin, line)) = start {
            let terminates =
                brace_depth == 0 && matches!(token.kind, TokenKind::Newline | TokenKind::Semicolon);
            if terminates {
                let end = token_offset(source, &token);
                imports.extend(parse_snippet(source, begin, end, line)?);
                start = None;
            }
        }
    }
    Ok(imports)
}

fn token_offset(source: &str, token: &Token<'_>) -> usize {
    let base = source.as_ptr() as usize;
    let pointer = token.lexeme.as_ptr() as usize;
    pointer.saturating_sub(base).min(source.len())
}

fn parse_snippet(
    source: &str,
    start: usize,
    end: usize,
    line: u32,
) -> Result<Vec<ImportStmt>, CompileError> {
    let snippet = &source[start..end];
    let module = parse_module(snippet).map_err(|error| CompileError {
        status: error.status,
        message: error.message,
        line: line.saturating_add(error.line.saturating_sub(1)),
        column: error.column,
    })?;
    let mut imports = Vec::new();
    for statement in module.statements {
        if let StmtKind::Import(import) = statement.kind {
            imports.push(*import);
        }
    }
    Ok(imports)
}
