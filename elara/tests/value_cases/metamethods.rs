use super::metamethods_table::check_table_metatables;
use super::metamethods_types::check_struct_and_enum_metamethods;

pub fn metamethods_cover_index_newindex_arithmetic_comparisons_call_len_tostring_and_close() {
    check_table_metatables();
    check_struct_and_enum_metamethods();
}
