use crate::types::{ObjTypeInfo, TypeRef, TypeTag, render_type, value_type_name};
use crate::value::{ObjEnumType, ObjStructType, ObjType, TypeInfo, Value};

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

fn compact_tag(tag: u8) -> TypeTag {
    match tag {
        0 => TypeTag::Any,
        1 => TypeTag::Nil,
        2 => TypeTag::Bool,
        3 => TypeTag::Int,
        4 => TypeTag::Float,
        5 => TypeTag::String,
        6 => TypeTag::Array,
        7 => TypeTag::Table,
        8 => TypeTag::Function,
        9 => TypeTag::Fiber,
        10 => TypeTag::Userdata,
        11 => TypeTag::Struct,
        12 => TypeTag::Enum,
        13 => TypeTag::Tuple,
        _ => TypeTag::Any,
    }
}

fn compact_tag_matches(tag: TypeTag, value: Value) -> bool {
    match tag {
        TypeTag::Any => true,
        TypeTag::Nil => value.is_nil(),
        TypeTag::Bool => value.is_bool(),
        TypeTag::Int => value.is_int(),
        TypeTag::Float => value.is_float(),
        TypeTag::String => value.is_obj_type(ObjType::String),
        TypeTag::Array => value.is_obj_type(ObjType::Array),
        TypeTag::Table => value.is_obj_type(ObjType::Table),
        TypeTag::Function => {
            value.is_obj_type(ObjType::Closure) || value.is_obj_type(ObjType::NativeFn)
        }
        TypeTag::Fiber => value.is_obj_type(ObjType::Fiber),
        TypeTag::Userdata => value.is_obj_type(ObjType::Userdata),
        TypeTag::Struct => value.is_obj_type(ObjType::Struct),
        TypeTag::Enum => value.is_obj_type(ObjType::Enum),
        TypeTag::Tuple => value.is_obj_type(ObjType::Tuple),
    }
}

fn compact_tag_name(tag: TypeTag) -> &'static str {
    match tag {
        TypeTag::Struct => "struct",
        TypeTag::Enum => "enum",
        TypeTag::Tuple => "tuple",
        other => other.builtin_name().unwrap_or("any"),
    }
}

pub(super) fn validate_field_type(value: Value, info: *mut TypeInfo) -> Result<(), String> {
    if info.is_null() {
        return Ok(());
    }
    // SAFETY: Field descriptors point to immutable compact TypeInfo values.
    let info = unsafe { &*info };
    let optional = info.optional != 0;
    if optional && value.is_nil() {
        return Ok(());
    }
    let tag = compact_tag(info.tag);
    if compact_tag_matches(tag, value) {
        return Ok(());
    }
    let expected = if optional {
        format!("{}?", compact_tag_name(tag))
    } else {
        compact_tag_name(tag).to_string()
    };
    Err(format!(
        "Type mismatch: expected {expected}, got {}",
        value_type_name(value)
    ))
}
