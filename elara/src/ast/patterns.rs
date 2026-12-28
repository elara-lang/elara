use super::expr::Literal;
use super::span::Span;
use super::types::TypeExpr;

#[derive(Debug, Clone, PartialEq)]
pub struct Pattern {
    pub kind: PatternKind,
    pub span: Span,
}

#[derive(Debug, Clone, PartialEq)]
pub enum PatternKind {
    Wildcard,
    Ident {
        name: String,
        ty: Option<TypeExpr>,
    },
    Literal(Literal),
    Tuple(Vec<Pattern>),
    Array {
        elements: Vec<Pattern>,
        rest: Option<Option<String>>,
    },
    Struct {
        name: String,
        fields: Vec<FieldPattern>,
        has_rest: bool,
    },
    Enum {
        type_name: String,
        variant: String,
        payload: EnumPatternPayload,
    },
    Or(Vec<Pattern>),
}

#[derive(Debug, Clone, PartialEq)]
pub enum EnumPatternPayload {
    Unit,
    Tuple(Vec<Pattern>),
    Struct {
        fields: Vec<FieldPattern>,
        has_rest: bool,
    },
}

#[derive(Debug, Clone, PartialEq)]
pub struct FieldPattern {
    pub name: String,
    pub pattern: Pattern,
    pub span: Span,
}
