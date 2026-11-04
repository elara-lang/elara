pub mod codec;
pub mod header;
pub mod proto;
pub mod tables;

pub use codec::{BytecodeError, BytecodeReader};
pub use header::*;
pub use proto::{
    BytecodeConstant, BytecodeLineRun, BytecodeProto, BytecodeUpvalue, CANONICAL_NAN_BITS,
    encode_module_payload,
};
pub use tables::{
    BuiltinTypeTag, BytecodeExport, BytecodeExportKind, BytecodeField, BytecodeInterface,
    BytecodeType, BytecodeTypeTable, BytecodeVariant, encode_module_tables,
};
