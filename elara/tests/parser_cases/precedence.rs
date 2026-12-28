use crate::common::{parse_expression, parse_for_iterable_expression};
use elara::ast::*;
use elara::lexer::TokenKind;
use elara::parser::parse_module;
use elara::status::ElaraStatus;

pub fn check_precedence() {
    assert_eq!(TokenKind::Assign.binding_power(), (10, 9));
    assert_eq!(TokenKind::PlusAssign.binding_power(), (10, 9));
    assert_eq!(TokenKind::StarStarAssign.binding_power(), (10, 9));
    assert_eq!(TokenKind::ShrAssign.binding_power(), (10, 9));
    assert_eq!(TokenKind::Question.binding_power(), (20, 19));
    assert_eq!(TokenKind::QuestionQuestion.binding_power(), (30, 29));
    assert_eq!(TokenKind::KwOr.binding_power(), (40, 41));
    assert_eq!(TokenKind::KwAnd.binding_power(), (50, 51));
    assert_eq!(TokenKind::Eq.binding_power(), (60, 61));
    assert_eq!(TokenKind::Ne.binding_power(), (60, 61));
    assert_eq!(TokenKind::Lt.binding_power(), (70, 71));
    assert_eq!(TokenKind::KwIn.binding_power(), (70, 71));
    assert_eq!(TokenKind::Pipe.binding_power(), (80, 81));
    assert_eq!(TokenKind::Caret.binding_power(), (90, 91));
    assert_eq!(TokenKind::Amp.binding_power(), (100, 101));
    assert_eq!(TokenKind::Shl.binding_power(), (110, 111));
    assert_eq!(TokenKind::Shr.binding_power(), (110, 111));
    assert_eq!(TokenKind::DotDot.binding_power(), (120, 120));
    assert_eq!(TokenKind::DotDotEq.binding_power(), (120, 120));
    assert_eq!(TokenKind::Plus.binding_power(), (130, 131));
    assert_eq!(TokenKind::Minus.binding_power(), (130, 131));
    assert_eq!(TokenKind::Star.binding_power(), (140, 141));
    assert_eq!(TokenKind::Slash.binding_power(), (140, 141));
    assert_eq!(TokenKind::Percent.binding_power(), (140, 141));
    assert_eq!(TokenKind::StarStar.binding_power(), (150, 149));
    assert_eq!(TokenKind::LParen.binding_power(), (170, 171));
    assert_eq!(TokenKind::LBracket.binding_power(), (170, 171));
    assert_eq!(TokenKind::Dot.binding_power(), (170, 171));
    assert_eq!(TokenKind::Colon.binding_power(), (170, 171));
    assert_eq!(TokenKind::KwNot.prefix_binding_power(), 160);
    assert_eq!(TokenKind::Minus.prefix_binding_power(), 160);
    assert_eq!(TokenKind::Tilde.prefix_binding_power(), 160);
    assert_eq!(TokenKind::Hash.prefix_binding_power(), 160);
    assert_eq!(TokenKind::KwYield.prefix_binding_power(), 160);
    assert_eq!(TokenKind::Plus.prefix_binding_power(), 0);

    match parse_expression("1 + 2 * 3").kind {
        ExprKind::Binary {
            op: BinaryOp::Add,
            left,
            right,
        } => {
            assert!(matches!(left.kind, ExprKind::Literal(Literal::Int(1))));
            assert!(matches!(
                right.kind,
                ExprKind::Binary {
                    op: BinaryOp::Mul,
                    ..
                }
            ));
        }
        _ => panic!("expected additive/multiplicative precedence"),
    }

    match parse_expression("2 ** 3 ** 2").kind {
        ExprKind::Binary {
            op: BinaryOp::Pow,
            left,
            right,
        } => {
            assert!(matches!(left.kind, ExprKind::Literal(Literal::Int(2))));
            match right.kind {
                ExprKind::Binary {
                    op: BinaryOp::Pow, ..
                } => {}
                _ => panic!("expected right-associative power"),
            }
        }
        _ => panic!("expected power expression"),
    }

    match parse_expression("a ?? b ?? c").kind {
        ExprKind::Binary {
            op: BinaryOp::NullCoalesce,
            left,
            right,
        } => {
            assert!(matches!(&left.kind, ExprKind::Ident(name) if name == "a"));
            match right.kind {
                ExprKind::Binary {
                    op: BinaryOp::NullCoalesce,
                    ..
                } => {}
                _ => panic!("expected right-associative null coalescing"),
            }
        }
        _ => panic!("expected null coalescing"),
    }

    match parse_expression("a ? b : c ? d : e").kind {
        ExprKind::Ternary {
            condition,
            then_expr,
            else_expr,
        } => {
            assert!(matches!(&condition.kind, ExprKind::Ident(name) if name == "a"));
            assert!(matches!(&then_expr.kind, ExprKind::Ident(name) if name == "b"));
            match else_expr.kind {
                ExprKind::Ternary { .. } => {}
                _ => panic!("expected right-associative ternary"),
            }
        }
        _ => panic!("expected ternary expression"),
    }

    match parse_expression("a or b and c").kind {
        ExprKind::Binary {
            op: BinaryOp::Or,
            left,
            right,
        } => {
            assert!(matches!(&left.kind, ExprKind::Ident(name) if name == "a"));
            assert!(matches!(
                right.kind,
                ExprKind::Binary {
                    op: BinaryOp::And,
                    ..
                }
            ));
        }
        _ => panic!("expected boolean precedence"),
    }

    match parse_expression("a | b ^ c & d << e + f * g ** h").kind {
        ExprKind::Binary {
            op: BinaryOp::BitOr,
            ..
        } => {}
        _ => panic!("expected bitwise-or at the root"),
    }

    match parse_expression("a == b and c != d").kind {
        ExprKind::Binary {
            op: BinaryOp::And, ..
        } => {}
        _ => panic!("expected equality inside logical and"),
    }

    match parse_expression("a << b + c").kind {
        ExprKind::Binary {
            op: BinaryOp::Shl, ..
        } => {}
        _ => panic!("expected shift outside additive"),
    }

    match parse_expression("a + b << c").kind {
        ExprKind::Binary {
            op: BinaryOp::Shl,
            left,
            ..
        } => {
            assert!(matches!(
                left.kind,
                ExprKind::Binary {
                    op: BinaryOp::Add,
                    ..
                }
            ));
        }
        _ => panic!("expected additive inside shift"),
    }

    match parse_for_iterable_expression("a..b+1").kind {
        ExprKind::Range {
            inclusive,
            step,
            end,
            ..
        } => {
            assert!(!inclusive);
            assert!(step.is_none());
            assert!(matches!(
                end.kind,
                ExprKind::Binary {
                    op: BinaryOp::Add,
                    ..
                }
            ));
        }
        _ => panic!("expected range"),
    }

    match parse_for_iterable_expression("0..=5:2").kind {
        ExprKind::Range {
            inclusive, step, ..
        } => {
            assert!(inclusive);
            assert!(matches!(
                step.as_deref().map(|expr| &expr.kind),
                Some(ExprKind::Literal(Literal::Int(2)))
            ));
        }
        _ => panic!("expected inclusive range with step"),
    }

    match parse_for_iterable_expression("a+b..c").kind {
        ExprKind::Range { start, .. } => {
            assert!(matches!(
                start.kind,
                ExprKind::Binary {
                    op: BinaryOp::Add,
                    ..
                }
            ));
        }
        _ => panic!("expected range with additive start"),
    }

    match parse_expression("cond ? a : b()").kind {
        ExprKind::Ternary { else_expr, .. } => {
            assert!(matches!(else_expr.kind, ExprKind::Call { .. }));
        }
        _ => panic!("expected ternary with call in else branch"),
    }

    match parse_expression("cond ? obj:m() : b").kind {
        ExprKind::Ternary { then_expr, .. } => {
            assert!(matches!(then_expr.kind, ExprKind::MethodCall { .. }));
        }
        _ => panic!("expected ternary with method call in then branch"),
    }

    match parse_expression("-a ** b").kind {
        ExprKind::Binary {
            op: BinaryOp::Pow,
            left,
            ..
        } => {
            assert!(matches!(
                left.kind,
                ExprKind::Unary {
                    op: UnaryOp::Neg,
                    ..
                }
            ));
        }
        _ => panic!("expected unary before power"),
    }

    match parse_expression("not a and b").kind {
        ExprKind::Binary {
            op: BinaryOp::And,
            left,
            ..
        } => {
            assert!(matches!(
                left.kind,
                ExprKind::Unary {
                    op: UnaryOp::Not,
                    ..
                }
            ));
        }
        _ => panic!("expected unary before logical and"),
    }

    match parse_expression("#items").kind {
        ExprKind::Unary {
            op: UnaryOp::Len, ..
        } => {}
        _ => panic!("expected length unary"),
    }

    match parse_expression("-a.b").kind {
        ExprKind::Unary {
            op: UnaryOp::Neg,
            expr,
        } => {
            assert!(matches!(expr.kind, ExprKind::Field { .. }));
        }
        _ => panic!("expected postfix inside unary"),
    }

    match parse_expression("a ** b.c").kind {
        ExprKind::Binary {
            op: BinaryOp::Pow,
            right,
            ..
        } => {
            assert!(matches!(right.kind, ExprKind::Field { .. }));
        }
        _ => panic!("expected postfix inside power"),
    }

    match parse_expression("f(1, 2)[0]").kind {
        ExprKind::Index { object, .. } => {
            assert!(matches!(object.kind, ExprKind::Call { .. }));
        }
        _ => panic!("expected index after call"),
    }

    match parse_expression("a + f(1)").kind {
        ExprKind::Binary {
            op: BinaryOp::Add,
            right,
            ..
        } => {
            assert!(matches!(right.kind, ExprKind::Call { .. }));
        }
        _ => panic!("expected call inside additive"),
    }

    let error = parse_module("let x = a = 1").unwrap_err();
    assert_eq!(error.status, ElaraStatus::ErrSyntax);

    let error = parse_module("f(x = 1)").unwrap_err();
    assert_eq!(error.status, ElaraStatus::ErrSyntax);

    let error = parse_module("let x = (a = 1)").unwrap_err();
    assert_eq!(error.status, ElaraStatus::ErrSyntax);
}
