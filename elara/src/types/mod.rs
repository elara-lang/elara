pub mod check;
pub mod decl;
pub mod info;
pub mod static_type;

pub use check::check_module;
pub use decl::{
    BUILTIN_TYPE_NAMES, ELARA_MAX_ENUM_VARIANTS, ELARA_MAX_STRUCT_FIELDS, ELARA_MAX_TYPE_NAME,
    EnumTypeDecl, FieldInfo, ModuleTypes, StructTypeDecl, TypeDeclInfo, TypeDeclKind, TypeError,
    VariantInfo, is_builtin_type, resolve_module,
};
pub use info::{ObjTypeInfo, TypeRef, TypeTag, check_type, render_type};
pub use static_type::StaticType;
