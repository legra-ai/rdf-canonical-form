//! [`InvisibleCharacters`] — the characters that a writer writes as codes.

use std::{fmt, ops::Range};

/// The characters that nobody sees in a text, or that change how the text
/// around them is shown. A writer for people writes them as codes, so that
/// they cannot hide a difference between two texts or make a text look like
/// another one.
///
/// | On the list | Why |
/// | --- | --- |
/// | U+0000 to U+001F, U+007F to U+009F | Controls. They have no picture, and some act on a terminal. |
/// | U+200B, U+2060, U+FEFF | Zero-width space, word joiner and byte order mark. They take no room at all. |
/// | U+2028, U+2029 | Line and paragraph separator. Some programs start a new line there, others do not. |
/// | U+202A to U+202E, U+2066 to U+2069 | Embeddings, overrides and isolates. They can show a whole stretch of text in another order than it is written. |
/// | U+FFF9 to U+FFFB | Marks around annotations between lines. Hardly any program shows them. |
///
/// Some characters are left out on purpose, although nobody sees them,
/// because text needs them:
///
/// | Not on the list | What it is for |
/// | --- | --- |
/// | U+00AD | Soft hyphen: where a long word may be divided. |
/// | U+200C, U+200D | Zero-width non-joiner and joiner: the spelling of Persian and of languages of India, and many emoji. |
/// | U+061C, U+200E, U+200F | Direction marks: they put a full stop or a number in its right place next to Arabic or Hebrew. Each acts like one letter, and does not turn the text around it. |
///
/// The list is fixed. It is no category of Unicode, because those change
/// with its versions, and a document would change with them.
///
/// **Not for canonical N-Triples and N-Quads.** Their specifications say
/// which characters are written as codes, and that is another list. Text that
/// is hashed, signed or compared must follow it. Nothing in this crate that
/// orders statements or makes labels uses this type.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct InvisibleCharacters;

impl InvisibleCharacters {
    /// How many bytes are looked at together.
    const LANE: usize = 32;

    /// Whether `character` is on the list.
    #[must_use]
    pub const fn contains(character: char) -> bool {
        matches!(
            character,
            '\0'..='\u{1F}'
                | '\u{7F}'..='\u{9F}'
                | '\u{200B}'
                | '\u{2028}'..='\u{202E}'
                | '\u{2060}'
                | '\u{2066}'..='\u{2069}'
                | '\u{FEFF}'
                | '\u{FFF9}'..='\u{FFFB}'
        )
    }

    /// The first character of `text` that is on the list, with the position
    /// of its first byte.
    ///
    /// Nearly no text has one, so this is made to pass over text quickly: a
    /// writer copies what comes before the position without a look at each
    /// character. Tab, line feed and carriage return are on the list, so they
    /// are found as well.
    #[must_use]
    pub fn first_in(text: &str) -> Option<(usize, InvisibleCharacter)> {
        let (lanes, _) = text.as_bytes().as_chunks::<{ Self::LANE }>();
        let mut start = 0;
        for lane in lanes {
            let end = start + Self::LANE;
            if Self::may_start_in(lane)
                && let Some(found) = Self::first_from(text, start..end)
            {
                return Some(found);
            }
            start = end;
        }
        Self::first_from(text, start..text.len())
    }

    /// Whether a character of the list can start in `lane`. Looks at every
    /// byte without a branch, which compilers turn into vector instructions.
    fn may_start_in(lane: &[u8; Self::LANE]) -> bool {
        lane.iter()
            .fold(false, |found, byte| found | Self::may_start_with(*byte))
    }

    /// Whether a character of the list can start with `byte`: an ASCII
    /// control, or C2, E2 or EF, which start all others. In UTF-8 those three
    /// never stand inside a character.
    #[expect(
        clippy::needless_bitwise_bool,
        reason = "measured: with `matches!` the search was up to eleven times slower"
    )]
    const fn may_start_with(byte: u8) -> bool {
        (byte < 0x20) | (byte == 0x7F) | (byte == 0xC2) | (byte == 0xE2) | (byte == 0xEF)
    }

    /// The first character of the list that starts in `range`.
    fn first_from(text: &str, range: Range<usize>) -> Option<(usize, InvisibleCharacter)> {
        let start = range.start;
        let bytes = text.as_bytes()[range].iter().enumerate();
        bytes
            .filter(|(_, byte)| Self::may_start_with(**byte))
            .find_map(|(offset, _)| {
                let position = start + offset;
                let character = text[position..].chars().next()?;
                Some((position, InvisibleCharacter::new(character)?))
            })
    }
}

/// A character of the list [`InvisibleCharacters`].
///
/// It is displayed as its code: `\u200B`, with four hexadecimal digits in
/// capitals. That is an escape in Turtle, `TriG`, N-Triples and N-Quads. No
/// character of the list needs the long form `\U`.
///
/// Tab, line feed and carriage return are on the list. Many syntaxes have
/// short forms for them, such as `\n`, or allow them as they are in long
/// strings. A writer decides that first, and displays only the others.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct InvisibleCharacter(char);

impl InvisibleCharacter {
    /// The character, if it is on the list.
    #[must_use]
    pub const fn new(character: char) -> Option<Self> {
        if InvisibleCharacters::contains(character) {
            Some(Self(character))
        } else {
            None
        }
    }

    /// The character itself.
    #[must_use]
    pub const fn get(self) -> char {
        self.0
    }
}

impl fmt::Display for InvisibleCharacter {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(formatter, "\\u{:04X}", u32::from(self.0))
    }
}
