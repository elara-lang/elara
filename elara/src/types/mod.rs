pub mod decl;

pub use decl::{
    BUILTIN_TYPE_NAMES, ELARA_MAX_ENUM_VARIANTS, ELARA_MAX_STRUCT_FIELDS, ELARA_MAX_TYPE_NAME,
    EnumTypeDecl, FieldInfo, ModuleTypes, StructTypeDecl, TypeDeclInfo, TypeDeclKind, TypeError,
    VariantInfo, is_builtin_type, resolve_module,
};
