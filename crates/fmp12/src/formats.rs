//! Data formatting of a field object: node key 13 of
//! `[4].[5].[L].[5].[obj]`. The record is LAY-03 §2.8's, read and written
//! by `fmstore::layouts::{decode_format, encode_format}` (bytes not in the
//! spec kept as read); objects without formats store `00 00`.

pub use cal01::display::{
    DateFormat, DateOptions, FieldFormat, Lead, Negative, Notation, NumberFormat, NumberStyle,
    TimeFormat, TimeStyle,
};
use fmstore::layouts::{FORMAT_LEN, decode_format, encode_format};

/// A field object's data formats (equal when the decoded parts are).
#[derive(Debug, Clone, Default)]
pub struct Format {
    pub fmt: FieldFormat,
    /// Container format (bytes 210–211, outside LAY-03), absent in shorter
    /// records.
    pub graphic: Option<u16>,
    /// The record as read.
    raw: Vec<u8>,
}

impl PartialEq for Format {
    fn eq(&self, o: &Self) -> bool {
        (&self.fmt, self.graphic) == (&o.fmt, o.graphic)
    }
}

impl Format {
    /// Decodes node key 13; `None` for the 2-byte "no formats" value.
    pub fn parse(b: &[u8]) -> Option<Format> {
        Some(Format {
            fmt: decode_format(b)?,
            graphic: b.get(210..212).map(|g| u16::from_be_bytes([g[0], g[1]])),
            raw: b.to_vec(),
        })
    }

    /// The formats of a new field object when the file has none (as on the
    /// templates' edit boxes: general numbers, dates and times as entered,
    /// graphics 5).
    pub fn new_default() -> Format {
        let mut b = vec![0u8; FORMAT_LEN];
        let mut text = |i: usize, s: &str| {
            for (k, u) in s.encode_utf16().enumerate() {
                b[i + 2 * k..i + 2 * k + 2].copy_from_slice(&u.to_be_bytes());
            }
        };
        text(0, "\u{0C}\u{0900}\u{0}#");
        text(18, ",.");
        text(28, "Yes");
        text(44, "No");
        text(155, ":");
        text(158, " AM");
        text(174, " PM");
        text(64, "/");
        b[22] = 0xDD;
        // LAY-03 §2.8.1: day, month, minutes and seconds lead with a zero.
        b[62] = 1;
        b[63] = 1;
        b[154] = 1;
        b[151] = 0x8F;
        b[211] = 5;
        Format::parse(&b).unwrap_or_default()
    }

    /// What FileMaker Pro 26 writes on a field object it places (Manage
    /// Database's new fields, checked in a French file): the file's data
    /// formats (`[2]` key 134, its first 213 bytes) with bytes 0–1 `00 0C`.
    /// [`Format::new_default`] when the file has none.
    pub fn for_new_object(file_formats: &[u8]) -> Format {
        let Some(b) = file_formats.get(..FORMAT_LEN) else {
            return Format::new_default();
        };
        let mut b = b.to_vec();
        b[..2].copy_from_slice(&[0x00, 0x0C]);
        Format::parse(&b).unwrap_or_else(Format::new_default)
    }

    /// The record: as read when unchanged, else rewritten over it.
    pub fn encode(&self) -> Vec<u8> {
        let base = (!self.raw.is_empty()).then_some(self.raw.as_slice());
        let mut b = encode_format(&self.fmt, base);
        if let Some(g) = self.graphic {
            b.resize(b.len().max(FORMAT_LEN), 0);
            b[210..212].copy_from_slice(&g.to_be_bytes());
        }
        b
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use cal01::display::NumberStyle;

    /// A French file's `[2]` key 134 (398 bytes; the first 213 as FileMaker
    /// Pro 26 wrote them) and the record it gave the fields it placed.
    #[test]
    fn new_object_takes_the_file_formats() {
        let mut file = vec![0u8; 398];
        file[2..4].copy_from_slice(&[0x01, 0x00]); // général
        file[6..8].copy_from_slice(&[0x20, 0xAC]); // €
        file[18..22].copy_from_slice(&[0x20, 0x2F, 0x00, 0x2C]); // narrow space, comma
        file[28..34].copy_from_slice(&[0x00, b'O', 0x00, b'u', 0x00, b'i']);
        file[150..152].copy_from_slice(&[0x00, 0x9F]);
        file[210..213].copy_from_slice(&[0x00, 0x05, 0x00]);
        file[300] = 0x57; // past the record: not copied
        let f = Format::for_new_object(&file);
        let b = f.encode();
        assert_eq!(&b[..2], &[0x00, 0x0C]);
        assert_eq!(&b[2..], &file[2..FORMAT_LEN]);
        let n = &f.fmt.number;
        assert_eq!(n.style, NumberStyle::General);
        assert_eq!(n.symbol, "€");
        assert_eq!(n.decimal_sep, ',');
        assert_eq!(n.true_label, "Oui");
        assert_eq!(f.graphic, Some(5));
        assert_eq!(Format::for_new_object(&[0, 0]), Format::new_default());
    }

    #[test]
    fn template_record_round_trips() {
        let f = Format::new_default();
        let b = f.encode();
        assert_eq!(b.len(), FORMAT_LEN);
        assert_eq!(Format::parse(&b), Some(f.clone()));
        assert_eq!(&b[2..4], &[0x09, 0x00]);
        assert_eq!(f.fmt.number.style, NumberStyle::General);
        assert_eq!(f.fmt.number.true_label, "Yes");
        assert_eq!(f.fmt.time.pm, " PM");
        assert_eq!(f.fmt.time.separator, ':');
        assert_eq!(f.graphic, Some(5));
        let mut g = f;
        g.fmt.number.symbol = "€".into();
        g.fmt.date_opts.separators[1] = "/".into();
        let b = g.encode();
        // Seen in FileMaker's file: "€" at bytes 6–7, separator 1 at 86.
        assert_eq!(&b[6..8], &[0x20, 0xAC]);
        assert_eq!(&b[86..88], &[0, b'/']);
        assert_eq!(&b[2..4], &[0x09, 0x00]);
        assert_eq!(Format::parse(&b), Some(g));
        assert_eq!(Format::parse(&[0, 0]), None);
    }
}
