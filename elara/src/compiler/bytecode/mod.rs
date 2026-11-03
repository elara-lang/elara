pub mod codec;
pub mod header;
pub mod tables;

pub use codec::{BytecodeError, BytecodeReader};
pub use header::*;
pub use tables::{
    BuiltinTypeTag, BytecodeExport, BytecodeExportKind, BytecodeField, BytecodeInterface,
    BytecodeType, BytecodeTypeTable, BytecodeVariant, encode_module_tables,
};
