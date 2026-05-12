//! LZMA encoder.

pub mod matchfinder;

use crate::decode::header::Properties;
use crate::error::{LazippyError, LazippyResult};

/// Compress bytes to LZMA format.
///
/// # Errors
/// Always returns [`LazippyError::NotYetImplemented`] until the encoder is implemented.
pub fn encode(_input: &[u8], _props: Properties) -> LazippyResult<Vec<u8>> {
    Err(LazippyError::NotYetImplemented)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::decode::header::Properties;

    fn default_props() -> Properties {
        Properties {
            lc: 3,
            lp: 0,
            pb: 2,
            dict_size: 1 << 16,
            uncompressed_size: None,
        }
    }

    #[test]
    fn encode_is_stub() {
        let result = encode(&[], default_props());
        assert!(
            matches!(result, Err(LazippyError::NotYetImplemented)),
            "expected NotYetImplemented, got {result:?}"
        );
    }
}
