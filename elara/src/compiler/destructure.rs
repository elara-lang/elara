use core::fmt;

use crate::ast::{EnumPatternPayload, Literal, Pattern, PatternKind, VarDecl};
use crate::gc::GcAllocator;
use crate::status::ElaraStatus;
use crate::types::decl::ModuleTypes;
use crate::types::runtime::{matches_runtime_type, resolve_runtime_type, value_type_name};
use crate::value::{
    GcHeader, ObjArray, ObjEnum, ObjEnumType, ObjString, ObjStruct, ObjStructType, ObjTuple,
    ObjType, Value, int_eq_float,
};

pub struct MatchAllocator<'a> {
    pub alloc: &'a mut GcAllocator,
    pub all_objects: &'a mut *mut GcHeader,
    pub gc_color: u8,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PatternBindError {
    pub status: ElaraStatus,
    pub message: String,
}

impl PatternBindError {
    fn runtime(message: impl Into<String>) -> Self {
        Self {
            status: ElaraStatus::ErrRuntime,
            message: message.into(),
        }
    }
}

impl fmt::Display for PatternBindError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(&self.message)
    }
}

impl std::error::Error for PatternBindError {}

pub fn bind_destructuring(
    pattern: &Pattern,
    value: Value,
) -> Result<Vec<(String, Value)>, PatternBindError> {
    bind_destructuring_with_types(pattern, value, None)
}

pub fn bind_destructuring_with_types(
    pattern: &Pattern,
    value: Value,
    types: Option<&ModuleTypes>,
) -> Result<Vec<(String, Value)>, PatternBindError> {
    let mut bindings = Vec::new();
    if match_pattern(pattern, value, types, None, &mut bindings) {
        Ok(bindings)
    } else {
        Err(PatternBindError::runtime("Pattern match failed"))
    }
}

pub fn bind_destructuring_with_allocator(
    pattern: &Pattern,
    value: Value,
    types: Option<&ModuleTypes>,
    allocator: &mut MatchAllocator<'_>,
) -> Result<Vec<(String, Value)>, PatternBindError> {
    let mut bindings = Vec::new();
    if match_pattern(pattern, value, types, Some(allocator), &mut bindings) {
        Ok(bindings)
    } else {
        Err(PatternBindError::runtime("Pattern match failed"))
    }
}

pub fn bind_declaration(
    var: &VarDecl,
    value: Value,
    types: &ModuleTypes,
    allocator: Option<&mut MatchAllocator<'_>>,
) -> Result<Vec<(String, Value)>, PatternBindError> {
    if let Some(ty) = &var.type_ann {
        let expected = resolve_runtime_type(ty, types).map_err(|error| PatternBindError {
            status: error.status,
            message: error.message,
        })?;
        if !matches_runtime_type(value, &expected) {
            return Err(PatternBindError::runtime(format!(
                "Type mismatch: expected {}, got {}",
                expected.render(),
                value_type_name(value)
            )));
        }
    }
    bind_patterns(
        std::slice::from_ref(&var.pattern),
        std::slice::from_ref(&value),
        types,
        allocator,
    )
}

pub fn bind_patterns(
    patterns: &[Pattern],
    values: &[Value],
    types: &ModuleTypes,
    mut allocator: Option<&mut MatchAllocator<'_>>,
) -> Result<Vec<(String, Value)>, PatternBindError> {
    if patterns.len() != values.len() {
        return Err(PatternBindError::runtime("Pattern match failed"));
    }
    let mut committed = Vec::new();
    for (pattern, value) in patterns.iter().zip(values) {
        let mut trial = Vec::new();
        if !match_pattern(
            pattern,
            *value,
            Some(types),
            allocator.as_deref_mut(),
            &mut trial,
        ) {
            return Err(PatternBindError::runtime("Pattern match failed"));
        }
        committed.extend(trial);
    }
    Ok(committed)
}

#[must_use]
pub fn match_pattern_bindings(
    pattern: &Pattern,
    value: Value,
    types: &ModuleTypes,
) -> Option<Vec<(String, Value)>> {
    let mut bindings = Vec::new();
    if match_pattern(pattern, value, Some(types), None, &mut bindings) {
        Some(bindings)
    } else {
        None
    }
}

#[must_use]
pub fn match_pattern_bindings_with_allocator(
    pattern: &Pattern,
    value: Value,
    types: &ModuleTypes,
    allocator: &mut MatchAllocator<'_>,
) -> Option<Vec<(String, Value)>> {
    let mut bindings = Vec::new();
    if match_pattern(pattern, value, Some(types), Some(allocator), &mut bindings) {
        Some(bindings)
    } else {
        None
    }
}

fn match_pattern(
    pattern: &Pattern,
    value: Value,
    types: Option<&ModuleTypes>,
    mut allocator: Option<&mut MatchAllocator<'_>>,
    bindings: &mut Vec<(String, Value)>,
) -> bool {
    match &pattern.kind {
        PatternKind::Wildcard => true,
        PatternKind::Ident { name, ty } => {
            if let Some(ty) = ty {
                let Some(types) = types else {
                    return false;
                };
                let Ok(expected) = resolve_runtime_type(ty, types) else {
                    return false;
                };
                if !matches_runtime_type(value, &expected) {
                    return false;
                }
            }
            bindings.push((name.clone(), value));
            true
        }
        PatternKind::Literal(literal) => literal_matches(literal, value),
        PatternKind::Tuple(elements) => {
            match_tuple(elements, value, types, allocator.as_deref_mut(), bindings)
        }
        PatternKind::Array { elements, rest } => match_array(
            elements,
            rest,
            value,
            types,
            allocator.as_deref_mut(),
            bindings,
        ),
        PatternKind::Struct { name, fields, .. } => match_struct(
            name,
            fields,
            value,
            types,
            allocator.as_deref_mut(),
            bindings,
        ),
        PatternKind::Enum {
            type_name,
            variant,
            payload,
        } => match_enum(
            type_name,
            variant,
            payload,
            value,
            types,
            allocator.as_deref_mut(),
            bindings,
        ),
        PatternKind::Or(alternatives) => {
            for alternative in alternatives {
                let mut trial = Vec::new();
                if match_pattern(
                    alternative,
                    value,
                    types,
                    allocator.as_deref_mut(),
                    &mut trial,
                ) {
                    bindings.extend(trial);
                    return true;
                }
            }
            false
        }
    }
}

fn literal_matches(literal: &Literal, value: Value) -> bool {
    match literal {
        Literal::Nil => value.is_nil(),
        Literal::Bool(expected) => value.is_bool() && value.as_bool() == *expected,
        Literal::Int(expected) => {
            if value.is_int() {
                value.to_i64() == Some(*expected)
            } else if value.is_float() {
                int_eq_float(*expected, value.as_f64())
            } else {
                false
            }
        }
        Literal::Float(expected) => {
            if value.is_float() {
                value.as_f64() == *expected
            } else if value.is_int() {
                value
                    .to_i64()
                    .is_some_and(|integer| int_eq_float(integer, *expected))
            } else {
                false
            }
        }
        Literal::String(expected) => {
            if !value.is_obj_type(ObjType::String) {
                return false;
            }
            // SAFETY: The value tag was verified as ObjType::String, so it
            // points to a live ObjString.
            let bytes = unsafe { (*value.as_obj().cast::<ObjString>()).as_bytes() };
            bytes == expected.as_slice()
        }
    }
}

fn match_tuple(
    elements: &[Pattern],
    value: Value,
    types: Option<&ModuleTypes>,
    mut allocator: Option<&mut MatchAllocator<'_>>,
    bindings: &mut Vec<(String, Value)>,
) -> bool {
    if !value.is_obj_type(ObjType::Tuple) {
        return false;
    }
    // SAFETY: The value tag was verified as ObjType::Tuple, so it points to a
    // live ObjTuple.
    let values = unsafe { (*value.as_obj().cast::<ObjTuple>()).values() };
    if values.len() != elements.len() {
        return false;
    }
    for (element, element_value) in elements.iter().zip(values) {
        if !match_pattern(
            element,
            *element_value,
            types,
            allocator.as_deref_mut(),
            bindings,
        ) {
            return false;
        }
    }
    true
}

fn match_array(
    elements: &[Pattern],
    rest: &Option<Option<String>>,
    value: Value,
    types: Option<&ModuleTypes>,
    mut allocator: Option<&mut MatchAllocator<'_>>,
    bindings: &mut Vec<(String, Value)>,
) -> bool {
    if !value.is_obj_type(ObjType::Array) {
        return false;
    }
    // SAFETY: The value tag was verified as ObjType::Array, so it points to a
    // live ObjArray.
    let (data, len) = unsafe {
        let array = &*value.as_obj().cast::<ObjArray>();
        (array.data, array.len as usize)
    };
    if len < elements.len() || (rest.is_none() && len != elements.len()) {
        return false;
    }
    if !elements.is_empty() {
        if data.is_null() {
            return false;
        }
        for (index, element) in elements.iter().enumerate() {
            // SAFETY: `index < elements.len() <= len` and `data` owns at least
            // `len` initialized Value slots.
            let element_value = unsafe { *data.add(index) };
            if !match_pattern(
                element,
                element_value,
                types,
                allocator.as_deref_mut(),
                bindings,
            ) {
                return false;
            }
        }
    }
    match rest {
        None | Some(None) => true,
        Some(Some(name)) => {
            let Some(allocator) = allocator else {
                return false;
            };
            let mut rest_values = Vec::with_capacity(len - elements.len());
            for index in elements.len()..len {
                let element_value = if data.is_null() {
                    Value::NIL
                } else {
                    // SAFETY: `index < len` and `data` owns at least `len`
                    // initialized Value slots.
                    unsafe { *data.add(index) }
                };
                rest_values.push(element_value);
            }
            let Some(copy) = ObjArray::from_values(
                allocator.alloc,
                allocator.all_objects,
                allocator.gc_color,
                &rest_values,
            ) else {
                return false;
            };
            bindings.push((
                name.clone(),
                Value::from_obj(copy.cast::<GcHeader>(), ObjType::Array),
            ));
            true
        }
    }
}

fn match_struct(
    name: &str,
    fields: &[crate::ast::FieldPattern],
    value: Value,
    types: Option<&ModuleTypes>,
    mut allocator: Option<&mut MatchAllocator<'_>>,
    bindings: &mut Vec<(String, Value)>,
) -> bool {
    if !value.is_obj_type(ObjType::Struct) {
        return false;
    }
    // SAFETY: The value tag was verified as ObjType::Struct, so it points to
    // a live ObjStruct.
    let instance = unsafe { &*value.as_obj().cast::<ObjStruct>() };
    if instance.ty.is_null() {
        return false;
    }
    // SAFETY: A non-null ObjStruct descriptor is a live ObjStructType.
    let descriptor = unsafe { &*instance.ty };
    if !descriptor_name_matches(descriptor.name, name) {
        return false;
    }
    let values = instance.fields();
    for field in fields {
        let Some(index) = struct_field_index(descriptor, &field.name) else {
            return false;
        };
        let Some(field_value) = values.get(index) else {
            return false;
        };
        if !match_pattern(
            &field.pattern,
            *field_value,
            types,
            allocator.as_deref_mut(),
            bindings,
        ) {
            return false;
        }
    }
    true
}

fn match_enum(
    type_name: &str,
    variant_name: &str,
    payload: &EnumPatternPayload,
    value: Value,
    types: Option<&ModuleTypes>,
    mut allocator: Option<&mut MatchAllocator<'_>>,
    bindings: &mut Vec<(String, Value)>,
) -> bool {
    if !value.is_obj_type(ObjType::Enum) {
        return false;
    }
    // SAFETY: The value tag was verified as ObjType::Enum, so it points to a
    // live ObjEnum.
    let instance = unsafe { &*value.as_obj().cast::<ObjEnum>() };
    if instance.ty.is_null() {
        return false;
    }
    // SAFETY: A non-null ObjEnum descriptor is a live ObjEnumType.
    let descriptor = unsafe { &*instance.ty };
    if !descriptor_name_matches(descriptor.name, type_name) {
        return false;
    }
    let Some(variant_index) = enum_variant_index(descriptor, variant_name) else {
        return false;
    };
    if instance.variant as usize != variant_index {
        return false;
    }
    let payload_values = instance.fields();
    match payload {
        EnumPatternPayload::Unit => payload_values.is_empty(),
        EnumPatternPayload::Tuple(elements) => {
            if elements.len() != payload_values.len() {
                return false;
            }
            for (element, field_value) in elements.iter().zip(payload_values) {
                if !match_pattern(
                    element,
                    *field_value,
                    types,
                    allocator.as_deref_mut(),
                    bindings,
                ) {
                    return false;
                }
            }
            true
        }
        EnumPatternPayload::Struct { fields, .. } => {
            for field in fields {
                let Some(index) = enum_field_index(descriptor, variant_index, &field.name) else {
                    return false;
                };
                let Some(field_value) = payload_values.get(index) else {
                    return false;
                };
                if !match_pattern(
                    &field.pattern,
                    *field_value,
                    types,
                    allocator.as_deref_mut(),
                    bindings,
                ) {
                    return false;
                }
            }
            true
        }
    }
}

fn descriptor_name_matches(name: *mut ObjString, expected: &str) -> bool {
    if name.is_null() {
        return false;
    }
    // SAFETY: A non-null descriptor name points to a live ObjString.
    let bytes = unsafe { (*name).as_bytes() };
    bytes == expected.as_bytes()
}

fn struct_field_index(descriptor: &ObjStructType, field_name: &str) -> Option<usize> {
    if descriptor.fields.is_null() {
        return None;
    }
    // SAFETY: `fields` is non-null with `field_count` FieldDesc entries.
    let fields =
        unsafe { core::slice::from_raw_parts(descriptor.fields, descriptor.field_count as usize) };
    fields.iter().position(|field| {
        if field.name.is_null() {
            return false;
        }
        // SAFETY: A non-null field name points to a live ObjString.
        let bytes = unsafe { (*field.name).as_bytes() };
        bytes == field_name.as_bytes()
    })
}

fn enum_variant_index(descriptor: &ObjEnumType, variant_name: &str) -> Option<usize> {
    if descriptor.variants.is_null() {
        return None;
    }
    // SAFETY: `variants` is non-null with `variant_count` VariantDesc entries.
    let variants = unsafe {
        core::slice::from_raw_parts(descriptor.variants, descriptor.variant_count as usize)
    };
    variants.iter().position(|variant| {
        if variant.name.is_null() {
            return false;
        }
        // SAFETY: A non-null variant name points to a live ObjString.
        let bytes = unsafe { (*variant.name).as_bytes() };
        bytes == variant_name.as_bytes()
    })
}

fn enum_field_index(
    descriptor: &ObjEnumType,
    variant_index: usize,
    field_name: &str,
) -> Option<usize> {
    if descriptor.variants.is_null() {
        return None;
    }
    // SAFETY: `variant_index` was located within `variant_count` entries.
    let variant = unsafe { &*descriptor.variants.add(variant_index) };
    if variant.fields.is_null() {
        return None;
    }
    // SAFETY: `fields` is non-null with `field_count` FieldDesc entries.
    let fields =
        unsafe { core::slice::from_raw_parts(variant.fields, variant.field_count as usize) };
    fields.iter().position(|field| {
        if field.name.is_null() {
            return false;
        }
        // SAFETY: A non-null field name points to a live ObjString.
        let bytes = unsafe { (*field.name).as_bytes() };
        bytes == field_name.as_bytes()
    })
}
