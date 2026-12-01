//! IO-02 §3 (X01–X12), §2.1–2.4 and annex A, through [`fmstore::xlsx`],
//! [`fmstore::textio`] and Export Records (step 36) of
//! [`fmstore::runtime`], on a synthetic `xl` file: table `x3` (`t n d h ts
//! id`) with 77 records. Each `.xlsx` is opened with this file's own ZIP
//! reader and inflater (independent of the crate's writer) and compared
//! part by part, cell by cell. The DEFLATE writer is round-tripped on
//! assorted inputs and checked against a known stream. Run with
//! `--nocapture` for the summary.
#![allow(clippy::panic)]

mod common;

use std::path::{Path, PathBuf};

use cal01::Value;
use common::Tally;
use fmstore::fields::{DataType, NewField, create_field};
use fmstore::header::Header;
use fmstore::occurrences::{SourcePath, read_occurrences};
use fmstore::record::Record;
use fmstore::records::{FieldInfo, create_record, record_ids};
use fmstore::runtime::{Calc, MemFs, Now, Runtime, UNKNOWN_FILE_TYPE};
use fmstore::scripts::{self, ScriptDef, Step, create_script, read_scripts, set_error_capture};
use fmstore::tables::{Author, create_table};
use fmstore::textio::{
    Charset, EXCEL_CALCS, ExcelOptions, ExportOptions, Format, Transfer, excel_options_of,
    excel_step, export_records_step, export_text, transfer_of,
};
use fmstore::tree::build_items;
use fmstore::update::Layout;
use fmstore::xlsx::{XlsxMeta, crc32, day_fraction, deflate, export_xlsx};

const WHO: Author<'static> = Author {
    user: "user1ab",
    account: "Admin",
};
const T: u32 = 129;
const DATA: [u32; 6] = [6, 7, 8, 9, 10, 11];

fn ok<T, E: std::fmt::Debug>(r: Result<T, E>) -> T {
    match r {
        Ok(v) => v,
        Err(e) => panic!("unexpected error: {e:?}"),
    }
}

// ------------------------------------------------------------ inflate, unzip

/// An LSB-first bit reader.
struct Bits<'a> {
    b: &'a [u8],
    at: usize,
}

impl Bits<'_> {
    fn bit(&mut self) -> u32 {
        let v = self.b.get(self.at / 8).copied().unwrap_or(0) >> (self.at % 8) & 1;
        self.at += 1;
        u32::from(v)
    }
    fn bits(&mut self, n: u32) -> u32 {
        (0..n).fold(0, |v, i| v | self.bit() << i)
    }
    /// A Huffman code of `n` more bits, most significant first.
    fn more(&mut self, code: u32, n: u32) -> u32 {
        (0..n).fold(code, |c, _| c << 1 | self.bit())
    }
}

const LB: [usize; 29] = [
    3, 4, 5, 6, 7, 8, 9, 10, 11, 13, 15, 17, 19, 23, 27, 31, 35, 43, 51, 59, 67, 83, 99, 115, 131,
    163, 195, 227, 258,
];
const LX: [u32; 29] = [
    0, 0, 0, 0, 0, 0, 0, 0, 1, 1, 1, 1, 2, 2, 2, 2, 3, 3, 3, 3, 4, 4, 4, 4, 5, 5, 5, 5, 0,
];
const DB: [usize; 30] = [
    1, 2, 3, 4, 5, 7, 9, 13, 17, 25, 33, 49, 65, 97, 129, 193, 257, 385, 513, 769, 1025, 1537,
    2049, 3073, 4097, 6145, 8193, 12289, 16385, 24577,
];
const DX: [u32; 30] = [
    0, 0, 0, 0, 1, 1, 2, 2, 3, 3, 4, 4, 5, 5, 6, 6, 7, 7, 8, 8, 9, 9, 10, 10, 11, 11, 12, 12, 13,
    13,
];

/// RFC 1951 stored and fixed-Huffman blocks (dynamic ones: `None`).
fn inflate(data: &[u8]) -> Option<Vec<u8>> {
    let mut r = Bits { b: data, at: 0 };
    let mut out: Vec<u8> = vec![];
    loop {
        let last = r.bit();
        match r.bits(2) {
            0 => {
                r.at = r.at.div_ceil(8) * 8;
                let i = r.at / 8;
                let len = usize::from(u16::from_le_bytes([*data.get(i)?, *data.get(i + 1)?]));
                let nlen = u16::from_le_bytes([*data.get(i + 2)?, *data.get(i + 3)?]);
                if nlen != !(len as u16) {
                    return None;
                }
                out.extend(data.get(i + 4..i + 4 + len)?);
                r.at = (i + 4 + len) * 8;
            }
            1 => loop {
                let c = r.more(0, 7);
                let sym = if c <= 0x17 {
                    256 + c
                } else {
                    let c = r.more(c, 1);
                    match c {
                        0x30..=0xBF => c - 0x30,
                        0xC0..=0xC7 => 280 + c - 0xC0,
                        _ => 144 + r.more(c, 1) - 0x190,
                    }
                };
                match sym {
                    0..=255 => out.push(sym as u8),
                    256 => break,
                    _ => {
                        let i = (sym - 257) as usize;
                        let len = LB.get(i)? + r.bits(LX[i]) as usize;
                        let d = r.more(0, 5) as usize;
                        let dist = DB.get(d)? + r.bits(DX[d]) as usize;
                        let from = out.len().checked_sub(dist)?;
                        for k in 0..len {
                            out.push(out[from + k]);
                        }
                    }
                }
            },
            _ => return None,
        }
        if last == 1 {
            return Some(out);
        }
    }
}

fn le16(b: &[u8], i: usize) -> usize {
    usize::from(u16::from_le_bytes([b[i], b[i + 1]]))
}
fn le32(b: &[u8], i: usize) -> u32 {
    u32::from_le_bytes([b[i], b[i + 1], b[i + 2], b[i + 3]])
}

/// One entry: name, version, flags, method, (time, date), text.
type Entry = (String, usize, usize, usize, (usize, usize), String);

/// The entries of a ZIP in order, each inflated and its CRC and sizes
/// checked; the central directory must list the same names and offsets.
fn unzip(z: &[u8]) -> Result<Vec<Entry>, String> {
    let mut out = vec![];
    let mut offsets = vec![];
    let mut i = 0;
    while z.len() >= i + 30 && le32(z, i) == 0x0403_4B50 {
        let (crc, csize, usize_) = (le32(z, i + 14), le32(z, i + 18), le32(z, i + 22));
        let (nlen, xlen) = (le16(z, i + 26), le16(z, i + 28));
        let name = String::from_utf8_lossy(&z[i + 30..i + 30 + nlen]).into_owned();
        let start = i + 30 + nlen + xlen;
        let packed = &z[start..start + csize as usize];
        let data = inflate(packed).ok_or(format!("{name}: bad deflate"))?;
        if crc32(&data) != crc || data.len() != usize_ as usize {
            return Err(format!("{name}: CRC or size"));
        }
        let text = String::from_utf8(data).map_err(|_| format!("{name}: not UTF-8"))?;
        offsets.push(i);
        out.push((
            name,
            le16(z, i + 4),
            le16(z, i + 6),
            le16(z, i + 8),
            (le16(z, i + 10), le16(z, i + 12)),
            text,
        ));
        i = start + csize as usize;
    }
    // Central directory.
    let mut k = 0;
    while z.len() >= i + 46 && le32(z, i) == 0x0201_4B50 {
        let nlen = le16(z, i + 28);
        let name = String::from_utf8_lossy(&z[i + 46..i + 46 + nlen]);
        let at = le32(z, i + 42) as usize;
        if out.get(k).map(|e| e.0.as_str()) != Some(&*name) || offsets.get(k) != Some(&at) {
            return Err(format!("central entry {k} {name}"));
        }
        k += 1;
        i += 46 + nlen + le16(z, i + 30) + le16(z, i + 32);
    }
    if z.len() < i + 22
        || le32(z, i) != 0x0605_4B50
        || le16(z, i + 10) != out.len()
        || k != out.len()
    {
        return Err("end of central directory".into());
    }
    Ok(out)
}

// ------------------------------------------------------------ the file

struct Lit;

impl Calc for Lit {
    fn eval(&mut self, f: &scripts::Calc, _rt: &mut Runtime) -> Result<Value, u16> {
        Ok(Value::Text(String::from_utf8_lossy(&f.source).into_owned()))
    }
    fn text(&self, v: &Value) -> String {
        v.to_text(fmlocale::fr_fr())
    }
    fn truth(&self, _v: &Value) -> bool {
        false
    }
}

/// The 77 records (`t n d h ts id`), record k having `id` = k.
fn records() -> Vec<[String; 6]> {
    let mut v: Vec<[&str; 5]> = vec![
        ["", "", "", "", ""],
        [
            "Jean Dupont",
            "1",
            "15/01/2020",
            "08:30:00",
            "15/01/2020 08:30:00",
        ],
        ["l1\rl2", "", "", "", ""],
        ["", "abc", "", "", ""],
        ["", " 3 ", "", "", ""],
        ["", "6.5", "", "", ""],
        ["", "", "2020-03-04", "", ""],
        ["", "", "1/2/2020", "", ""],
        ["", "", "", "23:59:59", ""],
        ["", "", "", "25:00:00", ""],
        ["", "", "", "00:00:00", ""],
        ["  espaces  ", "", "", "", ""],
        ["Dupont & fils", "-3", "", "", ""],
        ["l'été", "1000", "", "", ""],
        ["a\"b<x>", "1,5", "", "", ""],
        ["a\tb", "", "", "", ""],
        ["Jean Dupont", "", "", "", ""],
    ];
    let filler: Vec<String> = (v.len() + 1..=77).map(|k| format!("r{}", k % 7)).collect();
    for f in &filler {
        v.push([f.as_str(), "", "", "", ""]);
    }
    v.iter()
        .enumerate()
        .map(|(k, r)| {
            [
                r[0].to_string(),
                r[1].into(),
                r[2].into(),
                r[3].into(),
                r[4].into(),
                (k + 1).to_string(),
            ]
        })
        .collect()
}

/// The file `xl`: table `x3` with [`records`]; its occurrence.
fn db() -> (Vec<u8>, u32) {
    let mut f = ok(build_items(Header::new(0x1000), &[], Layout::default()));
    ok(create_table(&mut f, "x3", WHO, Layout::default()));
    let types = [
        DataType::Text,
        DataType::Number,
        DataType::Date,
        DataType::Time,
        DataType::Timestamp,
        DataType::Number,
    ];
    for (n, ty) in ["t", "n", "d", "h", "ts", "id"].iter().zip(types) {
        let spec = NewField::standard(ty);
        ok(create_field(&mut f, T, n, &spec, WHO, Layout::default()));
    }
    let info = ok(FieldInfo::from_catalog(&f, T));
    for row in records() {
        let mut r = Record::default();
        for (fid, v) in DATA.iter().zip(row) {
            if !v.is_empty() {
                r.fields.entry(*fid as u16).or_default().insert(1, v);
            }
        }
        ok(create_record(&mut f, T, &r, &info, Layout::default()));
    }
    let occ = ok(read_occurrences(&f))
        .into_iter()
        .find(|(_, o)| o.def.as_ref().is_some_and(|d| d.table == T))
        .map(|(id, _)| id)
        .unwrap_or_else(|| panic!("no occurrence"));
    (f, occ)
}

fn options(occ: u32) -> ExportOptions {
    ExportOptions {
        format: Format::Excel,
        charset: Charset::Windows,
        occurrence: occ,
        fields: DATA.to_vec(),
        layout_formats: false,
    }
}

/// 2026-12-01 10:53:05 UTC.
fn when() -> (i64, u32) {
    (cal15::cal::serial(2026, 12, 1), 10 * 3600 + 53 * 60 + 5)
}

fn meta(names_row: bool) -> XlsxMeta {
    XlsxMeta {
        names_row,
        sheet: String::new(),
        title: String::new(),
        subject: String::new(),
        author: String::new(),
        utc: when(),
    }
}

/// The parts of an export, by name, in archive order.
fn parts(z: &[u8]) -> Vec<(String, String)> {
    ok(unzip(z)).into_iter().map(|e| (e.0, e.5)).collect()
}

fn part<'a>(p: &'a [(String, String)], name: &str) -> &'a str {
    p.iter().find(|e| e.0 == name).map_or("", |e| e.1.as_str())
}

/// The cells of row `r` of a sheet: (ref, type, style, value).
fn row(sheet: &str, r: usize) -> Vec<(String, String, String, String)> {
    let open = format!("<row r=\"{r}\">");
    let Some(at) = sheet.find(&open) else {
        return vec![];
    };
    let body = &sheet[at + open.len()..];
    let body = &body[..body.find("</row>").unwrap_or(0)];
    body.split("</c>")
        .filter(|c| c.starts_with("<c "))
        .map(|c| {
            let attr = |k: &str| {
                let key = format!(" {k}=\"");
                c.find(&key).map_or(String::new(), |i| {
                    let v = &c[i + key.len()..];
                    v[..v.find('"').unwrap_or(0)].to_string()
                })
            };
            let v = c.find("<v>").map_or(String::new(), |i| {
                c[i + 3..].trim_end_matches("</v>").to_string()
            });
            (attr("r"), attr("t"), attr("s"), v)
        })
        .collect()
}

/// The shared strings' texts (with their `<t>` attributes).
fn strings(sst: &str) -> Vec<String> {
    sst.split("<si>")
        .skip(1)
        .map(|s| {
            s.trim_end_matches("</sst>")
                .trim_end_matches("</si>")
                .to_string()
        })
        .collect()
}

const DECL: &str = "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>";

// Annex A, transcribed.
const A_RELS: &str = "<Relationships xmlns=\"http://schemas.openxmlformats.org/package/2006/relationships\"><Relationship Id=\"rId1\" Type=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument\" Target=\"xl/workbook.xml\"/><Relationship Id=\"rId2\" Type=\"http://schemas.openxmlformats.org/package/2006/relationships/metadata/core-properties\" Target=\"docProps/core.xml\"/><Relationship Id=\"rId3\" Type=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships/extended-properties\" Target=\"docProps/app.xml\"/></Relationships>";
const A_TYPES: &str = "<Types xmlns=\"http://schemas.openxmlformats.org/package/2006/content-types\"><Default ContentType=\"application/vnd.openxmlformats-package.relationships+xml\" Extension=\"rels\"/><Default ContentType=\"application/xml\" Extension=\"xml\"/><Override ContentType=\"application/vnd.openxmlformats-officedocument.spreadsheetml.sheet.main+xml\" PartName=\"/xl/workbook.xml\"/><Override ContentType=\"application/vnd.openxmlformats-officedocument.extended-properties+xml\" PartName=\"/docProps/app.xml\"/><Override ContentType=\"application/vnd.openxmlformats-officedocument.spreadsheetml.worksheet+xml\" PartName=\"/xl/worksheets/sheet1.xml\"/><Override ContentType=\"application/vnd.openxmlformats-officedocument.spreadsheetml.sharedStrings+xml\" PartName=\"/xl/sharedStrings.xml\"/><Override ContentType=\"application/vnd.openxmlformats-package.core-properties+xml\" PartName=\"/docProps/core.xml\"/><Override ContentType=\"application/vnd.openxmlformats-officedocument.spreadsheetml.styles+xml\" PartName=\"/xl/styles.xml\"/></Types>";
const A_WB_RELS: &str = "<Relationships xmlns=\"http://schemas.openxmlformats.org/package/2006/relationships\"><Relationship Id=\"rId1\" Type=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships/worksheet\" Target=\"worksheets/sheet1.xml\"/><Relationship Id=\"rId2\" Type=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships/sharedStrings\" Target=\"sharedStrings.xml\"/><Relationship Id=\"rId3\" Type=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships/styles\" Target=\"styles.xml\"/></Relationships>";
const A_WORKBOOK: &str = "<workbook xmlns=\"http://schemas.openxmlformats.org/spreadsheetml/2006/main\" xmlns:r=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships\"><workbookPr date1904=\"0\"/><sheets><sheet name=\"Sheet1\" sheetId=\"1\" r:id=\"rId1\"/></sheets></workbook>";
const A_CORE: &str = "<cp:coreProperties xmlns:cp=\"http://schemas.openxmlformats.org/package/2006/metadata/core-properties\" xmlns:dc=\"http://purl.org/dc/elements/1.1/\" xmlns:dcterms=\"http://purl.org/dc/terms/\" xmlns:dcmitype=\"http://purl.org/dc/dcmitype/\" xmlns:xsi=\"http://www.w3.org/2001/XMLSchema-instance\"><dc:creator></dc:creator><dc:title></dc:title><dc:subject></dc:subject><dcterms:created xsi:type=\"dcterms:W3CDTF\">2026-12-01T10:53:05Z</dcterms:created><dcterms:modified xsi:type=\"dcterms:W3CDTF\">2026-12-01T10:53:05Z</dcterms:modified></cp:coreProperties>";
const A_APP: &str = "<Properties xmlns=\"http://schemas.openxmlformats.org/officeDocument/2006/extended-properties\" xmlns:vt=\"http://schemas.openxmlformats.org/officeDocument/2006/docPropsVTypes\"><Application>Microsoft Excel</Application><DocSecurity>0</DocSecurity><ScaleCrop>false</ScaleCrop><HeadingPairs><vt:vector baseType=\"variant\" size=\"2\"><vt:variant><vt:lpstr>Worksheets</vt:lpstr></vt:variant><vt:variant><vt:i4>1</vt:i4></vt:variant></vt:vector></HeadingPairs><TitlesOfParts><vt:vector baseType=\"lpstr\" size=\"1\"><vt:lpstr>Sheet1</vt:lpstr></vt:vector></TitlesOfParts><LinksUpToDate>false</LinksUpToDate><SharedDoc>false</SharedDoc><HyperlinksChanged>false</HyperlinksChanged><AppVersion>12.0000</AppVersion></Properties>";
const A_STYLES: &str = "<styleSheet xmlns=\"http://schemas.openxmlformats.org/spreadsheetml/2006/main\"><numFmts count=\"10\"><numFmt formatCode=\"@\" numFmtId=\"165\"/><numFmt formatCode=\"mm/dd/yyyy\" numFmtId=\"166\"/><numFmt formatCode=\"[hh]:mm:ss\" numFmtId=\"167\"/><numFmt formatCode=\"@\" numFmtId=\"168\"/><numFmt formatCode=\"dd/mm/yyyy\" numFmtId=\"170\"/><numFmt formatCode=\"[hh]:mm:ss\" numFmtId=\"171\"/><numFmt formatCode=\"dd/mm/yyyy hh:mm:ss\" numFmtId=\"172\"/></numFmts><fonts count=\"2\"><font><sz val=\"10\"/><color theme=\"1\"/><name val=\"Verdana\"/><family val=\"2\"/><scheme val=\"minor\"/></font><font><b/><sz val=\"10\"/><color theme=\"1\"/><name val=\"Verdana\"/><family val=\"2\"/><scheme val=\"minor\"/></font></fonts><fills count=\"2\"><fill><patternFill patternType=\"none\"/></fill><fill><patternFill patternType=\"gray125\"/></fill></fills><borders count=\"1\"><border><left/><right/><top/><bottom/><diagonal/></border></borders><cellXfs count=\"12\"><xf borderId=\"0\" fillId=\"0\" fontId=\"0\" numFmtId=\"0\" xfId=\"0\"/><xf applyAlignment=\"1\" applyFont=\"1\" applyNumberFormat=\"1\" borderId=\"0\" fillId=\"0\" fontId=\"1\" numFmtId=\"0\" xfId=\"0\"><alignment horizontal=\"center\" vertical=\"top\"/></xf><xf applyAlignment=\"1\" applyFont=\"1\" applyNumberFormat=\"1\" borderId=\"0\" fillId=\"0\" fontId=\"0\" numFmtId=\"165\" xfId=\"0\"><alignment horizontal=\"left\" vertical=\"top\"/></xf><xf borderId=\"0\" fillId=\"0\" fontId=\"0\" numFmtId=\"0\" xfId=\"0\"/><xf applyAlignment=\"1\" applyFont=\"1\" applyNumberFormat=\"1\" borderId=\"0\" fillId=\"0\" fontId=\"0\" numFmtId=\"166\" xfId=\"0\"><alignment horizontal=\"right\" vertical=\"top\"/></xf><xf applyAlignment=\"1\" applyFont=\"1\" applyNumberFormat=\"1\" borderId=\"0\" fillId=\"0\" fontId=\"0\" numFmtId=\"167\" xfId=\"0\"><alignment horizontal=\"right\" vertical=\"top\"/></xf><xf applyAlignment=\"1\" applyFont=\"1\" applyNumberFormat=\"1\" borderId=\"0\" fillId=\"0\" fontId=\"0\" numFmtId=\"168\" xfId=\"0\"><alignment horizontal=\"general\" vertical=\"top\"/></xf><xf applyAlignment=\"1\" applyFont=\"1\" applyNumberFormat=\"1\" borderId=\"0\" fillId=\"0\" fontId=\"0\" numFmtId=\"0\" xfId=\"0\"><alignment horizontal=\"general\" vertical=\"top\"/></xf><xf applyAlignment=\"1\" applyFont=\"1\" applyNumberFormat=\"1\" borderId=\"0\" fillId=\"0\" fontId=\"0\" numFmtId=\"170\" xfId=\"0\"><alignment horizontal=\"general\" vertical=\"top\"/></xf><xf applyAlignment=\"1\" applyFont=\"1\" applyNumberFormat=\"1\" borderId=\"0\" fillId=\"0\" fontId=\"0\" numFmtId=\"171\" xfId=\"0\"><alignment horizontal=\"general\" vertical=\"top\"/></xf><xf applyAlignment=\"1\" applyFont=\"1\" applyNumberFormat=\"1\" borderId=\"0\" fillId=\"0\" fontId=\"0\" numFmtId=\"172\" xfId=\"0\"><alignment horizontal=\"general\" vertical=\"top\"/></xf><xf applyAlignment=\"1\" applyFont=\"1\" applyNumberFormat=\"1\" borderId=\"0\" fillId=\"0\" fontId=\"0\" numFmtId=\"0\" xfId=\"0\"><alignment horizontal=\"general\" vertical=\"top\"/></xf></cellXfs></styleSheet>";
const A_SHEET_START: &str = "<worksheet xmlns=\"http://schemas.openxmlformats.org/spreadsheetml/2006/main\"><sheetFormatPr baseColWidth=\"21\" defaultRowHeight=\"15\"/><sheetData><row r=\"1\"><c r=\"A1\" t=\"s\" s=\"1\"><v>0</v></c><c r=\"B1\" t=\"s\" s=\"1\"><v>1</v></c><c r=\"C1\" t=\"s\" s=\"1\"><v>2</v></c><c r=\"D1\" t=\"s\" s=\"1\"><v>3</v></c><c r=\"E1\" t=\"s\" s=\"1\"><v>4</v></c><c r=\"F1\" t=\"s\" s=\"1\"><v>5</v></c></row><row r=\"2\"><c r=\"F2\" s=\"11\"><v>1</v></c></row><row r=\"3\"><c r=\"A3\" t=\"s\" s=\"6\"><v>6</v></c><c r=\"B3\" s=\"7\"><v>1</v></c><c r=\"C3\" s=\"8\"><v>43845</v></c><c r=\"D3\" s=\"9\"><v>.3541666666666674784824</v></c><c r=\"E3\" s=\"10\"><v>43845.3541666667671683561144</v></c><c r=\"F3\" s=\"11\"><v>2</v></c></row>";

/// A runtime on `f` at `/db/xl.fmp12`, one script per step (after Set
/// Error Capture), its clock at 2026-12-01 10:53:05 UTC.
fn runtime(f: &[u8], steps: Vec<Step>) -> (Runtime, Vec<u32>) {
    let mut f = f.to_vec();
    let mut ids = vec![];
    for (i, s) in steps.into_iter().enumerate() {
        let def = ScriptDef {
            name: format!("s{i}"),
            in_menu: true,
            full_access: false,
            steps: vec![set_error_capture(true), s],
        };
        ids.push(ok(create_script(
            &mut f,
            &def,
            None,
            WHO,
            Layout::default(),
        )));
    }
    let mut rt = ok(Runtime::new(f, Layout::default(), T));
    rt.path = PathBuf::from("/db/xl.fmp12");
    rt.fs = Box::new(MemFs::default());
    rt.clock = Box::new(|| Now {
        date: "01/12/2026".into(),
        time: "10:53:05".into(),
        today: cal15::cal::serial(2026, 12, 1),
    });
    (rt, ids)
}

fn calc(s: &str) -> Option<scripts::Calc> {
    Some(scripts::Calc {
        source: s.as_bytes().to_vec(),
        exec: vec![0x01],
    })
}

#[test]
fn io02_deflate_and_zip() {
    let mut t = Tally::default();
    // Known stream: zlib's raw fixed-Huffman deflate of "a".
    t.check(
        "deflate(\"a\") = 4B 04 00",
        deflate(b"a") == [0x4B, 0x04, 0x00],
        || format!("{:02X?}", deflate(b"a")),
    );
    t.check(
        "deflate(\"\") = 03 00",
        deflate(b"") == [0x03, 0x00],
        String::new,
    );
    t.check(
        "CRC-32(\"123456789\") = CBF43926",
        crc32(b"123456789") == 0xCBF4_3926,
        String::new,
    );
    let mut seed = 0x1234_5678u32;
    let mut noise = vec![];
    for _ in 0..70_000 {
        seed = seed.wrapping_mul(1_103_515_245).wrapping_add(12_345);
        noise.push((seed >> 16) as u8);
    }
    let text: Vec<u8> = (0..5000)
        .flat_map(|i| {
            format!(
                "<row r=\"{i}\"><c r=\"A{i}\" t=\"s\"><v>{}</v></c></row>",
                i % 37
            )
            .into_bytes()
        })
        .collect();
    let inputs: Vec<(&str, Vec<u8>)> = vec![
        ("one byte", vec![0xFF]),
        ("run of 1000 zeros", vec![0; 1000]),
        ("run of 70000 'a'", vec![b'a'; 70_000]),
        ("70000 noise bytes", noise.clone()),
        ("repeated text over 32K", text.clone()),
        ("abcabcabc…", b"abc".repeat(500)),
        ("noise twice, 70K apart", [noise.clone(), noise].concat()),
        ("all byte values", (0..=255u8).cycle().take(3000).collect()),
    ];
    for (name, data) in &inputs {
        let z = deflate(data);
        let back = inflate(&z);
        t.check(
            &format!("round trip: {name}"),
            back.as_deref() == Some(data),
            || format!("{} -> {} bytes", data.len(), z.len()),
        );
    }
    t.check(
        "repeated text compresses",
        deflate(&text).len() * 4 < text.len(),
        || format!("{} -> {}", text.len(), deflate(&text).len()),
    );
    let z = fmstore::xlsx::zip(
        &[("a.txt", b"hello hello hello".to_vec()), ("b/c", vec![])],
        (0x5000, 0x5D81),
    );
    let e = unzip(&z);
    t.check(
        "zip: entries, version 20, flags 6, method 8, date",
        e.as_ref().is_ok_and(|e| {
            e.len() == 2
                && e[0].0 == "a.txt"
                && e[0].5 == "hello hello hello"
                && e[1].0 == "b/c"
                && e[1].5.is_empty()
                && e.iter()
                    .all(|x| x.1 == 20 && x.2 == 6 && x.3 == 8 && x.4 == (0x5000, 0x5D81))
        }),
        || format!("{e:?}"),
    );
    t.report("IO-02 deflate/zip");
}

#[test]
fn io02_vectors() {
    let mut t = Tally::default();
    let (f, occ) = db();
    let loc = fmlocale::fr_fr();
    let ids = ok(record_ids(&f, T));
    t.check("77 records", ids.len() == 77, || ids.len().to_string());
    let o = options(occ);
    let full = ok(export_xlsx(&f, T, &ids, &o, loc, &meta(true)));
    let entries = ok(unzip(&full));

    // §2.2 container.
    let names: Vec<&str> = entries.iter().map(|e| e.0.as_str()).collect();
    t.check(
        "§2.2 nine entries in order",
        names
            == [
                "xl/worksheets/sheet1.xml",
                "_rels/.rels",
                "docProps/core.xml",
                "docProps/app.xml",
                "[Content_Types].xml",
                "xl/styles.xml",
                "xl/_rels/workbook.xml.rels",
                "xl/workbook.xml",
                "xl/sharedStrings.xml",
            ],
        || format!("{names:?}"),
    );
    // 2026-12-01 10:53:05 as MS-DOS time and date.
    let dos = (
        (10 << 11) | (53 << 5) | 2,
        ((2026 - 1980) << 9) | (12 << 5) | 1,
    );
    t.check(
        "§2.2 deflated, flags 6, version 20, export time",
        entries
            .iter()
            .all(|e| e.1 == 20 && e.2 == 6 && e.3 == 8 && e.4 == dos),
        || {
            format!(
                "{:?}",
                entries
                    .iter()
                    .map(|e| (e.1, e.2, e.3, e.4))
                    .collect::<Vec<_>>()
            )
        },
    );
    let mut one_line = true;
    for e in &entries {
        let body = e.5.strip_prefix(DECL).and_then(|b| b.strip_prefix("\r\n"));
        // The text itself may hold a raw CR (X10), so only the root's
        // start is checked for a single line.
        one_line &= body.is_some_and(|b| b.starts_with('<') && !b.contains('\n'));
    }
    t.check(
        "§2.2 declaration, line break (🔸 CR LF), one line",
        one_line,
        String::new,
    );

    // Annex A.
    let p = parts(&full);
    let body = |n: &str| {
        part(&p, n)
            .strip_prefix(DECL)
            .and_then(|b| b.strip_prefix("\r\n"))
            .unwrap_or("")
            .to_string()
    };
    for (n, want) in [
        ("_rels/.rels", A_RELS),
        ("[Content_Types].xml", A_TYPES),
        ("xl/_rels/workbook.xml.rels", A_WB_RELS),
        ("xl/workbook.xml", A_WORKBOOK),
        ("docProps/core.xml", A_CORE),
        ("xl/styles.xml", A_STYLES),
    ] {
        t.check(&format!("annex A {n}"), body(n) == want, || body(n));
    }
    let app = A_APP
        .replace(
            "<Application>Microsoft Excel</Application>",
            "<Application>BaseCraft</Application>",
        )
        .replace(
            "<AppVersion>12.0000</AppVersion>",
            &format!("<AppVersion>{}</AppVersion>", env!("CARGO_PKG_VERSION")),
        );
    t.check(
        "annex A docProps/app.xml (BaseCraft's own name and version)",
        body("docProps/app.xml") == app,
        || body("docProps/app.xml"),
    );
    let sheet = body("xl/worksheets/sheet1.xml");
    t.check(
        "annex A start of sheet1.xml (X05, X06, X07)",
        sheet.starts_with(A_SHEET_START) && sheet.ends_with("</sheetData></worksheet>"),
        || sheet.chars().take(1200).collect(),
    );

    // X01–X04: rows.
    let rows = |s: &str| s.matches("<row ").count();
    t.check("§2.3 names row on: 78 rows", rows(&sheet) == 78, || {
        rows(&sheet).to_string()
    });
    let off = ok(export_xlsx(&f, T, &ids, &o, loc, &meta(false)));
    let off_sheet = part(&parts(&off), "xl/worksheets/sheet1.xml").to_string();
    t.check(
        "X02 names row off: 77 rows, row 1 = first record",
        rows(&off_sheet) == 77 && row(&off_sheet, 1) == [cell("F1", "", "11", "1")],
        || format!("{} {:?}", rows(&off_sheet), row(&off_sheet, 1)),
    );
    let two = ok(export_xlsx(&f, T, &[2, 3], &o, loc, &meta(false)));
    let two_sheet = part(&parts(&two), "xl/worksheets/sheet1.xml").to_string();
    t.check(
        "X04 found set of 2 (id 2…3), names off: 2 rows",
        rows(&two_sheet) == 2
            && row(&two_sheet, 1).last() == Some(&cell("F1", "", "11", "2"))
            && row(&two_sheet, 2).last() == Some(&cell("F2", "", "11", "3")),
        || two_sheet.clone(),
    );

    // Cells: record k is row k + 1.
    let sst = body("xl/sharedStrings.xml");
    let ss = strings(&sst);
    let at = |r: usize, c: &str| {
        row(&sheet, r)
            .into_iter()
            .find(|x| x.0 == format!("{c}{r}"))
    };
    let s_of = |i: &str| ss.get(i.parse::<usize>().unwrap_or(usize::MAX)).cloned();
    let cases: [(&str, usize, &str, Want); 13] = [
        ("X05 d = 15/01/2020", 3, "C", ("", "8", "43845")),
        (
            "X06 h = 08:30:00",
            3,
            "D",
            ("", "9", ".3541666666666674784824"),
        ),
        ("X07 ts", 3, "E", ("", "10", "43845.3541666667671683561144")),
        ("X08 n = abc", 5, "B", ("", "7", "0")),
        ("X08 n = ' 3 '", 6, "B", ("", "7", "3")),
        ("X08 n = 6.5", 7, "B", ("", "7", "65")),
        ("§2.3 n = -3", 14, "B", ("", "7", "-3")),
        ("§2.3 n = 1000", 15, "B", ("", "7", "1000")),
        ("§2.3 n = 1,5 → 1.5", 16, "B", ("", "7", "1.5")),
        ("§2.3 d = 1/2/2020", 9, "C", ("", "8", "43862")),
        (
            "§2.3 h = 23:59:59",
            10,
            "D",
            ("", "9", ".999988425925928218084996"),
        ),
        (
            "§2.3 h = 25:00:00",
            11,
            "D",
            ("", "9", "1.04166666666666905436"),
        ),
        ("§2.3 h = 00:00:00", 12, "D", ("", "9", "0")),
    ];
    for (id, r, c, (ty, s, v)) in cases {
        let got = at(r, c);
        t.check(id, got == Some(cell(&format!("{c}{r}"), ty, s, v)), || {
            format!("{got:?}")
        });
    }
    let x09 = at(8, "C");
    t.check(
        "X09 d = 2020-03-04 (text): shared string, style 8",
        x09.as_ref().is_some_and(|x| {
            x.1 == "s" && x.2 == "8" && s_of(&x.3).as_deref() == Some("<t>2020-03-04</t>")
        }),
        || format!("{x09:?}"),
    );
    let x10 = at(4, "A");
    t.check(
        "X10 t = l1¶l2: shared string with a raw CR",
        x10.as_ref().is_some_and(|x| {
            x.1 == "s" && x.2 == "6" && s_of(&x.3).as_deref() == Some("<t>l1\rl2</t>")
        }),
        || format!("{x10:?}"),
    );
    t.check(
        "§2.3 an empty value writes no cell",
        row(&sheet, 2).len() == 1 && row(&sheet, 4).len() == 2,
        || format!("{:?}", row(&sheet, 4)),
    );

    // Shared strings.
    let text_cells = sheet.matches(" t=\"s\"").count();
    let n = ss.len();
    t.check(
        "§2.3 count = uniqueCount = entries, repeats merged",
        sst.starts_with(&format!(
            "<sst xmlns=\"http://schemas.openxmlformats.org/spreadsheetml/2006/main\" count=\"{n}\" uniqueCount=\"{n}\">"
        )) && text_cells > n
            && n == ss.iter().collect::<std::collections::HashSet<_>>().len(),
        || format!("{n} entries, {text_cells} text cells: {}", sst.chars().take(300).collect::<String>()),
    );
    t.check(
        "§2.3 field names first, then first use",
        ss[..7]
            == [
                "<t>t</t>",
                "<t>n</t>",
                "<t>d</t>",
                "<t>h</t>",
                "<t>ts</t>",
                "<t>id</t>",
                "<t>Jean Dupont</t>",
            ]
            && at(18, "A").is_some_and(|x| x.3 == "6"),
        || format!("{:?}", &ss[..7]),
    );
    for (id, want) in [
        (
            "§2.3 xml:space=\"preserve\"",
            "<t xml:space=\"preserve\">  espaces  </t>",
        ),
        ("§2.3 &amp;", "<t>Dupont &amp; fils</t>"),
        ("§2.3 &apos;, accents raw", "<t>l&apos;été</t>"),
        ("§2.3 &quot; &lt; &gt;", "<t>a&quot;b&lt;x&gt;</t>"),
        ("§2.3 raw TAB", "<t>a\tb</t>"),
    ] {
        t.check(id, ss.iter().any(|s| s == want), || format!("{ss:?}"));
    }

    // §2.4 styles: column k has style 6 + k with its type's format.
    let st = body("xl/styles.xml");
    t.check(
        "§2.4 12 cellXfs, numFmts count 10 for 7, Verdana 10",
        st.contains("<cellXfs count=\"12\">")
            && st.matches("<xf ").count() == 12
            && st.contains("<numFmts count=\"10\">")
            && st.matches("<numFmt ").count() == 7
            && st.contains("<sz val=\"10\"/><color theme=\"1\"/><name val=\"Verdana\"/>"),
        String::new,
    );
    let nf: Vec<&str> = st
        .split("<xf ")
        .skip(7)
        .map(|x| {
            let i = x.find("numFmtId=\"").map_or(0, |i| i + 10);
            &x[i..i + x[i..].find('"').unwrap_or(0)]
        })
        .collect();
    t.check(
        "§2.4 styles 6–11 formats 168 0 170 171 172 0",
        nf == ["168", "0", "170", "171", "172", "0"],
        || format!("{nf:?}"),
    );
    let one = ok(export_xlsx(
        &f,
        T,
        &ids,
        &ExportOptions {
            fields: vec![10, 6],
            ..o.clone()
        },
        loc,
        &meta(true),
    ));
    let one_p = parts(&one);
    let one_st = part(&one_p, "xl/styles.xml");
    let one_sh = part(&one_p, "xl/worksheets/sheet1.xml");
    t.check(
        "§2.4/§2.5 two columns (ts, t): 8 cellXfs, numFmts count 6, column k = 168 + k",
        one_st.contains("<cellXfs count=\"8\">")
            && one_st.contains("<numFmts count=\"6\">")
            && one_st.contains("<numFmt formatCode=\"dd/mm/yyyy hh:mm:ss\" numFmtId=\"168\"/><numFmt formatCode=\"@\" numFmtId=\"169\"/></numFmts>")
            && one_st.ends_with(
                "numFmtId=\"168\" xfId=\"0\"><alignment horizontal=\"general\" vertical=\"top\"/></xf><xf applyAlignment=\"1\" applyFont=\"1\" applyNumberFormat=\"1\" borderId=\"0\" fillId=\"0\" fontId=\"0\" numFmtId=\"169\" xfId=\"0\"><alignment horizontal=\"general\" vertical=\"top\"/></xf></cellXfs></styleSheet>",
            )
            && row(one_sh, 3)
                == [
                    cell("A3", "", "6", "43845.3541666667671683561144"),
                    cell("B3", "s", "7", "2"),
                ],
        || format!("{:?}", row(one_sh, 3)),
    );

    // Step storage (§2.1, X12).
    let path = vec![SourcePath::file("out.xlsx")];
    let plain = export_records_step(path.clone(), &o).unwrap_or_else(|| panic!("ids"));
    let k86 = plain.raw.get(&0x86).cloned().unwrap_or_default();
    t.check(
        "X12 key 86 = 584C58450001",
        k86 == [0x58, 0x4C, 0x58, 0x45, 0x00, 0x01],
        || format!("{k86:02X?}"),
    );
    t.check(
        "§2.1 key 86 XLXE read back as Excel",
        transfer_of(&plain) == Some(Transfer::Export(o.clone())),
        String::new,
    );
    let all = ExcelOptions {
        names_row: true,
        sheet: calc("Fe1"),
        title: calc("Ti1"),
        subject: calc("Ob1"),
        author: calc("Au1"),
    };
    let off_x = ExcelOptions {
        names_row: false,
        ..ExcelOptions::default()
    };
    let s_all = excel_step(path.clone(), &o, &all).unwrap_or_else(|| panic!("ids"));
    let s_def =
        excel_step(path.clone(), &o, &ExcelOptions::default()).unwrap_or_else(|| panic!("ids"));
    let s_off = excel_step(path.clone(), &o, &off_x).unwrap_or_else(|| panic!("ids"));
    let k03 = |s: &Step| s.parts.get(&0).and_then(|p| p.k03.clone());
    t.check(
        "§2.1 sub-node 0000 key 03: 00 names row, 01 none",
        k03(&s_def) == Some(vec![0]) && k03(&s_off) == Some(vec![1]),
        || format!("{:?} {:?}", k03(&s_def), k03(&s_off)),
    );
    t.check(
        "§2.1 sub-nodes 0000–0003 key 05: sheet, title, subject, author",
        [0u16, 1, 2, 3]
            .iter()
            .zip(["Fe1", "Ti1", "Ob1", "Au1"])
            .all(|(i, v)| s_all.parts.get(i).and_then(|p| p.calc.clone()) == calc(v)),
        || format!("{:?}", s_all.parts),
    );
    t.check(
        "§2.1 step flags C2A0 with the calculations, 82A0 without (🔸 4000)",
        s_all.flags == 0xC2A0 && s_def.flags == 0x82A0 && s_all.flags & EXCEL_CALCS != 0,
        || format!("{:04X} {:04X}", s_all.flags, s_def.flags),
    );
    let mut sf = f.clone();
    let def = ScriptDef {
        name: "st".into(),
        in_menu: true,
        full_access: false,
        steps: vec![s_all.clone(), s_off.clone()],
    };
    let sid = ok(create_script(&mut sf, &def, None, WHO, Layout::default()));
    let back = ok(read_scripts(&sf))
        .remove(&sid)
        .map(|e| e.steps)
        .unwrap_or_default();
    t.check(
        "§2.1 stored step round-trips, options read back",
        back.len() == 2
            && back[0].raw == s_all.raw
            && back[0].flags == 0xC2A0
            && excel_options_of(&back[0]) == all
            && excel_options_of(&back[1]) == off_x
            && transfer_of(&back[0]) == Some(Transfer::Export(o.clone())),
        || format!("{back:?}"),
    );

    // Step 36 through the runtime: X01, X03, X11.
    let mut bad =
        excel_step(vec![SourcePath::file("bad.xlsx")], &o, &all).unwrap_or_else(|| panic!("ids"));
    let (mut rt, s) = runtime(
        &f,
        vec![
            excel_step(vec![SourcePath::file("x01.xlsx")], &o, &all)
                .unwrap_or_else(|| panic!("ids")),
            excel_step(
                vec![SourcePath::file("x03.xlsx")],
                &o,
                &ExcelOptions::default(),
            )
            .unwrap_or_else(|| panic!("ids")),
            {
                bad.raw.insert(0x86, b"XLSX\x00\x01".to_vec());
                bad
            },
            {
                let mut b = excel_step(vec![SourcePath::file("bad2.xlsx")], &o, &all)
                    .unwrap_or_else(|| panic!("ids"));
                b.raw.insert(0x86, b"XLXS\x00\x01".to_vec());
                b
            },
        ],
    );
    ok(rt.run(s[0], Value::empty(), &mut Lit));
    let e0 = rt.last_error();
    let x01 = parts(&rt.fs.read(Path::new("/db/x01.xlsx")).unwrap_or_default());
    let core = part(&x01, "docProps/core.xml");
    t.check(
        "X01 options Fe1 Ti1 Ob1 Au1: 78 rows, sheet Fe1, dc:title Ti1",
        e0 == 0
            && rows(part(&x01, "xl/worksheets/sheet1.xml")) == 78
            && part(&x01, "xl/workbook.xml").contains("<sheet name=\"Fe1\" sheetId=\"1\" r:id=\"rId1\"/>")
            && part(&x01, "docProps/app.xml").contains("<vt:lpstr>Fe1</vt:lpstr>")
            && core.contains("<dc:creator>Au1</dc:creator><dc:title>Ti1</dc:title><dc:subject>Ob1</dc:subject>")
            && core.contains("<dcterms:created xsi:type=\"dcterms:W3CDTF\">2026-12-01T10:53:05Z</dcterms:created>"),
        || format!("{e0} {core}"),
    );
    ok(rt.run(s[1], Value::empty(), &mut Lit));
    let x03 = parts(&rt.fs.read(Path::new("/db/x03.xlsx")).unwrap_or_default());
    t.check(
        "X03 no options: sheet Sheet1, empty creator/title/subject (= export_xlsx)",
        rt.last_error() == 0 && x03 == p,
        || part(&x03, "docProps/core.xml").to_string(),
    );
    for (i, (id, name)) in [
        ("X11 type code XLSX", "bad.xlsx"),
        ("§2.1 type code XLXS", "bad2.xlsx"),
    ]
    .into_iter()
    .enumerate()
    {
        ok(rt.run(s[2 + i], Value::empty(), &mut Lit));
        let e = rt.last_error();
        let written = rt.fs.read(&Path::new("/db").join(name)).is_some();
        t.check(
            &format!("{id}: error 800, no file"),
            e == UNKNOWN_FILE_TYPE && !written,
            || format!("{e} {written}"),
        );
    }

    // export_text routes Excel to the same writer (system clock).
    let via_text = export_text(&f, T, &ids, &o, loc).map(|z| parts(&z));
    t.check(
        "export_text(Excel) = export_xlsx but for the date",
        via_text.as_ref().is_ok_and(|v| {
            v.iter()
                .zip(&p)
                .all(|(a, b)| a.0 == b.0 && (a.0 == "docProps/core.xml" || a.1 == b.1))
        }),
        String::new,
    );
    t.check(
        "§2.3 time digits rule (🔸) on 1 s",
        day_fraction(1_000_000) == ".000011574074074074100604",
        || day_fraction(1_000_000),
    );
    t.report("IO-02");
}

/// A cell's type, style and value.
type Want = (&'static str, &'static str, &'static str);

fn cell(r: &str, t: &str, s: &str, v: &str) -> (String, String, String, String) {
    (r.into(), t.into(), s.into(), v.into())
}
