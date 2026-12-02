//! IO-02 v1.4 §2.3.1 (related fields in the export order), vectors
//! X19–X22, on a synthetic file: table `fnd` (`t n id`, 77 records) and
//! table `C` (`k t n`), related by `id = k`; layout `P` on `fnd`. Record
//! 64 has the five related records `j1`…`j5`, records 1–53 two each, so
//! the export order `t, C::t, C::n, n` gives 77 + 4 + 53 = 134 rows.
//! Run with `--nocapture` for the summary.
#![allow(clippy::panic)]

mod common;

use std::path::{Path, PathBuf};

use cal01::Value;
use common::Tally;
use fmstore::fields::{DataType, NewField, create_field};
use fmstore::header::Header;
use fmstore::layouts::{NewKind, create_layout};
use fmstore::occurrences::{SourcePath, read_occurrences};
use fmstore::record::Record;
use fmstore::records::{FieldInfo, create_record};
use fmstore::relations::{Criterion, Op, RelDef, create_relationship};
use fmstore::runtime::{Calc, MemFs, Runtime};
use fmstore::scripts::{self, ScriptDef, Step, create_script, set_error_capture};
use fmstore::tables::{Author, create_table};
use fmstore::textio::{
    Charset, ExcelOptions, ExportOptions, Format, excel_options_of, excel_step, export_order_of,
    export_records_step, names_row_of_use_field_names, set_export_order,
    use_field_names_of_names_row,
};
use fmstore::tree::build_items;
use fmstore::update::Layout;
use fmstore::xlsx::{Workbook, XCell, read_xlsx};

const WHO: Author<'static> = Author {
    user: "user1ab",
    account: "Admin",
};
const T: u32 = 129;
const C: u32 = 130;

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

fn occ_of(f: &[u8], table: u32) -> u32 {
    ok(read_occurrences(f))
        .into_iter()
        .find(|(_, o)| o.def.as_ref().is_some_and(|d| d.table == table))
        .map(|(id, _)| id)
        .unwrap_or_else(|| panic!("no occurrence"))
}

/// Record k's related (`C::t`, `C::n`).
fn related(k: usize) -> Vec<(String, String)> {
    let s = |a: &str, b: &str| (a.to_string(), b.to_string());
    match k {
        64 => vec![
            s("j1 \"q\"", "1,5"),
            s("j2 a,b", "2"),
            s("j3", "3"),
            s("j4", "4"),
            s("j5", ""),
        ],
        1..=53 => vec![s(&format!("c{k}a"), "1"), s(&format!("c{k}b"), "")],
        _ => vec![],
    }
}

/// (file, fnd's occurrence, C's occurrence, layout P).
fn db() -> (Vec<u8>, u32, u32, u32) {
    let l = Layout::default();
    let mut f = ok(build_items(Header::new(0x1000), &[], l));
    ok(create_table(&mut f, "fnd", WHO, l));
    ok(create_table(&mut f, "C", WHO, l));
    let num = NewField::standard(DataType::Number);
    let text = NewField::standard(DataType::Text);
    for (n, ty) in [("t", &text), ("n", &num), ("id", &num)] {
        ok(create_field(&mut f, T, n, ty, WHO, l));
    }
    for (n, ty) in [("k", &num), ("t", &text), ("n", &num)] {
        ok(create_field(&mut f, C, n, ty, WHO, l));
    }
    let info = ok(FieldInfo::from_catalog(&f, T));
    for k in 1..=77usize {
        let (t, n) = match k {
            64 => ("a b".to_string(), "20".to_string()),
            65 => ("test*".into(), "-1".into()),
            _ => (format!("r{k}"), k.to_string()),
        };
        let mut r = Record::default();
        for (fid, v) in [(6u16, t), (7, n), (8, k.to_string())] {
            r.fields.entry(fid).or_default().insert(1, v);
        }
        ok(create_record(&mut f, T, &r, &info, l));
    }
    let info = ok(FieldInfo::from_catalog(&f, C));
    for k in 1..=77 {
        for (t, n) in related(k) {
            let mut r = Record::default();
            r.fields.entry(6).or_default().insert(1, k.to_string());
            r.fields.entry(7).or_default().insert(1, t);
            if !n.is_empty() {
                r.fields.entry(8).or_default().insert(1, n);
            }
            ok(create_record(&mut f, C, &r, &info, l));
        }
    }
    let (x, c) = (occ_of(&f, T), occ_of(&f, C));
    let crit = Criterion {
        op: Op::Eq,
        field1: 8,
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
    (f, x, c, p)
}

/// Runs each step in its own script (error capture on) on layout `p`;
/// returns the runtime and each script's error.
fn run(f: &[u8], p: u32, steps: Vec<Step>) -> (Runtime, Vec<u16>) {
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
    ok(rt.enter_layout(p));
    let mut errs = vec![];
    for id in ids {
        ok(rt.run(id, Value::empty(), &mut Lit));
        errs.push(rt.last_error());
    }
    (rt, errs)
}

fn txt(c: &Option<XCell>) -> String {
    match c {
        Some(XCell::Text(s) | XCell::Num(s)) => s.clone(),
        None => String::new(),
    }
}

/// Every row of the sheet, 4 columns each.
fn rows(wb: &Workbook) -> Vec<Vec<String>> {
    wb.rows
        .iter()
        .map(|r| {
            (0..4)
                .map(|k| r.get(k).map_or(String::new(), txt))
                .collect()
        })
        .collect()
}

fn hex(s: &str) -> Vec<u8> {
    let h: String = s.split_whitespace().collect();
    (0..h.len() / 2)
        .map(|i| u8::from_str_radix(&h[2 * i..2 * i + 2], 16).unwrap_or(0))
        .collect()
}

#[test]
fn io02v14_vectors() {
    let mut t = Tally::default();
    let (f, x, c, p) = db();
    let order = [(x, 6), (c, 7), (c, 8), (x, 7)];
    let base = |format, file: &str| {
        let o = ExportOptions {
            format,
            charset: Charset::Windows,
            occurrence: x,
            fields: vec![6, 7],
            layout_formats: false,
        };
        let path = vec![SourcePath::file(file)];
        let mut s = match format {
            Format::Excel => excel_step(path, &o, &ExcelOptions::default()),
            _ => export_records_step(path, &o),
        }
        .unwrap_or_else(|| panic!("step"));
        set_export_order(&mut s, &order).unwrap_or_else(|| panic!("order"));
        s
    };
    let xl = base(Format::Excel, "x19.xlsx");
    let tab = base(Format::Tab, "x20.tab");
    let mut off = base(Format::Excel, "x22.xlsx");
    off.parts.entry(0).or_default().k03 = Some(vec![1]);
    let (rt, errs) = run(&f, p, vec![xl.clone(), tab, off]);
    let file = |n: &str| {
        rt.fs
            .read(Path::new(&format!("/db/{n}")))
            .unwrap_or_default()
    };

    // X19
    let wb = read_xlsx(&file("x19.xlsx")).unwrap_or_default();
    let r = rows(&wb);
    let data = r.get(1..).unwrap_or_default();
    let s = |v: [&str; 4]| v.map(String::from).to_vec();
    let at64 = data.iter().position(|r| r[0] == "a b").unwrap_or(0);
    let want64 = [
        s(["a b", "j1 \"q\"", "1.5", "20"]),
        s(["", "j2 a,b", "2", ""]),
        s(["", "j3", "3", ""]),
        s(["", "j4", "4", ""]),
        s(["", "j5", "", ""]),
        s(["test*", "", "", "-1"]),
    ];
    let extra: Vec<_> = data.iter().filter(|r| r[0].is_empty()).collect();
    t.check(
        "X19 error 0; 134 rows; record 64 then its 4 extra rows; extra rows hold B and C only",
        errs[0] == 0
            && data.len() == 134
            && data.get(at64..at64 + 6) == Some(&want64[..])
            && extra.len() == 57
            && extra.iter().all(|r| r[3].is_empty() && !r[1].is_empty())
            && data[0] == s(["r1", "c1a", "1", "1"])
            && data[1] == s(["", "c1b", "", ""]),
        || {
            format!(
                "{} {} rows, {:?}",
                errs[0],
                data.len(),
                data.get(at64..at64 + 6)
            )
        },
    );

    // X20
    let text = String::from_utf8_lossy(&file("x20.tab")).into_owned();
    let lines: Vec<Vec<String>> = text
        .strip_suffix("\r\n")
        .unwrap_or("")
        .split("\r\n")
        .map(|l| l.split('\t').map(String::from).collect())
        .collect();
    let empties = |rs: &[Vec<String>]| -> Vec<Vec<bool>> {
        rs.iter()
            .map(|r| r.iter().map(String::is_empty).collect())
            .collect()
    };
    t.check(
        "X20 tab: error 0; 134 lines, same layout as X19, no 1D byte",
        errs[1] == 0
            && lines.len() == 134
            && empties(&lines) == empties(data)
            && lines[at64] == s(["a b", "j1 \"q\"", "1,5", "20"])
            && !text.contains('\u{1D}'),
        || format!("{} {} lines", errs[1], lines.len()),
    );

    // X21
    let tail = "00 01 02 01 00 02 01 00 00 01";
    let x21 = hex(&format!(
        "0004 0403D00001 020106 {tail} 0403D00002 020106 {tail} 0403D00002 020107 {tail} 0403D00001 020107 {tail} 00 00 00 03 01"
    ));
    let mut st = xl.clone();
    st.raw.insert(0x85, x21.clone());
    let got = export_order_of(&st).unwrap_or_default();
    let fields: Vec<u32> = got.iter().map(|e| e.1).collect();
    let mut again = st.clone();
    let rewritten = set_export_order(&mut again, &got).is_some();
    let mine = export_order_of(&xl).unwrap_or_default();
    t.check(
        "X21 key 85: 18 bytes per field, the related occurrence's id; round trip",
        fields == [6, 6, 7, 7]
            && got[0].0 == got[3].0
            && got[1].0 == got[2].0
            && got[0].0 != got[1].0
            && rewritten
            && again.raw.get(&0x85) == Some(&x21)
            && mine == order
            && xl.raw.get(&0x85).map(Vec::len) == Some(2 + 4 * 18 + 5),
        || format!("{got:?} {mine:?}"),
    );

    // X22
    let named = |state: bool| {
        let xo = ExcelOptions {
            names_row: names_row_of_use_field_names(state),
            ..ExcelOptions::default()
        };
        let o = ExportOptions {
            format: Format::Excel,
            charset: Charset::Windows,
            occurrence: x,
            fields: vec![],
            layout_formats: false,
        };
        let s = excel_step(vec![], &o, &xo).unwrap_or_else(|| panic!("step"));
        s.parts.get(&0).and_then(|p| p.k03.clone())
    };
    let wb_off = read_xlsx(&file("x22.xlsx")).unwrap_or_default();
    let r_off = rows(&wb_off);
    t.check(
        "X22 UseFieldNames False: name row t | C::t | C::n | n, key 03 = 00; True: none, 01",
        named(false) == Some(vec![0])
            && named(true) == Some(vec![1])
            && !use_field_names_of_names_row(true)
            && use_field_names_of_names_row(false)
            && r.first() == Some(&s(["t", "C::t", "C::n", "n"]))
            && excel_options_of(&xl).names_row
            && errs[2] == 0
            && r_off.len() == 134
            && r_off[0] == s(["r1", "c1a", "1", "1"]),
        || format!("{:?} {:?}", r.first(), r_off.first()),
    );
    t.skip("🔸 related rows in a sorted relationship: the relationship's order, sort not applied");
    t.skip("🔸 several related occurrences: row i holds the i-th related record of each");
    t.skip("character set 03 (UTF-16) of X21: not read (the step gives 5)");
    t.report("IO-02 v1.4");
}
