//! Text adapted for CD-Text: any title or artist, from a tag, a file's name
//! or the user, as the disc will carry it.

use crate::album_title::{AlbumTitle, MAX_CHARS, is_printable_latin_1};
use crate::typed_text::{Artist, TrackTitle};
use unicode_normalization::UnicodeNormalization;
use unicode_normalization::char::is_combining_mark;

/// Text CD-Text can hold, or blank: trimmed, at most 80 characters, all of
/// them printable Latin-1.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct AdaptedText(String);

impl AdaptedText {
    /// The most characters a title or artist has on the disc.
    pub const MAX_CHARS: usize = MAX_CHARS;

    /// `text` as CD-Text can hold it. Nothing is refused: punctuation takes
    /// its plain form, letters outside Latin-1 lose their accents, any other
    /// character becomes "?", and the rest is trimmed and cut at 80
    /// characters. Blank when that leaves nothing readable.
    ///
    /// To tell whether CD-Text would carry `text` differently from how it
    /// reads, compare it with [`as_str`](Self::as_str).
    pub fn adapt(text: &str) -> AdaptedText {
        let mut plain = String::new();
        // Composed first, so a letter spelt with a combining accent is the
        // one Latin-1 may have. Marks still left have no such letter.
        for c in text.trim().nfc() {
            if let Some(punctuation) = plain_punctuation(c) {
                plain.push_str(punctuation);
            } else if let Some(letter) = without_accent(c) {
                plain.push(letter);
            } else if is_printable_latin_1(c) {
                plain.push(c);
            } else if !is_combining_mark(c) {
                plain.push(LOST);
            }
        }
        let cut: String = plain.trim().chars().take(MAX_CHARS).collect();
        let cut = cut.trim_end();
        if cut.contains(LOST) && !cut.contains(char::is_alphanumeric) {
            return AdaptedText::default();
        }
        AdaptedText(cut.replace(LOST, "?"))
    }

    pub fn is_blank(&self) -> bool {
        self.0.is_empty()
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

/// Stands for a character CD-Text can't hold until it becomes "?", to tell
/// it from a "?" that was in the text.
const LOST: char = char::REPLACEMENT_CHARACTER;

/// The plain form of punctuation (and of a space) outside Latin-1.
fn plain_punctuation(c: char) -> Option<&'static str> {
    Some(match c {
        '‘' | '’' | '‚' | '‛' | '′' | 'ʻ' | 'ʼ' => "'",
        '“' | '”' | '„' | '‟' | '″' => "\"",
        '‹' => "<",
        '›' => ">",
        // Hyphens, dashes and the minus sign.
        '\u{2010}'..='\u{2015}' | '\u{2212}' => "-",
        '…' => "...",
        '•' => "·",
        '⁄' => "/",
        // Spaces of other widths.
        '\u{2000}'..='\u{200A}' | '\u{202F}' | '\u{205F}' | '\u{3000}' => " ",
        _ => return None,
    })
}

/// The Latin-1 letter under the accents (or stroke) of a letter outside
/// Latin-1.
fn without_accent(c: char) -> Option<char> {
    let letter = match c {
        'Ł' => 'L',
        'ł' => 'l',
        'Đ' => 'D',
        'đ' => 'd',
        'Ħ' => 'H',
        'ħ' => 'h',
        'Ŧ' => 'T',
        'ŧ' => 't',
        'ı' => 'i',
        _ if is_printable_latin_1(c) => return None,
        _ => [c].into_iter().nfd().next()?,
    };
    // Letters only: "≠" isn't "=" with an accent.
    (is_printable_latin_1(letter) && letter.is_alphabetic()).then_some(letter)
}

/// The Album title rules allow only what CD-Text can hold.
impl From<&AlbumTitle> for AdaptedText {
    fn from(title: &AlbumTitle) -> Self {
        AdaptedText(title.as_str().to_owned())
    }
}

/// Typed titles follow the Album title's rules.
impl From<&TrackTitle> for AdaptedText {
    fn from(title: &TrackTitle) -> Self {
        AdaptedText(title.as_str().to_owned())
    }
}

/// Typed artists follow the Album title's rules.
impl From<&Artist> for AdaptedText {
    fn from(artist: &Artist) -> Self {
        AdaptedText(artist.as_str().to_owned())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn adapted(text: &str) -> String {
        AdaptedText::adapt(text).as_str().to_owned()
    }

    #[test]
    fn text_cd_text_can_hold_is_only_trimmed() {
        let text = "Ça va? Señor Müller's «Best» ½ £5 ÿ ~";
        assert_eq!(adapted(text), text);
        assert_eq!(adapted("  Road Trip '26\r\n"), "Road Trip '26");
        assert_eq!(adapted("???"), "???", "as it was, so it isn't blanked");
        assert_eq!(adapted(""), "");
    }

    #[test]
    fn punctuation_becomes_its_plain_form() {
        assert_eq!(
            adapted("Don’t “Stop” ‘Me’ ‚Now„"),
            "Don't \"Stop\" 'Me' 'Now\""
        );
        assert_eq!(
            adapted("1999–2004 — Live‐On‑Air −1"),
            "1999-2004 - Live-On-Air -1"
        );
        assert_eq!(adapted("Wait… 7″ ‹mix›"), "Wait... 7\" <mix>");
        assert_eq!(adapted("thin\u{2009}and\u{3000}wide"), "thin and wide");
    }

    #[test]
    fn letters_outside_latin_1_lose_their_accents() {
        assert_eq!(adapted("Dvořák, Janáček"), "Dvorák, Janácek");
        assert_eq!(
            adapted("Sigur Rós – Ágætis byrjun"),
            "Sigur Rós - Ágætis byrjun"
        );
        assert_eq!(adapted("Nguyễn Ánh"), "Nguyen Ánh");
        assert_eq!(
            adapted("Łódź đ ħ ŧ ı"),
            "Lódz d h t i",
            "strokes and dots too"
        );
        assert_eq!(adapted("ǿ ǣ"), "ø æ", "a Latin-1 letter under the accent");
    }

    #[test]
    fn letters_spelt_with_combining_accents_are_the_same_letters() {
        assert_eq!(adapted("Beyonce\u{301}"), "Beyoncé");
        assert_eq!(adapted("Dvor\u{30C}a\u{301}k"), "Dvorák");
        assert_eq!(adapted("x\u{302}"), "x", "no single character for it");
    }

    #[test]
    fn anything_else_becomes_a_question_mark() {
        assert_eq!(adapted("夜に駆ける (remix)"), "????? (remix)");
        assert_eq!(adapted("Кино live"), "???? live");
        assert_eq!(adapted("I ❤\u{FE0F} 1 ≠ 2 €"), "I ? 1 ? 2 ?");
    }

    #[test]
    fn control_characters_become_question_marks() {
        assert_eq!(adapted("Side\tA\u{0}B\u{85}C"), "Side?A?B?C");
    }

    #[test]
    fn text_with_nothing_readable_left_is_blank() {
        assert_eq!(adapted("東京"), "");
        assert_eq!(adapted("「東京」 - 大阪!"), "", "only punctuation survives");
        assert_eq!(adapted("\u{1}"), "");
        assert_eq!(adapted("\u{301}"), "");
        assert_eq!(adapted(&format!("{}a", "東".repeat(80))), "", "once cut");
        assert_eq!(adapted("!!!"), "!!!", "nothing was lost");
    }

    #[test]
    fn text_over_80_characters_is_cut() {
        assert_eq!(adapted(&"é".repeat(81)), "é".repeat(80));
        assert_eq!(adapted(&"é".repeat(80)), "é".repeat(80));
        assert_eq!(
            adapted(&format!("{}…", "a".repeat(79))),
            format!("{}.", "a".repeat(79))
        );
        assert_eq!(
            adapted(&format!("{} b", "a".repeat(79))),
            "a".repeat(79),
            "no space left at the end"
        );
    }

    #[test]
    fn adapted_text_follows_the_album_titles_rules() {
        for text in ["“Dvořák”\t東京", "  … ", "東京", &"ab ".repeat(40)] {
            let adapted = adapted(text);
            let title = crate::AlbumTitle::parse(&adapted).unwrap();
            assert_eq!(title.map_or(String::new(), |t| t.to_string()), adapted);
        }
    }

    #[test]
    fn an_album_title_is_already_adapted() {
        let title = crate::AlbumTitle::parse("Café del Mar").unwrap().unwrap();
        assert_eq!(AdaptedText::from(&title).as_str(), "Café del Mar");
    }

    #[test]
    fn a_typed_track_title_or_artist_is_already_adapted() {
        let title = TrackTitle::parse("Ágætis byrjun").unwrap().unwrap();
        assert_eq!(AdaptedText::from(&title).as_str(), "Ágætis byrjun");
        let artist = Artist::parse("Sigur Rós").unwrap().unwrap();
        assert_eq!(AdaptedText::from(&artist).as_str(), "Sigur Rós");
    }
}
