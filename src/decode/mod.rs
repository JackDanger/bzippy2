//! LZMA decoder.

pub mod dict;
pub mod header;
pub mod literal;
pub mod r#match;

use crate::error::{LazippyError, LazippyResult};

/// Decompress LZMA-encoded bytes.
///
/// # Errors
/// Always returns [`LazippyError::NotYetImplemented`] until the decoder is implemented.
pub fn decode(_input: &[u8]) -> LazippyResult<Vec<u8>> {
    Err(LazippyError::NotYetImplemented)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn decode_is_stub() {
        let result = decode(&[]);
        assert!(
            matches!(result, Err(LazippyError::NotYetImplemented)),
            "expected NotYetImplemented, got {result:?}"
        );
    }
}
