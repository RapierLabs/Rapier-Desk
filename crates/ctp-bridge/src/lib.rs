//! In-process SFIT CTP FFI bridge for Rapier Desk.
//!
//! All platform-specific CTP libraries, C++ shims, `catch_unwind` callback guards,
//! and GBK/GB18030 -> UTF-8 conversions are strictly isolated inside this crate.

pub mod encoding;
pub mod error;
pub mod ffi;

pub use encoding::gbk_bytes_to_utf8;
pub use error::BridgeError;

/// Version strings reported by the linked SFIT CTP Trader & Market Data SDKs.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CtpApiVersions {
    pub trader: String,
    pub md: String,
}

/// Query the native CTP libraries for their compiled API version strings.
pub fn api_versions() -> CtpApiVersions {
    CtpApiVersions {
        trader: ffi::trader_api_version(),
        md: ffi::md_api_version(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn links_and_reports_ctp_api_versions() {
        let versions = api_versions();
        assert!(!versions.trader.is_empty(), "trader API version should not be empty");
        assert!(!versions.md.is_empty(), "md API version should not be empty");
    }
}
