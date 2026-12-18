use encoding_rs::GB18030;

/// Decode a NUL-terminated (or fixed-width) GBK/GB18030 byte slice from CTP into UTF-8.
pub fn gbk_bytes_to_utf8(bytes: &[u8]) -> String {
    let end = bytes.iter().position(|&b| b == 0).unwrap_or(bytes.len());
    let (decoded, _, _) = GB18030.decode(&bytes[..end]);
    decoded.into_owned()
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
}
