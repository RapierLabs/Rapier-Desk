use std::ffi::{CStr, c_char};
use std::panic::{self, UnwindSafe};

use crate::encoding::gbk_bytes_to_utf8;

unsafe extern "C" {
    fn ctp_trader_api_version() -> *const c_char;
    fn ctp_md_api_version() -> *const c_char;
}

/// Guard for `extern "C"` callback entry points so panics never unwind across FFI.
pub fn guard_callback<F: FnOnce() + UnwindSafe>(f: F) {
    if let Err(payload) = panic::catch_unwind(f) {
        tracing::error!(?payload, "panic caught at CTP FFI callback boundary");
    }
}

pub fn trader_api_version() -> String {
    // SAFETY: `ctp_trader_api_version` returns a static NUL-terminated C string from CTP SDK.
    let ptr = unsafe { ctp_trader_api_version() };
    cstr_ptr_to_utf8(ptr)
}

pub fn md_api_version() -> String {
    // SAFETY: `ctp_md_api_version` returns a static NUL-terminated C string from CTP SDK.
    let ptr = unsafe { ctp_md_api_version() };
    cstr_ptr_to_utf8(ptr)
}

fn cstr_ptr_to_utf8(ptr: *const c_char) -> String {
    if ptr.is_null() {
        return String::new();
    }
    // SAFETY: pointer is non-null and NUL-terminated per CTP API contract.
    let bytes = unsafe { CStr::from_ptr(ptr) }.to_bytes();
    gbk_bytes_to_utf8(bytes)
}
