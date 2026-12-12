//! Offsets between a text's bytes, as Rust counts them, and its UTF-16 code
//! units, as JavaScript counts them.

use std::ops::Range;

/// Where a text's bytes and its UTF-16 code units part: after each character
/// that takes more bytes than units, the byte and how many more bytes than
/// units precede it. An ASCII text has none.
pub(crate) struct Offsets(Vec<(usize, usize)>);

impl Offsets {
    pub(crate) fn new(text: &str) -> Self {
        let mut apart = 0;
        let mut parts = Vec::new();
        for (byte, character) in text.char_indices() {
            let wider = character.len_utf8() - character.len_utf16();
            if wider > 0 {
                apart += wider;
                parts.push((byte + character.len_utf8(), apart));
            }
        }
        Self(parts)
    }

    /// The UTF-16 offset of `byte`, a character boundary.
    pub(crate) fn at(&self, byte: usize) -> u32 {
        let before = self.0.partition_point(|&(part, _)| part <= byte);
        let apart = before.checked_sub(1).map_or(0, |last| self.0[last].1);
        (byte - apart) as u32
    }

    /// The UTF-16 range of `bytes`, which character boundaries bound.
    pub(crate) fn range(&self, bytes: &Range<usize>) -> (u32, u32) {
        (self.at(bytes.start), self.at(bytes.end))
    }
}

/// A path's `fieldText`: its line, and its UTF-16 range on that line.
pub(crate) fn field_text(field: &kaalang_svg::FieldText) -> [u32; 3] {
    let (start, end) = Offsets::new(&field.text).range(&field.range);
    [
        u32::try_from(field.line).expect("a diagram has few lines"),
        start,
        end,
    ]
}

/// The byte where the character holding each of the UTF-16 code units
/// `offsets` starts, or the end of `text` just past its last unit, in one pass
/// over it, in no particular order. An offset further on has none.
pub(crate) fn bytes(text: &str, offsets: &[u32]) -> Vec<usize> {
    let mut wanted = offsets.to_vec();
    wanted.sort_unstable();
    let mut wanted = wanted.into_iter().peekable();
    let mut found = Vec::with_capacity(offsets.len());
    let mut units = 0;
    for (byte, character) in text.char_indices() {
        if wanted.peek().is_none() {
            break;
        }
        units += character.len_utf16() as u32;
        while wanted.next_if(|&offset| offset < units).is_some() {
            found.push(byte);
        }
    }
    found.extend(wanted.filter(|&offset| offset == units).map(|_| text.len()));
    found
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A Cyrillic letter takes two bytes and one unit, an emoji four bytes and
    /// two units.
    const TEXT: &str = "// Пример 🦀\n";

    /// [`bytes`] for one offset, a character at a time.
    fn byte(text: &str, offset: u32) -> Option<usize> {
        let mut units = 0;
        for (byte, character) in text.char_indices() {
            units += character.len_utf16() as u32;
            if units > offset {
                return Some(byte);
            }
        }
        (units == offset).then_some(text.len())
    }

    #[test]
    fn every_boundary_counts_the_units_before_it() {
        let text = "aé€𐐀b\u{10FFFF}🦀 Пример\n";
        let mut units = 0;
        for (byte, character) in text.char_indices() {
            assert_eq!(Offsets::new(text).at(byte), units, "at {byte}");
            units += character.len_utf16() as u32;
        }
        assert_eq!(Offsets::new(text).at(text.len()), units);
    }

    #[test]
    fn an_ascii_text_keeps_no_parts() {
        assert_eq!(Offsets::new("plain").0, []);
    }

    #[test]
    fn a_wide_character_counts_its_utf16_units() {
        let offsets = Offsets::new(TEXT);
        assert_eq!(offsets.at(TEXT.find('🦀').unwrap()), 10);
        assert_eq!(offsets.at(TEXT.find('\n').unwrap()), 12);
    }

    #[test]
    fn a_cursor_on_either_unit_of_a_pair_stands_at_its_character() {
        let emoji = TEXT.find('🦀').unwrap();
        assert_eq!(byte(TEXT, 10), Some(emoji));
        assert_eq!(byte(TEXT, 11), Some(emoji));
        assert_eq!(byte(TEXT, 12), Some(emoji + '🦀'.len_utf8()));
    }

    #[test]
    fn many_offsets_find_the_bytes_one_finds() {
        let offsets: Vec<u32> = (0..16).rev().collect();
        let mut one_by_one: Vec<usize> = offsets.iter().filter_map(|&at| byte(TEXT, at)).collect();
        let mut together = bytes(TEXT, &offsets);
        one_by_one.sort_unstable();
        together.sort_unstable();
        assert_eq!(together, one_by_one);
    }

    #[test]
    fn a_cursor_stands_at_the_end_of_the_text_and_nowhere_past_it() {
        let end = Offsets::new(TEXT).at(TEXT.len());
        assert_eq!(byte(TEXT, end), Some(TEXT.len()));
        assert_eq!(byte(TEXT, end + 1), None);
    }
}
