pub mod check;
pub mod decl;
pub mod info;
pub mod runtime;
pub mod static_type;

pub use check::check_module;
pub use decl::{
    BUILTIN_TYPE_NAMES, ELARA_MAX_ENUM_VARIANTS, ELARA_MAX_STRUCT_FIELDS, ELARA_MAX_TYPE_NAME,
    EnumTypeDecl, FieldInfo, ModuleTypes, StructTypeDecl, TypeDeclInfo, TypeDeclKind, TypeError,
    VariantInfo, is_builtin_type, resolve_module, resolve_module_with_imports,
};
pub use info::{ObjTypeInfo, TypeRef, TypeTag, check_type, render_type};
pub use runtime::{
    RuntimeType, RuntimeTypeError, check_binding, check_call_arguments, check_enum_construction,
    check_method_self, check_parameter, check_pattern_binding, check_return, check_runtime_value,
    check_struct_construction, check_struct_field_assignment, matches_runtime_type,
    pattern_binding_matches, resolve_runtime_type, value_type_name,
};
pub use static_type::StaticType;
