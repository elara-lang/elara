use crate::types::{ObjTypeInfo, TypeRef, render_type, value_type_name};
use crate::value::{ObjEnumType, ObjStructType, ObjType, Value};

pub(super) fn type_ref_from_value(value: Value) -> Option<TypeRef> {
    match value.obj_type() {
        Some(ObjType::TypeInfo) => {
            // SAFETY: The value tag was verified as ObjType::TypeInfo.
            let info = unsafe { &*value.as_obj().cast::<ObjTypeInfo>() };
            Some(info.to_type_ref())
        }
        Some(ObjType::StructType) => {
            Some(TypeRef::struct_ref(value.as_obj().cast::<ObjStructType>()))
        }
        Some(ObjType::EnumType) => Some(TypeRef::enum_ref(value.as_obj().cast::<ObjEnumType>())),
        _ => None,
    }
}

pub(super) fn type_mismatch_message(expected: &TypeRef, value: Value) -> String {
    format!(
        "Type mismatch: expected {}, got {}",
        render_type(expected),
        value_type_name(value)
    )
}
