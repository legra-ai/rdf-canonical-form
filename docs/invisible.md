---
title: Invisible characters
nav_order: 6
permalink: /invisible/
---

# Invisible characters

A label can say `loan` and still not be equal to `loan`: a zero-width space,
U+200B, may stand in the middle, and nobody sees it. A writer for people should
show it as a code:

```turtle
ex:a rdfs:label "loan" .
ex:b rdfs:label "lo\u200Ban" .
```

`InvisibleCharacters` is the list of
the characters to treat like that, so that all writers do the same.

## The list

| Characters | Why |
| --- | --- |
| U+0000 to U+001F, U+007F to U+009F | Controls. They have no picture, and some act on a terminal. |
| U+200B, U+2060, U+FEFF | Zero-width space, word joiner and byte order mark. They take no room at all. |
| U+2028, U+2029 | Line and paragraph separator. Some programs start a new line there, others do not. |
| U+202A to U+202E, U+2066 to U+2069 | Embeddings, overrides and isolates. They can show a whole stretch of text in another order than it is written. |
| U+FFF9 to U+FFFB | Marks around annotations between lines. Hardly any program shows them. |

Some characters are not on the list although nobody sees them, because text
needs them:

| Characters | What they are for |
| --- | --- |
| U+00AD | Soft hyphen: where a long word may be divided. |
| U+200C, U+200D | Zero-width non-joiner and joiner: the spelling of Persian and of languages of India, and many emoji. |
| U+061C, U+200E, U+200F | Direction marks: they put a full stop or a number in its right place next to Arabic or Hebrew. Each acts like one letter, and does not turn the text around it. |

The list is fixed. It is no category of Unicode, because those change with its
versions, and your documents would change with them.

## Using it in a writer

`first_in` finds the first character of the list in a text. Copy what comes
before it, write the code, and go on after it:

<!-- excerpt of tests/example.rs -->
```rust
while let Some((position, invisible)) = InvisibleCharacters::first_in(text) {
    let (visible, rest) = text.split_at(position);
    written.push_str(visible);
    match invisible.get() {
        '\t' => written.push_str("\\t"),
        '\n' => written.push_str("\\n"),
        '\r' => written.push_str("\\r"),
        _ => write!(written, "{invisible}")?,
    }
    text = &rest[invisible.get().len_utf8()..];
}
written.push_str(text);
```

- **Tab, line feed and carriage return** are on the list, because they are
  controls. Your syntax may have short forms for them, as here, or allow them
  as they are in long strings. Decide that first.
- **The code** has four hexadecimal digits in capitals: `\u200B`. No character
  of the list needs the long form `\U`.
- **Quotation marks and backslashes** are visible, so they are not on the
  list. Your writer still has to escape them.

## Not for canonical N-Triples and N-Quads

Their specifications say which characters are written as codes, and that is
another list. Text that is hashed, signed or compared must follow it. The
orders and labels of this crate do not use `InvisibleCharacters`.
