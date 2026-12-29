use core::ptr::NonNull;

use crate::ast::{BinaryOp, UnaryOp};
use crate::gc::{gc_barrier_back_val, gc_barrier_forward};
use crate::status::ElaraStatus;
use crate::types::value_type_name;
use crate::value::{
    GcHeader, ObjEnum, ObjEnumType, ObjString, ObjStruct, ObjStructType, ObjTable, ObjTuple,
    ObjType, TableError, Value, array_contains, array_get, array_len, array_set, metamethods,
    table_contains, table_get, table_len, table_set,
};

use super::RaisedError;
use super::runtime::Vm;

fn map_array_error(error: crate::value::ArrayError) -> RaisedError {
    RaisedError::at(error.status, error.message, Value::NIL)
}

fn map_table_error(error: TableError) -> RaisedError {
    RaisedError::at(error.status, error.message, Value::NIL)
}

fn binary_symbol(op: BinaryOp) -> &'static str {
    match op {
        BinaryOp::Add => "+",
        BinaryOp::Sub => "-",
        BinaryOp::Mul => "*",
        BinaryOp::Div => "/",
        BinaryOp::Mod => "%",
        BinaryOp::Pow => "**",
        BinaryOp::BitAnd => "&",
        BinaryOp::BitOr => "|",
        BinaryOp::BitXor => "^",
        BinaryOp::Shl => "<<",
        BinaryOp::Shr => ">>",
        BinaryOp::In => "in",
        BinaryOp::Eq => "==",
        BinaryOp::Ne => "!=",
        BinaryOp::Lt => "<",
        BinaryOp::Le => "<=",
        BinaryOp::Gt => ">",
        BinaryOp::Ge => ">=",
        BinaryOp::And => "and",
        BinaryOp::Or => "or",
        BinaryOp::NullCoalesce => "??",
    }
}

fn unary_symbol(op: UnaryOp) -> &'static str {
    match op {
        UnaryOp::Neg => "-",
        UnaryOp::Not => "not",
        UnaryOp::BitNot => "~",
        UnaryOp::Len => "#",
    }
}

fn number_f64(value: Value) -> Option<f64> {
    if value.is_int() {
        value.to_i64().map(|integer| integer as f64)
    } else if value.is_float() {
        Some(value.as_f64())
    } else {
        None
    }
}

fn string_bytes(value: Value) -> Option<Vec<u8>> {
    if !value.is_obj_type(ObjType::String) {
        return None;
    }
    // SAFETY: The value tag was verified as ObjType::String.
    let pointer = value.as_obj().cast::<ObjString>();
    Some(unsafe { (*pointer).as_bytes().to_vec() })
}

fn object_string_bytes(pointer: *mut ObjString) -> Vec<u8> {
    if pointer.is_null() {
        return b"<none>".to_vec();
    }
    // SAFETY: Non-null descriptor name pointers reference live ObjString cells.
    unsafe { (*pointer).as_bytes().to_vec() }
}

fn type_name(pointer: *mut ObjString) -> String {
    String::from_utf8_lossy(&object_string_bytes(pointer)).into_owned()
}

impl Vm<'_> {
    pub(super) fn runtime_error(&self, message: impl Into<String>) -> RaisedError {
        RaisedError::runtime(message, Value::NIL)
    }

    pub(super) fn integer_value(&mut self, value: i64) -> Result<Value, RaisedError> {
        if Value::fits_i48(value) {
            return Ok(Value::from_i48(value));
        }
        self.allocate_boxed_value(value)
    }

    pub(super) fn is_callable(&self, value: Value) -> bool {
        match value.obj_type() {
            Some(ObjType::Closure | ObjType::NativeFn) => true,
            Some(ObjType::Table) => {
                metamethods::lookup_metamethod(value, "__call").is_some_and(|call| {
                    matches!(call.obj_type(), Some(ObjType::Closure | ObjType::NativeFn))
                })
            }
            _ => false,
        }
    }

    pub(super) fn binary_value(
        &mut self,
        op: BinaryOp,
        left: Value,
        right: Value,
    ) -> Result<Value, RaisedError> {
        match op {
            BinaryOp::Add => {
                if let (Some(left_string), Some(right_string)) =
                    (string_bytes(left), string_bytes(right))
                {
                    let mut bytes = left_string;
                    bytes.extend_from_slice(&right_string);
                    return self.new_string(&bytes);
                }
                if left.is_int() && right.is_int() {
                    let (Some(left), Some(right)) = (left.to_i64(), right.to_i64()) else {
                        return Err(self.binary_error(op, left, right));
                    };
                    return self.integer_value(left.wrapping_add(right));
                }
                if left.is_number() && right.is_number() {
                    let (Some(left), Some(right)) = (number_f64(left), number_f64(right)) else {
                        return Err(self.binary_error(op, left, right));
                    };
                    return Ok(Value::from_f64(left + right));
                }
            }
            BinaryOp::Sub | BinaryOp::Mul => {
                if left.is_int() && right.is_int() {
                    let (Some(left), Some(right)) = (left.to_i64(), right.to_i64()) else {
                        return Err(self.binary_error(op, left, right));
                    };
                    let result = if op == BinaryOp::Sub {
                        left.wrapping_sub(right)
                    } else {
                        left.wrapping_mul(right)
                    };
                    return self.integer_value(result);
                }
                if left.is_number() && right.is_number() {
                    let (Some(left), Some(right)) = (number_f64(left), number_f64(right)) else {
                        return Err(self.binary_error(op, left, right));
                    };
                    let result = if op == BinaryOp::Sub {
                        left - right
                    } else {
                        left * right
                    };
                    return Ok(Value::from_f64(result));
                }
            }
            BinaryOp::Div => {
                if left.is_number() && right.is_number() {
                    let (Some(left), Some(right)) = (number_f64(left), number_f64(right)) else {
                        return Err(self.binary_error(op, left, right));
                    };
                    return Ok(Value::from_f64(left / right));
                }
            }
            BinaryOp::Mod => {
                if left.is_int() && right.is_int() {
                    let (Some(left), Some(right)) = (left.to_i64(), right.to_i64()) else {
                        return Err(self.binary_error(op, left, right));
                    };
                    if right == 0 {
                        return Err(self.runtime_error("Modulo by zero"));
                    }
                    return self.integer_value(left.wrapping_rem(right));
                }
                if left.is_number() && right.is_number() {
                    let (Some(left), Some(right)) = (number_f64(left), number_f64(right)) else {
                        return Err(self.binary_error(op, left, right));
                    };
                    if right == 0.0 {
                        return Err(self.runtime_error("Modulo by zero"));
                    }
                    return Ok(Value::from_f64(left % right));
                }
            }
            BinaryOp::Pow => {
                if left.is_number() && right.is_number() {
                    let (Some(left), Some(right)) = (number_f64(left), number_f64(right)) else {
                        return Err(self.binary_error(op, left, right));
                    };
                    return Ok(Value::from_f64(left.powf(right)));
                }
            }
            BinaryOp::BitAnd
            | BinaryOp::BitOr
            | BinaryOp::BitXor
            | BinaryOp::Shl
            | BinaryOp::Shr => {
                if !left.is_int() || !right.is_int() {
                    return Err(self.binary_error(op, left, right));
                }
                let (Some(left), Some(right)) = (left.to_i64(), right.to_i64()) else {
                    return Err(self.binary_error(op, left, right));
                };
                let result = match op {
                    BinaryOp::BitAnd => left & right,
                    BinaryOp::BitOr => left | right,
                    BinaryOp::BitXor => left ^ right,
                    BinaryOp::Shl => left.wrapping_shl((right & 63) as u32),
                    BinaryOp::Shr => left.wrapping_shr((right & 63) as u32),
                    _ => unreachable!(),
                };
                return self.integer_value(result);
            }
            BinaryOp::Eq => return Ok(Value::from_bool(self.equal_value(left, right)?)),
            BinaryOp::Ne => return Ok(Value::from_bool(!self.equal_value(left, right)?)),
            BinaryOp::Lt => {
                return Ok(Value::from_bool(self.compare_value(
                    BinaryOp::Lt,
                    left,
                    right,
                )?));
            }
            BinaryOp::Le => {
                return Ok(Value::from_bool(self.compare_value(
                    BinaryOp::Le,
                    left,
                    right,
                )?));
            }
            BinaryOp::Gt => {
                return Ok(Value::from_bool(self.compare_value(
                    BinaryOp::Lt,
                    right,
                    left,
                )?));
            }
            BinaryOp::Ge => {
                return Ok(Value::from_bool(self.compare_value(
                    BinaryOp::Le,
                    right,
                    left,
                )?));
            }
            BinaryOp::In => return self.in_value(left, right).map(Value::from_bool),
            BinaryOp::And => return Ok(if left.is_truthy() { right } else { left }),
            BinaryOp::Or => return Ok(if left.is_truthy() { left } else { right }),
            BinaryOp::NullCoalesce => return Ok(if left.is_nil() { right } else { left }),
        }
        if let Some((callee, args)) =
            metamethods::binary_metamethod(left, right, metamethod_name(op))
        {
            return self.call_value(callee, &args);
        }
        Err(self.binary_error(op, left, right))
    }

    fn binary_error(&self, op: BinaryOp, left: Value, right: Value) -> RaisedError {
        self.runtime_error(format!(
            "Attempt to perform '{}' on {} and {}",
            binary_symbol(op),
            value_type_name(left),
            value_type_name(right)
        ))
    }

    pub(super) fn unary_value(&mut self, op: UnaryOp, value: Value) -> Result<Value, RaisedError> {
        match op {
            UnaryOp::Not => Ok(Value::from_bool(!value.is_truthy())),
            UnaryOp::Neg => {
                if value.is_int() {
                    let Some(integer) = value.to_i64() else {
                        return Err(self.unary_error(op, value));
                    };
                    return self.integer_value(integer.wrapping_neg());
                }
                if value.is_float() {
                    return Ok(Value::from_f64(-value.as_f64()));
                }
                if let Some(callee) = metamethods::lookup_metamethod(value, "__unm") {
                    return self.call_value(callee, &[value]);
                }
                Err(self.unary_error(op, value))
            }
            UnaryOp::BitNot => {
                if value.is_int() {
                    let Some(integer) = value.to_i64() else {
                        return Err(self.unary_error(op, value));
                    };
                    return self.integer_value(!integer);
                }
                Err(self.unary_error(op, value))
            }
            UnaryOp::Len => self.length_value(value),
        }
    }

    fn unary_error(&self, op: UnaryOp, value: Value) -> RaisedError {
        self.runtime_error(format!(
            "Attempt to perform '{}' on {}",
            unary_symbol(op),
            value_type_name(value)
        ))
    }

    fn length_value(&mut self, value: Value) -> Result<Value, RaisedError> {
        if let Some(callee) = metamethods::lookup_metamethod(value, "__len") {
            let result = self.call_value(callee, &[value])?;
            if !result.is_int() {
                return Err(self.runtime_error("__len must return an int"));
            }
            return Ok(result);
        }
        if value.is_obj_type(ObjType::String) {
            // SAFETY: The value tag was verified as ObjType::String.
            let bytes = unsafe { (*value.as_obj().cast::<ObjString>()).as_bytes() };
            return Ok(Value::from_i48(bytes.len() as i64));
        }
        if value.is_obj_type(ObjType::Array) {
            return array_len(value).map_err(map_array_error);
        }
        if value.is_obj_type(ObjType::Table) {
            return table_len(value).map_err(map_table_error);
        }
        Err(self.runtime_error(format!(
            "Attempt to get length of {}",
            value_type_name(value)
        )))
    }

    pub(super) fn concat_strings(&mut self, values: &[Value]) -> Result<Value, RaisedError> {
        let mut bytes = Vec::new();
        for value in values {
            let Some(part) = string_bytes(*value) else {
                return Err(self.runtime_error(format!(
                    "Attempt to perform '+' on {} and string",
                    value_type_name(*value)
                )));
            };
            bytes.extend_from_slice(&part);
        }
        self.new_string(&bytes)
    }

    pub(super) fn get_index(
        &mut self,
        container: Value,
        index: Value,
    ) -> Result<Value, RaisedError> {
        if container.is_obj_type(ObjType::Array) {
            return array_get(container, index).map_err(map_array_error);
        }
        if container.is_obj_type(ObjType::Tuple) {
            if !index.is_int() {
                return Err(self.runtime_error(format!(
                    "Tuple index must be an int, got {}",
                    value_type_name(index)
                )));
            }
            let offset = index.to_i64().unwrap_or(0);
            let pointer = container.as_obj().cast::<ObjTuple>();
            // SAFETY: The value tag was verified as ObjType::Tuple.
            let tuple = unsafe { &*pointer };
            if offset < 0 || offset >= i64::from(tuple.len) {
                return Ok(Value::NIL);
            }
            return Ok(tuple.values()[offset as usize]);
        }
        if container.is_obj_type(ObjType::Table) {
            return self.table_get_value(container, index, 0);
        }
        if container.is_obj_type(ObjType::String) {
            if !index.is_int() {
                return Err(self.runtime_error(format!(
                    "String index must be an int, got {}",
                    value_type_name(index)
                )));
            }
            let offset = index.to_i64().unwrap_or(0);
            let pointer = container.as_obj().cast::<ObjString>();
            // SAFETY: The value tag was verified as ObjType::String.
            let string = unsafe { &*pointer };
            let alloc = &mut *self.alloc;
            let all_objects = &mut *self.all_objects;
            let Some(value) =
                self.pool
                    .index_byte(alloc, all_objects, self.gc_color, string, offset)
            else {
                return Err(RaisedError::at(
                    ElaraStatus::ErrOom,
                    "Out of memory",
                    Value::NIL,
                ));
            };
            return Ok(value);
        }
        Err(self.runtime_error(format!("Attempt to index {}", value_type_name(container))))
    }

    pub(super) fn set_index(
        &mut self,
        container: Value,
        index: Value,
        value: Value,
    ) -> Result<(), RaisedError> {
        if container.is_obj_type(ObjType::Array) {
            let alloc = &mut *self.alloc;
            return array_set(container, index, value, alloc).map_err(map_array_error);
        }
        if container.is_obj_type(ObjType::Table) {
            return self.table_set_value(container, index, value);
        }
        if container.is_obj_type(ObjType::String) {
            return Err(self.runtime_error("Cannot modify string"));
        }
        Err(self.runtime_error(format!("Attempt to index {}", value_type_name(container))))
    }

    fn table_get_value(
        &mut self,
        table: Value,
        key: Value,
        depth: usize,
    ) -> Result<Value, RaisedError> {
        if table_contains(table, key).map_err(map_table_error)? {
            let mut noop = |_: Value, _: &[Value]| -> Result<Value, TableError> { Ok(Value::NIL) };
            return table_get(table, key, &mut noop).map_err(map_table_error);
        }
        if let Some(index) = metamethods::lookup_metamethod(table, "__index") {
            if index.is_obj_type(ObjType::Table) {
                if depth >= 100 {
                    return Err(self.runtime_error("Metatable chain too deep"));
                }
                return self.table_get_value(index, key, depth + 1);
            }
            if self.is_callable(index) {
                return self.call_value(index, &[table, key]);
            }
            return Err(self.runtime_error("__index must be a table or function"));
        }
        Ok(Value::NIL)
    }

    fn table_set_value(
        &mut self,
        table: Value,
        key: Value,
        value: Value,
    ) -> Result<(), RaisedError> {
        let exists = table_contains(table, key).map_err(map_table_error)?;
        if !exists {
            if let Some(newindex) = metamethods::lookup_metamethod(table, "__newindex") {
                if newindex.is_obj_type(ObjType::Table) {
                    return self.table_set_value(newindex, key, value);
                }
                if self.is_callable(newindex) {
                    let _ = self.call_value(newindex, &[table, key, value])?;
                    return Ok(());
                }
                return Err(self.runtime_error("__newindex must be a table or function"));
            }
        }
        let mut noop = |_: Value, _: &[Value]| -> Result<Value, TableError> { Ok(Value::NIL) };
        let alloc = &mut *self.alloc;
        table_set(table, key, value, alloc, &mut noop).map_err(map_table_error)
    }

    pub(super) fn get_field(&mut self, object: Value, name: &[u8]) -> Result<Value, RaisedError> {
        if object.is_obj_type(ObjType::Table) {
            let key = self.new_string(name)?;
            return self.table_get_value(object, key, 0);
        }
        if object.is_obj_type(ObjType::Struct) {
            let instance = object.as_obj().cast::<ObjStruct>();
            // SAFETY: The value tag was verified as ObjType::Struct.
            let (ty, fields) = unsafe {
                let instance = &*instance;
                (instance.ty, instance.fields().to_vec())
            };
            if ty.is_null() {
                return Err(self.runtime_error("Unknown field"));
            }
            // SAFETY: Descriptor pointer is live for the struct instance.
            let descriptor = unsafe { &*ty };
            for (index, value) in fields
                .iter()
                .enumerate()
                .take(descriptor.field_count as usize)
            {
                // SAFETY: `index < field_count` and fields owns that many entries.
                let field = unsafe { &*descriptor.fields.add(index) };
                if object_string_bytes(field.name) == name {
                    return Ok(*value);
                }
            }
            let type_name = type_name(descriptor.name);
            let field_name = String::from_utf8_lossy(name);
            return Err(self.runtime_error(format!(
                "Unknown field '{field_name}' for type '{type_name}'"
            )));
        }
        if object.is_obj_type(ObjType::Enum) {
            let instance = object.as_obj().cast::<ObjEnum>();
            // SAFETY: The value tag was verified as ObjType::Enum.
            let (ty, variant, fields) = unsafe {
                let instance = &*instance;
                (instance.ty, instance.variant, instance.fields().to_vec())
            };
            if ty.is_null() {
                return Err(self.runtime_error("Unknown field"));
            }
            // SAFETY: Descriptor pointer is live for the enum instance.
            let descriptor = unsafe { &*ty };
            if variant < descriptor.variant_count as u32 && !descriptor.variants.is_null() {
                // SAFETY: `variant < variant_count` and variants owns the entries.
                let variant_desc = unsafe { &*descriptor.variants.add(variant as usize) };
                for (index, value) in fields
                    .iter()
                    .enumerate()
                    .take(variant_desc.field_count as usize)
                {
                    // SAFETY: `index < field_count`.
                    let field = unsafe { &*variant_desc.fields.add(index) };
                    if object_string_bytes(field.name) == name {
                        return Ok(*value);
                    }
                }
            }
            let type_name = type_name(descriptor.name);
            let field_name = String::from_utf8_lossy(name);
            return Err(self.runtime_error(format!(
                "Unknown field '{field_name}' for type '{type_name}'"
            )));
        }
        Err(self.runtime_error(format!("Attempt to index {}", value_type_name(object))))
    }

    pub(super) fn set_field(
        &mut self,
        object: Value,
        name: &[u8],
        value: Value,
    ) -> Result<(), RaisedError> {
        if object.is_obj_type(ObjType::Table) {
            let key = self.new_string(name)?;
            return self.table_set_value(object, key, value);
        }
        if object.is_obj_type(ObjType::Struct) {
            let pointer = object.as_obj().cast::<ObjStruct>();
            // SAFETY: The value tag was verified as ObjType::Struct.
            let (ty, field_index) = unsafe {
                let instance = &mut *pointer;
                if instance.ty.is_null() {
                    return Err(RaisedError::runtime("Unknown field", Value::NIL));
                }
                let descriptor = &*instance.ty;
                let mut found = None;
                for index in 0..descriptor.field_count as usize {
                    let field = &*descriptor.fields.add(index);
                    if object_string_bytes(field.name) == name {
                        found = Some(index);
                        break;
                    }
                }
                (instance.ty, found)
            };
            let Some(index) = field_index else {
                // SAFETY: Descriptor pointer was checked above.
                let type_name = unsafe { type_name((*ty).name) };
                let field_name = String::from_utf8_lossy(name);
                return Err(self.runtime_error(format!(
                    "Unknown field '{field_name}' for type '{type_name}'"
                )));
            };
            // SAFETY: Descriptor pointer was checked above and index < field_count.
            let field_type = unsafe { (*(*ty).fields.add(index)).ty };
            if let Err(message) = super::type_ops::validate_field_type(value, field_type) {
                return Err(self.runtime_error(message));
            }
            // SAFETY: The value is a live ObjStruct and index < field_count.
            unsafe {
                let instance = &mut *pointer;
                instance.fields_mut()[index] = value;
                gc_barrier_back_val(object.as_obj(), value);
            }
            return Ok(());
        }
        if object.is_obj_type(ObjType::Enum) {
            let pointer = object.as_obj().cast::<ObjEnum>();
            // SAFETY: The value tag was verified as ObjType::Enum.
            let (ty, variant, field_index) = unsafe {
                let instance = &mut *pointer;
                if instance.ty.is_null() {
                    return Err(RaisedError::runtime("Unknown field", Value::NIL));
                }
                let descriptor = &*instance.ty;
                let mut found = None;
                if instance.variant < descriptor.variant_count as u32
                    && !descriptor.variants.is_null()
                {
                    let variant_desc = &*descriptor.variants.add(instance.variant as usize);
                    for index in 0..variant_desc.field_count as usize {
                        let field = &*variant_desc.fields.add(index);
                        if object_string_bytes(field.name) == name {
                            found = Some(index);
                            break;
                        }
                    }
                }
                (instance.ty, instance.variant, found)
            };
            let Some(index) = field_index else {
                // SAFETY: Descriptor pointer was checked above.
                let type_name = unsafe { type_name((*ty).name) };
                let field_name = String::from_utf8_lossy(name);
                return Err(self.runtime_error(format!(
                    "Unknown field '{field_name}' for type '{type_name}'"
                )));
            };
            // SAFETY: The descriptor pointer is live and index is within variant fields.
            let field_type = unsafe {
                let descriptor = &*ty;
                let variant_desc = &*descriptor.variants.add(variant as usize);
                (*variant_desc.fields.add(index)).ty
            };
            if let Err(message) = super::type_ops::validate_field_type(value, field_type) {
                return Err(self.runtime_error(message));
            }
            // SAFETY: The value is a live ObjEnum and index is within payload.
            unsafe {
                let instance = &mut *pointer;
                instance.fields_mut()[index] = value;
                gc_barrier_back_val(object.as_obj(), value);
            }
            return Ok(());
        }
        Err(self.runtime_error(format!("Attempt to index {}", value_type_name(object))))
    }

    pub(super) fn resolve_method(
        &mut self,
        receiver: Value,
        name: &[u8],
    ) -> Result<Value, RaisedError> {
        let methods = if receiver.is_obj_type(ObjType::Struct) {
            // SAFETY: The value tag was verified as ObjType::Struct.
            let instance = unsafe { &*receiver.as_obj().cast::<ObjStruct>() };
            if !instance.ty.is_null() {
                // SAFETY: The descriptor pointer is live.
                let descriptor = unsafe { &*instance.ty };
                Some((descriptor.methods, descriptor.name))
            } else {
                None
            }
        } else if receiver.is_obj_type(ObjType::Enum) {
            // SAFETY: The value tag was verified as ObjType::Enum.
            let instance = unsafe { &*receiver.as_obj().cast::<ObjEnum>() };
            if !instance.ty.is_null() {
                // SAFETY: The descriptor pointer is live.
                let descriptor = unsafe { &*instance.ty };
                Some((descriptor.methods, descriptor.name))
            } else {
                None
            }
        } else {
            None
        };
        if let Some((methods, descriptor_name)) = methods {
            let type_name = type_name(descriptor_name);
            if !methods.is_null() {
                let Some(pointer) = NonNull::new(methods.cast::<GcHeader>()) else {
                    return Err(self.runtime_error("Unknown method"));
                };
                let table = Value::from_obj(pointer, ObjType::Table);
                let name_string = String::from_utf8_lossy(name).into_owned();
                if let Some(method) =
                    crate::value::table_get_named(table, &name_string).map_err(map_table_error)?
                {
                    return Ok(method);
                }
            }
            let method_name = String::from_utf8_lossy(name);
            return Err(self.runtime_error(format!(
                "Unknown method '{method_name}' on type '{type_name}'"
            )));
        }
        if receiver.is_obj_type(ObjType::Table) {
            return self.get_field(receiver, name);
        }
        if receiver.is_obj_type(ObjType::Array) {
            let method_name = String::from_utf8_lossy(name).into_owned();
            if let Some(index) = crate::compiler::ARRAY_METHODS
                .iter()
                .position(|candidate| *candidate == method_name)
            {
                let native_name = format!("array.{method_name}");
                return self.new_native(
                    &native_name,
                    super::array_methods::array_method_native,
                    index,
                );
            }
            return Err(
                self.runtime_error(format!("Attempt to call method '{method_name}' on array"))
            );
        }
        let method_name = String::from_utf8_lossy(name);
        Err(self.runtime_error(format!(
            "Attempt to call method '{method_name}' on {}",
            value_type_name(receiver)
        )))
    }

    pub(super) fn register_method(
        &mut self,
        receiver: Value,
        name: &[u8],
        method: Value,
    ) -> Result<(), RaisedError> {
        let methods_ptr = if receiver.is_obj_type(ObjType::StructType) {
            let pointer = receiver.as_obj().cast::<ObjStructType>();
            // SAFETY: The value tag was verified as ObjType::StructType.
            unsafe { &mut (*pointer).methods as *mut *mut ObjTable }
        } else if receiver.is_obj_type(ObjType::EnumType) {
            let pointer = receiver.as_obj().cast::<ObjEnumType>();
            // SAFETY: The value tag was verified as ObjType::EnumType.
            unsafe { &mut (*pointer).methods as *mut *mut ObjTable }
        } else {
            return self.set_field(receiver, name, method);
        };
        // SAFETY: The pointer points into a live descriptor's methods field.
        let methods = unsafe { *methods_ptr };
        let methods_value = if methods.is_null() {
            let table = self.new_table(&[])?;
            let pointer = table.as_obj().cast::<ObjTable>();
            // SAFETY: `methods_ptr` points into the live descriptor.
            unsafe {
                *methods_ptr = pointer;
                gc_barrier_forward(receiver.as_obj(), table);
            }
            table
        } else {
            // SAFETY: Non-null methods pointer references a live ObjTable.
            Value::from_obj(
                NonNull::new(methods.cast::<GcHeader>()).expect("non-null"),
                ObjType::Table,
            )
        };
        let key = self.new_string(name)?;
        // SAFETY: `methods_value` is a live table and `method` a live Value.
        unsafe {
            gc_barrier_forward(methods_value.as_obj(), method);
        }
        self.table_set_value(methods_value, key, method)
    }

    pub(super) fn in_value(
        &mut self,
        element: Value,
        container: Value,
    ) -> Result<bool, RaisedError> {
        if container.is_obj_type(ObjType::String) {
            let Some(needle) = string_bytes(element) else {
                return Err(self.in_error(element, container));
            };
            let haystack = string_bytes(container).unwrap_or_default();
            if needle.is_empty() {
                return Ok(true);
            }
            return Ok(haystack
                .windows(needle.len())
                .any(|window| window == needle.as_slice()));
        }
        if container.is_obj_type(ObjType::Array) {
            return array_contains(container, element).map_err(map_array_error);
        }
        if container.is_obj_type(ObjType::Table) {
            return table_contains(container, element).map_err(map_table_error);
        }
        Err(self.in_error(element, container))
    }

    fn in_error(&self, element: Value, container: Value) -> RaisedError {
        self.runtime_error(format!(
            "Attempt to use 'in' with {} and {}",
            value_type_name(element),
            value_type_name(container)
        ))
    }

    pub(super) fn equal_value(&mut self, left: Value, right: Value) -> Result<bool, RaisedError> {
        let left_table = left.is_obj_type(ObjType::Table);
        let right_table = right.is_obj_type(ObjType::Table);
        if left_table || right_table {
            if !(left_table && right_table) {
                return Ok(false);
            }
            if let Some(metamethod) = metamethods::lookup_metamethod(left, "__eq")
                .or_else(|| metamethods::lookup_metamethod(right, "__eq"))
            {
                let result = self.call_value(metamethod, &[left, right])?;
                return Ok(result.is_truthy());
            }
            return Ok(left.val_equal(right));
        }
        if let Some((metamethod, args)) = metamethods::binary_metamethod(left, right, "__eq") {
            let result = self.call_value(metamethod, &args)?;
            return Ok(result.is_truthy());
        }
        Ok(left.val_equal(right))
    }

    pub(super) fn compare_value(
        &mut self,
        op: BinaryOp,
        left: Value,
        right: Value,
    ) -> Result<bool, RaisedError> {
        if let Some(result) = native_compare(op, left, right) {
            return Ok(result);
        }
        if op == BinaryOp::Le
            && let Some((metamethod, args)) = metamethods::binary_metamethod(right, left, "__lt")
        {
            let result = self.call_value(metamethod, &args)?;
            return Ok(!result.is_truthy());
        }
        let name = if op == BinaryOp::Lt { "__lt" } else { "__le" };
        if let Some((metamethod, args)) = metamethods::binary_metamethod(left, right, name) {
            let result = self.call_value(metamethod, &args)?;
            return Ok(result.is_truthy());
        }
        Err(self.runtime_error(format!(
            "Attempt to compare {} and {}",
            value_type_name(left),
            value_type_name(right)
        )))
    }
}

fn native_compare(op: BinaryOp, left: Value, right: Value) -> Option<bool> {
    if left.is_number() && right.is_number() {
        if let (Some(left_int), Some(right_int)) = (left.to_i64(), right.to_i64()) {
            return Some(match op {
                BinaryOp::Lt => left_int < right_int,
                BinaryOp::Le => left_int <= right_int,
                _ => false,
            });
        }
        let left = number_f64(left)?;
        let right = number_f64(right)?;
        if left.is_nan() || right.is_nan() {
            return Some(false);
        }
        return Some(match op {
            BinaryOp::Lt => left < right,
            BinaryOp::Le => left <= right,
            _ => false,
        });
    }
    if let (Some(left_bytes), Some(right_bytes)) = (string_bytes(left), string_bytes(right)) {
        return Some(match op {
            BinaryOp::Lt => left_bytes < right_bytes,
            BinaryOp::Le => left_bytes <= right_bytes,
            _ => false,
        });
    }
    if left.is_bool() && right.is_bool() {
        let left = left.as_bool();
        let right = right.as_bool();
        return Some(match op {
            BinaryOp::Lt => !left && right,
            BinaryOp::Le => !left || right,
            _ => false,
        });
    }
    None
}

fn metamethod_name(op: BinaryOp) -> &'static str {
    match op {
        BinaryOp::Add => "__add",
        BinaryOp::Sub => "__sub",
        BinaryOp::Mul => "__mul",
        BinaryOp::Div => "__div",
        BinaryOp::Mod => "__mod",
        BinaryOp::Pow => "__pow",
        BinaryOp::Eq => "__eq",
        BinaryOp::Lt => "__lt",
        BinaryOp::Le => "__le",
        _ => "__unknown",
    }
}
