//! Titles and artists as the user types them. They share the Album title's
//! rules, so whatever is typed can go on the disc as CD-Text unchanged.

use crate::album_title::{MAX_CHARS, is_printable_latin_1};

/// What typed text is for, which its errors name.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TextKind {
    Title,
    Artist,
}

/// Why typed text can't be a title or an artist. Displays as the field error.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TypedTextError {
    /// Over 80 characters.
    TooLong(TextKind),
    /// This character, the first of its kind, isn't printable Latin-1.
    NotLatin1(TextKind, char),
}

impl std::fmt::Display for TypedTextError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let (Self::TooLong(kind) | Self::NotLatin1(kind, _)) = self;
        let texts = match kind {
            TextKind::Title => "titles",
            TextKind::Artist => "artists",
        };
        match self {
            Self::TooLong(_) => {
                write!(f, "CD-Text {texts} are limited to {MAX_CHARS} characters.")
            }
            Self::NotLatin1(_, c) => {
                if c.is_control() {
                    write!(f, "CD-Text {texts} can't hold U+{:04X}.", u32::from(*c))?;
                } else {
                    write!(f, "CD-Text {texts} can't hold “{c}”.")?;
                }
                f.write_str(" Use letters, digits and punctuation from Western European languages.")
            }
        }
    }
}

impl std::error::Error for TypedTextError {}

/// The text the user typed, trimmed: `Ok(None)` when nothing is left, or why
/// CD-Text can't hold it. A character outside Latin-1 is reported before the
/// length.
pub(crate) fn parse(text: &str, kind: TextKind) -> Result<Option<String>, TypedTextError> {
    let text = text.trim();
    if let Some(c) = text.chars().find(|&c| !is_printable_latin_1(c)) {
        return Err(TypedTextError::NotLatin1(kind, c));
    }
    if text.chars().count() > MAX_CHARS {
        return Err(TypedTextError::TooLong(kind));
    }
    Ok((!text.is_empty()).then(|| text.to_owned()))
}

/// A title the user typed for one track, in place of its file's tag title.
/// Valid as an [`AlbumTitle`](crate::AlbumTitle) is.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TrackTitle(String);

impl TrackTitle {
    /// The title the user typed, `Ok(None)` when it's blank.
    pub fn parse(text: &str) -> Result<Option<Self>, TypedTextError> {
        Ok(parse(text, TextKind::Title)?.map(Self))
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

/// An artist the user typed, for the album or for one track. Valid as an
/// [`AlbumTitle`](crate::AlbumTitle) is.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Artist(String);

impl Artist {
    /// The artist the user typed, `Ok(None)` when it's blank.
    pub fn parse(text: &str) -> Result<Option<Self>, TypedTextError> {
        Ok(parse(text, TextKind::Artist)?.map(Self))
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_track_title_follows_the_album_titles_rules() {
        let title = TrackTitle::parse("  Denim Heart ").unwrap().unwrap();
        assert_eq!(title.as_str(), "Denim Heart");
        assert_eq!(TrackTitle::parse("   "), Ok(None));
        assert!(TrackTitle::parse(&"é".repeat(80)).is_ok());
        assert_eq!(
            TrackTitle::parse(&"a".repeat(81)).unwrap_err().to_string(),
            "CD-Text titles are limited to 80 characters."
        );
        assert_eq!(
            TrackTitle::parse("Summer ★ mix").unwrap_err().to_string(),
            "CD-Text titles can't hold “★”. Use letters, digits and punctuation from Western European languages."
        );
    }

    #[test]
    fn an_artist_is_trimmed_and_a_blank_one_is_none() {
        let artist = Artist::parse("  Sigur Rós ").unwrap().unwrap();
        assert_eq!(artist.as_str(), "Sigur Rós");
        assert_eq!(Artist::parse(""), Ok(None));
        assert_eq!(Artist::parse("   "), Ok(None));
    }

    #[test]
    fn artist_errors_say_artists() {
        assert!(Artist::parse(&"é".repeat(80)).is_ok());
        assert_eq!(
            Artist::parse(&"a".repeat(81)).unwrap_err().to_string(),
            "CD-Text artists are limited to 80 characters."
        );
        assert_eq!(
            Artist::parse("Сплин").unwrap_err().to_string(),
            "CD-Text artists can't hold “С”. Use letters, digits and punctuation from Western European languages."
        );
        assert_eq!(
            Artist::parse("Side\tA").unwrap_err().to_string(),
            "CD-Text artists can't hold U+0009. Use letters, digits and punctuation from Western European languages."
        );
    }
}
