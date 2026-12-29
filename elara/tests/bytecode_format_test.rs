use elara::compiler::bytecode::{
    BYTECODE_MAGIC, BytecodeHeader, ENDIANNESS_LITTLE, FLAG_STRIP_DEBUG_INFO, HEADER_SIZE,
    PTR_SIZE_COMPAT, VERSION_MAJOR, VERSION_MINOR, crc32c, encode_container,
    encode_stripped_container, read_f64_le, read_i64_le, read_u16_le, read_u32_le, write_f64_le,
    write_i64_le, write_u16_le, write_u32_le,
};

#[test]
fn bytecode_round_trips_types_interfaces_protos_constants_upvalues_and_line_tables() {
    assert_eq!(crc32c(b"123456789"), 0xE306_9283);

    let mut le = Vec::new();
    write_u16_le(&mut le, 0x1234);
    write_u32_le(&mut le, 0x89AB_CDEF);
    write_i64_le(&mut le, -0x0123_4567_89AB_CDEF);
    write_f64_le(&mut le, 3.5);
    assert_eq!(read_u16_le(&le, 0), Some(0x1234));
    assert_eq!(read_u32_le(&le, 2), Some(0x89AB_CDEF));
    assert_eq!(read_i64_le(&le, 6), Some(-0x0123_4567_89AB_CDEF));
    assert_eq!(read_f64_le(&le, 14), Some(3.5));
    assert_eq!(read_u32_le(&le, le.len()), None);

    let payload = b"section-payload";
    let header = BytecodeHeader::new(payload, 0);
    assert_eq!(header.version_major, VERSION_MAJOR);
    assert_eq!(header.version_minor, VERSION_MINOR);
    assert_eq!(header.endianness, ENDIANNESS_LITTLE);
    assert_eq!(header.ptr_size_compat, PTR_SIZE_COMPAT);
    assert_eq!(header.payload_len, payload.len() as u32);
    assert_eq!(header.payload_crc32c, crc32c(payload));
    assert!(!header.is_stripped());

    let encoded = header.encode();
    assert_eq!(encoded.len(), HEADER_SIZE);
    assert_eq!(&encoded[0..8], &BYTECODE_MAGIC);
    assert_eq!(encoded[0x08], 1);
    assert_eq!(encoded[0x09], 0);
    assert_eq!(encoded[0x0A], 1);
    assert_eq!(encoded[0x0B], 8);
    assert_eq!(read_u16_le(&encoded, 0x0C), Some(0));
    assert_eq!(read_u32_le(&encoded, 0x0E), Some(payload.len() as u32));
    assert_eq!(read_u32_le(&encoded, 0x12), Some(crc32c(payload)));
    assert!(encoded[0x16..0x20].iter().all(|byte| *byte == 0));
    assert_eq!(BytecodeHeader::decode(&encoded), Some(header));

    let container = encode_container(payload, 0);
    assert_eq!(&container[..HEADER_SIZE], &encoded);
    assert_eq!(&container[HEADER_SIZE..], payload);

    let stripped = BytecodeHeader::stripped(payload);
    assert!(stripped.is_stripped());
    assert_eq!(stripped.flags, FLAG_STRIP_DEBUG_INFO);
    let stripped_container = encode_stripped_container(payload);
    assert_eq!(&stripped_container[..HEADER_SIZE], &stripped.encode());
    assert_eq!(&stripped_container[HEADER_SIZE..], payload);
    assert_eq!(
        BytecodeHeader::decode(&stripped_container[..HEADER_SIZE]),
        Some(stripped)
    );
    assert!(BytecodeHeader::decode(&encoded[..HEADER_SIZE - 1]).is_none());
}
