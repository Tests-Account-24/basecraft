//! IO-02 v1.1 §2.5 (*Sauvegarder en Excel*, step 143) and §2.6 (`.xlsx`
//! import), vectors X13–X18, on a synthetic `xl` file: table `x3` (`t n d
//! h ts id`, 77 records) and table `C` (`k t`), related by `id = k`;
//! layout `P` on `x3` with 11 field objects: `n`, `C::t`, `t` × 7, a portal
//! of 5 rows on `C` holding `C::t`, `t`. Record 2 has 10 related records,
//! records 3–27 two each, so the browsed export has 1 + 77 + 4 + 25 = 107
//! rows. Imports go through the crate's own inflater and ZIP reader; the
//! round trip exports with the writer and reads back. Run with
//! `--nocapture` for the summary.
#![allow(clippy::panic)]

mod common;

use std::path::{Path, PathBuf};

use cal01::Value;
use common::Tally;
use fmstore::fields::{DataType, NewField, create_field};
use fmstore::header::Header;
use fmstore::layouts::{Bounds, DISPLAY_EDIT, NewKind, Place, add_object, create_layout};
use fmstore::layouts::{field_record, portal_record};
use fmstore::occurrences::{SourcePath, read_occurrences};
use fmstore::record::Record;
use fmstore::records::{FieldInfo, create_record, record_ids, record_path};
use fmstore::relations::{Criterion, Op, RelDef, create_relationship};
use fmstore::runtime::{Calc, MemFs, Now, Runtime, UNKNOWN_FILE_TYPE};
use fmstore::scripts::{
    self, FieldRef, GoTo, SAVE_RECORDS_AS_EXCEL, ScriptDef, Step, create_script, go_to_record,
    read_scripts, set_error_capture,
};
use fmstore::tables::{Author, create_table};
use fmstore::textio::{
    AUTO_ENTER, BY_NAME, Charset, ExcelOptions, ExportOptions, Format, ImportOptions, Transfer,
    XlsxSource, import_records_step, save_excel_of, save_excel_step, transfer_of,
};
use fmstore::tree::build_items;
use fmstore::update::Layout;
use fmstore::xlsx::{
    CONVERT_ALERT, Workbook, XCell, XlsxMeta, crc32, deflate, export_xlsx, import_text, inflate,
    open_source, read_xlsx, source_names, unzip, zip,
};

const WHO: Author<'static> = Author {
    user: "user1ab",
    account: "Admin",
};
const T: u32 = 129;
const C: u32 = 130;
const DATA: [u32; 6] = [6, 7, 8, 9, 10, 11];

fn ok<T, E: std::fmt::Debug>(r: Result<T, E>) -> T {
    match r {
        Ok(v) => v,
        Err(e) => panic!("unexpected error: {e:?}"),
    }
}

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

fn calc(s: &str) -> Option<scripts::Calc> {
    Some(scripts::Calc {
        source: s.as_bytes().to_vec(),
        exec: vec![0x01],
    })
}

/// IO-02's 77 records (`t n d h ts id`), record k having `id` = k.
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

/// The related values of record `k` (`C::t`).
fn related(k: usize) -> Vec<String> {
    match k {
        2 => (1..=10).map(|j| format!("c2_{j}")).collect(),
        3..=27 => (1..=2).map(|j| format!("c{k}_{j}")).collect(),
        _ => vec![],
    }
}

fn occ_of(f: &[u8], table: u32) -> u32 {
    ok(read_occurrences(f))
        .into_iter()
        .find(|(_, o)| o.def.as_ref().is_some_and(|d| d.table == table))
        .map(|(id, _)| id)
        .unwrap_or_else(|| panic!("no occurrence"))
}

fn b(top: f64, left: f64) -> Bounds {
    Bounds {
        top,
        left,
        bottom: top + 20.0,
        right: left + 100.0,
    }
}

/// The file `xl` with table `C`, the relationship and layout `P`:
/// (file, x3's occurrence, C's occurrence, P).
fn db() -> (Vec<u8>, u32, u32, u32) {
    let l = Layout::default();
    let mut f = ok(build_items(Header::new(0x1000), &[], l));
    ok(create_table(&mut f, "x3", WHO, l));
    ok(create_table(&mut f, "C", WHO, l));
    let types = [
        DataType::Text,
        DataType::Number,
        DataType::Date,
        DataType::Time,
        DataType::Timestamp,
        DataType::Number,
    ];
    for (n, ty) in ["t", "n", "d", "h", "ts", "id"].iter().zip(types) {
        ok(create_field(&mut f, T, n, &NewField::standard(ty), WHO, l));
    }
    ok(create_field(
        &mut f,
        C,
        "k",
        &NewField::standard(DataType::Number),
        WHO,
        l,
    ));
    ok(create_field(
        &mut f,
        C,
        "t",
        &NewField::standard(DataType::Text),
        WHO,
        l,
    ));
    let info = ok(FieldInfo::from_catalog(&f, T));
    for row in records() {
        let mut r = Record::default();
        for (fid, v) in DATA.iter().zip(row) {
            if !v.is_empty() {
                r.fields.entry(*fid as u16).or_default().insert(1, v);
            }
        }
        ok(create_record(&mut f, T, &r, &info, l));
    }
    let info = ok(FieldInfo::from_catalog(&f, C));
    for k in 1..=77 {
        for v in related(k) {
            let mut r = Record::default();
            r.fields.entry(6).or_default().insert(1, k.to_string());
            r.fields.entry(7).or_default().insert(1, v);
            ok(create_record(&mut f, C, &r, &info, l));
        }
    }
    let (x, c) = (occ_of(&f, T), occ_of(&f, C));
    let crit = Criterion {
        op: Op::Eq,
        field1: 11,
        field2: 6,
    };
    ok(create_relationship(
        &mut f,
        &RelDef::new(x, c, vec![crit]),
        WHO,
        l,
    ));
    let p = ok(create_layout(
        &mut f,
        "P",
        x,
        NewKind::Form,
        true,
        None,
        WHO,
        l,
    ));
    let fr = |occurrence, field| FieldRef { occurrence, field };
    let add = |f: &mut Vec<u8>, rec, place| ok(add_object(f, p, rec, place, WHO, l));
    let fld = |top: f64, r: FieldRef| field_record(b(top, 10.0), r, DISPLAY_EDIT, None);
    add(&mut f, fld(120.0, fr(x, 7)), Place::Auto);
    add(&mut f, fld(150.0, fr(c, 7)), Place::Auto);
    for i in 0..7 {
        add(
            &mut f,
            fld(180.0 + 25.0 * f64::from(i), fr(x, 6)),
            Place::Auto,
        );
    }
    let portal = portal_record(
        Bounds {
            top: 360.0,
            left: 10.0,
            bottom: 470.0,
            right: 300.0,
        },
        c,
        1,
        5.0,
        0,
    );
    let pid = add(&mut f, portal, Place::Auto);
    add(&mut f, fld(362.0, fr(c, 7)), Place::Portal(pid));
    add(&mut f, fld(500.0, fr(x, 6)), Place::Auto);
    (f, x, c, p)
}

/// A runtime on `f` at `/db/xl.fmp12`, one script per step list (after
/// Set Error Capture), its clock at 2026-12-01 10:53:05 UTC.
fn runtime(f: &[u8], scripts: Vec<Vec<Step>>) -> (Runtime, Vec<u32>) {
    let mut f = f.to_vec();
    let mut ids = vec![];
    for (i, s) in scripts.into_iter().enumerate() {
        let mut steps = vec![set_error_capture(true)];
        steps.extend(s);
        let def = ScriptDef {
            name: format!("s{i}"),
            in_menu: true,
            full_access: false,
            steps,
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

fn when() -> (i64, u32) {
    (cal15::cal::serial(2026, 12, 1), 10 * 3600 + 53 * 60 + 5)
}

/// A cell's text (number or string).
fn txt(c: &Option<XCell>) -> &str {
    match c {
        Some(XCell::Text(s) | XCell::Num(s)) => s,
        None => "",
    }
}

fn row_texts(wb: &Workbook, r: usize) -> Vec<String> {
    wb.rows
        .get(r)
        .map(|v| v.iter().map(|c| txt(c).to_string()).collect())
        .unwrap_or_default()
}

fn part(z: &[u8], name: &str) -> String {
    let e = unzip(z).unwrap_or_default();
    e.into_iter()
        .find(|e| e.0 == name)
        .map(|e| String::from_utf8_lossy(&e.1).into_owned())
        .unwrap_or_default()
}

fn hex(b: &[u8]) -> String {
    b.iter().map(|x| format!("{x:02X}")).collect()
}

fn ctx() -> cal15::Ctx {
    cal15::Ctx {
        locale: cal15::Locale::FrFr,
        current_year: 2026,
    }
}

#[test]
fn io02v11_inflate_and_unzip() {
    let mut t = Tally::default();
    // A zlib-made dynamic-Huffman stream (600 bytes, CRC 3ABF74A5).
    let dynamic = "1551090ac0200cfb4a1f20fd53c180c268c1c6ff2f8ecd6dade6689213c04200f7d37aa165eae1fe8824b8d40fbf69b63218486fdbc0c7a67f4076bb0135f469fb34ac09476cc69c0eda2cdefafa84b01801676df05bc2b6a90b638208235a4c9416c461f512a2db18a95ad7d0962541a8c58e969019f47ec4c5b67e0e62a83530543d1cbc8d69c2a6888da3f516fe95858a1d59f2d7f6a96a4f199f013dc10264c89265234a473fe124e222a46551258dc819bcb3358694e436c3e9fd86872af0799e74c915a316dda2156e7fc5375dd59919dbe4f4f5c11186eb3323a474b65ca3ae96b3634ba2d4c87ba702d006f4818c3f3628c1096181279d9bb88f012fb9632fbbc70b6d97ef08739d540060972218503b7c6f9303a6feb7c1ea2828899459ac707f09b9cda4724ce594fd2abb16e6c1baf51c28f0bac9753175f607";
    let bytes: Vec<u8> = (0..dynamic.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(&dynamic[i..i + 2], 16).unwrap_or(0))
        .collect();
    let out = inflate(&bytes).unwrap_or_default();
    t.check(
        "inflate: dynamic Huffman block (zlib)",
        out.len() == 600 && crc32(&out) == 0x3ABF_74A5 && out.starts_with(b"ntdeeeheaeeu"),
        || format!("{} {:08X}", out.len(), crc32(&out)),
    );
    // A stored block: 01, LEN 000C, NLEN, « hello stored ».
    let stored = [
        0x01, 0x0C, 0x00, 0xF3, 0xFF, b'h', b'e', b'l', b'l', b'o', b' ', b's', b't', b'o', b'r',
        b'e', b'd',
    ];
    t.check(
        "inflate: stored block",
        inflate(&stored).as_deref() == Some(&b"hello stored"[..]),
        String::new,
    );
    t.check(
        "inflate: fixed block of the writer, empty",
        inflate(&deflate(b"")).as_deref() == Some(&b""[..]),
        String::new,
    );
    let mut all_ok = true;
    let mut seed = 12345u32;
    for n in [1usize, 3, 100, 258, 259, 1000, 40_000, 70_000] {
        let data: Vec<u8> = (0..n)
            .map(|i| {
                seed = seed.wrapping_mul(1_103_515_245).wrapping_add(12345);
                if i % 3 == 0 {
                    (seed >> 16) as u8
                } else {
                    b"abcab"[i % 5]
                }
            })
            .collect();
        all_ok &= inflate(&deflate(&data)).as_deref() == Some(&data[..]);
    }
    t.check(
        "inflate(deflate(x)) = x, assorted inputs",
        all_ok,
        String::new,
    );
    t.check(
        "inflate: malformed (BTYPE 11) is refused",
        inflate(&[0x07]).is_none(),
        String::new,
    );
    let z = zip(
        &[("a.txt", b"one".to_vec()), ("b/c.xml", vec![b'x'; 5000])],
        (0, 0),
    );
    let e = unzip(&z).unwrap_or_default();
    t.check(
        "unzip(zip(entries)) = entries, by the central directory",
        e.len() == 2 && e[0] == ("a.txt".into(), b"one".to_vec()) && e[1].1 == vec![b'x'; 5000],
        || format!("{e:?}"),
    );
    let mut bad = z.clone();
    let at = bad.windows(3).position(|w| w == b"a.t").unwrap_or(0) + 5;
    bad[at] ^= 0xFF;
    t.check(
        "unzip: a CRC mismatch is refused",
        unzip(&bad).is_none() && unzip(b"not a zip").is_none(),
        String::new,
    );
    t.report("IO-02 v1.1 inflate/unzip");
}

#[test]
fn io02v11_vectors() {
    let mut t = Tally::default();
    let loc = fmlocale::fr_fr();
    let (f, x, c, p) = db();

    // -------------------------------------------------- §2.5 storage (X14)
    let path = vec![SourcePath::file("out.xlsx")];
    let all = ExcelOptions {
        names_row: true,
        sheet: calc("Fe1"),
        title: calc("Ti1"),
        subject: calc("Ob1"),
        author: calc("Au1"),
    };
    let browsed = save_excel_step(path.clone(), false, &ExcelOptions::default());
    let current = save_excel_step(path.clone(), true, &all);
    let k03 = |s: &Step, i: u16| s.parts.get(&i).and_then(|p| p.k03.clone());
    t.check(
        "X14 key 03 of 0001 = 0001 browsed / 0002 current",
        k03(&browsed, 1) == Some(vec![0, 1]) && k03(&current, 1) == Some(vec![0, 2]),
        || format!("{:?} {:?}", k03(&browsed, 1), k03(&current, 1)),
    );
    let off = ExcelOptions {
        names_row: false,
        ..ExcelOptions::default()
    };
    let no_names = save_excel_step(path.clone(), false, &off);
    t.check(
        "§2.5 0000 key 03: 00 names row, 01 none; key 82 the paths",
        k03(&browsed, 0) == Some(vec![0])
            && k03(&no_names, 0) == Some(vec![1])
            && browsed.parts.get(&0).and_then(|p| p.paths.clone()) == Some(path.clone()),
        String::new,
    );
    let calc_of = |s: &Step, i: u16| s.parts.get(&i).and_then(|p| p.calc.clone());
    t.check(
        "§2.5 0000 key 05 sheet; 🔸 title, subject, author in 0002–0004",
        calc_of(&current, 0) == calc("Fe1")
            && calc_of(&current, 2) == calc("Ti1")
            && calc_of(&current, 3) == calc("Ob1")
            && calc_of(&current, 4) == calc("Au1")
            && current.code == SAVE_RECORDS_AS_EXCEL
            && SAVE_RECORDS_AS_EXCEL == 143,
        String::new,
    );
    let mut sf = f.clone();
    let def = ScriptDef {
        name: "st".into(),
        in_menu: true,
        full_access: false,
        steps: vec![browsed.clone(), current.clone(), no_names.clone()],
    };
    let sid = ok(create_script(&mut sf, &def, None, WHO, Layout::default()));
    let back = ok(read_scripts(&sf))
        .remove(&sid)
        .map(|e| e.steps)
        .unwrap_or_default();
    t.check(
        "§2.5 stored step 143 round-trips, options read back",
        back.len() == 3
            && back[0].code == 143
            && save_excel_of(&back[0]) == (false, ExcelOptions::default())
            && save_excel_of(&back[1]) == (true, all.clone())
            && save_excel_of(&back[2]) == (false, off.clone()),
        || format!("{back:?}"),
    );

    // -------------------------------------------------- §2.5 run (X13)
    let (mut rt, s) = runtime(
        &f,
        vec![
            vec![browsed.clone()],
            vec![go_to_record(GoTo::Next {
                exit_after_last: false,
            })],
            vec![current.clone()],
            vec![save_excel_step(
                vec![SourcePath::file("off.xlsx")],
                false,
                &off,
            )],
        ],
    );
    ok(rt.enter_layout(p));
    ok(rt.run(s[0], Value::empty(), &mut Lit));
    let e0 = rt.last_error();
    let z_all = rt.fs.read(Path::new("/db/out.xlsx")).unwrap_or_default();
    ok(rt.run(s[3], Value::empty(), &mut Lit));
    let z_off = rt.fs.read(Path::new("/db/off.xlsx")).unwrap_or_default();
    ok(rt.run(s[1], Value::empty(), &mut Lit));
    ok(rt.run(s[2], Value::empty(), &mut Lit));
    let e2 = rt.last_error();
    let z_cur = rt.fs.read(Path::new("/db/out.xlsx")).unwrap_or_default();
    let wb_all = read_xlsx(&z_all).unwrap_or_default();
    let wb_off = read_xlsx(&z_off).unwrap_or_default();
    let wb_cur = read_xlsx(&z_cur).unwrap_or_default();

    // v1.3 §2.5.1 on this fixture's positions: n 120, C::t 150, t at
    // 180–330, the portal's C::t at 362, the last t at 500, all by top
    // (v1.5 §2.5.2).
    let head = ["n", "C::t", "t", "t", "t", "t", "t", "t", "t", "C::t", "t"];
    t.check(
        "X13 current record: 6 rows; header n, C::t, t…, error 0",
        e2 == 0 && wb_cur.rows.len() == 6 && row_texts(&wb_cur, 0) == head,
        || format!("{e2} {:?}", wb_cur.rows),
    );
    let r2 = row_texts(&wb_cur, 1);
    let mut want = vec!["1".to_string(), "c2_1".into()];
    want.extend(std::iter::repeat_n("Jean Dupont".to_string(), 8));
    want.insert(9, "c2_1".to_string());
    t.check(
        "§2.5 related field outside the portal = first related value; duplicates repeat",
        r2 == want,
        || format!("{r2:?}"),
    );
    let extra: Vec<Vec<String>> = (2..6).map(|r| row_texts(&wb_cur, r)).collect();
    let portal_only = extra.iter().enumerate().all(|(i, r)| {
        let cells: Vec<(usize, &String)> =
            r.iter().enumerate().filter(|c| !c.1.is_empty()).collect();
        cells == [(9, &format!("c2_{}", i + 2))]
    });
    t.check(
        "§2.5 portal rows 2–5 on extra rows, only the portal column (J) has cells; 5 shown of 10",
        portal_only,
        || format!("{extra:?}"),
    );
    t.check(
        "§2.5 browsed records, name row: 107 rows (1 + 77 + 29 portal rows), error 0",
        e0 == 0 && wb_all.rows.len() == 107,
        || format!("{e0} {}", wb_all.rows.len()),
    );
    t.check(
        "§2.5 browsed records, no name row: 106 rows",
        wb_off.rows.len() == 106 && row_texts(&wb_off, 0).iter().all(String::is_empty),
        || format!("{}", wb_off.rows.len()),
    );
    t.check(
        "§2.5 options: sheet Fe1, title Ti1, subject Ob1, author Au1",
        wb_cur.sheet == "Fe1"
            && part(&z_cur, "docProps/core.xml").contains(
                "<dc:creator>Au1</dc:creator><dc:title>Ti1</dc:title><dc:subject>Ob1</dc:subject>",
            )
            && wb_all.sheet == "Sheet1",
        || part(&z_cur, "docProps/core.xml"),
    );
    let st = part(&z_cur, "xl/styles.xml");
    let fmts = st.matches("<numFmt ").count();
    let ids: Vec<String> = (169..=178).map(|i| format!("numFmtId=\"{i}\"")).collect();
    t.check(
        "§2.5 every text column its own @ format from 169: count=\"15\" for 13 entries; 17 cellXfs",
        st.contains("<numFmts count=\"15\">")
            && fmts == 13
            && ids
                .iter()
                .all(|i| st.contains(&format!("<numFmt formatCode=\"@\" {i}/>")))
            && !st.contains("numFmtId=\"168\"/>")
            && st.contains("<cellXfs count=\"17\">"),
        || st.clone(),
    );
    let sheet = part(&z_cur, "xl/worksheets/sheet1.xml");
    t.check(
        "§2.5 extra portal row: <row r=\"3\"> holds only J3 (style 15)",
        sheet.contains("<row r=\"3\"><c r=\"J3\" t=\"s\" s=\"15\">"),
        || sheet.clone(),
    );
    t.check(
        "§2.5.1 column order by position (n, C::t, t ×7, the portal's C::t, t)",
        row_texts(&wb_all, 0) == head,
        || format!("{:?}", row_texts(&wb_all, 0)),
    );

    // -------------------------------------------------- §2.6 import
    let o = ExportOptions {
        format: Format::Excel,
        charset: Charset::Windows,
        occurrence: x,
        fields: DATA.to_vec(),
        layout_formats: false,
    };
    let all_ids = ok(record_ids(&f, T));
    let meta = XlsxMeta {
        names_row: true,
        sheet: "Fe1".into(),
        title: "Ti1".into(),
        subject: "Ob1".into(),
        author: "Au1".into(),
        utc: when(),
    };
    let x01 = ok(export_xlsx(&f, T, &all_ids, &o, loc, &meta));
    let wb = read_xlsx(&x01).unwrap_or_default();
    t.check(
        "round trip: reader sees the writer's 78 rows, sheet Fe1, names row",
        wb.rows.len() == 78
            && wb.sheet == "Fe1"
            && row_texts(&wb, 0) == ["t", "n", "d", "h", "ts", "id"]
            && row_texts(&wb, 2)
                == [
                    "Jean Dupont",
                    "1",
                    "43845",
                    ".3541666666666674784824",
                    "43845.3541666667671683561144",
                    "2",
                ],
        || format!("{:?}", &wb.rows[..3.min(wb.rows.len())]),
    );
    t.check(
        "round trip: CR, TAB, entities, spaces and accents come back",
        txt(&wb.rows[3][0]) == "l1\rl2"
            && txt(&wb.rows[12][0]) == "  espaces  "
            && txt(&wb.rows[13][0]) == "Dupont & fils"
            && txt(&wb.rows[14][0]) == "l'été"
            && txt(&wb.rows[15][0]) == "a\"b<x>"
            && txt(&wb.rows[16][0]) == "a\tb",
        || format!("{:?}", &wb.rows[3..17]),
    );
    t.check(
        "§2.6 source fields: row 1 names with Noms de rubrique, else f1…f6",
        source_names(&wb, true) == ["t", "n", "d", "h", "ts", "id"]
            && source_names(&wb, false) == ["f1", "f2", "f3", "f4", "f5", "f6"],
        String::new,
    );
    t.check(
        "X16 time cell 1.04166666666666905436 → 01:00 (whole days lost)",
        import_text(
            &XCell::Num("1.04166666666666905436".into()),
            DataType::Time,
            loc,
        ) == "01:00",
        String::new,
    );
    t.check(
        "§2.6 time cell .3541666… → 08:30",
        import_text(
            &XCell::Num(".3541666666666674784824".into()),
            DataType::Time,
            loc,
        ) == "08:30",
        String::new,
    );
    let ts = import_text(
        &XCell::Num("43845.3541666667671683561144".into()),
        DataType::Timestamp,
        loc,
    );
    let us = cal15::text::parse_timestamp(&ts, &ctx()).unwrap_or(0);
    let orig = cal15::text::parse_timestamp("15/01/2020 08:30:00", &ctx()).unwrap_or(1);
    t.check(
        "§2.6 timestamp: same value, text without seconds (🔸) 15/01/2020 08:30",
        ts == "15/01/2020 08:30" && us == orig && us / 1_000_000 == 63_714_673_800,
        || format!("{ts} {us} {orig}"),
    );
    t.check(
        "§2.6 date 43845 → 15/01/2020; number 1.5 → 1,5 (file's separator); text kept",
        import_text(&XCell::Num("43845".into()), DataType::Date, loc) == "15/01/2020"
            && import_text(&XCell::Num("1.5".into()), DataType::Number, loc) == "1,5"
            && import_text(&XCell::Text("2020-03-04".into()), DataType::Date, loc) == "2020-03-04",
        String::new,
    );

    // Storage (X17, keys 84 / 87).
    let fields: Vec<u32> = (1..=11).collect();
    let io = ImportOptions {
        options: AUTO_ENTER | BY_NAME,
        xlsx: Some(XlsxSource {
            names_row: true,
            sheet: "Fe1".into(),
            file: "src.xlsx".into(),
        }),
        ..ImportOptions::new(Format::Xlsx, Charset::Utf8, x, &DATA[..5], &fields)
    };
    let step = import_records_step(vec![SourcePath::file("src.xlsx")], &io)
        .unwrap_or_else(|| panic!("ids"));
    let k86 = step.raw.get(&0x86).cloned().unwrap_or_default();
    let mut want86 = b"XLSX".to_vec();
    want86.extend([0; 6]);
    want86.extend([0x03, 0x1C, 0x3F, 0x6B, 0x08]);
    want86.extend(b"src.xlsx".iter().map(|b| b ^ 0x5A));
    t.check(
        "X17 key 86 = XLSX, 6 × 00, 03 Fe1, 08 src.xlsx (XOR-5A)",
        k86 == want86,
        || hex(&k86),
    );
    let k84 = step.raw.get(&0x84).cloned().unwrap_or_default();
    t.check(
        "§2.6 key 84 as IO-04: method 00, options 06, character set 05; key 87 0000FFFFFFFF0153",
        k84.get(5..8) == Some(&[0, 6, 5][..])
            && step.raw.get(&0x87).map(|v| hex(v)) == Some("0000FFFFFFFF0153".into()),
        || hex(&k84),
    );
    t.check(
        "§2.6 stored import read back as Format::Xlsx",
        transfer_of(&step) == Some(Transfer::Import(io.clone())),
        || format!("{:?}", transfer_of(&step)),
    );

    // X15 through the runtime.
    let data_row = ImportOptions {
        xlsx: Some(XlsxSource {
            names_row: false,
            ..XlsxSource::default()
        }),
        ..io.clone()
    };
    let imp = |o: &ImportOptions, n: &str| {
        import_records_step(vec![SourcePath::file(n)], o).unwrap_or_else(|| panic!("ids"))
    };
    let (mut rt, s) = runtime(
        &f,
        vec![
            vec![imp(&io, "src.xlsx")],
            vec![imp(&io, "bad.xlsx")],
            vec![imp(&data_row, "src.xlsx")],
        ],
    );
    rt.fs.write(Path::new("/db/src.xlsx"), &x01);
    rt.fs.write(Path::new("/db/bad.xlsx"), b"PK not really");
    ok(rt.run(s[0], Value::empty(), &mut Lit));
    let (e, found, total) = (
        rt.last_error(),
        rt.found_ids(),
        ok(record_ids(&rt.file, T)).len(),
    );
    t.check(
        "X15 import of X01's file, names row, Ajouter: 77 added, error 0, found 77, total 154",
        e == 0 && found.len() == 77 && total == 154,
        || format!("{e} {} {total}", found.len()),
    );
    let get = |file: &[u8], id: u32| {
        let path = record_path(T, id).unwrap_or_default();
        ok(fmstore::record::read_record(file, &path))
    };
    let val = |r: &Record, fid: u16| {
        r.fields
            .get(&fid)
            .and_then(|v| v.get(&1))
            .cloned()
            .unwrap_or_default()
    };
    let new = |k: usize| get(&rt.file, found[k - 1]);
    let r2 = new(2);
    t.check(
        "§2.6 text, number, date come back equal: Jean Dupont, 1, 15/01/2020; h 08:30, ts 15/01/2020 08:30",
        val(&r2, 6) == "Jean Dupont"
            && val(&r2, 7) == "1"
            && val(&r2, 8) == "15/01/2020"
            && val(&r2, 9) == "08:30"
            && val(&r2, 10) == "15/01/2020 08:30",
        || format!("{r2:?}"),
    );
    t.check(
        "§2.6 abc (cell 0) → 0; 6.5 (cell 65) → 65; 1,5 → 1,5; 1/2/2020 → 01/02/2020",
        val(&new(4), 7) == "0"
            && val(&new(6), 7) == "65"
            && val(&new(15), 7) == "1,5"
            && val(&new(8), 8) == "01/02/2020",
        || format!("{:?} {:?}", new(4), new(8)),
    );
    t.check(
        "§2.6 25:00:00 → 01:00; 23:59:59 kept; 00:00:00 → 00:00",
        val(&new(10), 9) == "01:00" && val(&new(9), 9) == "23:59:59" && val(&new(11), 9) == "00:00",
        || format!("{:?}", new(10)),
    );
    let r1 = new(1);
    t.check(
        "§2.6 absent cells leave the fields empty; id (not imported) empty",
        DATA.iter().all(|&f| val(&r1, f as u16).is_empty()) && val(&r2, 11).is_empty(),
        || format!("{r1:?}"),
    );
    let same_text = (1..=77).all(|k| val(&new(k), 6) == val(&get(&f, k as u32), 6));
    t.check(
        "round trip: every t equal to the original",
        same_text,
        String::new,
    );
    ok(rt.run(s[1], Value::empty(), &mut Lit));
    t.check(
        "§2.6 not an .xlsx: error 800 (🔸), nothing added",
        rt.last_error() == UNKNOWN_FILE_TYPE && ok(record_ids(&rt.file, T)).len() == 154,
        || format!("{}", rt.last_error()),
    );
    ok(rt.run(s[2], Value::empty(), &mut Lit));
    let found = rt.found_ids();
    let first = get(&rt.file, found[0]);
    t.check(
        "§2.6 Données: 78 records (row 1 too), source names f1… match no field: empty",
        rt.last_error() == 0 && found.len() == 78 && !first.fields.contains_key(&6),
        || format!("{} {}", rt.last_error(), found.len()),
    );

    // Positional mapping (no BY_NAME): column j → mapping entry j.
    let pos = ImportOptions {
        options: AUTO_ENTER,
        ..io.clone()
    };
    let (mut rt, s) = runtime(&f, vec![vec![imp(&pos, "src.xlsx")]]);
    rt.fs.write(Path::new("/db/src.xlsx"), &x01);
    ok(rt.run(s[0], Value::empty(), &mut Lit));
    let found = rt.found_ids();
    t.check(
        "positional mapping: 77 records, column A → t",
        found.len() == 77 && val(&get(&rt.file, found[1]), 6) == "Jean Dupont",
        || format!("{}", found.len()),
    );

    // X18.
    t.check(
        "X18 .xlsx declared as Classeur Excel 95-2004: « Impossible de convertir le fichier au format sélectionné. »",
        open_source(&x01, true) == Err(CONVERT_ALERT)
            && CONVERT_ALERT == "Impossible de convertir le fichier au format sélectionné."
            && open_source(b"junk", false) == Err(CONVERT_ALERT)
            && open_source(&x01, false).map(|w| w.rows.len()) == Ok(78),
        String::new,
    );
    let _ = c;
    t.report("IO-02 v1.1");
}

/// A copy of `xl` with one more layout on `x3`: `fields` as (top, left,
/// (on `C`, field)) in creation order, then an optional portal on `C`
/// (bounds, the top of its `C::t`, left 20). Returns the *Sauvegarder en
/// Excel* header and the number of rows record 2 gives.
fn order_of(
    fields: &[(f64, f64, (bool, u32))],
    portal: Option<(Bounds, f64)>,
) -> (Vec<String>, usize) {
    let l = Layout::default();
    let (mut f, x, c, _) = db();
    let q = ok(create_layout(
        &mut f,
        "Q",
        x,
        NewKind::Form,
        true,
        None,
        WHO,
        l,
    ));
    let fr = |rel: bool, field| FieldRef {
        occurrence: if rel { c } else { x },
        field,
    };
    for &(top, left, (rel, field)) in fields {
        let rec = field_record(b(top, left), fr(rel, field), DISPLAY_EDIT, None);
        ok(add_object(&mut f, q, rec, Place::Auto, WHO, l));
    }
    if let Some((bounds, top)) = portal {
        let pid = ok(add_object(
            &mut f,
            q,
            portal_record(bounds, c, 1, 5.0, 0),
            Place::Auto,
            WHO,
            l,
        ));
        let rec = field_record(b(top, 20.0), fr(true, 7), DISPLAY_EDIT, None);
        ok(add_object(&mut f, q, rec, Place::Portal(pid), WHO, l));
    }
    let (mut rt, _) = runtime(&f, vec![]);
    ok(rt.enter_layout(q));
    let id = ok(record_ids(&f, T))[1];
    let (heads, rows) = ok(rt.layout_rows(&[id]));
    (heads.into_iter().map(|h| h.0).collect(), rows.len())
}

#[test]
fn io02v13_column_order() {
    let mut t = Tally::default();
    // x3: t 6, n 7, d 8, id 11; C: k 6, t 7 (`true` = on C).
    let (tf, nf, df, idf) = ((false, 6), (false, 7), (false, 8), (false, 11));
    let (ck, ct) = ((true, 6), (true, 7));
    // The analyst's `fnd` in small: t, n, d, C::k, id, C::t stacked at
    // 114, 150, 186, …, created in another order (id, C::t, d, t, C::k, n).
    let base = |id: (f64, f64), n: f64| {
        vec![
            (id.0, id.1, idf),
            (294.0, 138.0, ct),
            (186.0, 138.0, df),
            (114.0, 138.0, tf),
            (222.0, 138.0, ck),
            (n, 138.0, nf),
        ]
    };
    let s = |v: &[&str]| v.iter().map(|s| s.to_string()).collect::<Vec<_>>();
    let unchanged = s(&["t", "n", "d", "C::k", "id", "C::t"]);
    let (h, _) = order_of(&base((258.0, 138.0), 150.0), None);
    t.check(
        "v1.2 unchanged: by top, not by creation order; related fields too",
        h == unchanged,
        || format!("{h:?}"),
    );
    let mut back = base((258.0, 138.0), 150.0);
    back.rotate_right(1);
    let (h, _) = order_of(&back, None);
    t.check(
        "v1.2 n sent to the back (stored first): unchanged",
        h == unchanged,
        || format!("{h:?}"),
    );
    let (h, _) = order_of(&base((258.0, 138.0), 600.0), None);
    t.check(
        "v1.2 n moved below all (top 600): n last",
        h == s(&["t", "d", "C::k", "id", "C::t", "n"]),
        || format!("{h:?}"),
    );
    let (h, _) = order_of(&base((78.0, 138.0), 150.0), None);
    t.check(
        "v1.2 id moved above t (top 78): id first",
        h == s(&["id", "t", "n", "d", "C::k", "C::t"]),
        || format!("{h:?}"),
    );
    let (h, _) = order_of(&base((114.0, 538.0), 150.0), None);
    t.check(
        "v1.2 id at t's top 114, right of it (538 > 138): t, id",
        h == s(&["t", "id", "n", "d", "C::k", "C::t"]),
        || format!("{h:?}"),
    );
    let (h, _) = order_of(&base((114.0, 58.0), 150.0), None);
    t.check(
        "v1.2 id at t's top 114, left of it (58 < 138): id, t",
        h == s(&["id", "t", "n", "d", "C::k", "C::t"]),
        || format!("{h:?}"),
    );

    // v1.3: layout `P` in small: n, C::t outside (612), t × 8 (965–1245),
    // a portal 619–756 holding C::t.
    let mut p = vec![(100.0, 10.0, nf), (612.0, 10.0, ct)];
    p.extend((0..8).map(|i| (965.0 + 40.0 * f64::from(i), 10.0, tf)));
    let frame = |top: f64| Bounds {
        top,
        left: 10.0,
        bottom: top + 137.0,
        right: 300.0,
    };
    let mut moved = s(&["n", "C::t", "C::t"]);
    moved.extend(s(&["t"; 8]));
    let (h, rows) = order_of(&p, Some((frame(619.0), 623.0)));
    t.check(
        "v1.5 portal field in its frame: by its own top (🔸 v1.3's P: before the last t)",
        h == moved && rows == 5,
        || format!("{h:?} {rows}"),
    );
    let (h, rows) = order_of(&p, Some((frame(619.0), 700.0)));
    t.check(
        "v1.3 field moved inside the frame (623 → 700): unchanged",
        h == moved && rows == 5,
        || format!("{h:?} {rows}"),
    );
    let (h, rows) = order_of(&p, Some((frame(120.0), 623.0)));
    t.check(
        "v1.3 portal alone moved to 120, field left at 623: 3rd by its own top, still 5 portal rows",
        h == moved && rows == 5,
        || format!("{h:?} {rows}"),
    );
    t.report("IO-02 v1.3 §2.5.1");
}

/// IO-02 v1.5 X25: two portals on one relationship with a scroll bar give
/// every related record (10, showing 1 and 7), side by side; a field of
/// the layout's own table in the first is repeated on every row; columns
/// by top, then left. Without the scroll bar, v1.1's rows shown (5).
#[test]
fn io02v15_two_portals() {
    let l = Layout::default();
    let (f, x, c, _) = db();
    for (flags, count) in [(1, 10), (0, 5)] {
        let mut f = f.clone();
        let q = ok(create_layout(
            &mut f,
            "Q",
            x,
            NewKind::Form,
            true,
            None,
            WHO,
            l,
        ));
        let mut add = |rec, place| ok(add_object(&mut f, q, rec, place, WHO, l));
        let fld = |top, left, occurrence, field| {
            field_record(
                b(top, left),
                FieldRef { occurrence, field },
                DISPLAY_EDIT,
                None,
            )
        };
        let portal = |top: f64, rows: f64| {
            let frame = Bounds {
                top,
                left: 10.0,
                bottom: top + 25.0 * rows,
                right: 400.0,
            };
            portal_record(frame, c, 1, rows, flags)
        };
        let two = add(portal(250.0, 5.0), Place::Auto);
        add(fld(255.0, 20.0, c, 7), Place::Portal(two));
        add(fld(100.0, 10.0, x, 11), Place::Auto);
        let one = add(portal(150.0, 1.0), Place::Auto);
        add(fld(155.0, 130.0, x, 6), Place::Portal(one));
        add(fld(155.0, 20.0, c, 7), Place::Portal(one));
        add(fld(400.0, 10.0, x, 7), Place::Auto);
        let (mut rt, _) = runtime(&f, vec![]);
        ok(rt.enter_layout(q));
        let ids = ok(record_ids(&f, T));
        let (heads, rows) = ok(rt.layout_rows(&ids[..2]));
        let heads: Vec<_> = heads.iter().map(|h| h.0.as_str()).collect();
        assert_eq!(heads, ["id", "C::t", "t", "C::t", "n"]);
        assert_eq!(rows[0], ["1", "", "", "", ""], "no related record");
        assert_eq!(rows[1], ["2", "c2_1", "Jean Dupont", "c2_1", "1"]);
        assert_eq!(rows.len(), 1 + count);
        for (i, r) in rows.iter().enumerate().skip(2) {
            let v = format!("c2_{i}");
            // The first portal shows one row.
            let own = [("", ""), (v.as_str(), "Jean Dupont")][flags as usize];
            assert_eq!(r[..], ["", own.0, own.1, &v, ""], "{i}");
        }
    }
}

/// A portal holding only a field of the layout's own table still gives its
/// rows, and one on the layout's own occurrence the record's.
#[test]
fn io02v15_own_field_alone_in_a_portal() {
    let l = Layout::default();
    let (f, x, c, _) = db();
    for (on, count) in [(c, 10), (x, 1)] {
        let mut f = f.clone();
        let q = ok(create_layout(
            &mut f,
            "Q",
            x,
            NewKind::Form,
            true,
            None,
            WHO,
            l,
        ));
        let frame = Bounds {
            top: 150.0,
            left: 10.0,
            bottom: 175.0,
            right: 400.0,
        };
        let portal = portal_record(frame, on, 1, 1.0, 1);
        let portal = ok(add_object(&mut f, q, portal, Place::Auto, WHO, l));
        let own = FieldRef {
            occurrence: x,
            field: 6,
        };
        let rec = field_record(b(155.0, 20.0), own, DISPLAY_EDIT, None);
        ok(add_object(&mut f, q, rec, Place::Portal(portal), WHO, l));
        let (mut rt, _) = runtime(&f, vec![]);
        ok(rt.enter_layout(q));
        let ids = ok(record_ids(&f, T));
        let (_, rows) = ok(rt.layout_rows(&ids[1..2]));
        assert_eq!(rows, vec![vec!["Jean Dupont".to_string()]; count]);
    }
}

/// SCR-12 v1.5 F15–F17 through the runtime on layout `P`: `C::t` placed
/// on the layout copies the first related record's value; the portal
/// (5 rows) gives one line per related record; with none, one line.
#[test]
fn scr12v15_record_copy() {
    let (f, _, _, p) = db();
    let next = go_to_record(GoTo::Next {
        exit_after_last: false,
    });
    let copy = fmstore::editing::copy(None, true);
    let (mut rt, s) = runtime(&f, vec![vec![copy], vec![next.clone(), next.clone(), next]]);
    ok(rt.enter_layout(p));
    ok(rt.run(s[0], Value::empty(), &mut Lit));
    // Record 1: no related record, 11 empty values on one line.
    assert_eq!(
        rt.clipboard.text().as_deref(),
        Some("\t".repeat(10).as_str())
    );
    ok(rt.run(s[1], Value::empty(), &mut Lit));
    ok(rt.run(s[0], Value::empty(), &mut Lit));
    // Record 4: `n` abc, `C::t`, `t` × 7, the portal, `t`.
    let e = |n| vec![""; n];
    let one = [vec!["abc", "c4_1"], e(7), vec!["c4_1", ""]]
        .concat()
        .join("\t");
    let two = [e(9), vec!["c4_2", ""]].concat().join("\t");
    assert_eq!(rt.clipboard.text(), Some(format!("{one}\r{two}")));
}
