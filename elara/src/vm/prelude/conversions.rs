use crate::value::{ObjString, ObjType, Value};

use super::super::error::RaisedError;
use super::{PreludeContext, PreludeRuntime, arity_error, canonical_type_name};

impl PreludeRuntime {
    pub fn int(
        &self,
        context: &mut PreludeContext<'_>,
        args: &[Value],
    ) -> Result<Value, RaisedError> {
        let [value] = args else {
            return Err(arity_error("int expects 1 argument"));
        };
        let value = *value;
        if value.is_int() {
            return Ok(value);
        }
        if value.is_float() {
            let truncated = value.as_f64().trunc();
            if !truncated.is_finite()
                || !(-9_223_372_036_854_775_808.0..9_223_372_036_854_775_808.0).contains(&truncated)
            {
                return Err(RaisedError::runtime(
                    "Cannot convert float to int",
                    Value::NIL,
                ));
            }
            return context.int_value(truncated as i64);
        }
        if value.is_obj_type(ObjType::String) {
            let text = string_text(value);
            let Some(parsed) = parse_int_text(&text) else {
                return Err(RaisedError::runtime(
                    format!("Cannot convert string to int: '{text}'"),
                    Value::NIL,
                ));
            };
            return context.int_value(parsed);
        }
        Err(RaisedError::runtime(
            format!("Cannot convert {} to int", canonical_type_name(value)),
            Value::NIL,
        ))
    }

    pub fn float(&self, args: &[Value]) -> Result<Value, RaisedError> {
        let [value] = args else {
            return Err(arity_error("float expects 1 argument"));
        };
        let value = *value;
        if value.is_float() {
            return Ok(value);
        }
        if value.is_int() {
            return Ok(Value::from_f64(value.to_i64().unwrap_or(0) as f64));
        }
        if value.is_obj_type(ObjType::String) {
            let text = string_text(value);
            let Some(parsed) = parse_float_text(&text) else {
                return Err(RaisedError::runtime(
                    format!("Cannot convert string to float: '{text}'"),
                    Value::NIL,
                ));
            };
            return Ok(Value::from_f64(parsed));
        }
        Err(RaisedError::runtime(
            format!("Cannot convert {} to float", canonical_type_name(value)),
            Value::NIL,
        ))
    }

    pub fn tonumber(
        &self,
        context: &mut PreludeContext<'_>,
        args: &[Value],
    ) -> Result<Value, RaisedError> {
        if args.is_empty() || args.len() > 2 {
            return Err(arity_error("tonumber expects 1 or 2 arguments"));
        }
        let value = args[0];
        let base = match args.get(1) {
            Some(base) => {
                if !base.is_int() {
                    return Err(RaisedError::runtime(
                        "tonumber base must be an int",
                        Value::NIL,
                    ));
                }
                let raw = base.to_i64().unwrap_or(0);
                if !(2..=36).contains(&raw) {
                    return Err(RaisedError::runtime(
                        "tonumber base must be between 2 and 36",
                        Value::NIL,
                    ));
                }
                Some(raw as u32)
            }
            None => None,
        };
        if let Some(radix) = base {
            if !value.is_obj_type(ObjType::String) {
                return Ok(Value::NIL);
            }
            let text = string_text(value);
            let Some(parsed) = parse_int_base_text(&text, radix) else {
                return Ok(Value::NIL);
            };
            return context.int_value(parsed);
        }
        if value.is_int() || value.is_float() {
            return Ok(value);
        }
        if value.is_obj_type(ObjType::String) {
            let text = string_text(value);
            if let Some(parsed) = parse_int_text(&text) {
                return context.int_value(parsed);
            }
            if let Some(parsed) = parse_float_text(&text) {
                return Ok(Value::from_f64(parsed));
            }
        }
        Ok(Value::NIL)
    }
}

fn string_text(value: Value) -> String {
    // SAFETY: Callers only pass values verified as ObjType::String.
    let bytes = unsafe { (*value.as_obj().cast::<ObjString>()).as_bytes() };
    String::from_utf8_lossy(bytes).into_owned()
}

pub(crate) fn parse_int_text(text: &str) -> Option<i64> {
    let trimmed = text.trim_matches(|character: char| character.is_ascii_whitespace());
    let (negative, rest) = split_sign(trimmed);
    let (radix, digits) =
        if let Some(rest) = rest.strip_prefix("0x").or_else(|| rest.strip_prefix("0X")) {
            (16, rest)
        } else if let Some(rest) = rest.strip_prefix("0o").or_else(|| rest.strip_prefix("0O")) {
            (8, rest)
        } else if let Some(rest) = rest.strip_prefix("0b").or_else(|| rest.strip_prefix("0B")) {
            (2, rest)
        } else {
            (10, rest)
        };
    let cleaned = validate_radix_digits(digits, radix)?;
    let signed = if negative {
        format!("-{cleaned}")
    } else {
        cleaned
    };
    i64::from_str_radix(&signed, radix).ok()
}

pub(super) fn parse_int_base_text(text: &str, radix: u32) -> Option<i64> {
    let trimmed = text.trim_matches(|character: char| character.is_ascii_whitespace());
    let (negative, rest) = split_sign(trimmed);
    if rest.is_empty() {
        return None;
    }
    let mut cleaned = String::with_capacity(rest.len());
    for byte in rest.bytes() {
        let digit = digit_value(byte)?;
        if digit >= radix {
            return None;
        }
        cleaned.push(byte as char);
    }
    let signed = if negative {
        format!("-{cleaned}")
    } else {
        cleaned
    };
    i64::from_str_radix(&signed, radix).ok()
}

pub(crate) fn parse_float_text(text: &str) -> Option<f64> {
    let trimmed = text.trim_matches(|character: char| character.is_ascii_whitespace());
    let lowered = trimmed.to_ascii_lowercase();
    let (negative, body) = split_sign(&lowered);
    if body == "inf" || body == "infinity" {
        return Some(if negative {
            f64::NEG_INFINITY
        } else {
            f64::INFINITY
        });
    }
    if body == "nan" {
        return Some(f64::NAN);
    }
    if !valid_float_digits(body) {
        return None;
    }
    let signed = if negative {
        format!("-{body}")
    } else {
        body.to_string()
    };
    signed.parse::<f64>().ok()
}

fn split_sign(text: &str) -> (bool, &str) {
    if let Some(rest) = text.strip_prefix('-') {
        (true, rest)
    } else if let Some(rest) = text.strip_prefix('+') {
        (false, rest)
    } else {
        (false, text)
    }
}

fn digit_value(byte: u8) -> Option<u32> {
    match byte {
        b'0'..=b'9' => Some(u32::from(byte - b'0')),
        b'a'..=b'z' => Some(u32::from(byte - b'a') + 10),
        b'A'..=b'Z' => Some(u32::from(byte - b'A') + 10),
        _ => None,
    }
}

fn validate_radix_digits(digits: &str, radix: u32) -> Option<String> {
    let bytes = digits.as_bytes();
    if bytes.is_empty() {
        return None;
    }
    let mut cleaned = String::with_capacity(bytes.len());
    let mut previous_digit = false;
    for (index, byte) in bytes.iter().copied().enumerate() {
        if byte == b'_' {
            if !previous_digit || index + 1 >= bytes.len() {
                return None;
            }
            previous_digit = false;
            continue;
        }
        let digit = digit_value(byte)?;
        if digit >= radix {
            return None;
        }
        cleaned.push(byte as char);
        previous_digit = true;
    }
    previous_digit.then_some(cleaned)
}

fn valid_float_digits(body: &str) -> bool {
    let bytes = body.as_bytes();
    if bytes.is_empty() || !bytes[0].is_ascii_digit() {
        return false;
    }
    let mut index = 0;
    while index < bytes.len() && bytes[index].is_ascii_digit() {
        index += 1;
    }
    if index < bytes.len() && bytes[index] == b'.' {
        index += 1;
        while index < bytes.len() && bytes[index].is_ascii_digit() {
            index += 1;
        }
    }
    if index < bytes.len() && bytes[index] == b'e' {
        index += 1;
        if index < bytes.len() && (bytes[index] == b'+' || bytes[index] == b'-') {
            index += 1;
        }
        let exponent_start = index;
        while index < bytes.len() && bytes[index].is_ascii_digit() {
            index += 1;
        }
        if index == exponent_start {
            return false;
        }
    }
    index == bytes.len()
}
