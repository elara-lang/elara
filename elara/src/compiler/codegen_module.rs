use crate::ast::Span;

use super::codegen::{emit_const_load, emit_control_flow_function, emit_expr_load};
use super::codegen_program::emit_module_program;
use super::opcode::{
    Instruction, OP_CLOSURE, OP_GETFIELD, OP_IMPORT, OP_LOADNIL, OP_NEWTABLE, OP_RETURN,
    OP_SETFIELD,
};
use super::proto::{ObjProto, PROTO_FLAG_MODULE, ProtoBuilder, ProtoContext};
use super::{
    CompileError, CompiledExportKind, CompiledImportBindingKind, CompiledModule, ConstValue,
};

const EXPORT_TEMP: u8 = 254;

pub fn emit_module_sequence(
    compiled: &CompiledModule,
    context: &mut ProtoContext<'_>,
) -> Result<*mut ObjProto, CompileError> {
    let mut builder = ProtoBuilder::new("module");
    builder.flags = PROTO_FLAG_MODULE;
    builder.max_stack_size = 255;
    builder.emit(Instruction::make_abc(OP_NEWTABLE, 0, 0, 0), 1);

    for import in &compiled.imports {
        let key = string_constant(&mut builder, context, &import.key, import.span)?;
        let mut module_register = None;
        for binding in &import.bindings {
            if binding.kind == CompiledImportBindingKind::Type {
                continue;
            }
            let destination = binding.register.unwrap_or(0);
            if binding.kind == CompiledImportBindingKind::Namespace {
                builder.emit(
                    Instruction::make_abx(OP_IMPORT, destination, key),
                    import.span.line,
                );
            } else {
                let source = match module_register {
                    Some(register) => register,
                    None => {
                        let register = import
                            .bindings
                            .iter()
                            .find_map(|candidate| {
                                (candidate.kind != CompiledImportBindingKind::Type)
                                    .then_some(candidate.register)
                                    .flatten()
                            })
                            .unwrap_or(0);
                        builder.emit(
                            Instruction::make_abx(OP_IMPORT, register, key),
                            import.span.line,
                        );
                        module_register = Some(register);
                        register
                    }
                };
                let export_name = binding
                    .export_name
                    .clone()
                    .unwrap_or_else(|| binding.local_name.clone());
                let field_key = string_constant(&mut builder, context, &export_name, binding.span)?;
                builder.emit(
                    Instruction::make_abc(
                        OP_GETFIELD,
                        destination,
                        source,
                        u8::try_from(field_key).unwrap_or(0),
                    ),
                    binding.span.line,
                );
            }
        }
    }

    emit_module_program(compiled, &mut builder, context)?;

    for export in compiled.runtime_exports() {
        let name_key = string_constant(&mut builder, context, &export.name, export.span)?;
        match &export.kind {
            CompiledExportKind::Snapshot { register } => {
                if let Some(register) = register {
                    builder.emit(
                        Instruction::make_abc(
                            OP_SETFIELD,
                            0,
                            u8::try_from(name_key).unwrap_or(0),
                            *register,
                        ),
                        export.span.line,
                    );
                } else {
                    builder.emit(
                        Instruction::make_abc(OP_LOADNIL, EXPORT_TEMP, 1, 0),
                        export.span.line,
                    );
                    builder.emit(
                        Instruction::make_abc(
                            OP_SETFIELD,
                            0,
                            u8::try_from(name_key).unwrap_or(0),
                            EXPORT_TEMP,
                        ),
                        export.span.line,
                    );
                }
            }
            CompiledExportKind::Const { value } => {
                emit_const_load(&mut builder, value, EXPORT_TEMP, export.span.line);
                builder.emit(
                    Instruction::make_abc(
                        OP_SETFIELD,
                        0,
                        u8::try_from(name_key).unwrap_or(0),
                        EXPORT_TEMP,
                    ),
                    export.span.line,
                );
            }
            CompiledExportKind::Function => {
                if let Some(function) = compiled.function(&export.name) {
                    let child = emit_control_flow_function(compiled, function, context)?;
                    let child_index = builder.add_child_proto(
                        child,
                        Span {
                            start: 0,
                            end: 0,
                            line: 1,
                            column: 1,
                        },
                    )?;
                    builder.emit(
                        Instruction::make_abx(OP_CLOSURE, EXPORT_TEMP, child_index),
                        export.span.line,
                    );
                } else {
                    emit_expr_load(
                        &mut builder,
                        &super::CompiledExpr {
                            span: export.span,
                            kind: super::CompiledExprKind::Literal(ConstValue::Nil),
                        },
                        EXPORT_TEMP,
                    );
                }
                builder.emit(
                    Instruction::make_abc(
                        OP_SETFIELD,
                        0,
                        u8::try_from(name_key).unwrap_or(0),
                        EXPORT_TEMP,
                    ),
                    export.span.line,
                );
            }
            CompiledExportKind::Type => {}
        }
    }

    builder.emit(Instruction::make_abc(OP_RETURN, 0, 1, 0), 1);
    builder.build(context)
}

fn string_constant(
    builder: &mut ProtoBuilder,
    context: &mut ProtoContext<'_>,
    text: &str,
    span: Span,
) -> Result<u16, CompileError> {
    builder.add_constant_value(context, ConstValue::String(text.to_string()), span)
}
