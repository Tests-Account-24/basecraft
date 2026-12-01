//! IO-03 §3 (X01–X09) and IO-04 §3 (I01–I06), §2.2–2.3, through
//! [`fmstore::textio`] and the Import / Export Records steps of
//! [`fmstore::runtime`] on synthetic files (table `x3`: the five default
//! fields, then `t`, `n`, `d`, `h`, `ts`, `id`) with an in-memory file
//! system. XML is compared byte for byte, `PRODUCT` holding BaseCraft's own
//! values. Run with `--nocapture` for the summary.
#![allow(clippy::panic)]

mod common;

use std::path::{Path, PathBuf};

use cal01::Value;
use common::Tally;
use fmstore::fields::{DataType, NewField, create_field};
use fmstore::header::Header;
use fmstore::layouts::{NewKind, create_layout};
use fmstore::occurrences::{SourcePath, read_occurrences};
use fmstore::record::{Record, read_record};
use fmstore::records::{FieldInfo, create_record, record_ids, record_path, update_record};
use fmstore::runtime::{Calc, IMPORT_COUNT_MISMATCH, MemFs, Runtime};
use fmstore::scripts::{
    self, IMPORT_RECORDS, SHOW_ALL, ScriptDef, Step, create_script, encode_step, set_error_capture,
};
use fmstore::tables::{Author, create_table};
use fmstore::textio::{
    ADD_REMAINING, AUTO_ENTER, BY_NAME, Charset, ExportOptions, FmSource, Format, Grammar,
    ImportOptions, Map, Method, NO_MATCH_ALERT, PRODUCT_BUILD, Transfer, XmlMeta,
    export_records_step, export_xml, import_records_step, transfer_of,
};
use fmstore::tree::build_items;
use fmstore::update::Layout;

const WHO: Author<'static> = Author {
    user: "user1ab",
    account: "Admin",
};
const T: u32 = 129;
/// Fields `t n d h ts id`.
const DATA: [u32; 6] = [6, 7, 8, 9, 10, 11];
const TS_SRC: &str = "30/11/2026 10:24:35";

fn ok<T, E: std::fmt::Debug>(r: Result<T, E>) -> T {
    match r {
        Ok(v) => v,
        Err(e) => panic!("unexpected error: {e:?}"),
    }
}

fn h(b: &[u8]) -> String {
    b.iter()
        .map(|x| format!("{x:02X}"))
        .collect::<Vec<_>>()
        .join(" ")
}

fn hx(s: &str) -> Vec<u8> {
    let s: String = s.chars().filter(char::is_ascii_hexdigit).collect();
    (0..s.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(&s[i..i + 2], 16).unwrap_or(0))
        .collect()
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

/// A file with table `x3` and one record per row (field id, value).
fn db(rows: &[Vec<(u32, String)>]) -> (Vec<u8>, u32) {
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
    for row in rows {
        let mut r = Record::default();
        for (fid, v) in row {
            if !v.is_empty() {
                let fid = ok(u16::try_from(*fid));
                r.fields.entry(fid).or_default().insert(1, v.clone());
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

fn row(v: [&str; 6]) -> Vec<(u32, String)> {
    DATA.iter()
        .zip(v)
        .map(|(&f, v)| (f, v.to_string()))
        .collect()
}

fn value(file: &[u8], id: u32, field: u32) -> String {
    let rec = ok(read_record(file, &record_path(T, id).unwrap_or_default()));
    rec.fields
        .get(&ok(u16::try_from(field)))
        .and_then(|r| r.get(&1))
        .cloned()
        .unwrap_or_default()
}

/// A runtime on `f` at `/db/<name>` with one script per step list, each
/// after Set Error Capture.
fn runtime(f: &[u8], name: &str, scripts: Vec<Vec<Step>>) -> (Runtime, Vec<u32>) {
    let mut f = f.to_vec();
    let mut ids = vec![];
    for (i, steps) in scripts.into_iter().enumerate() {
        let def = ScriptDef {
            name: format!("s{i}"),
            in_menu: true,
            full_access: false,
            steps: [vec![set_error_capture(true)], steps].concat(),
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
    rt.path = PathBuf::from(format!("/db/{name}"));
    rt.fs = Box::new(MemFs::default());
    (rt, ids)
}

fn show_all() -> Step {
    Step {
        code: SHOW_ALL,
        enabled: true,
        ..Step::default()
    }
}

#[test]
fn io03_xml_export() {
    let mut t = Tally::default();
    let rows = [
        [
            "Jean Dupont",
            "1",
            "15/01/2020",
            "08:30:00",
            "15/01/2020 08:30:00",
            "2",
        ],
        ["Dupont & fils", "0", "", "", "", "7"],
        ["l'été", "1,5", "", "", "", "8"],
        ["a\"b", "", "", "", "", "29"],
        ["l1\rl2", "", "", "", "", "69"],
        ["a\tb", "", "", "", "", "70"],
        [" sp ", "", "", "", "", "72"],
        ["", "abc", "", "25:00:00", "", "33"],
        ["<x>", "6.5", "", "", "", "99"],
    ];
    let (mut f, occ) = db(&rows.map(row));
    let recs = ok(record_ids(&f, T));
    // Record 1 changed once: MODID 1.
    let info = ok(FieldInfo::from_catalog(&f, T));
    let r1 = ok(read_record(&f, &record_path(T, 1).unwrap_or_default()));
    ok(update_record(&mut f, T, 1, &r1, &info, Layout::default()));
    let o = |g| ExportOptions {
        format: Format::Xml(g),
        charset: Charset::Windows,
        occurrence: occ,
        fields: DATA.to_vec(),
        layout_formats: false,
    };
    let meta = XmlMeta {
        database: "x3.fmp12",
        layout: "",
    };
    let loc = fmlocale::fr_fr();
    let xml = ok(export_xml(
        &f,
        T,
        &recs,
        Grammar::Result,
        &o(Grammar::Result),
        loc,
        &meta,
    ));
    let product = format!(
        "<PRODUCT BUILD=\"{PRODUCT_BUILD}\" NAME=\"BaseCraft\" VERSION=\"{}\"/>",
        env!("CARGO_PKG_VERSION")
    );
    let cols = |id: u32, v: [&str; 6]| {
        let c: String = v
            .iter()
            .map(|v| format!("<COL><DATA>{v}</DATA></COL>"))
            .collect();
        format!(
            "<ROW MODID=\"{}\" RECORDID=\"{id}\">{c}</ROW>",
            u8::from(id == 1)
        )
    };
    let data = [
        [
            "Jean Dupont",
            "1",
            "15/01/2020",
            "08:30:00",
            "15/01/2020 08:30:00",
            "2",
        ],
        ["Dupont &amp; fils", "0", "", "", "", "7"],
        ["l&apos;été", "1,5", "", "", "", "8"],
        ["a&quot;b", "", "", "", "", "29"],
        ["l1\rl2", "", "", "", "", "69"],
        ["a\tb", "", "", "", "", "70"],
        [" sp ", "", "", "", "", "72"],
        ["", "abc", "", "25:00:00", "", "33"],
        ["&lt;x&gt;", "6.5", "", "", "", "99"],
    ];
    let body: String = data.iter().zip(1..).map(|(v, id)| cols(id, *v)).collect();
    let want = format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\" ?>\
         <FMPXMLRESULT xmlns=\"http://www.filemaker.com/fmpxmlresult\">\
         <ERRORCODE>0</ERRORCODE>{product}\
         <DATABASE DATEFORMAT=\"D/m/yyyy\" LAYOUT=\"\" NAME=\"x3.fmp12\" RECORDS=\"9\" TIMEFORMAT=\"k:mm:ss \"/>\
         <METADATA>\
         <FIELD EMPTYOK=\"YES\" MAXREPEAT=\"1\" NAME=\"t\" TYPE=\"TEXT\"/>\
         <FIELD EMPTYOK=\"YES\" MAXREPEAT=\"1\" NAME=\"n\" TYPE=\"NUMBER\"/>\
         <FIELD EMPTYOK=\"YES\" MAXREPEAT=\"1\" NAME=\"d\" TYPE=\"DATE\"/>\
         <FIELD EMPTYOK=\"YES\" MAXREPEAT=\"1\" NAME=\"h\" TYPE=\"TIME\"/>\
         <FIELD EMPTYOK=\"YES\" MAXREPEAT=\"1\" NAME=\"ts\" TYPE=\"TIMESTAMP\"/>\
         <FIELD EMPTYOK=\"YES\" MAXREPEAT=\"1\" NAME=\"id\" TYPE=\"NUMBER\"/>\
         </METADATA><RESULTSET FOUND=\"9\">{body}</RESULTSET></FMPXMLRESULT>"
    );
    t.check(
        "§2.2 FMPXMLRESULT, whole document",
        xml == want.as_bytes(),
        || String::from_utf8_lossy(&xml).into_owned(),
    );
    let s = String::from_utf8_lossy(&xml).into_owned();
    let has = |x: &[u8]| xml.windows(x.len()).any(|w| w == x);
    t.check(
        "§2.2 one line, no BOM",
        !has(b"\n") && xml.starts_with(b"<?xml"),
        String::new,
    );
    t.check(
        "§2.2 PRODUCT is BaseCraft's",
        s.contains(&product) && !s.contains("FileMaker\""),
        String::new,
    );
    t.check("X01", has(b"<DATA>Dupont &amp; fils</DATA>"), String::new);
    t.check(
        "X02",
        has("<DATA>l&apos;été</DATA>".as_bytes()) && has(b"l&apos;\xC3\xA9t\xC3\xA9"),
        String::new,
    );
    t.check("X03", has(b"<DATA>a&quot;b</DATA>"), String::new);
    t.check("X04", has(b"<DATA>l1\x0Dl2</DATA>"), String::new);
    t.check("X05", has(b"<DATA>a\x09b</DATA>"), String::new);
    t.check("X06", has(b"<DATA> sp </DATA>"), String::new);
    t.check("X07", has(b"<DATA>abc</DATA>"), String::new);
    t.check(
        "§2.2 duration 25:00:00 stays",
        has(b"<DATA>25:00:00</DATA>"),
        String::new,
    );
    t.check(
        "§2.2 < > as &lt; &gt; (🔸)",
        has(b"<DATA>&lt;x&gt;</DATA>"),
        String::new,
    );
    t.check(
        "§2.2 empty → <DATA></DATA>",
        has(b"<COL><DATA></DATA></COL>"),
        String::new,
    );
    t.check(
        "§2.2 MODID = modification count",
        has(b"<ROW MODID=\"1\" RECORDID=\"1\">") && has(b"<ROW MODID=\"0\" RECORDID=\"2\">"),
        String::new,
    );

    // X08: 2 found of 9.
    let two = ok(export_xml(
        &f,
        T,
        &recs[..2],
        Grammar::Result,
        &o(Grammar::Result),
        loc,
        &meta,
    ));
    let s2 = String::from_utf8_lossy(&two);
    t.check(
        "X08",
        s2.contains("RECORDS=\"9\"") && s2.contains("<RESULTSET FOUND=\"2\">"),
        || s2.to_string(),
    );

    // FMPDSORESULT.
    let dso = ok(export_xml(
        &f,
        T,
        &recs[..2],
        Grammar::Dso,
        &o(Grammar::Dso),
        loc,
        &meta,
    ));
    let want_dso = "<?xml version=\"1.0\" encoding=\"UTF-8\" ?>\
        <!-- Cette grammaire n'est plus utilisée et a été remplacée par FMPXMLRESULT. -->\
        <FMPDSORESULT xmlns=\"http://www.filemaker.com/fmpdsoresult\">\
        <ERRORCODE>0</ERRORCODE><DATABASE>x3.fmp12</DATABASE><LAYOUT></LAYOUT>\
        <ROW MODID=\"1\" RECORDID=\"1\"><t>Jean Dupont</t><n>1</n><d>15/01/2020</d><h>08:30:00</h><ts>15/01/2020 08:30:00</ts><id>2</id></ROW>\
        <ROW MODID=\"0\" RECORDID=\"2\"><t>Dupont &amp; fils</t><n>0</n><d></d><h></h><ts></ts><id>7</id></ROW>\
        </FMPDSORESULT>";
    t.check(
        "§2.3 FMPDSORESULT, whole document",
        dso == want_dso.as_bytes(),
        || String::from_utf8_lossy(&dso).into_owned(),
    );
    let l = ok(export_xml(
        &f,
        T,
        &recs[2..3],
        Grammar::Dso,
        &o(Grammar::Dso),
        loc,
        &meta,
    ));
    t.check(
        "§2.3 <t>l&apos;été</t>",
        String::from_utf8_lossy(&l).contains("<t>l&apos;été</t>"),
        String::new,
    );

    // Storage: key 86 (v1.1), read back.
    for (g, code) in [
        (Grammar::Result, "58 4D 4C 45 00 01 00 01 00 00"),
        (Grammar::Dso, "58 4D 4C 45 00 01 00 02 00 00"),
    ] {
        let st = export_records_step(vec![SourcePath::file("out.xml")], &o(g))
            .unwrap_or_else(|| panic!("ids"));
        let k = st.raw.get(&0x86).cloned().unwrap_or_default();
        t.check(&format!("§2.1 key 86 {g:?} (v1.1)"), k == hx(code), || {
            h(&k)
        });
        t.check(
            &format!("§2.1 {g:?} read back"),
            transfer_of(&st) == Some(Transfer::Export(o(g))),
            String::new,
        );
    }
    // v1.1: an XML import from file `in.xml`, no XSL.
    let xi = ImportOptions {
        xml_file: Some("in.xml".into()),
        ..ImportOptions::new(Format::Xml(Grammar::Result), Charset::Utf8, T, &DATA, &DATA)
    };
    let st =
        import_records_step(vec![SourcePath::file("in.xml")], &xi).unwrap_or_else(|| panic!("ids"));
    let k = st.raw.get(&0x86).cloned().unwrap_or_default();
    t.check(
        "§2.1 key 86 XML import (v1.1)",
        k == hx("58 4D 4C 20 00 01 01 06 33 34 74 22 37 36 00")
            && transfer_of(&st) == Some(Transfer::Import(xi.clone())),
        || h(&k),
    );

    // Step 36 through the runtime: NAME, LAYOUT, found set.
    let mut on = o(Grammar::Result);
    on.layout_formats = true;
    let step = |o: &ExportOptions, n: &str| {
        export_records_step(vec![SourcePath::file(n)], o).unwrap_or_else(|| panic!("ids"))
    };
    let mut lf = f.clone();
    let p = ok(create_layout(
        &mut lf,
        "P",
        occ,
        NewKind::Form,
        true,
        None,
        WHO,
        Layout::default(),
    ));
    let (mut rt, s) = runtime(
        &lf,
        "x3.fmp12",
        vec![
            vec![step(&o(Grammar::Result), "a.xml")],
            vec![step(&on, "b.xml")],
            vec![step(&o(Grammar::Dso), "c.xml")],
        ],
    );
    ok(rt.enter_layout(p));
    ok(rt.run(s[0], Value::empty(), &mut Lit));
    let a = rt.fs.read(Path::new("/db/a.xml")).unwrap_or_default();
    t.check(
        "step 36 XML = export_xml",
        rt.last_error() == 0 && a == xml,
        || format!("{} {}", rt.last_error(), String::from_utf8_lossy(&a)),
    );
    ok(rt.run(s[1], Value::empty(), &mut Lit));
    let b = String::from_utf8_lossy(&rt.fs.read(Path::new("/db/b.xml")).unwrap_or_default())
        .into_owned();
    t.check("X09", b.contains("LAYOUT=\"P\" NAME=\"x3.fmp12\""), || {
        b.clone()
    });
    t.check(
        "X09 only LAYOUT changes",
        b.replace("LAYOUT=\"P\"", "LAYOUT=\"\"").as_bytes() == xml,
        String::new,
    );
    ok(rt.run(s[2], Value::empty(), &mut Lit));
    let c = rt.fs.read(Path::new("/db/c.xml")).unwrap_or_default();
    t.check(
        "step 36 FMPDSORESULT",
        c.starts_with(want_dso.split("<ROW").next().unwrap_or("x").as_bytes()),
        || String::from_utf8_lossy(&c).into_owned(),
    );

    t.report("IO-03");
}

/// Source rows (CAL-41a annex A shape): record 1 empty, record 2 `Jean
/// Dupont` n 1, then `s3` … `s50`; each with the creation timestamp and
/// creator of the source file.
fn source_rows(extra: &[&str]) -> Vec<Vec<(u32, String)>> {
    let mut t: Vec<String> = vec![String::new(), "Jean Dupont".into()];
    t.extend((3..=50).map(|i| format!("s{i}")));
    t.extend(extra.iter().map(|s| s.to_string()));
    t.iter()
        .enumerate()
        .map(|(i, t)| {
            let mut r = row([t, &format!("{}", i + 1), "", "", "", &format!("{}", i + 1)]);
            if i == 1 {
                r[1].1 = "1".into();
            }
            r.push((2, TS_SRC.into()));
            r.push((3, "Admin src".into()));
            r
        })
        .collect()
}

/// The target: 77 records, `Jean Dupont` (n 1) first, then copies of the
/// source's `s3` … `s33` (31), then 45 others.
fn target_rows() -> Vec<Vec<(u32, String)>> {
    let mut t = vec!["Jean Dupont".to_string()];
    t.extend((3..=33).map(|i| format!("s{i}")));
    t.extend((1..=45).map(|i| format!("o{i}")));
    t.iter().map(|t| row([t, "1", "", "", "", ""])).collect()
}

/// An import of every field by position from `src_occ`.
fn fm(
    occ: u32,
    src_occ: u32,
    method: Method,
    options: u8,
    mapping: Vec<(u32, Map)>,
) -> ImportOptions {
    let all: Vec<u32> = (1..=11).collect();
    ImportOptions {
        method,
        options,
        mapping,
        source: Some(FmSource {
            occurrence: src_occ,
            tag: [0xF3, 0xDB, 0xDA, 0x7E],
            fields: all.clone(),
        }),
        ..ImportOptions::new(Format::FileMaker, Charset::Utf8, occ, &[], &all)
    }
}

fn all_import() -> Vec<(u32, Map)> {
    (1..=11).map(|f| (f, Map::Import)).collect()
}

/// Match on `t` (6), import `n` (7) only.
fn update_map() -> Vec<(u32, Map)> {
    (1..=11)
        .map(|f| {
            (
                f,
                match f {
                    6 => Map::Match,
                    7 => Map::Import,
                    _ => Map::Skip,
                },
            )
        })
        .collect()
}

fn step(o: &ImportOptions, name: &str) -> Step {
    import_records_step(vec![SourcePath::file(name)], o).unwrap_or_else(|| panic!("ids"))
}

fn jean(rt: &Runtime) -> Vec<String> {
    ok(record_ids(&rt.file, T))
        .into_iter()
        .filter(|&id| value(&rt.file, id, 6) == "Jean Dupont")
        .map(|id| value(&rt.file, id, 7))
        .collect()
}

#[test]
fn io04_filemaker_import() {
    let mut t = Tally::default();
    let (tgt, occ) = db(&target_rows());
    let (src, src_occ) = db(&source_rows(&[]));
    let (src2, _) = db(&source_rows(&["nouveau"]));
    let total = |rt: &Runtime| ok(record_ids(&rt.file, T)).len();

    let add_on = fm(
        occ,
        src_occ,
        Method::Add,
        AUTO_ENTER | BY_NAME,
        all_import(),
    );
    let add_off = fm(occ, src_occ, Method::Add, BY_NAME, all_import());
    let upd = fm(occ, src_occ, Method::Update, AUTO_ENTER, update_map());
    let upd_rest = fm(
        occ,
        src_occ,
        Method::Update,
        AUTO_ENTER | ADD_REMAINING,
        update_map(),
    );
    let rep_map = (1..=11)
        .map(|f| {
            (
                f,
                if f == 6 || f == 7 {
                    Map::Import
                } else {
                    Map::Skip
                },
            )
        })
        .collect();
    let rep = fm(occ, src_occ, Method::Replace, AUTO_ENTER | BY_NAME, rep_map);
    let mut no_match = upd.clone();
    no_match.mapping = all_import();

    let (mut rt, s) = runtime(
        &tgt,
        "tgt.fmp12",
        vec![
            vec![step(&add_on, "src.fmp12")],
            vec![step(&add_off, "src")],
            vec![show_all(), step(&upd, "src.fmp12")],
            vec![show_all(), step(&upd_rest, "src.fmp12")],
            vec![show_all(), step(&rep, "src.fmp12")],
            vec![step(&add_on, "absent.fmp12")],
            vec![step(&no_match, "src.fmp12")],
            vec![show_all(), step(&upd_rest, "src2.fmp12")],
        ],
    );
    rt.fs.write(Path::new("/db/src.fmp12"), &src);
    rt.fs.write(Path::new("/db/src2.fmp12"), &src2);

    t.check(
        "§2.2 before",
        rt.found_count() == 77 && total(&rt) == 77 && jean(&rt) == ["1"],
        || format!("{} {} {:?}", rt.found_count(), total(&rt), jean(&rt)),
    );

    ok(rt.run(s[0], Value::empty(), &mut Lit));
    let last = ok(record_ids(&rt.file, T)).last().copied().unwrap_or(0);
    t.check(
        "I01",
        rt.found_count() == 50 && rt.last_error() == 0 && total(&rt) == 127,
        || format!("{} {} {}", rt.found_count(), rt.last_error(), total(&rt)),
    );
    t.check(
        "§2.2 add, auto-enter on: source creation timestamp and creator kept",
        value(&rt.file, last, 2) == TS_SRC && value(&rt.file, last, 3) == "Admin src",
        || value(&rt.file, last, 2),
    );
    t.check(
        "§2.2 add: found set = the new records, in source order",
        rt.found_ids() == (78..=127).collect::<Vec<u32>>()
            && value(&rt.file, 79, 6) == "Jean Dupont",
        || format!("{:?}", rt.found_ids()),
    );

    ok(rt.run(s[1], Value::empty(), &mut Lit));
    let last = ok(record_ids(&rt.file, T)).last().copied().unwrap_or(0);
    t.check(
        "§2.2 add, auto-enter off (bare name src)",
        rt.found_count() == 50
            && rt.last_error() == 0
            && total(&rt) == 177
            && value(&rt.file, last, 2) == TS_SRC,
        || format!("{} {} {}", rt.found_count(), rt.last_error(), total(&rt)),
    );

    // n = 999 on the first Jean Dupont.
    let info = ok(FieldInfo::from_catalog(&rt.file, T));
    let mut r = ok(read_record(
        &rt.file,
        &record_path(T, 1).unwrap_or_default(),
    ));
    r.fields.entry(7).or_default().insert(1, "999".into());
    ok(update_record(
        &mut rt.file,
        T,
        1,
        &r,
        &info,
        Layout::default(),
    ));
    t.check(
        "§2.2 set n = 999",
        jean(&rt).first().map(String::as_str) == Some("999"),
        || format!("{:?}", jean(&rt)),
    );

    let before_o9 = value(&rt.file, 33, 7);
    ok(rt.run(s[2], Value::empty(), &mut Lit));
    t.check(
        "I02",
        rt.found_count() == 132
            && rt.last_error() == 0
            && total(&rt) == 177
            && jean(&rt) == ["1", "1", "1"],
        || {
            format!(
                "{} {} {} {:?}",
                rt.found_count(),
                rt.last_error(),
                total(&rt),
                jean(&rt)
            )
        },
    );
    t.check(
        "§2.2 update: unmatched records left alone",
        !rt.found_ids().contains(&33) && value(&rt.file, 33, 7) == before_o9,
        String::new,
    );

    ok(rt.run(s[3], Value::empty(), &mut Lit));
    t.check(
        "I03",
        rt.found_count() == 132 && rt.last_error() == 0 && total(&rt) == 177,
        || format!("{} {} {}", rt.found_count(), rt.last_error(), total(&rt)),
    );

    let file_before = rt.file.clone();
    ok(rt.run(s[4], Value::empty(), &mut Lit));
    t.check(
        "§2.2 replace, 177 found vs 50: 727, nothing changed (🔸)",
        rt.last_error() == IMPORT_COUNT_MISMATCH
            && rt.found_count() == 177
            && rt.file == file_before,
        || format!("{} {}", rt.last_error(), rt.found_count()),
    );

    let found = rt.found_ids();
    ok(rt.run(s[5], Value::empty(), &mut Lit));
    t.check(
        "I04",
        rt.last_error() == 100 && rt.found_ids() == found && total(&rt) == 177,
        || rt.last_error().to_string(),
    );

    t.check("I05", no_match.check() == Err(NO_MATCH_ALERT), || {
        format!("{:?}", no_match.check())
    });
    t.check(
        "I05 text",
        NO_MATCH_ALERT == "Vous devez indiquer au moins deux rubriques concordantes pour l'option Mettre à jour.",
        String::new,
    );
    ok(rt.run(s[6], Value::empty(), &mut Lit));
    t.check(
        "I05 step: 5, nothing changed (🔸)",
        rt.last_error() == 5 && total(&rt) == 177,
        || rt.last_error().to_string(),
    );

    // Not a spec vector: « Ajouter données restantes » with one unmatched.
    ok(rt.run(s[7], Value::empty(), &mut Lit));
    let last = ok(record_ids(&rt.file, T)).last().copied().unwrap_or(0);
    t.check(
        "§2.2 add remaining: the unmatched source record added",
        rt.found_count() == 133
            && total(&rt) == 178
            && value(&rt.file, last, 6) == "nouveau"
            && rt.found_ids().last() == Some(&last),
        || {
            format!(
                "{} {} {:?} {:?} {last}",
                rt.found_count(),
                total(&rt),
                value(&rt.file, last, 6),
                rt.found_ids().last()
            )
        },
    );

    // Replace with equal counts: in order, the found set kept.
    let (mut rt, s) = runtime(
        &tgt,
        "tgt.fmp12",
        vec![
            vec![step(&add_on, "src.fmp12")],
            vec![step(&rep, "src.fmp12")],
        ],
    );
    rt.fs.write(Path::new("/db/src.fmp12"), &src);
    ok(rt.run(s[0], Value::empty(), &mut Lit));
    let found = rt.found_ids();
    let info = ok(FieldInfo::from_catalog(&rt.file, T));
    for &id in &found {
        let mut r = ok(read_record(
            &rt.file,
            &record_path(T, id).unwrap_or_default(),
        ));
        r.fields.entry(6).or_default().insert(1, "x".into());
        r.fields
            .entry(8)
            .or_default()
            .insert(1, "01/01/2001".into());
        ok(update_record(
            &mut rt.file,
            T,
            id,
            &r,
            &info,
            Layout::default(),
        ));
    }
    ok(rt.run(s[1], Value::empty(), &mut Lit));
    t.check(
        "§2.2 replace, equal counts: t and n in order, d untouched",
        rt.last_error() == 0
            && rt.found_ids() == found
            && value(&rt.file, found[1], 6) == "Jean Dupont"
            && value(&rt.file, found[0], 6).is_empty()
            && value(&rt.file, found[4], 6) == "s5"
            && value(&rt.file, found[4], 8) == "01/01/2001",
        || format!("{} {:?}", rt.last_error(), value(&rt.file, found[1], 6)),
    );

    storage(&mut t, occ, src_occ);
    t.report("IO-04");
}

/// IO-04 §2.3: key 84 / 86 / F0 and the step record, byte for byte.
fn storage(t: &mut Tally, occ: u32, src_occ: u32) {
    t.check(
        "§2.3 occurrences 03D00001",
        occ == 1_065_089 && src_occ == 1_065_089,
        || occ.to_string(),
    );
    let o = "04 03D00001";
    // 18 target fields, as the test file.
    let eighteen: Vec<u32> = (1..=18).collect();
    let map = |m: &dyn Fn(u32) -> Map| eighteen.iter().map(|&f| (f, m(f))).collect::<Vec<_>>();
    let mk = |method, options, mapping| ImportOptions {
        method,
        options,
        mapping,
        source: Some(FmSource {
            occurrence: src_occ,
            tag: [0xF3, 0xDB, 0xDA, 0x7E],
            fields: eighteen.clone(),
        }),
        ..ImportOptions::new(Format::FileMaker, Charset::Utf8, occ, &[], &eighteen)
    };
    let all = map(&|_| Map::Import);
    let upd = map(&|f| if f == 6 { Map::Match } else { Map::Import });
    let cases = [
        (
            "Ajouter, auto-enter on, by name",
            mk(Method::Add, AUTO_ENTER | BY_NAME, all.clone()),
            "00 06 05",
            0u8,
        ),
        (
            "Ajouter, auto-enter off",
            mk(Method::Add, BY_NAME, all.clone()),
            "00 04 05",
            0,
        ),
        (
            "Mettre à jour, match on t",
            mk(Method::Update, AUTO_ENTER, upd.clone()),
            "02 02 05",
            2,
        ),
        (
            "Mettre à jour + données restantes",
            mk(Method::Update, AUTO_ENTER | ADD_REMAINING, upd),
            "02 0A 05",
            2,
        ),
        (
            "Remplacer",
            mk(Method::Replace, AUTO_ENTER | BY_NAME, all),
            "01 06 05",
            0,
        ),
    ];
    let first = cases[0].1.clone();
    for (name, opts, after, f6) in cases {
        let st = step(&opts, "src.fmp12");
        let mut want = format!("{o} {after} 0012");
        for f in 1..=18u32 {
            want += &format!(" 02 01 {f:02X} {:02X}", if f == 6 { f6 } else { 0 });
        }
        let k84 = st.raw.get(&0x84).cloned().unwrap_or_default();
        t.check(&format!("§2.3 key 84 {name}"), k84 == hx(&want), || {
            h(&k84)
        });
        t.check(
            &format!("§2.3 {name} read back"),
            transfer_of(&st) == Some(Transfer::Import(opts.clone())),
            || format!("{:?}", transfer_of(&st)),
        );
    }
    let methods: Vec<u8> = [Method::Add, Method::Replace, Method::Update]
        .map(|m| step(&mk(m, AUTO_ENTER, map(&|_| Map::Skip)), "x").raw[&0x84][5])
        .to_vec();
    t.check("I06", methods == [0, 1, 2], || format!("{methods:?}"));
    let skip = step(&mk(Method::Add, AUTO_ENTER, map(&|_| Map::Skip)), "x");
    t.check(
        "§2.3 key 84 do not import = 01",
        skip.raw[&0x84][13] == 1,
        || h(&skip.raw[&0x84]),
    );

    let st = step(&first, "src.fmp12");
    let mut want86 =
        String::from("46 4D 50 52 00 01 04 03D00001 F3DBDA7E 00000002 03 02 80 01 00000012");
    for f in 1..=18u32 {
        want86 += &format!(" 02 01 {f:02X}");
    }
    let k86 = st.raw.get(&0x86).cloned().unwrap_or_default();
    t.check("§2.3 key 86 FMPR", k86 == hx(&want86), || h(&k86));
    let mut want_f0 = String::from("00 0012");
    for f in 1..=18u32 {
        want_f0 += &format!(" 02 01 {f:02X} {:02X}", if f <= 5 { 2 } else { 0 });
    }
    let f0 = st.raw.get(&0xF0).cloned().unwrap_or_default();
    t.check("§2.3 key F0", f0 == hx(&want_f0), || h(&f0));
    let r = ok(encode_step(&st));
    t.check(
        "§2.3 record 0023 00010200 80A2",
        st.code == IMPORT_RECORDS
            && (h(&r[20..22]), h(&r[22..26]), h(&r[26..28]))
                == ("00 23".into(), "00 01 02 00".into(), "80 A2".into()),
        || h(&r[20..28]),
    );
    let p = st.parts.get(&0).and_then(|p| p.paths.clone());
    t.check(
        "§2.3 key 82 file:src.fmp12",
        p == Some(vec![SourcePath::file("src.fmp12")]),
        || format!("{p:?}"),
    );
}
