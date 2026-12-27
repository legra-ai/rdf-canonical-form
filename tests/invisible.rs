//! The list of invisible characters, the search for them and their codes.

use std::{hint::black_box, ops::RangeInclusive, time::Instant};

use proptest::prelude::*;
use rdf_canonical_form::{InvisibleCharacter, InvisibleCharacters};

/// The list. A change to it changes the documents of everyone.
const LIST: [RangeInclusive<u32>; 8] = [
    0x0000..=0x001F,
    0x007F..=0x009F,
    0x200B..=0x200B,
    0x2028..=0x202E,
    0x2060..=0x2060,
    0x2066..=0x2069,
    0xFEFF..=0xFEFF,
    0xFFF9..=0xFFFB,
];

/// The search, one character after the other.
fn simple(text: &str) -> Option<(usize, char)> {
    text.char_indices()
        .find(|(_, character)| InvisibleCharacters::contains(*character))
}

fn quick(text: &str) -> Option<(usize, char)> {
    InvisibleCharacters::first_in(text).map(|(position, found)| (position, found.get()))
}

#[test]
fn the_list_is_exactly_this_in_all_of_unicode() {
    let mut count = 0;
    for character in '\0'..=char::MAX {
        let code = u32::from(character);
        let is_listed = LIST.iter().any(|range| range.contains(&code));
        assert_eq!(
            InvisibleCharacters::contains(character),
            is_listed,
            "U+{code:04X}"
        );
        assert_eq!(InvisibleCharacter::new(character).is_some(), is_listed);
        let mut buffer = [0; 4];
        let found = quick(character.encode_utf8(&mut buffer));
        assert_eq!(found, is_listed.then_some((0, character)), "U+{code:04X}");
        count += usize::from(is_listed);
    }
    assert_eq!(count, 82);
}

#[test]
fn what_text_needs_is_not_on_the_list() {
    for character in [
        '\u{AD}', '\u{61C}', '\u{200C}', '\u{200D}', '\u{200E}', '\u{200F}',
    ] {
        assert!(!InvisibleCharacters::contains(character), "{character:?}");
    }
}

#[test]
fn every_code_has_four_digits_in_capitals() {
    let code = |character| InvisibleCharacter::new(character).unwrap().to_string();
    assert_eq!(code('\0'), "\\u0000");
    assert_eq!(code('\n'), "\\u000A");
    assert_eq!(code('\u{200B}'), "\\u200B");
    assert_eq!(code('\u{FEFF}'), "\\uFEFF");
    for listed in LIST.into_iter().flatten().filter_map(char::from_u32) {
        let code = code(listed);
        assert_eq!(code.len(), 6);
        let digits = code.strip_prefix("\\u").unwrap();
        assert_eq!(u32::from_str_radix(digits, 16), Ok(u32::from(listed)));
        assert_eq!(digits, digits.to_uppercase());
    }
}

/// The search looks at 32 bytes at a time: every place in and around them.
#[test]
fn a_character_is_found_at_every_position() {
    for listed in LIST.into_iter().flatten().filter_map(char::from_u32) {
        for filler in ["a", "é", "中", "’", "，", "😀"] {
            for before in 0..70 {
                let start = filler.repeat(before);
                let text = format!("{start}{listed}{}\u{200B}", filler.repeat(40));
                assert_eq!(quick(&text), Some((start.len(), listed)));
            }
        }
    }
}

fn character() -> impl Strategy<Value = char> {
    prop_oneof![
        40 => proptest::char::range(' ', '~'),
        10 => any::<char>(),
        // The neighbours of the list, which start with the same bytes.
        10 => proptest::char::range('\u{A0}', '\u{FF}'),
        10 => proptest::char::range('\u{2000}', '\u{2070}'),
        10 => proptest::char::range('\u{FE00}', '\u{FFFF}'),
        10 => proptest::char::range('\u{4E00}', '\u{9FFF}'),
        1 => proptest::char::range('\0', '\u{9F}'),
    ]
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(4_000))]

    #[test]
    fn the_quick_search_equals_the_simple_one(
        text in proptest::collection::vec(character(), 0..200),
    ) {
        let text: String = text.into_iter().collect();
        // From each character that is found on, as a writer goes on.
        let mut rest = text.as_str();
        loop {
            let found = quick(rest);
            prop_assert_eq!(found, simple(rest));
            let Some((position, character)) = found else { break };
            rest = &rest[position + character.len_utf8()..];
        }
    }
}

/// Run with `cargo test --release --test invisible -- --ignored --nocapture`.
#[test]
#[ignore = "a measurement"]
fn measure_the_search() {
    const BYTES: usize = 64 * 1024 * 1024;
    let texts = [
        (
            "plain ASCII",
            "A contract is an agreement between two parties. ",
        ),
        (
            "accented",
            "Un contrat lie les créanciers à l'égard des débiteurs, où qu'ils soient. ",
        ),
        (
            "typographic",
            "The lender’s “right of set-off” – a borrower’s duty, in § 4. ",
        ),
        (
            "Chinese",
            "合同是双方当事人之间设立、变更、终止民事权利义务关系的协议，依法成立。",
        ),
    ];
    for (name, sentence) in texts {
        for (kind, repeat) in [("label", 1), ("64 KiB", 64 * 1024 / sentence.len())] {
            let text = sentence.repeat(repeat);
            let rounds = BYTES / text.len();
            let speed = |search: fn(&str) -> Option<(usize, char)>| {
                let started = Instant::now();
                for _ in 0..rounds {
                    assert!(black_box(search(black_box(&text))).is_none());
                }
                #[expect(clippy::cast_precision_loss, reason = "a measurement")]
                let bytes = (rounds * text.len()) as f64;
                bytes / started.elapsed().as_secs_f64() / 1e9
            };
            // The best of five: the machine does other work as well.
            let best = |search| (0..5).map(|_| speed(search)).fold(0.0, f64::max);
            println!(
                "{name}, {kind} of {} bytes: {:.1} GB/s, simple loop {:.1} GB/s",
                text.len(),
                best(quick),
                best(simple)
            );
        }
    }
}
