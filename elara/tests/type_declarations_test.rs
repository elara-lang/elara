mod common;

use common::parse_ok;
use elara::ast::TypeExprKind;
use elara::status::ElaraStatus;
use elara::types::{BUILTIN_TYPE_NAMES, TypeDeclKind, resolve_module};

#[test]
fn type_declarations_resolve_hoisted_aliases_and_reject_duplicates_and_by_value_cycles() {
    let module = parse_ok(
        "type UserId = Id\ntype Id = int\ntype Point = struct { id: UserId, next: Node }\ntype Node = struct { value: int, children: array }\ntype Shape = enum { Circle(radius: float), Empty }\ntype EmptyStruct = struct {}\ntype Box = struct { maybe: int?, pair: (int, string)? }\n",
    );
    let types = resolve_module(&module).expect("type declarations resolve");
    assert_eq!(types.len(), 7);

    assert_eq!(
        types.resolve_alias("UserId").expect("alias").kind,
        TypeExprKind::Named("int".to_string())
    );
    assert_eq!(
        types.resolve_alias("Id").expect("alias").kind,
        TypeExprKind::Named("int".to_string())
    );
    assert!(types.resolve_alias("Point").is_none());

    match &types.get("Point").expect("Point").kind {
        TypeDeclKind::Struct(decl) => {
            assert_eq!(decl.name, "Point");
            assert_eq!(decl.fields.len(), 2);
            assert_eq!(decl.fields[0].name, "id");
            assert_eq!(
                decl.fields[0].ty.kind,
                TypeExprKind::Named("UserId".to_string())
            );
            assert_eq!(decl.fields[1].name, "next");
            assert_eq!(
                decl.fields[1].ty.kind,
                TypeExprKind::Named("Node".to_string())
            );
        }
        _ => panic!("expected struct declaration"),
    }

    match &types.get("Node").expect("Node").kind {
        TypeDeclKind::Struct(decl) => {
            assert_eq!(decl.fields.len(), 2);
            assert_eq!(decl.fields[1].name, "children");
            assert_eq!(
                decl.fields[1].ty.kind,
                TypeExprKind::Named("array".to_string())
            );
        }
        _ => panic!("expected struct declaration"),
    }

    match &types.get("Shape").expect("Shape").kind {
        TypeDeclKind::Enum(decl) => {
            assert_eq!(decl.name, "Shape");
            assert_eq!(decl.variants.len(), 2);
            assert_eq!(decl.variants[0].name, "Circle");
            assert_eq!(decl.variants[0].fields.len(), 1);
            assert_eq!(decl.variants[0].fields[0].name, "radius");
            assert_eq!(
                decl.variants[0].fields[0].ty.kind,
                TypeExprKind::Named("float".to_string())
            );
            assert_eq!(decl.variants[1].name, "Empty");
            assert!(decl.variants[1].fields.is_empty());
        }
        _ => panic!("expected enum declaration"),
    }

    match &types.get("EmptyStruct").expect("EmptyStruct").kind {
        TypeDeclKind::Struct(decl) => assert!(decl.fields.is_empty()),
        _ => panic!("expected empty struct"),
    }

    match &types.get("Box").expect("Box").kind {
        TypeDeclKind::Struct(decl) => {
            assert_eq!(decl.fields.len(), 2);
            assert!(matches!(decl.fields[0].ty.kind, TypeExprKind::Optional(_)));
            assert!(matches!(decl.fields[1].ty.kind, TypeExprKind::Optional(_)));
        }
        _ => panic!("expected Box struct"),
    }

    for name in BUILTIN_TYPE_NAMES {
        let module = parse_ok(&format!("type {name} = int\n"));
        let error = resolve_module(&module).unwrap_err();
        assert_eq!(error.status, ElaraStatus::ErrType);
        assert_eq!(
            error.message,
            format!("Cannot redeclare built-in type '{name}'")
        );
    }

    let module = parse_ok("type A = int\ntype A = string\n");
    let error = resolve_module(&module).unwrap_err();
    assert_eq!(error.status, ElaraStatus::ErrType);
    assert_eq!(error.message, "Duplicate type 'A'");

    let module = parse_ok("type A = int\nexport type A = string\n");
    let error = resolve_module(&module).unwrap_err();
    assert_eq!(error.status, ElaraStatus::ErrType);
    assert_eq!(error.message, "Duplicate type 'A'");

    let module = parse_ok("type E = enum { }\n");
    let error = resolve_module(&module).unwrap_err();
    assert_eq!(error.status, ElaraStatus::ErrType);
    assert_eq!(error.message, "Enum 'E' must have at least one variant");

    let module = parse_ok("type P = struct { x: int, x: float }\n");
    let error = resolve_module(&module).unwrap_err();
    assert_eq!(error.status, ElaraStatus::ErrType);
    assert_eq!(error.message, "Duplicate field 'x' in type 'P'");

    let module = parse_ok("type E = enum { V(x: int, x: int) }\n");
    let error = resolve_module(&module).unwrap_err();
    assert_eq!(error.status, ElaraStatus::ErrType);
    assert_eq!(
        error.message,
        "Duplicate field 'x' in variant 'V' of enum 'E'"
    );

    let module = parse_ok("type E = enum { A, A }\n");
    let error = resolve_module(&module).unwrap_err();
    assert_eq!(error.status, ElaraStatus::ErrType);
    assert_eq!(error.message, "Duplicate variant 'A' in enum 'E'");

    let fields: Vec<String> = (0..=255).map(|index| format!("f{index}: int")).collect();
    let module = parse_ok(&format!(
        "type TooBig = struct {{ {} }}\n",
        fields.join(", ")
    ));
    let error = resolve_module(&module).unwrap_err();
    assert_eq!(error.status, ElaraStatus::ErrType);
    assert_eq!(error.message, "Too many fields in type 'TooBig' (max 255)");

    let variants: Vec<String> = (0..=255).map(|index| format!("V{index}")).collect();
    let module = parse_ok(&format!("type Big = enum {{ {} }}\n", variants.join(", ")));
    let error = resolve_module(&module).unwrap_err();
    assert_eq!(error.status, ElaraStatus::ErrType);
    assert_eq!(error.message, "Too many variants in enum 'Big' (max 255)");

    for source in [
        "type A = Missing\n",
        "type P = struct { x: int?, y: (string, Nope) }\n",
        "type E = enum { V(x: Nope) }\n",
    ] {
        let module = parse_ok(source);
        let error = resolve_module(&module).unwrap_err();
        assert_eq!(error.status, ElaraStatus::ErrType, "source={source}");
        assert!(
            error.message.starts_with("Unknown type '"),
            "source={source} message={}",
            error.message
        );
    }
}
