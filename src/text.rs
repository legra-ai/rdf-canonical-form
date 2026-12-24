//! The order of strings: by UTF-16 code unit, as Java compares them.

use std::cmp::Ordering;

/// Compares text by UTF-16 code unit.
///
/// This is the order of the UTF-8 bytes, except that a character above
/// U+FFFF comes before U+E000 to U+FFFF.
pub(crate) struct Utf16Order;

impl Utf16Order {
    /// The first byte of a character above U+FFFF, and larger than the first
    /// byte of any other.
    const SUPPLEMENTARY: u8 = 0xF0;

    pub(crate) fn compare(left: &str, right: &str) -> Ordering {
        let special = |text: &str| {
            text.as_bytes()
                .iter()
                .any(|byte| *byte >= Self::SUPPLEMENTARY)
        };
        if special(left) || special(right) {
            left.encode_utf16().cmp(right.encode_utf16())
        } else {
            left.as_bytes().cmp(right.as_bytes())
        }
    }
}
