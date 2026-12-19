//! CD-Text: titles and artists as the packs a disc's lead-in carries, and as
//! the R-W subcode IMAPI2 writes them with. Pure; IMAPI2 has no CD-Text API
//! of its own, so burnarr encodes it and hands the subcode over.
//!
//! The format: SCSI Multimedia Commands 3 (MMC-3), Annex J, as worked
//! through in libburn's doc/cdtext.txt and doc/cookbook.txt (Thomas
//! Schmitt), whose published packs the tests check against. CD-Text is
//! grouped in blocks, one per language; burnarr writes block 0 only, in
//! ISO-8859-1: titles, artists and the size information.

use burnarr_project::{AdaptedText, AlbumTitle, MAX_TRACKS};

/// Bytes in a pack: a 4-byte header, 12 bytes of text, a 2-byte CRC.
pub const PACK_LEN: usize = 18;

/// Bytes of R-W subcode a sector carries: 96 six-bit symbols.
pub const SUBCODE_PER_SECTOR: usize = 96;

/// R-W symbols a pack fills: its 144 bits, 6 at a time.
const SYMBOLS_PER_PACK: usize = 24;

/// A title and an artist, each blank when there is none: the album's, or one
/// track's. As [`AdaptedText`] to encode, or as `String`s when read.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Names<T = AdaptedText> {
    pub title: T,
    pub artist: T,
}

/// What a disc's CD-Text says: the album's title and artist, and each
/// track's, in track order from track 1.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct DiscText<T = AdaptedText> {
    pub album: Names<T>,
    pub tracks: Vec<Names<T>>,
}

/// The CD-Text to burn: block 0's packs, in order.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CdText {
    packs: Vec<[u8; PACK_LEN]>,
    shortened: bool,
}

impl CdText {
    /// CD-Text for a disc of `tracks` tracks with only an album title: every
    /// track's title is empty, and there are no performers.
    pub fn album(title: &AlbumTitle, tracks: u8) -> Result<CdText, CdTextError> {
        CdText::encode(&DiscText {
            album: Names {
                title: title.into(),
                artist: AdaptedText::default(),
            },
            tracks: vec![Names::default(); tracks.into()],
        })
    }

    /// CD-Text for a disc: block 0 in ISO-8859-1, a TITLE for the album
    /// (track 0) and each track (numbered from 1), then a PERFORMER for each
    /// of them if any has an artist, then the size information.
    ///
    /// Every track gets a text, empty or not, because a pack type used at
    /// all should have one text for the disc and one for each track
    /// (libburn's doc/cdtext.txt).
    ///
    /// A block holds 256 packs. When the texts need more, the longest are
    /// shortened to one common length, the largest that fits, and
    /// [`is_shortened`](Self::is_shortened) says so.
    pub fn encode(disc: &DiscText) -> Result<CdText, CdTextError> {
        let tracks = disc.tracks.len();
        if !(1..=MAX_TRACKS).contains(&tracks) {
            return Err(CdTextError::Tracks(tracks));
        }
        let names = || std::iter::once(&disc.album).chain(&disc.tracks);
        let mut types: Vec<(u8, Vec<Vec<u8>>)> =
            vec![(TITLE, names().map(|n| latin_1(&n.title)).collect())];
        if names().any(|n| !n.artist.is_blank()) {
            types.push((PERFORMER, names().map(|n| latin_1(&n.artist)).collect()));
        }
        let shortened = fit(&mut types);
        let mut text = CdText {
            packs: Vec::new(),
            shortened,
        };
        for (pack_type, texts) in &types {
            text.add_texts(*pack_type, texts);
        }
        text.add_size_information(tracks as u8);
        Ok(text)
    }

    /// Appends the three size information packs (type 0x8F), which sum up
    /// the block: their 36 bytes of text, as libburn's doc/cdtext.txt lays
    /// them out, are the character code, the first and last track, the
    /// copyright flag, a pack count for each type 0x80 to 0x8F, the last
    /// sequence number of blocks 0 to 7, and the language of blocks 0 to 7.
    fn add_size_information(&mut self, tracks: u8) {
        let before = self.packs.len();
        let mut info = [0u8; SIZE_PACKS * TEXT_LEN];
        info[0] = ISO_8859_1;
        info[1] = 1;
        info[2] = tracks;
        info[3] = NOT_COPYRIGHTED;
        for pack in &self.packs {
            info[4 + usize::from(pack[0] - 0x80)] += 1;
        }
        info[4 + usize::from(SIZE_INFORMATION - 0x80)] = SIZE_PACKS as u8;
        info[20] = (before + SIZE_PACKS - 1) as u8;
        info[28] = ENGLISH;
        for (part, text) in info.chunks(TEXT_LEN).enumerate() {
            let seq = (before + part) as u8;
            let text = text.try_into().expect("12 bytes");
            self.packs
                .push(make_pack([SIZE_INFORMATION, part as u8, seq, 0], text));
        }
    }

    /// Appends the packs of one type: the album's text (track 0), then each
    /// track's, all in Latin-1.
    ///
    /// The texts run on from pack to pack, each ended by a zero byte, and
    /// the last pack is padded with zeros. A pack's header names the track
    /// and character position of its first byte: how many characters of
    /// that text came before it, at most 15 (MMC-3 Annex J, as libburn's
    /// doc/cdtext.txt and libmirage's cdtext-coder.c read it).
    fn add_texts(&mut self, pack_type: u8, texts: &[Vec<u8>]) {
        let bytes: Vec<(u8, u8, u8)> = texts
            .iter()
            .enumerate()
            .flat_map(|(track, text)| {
                text.iter()
                    .copied()
                    .chain([0])
                    .enumerate()
                    .map(move |(pos, b)| (track as u8, pos.min(15) as u8, b))
            })
            .collect();
        for chunk in bytes.chunks(TEXT_LEN) {
            let (track, pos, _) = chunk[0];
            let mut text = [0; TEXT_LEN];
            for (slot, &(_, _, b)) in text.iter_mut().zip(chunk) {
                *slot = b;
            }
            let seq = self.packs.len() as u8;
            self.packs
                .push(make_pack([pack_type, track, seq, pos], text));
        }
    }

    /// Whether any text was shortened to fit the block.
    pub fn is_shortened(&self) -> bool {
        self.shortened
    }

    /// The packs, in the order they go round the lead-in.
    pub fn packs(&self) -> &[[u8; PACK_LEN]] {
        &self.packs
    }

    /// R-W subcode for `sectors` sectors, 96 bytes each, in the form
    /// `IRawCDImageCreator::AddSubcodeRWGenerator` takes: one six-bit
    /// symbol a byte, its top two bits (P and Q) clear, de-interleaved
    /// (`IMAPI_FORMAT2_RAW_CD_SUBCODE_IS_COOKED`: "corrected and
    /// de-interleaved R-W sub-channel data"). CD-Text in the lead-in isn't
    /// interleaved, so the raw form is the same bytes (cdrdao's
    /// CdTextSubChannelEncoder.cc writes it so). That a drive puts them on
    /// the disc and a player reads them isn't proven yet (#52).
    ///
    /// Each sector holds four packs as symbols, and the packs go round and
    /// round until the sectors are full: the lead-in repeats its CD-Text
    /// all the way through (libburn's doc/cookbook.txt). Which sectors of
    /// the image this must fill is the writer's business.
    ///
    /// Microsoft Learn: IRawCDImageCreator::AddSubcodeRWGenerator,
    /// IMAPI_FORMAT2_RAW_CD_DATA_SECTOR_TYPE.
    pub fn subcode(&self, sectors: usize) -> Vec<u8> {
        self.packs
            .iter()
            .cycle()
            .take(sectors * SUBCODE_PER_SECTOR / SYMBOLS_PER_PACK)
            .flat_map(symbols)
            .collect()
    }
}

/// Why CD-Text for an album can't be encoded.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum CdTextError {
    /// An audio CD has 1 to 99 tracks.
    Tracks(usize),
}

/// What a disc's CD-Text says, given its packs one after another as READ
/// TOC/PMA/ATIP format 0101b returns them (after the 4-byte header).
///
/// Reads block 0's single-byte TITLE and PERFORMER texts as Latin-1 (7-bit
/// ASCII, the other single-byte code, is a subset). The tracks go up to the
/// last one the size information names, or without any, the last with text.
/// CRCs aren't checked, since some drives return them zeroed.
pub fn read(packs: &[u8]) -> DiscText<String> {
    // Block 0 (bits 4 to 6), single-byte (bit 7 clear).
    let packs: Vec<_> = packs
        .as_chunks::<PACK_LEN>()
        .0
        .iter()
        .filter(|p| p[3] & 0xF0 == 0)
        .collect();
    let of_type = |pack_type| packs.iter().copied().filter(move |p| p[0] == pack_type);
    let mut titles = read_texts(of_type(TITLE));
    let mut artists = read_texts(of_type(PERFORMER));
    let last_track = of_type(SIZE_INFORMATION)
        .find(|p| p[1] == 0)
        .map_or(0, |p| usize::from(p[6]));
    let tracks = titles
        .len()
        .max(artists.len())
        .saturating_sub(1)
        .max(last_track)
        .min(MAX_TRACKS);
    titles.resize(tracks + 1, String::new());
    artists.resize(tracks + 1, String::new());
    let mut names = titles
        .into_iter()
        .zip(artists)
        .map(|(title, artist)| Names { title, artist });
    DiscText {
        album: names.next().unwrap_or_default(),
        tracks: names.collect(),
    }
}

/// The texts in packs of one type: track 0's, then each track's up to the
/// last with any text. A pack's header names the track its first byte
/// belongs to, and each zero ends a track's text. What comes again once a
/// text has ended, as when the lead-in repeats the packs, is ignored.
fn read_texts<'a>(packs: impl Iterator<Item = &'a [u8; PACK_LEN]>) -> Vec<String> {
    let mut texts = vec![String::new(); MAX_TRACKS + 1];
    let mut ended = [false; MAX_TRACKS + 1];
    for pack in packs {
        let mut track = usize::from(pack[1]);
        for &b in &pack[4..16] {
            if track > MAX_TRACKS {
                break;
            }
            if b == 0 {
                ended[track] = true;
                track += 1;
            } else if !ended[track] {
                texts[track].push(char::from(b));
            }
        }
    }
    let used = texts.iter().rposition(|t| !t.is_empty());
    texts.truncate(used.map_or(0, |last| last + 1));
    texts
}

/// Text bytes in a pack.
const TEXT_LEN: usize = 12;

/// Pack type: TITLE (album name for track 0, else the track's).
const TITLE: u8 = 0x80;

/// Pack type: PERFORMER (album artist for track 0, else the track's).
const PERFORMER: u8 = 0x81;

/// Pack type: size information, three packs that sum up a block.
const SIZE_INFORMATION: u8 = 0x8F;

/// Size information's character code for ISO-8859-1.
const ISO_8859_1: u8 = 0x00;

/// Size information's copyright flag for text that isn't copyrighted (3
/// would say it is).
const NOT_COPYRIGHTED: u8 = 0x00;

/// Size information's language code for English (EBU Tech 3264, appendix
/// 3), which a block in ISO-8859-1 has to name something for.
const ENGLISH: u8 = 0x09;

/// Size information packs in a block.
const SIZE_PACKS: usize = 3;

/// The most packs a block holds: their sequence number is one byte.
const MAX_PACKS: usize = 256;

/// Shortens the longest texts to one common length, the largest at which
/// the block holds them all and its size information. Returns whether it had
/// to. Always possible: 100 empty texts of each type are a few packs.
fn fit(types: &mut [(u8, Vec<Vec<u8>>)]) -> bool {
    let longest = types
        .iter()
        .flat_map(|(_, texts)| texts)
        .map(Vec::len)
        .max()
        .unwrap_or(0);
    let fits = |max: &usize| {
        let packs: usize = types
            .iter()
            .map(|(_, texts)| {
                // A zero ends each text.
                let bytes: usize = texts.iter().map(|t| cut(t, *max).len() + 1).sum();
                bytes.div_ceil(TEXT_LEN)
            })
            .sum();
        packs + SIZE_PACKS <= MAX_PACKS
    };
    let max = (0..=longest).rev().find(fits).unwrap_or(0);
    for text in types.iter_mut().flat_map(|(_, texts)| texts) {
        text.truncate(cut(text, max).len());
    }
    max < longest
}

/// A Latin-1 text's first `max` characters, without a space (or no-break
/// space) left at the end by the cut.
fn cut(text: &[u8], max: usize) -> &[u8] {
    let mut text = &text[..text.len().min(max)];
    while let [rest @ .., b' ' | 0xA0] = text {
        text = rest;
    }
    text
}

/// Adapted text as ISO-8859-1, whose bytes are Unicode's first 256
/// characters.
fn latin_1(text: &AdaptedText) -> Vec<u8> {
    text.as_str()
        .chars()
        .map(|c| u8::try_from(c).expect("adapted text is Latin-1"))
        .collect()
}

/// A pack from its header and text, with its CRC.
fn make_pack(header: [u8; 4], text: [u8; TEXT_LEN]) -> [u8; PACK_LEN] {
    let mut pack = [0; PACK_LEN];
    pack[..4].copy_from_slice(&header);
    pack[4..16].copy_from_slice(&text);
    let crc = crc(&pack[..16]);
    pack[16..].copy_from_slice(&crc);
    pack
}

/// A pack as R-W symbols: its bits, most significant first, cut into 24
/// six-bit symbols, each in the low six bits of a byte (libburn's
/// doc/cookbook.txt, which works an example through).
fn symbols(pack: &[u8; PACK_LEN]) -> [u8; SYMBOLS_PER_PACK] {
    let mut out = [0; SYMBOLS_PER_PACK];
    for (three, four) in pack.chunks(3).zip(out.chunks_mut(4)) {
        let bits = u32::from_be_bytes([0, three[0], three[1], three[2]]);
        for (i, symbol) in four.iter_mut().enumerate() {
            *symbol = (bits >> (18 - 6 * i)) as u8 & 0x3F;
        }
    }
    out
}

/// A pack's CRC over its first 16 bytes: CRC-16-CCITT (divisor 0x11021,
/// starting from zero), every bit inverted, big-endian. MMC-3 Annex J: "All
/// bits shall be inverted"; libburn's doc/cdtext.txt spells out the rest.
fn crc(bytes: &[u8]) -> [u8; 2] {
    let mut crc: u16 = 0;
    for &byte in bytes {
        crc ^= u16::from(byte) << 8;
        for _ in 0..8 {
            crc = if crc & 0x8000 != 0 {
                (crc << 1) ^ 0x1021
            } else {
                crc << 1
            };
        }
    }
    (!crc).to_be_bytes()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Parses a pack written as hex, with letters standing for themselves
    /// (as libburn's doc/cdtext.txt prints them) and `_` for a space.
    fn pack(text: &str) -> [u8; 18] {
        let bytes: Vec<u8> = text
            .split_whitespace()
            .map(|t| match t.len() {
                1 if t == "_" => b' ',
                1 => t.as_bytes()[0],
                _ => u8::from_str_radix(t, 16).unwrap(),
            })
            .collect();
        bytes.try_into().unwrap()
    }

    /// libburn's doc/cdtext.txt, "Format of a CD-TEXT packs array": the
    /// packs cdrskin wrote for NIGHTCATS.CUE, CRCs and all.
    fn nightcats() -> Vec<[u8; 18]> {
        [
            "80 00 00 00 J o y f u l _ N i g h t f0 f7",
            "80 00 01 0c s 00 S o n g _ o f _ J o 43 1c",
            "80 01 02 0a y 00 H u m p t y _ D u m 43 f9",
            "80 02 03 0a p t y 00 M e e _ O w w w 24 72",
            "80 03 04 08 w 00 00 00 00 00 00 00 00 00 00 00 6e af",
            "81 00 05 00 00 F e l i x _ a n d _ T 4d 51",
            "81 01 06 0b h e _ P u r r s 00 C a t a7 40",
            "81 02 07 03 w a l k _ B e a u t i e 59 80",
            "81 02 08 0f s 00 M i a _ K i t t e n 30 c9",
            "81 03 09 0a 00 00 00 00 00 00 00 00 00 00 00 00 ad 19",
            "82 00 0a 00 00 F r i e d r i c h _ S 70 8f",
            "82 01 0b 0b c h i l l e r 00 M o t h 33 43",
            "82 02 0c 04 e r _ G o o s e 00 M i a d6 f5",
            "82 03 0d 03 _ K i t t e n 00 00 00 00 00 f5 83",
            "8e 00 0e 00 1 2 3 4 5 6 7 8 9 0 1 2 92 3e",
            "8e 00 0f 0c 3 00 X Y B L G 1 1 0 1 2 c0 2b",
            "8e 01 10 0a 3 4 00 X Y B L G 1 1 0 0 bb b3",
            "8e 02 11 09 0 0 5 00 X Y B L G 1 1 0 f3 bf",
            "8e 03 12 08 0 0 0 6 00 00 00 00 00 00 00 00 5b 5c",
            "8f 00 13 00 00 01 03 00 05 05 04 00 00 00 00 00 9b fe",
            "8f 01 14 00 00 00 00 00 00 00 05 03 15 00 00 00 11 0b",
            "8f 02 15 00 00 00 00 00 09 00 00 00 00 00 00 00 da 77",
        ]
        .map(pack)
        .to_vec()
    }

    /// A title and artist, adapted.
    fn names(title: &str, artist: &str) -> Names {
        Names {
            title: AdaptedText::adapt(title),
            artist: AdaptedText::adapt(artist),
        }
    }

    fn disc(album: Names, tracks: &[Names]) -> DiscText {
        DiscText {
            album,
            tracks: tracks.to_vec(),
        }
    }

    /// NIGHTCATS.CUE's titles and performers: the album has no performer.
    fn nightcats_names() -> DiscText {
        disc(
            names("Joyful Nights", ""),
            &[
                names("Song of Joy", "Felix and The Purrs"),
                names("Humpty Dumpty", "Catwalk Beauties"),
                names("Mee Owwww", "Mia Kitten"),
            ],
        )
    }

    #[test]
    fn titles_then_performers_are_packed_as_cdrskin_wrote_them() {
        let text = CdText::encode(&nightcats_names()).unwrap();
        assert_eq!(text.packs()[..10], nightcats()[..10]);
    }

    #[test]
    fn size_information_counts_titles_and_performers() {
        let text = CdText::encode(&nightcats_names()).unwrap();
        assert_eq!(
            headers_and_text(&text)[10..],
            [
                // Tracks 1 to 3; 5 TITLE, 5 PERFORMER and 3 size packs;
                // last sequence number 12.
                head("8f 00 0a 00 00 01 03 00 05 05 00 00 00 00 00 00"),
                head("8f 01 0b 00 00 00 00 00 00 00 00 03 0c 00 00 00"),
                head("8f 02 0c 00 00 00 00 00 09 00 00 00 00 00 00 00"),
            ]
        );
    }

    #[test]
    fn without_artists_there_are_no_performer_packs() {
        let text = CdText::encode(&disc(
            names("Joyful Nights", ""),
            &[names("Song of Joy", ""), names("Humpty Dumpty", "東京")],
        ))
        .unwrap();
        assert!(text.packs().iter().all(|p| p[0] != 0x81));
    }

    #[test]
    fn an_album_artist_alone_gives_every_track_a_performer() {
        let text = CdText::encode(&disc(names("", "Mia"), &[names("", ""), names("", "")]));
        assert_eq!(
            headers_and_text(&text.unwrap())[..2],
            [
                head("80 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00"),
                head("81 00 01 00 M i a 00 00 00 00 00 00 00 00 00"),
            ]
        );
    }

    /// The first 16 bytes of each pack, its CRC checked against the
    /// independently tested `crc`.
    fn headers_and_text(text: &CdText) -> Vec<[u8; 16]> {
        text.packs()
            .iter()
            .map(|p| {
                assert_eq!(crc(&p[..16]), [p[16], p[17]], "{p:02x?}");
                p[..16].try_into().unwrap()
            })
            .collect()
    }

    fn head(text: &str) -> [u8; 16] {
        let p = pack(&format!("{text} 00 00"));
        p[..16].try_into().unwrap()
    }

    #[test]
    fn an_album_title_is_track_0s_title_then_size_information() {
        let text = CdText::album(&album_title_of("Road Trip '26"), 3).unwrap();
        assert_eq!(
            headers_and_text(&text),
            [
                // Album title, then an empty title for tracks 1, 2 and 3.
                head("80 00 00 00 R o a d _ T r i p _ ' 2"),
                head("80 00 01 0c 6 00 00 00 00 00 00 00 00 00 00 00"),
                // ISO-8859-1, tracks 1 to 3, not copyrighted; 2 TITLE packs
                // and 3 size packs; last sequence number 4; English.
                head("8f 00 02 00 00 01 03 00 02 00 00 00 00 00 00 00"),
                head("8f 01 03 00 00 00 00 00 00 00 00 03 04 00 00 00"),
                head("8f 02 04 00 00 00 00 00 09 00 00 00 00 00 00 00"),
            ]
        );
    }

    /// An Album title, which the Album title rules have already checked.
    fn album_title_of(text: &str) -> AlbumTitle {
        AlbumTitle::parse(text).unwrap().unwrap()
    }

    #[test]
    fn an_audio_cd_has_1_to_99_tracks() {
        let title = album_title_of("Mix");
        assert_eq!(CdText::album(&title, 0), Err(CdTextError::Tracks(0)));
        assert_eq!(CdText::album(&title, 100), Err(CdTextError::Tracks(100)));
    }

    #[test]
    fn the_album_title_is_encoded_as_the_rules_left_it() {
        // Trimmed by the Album title rules, so no spaces reach the disc.
        let text = CdText::album(&album_title_of("  Mix  "), 1).unwrap();
        let bytes: Vec<u8> = text.packs().concat();
        assert_eq!(read(&bytes).album.title, "Mix");
    }

    #[test]
    fn the_longest_title_is_80_latin_1_characters() {
        let title = format!("Ü{}", "x".repeat(79));
        let text = CdText::album(&album_title_of(&title), 99).unwrap();
        let packs = headers_and_text(&text);
        // Ü is one byte, 0xDC, in ISO-8859-1.
        assert_eq!(packs[0][4], 0xDC);
        // Character positions count up by 12, then stay at 15. Bytes 0 to
        // 80 are the album title and its zero, so pack 7 (bytes 84 to 95)
        // starts on track 4's empty title.
        let positions: Vec<u8> = packs.iter().take(8).map(|p| p[3]).collect();
        assert_eq!(positions, [0, 12, 15, 15, 15, 15, 15, 0]);
        assert_eq!(packs[7][1], 4);
        // 81 bytes of album title and 99 empty track titles: 15 packs.
        assert_eq!(packs[15][..4], [0x8f, 0, 15, 0]);
        // 3 size packs, last sequence number 17.
        assert_eq!(packs[16][4..16], [0, 0, 0, 0, 0, 0, 0, 3, 17, 0, 0, 0]);
    }

    /// Each text of a pack type, track 0's first: its packs' bytes, split
    /// at the zeros.
    fn texts(text: &CdText, pack_type: u8) -> Vec<String> {
        let bytes: Vec<u8> = text
            .packs()
            .iter()
            .filter(|p| p[0] == pack_type)
            .flat_map(|p| p[4..16].to_vec())
            .collect();
        bytes
            .split(|&b| b == 0)
            .map(|t| t.iter().copied().map(char::from).collect())
            .collect()
    }

    #[test]
    fn the_longest_texts_are_shortened_until_the_block_holds_them() {
        let long = names(&"t".repeat(80), &"a".repeat(80));
        let mut tracks = vec![long; 99];
        tracks[4] = names("Short", "Mia");
        let text = CdText::encode(&disc(names("Album", "Various"), &tracks)).unwrap();
        assert!(text.is_shortened());
        // 98 long titles of n characters, their zeros, "Album" and "Short"
        // and their zeros: 98n + 110 bytes, and 98n + 110 of artists
        // ("Various" and "Mia" are 10 characters as well). At 14 that's
        // 1,482 bytes, 124 packs for each; at 15, 132 each, over 253.
        assert_eq!(text.packs().len(), 2 * 124 + 3);
        let titles = texts(&text, 0x80);
        assert_eq!(titles[0], "Album");
        assert_eq!(titles[1], "t".repeat(14));
        assert_eq!(titles[5], "Short");
        assert_eq!(titles[99], "t".repeat(14));
        let artists = texts(&text, 0x81);
        assert_eq!(artists[0], "Various");
        assert_eq!(artists[1], "a".repeat(14));
        assert_eq!(artists[5], "Mia");
    }

    /// 37 long titles and 63 empty ones: 36 of 80 characters and one of
    /// `last`, 2,880 + `last` characters and 100 zeros. 253 packs hold
    /// 3,036 bytes, so `last` can be 56.
    fn nearly_full(last: usize) -> DiscText {
        let mut tracks = vec![names(&"x".repeat(80), ""); 36];
        tracks.push(names(&"y".repeat(last), ""));
        tracks.resize(99, names("", ""));
        disc(names("", ""), &tracks)
    }

    #[test]
    fn text_that_just_fits_256_packs_is_left_alone() {
        let text = CdText::encode(&nearly_full(56)).unwrap();
        assert!(!text.is_shortened());
        assert_eq!(text.packs().len(), 256);
        assert_eq!(texts(&text, 0x80)[1], "x".repeat(80));
        // 253 TITLE packs; last sequence number 255.
        assert_eq!(text.packs()[253][4 + 4], 253);
        assert_eq!(text.packs()[254][4 + 8], 255);
    }

    #[test]
    fn one_character_too_many_shortens_only_the_longest() {
        let text = CdText::encode(&nearly_full(57)).unwrap();
        assert!(text.is_shortened());
        assert!(text.packs().len() <= 256);
        let titles = texts(&text, 0x80);
        assert_eq!(titles[1], "x".repeat(79));
        assert_eq!(titles[37], "y".repeat(57));
    }

    #[test]
    fn a_shortened_text_doesnt_end_in_a_space() {
        let name = format!("{} {}", "t".repeat(13), "u".repeat(66));
        let text = CdText::encode(&disc(names("", ""), &vec![names(&name, &name); 99])).unwrap();
        // 14 characters fit, the last of them the space.
        assert_eq!(texts(&text, 0x80)[1], "t".repeat(13));
    }

    #[test]
    fn a_pack_becomes_24_six_bit_symbols_as_libburns_cookbook_shows() {
        // libburn's doc/cookbook.txt, "Writing the prepared session".
        let p = pack("8F 00 2A 00 01 01 03 00 06 05 04 05 07 06 01 02 48 65");
        assert_eq!(
            symbols(&p),
            [
                0x23, 0x30, 0x00, 0x2A, 0x00, 0x00, 0x04, 0x01, 0x00, 0x30, 0x00, 0x06, 0x01, 0x10,
                0x10, 0x05, 0x01, 0x30, 0x18, 0x01, 0x00, 0x24, 0x21, 0x25
            ]
        );
    }

    #[test]
    fn the_subcode_is_four_packs_a_sector_round_and_round() {
        let text = CdText::album(&album_title_of("Road Trip '26"), 3).unwrap();
        let p = |i: usize| symbols(&text.packs()[i]);
        let subcode = text.subcode(3);
        assert_eq!(subcode.len(), 3 * 96);
        // Five packs: 0 1 2 3 | 4 0 1 2 | 3 4 0 1.
        let expected: Vec<u8> = [0, 1, 2, 3, 4, 0, 1, 2, 3, 4, 0, 1]
            .into_iter()
            .flat_map(p)
            .collect();
        assert_eq!(subcode, expected);
        // IMAPI2 wants P and Q, the top two bits, clear.
        assert!(subcode.iter().all(|&b| b < 0x40));
    }

    /// A disc's titles and artists as `read` gives them.
    fn as_read(disc: &DiscText) -> DiscText<String> {
        let names = |n: &Names| Names {
            title: n.title.as_str().to_owned(),
            artist: n.artist.as_str().to_owned(),
        };
        DiscText {
            album: names(&disc.album),
            tracks: disc.tracks.iter().map(names).collect(),
        }
    }

    #[test]
    fn a_discs_titles_and_artists_read_from_its_packs() {
        // With songwriters and catalogue numbers, which aren't read.
        let bytes = nightcats().concat();
        assert_eq!(read(&bytes), as_read(&nightcats_names()));
    }

    #[test]
    fn without_size_information_the_tracks_with_text_are_read() {
        let bytes = nightcats()[..10].concat();
        assert_eq!(read(&bytes), as_read(&nightcats_names()));
    }

    #[test]
    fn what_was_encoded_reads_back() {
        let mut tracks = vec![names("", ""); 12];
        tracks[0] = names("Café del Mar: the long and winding road", "Señor Müller");
        tracks[6] = names(&"é".repeat(80), "");
        for disc in [
            disc(names("Road Trip '26", "Various"), &tracks),
            disc(names("", ""), &tracks),
            disc(names("Album title only", ""), &vec![names("", ""); 99]),
            disc(names("", "Album artist only"), &[names("", "")]),
        ] {
            let text = CdText::encode(&disc).unwrap();
            assert!(!text.is_shortened());
            assert_eq!(read(&text.packs().concat()), as_read(&disc));
        }
    }

    #[test]
    fn a_full_block_reads_back() {
        let long = "x".repeat(80);
        let text = CdText::encode(&disc(
            names("Album", "Various"),
            &vec![names(&long, &long); 99],
        ))
        .unwrap();
        let read = read(&text.packs().concat());
        assert_eq!(read.album.title, "Album");
        assert_eq!(read.album.artist, "Various");
        assert_eq!(read.tracks.len(), 99);
        for track in read.tracks {
            assert_eq!(track.title, "x".repeat(14));
            assert_eq!(track.artist, "x".repeat(14));
        }
    }

    #[test]
    fn a_disc_without_cd_text_reads_as_nothing() {
        assert_eq!(read(&[]), DiscText::default());
    }

    #[test]
    fn other_languages_and_double_byte_text_arent_read() {
        let mut packs = nightcats()[..5].to_vec();
        packs[1][3] |= 0x10; // Block 1.
        packs[4][3] |= 0x80; // Double-byte.
        let read = read(&packs.concat());
        assert_eq!(read.album.title, "Joyful Night");
        assert_eq!(read.tracks[2].title, "Mee Owww");
    }

    #[test]
    fn packs_that_make_no_sense_are_read_without_a_panic() {
        let junk: Vec<u8> = [[0x80; 18], [0x81; 18], [0xFF; 18], [0x8F; 18], [0; 18]].concat();
        read(&junk);
        read(&junk[..40]);
        let mut pack = nightcats()[0];
        pack[1] = 0x7F;
        pack[4..16].fill(0);
        pack[15] = b'x';
        assert_eq!(read(&pack).tracks, []);
    }

    #[test]
    fn crcs_match_the_packs_libburn_published() {
        let mut packs = nightcats();
        // The same doc's size information example, from another disc.
        packs.push(pack(
            "8f 00 2a 00 01 01 03 00 06 05 04 05 07 06 01 02 48 65",
        ));
        packs.push(pack(
            "8f 01 2b 00 00 00 00 00 00 00 06 03 2c 00 00 00 c0 20",
        ));
        packs.push(pack(
            "8f 02 2c 00 00 00 00 00 09 00 00 00 00 00 00 00 11 45",
        ));
        for p in packs {
            assert_eq!(crc(&p[..16]), [p[16], p[17]], "{p:02x?}");
        }
    }
}
