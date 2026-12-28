//! IO-03 v1.2 §2.4 / §3.2 (M01–M09): XML import through the Import
//! Records step of [`fmstore::runtime`] on a synthetic file (table `x3`:
//! the five default fields, then `t`, `n`, `d`, `h`, `ts`, `id`), the
//! source files built here; plus an export → import round trip and the
//! parser's error positions ([`fmstore::xmlimport`]). Run with
//! `--nocapture` for the summary.
#![allow(clippy::panic)]

mod common;

use std::path::{Path, PathBuf};

use cal01::Value;
use common::Tally;
use fmstore::fields::{DataType, NewField, create_field};
use fmstore::header::Header;
use fmstore::occurrences::{SourcePath, read_occurrences};
use fmstore::record::{Record, read_record};
use fmstore::records::{FieldInfo, create_record, record_ids, record_path};
use fmstore::runtime::{Calc, MemFs, Runtime};
use fmstore::scripts::{self, SHOW_ALL, ScriptDef, Step, create_script, set_error_capture};
use fmstore::tables::{Author, create_table};
use fmstore::textio::{
    BY_NAME, Charset, ExportOptions, Format, Grammar, ImportOptions, Map, Transfer, XmlMeta,
    calc_locale, display, export_xml, import_records_step, transfer_of,
};
use fmstore::tree::build_items;
use fmstore::update::Layout;
use fmstore::xmlimport::{GRAMMAR_ALERT, XmlImportError, parse, read_fmpxmlresult};

const WHO: Author<'static> = Author {
    user: "user1ab",
    account: "Admin",
};
const T: u32 = 129;
/// Fields `t n d h ts id`.
const DATA: [u32; 6] = [6, 7, 8, 9, 10, 11];
/// The repeating field `r` (3 repetitions) of [`db`] with `rep`.
const R: u32 = 12;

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

/// A file with table `x3` (and `r` when `rep`), one record per row.
fn db(rows: &[[&str; 6]], rep: bool) -> (Vec<u8>, u32) {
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
    if rep {
        let spec = NewField {
            repetitions: 3,
            ..NewField::standard(DataType::Text)
        };
        ok(create_field(&mut f, T, "r", &spec, WHO, Layout::default()));
    }
    let info = ok(FieldInfo::from_catalog(&f, T));
    for row in rows {
        let mut r = Record::default();
        for (&fid, v) in DATA.iter().zip(row) {
            if !v.is_empty() {
                let fid = ok(u16::try_from(fid));
                r.fields.entry(fid).or_default().insert(1, v.to_string());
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

fn value_rep(file: &[u8], id: u32, field: u32, rep: u16) -> String {
    let rec = ok(read_record(file, &record_path(T, id).unwrap_or_default()));
    rec.fields
        .get(&ok(u16::try_from(field)))
        .and_then(|r| r.get(&rep))
        .cloned()
        .unwrap_or_default()
}

fn value(file: &[u8], id: u32, field: u32) -> String {
    value_rep(file, id, field, 1)
}

/// The values `t n d h ts id` of the found set's `n`-th record (from 0).
fn nth(rt: &Runtime, n: usize) -> Vec<String> {
    let id = rt.found_ids().get(n).copied().unwrap_or(0);
    DATA.iter().map(|&f| value(&rt.file, id, f)).collect()
}

/// A runtime on `f` at `/db/x.fmp12`, one script per step list (error
/// capture on when `capture`).
fn runtime(f: &[u8], scripts: Vec<(bool, Vec<Step>)>) -> (Runtime, Vec<u32>) {
    let mut f = f.to_vec();
    let mut ids = vec![];
    for (i, (capture, steps)) in scripts.into_iter().enumerate() {
        let def = ScriptDef {
            name: format!("s{i}"),
            in_menu: true,
            full_access: false,
            steps: [vec![set_error_capture(capture)], steps].concat(),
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
    rt.path = PathBuf::from("/db/x.fmp12");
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

/// An XML import into `t n d h ts id` (then `r`), by order or by name.
fn xml_opts(occ: u32, by_name: bool, rep: bool, name: &str) -> ImportOptions {
    let mut cols = DATA.to_vec();
    let mut fields: Vec<u32> = (1..=11).collect();
    if rep {
        cols.push(R);
        fields.push(R);
    }
    let mut o = ImportOptions::new(
        Format::Xml(Grammar::Result),
        Charset::Utf8,
        occ,
        &cols,
        &fields,
    );
    if by_name {
        o.options |= BY_NAME;
    }
    o.xml_file = Some(name.into());
    o
}

fn step(o: &ImportOptions, name: &str) -> Step {
    import_records_step(vec![SourcePath::file(name)], o).unwrap_or_else(|| panic!("ids"))
}

/// An FMPXMLRESULT document: field names, then rows of COLs of DATAs
/// (already escaped).
fn fmpxml(fields: &[&str], rows: &[Vec<Vec<&str>>]) -> String {
    let mut s = String::from("<?xml version=\"1.0\" encoding=\"UTF-8\" ?>\n");
    s += "<FMPXMLRESULT xmlns=\"http://www.filemaker.com/fmpxmlresult\"><ERRORCODE>0</ERRORCODE>";
    s += "<PRODUCT BUILD=\"04-22-2026\" NAME=\"FileMaker\" VERSION=\"Pro 26.0.1\"/>";
    s += "<DATABASE DATEFORMAT=\"D/m/yyyy\" LAYOUT=\"\" NAME=\"src.fmp12\" RECORDS=\"2\" TIMEFORMAT=\"k:mm:ss\"/>";
    s += "<METADATA>";
    for f in fields {
        s += &format!("<FIELD EMPTYOK=\"YES\" MAXREPEAT=\"1\" NAME=\"{f}\" TYPE=\"TEXT\"/>");
    }
    s += &format!("</METADATA><RESULTSET FOUND=\"{}\">", rows.len());
    for r in rows {
        s += "<ROW MODID=\"1\" RECORDID=\"1\">";
        for c in r {
            s += "<COL>";
            for d in c {
                s += &format!("<DATA>{d}</DATA>");
            }
            s += "</COL>";
        }
        s += "</ROW>";
    }
    s += "</RESULTSET></FMPXMLRESULT>";
    s
}

fn cols<'a>(v: &[&'a str]) -> Vec<Vec<&'a str>> {
    v.iter().map(|d| vec![*d]).collect()
}

const TSF: [&str; 6] = ["t", "n", "d", "h", "ts", "id"];

fn number(s: &str) -> Option<f64> {
    let l = calc_locale(fmlocale::fr_fr());
    cal02::text_to_number(s, &l)
        .ok()
        .flatten()
        .map(|n| n.to_f64())
}

#[test]
fn io03_v12_xml_import() {
    let mut t = Tally::default();
    let (f, occ) = db(&[["avant", "", "", "", "", "0"]], false);
    let r1 = fmpxml(
        &TSF,
        &[
            cols(&[
                "Jean Dupont",
                "1.5",
                "1/2/2020",
                "25:99",
                "1/2/2020 8:30:00",
                "1",
            ]),
            vec![
                vec!["x3 &#233; &amp; &lt;"],
                vec!["abc"],
                vec!["<![CDATA[32/13/2020]]>"],
                vec!["8:30:00"],
                vec!["pas une date"],
                vec!["2"],
            ],
        ],
    );
    let r2 = fmpxml(&["t", "n"], &[vec![vec!["r1", "r2"], vec!["7"]]]);
    let r3 = fmpxml(&["zz", "t"], &[cols(&["A", "B"])]);
    let r4 = fmpxml(&TSF, &[cols(&["court", "4"])]);
    let d1 = "<?xml version=\"1.0\" encoding=\"UTF-8\" ?><FMPDSORESULT \
              xmlns=\"http://www.filemaker.com/fmpdsoresult\"><ERRORCODE>0</ERRORCODE>\
              <DATABASE>x3.fmp12</DATABASE><LAYOUT></LAYOUT><ROW MODID=\"1\" RECORDID=\"1\">\
              <t>a</t></ROW></FMPDSORESULT>";
    let unk = "<root><item a=\"1\"/></root>";
    // An unclosed FIELD on line 2.
    let bad = "<?xml version=\"1.0\" encoding=\"UTF-8\" ?>\n<FMPXMLRESULT><METADATA>\
               <FIELD NAME=\"t\" TYPE=\"TEXT\"></METADATA></FMPXMLRESULT>";

    let by_order = xml_opts(occ, false, false, "r1.xml");
    let by_name = xml_opts(occ, true, false, "r3.xml");
    // IO-01 v1.2 §2.6.1: t not imported uses up the first COL.
    let mut skip = xml_opts(occ, false, false, "r3.xml");
    skip.mapping[0].1 = Map::Skip;
    let s = |name: &str| step(&xml_opts(occ, false, false, name), name);
    let (mut rt, ids) = runtime(
        &f,
        vec![
            (true, vec![step(&by_order, "r1.xml")]),
            (true, vec![s("r2.xml")]),
            (true, vec![s("r3.xml")]),
            (true, vec![step(&by_name, "r3.xml")]),
            (true, vec![s("r4.xml")]),
            (true, vec![s("d1.xml")]),
            (true, vec![s("unk.xml")]),
            (true, vec![s("bad.xml")]),
            (true, vec![s("empty.xml")]),
            (true, vec![s("absent.xml")]),
            (false, vec![s("d1.xml")]),
            (false, vec![s("bad.xml")]),
            (true, vec![show_all()]),
            (true, vec![step(&skip, "r3.xml")]),
        ],
    );
    for (n, x) in [
        ("r1", r1.as_str()),
        ("r2", &r2),
        ("r3", &r3),
        ("r4", &r4),
        ("d1", d1),
        ("unk", unk),
        ("bad", bad),
        ("empty", ""),
    ] {
        rt.fs
            .write(Path::new(&format!("/db/{n}.xml")), x.as_bytes());
    }
    let run = |rt: &mut Runtime, i: usize| {
        ok(rt.run(ids[i], Value::empty(), &mut Lit));
        (rt.last_error(), rt.found_count())
    };
    let loc = fmlocale::fr_fr();

    // M01–M03.
    let r = run(&mut rt, 0);
    let (a, b) = (nth(&rt, 0), nth(&rt, 1));
    t.check(
        "M01",
        r == (0, 2)
            && a == [
                "Jean Dupont",
                "1.5",
                "1/2/2020",
                "25:99",
                "1/2/2020 8:30:00",
                "1",
            ]
            && b == [
                "x3 é & <",
                "abc",
                "32/13/2020",
                "8:30:00",
                "pas une date",
                "2",
            ],
        || format!("{r:?} {a:?} {b:?}"),
    );
    t.check("M02", number(&a[1]) == Some(15.0), || format!("{a:?}"));
    t.check(
        "§2.4 abc",
        number(&b[1]).is_none() && display(&b[2], DataType::Date, loc) == b[2],
        || format!("{b:?}"),
    );
    t.check(
        "M03",
        display(&a[2], DataType::Date, loc) == "01/02/2020",
        || display(&a[2], DataType::Date, loc),
    );
    t.check(
        "§2.4 25:99",
        display(&a[3], DataType::Time, loc) == "26:39:00"
            && display(&a[4], DataType::Timestamp, loc) == "01/02/2020 08:30:00",
        || {
            format!(
                "{} {}",
                display(&a[3], DataType::Time, loc),
                display(&a[4], DataType::Timestamp, loc)
            )
        },
    );

    // M04: two DATA into the plain field t.
    let r = run(&mut rt, 1);
    let a = nth(&rt, 0);
    t.check("M04", r == (0, 1) && a[0] == "r1" && a[1] == "7", || {
        format!("{r:?} {a:?}")
    });

    // M05: METADATA zz, t; by order then by name.
    let r = run(&mut rt, 2);
    let a = nth(&rt, 0);
    let r_name = run(&mut rt, 3);
    let b = nth(&rt, 0);
    t.check(
        "M05",
        r == (0, 1)
            && a[0] == "A"
            && a[1] == "B"
            && r_name == (0, 1)
            && b[0] == "B"
            && b[1].is_empty(),
        || format!("{r:?} {a:?} {r_name:?} {b:?}"),
    );
    let (r, a) = (run(&mut rt, 13), nth(&rt, 0));
    t.check(
        "IO-01 §2.6.1",
        r == (0, 1) && a[0].is_empty() && a[1] == "B",
        || format!("{r:?} {a:?}"),
    );

    // §2.4: a ROW with fewer COLs.
    let r = run(&mut rt, 4);
    let a = nth(&rt, 0);
    t.check(
        "§2.4 short row",
        r == (0, 1) && a == ["court", "4", "", "", "", ""],
        || format!("{r:?} {a:?}"),
    );

    // M06–M09: the found set (1, r4's record) is left.
    for (i, id, code) in [
        (5, "M06", 717),
        (6, "M07", 717),
        (7, "M08", 718),
        (9, "M09", 100),
    ] {
        let total = ok(record_ids(&rt.file, T)).len();
        let r = run(&mut rt, i);
        let after = ok(record_ids(&rt.file, T)).len();
        t.check(
            id,
            r == (code, 1) && total == after && nth(&rt, 0)[0] == "court",
            || format!("{r:?} {total} {after}"),
        );
    }
    let r = run(&mut rt, 8);
    t.check("§2.4 empty", r == (718, 1), || format!("{r:?}"));

    // The alerts without error capture.
    let before = rt.alerts.len();
    run(&mut rt, 10);
    run(&mut rt, 11);
    let texts: Vec<Option<String>> = rt.alerts[before..].iter().map(|a| a.text.clone()).collect();
    t.check(
        "§2.4 alerts",
        texts
            == [
                Some(GRAMMAR_ALERT.to_string()),
                Some(
                    "Erreur d'analyse XML : Opening and ending tag mismatch: FIELD line 2 \
                     and METADATA Numéro de ligne : 2 Numéro de colonne : 63"
                        .to_string(),
                ),
            ],
        || format!("{texts:?}"),
    );
    t.check(
        "§2.4 717 text",
        GRAMMAR_ALERT
            == "Les informations XML/XSL sont insuffisantes pour que l'importation ou \
                l'exportation puisse s'effectuer.",
        String::new,
    );

    // Storage of the step (key 86 `XML `) reads back as an XML import.
    let st = step(&by_order, "r1.xml");
    t.check(
        "§2.4 step",
        matches!(transfer_of(&st), Some(Transfer::Import(o))
            if o.format == Format::Xml(Grammar::Result) && o.xml_file.as_deref() == Some("r1.xml")),
        || format!("{:?}", transfer_of(&st)),
    );

    repeating(&mut t);
    round_trip(&mut t);
    positions(&mut t);
    t.report("IO-03 v1.2");
}

/// 🔸 several DATA into a repeating field: one per repetition, at most
/// the field's count.
fn repeating(t: &mut Tally) {
    let (f, occ) = db(&[], true);
    let x = fmpxml(
        &["t", "r"],
        &[vec![vec!["a"], vec!["r1", "r2", "r3", "r4"]]],
    );
    let o = xml_opts(occ, true, true, "rep.xml");
    let (mut rt, ids) = runtime(&f, vec![(true, vec![step(&o, "rep.xml")])]);
    rt.fs.write(Path::new("/db/rep.xml"), x.as_bytes());
    ok(rt.run(ids[0], Value::empty(), &mut Lit));
    let id = rt.found_ids().first().copied().unwrap_or(0);
    let reps: Vec<String> = (1..=4).map(|r| value_rep(&rt.file, id, R, r)).collect();
    t.check(
        "§2.4 repeating 🔸",
        rt.last_error() == 0 && reps == ["r1", "r2", "r3", ""],
        || format!("{reps:?}"),
    );
}

/// Export (FMPXMLRESULT) → import: the stored texts come back.
fn round_trip(t: &mut Tally) {
    let rows = [
        [
            "Jean Dupont",
            "1,5",
            "15/01/2020",
            "08:30:00",
            "15/01/2020 08:30:00",
            "2",
        ],
        ["Dupont & fils <x>", "abc", "", "25:00:00", "", "7"],
        ["l'été \"q\"", "", "", "", "", "8"],
        ["l1\rl2", "", "", "", "", "69"],
        ["a\tb", "", "", "", "", "70"],
        [" sp ", "", "", "", "", "72"],
    ];
    let (src, occ) = db(&rows, false);
    let o = ExportOptions {
        format: Format::Xml(Grammar::Result),
        charset: Charset::Utf8,
        occurrence: occ,
        fields: DATA.to_vec(),
        layout_formats: false,
    };
    let ids = ok(record_ids(&src, T));
    let meta = XmlMeta {
        database: "x3.fmp12",
        layout: "",
    };
    let xml = ok(export_xml(
        &src,
        T,
        &ids,
        Grammar::Result,
        &o,
        fmlocale::fr_fr(),
        &meta,
    ));
    let (f, occ) = db(&[], false);
    let io = xml_opts(occ, false, false, "x.xml");
    let (mut rt, s) = runtime(&f, vec![(true, vec![step(&io, "x.xml")])]);
    rt.fs.write(Path::new("/db/x.xml"), &xml);
    ok(rt.run(s[0], Value::empty(), &mut Lit));
    let got: Vec<Vec<String>> = (0..rows.len()).map(|n| nth(&rt, n)).collect();
    let want: Vec<Vec<String>> = rows
        .iter()
        .map(|r| r.iter().map(ToString::to_string).collect())
        .collect();
    t.check("round trip", rt.last_error() == 0 && got == want, || {
        format!("{got:?}")
    });
}

/// The parser's messages and positions.
fn positions(t: &mut Tally) {
    // (message, line, column); a document that parses is ("", 0, 0).
    let at = |s: &str| match parse(s) {
        Ok(_) => (String::new(), 0, 0),
        Err(e) => (e.message, e.line, e.column),
    };
    let cases = [
        (
            "P1",
            "<a>\n  <b></c></a>",
            ("Opening and ending tag mismatch: b line 2 and c", 2, 9),
        ),
        ("P2", "", ("Document is empty", 1, 1)),
        ("P3", "<a>x &foo; y</a>", ("Entity 'foo' not defined", 1, 6)),
        (
            "P4",
            "<a>\n<b>",
            ("Premature end of data in tag b line 2", 2, 4),
        ),
        (
            "P5",
            "<a/>x",
            ("Extra content at the end of the document", 1, 5),
        ),
        (
            "P6",
            "<a b=\"1\" b=\"2\"/>",
            ("Attribute b redefined", 1, 15),
        ),
        ("P7", "x", ("Start tag expected, '<' not found", 1, 1)),
        (
            "P8",
            "<!-- c --><?pi x?>\n<a k='&#x41;&#66;'><![CDATA[<&>]]>&quot;</a>",
            ("", 0, 0),
        ),
    ];
    for (id, s, (m, l, c)) in cases {
        let got = at(s);
        t.check(id, got == (m.to_string(), l, c), || format!("{got:?}"));
    }
    let e = ok(parse("<a k='&#x41;&#66;'>1<![CDATA[<&>]]>&quot;<b/>2</a>"));
    t.check(
        "P9",
        e.attr("k") == Some("AB") && e.text() == "1<&>\"2",
        || format!("{e:?}"),
    );
    let bad_utf8 = read_fmpxmlresult(b"<a>\n\xFF</a>");
    t.check(
        "P10",
        matches!(&bad_utf8, Err(XmlImportError::Parse(p)) if p.line == 2 && p.column == 1),
        || format!("{bad_utf8:?}"),
    );
}
