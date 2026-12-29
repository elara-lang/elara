use crate::common::parse_expression;

use elara::compiler::{
    ConstValue, ExprDesc, ExprKind, Instruction, NO_JUMP, OP_COALESCE, OP_EQ, OP_EQI, OP_JMP,
    OP_LE, OP_LEI, OP_LT, OP_LTI, OP_TEST, OP_TESTSET, RK_CONST_BIT, RkOperand, concat_jump_list,
    decode_small_int, emit_jump, encode_small_int, fold_constant_expr, invert_condition,
    patch_jump_list_to, patch_jump_list_to_here, select_rk,
};

pub(super) fn check_exprdesc_folding_and_jumps() {
    let desc = ExprDesc::new(ExprKind::Local {
        reg: 3,
        is_const: false,
    });
    assert_eq!(desc.patch_true, NO_JUMP);
    assert_eq!(desc.patch_false, NO_JUMP);
    assert_eq!(ExprDesc::void().kind, ExprKind::Void);
    assert_eq!(ExprDesc::nil().kind, ExprKind::Nil);

    let abc = Instruction::make_abc(0x12, 1, 2, 3);
    assert_eq!(abc.opcode_raw(), 0x12);
    assert_eq!((abc.a(), abc.b(), abc.c()), (1, 2, 3));
    let abx = Instruction::make_abx(0x03, 4, 0x1234);
    assert_eq!((abx.opcode_raw(), abx.a(), abx.bx()), (0x03, 4, 0x1234));
    let asbx = Instruction::make_asbx(0x02, 5, -32767);
    assert_eq!(asbx.sbx(), -32767);
    assert_eq!(Instruction::make_asbx(0x02, 5, 32768).sbx(), 32768);
    let sj = Instruction::make_sj(OP_JMP, -8_388_607);
    assert_eq!(sj.sj(), -8_388_607);
    assert_eq!(Instruction::make_sj(OP_JMP, 8_388_608).sj(), 8_388_608);

    for (source, expected) in [
        ("1 + 2 * 3", ConstValue::Int(7)),
        ("\"a\" + \"b\"", ConstValue::String("ab".to_string())),
        ("not false", ConstValue::Bool(true)),
        ("5 / 2", ConstValue::Float(2.5)),
        ("7 % 3", ConstValue::Int(1)),
        ("1 << 4", ConstValue::Int(16)),
        ("1 < 2", ConstValue::Bool(true)),
        ("true and 5", ConstValue::Int(5)),
        ("true ? 1 : 2", ConstValue::Int(1)),
        ("false ? 1 : 2", ConstValue::Int(2)),
        ("#\"abc\"", ConstValue::Int(3)),
        ("9223372036854775807 + 1", ConstValue::Int(i64::MIN)),
    ] {
        let expr = parse_expression(source);
        assert_eq!(fold_constant_expr(&expr), Some(expected), "source={source}");
    }
    for source in ["1 / 0", "1 % 0", "1.0 / 0.0", "1 + missing"] {
        let expr = parse_expression(source);
        assert_eq!(fold_constant_expr(&expr), None, "source={source}");
    }
    assert_eq!(
        fold_constant_expr(&parse_expression("false and missing")),
        Some(ConstValue::Bool(false))
    );
    assert_eq!(
        fold_constant_expr(&parse_expression("true or missing")),
        Some(ConstValue::Bool(true))
    );
    assert_eq!(
        fold_constant_expr(&parse_expression("nil ?? 7")),
        Some(ConstValue::Int(7))
    );
    assert_eq!(
        fold_constant_expr(&parse_expression("5 ?? 7")),
        Some(ConstValue::Int(5))
    );

    assert_eq!(select_rk(5, Some(127)), RkOperand::Constant(127));
    assert_eq!(select_rk(5, Some(128)), RkOperand::Register(5));
    assert_eq!(select_rk(5, None), RkOperand::Register(5));
    assert_eq!(RkOperand::Constant(12).encode(), RK_CONST_BIT | 12);
    assert_eq!(
        RkOperand::decode(RK_CONST_BIT | 12),
        RkOperand::Constant(12)
    );
    assert_eq!(RkOperand::decode(5), RkOperand::Register(5));
    assert_eq!(encode_small_int(-128), Some(0x80));
    assert_eq!(encode_small_int(127), Some(0x7F));
    assert_eq!(encode_small_int(-129), None);
    assert_eq!(encode_small_int(128), None);
    assert_eq!(decode_small_int(0x80), -128);
    assert_eq!(decode_small_int(0x7F), 127);

    let mut code = Vec::new();
    let j0 = emit_jump(&mut code, NO_JUMP);
    assert_eq!(j0, 0);
    code.push(Instruction(0));
    code.push(Instruction(0));
    let j3 = emit_jump(&mut code, j0);
    assert_eq!(j3, 3);
    code.push(Instruction(0));
    let j5 = emit_jump(&mut code, j3);
    assert_eq!(j5, 5);
    code.push(Instruction(0));
    let j7 = emit_jump(&mut code, NO_JUMP);
    assert_eq!(j7, 7);
    code.push(Instruction(0));
    assert_eq!(code[0].sj(), 0);
    assert_eq!(code[3].sj(), 3);
    assert_eq!(code[5].sj(), 2);
    assert_eq!(concat_jump_list(&mut code, NO_JUMP, j7), j7);
    assert_eq!(concat_jump_list(&mut code, j5, NO_JUMP), j5);
    let head = concat_jump_list(&mut code, j5, j7);
    assert_eq!(head, j5);
    assert_eq!(code[0].sj(), -7);
    assert_eq!(code[7].sj(), 0);
    patch_jump_list_to_here(&mut code, head);
    assert_eq!(code[5].sj(), 3);
    assert_eq!(code[3].sj(), 5);
    assert_eq!(code[0].sj(), 8);
    assert_eq!(code[7].sj(), 1);
    let mut explicit = vec![Instruction::make_sj(OP_JMP, 0)];
    patch_jump_list_to(&mut explicit, 0, 4);
    assert_eq!(explicit[0].sj(), 3);

    for opcode in [OP_EQ, OP_LT, OP_LE, OP_EQI, OP_LTI, OP_LEI] {
        let mut code = vec![Instruction::make_abc(opcode, 1, 2, 3)];
        let original = ExprDesc {
            kind: ExprKind::Jump { pc: 0 },
            patch_true: 11,
            patch_false: 22,
        };
        let inverted = invert_condition(&mut code, original).expect("invert compare");
        assert_eq!(code[0].a(), 0);
        assert_eq!(inverted.patch_true, 22);
        assert_eq!(inverted.patch_false, 11);
        let restored = invert_condition(&mut code, inverted).expect("reinvert compare");
        assert_eq!(code[0].a(), 1);
        assert_eq!(restored, original);
    }
    for opcode in [OP_TEST, OP_TESTSET] {
        let mut code = vec![Instruction::make_abc(opcode, 1, 2, 1)];
        let original = ExprDesc {
            kind: ExprKind::Jump { pc: 0 },
            patch_true: 3,
            patch_false: 4,
        };
        let inverted = invert_condition(&mut code, original).expect("invert test");
        assert_eq!(code[0].c(), 0);
        assert_eq!(inverted.patch_true, 4);
        assert_eq!(inverted.patch_false, 3);
        let restored = invert_condition(&mut code, inverted).expect("reinvert test");
        assert_eq!(code[0].c(), 1);
        assert_eq!(restored, original);
    }
    let coalesce = Instruction::make_abc(OP_COALESCE, 1, 2, 3);
    let mut code = vec![coalesce];
    let original = ExprDesc {
        kind: ExprKind::Jump { pc: 0 },
        patch_true: 3,
        patch_false: 4,
    };
    assert_eq!(invert_condition(&mut code, original), None);
    assert_eq!(code[0], coalesce);
    assert_eq!(
        invert_condition(&mut code, ExprDesc::new(ExprKind::Void)),
        None
    );
}
