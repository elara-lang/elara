use crate::value::{
    ObjEnum, ObjEnumType, ObjString, ObjStruct, ObjStructType, ObjTuple, ObjType, Value,
};

#[must_use]
pub fn value_type_name(value: Value) -> String {
    if value.is_nil() {
        return "nil".to_string();
    }
    if value.is_bool() {
        return "bool".to_string();
    }
    if value.is_int() {
        return "int".to_string();
    }
    if value.is_float() {
        return "float".to_string();
    }
    if value.is_lightud() {
        return "userdata".to_string();
    }
    if !value.is_obj() {
        return "unknown".to_string();
    }
    match value.obj_type() {
        Some(ObjType::String) => "string".to_string(),
        Some(ObjType::Array) => "array".to_string(),
        Some(ObjType::Table) => "table".to_string(),
        Some(ObjType::Struct) => value_struct_name(value).unwrap_or_else(|| "struct".to_string()),
        Some(ObjType::Enum) => value_enum_name(value).unwrap_or_else(|| "enum".to_string()),
        Some(ObjType::Tuple) => tuple_type_name(value),
        Some(ObjType::Closure | ObjType::NativeFn) => "function".to_string(),
        Some(ObjType::Fiber) => "fiber".to_string(),
        Some(ObjType::Userdata) => "userdata".to_string(),
        Some(ObjType::BoxedI64) => "int".to_string(),
        _ => "unknown".to_string(),
    }
}

pub(super) fn value_struct_name(value: Value) -> Option<String> {
    if !value.is_obj_type(ObjType::Struct) {
        return None;
    }
    // SAFETY: The value tag was verified as ObjType::Struct, so it points to a
    // live ObjStruct whose ty field is its descriptor.
    let descriptor = unsafe { (*value.as_obj().cast::<ObjStruct>()).ty };
    struct_descriptor_name(descriptor)
}

pub(super) fn value_enum_name(value: Value) -> Option<String> {
    if !value.is_obj_type(ObjType::Enum) {
        return None;
    }
    // SAFETY: The value tag was verified as ObjType::Enum, so it points to a
    // live ObjEnum whose ty field is its descriptor.
    let descriptor = unsafe { (*value.as_obj().cast::<ObjEnum>()).ty };
    enum_descriptor_name(descriptor)
}

fn struct_descriptor_name(descriptor: *mut ObjStructType) -> Option<String> {
    if descriptor.is_null() {
        return None;
    }
    // SAFETY: A non-null descriptor is a live ObjStructType with a name field.
    let name = unsafe { (*descriptor).name };
    string_name(name)
}

fn enum_descriptor_name(descriptor: *mut ObjEnumType) -> Option<String> {
    if descriptor.is_null() {
        return None;
    }
    // SAFETY: A non-null descriptor is a live ObjEnumType with a name field.
    let name = unsafe { (*descriptor).name };
    string_name(name)
}

fn string_name(name: *mut ObjString) -> Option<String> {
    if name.is_null() {
        return None;
    }
    // SAFETY: A non-null type name pointer references a live ObjString.
    let bytes = unsafe { (*name).as_bytes() };
    Some(String::from_utf8_lossy(bytes).into_owned())
}

fn tuple_type_name(value: Value) -> String {
    // SAFETY: The value tag was verified as ObjType::Tuple, so it points to a
    // live ObjTuple with initialized inline Value slots.
    let values = unsafe { (*value.as_obj().cast::<ObjTuple>()).values() };
    match values {
        [] => "()".to_string(),
        [only] => format!("({},)", value_type_name(*only)),
        _ => {
            let rendered: Vec<String> =
                values.iter().map(|value| value_type_name(*value)).collect();
            format!("({})", rendered.join(", "))
        }
    }
}
