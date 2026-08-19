#[repr(u8)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TokenKind {
    Eof = 0,
    Error,
    Newline,
    Ident,
    Int,
    Float,
    String,
    InterpStart,
    InterpMid,
    InterpEnd,
    KwAnd,
    KwAs,
    KwBreak,
    KwConst,
    KwContinue,
    KwDefer,
    KwElse,
    KwEnum,
    KwExport,
    KwFalse,
    KwFn,
    KwFor,
    KwIf,
    KwImport,
    KwIn,
    KwLet,
    KwLoop,
    KwMatch,
    KwNil,
    KwNot,
    KwOr,
    KwReturn,
    KwSelf,
    KwStruct,
    KwTrue,
    KwType,
    KwVar,
    KwWhile,
    KwYield,
    LParen,
    RParen,
    LBrace,
    RBrace,
    LBracket,
    RBracket,
    Comma,
    Dot,
    DotDot,
    DotDotEq,
    Ellipsis,
    Colon,
    Semicolon,
    Question,
    Arrow,
    FatArrow,
    Assign,
    Plus,
    Minus,
    Star,
    Slash,
    Percent,
    StarStar,
    PlusAssign,
    MinusAssign,
    StarAssign,
    SlashAssign,
    PercentAssign,
    StarStarAssign,
    Eq,
    Ne,
    Lt,
    Le,
    Gt,
    Ge,
    Amp,
    Pipe,
    Caret,
    Tilde,
    Shl,
    Shr,
    AmpAssign,
    PipeAssign,
    CaretAssign,
    ShlAssign,
    ShrAssign,
    QuestionQuestion,
    Hash,
}

impl TokenKind {
    pub const fn binding_power(self) -> (u8, u8) {
        match self {
            Self::Assign
            | Self::PlusAssign
            | Self::MinusAssign
            | Self::StarAssign
            | Self::SlashAssign
            | Self::PercentAssign
            | Self::StarStarAssign
            | Self::AmpAssign
            | Self::PipeAssign
            | Self::CaretAssign
            | Self::ShlAssign
            | Self::ShrAssign => (10, 9),
            Self::Question => (20, 19),
            Self::QuestionQuestion => (30, 29),
            Self::KwOr => (40, 41),
            Self::KwAnd => (50, 51),
            Self::Eq | Self::Ne => (60, 61),
            Self::Lt | Self::Le | Self::Gt | Self::Ge | Self::KwIn => (70, 71),
            Self::Pipe => (80, 81),
            Self::Caret => (90, 91),
            Self::Amp => (100, 101),
            Self::Shl | Self::Shr => (110, 111),
            Self::DotDot | Self::DotDotEq => (120, 120),
            Self::Plus | Self::Minus => (130, 131),
            Self::Star | Self::Slash | Self::Percent => (140, 141),
            Self::StarStar => (150, 149),
            Self::LParen | Self::LBracket | Self::Dot | Self::Colon => (170, 171),
            _ => (0, 0),
        }
    }

    pub const fn prefix_binding_power(self) -> u8 {
        match self {
            Self::KwNot | Self::Minus | Self::Tilde | Self::Hash | Self::KwYield => 160,
            _ => 0,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Token<'a> {
    pub kind: TokenKind,
    pub lexeme: &'a str,
    pub line: u32,
    pub column: u32,
}
