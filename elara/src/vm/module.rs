use core::fmt;
use std::collections::BTreeMap;

use crate::compiler::{is_intrinsic_module, normalize_module_key};
use crate::status::ElaraStatus;
use crate::value::{ObjTable, ObjType, Value, table_freeze, table_get_named};

pub const MODULE_LOADING_SENTINEL: u64 = 0x7FFF_0000_0000_0001;
pub const MODULE_LOADING_SENTINEL_VALUE: Value = Value(MODULE_LOADING_SENTINEL);

pub const ELARA_CAP_MATH: u32 = 1 << 0;
pub const ELARA_CAP_STRING: u32 = 1 << 1;
pub const ELARA_CAP_TABLE: u32 = 1 << 2;
pub const ELARA_CAP_BIT: u32 = 1 << 3;
pub const ELARA_CAP_SYS_ENV: u32 = 1 << 4;
pub const ELARA_CAP_STDIO: u32 = 1 << 5;
pub const ELARA_CAP_NATIVE: u32 = 1 << 6;
pub const ELARA_CAP_SAFE_DEFAULT: u32 =
    ELARA_CAP_MATH | ELARA_CAP_STRING | ELARA_CAP_TABLE | ELARA_CAP_BIT;
pub const ELARA_CAP_ALL: u32 = u32::MAX;
pub const ELARA_CAP_SANDBOX: u32 = ELARA_CAP_SAFE_DEFAULT | ELARA_CAP_STDIO;
pub const ELARA_CAP_EMBEDDED_DEFAULT: u32 = ELARA_CAP_SANDBOX | ELARA_CAP_SYS_ENV;
pub const ELARA_CAP_CLI_DEFAULT: u32 = ELARA_CAP_ALL;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ModuleError {
    pub status: ElaraStatus,
    pub message: String,
}

impl ModuleError {
    #[must_use]
    pub fn module(message: impl Into<String>) -> Self {
        Self {
            status: ElaraStatus::ErrModule,
            message: message.into(),
        }
    }

    #[must_use]
    pub fn not_found(key: &str) -> Self {
        Self::module(format!("Module not found: '{key}'"))
    }

    fn from_table_error(error: crate::value::TableError) -> Self {
        Self {
            status: error.status,
            message: error.message,
        }
    }
}

impl fmt::Display for ModuleError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(&self.message)
    }
}

impl std::error::Error for ModuleError {}

pub trait RuntimeModuleLoader {
    fn load(&mut self, key: &str, cache: &mut ModuleCache) -> Result<Value, ModuleError>;
}

impl<F> RuntimeModuleLoader for F
where
    F: FnMut(&str, &mut ModuleCache) -> Result<Value, ModuleError>,
{
    fn load(&mut self, key: &str, cache: &mut ModuleCache) -> Result<Value, ModuleError> {
        self(key, cache)
    }
}

pub struct ModuleCache {
    entries: BTreeMap<String, Value>,
    intrinsics: BTreeMap<String, Value>,
    capabilities: u32,
}

impl ModuleCache {
    #[must_use]
    pub fn new(capabilities: u32) -> Self {
        Self {
            entries: BTreeMap::new(),
            intrinsics: BTreeMap::new(),
            capabilities,
        }
    }

    #[must_use]
    pub const fn capabilities(&self) -> u32 {
        self.capabilities
    }

    pub fn set_capabilities(&mut self, capabilities: u32) {
        self.capabilities = capabilities;
    }

    pub fn register_intrinsic(
        &mut self,
        key: impl AsRef<str>,
        exports: Value,
    ) -> Result<&mut Self, ModuleError> {
        if !exports.is_obj_type(ObjType::Table) {
            return Err(ModuleError::module(
                "Module did not return an exports table",
            ));
        }
        table_freeze(exports).map_err(ModuleError::from_table_error)?;
        let key = normalize_module_key(key.as_ref());
        self.intrinsics.insert(key, exports);
        Ok(self)
    }

    #[must_use]
    pub fn cached(&self, specifier: &str) -> Option<Value> {
        let key = normalize_module_key(specifier);
        self.entries.get(&key).copied()
    }

    #[must_use]
    pub fn gc_values(&self) -> Vec<Value> {
        self.entries
            .values()
            .chain(self.intrinsics.values())
            .copied()
            .collect()
    }

    pub fn op_import(
        &mut self,
        specifier: &str,
        loader: &mut dyn RuntimeModuleLoader,
    ) -> Result<Value, ModuleError> {
        self.load_module(specifier, loader)
    }

    pub fn op_import_key(
        &mut self,
        key: &str,
        loader: &mut dyn RuntimeModuleLoader,
    ) -> Result<Value, ModuleError> {
        self.load_module_key(key, loader)
    }

    pub fn intrinsic_module(&mut self, key: &str) -> Result<Value, ModuleError> {
        let key = normalize_module_key(key);
        if !is_intrinsic_module(&key) {
            return Err(ModuleError::not_found(&key));
        }
        self.load_intrinsic(&key)
    }

    pub fn load_module(
        &mut self,
        specifier: &str,
        loader: &mut dyn RuntimeModuleLoader,
    ) -> Result<Value, ModuleError> {
        let key = normalize_module_key(specifier);
        self.load_module_key(&key, loader)
    }

    pub(crate) fn load_module_key(
        &mut self,
        key: &str,
        loader: &mut dyn RuntimeModuleLoader,
    ) -> Result<Value, ModuleError> {
        let key = key.to_string();
        if let Some(entry) = self.entries.get(&key).copied() {
            if entry == MODULE_LOADING_SENTINEL_VALUE {
                return Err(ModuleError::module(format!(
                    "Circular module dependency detected: '{key}'"
                )));
            }
            return Ok(entry);
        }
        if is_intrinsic_module(&key) {
            return self.load_intrinsic(&key);
        }
        self.entries
            .insert(key.clone(), MODULE_LOADING_SENTINEL_VALUE);
        let result = loader.load(&key, self);
        match result {
            Ok(exports) => {
                if !exports.is_obj_type(ObjType::Table) {
                    self.entries.remove(&key);
                    return Err(ModuleError::module(
                        "Module did not return an exports table",
                    ));
                }
                if let Err(error) = table_freeze(exports) {
                    self.entries.remove(&key);
                    return Err(ModuleError::from_table_error(error));
                }
                self.entries.insert(key, exports);
                Ok(exports)
            }
            Err(error) => {
                self.entries.remove(&key);
                Err(error)
            }
        }
    }

    pub fn import_name(
        &mut self,
        specifier: &str,
        name: &str,
        loader: &mut dyn RuntimeModuleLoader,
    ) -> Result<Value, ModuleError> {
        let key = normalize_module_key(specifier);
        let exports = self.load_module_key(&key, loader)?;
        match table_get_named(exports, name) {
            Ok(Some(value)) => Ok(value),
            Ok(None) => Err(ModuleError::module(format!(
                "Module '{key}' has no export '{name}'"
            ))),
            Err(error) => Err(ModuleError::from_table_error(error)),
        }
    }

    fn load_intrinsic(&mut self, key: &str) -> Result<Value, ModuleError> {
        if let Some(capability) = intrinsic_capability(key)
            && self.capabilities & capability == 0
        {
            return Err(ModuleError::module(format!(
                "Module '{key}' is disabled by sandbox capabilities"
            )));
        }
        let exports = self
            .intrinsics
            .get(key)
            .copied()
            .ok_or_else(|| ModuleError::not_found(key))?;
        if !exports.is_obj_type(ObjType::Table) {
            return Err(ModuleError::module(
                "Module did not return an exports table",
            ));
        }
        table_freeze(exports).map_err(ModuleError::from_table_error)
    }

    #[must_use]
    pub fn is_frozen(&self, specifier: &str) -> bool {
        let key = normalize_module_key(specifier);
        self.entries.get(&key).copied().is_some_and(table_is_frozen)
    }
}

#[must_use]
pub fn table_is_frozen(exports: Value) -> bool {
    if !exports.is_obj_type(ObjType::Table) {
        return false;
    }
    let table = exports.as_obj().cast::<ObjTable>();
    // SAFETY: The value tag was verified as ObjType::Table, so it points
    // to a live ObjTable.
    unsafe { (*table).flags & crate::value::TABLE_FLAG_FROZEN != 0 }
}

fn intrinsic_capability(key: &str) -> Option<u32> {
    match key {
        "math" => Some(ELARA_CAP_MATH),
        "string" => Some(ELARA_CAP_STRING),
        "array" | "table" => Some(ELARA_CAP_TABLE),
        "bit" => Some(ELARA_CAP_BIT),
        "sys" | "fiber" | "gc" => None,
        _ => None,
    }
}
