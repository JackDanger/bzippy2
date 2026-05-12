//! LZMA range coder — the probabilistic entropy coder at the heart of LZMA.
//!
//! Both the decoder and encoder are stubs that return
//! [`LazippyError::NotYetImplemented`] until the range coder is implemented.

pub mod decoder;
pub mod encoder;
