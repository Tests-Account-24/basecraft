//! IO-02 v1.0: Excel export (`.xlsx`), with its own ZIP writer and
//! DEFLATE compressor (fixed Huffman codes over LZ77, RFC 1951 §3.2.6).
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
//! Column k (0-based) has style 6 + k with its type's format.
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
use crate::relations::{Typed, typed};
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
    Some(match (ty, typed(raw, ty, &l)) {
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
/// `styles.xml` up to `cellXfs`' count (annex A).
const STYLES_HEAD: &str = "<styleSheet xmlns=\"http://schemas.openxmlformats.org/spreadsheetml/2006/main\"><numFmts count=\"10\"><numFmt formatCode=\"@\" numFmtId=\"165\"/><numFmt formatCode=\"mm/dd/yyyy\" numFmtId=\"166\"/><numFmt formatCode=\"[hh]:mm:ss\" numFmtId=\"167\"/><numFmt formatCode=\"@\" numFmtId=\"168\"/><numFmt formatCode=\"dd/mm/yyyy\" numFmtId=\"170\"/><numFmt formatCode=\"[hh]:mm:ss\" numFmtId=\"171\"/><numFmt formatCode=\"dd/mm/yyyy hh:mm:ss\" numFmtId=\"172\"/></numFmts><fonts count=\"2\"><font><sz val=\"10\"/><color theme=\"1\"/><name val=\"Verdana\"/><family val=\"2\"/><scheme val=\"minor\"/></font><font><b/><sz val=\"10\"/><color theme=\"1\"/><name val=\"Verdana\"/><family val=\"2\"/><scheme val=\"minor\"/></font></fonts><fills count=\"2\"><fill><patternFill patternType=\"none\"/></fill><fill><patternFill patternType=\"gray125\"/></fill></fills><borders count=\"1\"><border><left/><right/><top/><bottom/><diagonal/></border></borders><cellXfs count=\"";
/// Styles 0–5 (annex A).
const XFS_FIXED: &str = "<xf borderId=\"0\" fillId=\"0\" fontId=\"0\" numFmtId=\"0\" xfId=\"0\"/><xf applyAlignment=\"1\" applyFont=\"1\" applyNumberFormat=\"1\" borderId=\"0\" fillId=\"0\" fontId=\"1\" numFmtId=\"0\" xfId=\"0\"><alignment horizontal=\"center\" vertical=\"top\"/></xf><xf applyAlignment=\"1\" applyFont=\"1\" applyNumberFormat=\"1\" borderId=\"0\" fillId=\"0\" fontId=\"0\" numFmtId=\"165\" xfId=\"0\"><alignment horizontal=\"left\" vertical=\"top\"/></xf><xf borderId=\"0\" fillId=\"0\" fontId=\"0\" numFmtId=\"0\" xfId=\"0\"/><xf applyAlignment=\"1\" applyFont=\"1\" applyNumberFormat=\"1\" borderId=\"0\" fillId=\"0\" fontId=\"0\" numFmtId=\"166\" xfId=\"0\"><alignment horizontal=\"right\" vertical=\"top\"/></xf><xf applyAlignment=\"1\" applyFont=\"1\" applyNumberFormat=\"1\" borderId=\"0\" fillId=\"0\" fontId=\"0\" numFmtId=\"167\" xfId=\"0\"><alignment horizontal=\"right\" vertical=\"top\"/></xf>";

/// The number format of a column of type `ty` (§2.4).
fn num_fmt(ty: DataType) -> u32 {
    match ty {
        DataType::Text => 168,
        DataType::Date => 170,
        DataType::Time => 171,
        DataType::Timestamp => 172,
        _ => 0,
    }
}

/// `styles.xml` for columns of `types`.
pub fn styles(types: &[DataType]) -> String {
    let mut s = format!("{STYLES_HEAD}{}\">{XFS_FIXED}", 6 + types.len());
    for &ty in types {
        s += &format!(
            "<xf applyAlignment=\"1\" applyFont=\"1\" applyNumberFormat=\"1\" borderId=\"0\" fillId=\"0\" fontId=\"0\" numFmtId=\"{}\" xfId=\"0\"><alignment horizontal=\"general\" vertical=\"top\"/></xf>",
            num_fmt(ty)
        );
    }
    s + "</cellXfs></styleSheet>"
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
    let secs = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs());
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
        "<Properties xmlns=\"http://schemas.openxmlformats.org/officeDocument/2006/extended-properties\" xmlns:vt=\"http://schemas.openxmlformats.org/officeDocument/2006/docPropsVTypes\"><Application>BaseCraft</Application><DocSecurity>0</DocSecurity><ScaleCrop>false</ScaleCrop><HeadingPairs><vt:vector baseType=\"variant\" size=\"2\"><vt:variant><vt:lpstr>Worksheets</vt:lpstr></vt:variant><vt:variant><vt:i4>1</vt:i4></vt:variant></vt:vector></HeadingPairs><TitlesOfParts><vt:vector baseType=\"lpstr\" size=\"1\"><vt:lpstr>{name}</vt:lpstr></vt:vector></TitlesOfParts><LinksUpToDate>false</LinksUpToDate><SharedDoc>false</SharedDoc><HyperlinksChanged>false</HyperlinksChanged><AppVersion>{}</AppVersion></Properties>",
        env!("CARGO_PKG_VERSION")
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
        styles(&types),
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
    let parts = xlsx_parts(&named, &rows, loc, meta);
    let entries: Vec<(&str, Vec<u8>)> = PARTS
        .iter()
        .zip(parts)
        .map(|(n, p)| (*n, p.into_bytes()))
        .collect();
    Ok(zip(&entries, dos(meta.utc)))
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
}
