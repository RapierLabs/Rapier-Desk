use std::ffi::{CStr, CString, c_char};

use encoding_rs::GB18030;

/// CTP uses `DBL_MAX` (~1.7976931348623157e308) to represent unset floating-point fields.
const CTP_DOUBLE_SENTINEL_THRESHOLD: f64 = 1e100;

/// Decode a NUL-terminated (or fixed-width) GBK/GB18030 byte slice from CTP into UTF-8.
pub fn gbk_bytes_to_utf8(bytes: &[u8]) -> String {
    let end = bytes.iter().position(|&b| b == 0).unwrap_or(bytes.len());
    let (decoded, _, _) = GB18030.decode(&bytes[..end]);
    decoded.into_owned()
}

/// Safely convert a nullable C string pointer (GBK/GB18030 encoded) to a UTF-8 `String`.
///
/// # Safety
/// If `ptr` is non-null, it must point to a valid NUL-terminated C string for the duration of
/// this call.
pub unsafe fn cstr_ptr_to_utf8(ptr: *const c_char) -> String {
    if ptr.is_null() {
        return String::new();
    }
    // SAFETY: Caller guarantees `ptr` is a valid NUL-terminated C string.
    let bytes = unsafe { CStr::from_ptr(ptr) }.to_bytes();
    gbk_bytes_to_utf8(bytes)
}

/// Convert a Rust UTF-8 string into a NUL-terminated `CString`, rejecting interior NUL bytes.
pub fn to_cstring(value: &str) -> Result<CString, crate::BridgeError> {
    CString::new(value).map_err(|_| {
        crate::BridgeError::InvalidInput("string contains interior NUL byte".to_string())
    })
}

/// Sanitize a CTP `double` value, converting `DBL_MAX`, NaN, or infinities to `0.0`.
#[inline]
pub fn sanitize_ctp_double(v: f64) -> f64 {
    if !v.is_finite() || v.abs() >= CTP_DOUBLE_SENTINEL_THRESHOLD {
        0.0
    } else {
        v
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn decodes_gbk_error_message() {
        // "正确" in GB18030/GBK: 0xD5 0xFD 0xC8 0xB7
        let raw = [0xD5, 0xFD, 0xC8, 0xB7, 0x00, 0x41];
        assert_eq!(gbk_bytes_to_utf8(&raw), "正确");
    }

    #[test]
    fn decodes_gbk_chinese_instrument_name() {
        // "螺纹钢2510" in GB18030: 螺(C2DD) 纹(CEC6) 钢(B8D6) 2510
        let raw = [
            0xC2, 0xDD, 0xCE, 0xC6, 0xB8, 0xD6, b'2', b'5', b'1', b'0', 0x00,
        ];
        assert_eq!(gbk_bytes_to_utf8(&raw), "螺纹钢2510");
    }

    #[test]
    fn decodes_empty_and_null_pointers() {
        assert_eq!(gbk_bytes_to_utf8(&[]), "");
        assert_eq!(gbk_bytes_to_utf8(&[0x00, 0x41]), "");
        // SAFETY: passing null pointer is explicitly handled.
        assert_eq!(unsafe { cstr_ptr_to_utf8(std::ptr::null()) }, "");
    }

    #[test]
    fn sanitizes_ctp_dbl_max_and_non_finite() {
        assert_eq!(sanitize_ctp_double(f64::MAX), 0.0);
        assert_eq!(sanitize_ctp_double(-f64::MAX), 0.0);
        assert_eq!(sanitize_ctp_double(f64::NAN), 0.0);
        assert_eq!(sanitize_ctp_double(f64::INFINITY), 0.0);
        assert_eq!(sanitize_ctp_double(3520.5), 3520.5);
    }
}
