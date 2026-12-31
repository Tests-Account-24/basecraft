//! IO-02 v1.1: Excel export (`.xlsx`) and import, with its own ZIP writer
//! and reader, DEFLATE compressor (fixed Huffman codes over LZ77, RFC 1951 §3.2.6).
//!
//! The archive holds the nine parts of §2.2 in that order, every one
//! deflated (method 8, flags `6`, version 20), dated with the export time.
//! Each part is the XML declaration, a line break, then one line. The fixed
//! parts and `styles.xml` are annex A's, except `app.xml`, which names
//! BaseCraft and its crate version (deliberately not the application seen
//! in the samples), and `core.xml`, whose creator, title and subject are
//! the step's *Auteur*, *Titre*, *Objet*, its dates the export time in UTC.
//!
//! Cells (§2.3): one row per record (after the name row, style 1, when
//! on), no cell for an empty value. Text is a shared string (merged,
//! `count` = `uniqueCount` = the entries); a number is its plain decimal
//! with `.` (text in a number field read as CAL-02 reads it in the file's
//! locale: `abc` → 0, `6.5` → 65 in fr); a date its Excel serial (1900
//! system); a time or timestamp its day count by [`day_fraction`]. A date,
//! time or timestamp that does not read as its type is a shared string.
//! Column k (0-based) has style 6 + k with its type's format, numFmtId
//! 168 + k (written only when not General), and the numFmts count is 4 +
//! the columns: the rule fits both §2.4 (t n d h ts id: 168, 170–172,
//! count 10) and §2.5 (11 columns, text from 169, count 15 for 13).
//!
//! v1.1 §2.6, reading ([`read_xlsx`]): its own ZIP reader ([`unzip`], by
//! the central directory, stored or deflated, CRC checked) and inflater
//! ([`inflate`]: stored, fixed and dynamic blocks). `[Content_Types].xml`
//! names the workbook (the `…sheet.main+xml` override); its first
//! `<sheet>` is read through the workbook's relationships, with the
//! shared strings (the `<t>` texts of each `<si>`, phonetic runs left
//! out). Cells: `s` a shared string, `str` / `inlineStr` / `e` text, others
//! a number as written. A row missing from the file is an empty row.
//! [`import_text`] turns a cell into the stored text of a field (choices,
//! 🔸): a number field gets the digits with the file's decimal separator,
//! without the tail of a double's 17 digits ([`digits`]);
//! a time the time of day, rounded to the second, written `hh:mm` without
//! seconds and `hh:mm:ss` with them (§2.6's `01:00`); a timestamp its date
//! and that time (`15/01/2020 08:30`); a text cell is kept whatever the
//! field type. [`open_source`]: *Classeur Excel 95-2004* is never read, so
//! an `.xlsx` declared so gives [`CONVERT_ALERT`].
//!
//! Choices (🔸, or silent in the spec):
//! - the line break after the XML declaration is CR LF (as Excel writes);
//! - a record with no value at all writes `<row r="n"></row>`;
//! - `xml:space="preserve"` when the text starts or ends with any white
//!   space (spaces observed);
//! - a container or other type is written as text, style General;
//! - an empty evaluated sheet name is `Sheet1`; the ZIP entries are dated
//!   with the export time in UTC too;
//! - a date before 1900-03-01 is not shifted for Excel's 1900 leap day;
//! - a number too large or small for plain decimals keeps CAL-02's `E`
//!   form; a number field whose text is the invalid number `?` writes 0.

use std::collections::HashMap;

use cal02::Locale;
use fmlocale::LocaleElements;

use crate::fields::DataType;
use crate::record::read_record;
use crate::records::{RecordError, record_path};
use crate::relations::{Typed, typed_in};
use crate::textio::{ExportOptions, calc_locale, export_fields, xml_escape};

// ---------------------------------------------------------------- CRC, DEFLATE, ZIP

/// CRC-32 (IEEE, reflected, as ZIP uses it).
pub fn crc32(data: &[u8]) -> u32 {
    let mut table = [0u32; 256];
    for (i, t) in table.iter_mut().enumerate() {
        let mut c = i as u32;
        for _ in 0..8 {
            c = if c & 1 != 0 {
                0xEDB8_8320 ^ (c >> 1)
            } else {
                c >> 1
            };
        }
        *t = c;
    }
    !data.iter().fold(!0u32, |c, &b| {
        table[((c ^ u32::from(b)) & 0xFF) as usize] ^ (c >> 8)
    })
}

/// A little-endian bit writer (RFC 1951 §3.1.1).
#[derive(Default)]
struct Bits {
    out: Vec<u8>,
    acc: u32,
    n: u32,
}

impl Bits {
    fn put(&mut self, v: u32, n: u32) {
        self.acc |= v << self.n;
        self.n += n;
        while self.n >= 8 {
            self.out.push(self.acc as u8);
            self.acc >>= 8;
            self.n -= 8;
        }
    }
    /// A Huffman code, most significant bit first.
    fn code(&mut self, code: u32, len: u32) {
        let r = (0..len).fold(0, |r, i| r | (((code >> i) & 1) << (len - 1 - i)));
        self.put(r, len);
    }
    /// A literal / length symbol in the fixed code.
    fn lit(&mut self, v: u32) {
        match v {
            0..=143 => self.code(0x30 + v, 8),
            144..=255 => self.code(0x190 + v - 144, 9),
            256..=279 => self.code(v - 256, 7),
            _ => self.code(0xC0 + v - 280, 8),
        }
    }
    fn finish(mut self) -> Vec<u8> {
        if self.n > 0 {
            self.out.push(self.acc as u8);
        }
        self.out
    }
}

const LEN_BASE: [u16; 29] = [
    3, 4, 5, 6, 7, 8, 9, 10, 11, 13, 15, 17, 19, 23, 27, 31, 35, 43, 51, 59, 67, 83, 99, 115, 131,
    163, 195, 227, 258,
];
const LEN_EXTRA: [u8; 29] = [
    0, 0, 0, 0, 0, 0, 0, 0, 1, 1, 1, 1, 2, 2, 2, 2, 3, 3, 3, 3, 4, 4, 4, 4, 5, 5, 5, 5, 0,
];
const DIST_BASE: [u16; 30] = [
    1, 2, 3, 4, 5, 7, 9, 13, 17, 25, 33, 49, 65, 97, 129, 193, 257, 385, 513, 769, 1025, 1537,
    2049, 3073, 4097, 6145, 8193, 12289, 16385, 24577,
];
const DIST_EXTRA: [u8; 30] = [
    0, 0, 0, 0, 1, 1, 2, 2, 3, 3, 4, 4, 5, 5, 6, 6, 7, 7, 8, 8, 9, 9, 10, 10, 11, 11, 12, 12, 13,
    13,
];

/// The index of the last `base` not above `v`, its extra bits' value.
fn bucket(base: &[u16], v: usize) -> (usize, u32) {
    let i = base.iter().rposition(|&b| usize::from(b) <= v).unwrap_or(0);
    (i, (v - usize::from(base[i])) as u32)
}

const WINDOW: usize = 32_768;
const MAX_MATCH: usize = 258;
/// Candidates tried per position. ponytail: a short hash chain, not
/// zlib's lazy matching; output is a little larger, never wrong.
const TRIES: usize = 64;

/// `data` as one final fixed-Huffman DEFLATE block with LZ77 matches.
pub fn deflate(data: &[u8]) -> Vec<u8> {
    const NONE: usize = usize::MAX;
    let hash = |i: usize| {
        let h = (u32::from(data[i]) << 10) ^ (u32::from(data[i + 1]) << 5) ^ u32::from(data[i + 2]);
        (h & 0x7FFF) as usize
    };
    let mut head = vec![NONE; 1 << 15];
    let mut prev = vec![NONE; data.len()];
    let insert = |i: usize, head: &mut [usize], prev: &mut [usize]| {
        if i + 3 <= data.len() {
            let h = hash(i);
            prev[i] = head[h];
            head[h] = i;
        }
    };
    let mut b = Bits::default();
    b.put(1, 1); // BFINAL
    b.put(1, 2); // BTYPE 01: fixed codes
    let mut i = 0;
    while i < data.len() {
        let (mut best, mut dist) = (0, 0);
        if i + 3 <= data.len() {
            let max = (data.len() - i).min(MAX_MATCH);
            let mut cand = head[hash(i)];
            let mut tries = TRIES;
            while cand != NONE && i - cand <= WINDOW && tries > 0 {
                let l = (0..max)
                    .take_while(|&k| data[cand + k] == data[i + k])
                    .count();
                if l > best {
                    (best, dist) = (l, i - cand);
                    if l == max {
                        break;
                    }
                }
                cand = prev[cand];
                tries -= 1;
            }
        }
        if best >= 3 {
            let (li, le) = bucket(&LEN_BASE, best);
            b.lit(257 + li as u32);
            b.put(le, u32::from(LEN_EXTRA[li]));
            let (di, de) = bucket(&DIST_BASE, dist);
            b.code(di as u32, 5);
            b.put(de, u32::from(DIST_EXTRA[di]));
            for k in i..i + best {
                insert(k, &mut head, &mut prev);
            }
            i += best;
        } else {
            b.lit(u32::from(data[i]));
            insert(i, &mut head, &mut prev);
            i += 1;
        }
    }
    b.lit(256);
    b.finish()
}

/// A ZIP archive of `entries` in order, each deflated, flags `6`, version
/// 20, dated `dos` (MS-DOS time, date).
pub fn zip(entries: &[(&str, Vec<u8>)], dos: (u16, u16)) -> Vec<u8> {
    let mut out = vec![];
    let mut central = vec![];
    for (name, data) in entries {
        let packed = deflate(data);
        let offset = out.len() as u32;
        let mut common = vec![];
        common.extend(20u16.to_le_bytes()); // version needed
        common.extend(6u16.to_le_bytes()); // flags
        common.extend(8u16.to_le_bytes()); // deflated
        common.extend(dos.0.to_le_bytes());
        common.extend(dos.1.to_le_bytes());
        common.extend(crc32(data).to_le_bytes());
        common.extend((packed.len() as u32).to_le_bytes());
        common.extend((data.len() as u32).to_le_bytes());
        common.extend((name.len() as u16).to_le_bytes());
        common.extend(0u16.to_le_bytes()); // extra
        out.extend(0x0403_4B50u32.to_le_bytes());
        out.extend(&common);
        out.extend(name.as_bytes());
        out.extend(&packed);
        central.extend(0x0201_4B50u32.to_le_bytes());
        central.extend(20u16.to_le_bytes()); // made by
        central.extend(&common);
        central.extend([0; 6]); // comment, disk, internal attributes
        central.extend(0u32.to_le_bytes()); // external attributes
        central.extend(offset.to_le_bytes());
        central.extend(name.as_bytes());
    }
    let at = out.len() as u32;
    let n = entries.len() as u16;
    out.extend(&central);
    out.extend(0x0605_4B50u32.to_le_bytes());
    out.extend([0; 4]);
    out.extend(n.to_le_bytes());
    out.extend(n.to_le_bytes());
    out.extend((central.len() as u32).to_le_bytes());
    out.extend(at.to_le_bytes());
    out.extend(0u16.to_le_bytes());
    out
}

// ---------------------------------------------------------------- cells

const DAY_MICROS: i128 = 86_400_000_000;

/// Excel's day 0 (1899-12-30) as a CAL-15 serial.
fn excel_epoch() -> i64 {
    cal15::cal::serial(1899, 12, 30)
}

/// A time or timestamp in microseconds as Excel's day count (§2.3).
///
/// 🔸 Rule fitted to every IO-02 sample: the seconds are multiplied, in
/// exact decimal arithmetic, by the constant 0.000011574074074074100604
/// (1/86400 with a relative error of +2.2921856e-15, the « binary noise »
/// seen), and every digit of the exact product is written, trailing zeros
/// dropped, with no `0` before the point. This gives `.3541666666666674784824`
/// (08:30:00), `.999988425925928218084996` (23:59:59), `1.04166666666666905436`
/// (25:00:00) and `43845.3541666667671683561144` (the timestamp, its whole
/// seconds since day 0 times the same constant); 0 is `0`.
pub fn day_fraction(micros: i128) -> String {
    const C: i128 = 11_574_074_074_074_100_604; // × 10^-24 per second
    const SCALE: i128 = 1_000_000_000_000_000_000_000_000_000_000; // 10^30
    let n = micros.unsigned_abs() * C as u128;
    let (int, frac) = (n / SCALE as u128, n % SCALE as u128);
    let frac = format!("{frac:030}");
    let frac = frac.trim_end_matches('0');
    let sign = if micros < 0 { "-" } else { "" };
    match (int, frac.is_empty()) {
        (_, true) => format!("{sign}{int}"),
        (0, false) => format!("{sign}.{frac}"),
        _ => format!("{sign}{int}.{frac}"),
    }
}

enum Cell {
    Text(String),
    Num(String),
}

/// One stored value as a cell (module notes); `None` when empty.
fn cell(raw: &str, ty: DataType, loc: &'static LocaleElements) -> Option<Cell> {
    if raw.is_empty() {
        return None;
    }
    let l = calc_locale(loc);
    let dot = Locale {
        decimal: '.',
        month_first: false,
    };
    let epoch = excel_epoch();
    Some(match (ty, typed_in(raw, ty, loc)) {
        (DataType::Number, _) => Cell::Num(
            cal02::text_to_number(raw, &l)
                .ok()
                .flatten()
                .map_or("0".into(), |n| n.to_text(&dot)),
        ),
        (DataType::Date, Some(Typed::Int(s))) => Cell::Num((s - i128::from(epoch)).to_string()),
        (DataType::Time, Some(Typed::Int(us))) => Cell::Num(day_fraction(us)),
        (DataType::Timestamp, Some(Typed::Int(us))) => {
            Cell::Num(day_fraction(us - i128::from(epoch - 1) * DAY_MICROS))
        }
        _ => Cell::Text(raw.into()),
    })
}

/// `A`, `B`, … `Z`, `AA`, … for column `k` (0-based).
fn column(mut k: usize) -> String {
    let mut s = vec![];
    loop {
        s.push(b'A' + (k % 26) as u8);
        if k < 26 {
            break;
        }
        k = k / 26 - 1;
    }
    s.reverse();
    String::from_utf8(s).unwrap_or_default()
}

/// The shared strings, in order of first use.
#[derive(Default)]
struct Strings {
    list: Vec<String>,
    index: HashMap<String, usize>,
}

impl Strings {
    fn get(&mut self, s: &str) -> usize {
        if let Some(&i) = self.index.get(s) {
            return i;
        }
        self.list.push(s.to_string());
        self.index.insert(s.to_string(), self.list.len() - 1);
        self.list.len() - 1
    }
}

// ---------------------------------------------------------------- parts

/// The start of every part (🔸 CR LF, module notes).
pub const XML_DECL: &str = "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\r\n";
const MAIN: &str = "http://schemas.openxmlformats.org/spreadsheetml/2006/main";

const RELS: &str = "<Relationships xmlns=\"http://schemas.openxmlformats.org/package/2006/relationships\"><Relationship Id=\"rId1\" Type=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument\" Target=\"xl/workbook.xml\"/><Relationship Id=\"rId2\" Type=\"http://schemas.openxmlformats.org/package/2006/relationships/metadata/core-properties\" Target=\"docProps/core.xml\"/><Relationship Id=\"rId3\" Type=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships/extended-properties\" Target=\"docProps/app.xml\"/></Relationships>";
const CONTENT_TYPES: &str = "<Types xmlns=\"http://schemas.openxmlformats.org/package/2006/content-types\"><Default ContentType=\"application/vnd.openxmlformats-package.relationships+xml\" Extension=\"rels\"/><Default ContentType=\"application/xml\" Extension=\"xml\"/><Override ContentType=\"application/vnd.openxmlformats-officedocument.spreadsheetml.sheet.main+xml\" PartName=\"/xl/workbook.xml\"/><Override ContentType=\"application/vnd.openxmlformats-officedocument.extended-properties+xml\" PartName=\"/docProps/app.xml\"/><Override ContentType=\"application/vnd.openxmlformats-officedocument.spreadsheetml.worksheet+xml\" PartName=\"/xl/worksheets/sheet1.xml\"/><Override ContentType=\"application/vnd.openxmlformats-officedocument.spreadsheetml.sharedStrings+xml\" PartName=\"/xl/sharedStrings.xml\"/><Override ContentType=\"application/vnd.openxmlformats-package.core-properties+xml\" PartName=\"/docProps/core.xml\"/><Override ContentType=\"application/vnd.openxmlformats-officedocument.spreadsheetml.styles+xml\" PartName=\"/xl/styles.xml\"/></Types>";
const WORKBOOK_RELS: &str = "<Relationships xmlns=\"http://schemas.openxmlformats.org/package/2006/relationships\"><Relationship Id=\"rId1\" Type=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships/worksheet\" Target=\"worksheets/sheet1.xml\"/><Relationship Id=\"rId2\" Type=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships/sharedStrings\" Target=\"sharedStrings.xml\"/><Relationship Id=\"rId3\" Type=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships/styles\" Target=\"styles.xml\"/></Relationships>";
/// `styles.xml` up to the numFmts count (annex A).
const STYLES_START: &str = "<styleSheet xmlns=\"http://schemas.openxmlformats.org/spreadsheetml/2006/main\"><numFmts count=\"";
/// The three formats no column uses (annex A).
const FMTS_FIXED: &str = "<numFmt formatCode=\"@\" numFmtId=\"165\"/><numFmt formatCode=\"mm/dd/yyyy\" numFmtId=\"166\"/><numFmt formatCode=\"[hh]:mm:ss\" numFmtId=\"167\"/>";
/// From the end of numFmts to `cellXfs`' count (annex A).
const STYLES_MID: &str = "</numFmts><fonts count=\"2\"><font><sz val=\"10\"/><color theme=\"1\"/><name val=\"Verdana\"/><family val=\"2\"/><scheme val=\"minor\"/></font><font><b/><sz val=\"10\"/><color theme=\"1\"/><name val=\"Verdana\"/><family val=\"2\"/><scheme val=\"minor\"/></font></fonts><fills count=\"2\"><fill><patternFill patternType=\"none\"/></fill><fill><patternFill patternType=\"gray125\"/></fill></fills><borders count=\"1\"><border><left/><right/><top/><bottom/><diagonal/></border></borders><cellXfs count=\"";
/// Styles 0–5 (annex A).
const XFS_FIXED: &str = "<xf borderId=\"0\" fillId=\"0\" fontId=\"0\" numFmtId=\"0\" xfId=\"0\"/><xf applyAlignment=\"1\" applyFont=\"1\" applyNumberFormat=\"1\" borderId=\"0\" fillId=\"0\" fontId=\"1\" numFmtId=\"0\" xfId=\"0\"><alignment horizontal=\"center\" vertical=\"top\"/></xf><xf applyAlignment=\"1\" applyFont=\"1\" applyNumberFormat=\"1\" borderId=\"0\" fillId=\"0\" fontId=\"0\" numFmtId=\"165\" xfId=\"0\"><alignment horizontal=\"left\" vertical=\"top\"/></xf><xf borderId=\"0\" fillId=\"0\" fontId=\"0\" numFmtId=\"0\" xfId=\"0\"/><xf applyAlignment=\"1\" applyFont=\"1\" applyNumberFormat=\"1\" borderId=\"0\" fillId=\"0\" fontId=\"0\" numFmtId=\"166\" xfId=\"0\"><alignment horizontal=\"right\" vertical=\"top\"/></xf><xf applyAlignment=\"1\" applyFont=\"1\" applyNumberFormat=\"1\" borderId=\"0\" fillId=\"0\" fontId=\"0\" numFmtId=\"167\" xfId=\"0\"><alignment horizontal=\"right\" vertical=\"top\"/></xf>";

/// The format code of a column of type `ty` (§2.4), dates in the file's
/// order (🔸 the codes of the orders other than day first); `None` is
/// General.
fn fmt_code(ty: DataType, order: fmlocale::DateOrder) -> Option<String> {
    use fmlocale::DateOrder as O;
    let date = match order {
        O::Dmy => "dd/mm/yyyy",
        O::Mdy => "mm/dd/yyyy",
        O::Ymd => "yyyy/mm/dd",
    };
    match ty {
        DataType::Text => Some("@".into()),
        DataType::Date => Some(date.into()),
        DataType::Time => Some("[hh]:mm:ss".into()),
        DataType::Timestamp => Some(format!("{date} hh:mm:ss")),
        _ => None,
    }
}

/// `styles.xml` for columns of `types` (module notes): column k (from 0)
/// has numFmtId 168 + k, written only when not General; the numFmts count
/// is 4 + the columns.
pub fn styles(types: &[DataType], order: fmlocale::DateOrder) -> String {
    let mut fmts = String::from(FMTS_FIXED);
    let mut xfs = String::new();
    for (k, &ty) in types.iter().enumerate() {
        let id = match fmt_code(ty, order) {
            Some(code) => {
                fmts += &format!("<numFmt formatCode=\"{code}\" numFmtId=\"{}\"/>", 168 + k);
                168 + k
            }
            None => 0,
        };
        xfs += &format!(
            "<xf applyAlignment=\"1\" applyFont=\"1\" applyNumberFormat=\"1\" borderId=\"0\" fillId=\"0\" fontId=\"0\" numFmtId=\"{id}\" xfId=\"0\"><alignment horizontal=\"general\" vertical=\"top\"/></xf>"
        );
    }
    format!(
        "{STYLES_START}{}\">{fmts}{STYLES_MID}{}\">{XFS_FIXED}{xfs}</cellXfs></styleSheet>",
        4 + types.len(),
        6 + types.len()
    )
}

/// The evaluated *Options Excel* and the export time.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct XlsxMeta {
    /// « Utiliser noms de rub. en noms de col. pour 1re ligne ».
    pub names_row: bool,
    /// *Feuille de calcul*; empty is `Sheet1`.
    pub sheet: String,
    pub title: String,
    pub subject: String,
    pub author: String,
    /// The export time in UTC: CAL-15 day serial, seconds in the day.
    pub utc: (i64, u32),
}

impl Default for XlsxMeta {
    /// The dialog's defaults, at the system clock.
    fn default() -> Self {
        Self {
            names_row: true,
            sheet: String::new(),
            title: String::new(),
            subject: String::new(),
            author: String::new(),
            utc: utc_now(),
        }
    }
}

/// The system clock in UTC: CAL-15 day serial, seconds in the day.
pub fn utc_now() -> (i64, u32) {
    let secs = fmlocale::unix_now().as_secs();
    (
        cal15::cal::serial(1970, 1, 1) + i64::try_from(secs / 86_400).unwrap_or(0),
        (secs % 86_400) as u32,
    )
}

/// `2026-12-01T10:53:05Z`.
fn iso(utc: (i64, u32)) -> String {
    let (y, m, d) = cal15::cal::ymd(utc.0);
    let s = utc.1;
    format!(
        "{y:04}-{m:02}-{d:02}T{:02}:{:02}:{:02}Z",
        s / 3600,
        s / 60 % 60,
        s % 60
    )
}

/// MS-DOS (time, date).
fn dos(utc: (i64, u32)) -> (u16, u16) {
    let (y, m, d) = cal15::cal::ymd(utc.0);
    let s = utc.1;
    let time = ((s / 3600) << 11) | ((s / 60 % 60) << 5) | ((s % 60) / 2);
    let date = ((y.clamp(1980, 2107) - 1980) << 9) | (m << 5) | d;
    (time as u16, date as u16)
}

/// The part names, in archive order (§2.2).
pub const PARTS: [&str; 9] = [
    "xl/worksheets/sheet1.xml",
    "_rels/.rels",
    "docProps/core.xml",
    "docProps/app.xml",
    "[Content_Types].xml",
    "xl/styles.xml",
    "xl/_rels/workbook.xml.rels",
    "xl/workbook.xml",
    "xl/sharedStrings.xml",
];

/// The nine parts' texts for `fields` (name, type) and `rows` (one stored
/// value per field), in [`PARTS`] order.
pub fn xlsx_parts(
    fields: &[(String, DataType)],
    rows: &[Vec<String>],
    loc: &'static LocaleElements,
    meta: &XlsxMeta,
) -> Vec<String> {
    let mut sst = Strings::default();
    let mut sheet = format!(
        "<worksheet xmlns=\"{MAIN}\"><sheetFormatPr baseColWidth=\"21\" defaultRowHeight=\"15\"/><sheetData>"
    );
    let mut r = 0;
    if meta.names_row {
        r += 1;
        sheet += &format!("<row r=\"{r}\">");
        for (k, (name, _)) in fields.iter().enumerate() {
            let i = sst.get(name);
            sheet += &format!("<c r=\"{}{r}\" t=\"s\" s=\"1\"><v>{i}</v></c>", column(k));
        }
        sheet += "</row>";
    }
    for row in rows {
        r += 1;
        sheet += &format!("<row r=\"{r}\">");
        for (k, ((_, ty), raw)) in fields.iter().zip(row).enumerate() {
            let (at, s) = (column(k), 6 + k);
            match cell(raw, *ty, loc) {
                Some(Cell::Text(t)) => {
                    let i = sst.get(&t);
                    sheet += &format!("<c r=\"{at}{r}\" t=\"s\" s=\"{s}\"><v>{i}</v></c>");
                }
                Some(Cell::Num(v)) => {
                    sheet += &format!("<c r=\"{at}{r}\" s=\"{s}\"><v>{v}</v></c>")
                }
                None => {}
            }
        }
        sheet += "</row>";
    }
    sheet += "</sheetData></worksheet>";

    let n = sst.list.len();
    let mut strings = format!("<sst xmlns=\"{MAIN}\" count=\"{n}\" uniqueCount=\"{n}\">");
    for s in &sst.list {
        let space = s.starts_with(char::is_whitespace) || s.ends_with(char::is_whitespace);
        let attr = if space { " xml:space=\"preserve\"" } else { "" };
        strings += &format!("<si><t{attr}>{}</t></si>", xml_escape(s));
    }
    strings += "</sst>";

    let name = xml_escape(if meta.sheet.is_empty() {
        "Sheet1"
    } else {
        &meta.sheet
    });
    let when = iso(meta.utc);
    let core = format!(
        "<cp:coreProperties xmlns:cp=\"http://schemas.openxmlformats.org/package/2006/metadata/core-properties\" xmlns:dc=\"http://purl.org/dc/elements/1.1/\" xmlns:dcterms=\"http://purl.org/dc/terms/\" xmlns:dcmitype=\"http://purl.org/dc/dcmitype/\" xmlns:xsi=\"http://www.w3.org/2001/XMLSchema-instance\"><dc:creator>{}</dc:creator><dc:title>{}</dc:title><dc:subject>{}</dc:subject><dcterms:created xsi:type=\"dcterms:W3CDTF\">{when}</dcterms:created><dcterms:modified xsi:type=\"dcterms:W3CDTF\">{when}</dcterms:modified></cp:coreProperties>",
        xml_escape(&meta.author),
        xml_escape(&meta.title),
        xml_escape(&meta.subject),
    );
    let app = format!(
        "<Properties xmlns=\"http://schemas.openxmlformats.org/officeDocument/2006/extended-properties\" xmlns:vt=\"http://schemas.openxmlformats.org/officeDocument/2006/docPropsVTypes\"><Application>BaseCraft</Application><DocSecurity>0</DocSecurity><ScaleCrop>false</ScaleCrop><HeadingPairs><vt:vector baseType=\"variant\" size=\"2\"><vt:variant><vt:lpstr>Worksheets</vt:lpstr></vt:variant><vt:variant><vt:i4>1</vt:i4></vt:variant></vt:vector></HeadingPairs><TitlesOfParts><vt:vector baseType=\"lpstr\" size=\"1\"><vt:lpstr>{name}</vt:lpstr></vt:vector></TitlesOfParts><LinksUpToDate>false</LinksUpToDate><SharedDoc>false</SharedDoc><HyperlinksChanged>false</HyperlinksChanged><AppVersion>12.0000</AppVersion></Properties>"
    );
    let workbook = format!(
        "<workbook xmlns=\"{MAIN}\" xmlns:r=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships\"><workbookPr date1904=\"0\"/><sheets><sheet name=\"{name}\" sheetId=\"1\" r:id=\"rId1\"/></sheets></workbook>"
    );
    let types: Vec<DataType> = fields.iter().map(|f| f.1).collect();
    [
        sheet,
        RELS.into(),
        core,
        app,
        CONTENT_TYPES.into(),
        styles(&types, loc.date_order),
        WORKBOOK_RELS.into(),
        workbook,
        strings,
    ]
    .into_iter()
    .map(|p| format!("{XML_DECL}{p}"))
    .collect()
}

/// The `.xlsx` export of records `ids` of `table` (module notes).
pub fn export_xlsx(
    file: &[u8],
    table: u32,
    ids: &[u32],
    o: &ExportOptions,
    loc: &'static LocaleElements,
    meta: &XlsxMeta,
) -> Result<Vec<u8>, RecordError> {
    let fields = export_fields(file, table, &o.fields)?;
    let mut rows = vec![];
    for &id in ids {
        let path = record_path(table, id).ok_or(RecordError::NotFound(id))?;
        let rec = read_record(file, &path)?;
        rows.push(
            fields
                .iter()
                .map(|(fid, _, _)| {
                    let raw = rec.fields.get(fid).and_then(|r| r.get(&1));
                    raw.cloned().unwrap_or_default()
                })
                .collect(),
        );
    }
    let named: Vec<(String, DataType)> = fields.into_iter().map(|(_, n, t)| (n, t)).collect();
    Ok(xlsx_file(&named, &rows, loc, meta))
}

/// The `.xlsx` archive of [`xlsx_parts`].
pub fn xlsx_file(
    fields: &[(String, DataType)],
    rows: &[Vec<String>],
    loc: &'static LocaleElements,
    meta: &XlsxMeta,
) -> Vec<u8> {
    let parts = xlsx_parts(fields, rows, loc, meta);
    let entries: Vec<(&str, Vec<u8>)> = PARTS
        .iter()
        .zip(parts)
        .map(|(n, p)| (*n, p.into_bytes()))
        .collect();
    zip(&entries, dos(meta.utc))
}

// ---------------------------------------------------------------- INFLATE, UNZIP

/// An LSB-first bit reader (RFC 1951 §3.1.1).
struct In<'a> {
    b: &'a [u8],
    at: usize,
}

impl In<'_> {
    fn bits(&mut self, n: u32) -> Option<u32> {
        let mut v = 0;
        for i in 0..n {
            let byte = *self.b.get(self.at / 8)?;
            v |= u32::from(byte >> (self.at % 8) & 1) << i;
            self.at += 1;
        }
        Some(v)
    }
}

/// A canonical Huffman code: codes per length, symbols in code order.
struct Huff {
    count: [u16; 16],
    symbol: Vec<u16>,
}

impl Huff {
    fn new(lengths: &[u8]) -> Self {
        let mut count = [0u16; 16];
        for &l in lengths {
            count[usize::from(l)] += 1;
        }
        count[0] = 0;
        let mut offs = [0usize; 16];
        for l in 1..15 {
            offs[l + 1] = offs[l] + usize::from(count[l]);
        }
        let mut symbol = vec![0; lengths.len()];
        for (s, &l) in lengths.iter().enumerate() {
            if l != 0 {
                symbol[offs[usize::from(l)]] = s as u16;
                offs[usize::from(l)] += 1;
            }
        }
        Self { count, symbol }
    }

    fn decode(&self, r: &mut In<'_>) -> Option<u16> {
        let (mut code, mut first, mut index) = (0i32, 0i32, 0i32);
        for l in 1..16 {
            code |= r.bits(1)? as i32;
            let count = i32::from(self.count[l]);
            if code - count < first {
                return self.symbol.get((index + code - first) as usize).copied();
            }
            index += count;
            first = (first + count) << 1;
            code <<= 1;
        }
        None
    }
}

/// The most bytes read out of one compressed file: a few packed kilobytes
/// can otherwise hold more than the memory.
pub(crate) const MAX_INFLATED: usize = 1 << 30;

/// A raw DEFLATE stream (RFC 1951): stored, fixed and dynamic blocks.
/// `None` when it is malformed or over [`MAX_INFLATED`].
pub fn inflate(data: &[u8]) -> Option<Vec<u8>> {
    inflate_max(data, MAX_INFLATED)
}

/// As [`inflate`], `None` when there are more than `max` bytes.
pub(crate) fn inflate_max(data: &[u8], max: usize) -> Option<Vec<u8>> {
    const ORDER: [usize; 19] = [
        16, 17, 18, 0, 8, 7, 9, 6, 10, 5, 11, 4, 12, 3, 13, 2, 14, 1, 15,
    ];
    let mut r = In { b: data, at: 0 };
    let mut out = vec![];
    loop {
        let last = r.bits(1)? == 1;
        match r.bits(2)? {
            0 => {
                r.at = r.at.div_ceil(8) * 8;
                let i = r.at / 8;
                let len = usize::from(u16::from_le_bytes([*data.get(i)?, *data.get(i + 1)?]));
                out.extend(data.get(i + 4..i + 4 + len)?);
                r.at = (i + 4 + len) * 8;
            }
            t @ (1 | 2) => {
                let (lit, dist) = if t == 1 {
                    let mut l = [8u8; 288];
                    l[144..256].fill(9);
                    l[256..280].fill(7);
                    (Huff::new(&l), Huff::new(&[5; 30]))
                } else {
                    let nlen = r.bits(5)? as usize + 257;
                    let ndist = r.bits(5)? as usize + 1;
                    let ncode = r.bits(4)? as usize + 4;
                    let mut cl = [0u8; 19];
                    for &i in &ORDER[..ncode] {
                        cl[i] = r.bits(3)? as u8;
                    }
                    let ch = Huff::new(&cl);
                    let mut l = vec![];
                    while l.len() < nlen + ndist {
                        let (v, n) = match ch.decode(&mut r)? {
                            s @ 0..=15 => (s as u8, 1),
                            16 => (*l.last()?, 3 + r.bits(2)?),
                            17 => (0, 3 + r.bits(3)?),
                            _ => (0, 11 + r.bits(7)?),
                        };
                        l.extend(std::iter::repeat_n(v, n as usize));
                    }
                    if l.len() != nlen + ndist {
                        return None;
                    }
                    (Huff::new(&l[..nlen]), Huff::new(&l[nlen..]))
                };
                loop {
                    if out.len() > max {
                        return None;
                    }
                    let s = usize::from(lit.decode(&mut r)?);
                    if s < 256 {
                        out.push(s as u8);
                        continue;
                    }
                    if s == 256 {
                        break;
                    }
                    let i = s - 257;
                    let len =
                        usize::from(*LEN_BASE.get(i)?) + r.bits(u32::from(LEN_EXTRA[i]))? as usize;
                    let d = usize::from(dist.decode(&mut r)?);
                    let back = usize::from(*DIST_BASE.get(d)?)
                        + r.bits(u32::from(DIST_EXTRA[d]))? as usize;
                    let from = out.len().checked_sub(back)?;
                    for k in 0..len {
                        out.push(out[from + k]);
                    }
                }
            }
            _ => return None,
        }
        if out.len() > max {
            return None;
        }
        if last {
            return Some(out);
        }
    }
}

fn le16(b: &[u8], i: usize) -> Option<usize> {
    Some(usize::from(u16::from_le_bytes(
        b.get(i..i + 2)?.try_into().ok()?,
    )))
}

fn le32(b: &[u8], i: usize) -> Option<u32> {
    Some(u32::from_le_bytes(b.get(i..i + 4)?.try_into().ok()?))
}

/// The entries of a ZIP archive (name, data), from its central directory,
/// stored or deflated, each CRC checked. `None` when it is not a readable
/// archive, or holds more than [`MAX_INFLATED`] bytes in all.
pub fn unzip(z: &[u8]) -> Option<Vec<(String, Vec<u8>)>> {
    let end = (0..z.len().checked_sub(21)?)
        .rev()
        .find(|&i| le32(z, i) == Some(0x0605_4B50))?;
    let n = le16(z, end + 10)?;
    let mut at = le32(z, end + 16)? as usize;
    let mut out = vec![];
    let mut left = MAX_INFLATED;
    for _ in 0..n {
        if le32(z, at)? != 0x0201_4B50 {
            return None;
        }
        let method = le16(z, at + 10)?;
        let crc = le32(z, at + 16)?;
        let size = le32(z, at + 20)? as usize;
        let (nl, el, cl) = (le16(z, at + 28)?, le16(z, at + 30)?, le16(z, at + 32)?);
        let local = le32(z, at + 42)? as usize;
        let name = String::from_utf8_lossy(z.get(at + 46..at + 46 + nl)?).into_owned();
        at += 46 + nl + el + cl;
        if le32(z, local)? != 0x0403_4B50 {
            return None;
        }
        let start = local + 30 + le16(z, local + 26)? + le16(z, local + 28)?;
        let packed = z.get(start..start + size)?;
        let data = match method {
            0 => packed.to_vec(),
            8 => inflate_max(packed, left)?,
            _ => return None,
        };
        left = left.checked_sub(data.len())?;
        if crc32(&data) != crc {
            return None;
        }
        out.push((name, data));
    }
    Some(out)
}

// ---------------------------------------------------------------- reading

/// A minimal XML token: a start (or empty) tag with its local name and
/// attributes (local names, entities resolved), an end tag, or text.
enum Tok {
    Open(String, Vec<(String, String)>, bool),
    Close(String),
    Text(String),
}

fn local(name: &str) -> String {
    name.rsplit(':').next().unwrap_or(name).to_string()
}

/// `&amp;` `&lt;` `&gt;` `&quot;` `&apos;` and character references.
fn unescape(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut rest = s;
    while let Some(i) = rest.find('&') {
        out += &rest[..i];
        rest = &rest[i..];
        // The `;` is looked for nearby only: many `&` without one would
        // each read the rest of the text.
        let j = rest.bytes().take(32).position(|b| b == b';').unwrap_or(1);
        let ent = &rest[1..j];
        let c = match ent {
            "amp" => Some('&'),
            "lt" => Some('<'),
            "gt" => Some('>'),
            "quot" => Some('"'),
            "apos" => Some('\''),
            _ => ent
                .strip_prefix("#x")
                .map(|h| u32::from_str_radix(h, 16))
                .or_else(|| ent.strip_prefix('#').map(str::parse))
                .and_then(Result::ok)
                .and_then(char::from_u32),
        };
        match c {
            Some(c) => {
                out.push(c);
                rest = &rest[j + 1..];
            }
            None => {
                out.push('&');
                rest = &rest[1..];
            }
        }
    }
    out + rest
}

/// The tokens one by one: a list of them takes many times the memory of
/// the text.
fn tokens(xml: &str) -> impl Iterator<Item = Tok> + '_ {
    let mut rest = xml;
    std::iter::from_fn(move || next_token(&mut rest))
}

fn next_token(rest: &mut &str) -> Option<Tok> {
    while !rest.is_empty() {
        let i = rest.find('<').unwrap_or(rest.len());
        if i > 0 {
            let (text, after) = rest.split_at(i);
            *rest = after;
            return Some(Tok::Text(unescape(text)));
        }
        if let Some(r) = rest.strip_prefix("<![CDATA[") {
            let e = r.find("]]>").unwrap_or(r.len());
            *rest = r.get(e + 3..).unwrap_or("");
            return Some(Tok::Text(r[..e].to_string()));
        }
        let close = if rest.starts_with("<!--") { "-->" } else { ">" };
        let (tag, after) = match rest.find(close) {
            Some(e) => (&rest[1..e + close.len() - 1], &rest[e + close.len()..]),
            None => (&rest[1..], ""),
        };
        *rest = after;
        if tag.starts_with(['?', '!']) {
            continue;
        }
        if let Some(name) = tag.strip_prefix('/') {
            return Some(Tok::Close(local(name.trim())));
        }
        let empty = tag.ends_with('/');
        let tag = tag.trim_end_matches('/');
        let name_end = tag.find(char::is_whitespace).unwrap_or(tag.len());
        let mut attrs = vec![];
        let mut a = &tag[name_end..];
        while let Some(eq) = a.find('=') {
            let key = local(a[..eq].trim());
            let v = a[eq + 1..].trim_start();
            let Some(q) = v.chars().next() else { break };
            let v = &v[q.len_utf8()..];
            let end = v.find(q).unwrap_or(v.len());
            attrs.push((key, unescape(&v[..end])));
            a = v.get(end + q.len_utf8()..).unwrap_or("");
        }
        return Some(Tok::Open(local(&tag[..name_end]), attrs, empty));
    }
    None
}

fn attr<'a>(attrs: &'a [(String, String)], k: &str) -> Option<&'a str> {
    attrs.iter().find(|a| a.0 == k).map(|a| a.1.as_str())
}

/// One cell of an imported sheet.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum XCell {
    /// A shared, inline or formula string, an error.
    Text(String),
    /// A number (or boolean) as written in `<v>`.
    Num(String),
}

/// A sheet of an `.xlsx` workbook.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Workbook {
    pub sheet: String,
    /// Rows 1… (a row missing from the file is empty); in each, columns
    /// A… (`None` = no cell).
    pub rows: Vec<Vec<Option<XCell>>>,
}

/// « Impossible de convertir le fichier au format sélectionné. » (§2.6):
/// an `.xlsx` declared as *Classeur Excel 95-2004*, or a file that is not
/// a readable `.xlsx`.
pub const CONVERT_ALERT: &str = "Impossible de convertir le fichier au format sélectionné.";

/// Excel's last row, and its last column `XFD` (letters).
const MAX_ROW: usize = 1_048_576;
const MAX_COLUMN_LETTERS: usize = 3;

/// The zero-based column and one-based row of `B12`.
fn cell_ref(r: &str) -> Option<(usize, usize)> {
    let split = r.find(|c: char| c.is_ascii_digit())?;
    let (letters, digits) = r.split_at(split);
    if letters.len() > MAX_COLUMN_LETTERS {
        return None;
    }
    let col = letters.bytes().try_fold(0usize, |a, b| {
        b.is_ascii_uppercase()
            .then(|| a * 26 + usize::from(b - b'A') + 1)
    })?;
    let row = digits.parse().ok().filter(|&r| r <= MAX_ROW)?;
    Some((col.checked_sub(1)?, row))
}

/// `target` of a relationship of the part `base` (`xl/workbook.xml`) as a
/// path in the archive.
fn resolve(base: &str, target: &str) -> String {
    if let Some(t) = target.strip_prefix('/') {
        return t.to_string();
    }
    let mut parts: Vec<&str> = base.split('/').collect();
    parts.pop();
    for p in target.split('/') {
        match p {
            ".." => {
                parts.pop();
            }
            "." => {}
            p => parts.push(p),
        }
    }
    parts.join("/")
}

/// The part `name` of an archive, as text.
fn part_of(entries: &[(String, Vec<u8>)], name: &str) -> Option<String> {
    let e = entries.iter().find(|e| e.0 == name)?;
    Some(String::from_utf8_lossy(&e.1).into_owned())
}

/// The workbook's path in the archive (`[Content_Types].xml` names it) and
/// its sheets, in order: name and relationship.
type Sheets = (String, Vec<(String, String)>);
fn sheets_of(entries: &[(String, Vec<u8>)]) -> Option<Sheets> {
    let wb_path = tokens(&part_of(entries, "[Content_Types].xml")?).find_map(|t| match t {
        Tok::Open(n, a, _) if n == "Override" => {
            let main = attr(&a, "ContentType")?.to_lowercase();
            // A macro workbook (`.xlsm`) too: its cells are the same.
            let main = [".sheet.main+xml", ".sheet.macroenabled.main+xml"]
                .iter()
                .any(|end| main.ends_with(end));
            main.then(|| attr(&a, "PartName").map(|p| p.trim_start_matches('/').to_string()))?
        }
        _ => None,
    })?;
    let sheets = tokens(&part_of(entries, &wb_path)?)
        .filter_map(|t| match t {
            Tok::Open(n, a, _) if n == "sheet" => {
                Some((attr(&a, "name")?.to_string(), attr(&a, "id")?.to_string()))
            }
            _ => None,
        })
        .collect();
    Some((wb_path, sheets))
}

/// The names of an `.xlsx` file's sheets, in order; none when it is not one.
pub fn sheet_names(data: &[u8]) -> Vec<String> {
    let sheets = unzip(data).and_then(|e| sheets_of(&e));
    sheets.map_or_else(Vec::new, |s| s.1.into_iter().map(|s| s.0).collect())
}

/// [`read_sheet`] of the first sheet.
pub fn read_xlsx(data: &[u8]) -> Option<Workbook> {
    read_sheet(data, None)
}

/// Reads an `.xlsx` file (module notes): its sheet `name`, or the first
/// one, with the shared strings. `None` when it is not one, or has no such
/// sheet.
pub fn read_sheet(data: &[u8], name: Option<&str>) -> Option<Workbook> {
    let entries = unzip(data)?;
    let part = |name: &str| part_of(&entries, name);
    let (wb_path, sheets) = sheets_of(&entries)?;
    let named = |s: &(String, String)| name.is_none_or(|n| s.0.to_lowercase() == n.to_lowercase());
    let (sheet, rid) = sheets.into_iter().find(named)?;
    let file = wb_path.rsplit('/').next().unwrap_or_default();
    let rels_path = resolve(&wb_path, &format!("_rels/{file}.rels"));
    let rels = part(&rels_path).unwrap_or_default();
    // The target of the relationship whose `key` passes `pred`.
    let target = |key: &str, pred: &dyn Fn(&str) -> bool| {
        tokens(&rels).find_map(|t| match t {
            Tok::Open(n, a, _) if n == "Relationship" && attr(&a, key).is_some_and(pred) => {
                Some(resolve(&wb_path, attr(&a, "Target")?))
            }
            _ => None,
        })
    };
    let sheet_path = target("Id", &|v| v == rid)?;
    let sst_path = target("Type", &|v| v.ends_with("/sharedStrings"));

    // Shared strings: the `<t>` texts of each `<si>`, phonetic runs left out.
    let mut sst = vec![];
    if let Some(x) = sst_path.and_then(|p| part(&p)) {
        let (mut cur, mut in_t, mut ph) = (None::<String>, false, false);
        for t in tokens(&x) {
            match t {
                Tok::Open(n, _, e) => match n.as_str() {
                    "si" => cur = Some(String::new()),
                    "t" => in_t = !e,
                    "rPh" => ph = !e,
                    _ => {}
                },
                Tok::Close(n) => match n.as_str() {
                    "si" => sst.push(cur.take().unwrap_or_default()),
                    "t" => in_t = false,
                    "rPh" => ph = false,
                    _ => {}
                },
                Tok::Text(s) => {
                    if let (Some(c), true, false) = (cur.as_mut(), in_t, ph) {
                        *c += &s;
                    }
                }
            }
        }
    }

    // The sheet.
    let mut rows: Vec<Vec<Option<XCell>>> = vec![];
    let (mut row, mut col) = (0usize, 0usize);
    let mut cell: Option<(String, String)> = None; // (type, text)
    let mut grab = false;
    // What blank cells and repeated shared strings may still take: a few
    // bytes of the file can ask for very many of either.
    let mut left = MAX_INFLATED;
    for t in tokens(&part(&sheet_path)?) {
        match t {
            Tok::Open(n, a, e) => match n.as_str() {
                "row" => {
                    row = attr(&a, "r")
                        .and_then(|r| r.parse().ok())
                        .filter(|&r| r <= MAX_ROW)
                        .unwrap_or(row + 1);
                    col = 0;
                    if rows.len() < row {
                        rows.resize(row, vec![]);
                    }
                }
                "c" => {
                    if let Some((c, r)) = attr(&a, "r").and_then(cell_ref) {
                        (col, row) = (c, r);
                        if rows.len() < row {
                            rows.resize(row, vec![]);
                        }
                    }
                    let ty = attr(&a, "t").unwrap_or("n").to_string();
                    cell = (!e).then(|| (ty, String::new()));
                    if e {
                        col += 1;
                    }
                }
                "v" | "t" => grab = !e,
                _ => {}
            },
            Tok::Close(n) => match n.as_str() {
                "v" | "t" => grab = false,
                "c" => {
                    if let (Some((ty, v)), Some(r)) = (cell.take(), row.checked_sub(1)) {
                        let x = match ty.as_str() {
                            "s" => v
                                .trim()
                                .parse::<usize>()
                                .ok()
                                .and_then(|i| sst.get(i).cloned())
                                .map(XCell::Text),
                            "str" | "inlineStr" | "e" => Some(XCell::Text(v)),
                            _ => (!v.is_empty()).then(|| XCell::Num(v.trim().to_string())),
                        };
                        if let Some(XCell::Text(s)) = &x {
                            left = left.checked_sub(s.len())?;
                        }
                        let line = &mut rows[r];
                        if line.len() <= col {
                            let blank = col - line.len();
                            left = left.checked_sub(blank * size_of::<Option<XCell>>())?;
                            line.resize(col + 1, None);
                        }
                        line[col] = x;
                    }
                    col += 1;
                }
                _ => {}
            },
            Tok::Text(s) => {
                if let (true, Some(c)) = (grab, cell.as_mut()) {
                    c.1 += &s;
                }
            }
        }
    }
    Some(Workbook { sheet, rows })
}

/// The source as chosen in *Source de données* (§2.6): `as_xls` is the
/// type *Classeur Excel 95-2004*, which is not read (🔸 `.xls` is out of
/// scope), so it always fails with [`CONVERT_ALERT`]; else the `.xlsx`
/// read by [`read_xlsx`], [`CONVERT_ALERT`] when it is not one.
pub fn open_source(data: &[u8], as_xls: bool) -> Result<Workbook, &'static str> {
    if as_xls {
        return Err(CONVERT_ALERT);
    }
    read_xlsx(data).ok_or(CONVERT_ALERT)
}

/// The source field names (§2.6): row 1's texts with *Noms de rubrique*,
/// else `f1`, `f2`… for as many columns as the widest row.
pub fn source_names(wb: &Workbook, names_row: bool) -> Vec<String> {
    if names_row {
        let first = wb.rows.first().map_or(&[][..], Vec::as_slice);
        return first
            .iter()
            .map(|c| match c {
                Some(XCell::Text(s) | XCell::Num(s)) => s.clone(),
                None => String::new(),
            })
            .collect();
    }
    let n = wb.rows.iter().map(Vec::len).max().unwrap_or(0);
    (1..=n).map(|i| format!("f{i}")).collect()
}

/// `secs` in the day as `hh:mm`, `hh:mm:ss` when there are seconds (🔸
/// §2.6: the imported `01:00` and `08:30` show no seconds).
fn short_time(secs: i64, loc: &LocaleElements) -> String {
    let s = loc.time_sep;
    let (h, m, x) = (secs / 3600, secs / 60 % 60, secs % 60);
    match x {
        0 => format!("{h:02}{s}{m:02}"),
        _ => format!("{h:02}{s}{m:02}{s}{x:02}"),
    }
}

/// The digits of a number cell. Excel writes a double with up to 17
/// digits, 0.1 as `0.10000000000000001`: the shortest text of the same
/// double, which is what was typed there. As written otherwise: a whole
/// number, or more digits than a double has.
fn digits(v: &str) -> String {
    let mantissa = v.split(['e', 'E']).next().unwrap_or(v);
    let n = mantissa
        .trim_start_matches(['-', '+', '0', '.'])
        .bytes()
        .filter(u8::is_ascii_digit)
        .count();
    if !(16..=17).contains(&n) || !mantissa.contains('.') {
        return v.to_string();
    }
    let short = v.parse::<f64>().map(|f| f.to_string());
    short
        .ok()
        .filter(|s| s.len() < v.len())
        .unwrap_or_else(|| v.to_string())
}

/// The text stored for `cell` in a field of type `ty` (§2.6, module
/// notes). A text cell is kept as it is; a number cell is: in a number
/// field, its digits with the file's decimal separator; in a date field,
/// the date of that day count; in a time field, the time of day (whole
/// days dropped, to the second); in a timestamp field, the date and time
/// (to the second); elsewhere, as written.
pub fn import_text(cell: &XCell, ty: DataType, loc: &'static LocaleElements) -> String {
    let v = match cell {
        XCell::Text(s) => return s.clone(),
        XCell::Num(v) => v,
    };
    let day = |f: f64| (f * 86_400.0).round() as i64;
    let date = |days: i64| cal15::text::format_date(excel_epoch() + days, None, loc);
    // `NaN`, `inf` and what falls outside FileMaker's calendar (years 1 to
    // 4000) are no day: kept as written.
    let calendar =
        1.0 - excel_epoch() as f64..(cal15::cal::serial(4001, 1, 1) - excel_epoch()) as f64;
    let number = v.parse::<f64>().ok().filter(|f| match ty {
        DataType::Date | DataType::Timestamp => calendar.contains(f),
        _ => f.is_finite(),
    });
    match (ty, number.ok_or(())) {
        (DataType::Number, _) => digits(v).replace('.', &loc.decimal_sep.to_string()),
        (DataType::Date, Ok(f)) => date(f.floor() as i64),
        (DataType::Time, Ok(f)) => short_time(day(f).rem_euclid(86_400), loc),
        (DataType::Timestamp, Ok(f)) => {
            let s = day(f);
            format!(
                "{} {}",
                date(s.div_euclid(86_400)),
                short_time(s.rem_euclid(86_400), loc)
            )
        }
        _ => digits(v),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn columns_crc_and_fractions() {
        assert_eq!(column(0), "A");
        assert_eq!(column(25), "Z");
        assert_eq!(column(26), "AA");
        assert_eq!(column(701), "ZZ");
        assert_eq!(column(702), "AAA");
        assert_eq!(crc32(b"123456789"), 0xCBF4_3926);
        assert_eq!(crc32(b""), 0);
        assert_eq!(day_fraction(0), "0");
        assert_eq!(day_fraction(30_600_000_000), ".3541666666666674784824");
        // Empty input: final fixed block, end of block only.
        assert_eq!(deflate(b""), vec![0x03, 0x00]);
    }

    /// Dates of any order and timestamps with any AM/PM texts are Excel
    /// dates: those the file writes.
    #[test]
    fn dates_of_every_file_are_numbers() {
        let mut au = fmlocale::en_us().clone();
        au.date_order = fmlocale::DateOrder::Dmy;
        let au: &'static LocaleElements = Box::leak(Box::new(au));
        let num = |raw: &str, ty, loc| match cell(raw, ty, loc) {
            Some(Cell::Num(n)) => n,
            Some(Cell::Text(t)) => format!("text {t}"),
            None => String::new(),
        };
        let us = fmlocale::en_us();
        assert_eq!(
            num("2019-01-02", DataType::Date, fmlocale::iso()),
            num("1/2/2019", DataType::Date, us)
        );
        let at = num("12/25/2013 11:09 PM", DataType::Timestamp, us);
        assert!(at.starts_with("41633."), "{at}");
        assert_eq!(num("25/12/2013 11:09 PM", DataType::Timestamp, au), at);
    }

    /// Excel writes a double with 17 significant digits in `<v>`: 0.1 is
    /// `0.10000000000000001`. The field receives the number, 0.1. (What
    /// FileMaker itself stores was not observed; IO-02 §2.6 has no
    /// decimal written by Excel.)
    #[test]
    fn excel_decimals_are_imported_without_the_double_tail() {
        let loc = fmlocale::en_us();
        let got: Vec<String> = [
            ("0.10000000000000001", DataType::Number),
            ("2.2999999999999998", DataType::Number),
            ("1.1000000000000001", DataType::Text),
        ]
        .iter()
        .map(|(v, ty)| import_text(&XCell::Num(v.to_string()), *ty, loc))
        .collect();
        assert_eq!(got, ["0.1", "2.3", "1.1"]);
        // Kept: digits no double's text has, whole numbers, short forms.
        for v in [
            "3.14159265358979323846",
            "1234567890123456",
            "1234567.891234567",
            "1E-5",
        ] {
            let got = import_text(&XCell::Num(v.into()), DataType::Text, loc);
            assert_eq!(got, v);
        }
    }
}
