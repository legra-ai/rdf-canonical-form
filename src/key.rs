//! [`SortKey`] — bytes whose order is the order of the text they encode.

use serde::{Deserialize, Serialize};

/// A sequence of texts and markers that compares, byte by byte, as the
/// sequence itself: element by element, text by UTF-16 code unit, and a text
/// before every longer one that begins with it.
#[derive(Debug, Clone, Default, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub(crate) struct SortKey(#[serde(with = "serde_bytes")] Vec<u8>);

impl SortKey {
    /// The key of one text.
    pub(crate) fn of(text: &str) -> Self {
        let mut key = Self::default();
        key.text(text);
        key
    }

    pub(crate) fn marker(&mut self, marker: u8) {
        self.0.push(marker);
    }

    /// Append `text` and its end.
    pub(crate) fn text(&mut self, text: &str) {
        self.open_text(text);
        self.end_text();
    }

    /// Append `text` without its end, so that more of it can follow.
    pub(crate) fn open_text(&mut self, text: &str) {
        let bytes = text.as_bytes();
        // Only a NUL and a character above U+FFFF need another encoding.
        if !bytes.iter().any(|byte| *byte == 0 || *byte >= 0xF0) {
            self.0.extend_from_slice(bytes);
            return;
        }
        for character in text.chars() {
            match character {
                '\0' => self.0.extend([0x00, 0xFF]),
                '\u{10000}'.. => {
                    for unit in character.encode_utf16(&mut [0; 2]) {
                        self.surrogate(*unit);
                    }
                }
                _ => {
                    self.0
                        .extend_from_slice(character.encode_utf8(&mut [0; 4]).as_bytes());
                }
            }
        }
    }

    pub(crate) fn end_text(&mut self) {
        self.0.extend([0x00, 0x01]);
    }

    /// One surrogate as if it were a character: its three bytes sort between
    /// those of U+D7FF and U+E000.
    fn surrogate(&mut self, unit: u16) {
        let [high, low] = unit.to_be_bytes();
        self.0.extend([
            0xE0 | (high >> 4),
            0x80 | ((high & 0x0F) << 2) | (low >> 6),
            0x80 | (low & 0x3F),
        ]);
    }

    pub(crate) fn len(&self) -> usize {
        self.0.len()
    }

    pub(crate) fn since(&self, start: usize) -> &[u8] {
        &self.0[start..]
    }

    pub(crate) fn truncate(&mut self, length: usize) {
        self.0.truncate(length);
    }

    pub(crate) fn append(&mut self, other: &Self) {
        self.0.extend_from_slice(&other.0);
    }

    /// The heap and inline bytes this key holds.
    pub(crate) fn retained_bytes(&self) -> usize {
        size_of::<Self>() + self.0.capacity()
    }
}

#[cfg(test)]
mod tests {
    use {super::SortKey, crate::text::Utf16Order, proptest::prelude::*};

    /// Text that is dense in the characters whose order is special.
    fn text() -> impl Strategy<Value = String> {
        proptest::collection::vec(
            prop_oneof![
                Just('\0'),
                Just('\u{1}'),
                Just('a'),
                Just('b'),
                Just('\u{D7FF}'),
                Just('\u{E000}'),
                Just('\u{FFFD}'),
                Just('\u{10000}'),
                Just('\u{10FFFF}'),
                any::<char>(),
            ],
            0..6,
        )
        .prop_map(String::from_iter)
    }

    proptest! {
        #[test]
        fn keys_compare_as_java_strings(
            left in (text(), text()),
            right in (text(), text()),
        ) {
            let key = |(first, second): &(String, String)| {
                let mut key = SortKey::of(first);
                key.text(second);
                key
            };
            let units = |(first, second): &(String, String)| {
                [first, second].map(|text| {
                    text.encode_utf16().collect::<Vec<_>>()
                })
            };
            let expected = units(&left).cmp(&units(&right));
            prop_assert_eq!(key(&left).cmp(&key(&right)), expected);
            prop_assert_eq!(
                Utf16Order::compare(&left.0, &right.0),
                units(&left)[0].cmp(&units(&right)[0])
            );
        }
    }
}
