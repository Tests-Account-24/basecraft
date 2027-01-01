//! CAL-19 v1.0 §3 (K01–K11) and CAL-21 v1.0 §3 (M01–M09), with the
//! examples of both §2. Results are read as the spec's Data Viewer shows
//! them: CR as `|`, LF as `/LF/`, then `#` and the error. CAL-21 runs on a
//! fixture of the file `des` (CAL-20): layout `P` current, fields `fnd::n`
//! empty and `C::t` = `123abc`, 50 records (IDs 1–33, 52–68) found.
//! Run with `--nocapture` for the summary.
#![allow(clippy::panic)]

use cal01::design::{BaseTable, Field, Layout, LayoutObject, Occurrence, Relationship};
use cal01::{Context, Design, MemoryContext, Value, evaluate};

const FND: u32 = 1_065_089;
const C: u32 = 1_065_090;

/// The analyst's 1 × 1 PNG (70 bytes, MD5 2CD8BDE4…).
const PNG: &str = "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mP8z8BQDwAEhQGAhKmMIQAAAABJRU5ErkJggg==";

struct Des;

fn fo(occ: u32, f: u32, name: &str, bounds: [i64; 4]) -> LayoutObject {
    LayoutObject {
        name: name.into(),
        field: Some((occ, f)),
        bounds,
        repetitions: 1,
        vertical: true,
        style: "Standard".into(),
        ..LayoutObject::default()
    }
}

impl Design for Des {
    fn file_name(&self) -> String {
        "des".into()
    }
    fn database_names(&self) -> Vec<String> {
        vec!["des".into()]
    }
    fn window_names(&self) -> Vec<String> {
        vec!["des".into()]
    }
    fn context_occurrence(&self) -> Option<u32> {
        Some(FND)
    }
    fn tables(&self) -> Vec<BaseTable> {
        vec![BaseTable {
            id: 129,
            name: "fnd".into(),
            comment: String::new(),
        }]
    }
    fn occurrences(&self) -> Vec<Occurrence> {
        [(FND, "fnd"), (C, "C")]
            .map(|(id, n)| Occurrence {
                id,
                name: n.into(),
                table: 129,
                file: String::new(),
            })
            .to_vec()
    }
    fn fields(&self, _table: u32) -> Vec<Field> {
        [(6, "t", "Text"), (7, "n", "Number")]
            .map(|(id, n, ty)| Field {
                id,
                name: n.into(),
                kind: "Standard".into(),
                data_type: ty.into(),
                indexed: true,
                repetitions: 1,
                comment: String::new(),
            })
            .to_vec()
    }
    fn layouts(&self) -> Vec<Layout> {
        vec![Layout {
            id: 2,
            name: "P".into(),
            occurrence: FND,
        }]
    }
    fn layout_objects(&self, _layout: u32) -> Vec<LayoutObject> {
        vec![
            LayoutObject {
                name: "po".into(),
                container: true,
                children: vec![fo(C, 6, "", [65, 623, 265, 645])],
                ..LayoutObject::default()
            },
            fo(FND, 7, "fn", [400, 300, 600, 322]),
            fo(C, 6, "pt", [65, 623, 265, 645]),
        ]
    }
    fn scripts(&self) -> Vec<(u32, String)> {
        vec![]
    }
    fn value_lists(&self) -> Vec<(u32, String)> {
        vec![]
    }
    fn value_list_items(&self, _id: u32) -> Vec<String> {
        vec![]
    }
    fn relationships(&self) -> Vec<Relationship> {
        vec![]
    }
    fn current_layout(&self) -> Option<u32> {
        Some(2)
    }
}

struct Ctx {
    mem: MemoryContext,
}

impl Context for Ctx {
    fn field(&self, table: Option<&str>, name: &str) -> Result<Value, u32> {
        self.mem.field(table, name)
    }
    fn variable(&self, name: &str, rep: i64) -> Value {
        self.mem.variable(name, rep)
    }
    fn set_variable(&mut self, name: &str, rep: i64, value: Value) {
        self.mem.set_variable(name, rep, value);
    }
    fn current_year(&self) -> i32 {
        2026
    }
    fn design(&self) -> Option<&dyn Design> {
        Some(&Des)
    }
    fn found_ids(&self) -> Vec<u64> {
        (1..=33).chain(52..=68).collect()
    }
}

fn ctx() -> Ctx {
    let t = |s: &str| Value::Text(s.into());
    Ctx {
        mem: MemoryContext {
            table: "fnd".into(),
            fields: vec![
                ("fnd".into(), "t".into(), t("")),
                ("fnd".into(), "n".into(), t("")),
                ("C".into(), "t".into(), t("123abc")),
            ],
            current_year: 2026,
            ..MemoryContext::default()
        },
    }
}

/// `result#error` as the Data Viewer reads it; `refused` when the formula
/// does not parse.
fn run(src: &str) -> String {
    let loc = fmlocale::fr_fr();
    let mut c = ctx();
    if cal01::parse(src, loc, &c).is_err() {
        return "refused".into();
    }
    let out = evaluate(src, loc, &mut c);
    format!(
        "{}#{}",
        out.text(loc).replace('\r', "|").replace('\n', "/LF/"),
        out.error
    )
}

fn png(rest: &str) -> String {
    format!("Let ( png = Base64Decode ( \"{PNG}\" ; \"p.png\" ) ; {rest} )")
}

// ---- QR fixtures (CAL-19 v1.3 §2.9) ------------------------------------
// A minimal QR encoder: version 2 (25 × 25), level L, byte mode, mask 0,
// enough for up to 32 bytes.

fn gf_mul(x: u8, y: u8) -> u8 {
    let mut z: u16 = 0;
    for i in (0..8).rev() {
        z = (z << 1) ^ ((z >> 7) * 0x11D);
        z ^= u16::from((y >> i) & 1) * u16::from(x);
    }
    z as u8
}

/// The 10 Reed-Solomon codewords of `data`.
fn rs_ecc(data: &[u8]) -> Vec<u8> {
    let mut div = vec![0u8; 9];
    div.push(1);
    let mut root = 1u8;
    for _ in 0..10 {
        for j in 0..10 {
            div[j] = gf_mul(div[j], root);
            if j + 1 < 10 {
                div[j] ^= div[j + 1];
            }
        }
        root = gf_mul(root, 2);
    }
    let mut r = vec![0u8; 10];
    for &b in data {
        let f = b ^ r.remove(0);
        r.push(0);
        for (x, d) in r.iter_mut().zip(&div) {
            *x ^= gf_mul(*d, f);
        }
    }
    r
}

/// The modules of a version 2-L QR code holding `text` (true = dark).
fn qr_modules(text: &str) -> Vec<Vec<bool>> {
    const N: usize = 25;
    let mut bits: Vec<bool> = Vec::new();
    let put = |v: usize, n: usize, bits: &mut Vec<bool>| {
        bits.extend((0..n).rev().map(|i| (v >> i) & 1 == 1));
    };
    put(4, 4, &mut bits);
    put(text.len(), 8, &mut bits);
    for b in text.bytes() {
        put(b.into(), 8, &mut bits);
    }
    assert!(bits.len() <= 34 * 8);
    let term = (34 * 8 - bits.len()).min(4);
    put(0, term, &mut bits);
    while !bits.len().is_multiple_of(8) {
        bits.push(false);
    }
    let mut data: Vec<u8> = bits
        .chunks(8)
        .map(|c| c.iter().fold(0u8, |a, &b| (a << 1) | u8::from(b)))
        .collect();
    for pad in [0xEC, 0x11].into_iter().cycle() {
        if data.len() == 34 {
            break;
        }
        data.push(pad);
    }
    data.extend(rs_ecc(&data));

    let mut m = vec![vec![false; N]; N];
    let mut func = vec![vec![false; N]; N];
    let mut set = |x: usize, y: usize, dark: bool, m: &mut Vec<Vec<bool>>| {
        m[y][x] = dark;
        func[y][x] = true;
    };
    for i in 0..N {
        set(6, i, i.is_multiple_of(2), &mut m);
        set(i, 6, i.is_multiple_of(2), &mut m);
    }
    for (cx, cy) in [(3i32, 3i32), (N as i32 - 4, 3), (3, N as i32 - 4)] {
        for dy in -4..=4i32 {
            for dx in -4..=4i32 {
                let (x, y) = (cx + dx, cy + dy);
                if (0..N as i32).contains(&x) && (0..N as i32).contains(&y) {
                    let d = dx.abs().max(dy.abs());
                    set(x as usize, y as usize, d != 2 && d != 4, &mut m);
                }
            }
        }
    }
    for dy in -2..=2i32 {
        for dx in -2..=2i32 {
            let d = dx.abs().max(dy.abs());
            set((18 + dx) as usize, (18 + dy) as usize, d != 1, &mut m);
        }
    }
    // Format: level L (01), mask 0.
    let fmt: u32 = 1 << 3;
    let mut rem = fmt;
    for _ in 0..10 {
        rem = (rem << 1) ^ ((rem >> 9) * 0x537);
    }
    let f = ((fmt << 10) | rem) ^ 0x5412;
    let fb = |i: usize| (f >> i) & 1 == 1;
    for i in 0..=5 {
        set(8, i, fb(i), &mut m);
    }
    set(8, 7, fb(6), &mut m);
    set(8, 8, fb(7), &mut m);
    set(7, 8, fb(8), &mut m);
    for i in 9..15 {
        set(14 - i, 8, fb(i), &mut m);
    }
    for i in 0..8 {
        set(N - 1 - i, 8, fb(i), &mut m);
    }
    for i in 8..15 {
        set(8, N - 15 + i, fb(i), &mut m);
    }
    set(8, N - 8, true, &mut m);

    let mut i = 0;
    let mut right = N - 1;
    loop {
        if right == 6 {
            right = 5;
        }
        for vert in 0..N {
            for j in 0..2 {
                let x = right - j;
                let y = if (right + 1) & 2 == 0 {
                    N - 1 - vert
                } else {
                    vert
                };
                if !func[y][x] {
                    let bit = i < data.len() * 8 && (data[i >> 3] >> (7 - (i & 7))) & 1 == 1;
                    m[y][x] = bit ^ (x + y).is_multiple_of(2);
                    i += 1;
                }
            }
        }
        if right < 2 {
            break;
        }
        right -= 2;
    }
    m
}

/// A PNG with the QR codes of `texts` side by side (4 px per module, a
/// 4-module quiet zone); none gives a white image with a black rectangle.
fn qr_png(texts: &[&str]) -> Vec<u8> {
    const S: u32 = 4;
    const CELL: u32 = 33;
    let w = CELL * S * texts.len().max(1) as u32;
    let mut img = image::GrayImage::from_pixel(w, CELL * S, image::Luma([255]));
    for (k, t) in texts.iter().enumerate() {
        for (y, row) in qr_modules(t).iter().enumerate() {
            for (x, &dark) in row.iter().enumerate() {
                if dark {
                    for py in 0..S {
                        for px in 0..S {
                            let gx = (k as u32 * CELL + 4 + x as u32) * S + px;
                            let gy = (4 + y as u32) * S + py;
                            img.put_pixel(gx, gy, image::Luma([0]));
                        }
                    }
                }
            }
        }
    }
    if texts.is_empty() {
        for y in 30..90 {
            for x in 20..110 {
                img.put_pixel(x, y, image::Luma([0]));
            }
        }
    }
    let mut out = std::io::Cursor::new(Vec::new());
    img.write_to(&mut out, image::ImageFormat::Png)
        .unwrap_or_else(|e| panic!("png: {e}"));
    out.into_inner()
}

/// `ReadQRCode` on [`qr_png`] made by `HexDecode`, as the spec built its
/// images from bytes.
fn qr_expr(texts: &[&str]) -> String {
    let hex: String = qr_png(texts).iter().map(|b| format!("{b:02X}")).collect();
    format!("Let ( q = HexDecode ( \"{hex}\" ; \"q.png\" ) ; ReadQRCode ( q ) )")
}

fn vectors() -> Vec<(&'static str, String, String)> {
    let s = String::from;
    let ids = || (1..=33).chain(52..=68).map(|i| i.to_string());
    let md5_png = "2CD8BDE463F5D82AAE0F0CEC061D6B8F";
    let all = format!(
        "[General]|Filename: p.png|Storage Type: Embedded|MD5: {md5_png}|File Size: 70|\
         Internal Size: 115|External Size: 0|External Files: 0||[Image]|Width: 1|Height: 1|\
         DPI Width: 72|DPI Height: 72|Transparency: 1 (True)#0"
    );
    let owner = "{|\t\"APIVers\" : 1,|\t\"Object\" : |\t{|\t\t\"Index\" : 4294967295,|\t\t\"Name\" : \"\",|\t\t\"Owners\" : |\t\t{|\t\t\t\"Layout\" : |\t\t\t{|\t\t\t\t\"Name\" : \"\",|\t\t\t\t\"UUID\" : \"\"|\t\t\t}|\t\t}|\t}|}#0";
    let hex = |alg: &str| format!("HexEncode ( CryptDigest ( \"abc\" ; \"{alg}\" ) )");
    vec![
        // ---------------------------------------------------- CAL-19 §3
        ("K01", s("Base64Encode ( \"Hello\" )"), s("SGVsbG8=|/LF/#0")),
        (
            "K02",
            s("Base64EncodeRFC ( 4648 ; \"???>\" )"),
            s("Pz8/Pg==#0"),
        ),
        (
            "K03",
            s(
                "Base64EncodeRFC ( 1421 ; \"abcdefghijabcdefghijabcdefghijabcdefghijabcdefghijabcdefghijabcdefghij\" )",
            ),
            s(
                "YWJjZGVmZ2hpamFiY2RlZmdoaWphYmNkZWZnaGlqYWJjZGVmZ2hpamFiY2RlZmdo|/LF/aWphYmNkZWZnaGlqYWJjZGVmZ2hpag==|/LF/#0",
            ),
        ),
        ("K04", s("Base64Decode ( \"SGVsbG8\" )"), s("?#17")),
        ("K05", s("HexEncode ( \"é€\" )"), s("C3A9E282AC#0")),
        ("K06", s("HexDecode ( \"486\" )"), s("?#17")),
        (
            "K07",
            s("HexEncode ( TextEncode ( \"aé¶b\" ; \"utf-8\" ; 4 ) )"),
            s("61C3A90D0A62#0"),
        ),
        ("K08", hex("md5"), s("900150983CD24FB0D6963F7D28E17F72#0")),
        (
            "K09",
            s("GetAsText ( CryptDigest ( \"abc\" ; \"MD5\" ) )"),
            s("digest.data#0"),
        ),
        ("K10", png("GetContainerAttribute ( png ; \"all\" )"), all),
        ("K11", s("GetWidth ( \"abc\" )"), s("0#0")),
        // ---------------------------------------------------- CAL-19 §2
        ("S01", s("Base64Decode ( \"w6k=\" )"), s("é#0")),
        (
            "S02",
            s("GetAsText ( Base64Decode ( \"w6k=\" ; \"a.txt\" ) )"),
            s("a.txt#0"),
        ),
        (
            "S03",
            s("GetAsText ( HexDecode ( \"48\" ; \"h.bin\" ) )"),
            s("h.bin#0"),
        ),
        (
            "S04",
            s("GetAsText ( TextEncode ( \"a\" ; \"utf-8\" ; 1 ) )"),
            s("utf-8.txt#0"),
        ),
        (
            "S05",
            png("HexEncode ( png )"),
            s(
                "89504E470D0A1A0A0000000D49484452000000010000000108060000001F15C4890000000D4944415478DA63FCCFC0500F000485018084A98C210000000049454E44AE426082#0",
            ),
        ),
        (
            "S06",
            s("Base64EncodeRFC ( 2045 ; \"Hello\" )"),
            s("SGVsbG8=|/LF/#0"),
        ),
        (
            "S07",
            s("Base64EncodeRFC ( 3501 ; \"???>\" )"),
            s("Pz8/Pg==#0"),
        ),
        ("S08", s("Base64EncodeRFC ( 9999 ; \"a\" )"), s("YQ==#0")),
        ("S09", s("Base64Decode ( \"SGVsbG8=\" )"), s("Hello#0")),
        ("S10", s("Base64Decode ( \"Pz8_\" )"), s("?#17")),
        ("S11", s("Base64Decode ( \"@@@\" )"), s("#0")),
        (
            "S12",
            s("Base64Decode ( \"SGVs\" & Char ( 13 ) & Char ( 10 ) & \"bG8=\" )"),
            s("Hello#0"),
        ),
        ("S13", s("HexEncode ( \"Hello\" )"), s("48656C6C6F#0")),
        ("S14", s("HexDecode ( \"48656c6c6f\" )"), s("Hello#0")),
        ("S15", s("HexDecode ( \"zz\" )"), s("?#17")),
        (
            "S16",
            s("HexEncode ( TextEncode ( \"aé¶b\" ; \"utf-8\" ; 1 ) )"),
            s("61C3A90D62#0"),
        ),
        (
            "S17",
            s("HexEncode ( TextEncode ( \"aé¶b\" ; \"utf-8\" ; 2 ) )"),
            s("61C3A90D62#0"),
        ),
        (
            "S18",
            s("HexEncode ( TextEncode ( \"aé¶b\" ; \"utf-8\" ; 3 ) )"),
            s("61C3A90A62#0"),
        ),
        (
            "S19",
            s("HexEncode ( TextEncode ( \"aé\" ; \"windows-1252\" ; 1 ) )"),
            s("61E9#0"),
        ),
        ("S20", s("TextEncode ( \"a\" ; \"utf-16\" ; 1 )"), s("?#4")),
        ("S21", s("TextEncode ( \"a\" ; \"zzz\" ; 1 )"), s("?#4")),
        (
            "S22",
            s("TextDecode ( TextEncode ( \"aé€\" ; \"utf-8\" ; 1 ) ; \"utf-8\" )"),
            s("aé€#0"),
        ),
        (
            "S23",
            s("TextDecode ( HexDecode ( \"61E9\" ; \"x\" ) ; \"windows-1252\" )"),
            s("aé#0"),
        ),
        ("S24", hex("MD5"), s("900150983CD24FB0D6963F7D28E17F72#0")),
        (
            "S25",
            hex("SHA1"),
            s("A9993E364706816ABA3E25717850C26C9CD0D89D#0"),
        ),
        (
            "S26",
            hex("SHA224"),
            s("23097D223405D8228642A477BDA255B32AADBCE4BDA0B3F7E36C9DA7#0"),
        ),
        (
            "S27",
            hex("SHA256"),
            s("BA7816BF8F01CFEA414140DE5DAE2223B00361A396177A9CB410FF61F20015AD#0"),
        ),
        (
            "S28",
            hex("SHA384"),
            s(
                "CB00753F45A35E8BB5A03D699AC65007272C32AB0EDED1631A8B605A43FF5BED8086072BA1E7CC2358BAECA134C825A7#0",
            ),
        ),
        (
            "S29",
            hex("SHA512"),
            s(
                "DDAF35A193617ABACC417349AE20413112E6FA4E89A97EA20A9EEEE64B55D39A2192992A274FC1A836BA3C23A3FEEBBD454D4423643CE80E2A9AC94FA54CA49F#0",
            ),
        ),
        ("S30", s("CryptDigest ( \"abc\" ; \"zz\" )"), s("?#4")),
        ("S31", s("CryptDigest ( \"abc\" ; \"SHA3-256\" )"), s("?#4")),
        (
            "S32",
            s("HexEncode ( CryptDigest ( \"é\" ; \"MD5\" ) )"),
            s("66DDCD97CFDEABB2F6FB8A999B4BC76F#0"),
        ),
        (
            "S33",
            s("Base64Encode ( CryptDigest ( \"abc\" ; \"SHA256\" ) )"),
            s("ungWv48Bz+pBQUDeXa4iI7ADYaOWF3qctBD/YfIAFa0=|/LF/#0"),
        ),
        (
            "S34",
            s("GetContainerAttribute ( HexDecode ( \"4869\" ; \"t.txt\" ) ; \"all\" )"),
            s(
                "[General]|Filename: t.txt|Storage Type: Embedded|MD5: C1A5298F939E87E8F962A5EDFC206918|File Size: 2|Internal Size: 34|External Size: 0|External Files: 0#0",
            ),
        ),
        (
            "S35",
            s("GetContainerAttribute ( \"abc\" ; \"all\" )"),
            s(
                "[General]|Filename:|Storage Type: Text|MD5: 900150983CD24FB0D6963F7D28E17F72|File Size: ?|Internal Size: 3|External Size: 0|External Files: 0#0",
            ),
        ),
        (
            "S36",
            png(
                "GetContainerAttribute ( png ; \"width\" ) & \"/\" & GetContainerAttribute ( png ; \"height\" ) & \"/\" & GetContainerAttribute ( png ; \"fileSize\" ) & \"/\" & GetContainerAttribute ( png ; \"MD5\" )",
            ),
            format!("1/1/70/{md5_png}#0"),
        ),
        (
            "S37",
            png("GetContainerAttribute ( png ; \"zz\" )"),
            s("?#0"),
        ),
        (
            "S38",
            png("GetWidth ( png ) & \"/\" & GetHeight ( png )"),
            s("1/1#0"),
        ),
        (
            "S39",
            s("GetHeight ( HexDecode ( \"4869\" ; \"t.txt\" ) )"),
            s("0#0"),
        ),
        (
            "S40",
            png(
                "GetAsText ( GetThumbnail ( png ; 10 ; 10 ) ) & \"/\" & GetWidth ( GetThumbnail ( png ; 10 ; 10 ) )",
            ),
            s("p.png/1#0"),
        ),
        ("S41", png("VerifyContainer ( png )"), s("?#0")),
        ("S42", png("GetLiveText ( png ; \"fr\" )"), s("?#3")),
        // v1.3 §2.9: the 1 × 1 PNG holds no code.
        ("S43", png("ReadQRCode ( png )"), s("?#8")),
        (
            "Q01",
            qr_expr(&["BaseCraft QR test 123"]),
            s("BaseCraft QR test 123#0"),
        ),
        (
            "Q02",
            qr_expr(&["BaseCraft QR test 123", "second code 456"]),
            s("BaseCraft QR test 123#0"),
        ),
        ("Q03", qr_expr(&[]), s("?#8")),
        // The right code of Q02 is readable on its own.
        ("Q06", qr_expr(&["second code 456"]), s("second code 456#0")),
        ("Q04", s("ReadQRCode ( \"\" )"), s("?#0")),
        ("Q05", s("ReadQRCode ( \"abc\" )"), s("?#413")),
        ("S44", s("CryptEncrypt ( \"a\" ; \"k\" )"), s("refused")),
        // ---------------------------------------------------- CAL-21 §3
        (
            "M01",
            s("ConvertToFileMakerPath ( \"C:\\Dir\\a b.txt\" ; WinPath )"),
            s("file:/C:/Dir/a b.txt#0"),
        ),
        (
            "M02",
            s("ConvertFromFileMakerPath ( \"filewin:/C:/Dir/a b.txt\" ; URLPath )"),
            s("file:///C:/Dir/a%20b.txt#0"),
        ),
        (
            "M03",
            s("WinPath & \"/\" & PosixPath & \"/\" & URLPath"),
            s("2/1/3#0"),
        ),
        ("M04", s("GetBaseTableName ( C::t )"), s("fnd#0")),
        (
            "M05",
            s("GetRecordIDsFromFoundSet ( 3 )"),
            s("1-33|52-68#0"),
        ),
        (
            "M06",
            s("GetRecordIDsFromFoundSet ( 2 )"),
            format!("[{}]#0", ids().collect::<Vec<_>>().join(",")),
        ),
        (
            "M07",
            s("GetLayoutObjectAttribute ( \"fn\" ; \"bounds\" )"),
            s("408 435 608 457 0#0"),
        ),
        (
            "M08",
            s("GetLayoutObjectAttribute ( \"fn\" ; \"zz\" )"),
            s("#0"),
        ),
        ("M09", s("GetLayoutObjectOwnerInfo ( \"po\" )"), s(owner)),
        // ---------------------------------------------------- CAL-21 §2
        (
            "T01",
            s("ConvertToFileMakerPath ( \"/Users/x/a b.txt\" ; PosixPath )"),
            s("file:/C:/Users/x/a b.txt#0"),
        ),
        (
            "T02",
            s("ConvertToFileMakerPath ( \"file:///C:/Dir/a%20b.txt\" ; URLPath )"),
            s("file:/C:/Dir/a b.txt#0"),
        ),
        (
            "T03",
            s("ConvertToFileMakerPath ( \"a b.txt\" ; WinPath )"),
            s("file:a b.txt#0"),
        ),
        // `\\` is one backslash in a literal: the value is `\\srv\sh\a.txt`.
        (
            "T04",
            s(r#"ConvertToFileMakerPath ( "\\\\srv\sh\a.txt" ; WinPath )"#),
            s("file:/srv/sh/a.txt#0"),
        ),
        ("T05", s("ConvertToFileMakerPath ( \"x\" ; 99 )"), s("?#0")),
        (
            "T06",
            s("ConvertFromFileMakerPath ( \"filewin:/C:/Dir/a b.txt\" ; WinPath )"),
            s("C:\\Dir\\a b.txt#0"),
        ),
        (
            "T07",
            s("ConvertFromFileMakerPath ( \"filewin:/C:/Dir/a b.txt\" ; PosixPath )"),
            s("?#5"),
        ),
        (
            "T08",
            s("ConvertFromFileMakerPath ( \"file:a b.txt\" ; WinPath )"),
            s("a b.txt#0"),
        ),
        (
            "T09",
            s("ConvertFromFileMakerPath ( \"filemac:/Vol/d/a.txt\" ; WinPath )"),
            s("?#0"),
        ),
        (
            "T10",
            s("ConvertFromFileMakerPath ( \"zz\" ; WinPath )"),
            s("zz#0"),
        ),
        ("T11", s("GetFieldName ( fnd::t )"), s("fnd::t#0")),
        ("T12", s("GetFieldName ( C::t )"), s("C::t#0")),
        // v1.1.2 §2.2 (V21): accepted outside the field calculation
        // dialog, 102 when evaluated.
        ("T13", s("GetFieldName ( \"fnd::t\" )"), s("?#102")),
        ("T14", s("GetFieldName ( $x )"), s("?#102")),
        (
            "T15",
            s("GetFieldName ( Evaluate ( \"fnd::t\" ) )"),
            s("fnd::t#0"),
        ),
        (
            "T16",
            s("GetRecordIDsFromFoundSet ( 0 )"),
            format!("{}#0", ids().collect::<Vec<_>>().join("|")),
        ),
        (
            "T17",
            s("GetRecordIDsFromFoundSet ( 1 )"),
            format!(
                "[{}]#0",
                ids()
                    .map(|i| format!("\"{i}\""))
                    .collect::<Vec<_>>()
                    .join(",")
            ),
        ),
        (
            "T18",
            s("GetRecordIDsFromFoundSet ( 4 )"),
            s("[\"1-33\",\"52-68\"]#0"),
        ),
        ("T19", s("GetRecordIDsFromFoundSet ( 5 )"), s("?#0")),
        ("T20", s("GetRecordIDsFromFoundSet ( 9 )"), s("?#0")),
        (
            "T21",
            s(
                "GetLayoutObjectAttribute ( \"fn\" ; \"objectType\" ) & \"/\" & GetLayoutObjectAttribute ( \"po\" ; \"objectType\" )",
            ),
            s("field/portal#0"),
        ),
        (
            "T22",
            s(
                "GetLayoutObjectAttribute ( \"fn\" ; \"source\" ) & \"/\" & GetLayoutObjectAttribute ( \"pt\" ; \"source\" )",
            ),
            s("fnd::n/C::t#0"),
        ),
        (
            "T23",
            s(
                "GetLayoutObjectAttribute ( \"fn\" ; \"content\" ) & \"/\" & GetLayoutObjectAttribute ( \"pt\" ; \"content\" )",
            ),
            s("/123abc#0"),
        ),
        (
            "T24",
            s(
                "List ( GetLayoutObjectAttribute ( \"fn\" ; \"left\" ) ; GetLayoutObjectAttribute ( \"fn\" ; \"top\" ) ; GetLayoutObjectAttribute ( \"fn\" ; \"width\" ) ; GetLayoutObjectAttribute ( \"fn\" ; \"height\" ) ; GetLayoutObjectAttribute ( \"fn\" ; \"rotation\" ) ; GetLayoutObjectAttribute ( \"fn\" ; \"startPoint\" ) ; GetLayoutObjectAttribute ( \"fn\" ; \"endPoint\" ) )",
            ),
            s("408|435|200|22|0|408 435|608 457#0"),
        ),
        (
            "T25",
            s(
                "GetLayoutObjectAttribute ( \"fn\" ; \"isFrontTabPanel\" ) & GetLayoutObjectAttribute ( \"fn\" ; \"isActive\" ) & GetLayoutObjectAttribute ( \"fn\" ; \"isObjectHidden\" )",
            ),
            s("000#0"),
        ),
        (
            "T26",
            s(
                "GetLayoutObjectAttribute ( \"fn\" ; \"enclosingObject\" ) & GetLayoutObjectAttribute ( \"pt\" ; \"enclosingObject\" ) & GetLayoutObjectAttribute ( \"fn\" ; \"containedObjects\" ) & GetLayoutObjectAttribute ( \"po\" ; \"containedObjects\" ) & GetLayoutObjectAttribute ( \"fn\" ; \"name\" )",
            ),
            s("#0"),
        ),
        (
            "T27",
            s("GetLayoutObjectAttribute ( \"zz\" ; \"bounds\" )"),
            s("#0"),
        ),
        (
            "T28",
            s("GetLayoutObjectAttribute ( \"fn\" ; \"bounds\" ; 1 ; 1 )"),
            s("408 435 608 457 0#0"),
        ),
        ("T29", s("LayoutObjectUUID"), s("?#0")),
        (
            "T30",
            s("GetLayoutObjectOwnerInfo ( Get ( UUID ) )"),
            s(owner),
        ),
        (
            "T31",
            s("GetAddonInfo ( \"zz\" )"),
            s("{|\t\"APIVers\" : 2|}#0"),
        ),
        ("T32", s("GetAddonInfo ( \"\" )"), s("?#0")),
        ("T33", s("ListPersistentDataIDs ( \"zz\" )"), s("#0")),
        ("T34", s("GetPersistentData ( \"zz\" ; \"\" )"), s("?#0")),
    ]
}

/// CAL-19 v1.1 §2.7 and CAL-21 v1.1 §2.1 (« With EvaluationError »).
fn v11() -> Vec<(&'static str, String, String)> {
    let s = String::from;
    let mut v = vec![
        // ---------------------------------------------- CAL-19 v1.1 §2.7
        ("U01", s("HexDecode ( \"4865 6C\" )"), s("Hel#0")),
        ("U02", s("HexDecode ( \"414\" & ¶ & \"2\" )"), s("AB#0")),
        ("U03", s("HexDecode ( \"486\" )"), s("?#17")),
        ("U04", s("HexDecode ( \"zz\" )"), s("?#17")),
        (
            "U05",
            s("Base64Decode ( \"SGVsbG8=SGVsbG8=\" )"),
            s("Hello#0"),
        ),
        ("U06", s("Base64Decode ( \"SGVsbA=\" )"), s("Hell#0")),
        ("U07", s("Base64Decode ( \"SGVsbG8\" )"), s("?#17")),
        ("U08", s("Base64Decode ( \"SGVsbA\" )"), s("?#17")),
        ("U09", s("Base64Decode ( \"SGV-bA__\" )"), s("?#17")),
        (
            "U10",
            s("Base64EncodeRFC ( 4880 ; \"abc\" )"),
            s("YWJj|/LF/=uhx7|/LF/#0"),
        ),
        (
            "U11",
            s("HexEncode ( TextEncode ( \"é\" ; \"iso-8859-1\" ; 1 ) )"),
            s("E9#0"),
        ),
        (
            "U12",
            s("TextDecode ( HexDecode ( \"E9\" ) ; \"iso-8859-1\" )"),
            s("ï¿½#0"),
        ),
        (
            "U13",
            s("TextDecode ( HexDecode ( \"610D0A62\" ) ; \"utf-8\" )"),
            s("a|b#0"),
        ),
        (
            "U14",
            s("TextDecode ( HexDecode ( \"610A62\" ) ; \"utf-8\" )"),
            s("a|b#0"),
        ),
        (
            "U15",
            s("TextDecode ( HexDecode ( \"61\" ) ; \"bogus\" )"),
            s("?#4"),
        ),
        (
            "U16",
            s("HexEncode ( TextEncode ( \"a\" ; \"bogus\" ; 1 ) )"),
            s("3F#4"),
        ),
        (
            "U17",
            s("HexEncode ( TextEncode ( \"a€\" ; \"ascii\" ; 1 ) )"),
            s("3F#4"),
        ),
        (
            "U18",
            s("HexEncode ( TextEncode ( \"a\" ; \"utf-16\" ; 1 ) )"),
            s("3F#4"),
        ),
        (
            "U19",
            s("HexEncode ( TextEncode ( \"a\" ; \"utf-16le\" ; 1 ) )"),
            s("3F#4"),
        ),
        ("U20", s("CryptDigest ( \"abc\" ; \"MD4\" )"), s("?#4")),
        ("U21", s("CryptDigest ( \"abc\" ; \"SHA3\" )"), s("?#4")),
        ("U22", s("CryptDigest ( \"abc\" ; \"sha-256\" )"), s("?#4")),
        (
            "U23",
            s("HexEncode ( TextEncode ( \"aé€\" ; \"Windows-1252\" ; 1 ) )"),
            s("61E980#0"),
        ),
        // ---------------------------------------------- CAL-21 v1.1 §2.1
        (
            "W01",
            s("ConvertFromFileMakerPath ( \"filemac:/Macintosh HD/a.txt\" ; PosixPath )"),
            s("/Volumes/Macintosh HD/a.txt#0"),
        ),
        (
            "W02",
            s("ConvertFromFileMakerPath ( \"filewin:/C:/Users/x/a.txt\" ; PosixPath )"),
            s("?#5"),
        ),
        (
            "W03",
            s("ConvertToFileMakerPath ( \"/Users/x/a.txt\" ; PosixPath )"),
            s("file:/C:/Users/x/a.txt#0"),
        ),
    ];
    // The nine accepted names: `aé€` encoded, and `aé` there and back.
    let accepted = [
        ("utf-8", "61C3A9E282AC", "aé"),
        ("iso-8859-1", "61E920", "aé"),
        ("windows-1252", "61E980", "aé"),
        ("windows-1251", "612088", "a "),
        ("macintosh", "618EDB", "aé"),
        ("shift_jis", "612020", "a "),
        ("gb18030", "61A8A6A2E3", "aé"),
        ("big5", "6120A3E1", "a "),
        ("euc-kr", "6120A2E6", "a "),
    ];
    for (name, hex, back) in accepted {
        v.push((
            "UNAME",
            format!("HexEncode ( TextEncode ( \"aé€\" ; \"{name}\" ; 1 ) )"),
            format!("{hex}#0"),
        ));
        v.push((
            "UBACK",
            format!("TextDecode ( TextEncode ( \"aé\" ; \"{name}\" ; 1 ) ; \"{name}\" )"),
            format!("{back}#0"),
        ));
    }
    let refused = [
        "utf8",
        "utf-16",
        "utf-16le",
        "utf-16be",
        "utf16",
        "utf-32",
        "utf-32le",
        "ucs-2",
        "unicode",
        "utf-7",
        "utf-8-bom",
        "ascii",
        "us-ascii",
        "latin1",
        "cp1252",
        "cp1251",
        "mac-roman",
        "x-mac-roman",
        "sjis",
        "Shift-JIS",
        "windows-31j",
        "cp932",
        "ks_c_5601-1987",
        "iso-8859-2",
        "iso-8859-5",
        "iso-8859-7",
        "iso-8859-9",
        "iso-8859-15",
        "windows-874",
        "windows-1250",
        "windows-1253",
        "windows-1254",
        "windows-1255",
        "windows-1256",
        "windows-1257",
        "windows-1258",
        "euc-jp",
        "iso-2022-jp",
        "gb2312",
        "gbk",
        "euc-cn",
        "x-mac-japanese",
        "koi8-r",
        "ibm437",
        "cp437",
        "ibm850",
    ];
    for name in refused {
        v.push((
            "UREF",
            format!("TextEncode ( \"aé€\" ; \"{name}\" ; 1 )"),
            s("?#4"),
        ));
    }
    v
}

#[test]
fn cal19_21() {
    let (mut pass, mut fail) = (0, vec![]);
    let all: Vec<_> = vectors().into_iter().chain(v11()).collect();
    for (id, src, want) in &all {
        let got = run(src);
        if got == *want {
            pass += 1;
        } else {
            fail.push(format!("{id}: {src}\n  got  {got:?}\n  want {want:?}"));
        }
    }
    println!("CAL-19/21: {pass}/{} vectors pass", all.len());
    let n11 = v11().len();
    let f11 = fail.iter().filter(|f| f.starts_with(['U', 'W'])).count();
    println!("  of which v1.1 §2.7/§2.1: {}/{n11} pass", n11 - f11);
    for f in &fail {
        println!("{f}");
    }
    assert!(fail.is_empty());
}
