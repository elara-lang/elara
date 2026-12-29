pub mod array;
pub mod metamethods;
pub mod nan;
pub mod objects;
pub mod operators;
pub mod ops;
pub mod string;
pub mod table;
pub mod table_keys;

pub use array::{
    ArrayError, array_contains, array_freeze, array_from_values, array_get, array_is_frozen,
    array_len, array_set, array_write_index,
};
pub use metamethods::{
    MetamethodError, MetamethodInvoker, binary_metamethod, close_value, lookup_metamethod,
    tostring_metamethod,
};
pub use nan::{
    ELARA_INT48_MAX, ELARA_INT48_MIN, ELARA_PAYLOAD_MASK, ELARA_QNAN, ELARA_SIGN_BIT,
    ELARA_TAG_BOOL, ELARA_TAG_INT, ELARA_TAG_LIGHTUD, ELARA_TAG_MASK, ELARA_TAG_NIL, ELARA_TAG_OBJ,
    GcHeader, ObjBoxedI64, ObjType, Value, val_from_i64,
};
pub use objects::{
    ARRAY_FLAG_FROZEN, FieldDesc, MapEntry, ObjArray, ObjEnum, ObjEnumType, ObjStruct,
    ObjStructType, ObjTable, ObjTuple, ObjUserdata, TABLE_FLAG_FROZEN, TABLE_FLAG_WEAK_K,
    TABLE_FLAG_WEAK_V, TypeInfo, UserdataDescriptor, UserdataFinalizer, UserdataTrace, VariantDesc,
};
pub use operators::{
    OperatorContext, OperatorError, OperatorInvoker, binary_operator, ternary_operator,
    unary_operator,
};
pub use ops::{float_to_exact_i64, hash_u64, int_eq_float};
pub use string::{
    ELARA_SHORT_STR_MAX, FNV1A_OFFSET_BASIS, FNV1A_PRIME, InternPool, ObjString, STR_FLAG_HAS_HASH,
    STR_FLAG_INTERNED, fnv1a_hash,
};
pub use table::{
    TableError, TableInvoker, table_contains, table_entries, table_equal, table_freeze,
    table_from_entries, table_get, table_get_metatable, table_get_named, table_len, table_set,
    table_set_metatable,
};
pub use table_keys::{TableKeyError, validate_table_key};
