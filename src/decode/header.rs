//! LZMA stream header parsing.
//!
//! The LZMA header is 13 bytes:
//! - 1 byte: properties (lc, lp, pb encoded as `(pb*5 + lp)*9 + lc`)
//! - 4 bytes: dictionary size (little-endian u32)
//! - 8 bytes: uncompressed size (little-endian u64, or `0xFFFF_FFFF_FFFF_FFFF` for unknown)

use crate::error::{LazippyError, LazippyResult};

/// Decoded LZMA stream properties.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Properties {
    /// Literal context bits (0–8).
    pub lc: u8,
    /// Literal position bits (0–4).
    pub lp: u8,
    /// Position bits (0–4).
    pub pb: u8,
    /// Dictionary size in bytes.
    pub dict_size: u32,
    /// Uncompressed size, or `None` if unknown (end-of-stream marker used).
    pub uncompressed_size: Option<u64>,
}

/// Parse a 13-byte LZMA stream header.
///
/// # Errors
/// Returns [`LazippyError::NotYetImplemented`] until header parsing is implemented.
pub fn parse_header(_input: &[u8]) -> LazippyResult<Properties> {
    Err(LazippyError::NotYetImplemented)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_header_is_stub() {
        let result = parse_header(&[0u8; 13]);
        assert!(
            matches!(result, Err(LazippyError::NotYetImplemented)),
            "expected NotYetImplemented, got {result:?}"
        );
    }
}
