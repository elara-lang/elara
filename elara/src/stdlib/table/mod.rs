use core::fmt;

use crate::gc::GcAllocator;
use crate::status::ElaraStatus;
use crate::value::{
    GcHeader, InternPool, MapEntry, ObjArray, ObjTable, ObjType, TABLE_FLAG_FROZEN,
    TableError as ValueTableError, Value, table_contains, table_entries, table_freeze,
    table_from_entries, table_get_metatable, table_set, table_set_metatable,
};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TableError {
    pub status: ElaraStatus,
    pub message: String,
}

impl TableError {
    fn runtime(message: impl Into<String>) -> Self {
        Self {
            status: ElaraStatus::ErrRuntime,
            message: message.into(),
        }
    }

    fn oom() -> Self {
        Self {
            status: ElaraStatus::ErrOom,
            message: "Out of memory".to_string(),
        }
    }

    fn from_value_error(error: ValueTableError) -> Self {
        Self {
            status: error.status,
            message: error.message,
        }
    }
}

impl fmt::Display for TableError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(&self.message)
    }
}

impl std::error::Error for TableError {}

pub struct TableContext<'a> {
    pub alloc: &'a mut GcAllocator,
    pub all_objects: &'a mut *mut GcHeader,
    pub pool: &'a mut InternPool,
    pub gc_color: u8,
}

impl<'a> TableContext<'a> {
    pub fn new(
        alloc: &'a mut GcAllocator,
        all_objects: &'a mut *mut GcHeader,
        pool: &'a mut InternPool,
        gc_color: u8,
    ) -> Self {
        Self {
            alloc,
            all_objects,
            pool,
            gc_color,
        }
    }

    fn new_array(&mut self, values: &[Value]) -> Result<Value, TableError> {
        let alloc = &mut *self.alloc;
        let all_objects = &mut *self.all_objects;
        let Some(array) = ObjArray::from_values(alloc, all_objects, self.gc_color, values) else {
            return Err(TableError::oom());
        };
        Ok(Value::from_obj(array.cast::<GcHeader>(), ObjType::Array))
    }
}

#[derive(Debug, Default)]
pub struct TableModule;

impl TableModule {
    #[must_use]
    pub const fn new() -> Self {
        Self
    }

    fn check_arity(function: &str, args: &[Value], expected: usize) -> Result<(), TableError> {
        if args.len() == expected {
            return Ok(());
        }
        let argument = if expected == 1 {
            "argument"
        } else {
            "arguments"
        };
        Err(TableError::runtime(format!(
            "table.{function} expects {expected} {argument}"
        )))
    }

    fn table_argument(function: &str, value: Value) -> Result<Value, TableError> {
        if value.is_obj_type(ObjType::Table) {
            Ok(value)
        } else {
            Err(TableError::runtime(format!(
                "table.{function} expects a table"
            )))
        }
    }

    pub fn keys(
        &self,
        context: &mut TableContext<'_>,
        args: &[Value],
    ) -> Result<Value, TableError> {
        Self::check_arity("keys", args, 1)?;
        let table = Self::table_argument("keys", args[0])?;
        let entries = table_entries(table).map_err(TableError::from_value_error)?;
        let keys: Vec<Value> = entries.into_iter().map(|(key, _)| key).collect();
        context.new_array(&keys)
    }

    pub fn values(
        &self,
        context: &mut TableContext<'_>,
        args: &[Value],
    ) -> Result<Value, TableError> {
        Self::check_arity("values", args, 1)?;
        let table = Self::table_argument("values", args[0])?;
        let entries = table_entries(table).map_err(TableError::from_value_error)?;
        let values: Vec<Value> = entries.into_iter().map(|(_, value)| value).collect();
        context.new_array(&values)
    }

    pub fn clone(
        &self,
        context: &mut TableContext<'_>,
        args: &[Value],
    ) -> Result<Value, TableError> {
        Self::check_arity("clone", args, 1)?;
        let table = Self::table_argument("clone", args[0])?;
        let entries = table_entries(table).map_err(TableError::from_value_error)?;
        let cloned = table_from_entries(
            &entries,
            &mut *context.alloc,
            &mut *context.all_objects,
            context.gc_color,
        )
        .map_err(TableError::from_value_error)?;
        let metatable = table_get_metatable(table).map_err(TableError::from_value_error)?;
        if !metatable.is_nil() {
            table_set_metatable(cloned, metatable).map_err(TableError::from_value_error)?;
        }
        Ok(cloned)
    }

    pub fn set_metatable(&self, args: &[Value]) -> Result<Value, TableError> {
        Self::check_arity("set_metatable", args, 2)?;
        let table = Self::table_argument("set_metatable", args[0])?;
        table_set_metatable(table, args[1]).map_err(TableError::from_value_error)?;
        Ok(table)
    }

    pub fn get_metatable(&self, args: &[Value]) -> Result<Value, TableError> {
        Self::check_arity("get_metatable", args, 1)?;
        let table = Self::table_argument("get_metatable", args[0])?;
        table_get_metatable(table).map_err(TableError::from_value_error)
    }

    pub fn freeze(&self, args: &[Value]) -> Result<Value, TableError> {
        Self::check_arity("freeze", args, 1)?;
        let table = Self::table_argument("freeze", args[0])?;
        table_freeze(table).map_err(TableError::from_value_error)?;
        Ok(table)
    }

    pub fn is_frozen(&self, args: &[Value]) -> Result<Value, TableError> {
        Self::check_arity("is_frozen", args, 1)?;
        let table = Self::table_argument("is_frozen", args[0])?;
        let pointer = table.as_obj().cast::<ObjTable>();
        // SAFETY: `table_argument` verified this value is a live ObjTable.
        let frozen = unsafe { (*pointer).flags & TABLE_FLAG_FROZEN != 0 };
        Ok(Value::from_bool(frozen))
    }

    pub fn delete(
        &self,
        context: &mut TableContext<'_>,
        args: &[Value],
    ) -> Result<Value, TableError> {
        Self::check_arity("delete", args, 2)?;
        let table = Self::table_argument("delete", args[0])?;
        let key = args[1];
        let existed = table_contains(table, key).map_err(TableError::from_value_error)?;
        let mut invoke =
            |_: Value, _: &[Value]| -> Result<Value, ValueTableError> { Ok(Value::NIL) };
        table_set(table, key, Value::NIL, context.alloc, &mut invoke)
            .map_err(TableError::from_value_error)?;
        Ok(Value::from_bool(existed))
    }

    pub fn clear(&self, args: &[Value]) -> Result<Value, TableError> {
        Self::check_arity("clear", args, 1)?;
        let table = Self::table_argument("clear", args[0])?;
        let pointer = table.as_obj().cast::<ObjTable>();
        // SAFETY: `table_argument` verified this value is a live ObjTable.
        unsafe {
            let table = &mut *pointer;
            if table.flags & TABLE_FLAG_FROZEN != 0 {
                return Err(TableError::runtime("Cannot modify frozen table"));
            }
            if table.count > 0 {
                if !table.entries.is_null() {
                    let capacity = table.mask as usize + 1;
                    for slot in 0..capacity {
                        *table.entries.add(slot) = MapEntry::EMPTY;
                    }
                }
                table.count = 0;
                table.version = table.version.wrapping_add(1);
            }
        }
        Ok(Value::NIL)
    }
}
