use super::nan::{ELARA_PAYLOAD_MASK, ObjType, Value};
use super::objects::{ObjEnum, ObjStruct, ObjTuple};
use super::string::ObjString;

const TWO_POW_63: f64 = 9_223_372_036_854_775_808.0;

#[must_use]
pub const fn hash_u64(mut value: u64) -> u32 {
    value = (value ^ (value >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    value = (value ^ (value >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    value ^= value >> 31;
    let hash = (value ^ (value >> 32)) as u32;
    if hash == 0 { 1 } else { hash }
}

#[must_use]
pub fn float_to_exact_i64(value: f64) -> Option<i64> {
    if !value.is_finite() || !(-TWO_POW_63..TWO_POW_63).contains(&value) {
        return None;
    }
    let integer = value as i64;
    if (integer as f64) == value {
        Some(integer)
    } else {
        None
    }
}

#[must_use]
pub fn int_eq_float(integer: i64, value: f64) -> bool {
    float_to_exact_i64(value) == Some(integer)
}

impl Value {
    #[must_use]
    pub fn val_equal(self, other: Self) -> bool {
        if self.0 == other.0 {
            return !(self.is_float() && self.as_f64().is_nan());
        }

        match (self.to_i64(), other.to_i64()) {
            (Some(a), Some(b)) => return a == b,
            (Some(a), None) if other.is_float() => {
                return int_eq_float(a, other.as_f64());
            }
            (None, Some(b)) if self.is_float() => {
                return int_eq_float(b, self.as_f64());
            }
            (None, None) if self.is_float() && other.is_float() => {
                return self.as_f64() == other.as_f64();
            }
            _ => {}
        }

        if self.is_obj_type(ObjType::String) && other.is_obj_type(ObjType::String) {
            let a_ptr = self.as_obj().cast::<ObjString>();
            let b_ptr = other.as_obj().cast::<ObjString>();
            // SAFETY: Both values are tagged ObjType::String and point to live
            // ObjString objects; distinct raw values mean distinct pointers.
            unsafe {
                if (*a_ptr).is_interned() && (*b_ptr).is_interned() {
                    return false;
                }
                if (*a_ptr).byte_len != (*b_ptr).byte_len {
                    return false;
                }
                if (*a_ptr).ensure_hash() != (*b_ptr).ensure_hash() {
                    return false;
                }
                return (*a_ptr).as_bytes() == (*b_ptr).as_bytes();
            }
        }

        if self.is_obj_type(ObjType::Tuple) && other.is_obj_type(ObjType::Tuple) {
            let a_ptr = self.as_obj().cast::<ObjTuple>();
            let b_ptr = other.as_obj().cast::<ObjTuple>();
            // SAFETY: Both values are tagged ObjType::Tuple and point to live
            // ObjTuple objects.
            unsafe {
                let a_values = (*a_ptr).values();
                let b_values = (*b_ptr).values();
                return a_values.len() == b_values.len()
                    && a_values.iter().zip(b_values).all(|(a, b)| a.val_equal(*b));
            }
        }

        if self.is_obj_type(ObjType::Struct) && other.is_obj_type(ObjType::Struct) {
            let a_ptr = self.as_obj().cast::<ObjStruct>();
            let b_ptr = other.as_obj().cast::<ObjStruct>();
            // SAFETY: Both values are tagged ObjType::Struct and point to live
            // ObjStruct objects.
            unsafe {
                if (*a_ptr).ty != (*b_ptr).ty {
                    return false;
                }
                let a_fields = (*a_ptr).fields();
                let b_fields = (*b_ptr).fields();
                return a_fields.len() == b_fields.len()
                    && a_fields.iter().zip(b_fields).all(|(a, b)| a.val_equal(*b));
            }
        }

        if self.is_obj_type(ObjType::Enum) && other.is_obj_type(ObjType::Enum) {
            let a_ptr = self.as_obj().cast::<ObjEnum>();
            let b_ptr = other.as_obj().cast::<ObjEnum>();
            // SAFETY: Both values are tagged ObjType::Enum and point to live
            // ObjEnum objects.
            unsafe {
                if (*a_ptr).ty != (*b_ptr).ty || (*a_ptr).variant != (*b_ptr).variant {
                    return false;
                }
                let a_fields = (*a_ptr).fields();
                let b_fields = (*b_ptr).fields();
                return a_fields.len() == b_fields.len()
                    && a_fields.iter().zip(b_fields).all(|(a, b)| a.val_equal(*b));
            }
        }

        false
    }

    #[must_use]
    pub fn val_hash(self) -> u32 {
        if let Some(integer) = self.to_i64() {
            return hash_u64(integer as u64);
        }

        if self.is_float() {
            let value = self.as_f64();
            if let Some(integer) = float_to_exact_i64(value) {
                return hash_u64(integer as u64);
            }
            return hash_u64(value.to_bits());
        }

        if self.is_nil() {
            return hash_u64(0);
        }

        if self.is_bool() {
            return hash_u64(self.as_bool() as u64);
        }

        if self.is_lightud() {
            return hash_u64(self.0 & ELARA_PAYLOAD_MASK);
        }

        if let Some(obj_type) = self.obj_type() {
            let ptr = self.as_obj();
            if obj_type == ObjType::String {
                // SAFETY: `ptr` is verified as ObjType::String and points to a
                // live ObjString whose cached hash may be computed lazily.
                return unsafe { (*ptr.cast::<ObjString>()).ensure_hash() };
            }
            return hash_u64(ptr as usize as u64);
        }

        hash_u64(0)
    }
}
