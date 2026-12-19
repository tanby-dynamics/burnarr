//! The Album title: what the user calls a project's audio CD, burned to the
//! disc as its CD-Text title.

use crate::typed_text::{self, TextKind, TypedTextError};

/// The most characters a CD-Text title or artist holds.
pub(crate) const MAX_CHARS: usize = 80;

/// A valid Album title: trimmed, not empty, at most 80 characters, all of
/// them printable Latin-1 (CD-Text block 0 is ISO-8859-1).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AlbumTitle(String);

impl AlbumTitle {
    /// The title the user typed, trimmed: `Ok(None)` when nothing is left,
    /// or why it can't be a CD-Text title. A character outside Latin-1 is
    /// reported before the length.
    pub fn parse(text: &str) -> Result<Option<AlbumTitle>, TypedTextError> {
        Ok(typed_text::parse(text, TextKind::Title)?.map(AlbumTitle))
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl std::fmt::Display for AlbumTitle {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

/// Latin-1 without its control characters.
pub(crate) fn is_printable_latin_1(c: char) -> bool {
    matches!(c, ' '..='~' | '\u{A0}'..='\u{FF}')
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn spaces_around_the_title_are_trimmed() {
        let title = AlbumTitle::parse("  Road Trip '26 ").unwrap().unwrap();
        assert_eq!(title.as_str(), "Road Trip '26");
    }

    #[test]
    fn an_empty_or_blank_title_is_no_title() {
        assert_eq!(AlbumTitle::parse(""), Ok(None));
        assert_eq!(AlbumTitle::parse("   "), Ok(None));
    }

    #[test]
    fn eighty_characters_fit_and_eighty_one_dont() {
        let eighty = "é".repeat(80);
        assert_eq!(
            AlbumTitle::parse(&eighty).unwrap().unwrap().as_str(),
            eighty,
            "characters, not bytes"
        );
        let error = AlbumTitle::parse(&"a".repeat(81)).unwrap_err();
        assert_eq!(error, TypedTextError::TooLong(TextKind::Title));
        assert_eq!(
            error.to_string(),
            "CD-Text titles are limited to 80 characters."
        );
        assert!(
            AlbumTitle::parse(&format!("  {}  ", "a".repeat(80))).is_ok(),
            "trimmed before counting"
        );
    }

    #[test]
    fn latin_1_letters_and_punctuation_are_allowed() {
        let text = "Ça va? Señor Müller's «Best» ½ £5 ÿ ~";
        assert_eq!(AlbumTitle::parse(text).unwrap().unwrap().as_str(), text);
    }

    #[test]
    fn the_first_character_outside_latin_1_is_named() {
        let error = AlbumTitle::parse("Summer ★ mix 🙂").unwrap_err();
        assert_eq!(error, TypedTextError::NotLatin1(TextKind::Title, '★'));
        assert_eq!(
            error.to_string(),
            "CD-Text titles can't hold “★”. Use letters, digits and punctuation from Western European languages."
        );
        assert_eq!(
            AlbumTitle::parse("€uro").unwrap_err(),
            TypedTextError::NotLatin1(TextKind::Title, '€'),
            "Windows-1252 isn't Latin-1"
        );
    }

    #[test]
    fn control_characters_are_refused_by_their_code() {
        let error = AlbumTitle::parse("Side\tA").unwrap_err();
        assert_eq!(error, TypedTextError::NotLatin1(TextKind::Title, '\t'));
        assert_eq!(
            error.to_string(),
            "CD-Text titles can't hold U+0009. Use letters, digits and punctuation from Western European languages."
        );
    }

    #[test]
    fn a_character_outside_latin_1_is_named_before_the_length() {
        let text = format!("{}★", "a".repeat(90));
        assert_eq!(
            AlbumTitle::parse(&text).unwrap_err(),
            TypedTextError::NotLatin1(TextKind::Title, '★')
        );
    }
}
