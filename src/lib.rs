//! lazippy — Pure-Rust LZMA (Lempel-Ziv-Markov chain Algorithm), part of the 8z umbrella.
//!
//! All encode/decode functions currently return [`LazippyError::NotYetImplemented`].
//! The range coder is the next piece to implement; see STATUS.md.

#![deny(unsafe_op_in_unsafe_fn)]

pub mod decode;
pub mod encode;
pub mod error;
pub mod range_coder;

#[cfg(test)]
mod tests;
