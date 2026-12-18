//! CD-Text: the Album title as the packs a disc's lead-in carries, and as
//! the R-W subcode IMAPI2 writes them with. Pure; IMAPI2 has no CD-Text API
//! of its own, so burnarr encodes it and hands the subcode over.
//!
//! The format: SCSI Multimedia Commands 3 (MMC-3), Annex J, as worked
//! through in libburn's doc/cdtext.txt and doc/cookbook.txt (Thomas
//! Schmitt), whose published packs the tests check against. CD-Text is
//! grouped in blocks, one per language; burnarr writes block 0 only, in
//! ISO-8859-1, with a TITLE for the album and the size information.

/// Bytes in a pack: a 4-byte header, 12 bytes of text, a 2-byte CRC.
pub const PACK_LEN: usize = 18;

/// Bytes of R-W subcode a sector carries: 96 six-bit symbols.
pub const SUBCODE_PER_SECTOR: usize = 96;

/// R-W symbols a pack fills: its 144 bits, 6 at a time.
const SYMBOLS_PER_PACK: usize = 24;

/// The most characters an Album title has: the limit the Album title rules
/// set, and the design reference's "CD-Text titles are limited to 80
/// characters." The format itself would take more.
pub const MAX_TITLE_CHARS: usize = 80;

/// The CD-Text to burn: block 0's packs, in order.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CdText {
    packs: Vec<[u8; PACK_LEN]>,
}

impl CdText {
    /// CD-Text for a disc of `tracks` tracks (numbered from 1) titled
    /// `title`: block 0 in ISO-8859-1, a TITLE for the album (track 0) and
    /// an empty one for each track, then the size information.
    ///
    /// Every track gets a TITLE, empty or not, because a pack type used at
    /// all should have one text for the disc and one for each track
    /// (libburn's doc/cdtext.txt).
    pub fn album(title: &str, tracks: u8) -> Result<CdText, CdTextError> {
        if title.is_empty() {
            return Err(CdTextError::Empty);
        }
        let chars = title.chars().count();
        if chars > MAX_TITLE_CHARS {
            return Err(CdTextError::TooLong(chars));
        }
        if let Some(c) = title.chars().find(|&c| u8::try_from(c).is_err()) {
            return Err(CdTextError::NotLatin1(c));
        }
        if !(1..=99).contains(&tracks) {
            return Err(CdTextError::Tracks(tracks));
        }
        let mut titles = vec![title];
        titles.resize(usize::from(tracks) + 1, "");
        let mut text = CdText::titles(&titles);
        text.add_size_information(tracks);
        Ok(text)
    }

    /// Appends the three size information packs (type 0x8F), which sum up
    /// the block: their 36 bytes of text, as libburn's doc/cdtext.txt lays
    /// them out, are the character code, the first and last track, the
    /// copyright flag, a pack count for each type 0x80 to 0x8F, the last
    /// sequence number of blocks 0 to 7, and the language of blocks 0 to 7.
    fn add_size_information(&mut self, tracks: u8) {
        let titles = self.packs.len();
        let mut info = [0u8; 3 * TEXT_LEN];
        info[0] = ISO_8859_1;
        info[1] = 1;
        info[2] = tracks;
        info[3] = NOT_COPYRIGHTED;
        info[4 + usize::from(TITLE - 0x80)] = titles as u8;
        info[4 + usize::from(SIZE_INFORMATION - 0x80)] = 3;
        info[20] = (titles + 2) as u8;
        info[28] = ENGLISH;
        for (part, text) in info.chunks(TEXT_LEN).enumerate() {
            let seq = (titles + part) as u8;
            let text = text.try_into().expect("12 bytes");
            self.packs
                .push(make_pack([SIZE_INFORMATION, part as u8, seq, 0], text));
        }
    }

    /// TITLE packs for `titles`: the album's (track 0), then each track's.
    /// Every character must be Latin-1 (the caller has checked).
    ///
    /// The texts run on from pack to pack, each ended by a zero byte, and
    /// the last pack is padded with zeros. A pack's header names the track
    /// and character position of its first byte: how many characters of
    /// that text came before it, at most 15 (MMC-3 Annex J, as libburn's
    /// doc/cdtext.txt and libmirage's cdtext-coder.c read it).
    fn titles(titles: &[&str]) -> CdText {
        let bytes: Vec<(u8, u8, u8)> = titles
            .iter()
            .enumerate()
            .flat_map(|(track, title)| {
                title
                    .chars()
                    .map(|c| u8::try_from(c).expect("checked Latin-1"))
                    .chain([0])
                    .enumerate()
                    .map(move |(pos, b)| (track as u8, pos.min(15) as u8, b))
            })
            .collect();
        let packs = bytes
            .chunks(TEXT_LEN)
            .enumerate()
            .map(|(seq, chunk)| {
                let (track, pos, _) = chunk[0];
                let mut text = [0; TEXT_LEN];
                for (slot, &(_, _, b)) in text.iter_mut().zip(chunk) {
                    *slot = b;
                }
                make_pack([TITLE, track, seq as u8, pos], text)
            })
            .collect();
        CdText { packs }
    }

    /// The packs, in the order they go round the lead-in.
    pub fn packs(&self) -> &[[u8; PACK_LEN]] {
        &self.packs
    }

    /// R-W subcode for `sectors` sectors, 96 bytes each, in the form
    /// `IRawCDImageCreator::AddSubcodeRWGenerator` takes: one six-bit
    /// symbol a byte, its top two bits (P and Q) clear, de-interleaved
    /// (`IMAPI_FORMAT2_RAW_CD_SUBCODE_IS_COOKED`: "corrected and
    /// de-interleaved R-W sub-channel data"). Whether IMAPI2 and the drive
    /// turn this into lead-in CD-Text a player reads is what the spike in
    /// #50 §0 checks on a real drive.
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

/// Why an album title can't be encoded.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum CdTextError {
    /// The title is empty: a project with no Album title burns no CD-Text.
    Empty,
    /// The title has more characters than CD-Text's 80.
    TooLong(usize),
    /// The title has a character outside Latin-1, the first one named.
    NotLatin1(char),
    /// An audio CD has 1 to 99 tracks.
    Tracks(u8),
}

/// The album title in a disc's CD-Text, given its packs one after another
/// as READ TOC/PMA/ATIP format 0101b returns them (after the 4-byte
/// header), or `None` when there is none.
///
/// Reads block 0's single-byte TITLE text for track 0: the bytes of its
/// TITLE packs, from the first pack for track 0 up to the zero that ends
/// it, as Latin-1 (7-bit ASCII, the other single-byte code, is a subset).
/// CRCs aren't checked, since some drives return them zeroed.
pub fn album_title(packs: &[u8]) -> Option<String> {
    let text: Vec<u8> = packs
        .as_chunks::<PACK_LEN>()
        .0
        .iter()
        // Block 0 (bits 4 to 6), single-byte (bit 7 clear).
        .filter(|p| p[0] == TITLE && p[3] & 0xF0 == 0)
        .skip_while(|p| p[1] != 0)
        .flat_map(|p| p[4..16].iter().copied())
        .take_while(|&b| b != 0)
        .collect();
    (!text.is_empty()).then(|| text.into_iter().map(char::from).collect())
}

/// Text bytes in a pack.
const TEXT_LEN: usize = 12;

/// Pack type: TITLE (album name for track 0, else the track's).
const TITLE: u8 = 0x80;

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

    #[test]
    fn titles_run_on_across_packs_as_cdrskin_wrote_them() {
        let text = CdText::titles(&["Joyful Nights", "Song of Joy", "Humpty Dumpty", "Mee Owwww"]);
        assert_eq!(text.packs()[..5], nightcats()[..5]);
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
        let text = CdText::album("Road Trip '26", 3).unwrap();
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

    #[test]
    fn titles_the_album_title_rules_refuse_are_errors_not_bytes() {
        let long = "x".repeat(81);
        assert_eq!(CdText::album(&long, 3), Err(CdTextError::TooLong(81)));
        assert_eq!(
            CdText::album("Café ☕ mix", 3),
            Err(CdTextError::NotLatin1('☕'))
        );
        assert_eq!(CdText::album("", 3), Err(CdTextError::Empty));
        assert_eq!(CdText::album("Mix", 0), Err(CdTextError::Tracks(0)));
        assert_eq!(CdText::album("Mix", 100), Err(CdTextError::Tracks(100)));
    }

    #[test]
    fn the_longest_title_is_80_latin_1_characters() {
        let title = format!("Ü{}", "x".repeat(79));
        let text = CdText::album(&title, 99).unwrap();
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
        let text = CdText::album("Road Trip '26", 3).unwrap();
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

    #[test]
    fn a_discs_album_title_reads_from_its_packs() {
        let bytes: Vec<u8> = nightcats().concat();
        assert_eq!(album_title(&bytes).as_deref(), Some("Joyful Nights"));
    }

    #[test]
    fn an_encoded_album_title_reads_back() {
        let text = CdText::album("Café del Mar: the long and winding road", 12).unwrap();
        let bytes: Vec<u8> = text.packs().concat();
        assert_eq!(
            album_title(&bytes).as_deref(),
            Some("Café del Mar: the long and winding road")
        );
    }

    #[test]
    fn a_disc_without_an_album_title_reads_as_none() {
        assert_eq!(album_title(&[]), None);
        // Performers only (NIGHTCATS without its TITLE packs).
        let bytes: Vec<u8> = nightcats()[5..].concat();
        assert_eq!(album_title(&bytes), None);
        // A TITLE for each track, but an empty one for the album.
        let text = CdText::titles(&["", "Song of Joy"]);
        assert_eq!(album_title(&text.packs().concat()), None);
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
