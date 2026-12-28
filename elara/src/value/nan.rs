use core::ffi::c_void;
use core::fmt;
use core::ptr::NonNull;

#[repr(u8)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ObjType {
    String = 0,
    Array = 1,
    Table = 2,
    StructType = 3,
    EnumType = 4,
    Struct = 5,
    Enum = 6,
    Tuple = 7,
    Proto = 8,
    Closure = 9,
    Upvalue = 10,
    Fiber = 11,
    Userdata = 12,
    NativeFn = 13,
    BoxedI64 = 14,
    TypeInfo = 15,
}

pub const ELARA_SIGN_BIT: u64 = 1 << 63;
pub const ELARA_QNAN: u64 = 0x7FFC_0000_0000_0000;
pub const ELARA_PAYLOAD_MASK: u64 = 0x0000_FFFF_FFFF_FFFF;
pub const ELARA_TAG_MASK: u64 = 0xFFFF_0000_0000_0000;
pub const ELARA_TAG_NIL: u64 = ELARA_QNAN;
pub const ELARA_TAG_BOOL: u64 = ELARA_QNAN | (1 << 48);
pub const ELARA_TAG_INT: u64 = ELARA_QNAN | (2 << 48);
pub const ELARA_TAG_LIGHTUD: u64 = ELARA_QNAN | (3 << 48);
pub const ELARA_TAG_OBJ: u64 = ELARA_SIGN_BIT | ELARA_QNAN;

pub const ELARA_INT48_MIN: i64 = -(1_i64 << 47);
pub const ELARA_INT48_MAX: i64 = (1_i64 << 47) - 1;

const ELARA_CANONICAL_NAN: u64 = 0x7FF8_0000_0000_0000;

#[repr(C, align(8))]
#[derive(Debug, Clone, Copy)]
pub struct GcHeader {
    pub next: *mut GcHeader,
    pub obj_type: ObjType,
    pub gc_color: u8,
    pub flags: u8,
    pub pad: u8,
    pub aux_hash: u32,
}

impl GcHeader {
    #[must_use]
    pub const fn new(obj_type: ObjType, gc_color: u8) -> Self {
        Self {
            next: core::ptr::null_mut(),
            obj_type,
            gc_color,
            flags: 0,
            pad: 0,
            aux_hash: 0,
        }
    }
}

#[repr(C, align(8))]
#[derive(Debug, Clone, Copy)]
pub struct ObjBoxedI64 {
    pub header: GcHeader,
    pub value: i64,
}

impl ObjBoxedI64 {
    #[must_use]
    pub const fn new(value: i64, gc_color: u8) -> Self {
        Self {
            header: GcHeader::new(ObjType::BoxedI64, gc_color),
            value,
        }
    }
}

#[repr(transparent)]
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Value(pub u64);

impl Value {
    pub const NIL: Self = Self(ELARA_TAG_NIL);
    pub const FALSE: Self = Self(ELARA_TAG_BOOL);
    pub const TRUE: Self = Self(ELARA_TAG_BOOL | 1);

    #[must_use]
    pub const fn from_bool(value: bool) -> Self {
        Self(ELARA_TAG_BOOL | value as u64)
    }

    #[must_use]
    pub const fn as_bool(self) -> bool {
        (self.0 & 1) != 0
    }

    #[must_use]
    pub const fn is_float(self) -> bool {
        (self.0 & ELARA_QNAN) != ELARA_QNAN
    }

    #[must_use]
    pub const fn is_nil(self) -> bool {
        self.0 == Self::NIL.0
    }

    #[must_use]
    pub const fn is_bool(self) -> bool {
        (self.0 & !1) == Self::FALSE.0
    }

    #[must_use]
    pub const fn is_i48(self) -> bool {
        (self.0 & ELARA_TAG_MASK) == ELARA_TAG_INT
    }

    #[must_use]
    pub fn is_int(self) -> bool {
        self.is_i48() || self.is_obj_type(ObjType::BoxedI64)
    }

    #[must_use]
    pub const fn is_lightud(self) -> bool {
        (self.0 & ELARA_TAG_MASK) == ELARA_TAG_LIGHTUD
    }

    #[must_use]
    pub const fn is_obj(self) -> bool {
        (self.0 & (ELARA_SIGN_BIT | ELARA_QNAN)) == ELARA_TAG_OBJ
    }

    #[must_use]
    pub fn is_number(self) -> bool {
        self.is_int() || self.is_float()
    }

    #[must_use]
    pub const fn is_falsy(self) -> bool {
        self.is_nil() || self.0 == Self::FALSE.0
    }

    #[must_use]
    pub const fn is_truthy(self) -> bool {
        !self.is_falsy()
    }

    #[must_use]
    pub const fn fits_i48(value: i64) -> bool {
        value >= ELARA_INT48_MIN && value <= ELARA_INT48_MAX
    }

    #[must_use]
    pub const fn from_i48(value: i64) -> Self {
        Self(ELARA_TAG_INT | ((value as u64) & ELARA_PAYLOAD_MASK))
    }

    #[must_use]
    pub const fn as_i48(self) -> i64 {
        ((self.0 << 16) as i64) >> 16
    }

    #[must_use]
    pub fn to_i64(self) -> Option<i64> {
        if self.is_i48() {
            Some(self.as_i48())
        } else if self.is_obj_type(ObjType::BoxedI64) {
            // SAFETY: The tag was verified as ObjType::BoxedI64, so the pointer
            // references a live ObjBoxedI64 header.
            Some(unsafe { (*self.as_obj().cast::<ObjBoxedI64>()).value })
        } else {
            None
        }
    }

    #[must_use]
    pub fn from_f64(value: f64) -> Self {
        if value.is_nan() {
            Self(ELARA_CANONICAL_NAN)
        } else {
            Self(value.to_bits())
        }
    }

    #[must_use]
    pub fn as_f64(self) -> f64 {
        f64::from_bits(self.0)
    }

    #[must_use]
    pub fn from_lightud(ptr: *mut c_void) -> Self {
        let address = ptr as usize as u64;
        Self(ELARA_TAG_LIGHTUD | (address & ELARA_PAYLOAD_MASK))
    }

    #[must_use]
    pub fn as_lightud(self) -> *mut c_void {
        (self.0 & ELARA_PAYLOAD_MASK) as usize as *mut c_void
    }

    #[must_use]
    pub fn from_obj(ptr: NonNull<GcHeader>, obj_type: ObjType) -> Self {
        let address = ptr.as_ptr() as usize as u64;
        debug_assert!(
            address & 0x7 == 0,
            "GC object pointer must be 8-byte aligned"
        );
        debug_assert!(
            address < (1_u64 << 47),
            "GC object pointer must stay below 2^47"
        );
        let type_bits = obj_type as u64;
        let high_tag = (type_bits & 0x03) << 48;
        let low_tag = (type_bits >> 2) & 0x07;
        Self(ELARA_TAG_OBJ | high_tag | (address & 0x0000_FFFF_FFFF_FFF8) | low_tag)
    }

    #[must_use]
    pub fn as_obj(self) -> *mut GcHeader {
        (self.0 & 0x0000_FFFF_FFFF_FFF8) as usize as *mut GcHeader
    }

    #[must_use]
    pub fn obj_type(self) -> Option<ObjType> {
        if !self.is_obj() {
            return None;
        }
        let low = (self.0 & 0x07) as u8;
        let high = ((self.0 >> 48) & 0x03) as u8;
        match (low << 2) | high {
            0 => Some(ObjType::String),
            1 => Some(ObjType::Array),
            2 => Some(ObjType::Table),
            3 => Some(ObjType::StructType),
            4 => Some(ObjType::EnumType),
            5 => Some(ObjType::Struct),
            6 => Some(ObjType::Enum),
            7 => Some(ObjType::Tuple),
            8 => Some(ObjType::Proto),
            9 => Some(ObjType::Closure),
            10 => Some(ObjType::Upvalue),
            11 => Some(ObjType::Fiber),
            12 => Some(ObjType::Userdata),
            13 => Some(ObjType::NativeFn),
            14 => Some(ObjType::BoxedI64),
            15 => Some(ObjType::TypeInfo),
            _ => None,
        }
    }

    #[must_use]
    pub fn is_obj_type(self, obj_type: ObjType) -> bool {
        self.obj_type() == Some(obj_type)
    }
}

impl fmt::Debug for Value {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if self.is_nil() {
            write!(f, "Value(nil)")
        } else if self.is_bool() {
            write!(f, "Value({})", self.as_bool())
        } else if let Some(value) = self.to_i64() {
            write!(f, "Value({value})")
        } else if self.is_float() {
            write!(f, "Value({:?})", self.as_f64())
        } else if self.is_lightud() {
            write!(f, "Value(lightud:{:p})", self.as_lightud())
        } else if let Some(obj_type) = self.obj_type() {
            write!(f, "Value({obj_type:?}:{:p})", self.as_obj())
        } else {
            write!(f, "Value(unknown)")
        }
    }
}

pub fn val_from_i64<F>(value: i64, alloc_boxed: F) -> Option<Value>
where
    F: FnOnce() -> Option<NonNull<GcHeader>>,
{
    if Value::fits_i48(value) {
        Some(Value::from_i48(value))
    } else {
        alloc_boxed().map(|ptr| Value::from_obj(ptr, ObjType::BoxedI64))
    }
}
