use core::mem::{align_of, size_of};

use elara::value::{
    FieldDesc, GcHeader, MapEntry, ObjArray, ObjBoxedI64, ObjEnum, ObjEnumType, ObjString,
    ObjStruct, ObjStructType, ObjTable, ObjTuple, TypeInfo, Value, VariantDesc,
};

#[test]
fn layouts_match_repr_c_sizes_and_alignments() {
    assert_eq!(size_of::<Value>(), 8);
    assert_eq!(align_of::<Value>(), 8);

    assert_eq!(size_of::<GcHeader>(), 16);
    assert_eq!(align_of::<GcHeader>(), 8);

    assert_eq!(size_of::<ObjBoxedI64>(), 24);
    assert_eq!(align_of::<ObjBoxedI64>(), 8);

    assert_eq!(size_of::<ObjString>(), 24);
    assert_eq!(align_of::<ObjString>(), 8);

    assert_eq!(size_of::<ObjArray>(), 40);
    assert_eq!(align_of::<ObjArray>(), 8);

    assert_eq!(size_of::<MapEntry>(), 24);
    assert_eq!(align_of::<MapEntry>(), 8);

    assert_eq!(size_of::<ObjTable>(), 64);
    assert_eq!(align_of::<ObjTable>(), 8);

    assert_eq!(size_of::<ObjTuple>(), 24);
    assert_eq!(align_of::<ObjTuple>(), 8);

    assert_eq!(size_of::<FieldDesc>(), 16);
    assert_eq!(align_of::<FieldDesc>(), 8);

    assert_eq!(size_of::<ObjStructType>(), 48);
    assert_eq!(align_of::<ObjStructType>(), 8);

    assert_eq!(size_of::<VariantDesc>(), 24);
    assert_eq!(align_of::<VariantDesc>(), 8);

    assert_eq!(size_of::<ObjEnumType>(), 48);
    assert_eq!(align_of::<ObjEnumType>(), 8);

    assert_eq!(size_of::<ObjStruct>(), 24);
    assert_eq!(align_of::<ObjStruct>(), 8);

    assert_eq!(size_of::<ObjEnum>(), 32);
    assert_eq!(align_of::<ObjEnum>(), 8);

    assert_eq!(size_of::<TypeInfo>(), 8);
    assert_eq!(align_of::<TypeInfo>(), 8);
}
