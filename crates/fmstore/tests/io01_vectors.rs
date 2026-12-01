//! IO-01 §3 (T01–T11), §2.2–2.5, through [`fmstore::textio`] and the
//! Import / Export Records steps of [`fmstore::runtime`] on a synthetic
//! file `io` (table `io`: `t`, `n`, `d`, `h`, `ts`, `id`, serial `sN`)
//! with an in-memory file system. Exports are checked byte for byte,
//! including the trap records (return, TAB, comma, spaces). v1.1 §2.6:
//! every stored sample byte for byte; the steps run from their stored
//! options, written to the file and read back.
//! Run with `--nocapture` for the summary.
#![allow(clippy::panic)]

mod common;

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use cal01::Value;
use common::Tally;
use fmstore::fields::{DataType, NewField, SideKeys, create_field, read_fields};
use fmstore::header::Header;
use fmstore::occurrences::{SourcePath, encode_paths, read_occurrences};
use fmstore::options::Options;
use fmstore::record::{Record, read_record};
use fmstore::records::{FieldInfo, create_record, record_path};
use fmstore::runtime::{Calc, MemFs, Runtime};
use fmstore::scripts::{
    self, EXPORT_RECORDS, IMPORT_RECORDS, ScriptDef, Step, create_script, encode_step,
    read_scripts, set_error_capture,
};
use fmstore::tables::{Author, create_table};
use fmstore::textio::{
    Charset, ExportOptions, Format, ImportOptions, Transfer, decode, export_records_step,
    export_text, import_records_step, parse, transfer_of,
};
use fmstore::tree::build_items;
use fmstore::update::Layout;

const WHO: Author<'static> = Author {
    user: "user1ab",
    account: "Admin",
};
const T: u32 = 129;

fn ok<T, E: std::fmt::Debug>(r: Result<T, E>) -> T {
    match r {
        Ok(v) => v,
        Err(e) => panic!("unexpected error: {e:?}"),
    }
}

/// Characters U+0000–U+00FF as single bytes (Latin-1 = windows-1252 there).
fn latin1(s: &str) -> Vec<u8> {
    s.chars().map(|c| c as u32 as u8).collect()
}

fn h(b: &[u8]) -> String {
    b.iter()
        .map(|x| format!("{x:02X}"))
        .collect::<Vec<_>>()
        .join(" ")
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

/// The file, the field ids `t n d h ts id sN` and the record ids.
struct Io {
    f: Vec<u8>,
    ids: BTreeMap<&'static str, u32>,
    recs: Vec<u32>,
    /// The occurrence `io`.
    occ: u32,
}

/// The records: T01's, then the traps (return, TAB, comma, spaces) and
/// `marié`. Dates and times stored in other forms than written.
const ROWS: [[&str; 6]; 6] = [
    ["a\"b", "16", "16/3/2020", "3:00", "16/3/2020 3:00", "29"],
    ["a\tb", "", "", "", "", "70"],
    ["l1\rl2", "", "", "", "", "71"],
    ["c,d", "", "", "", "", "72"],
    [
        "  espaces  ",
        "1,5",
        "15/01/2020",
        "08:30:00",
        "15/01/2020 08:30:00",
        "73",
    ],
    ["marié", "", "", "", "", "74"],
];
const NAMES: [&str; 6] = ["t", "n", "d", "h", "ts", "id"];

fn io() -> Io {
    let mut f = ok(build_items(Header::new(0x1000), &[], Layout::default()));
    ok(create_table(&mut f, "io", WHO, Layout::default()));
    let mut ids = BTreeMap::new();
    let types = [
        DataType::Text,
        DataType::Number,
        DataType::Date,
        DataType::Time,
        DataType::Timestamp,
        DataType::Number,
    ];
    for (n, ty) in NAMES.iter().zip(types) {
        let spec = NewField::standard(ty);
        ids.insert(
            *n,
            ok(create_field(&mut f, T, n, &spec, WHO, Layout::default())).0,
        );
    }
    let info = ok(FieldInfo::from_catalog(&f, T));
    let mut recs = vec![];
    for row in ROWS {
        let mut r = Record::default();
        for (n, v) in NAMES.iter().zip(row) {
            if !v.is_empty() {
                let fid = ok(u16::try_from(ids[n]));
                r.fields.entry(fid).or_default().insert(1, v.to_string());
            }
        }
        recs.push(ok(create_record(&mut f, T, &r, &info, Layout::default())));
    }
    // Added after the records: only imported records get a serial.
    let serial = NewField {
        options: Options::PLAIN
            .with_serial_on_create(true)
            .with_serial_increment(1),
        side: SideKeys {
            next_serial: Some("500".into()),
            ..SideKeys::default()
        },
        ..NewField::standard(DataType::Number)
    };
    ids.insert(
        "sN",
        ok(create_field(
            &mut f,
            T,
            "sN",
            &serial,
            WHO,
            Layout::default(),
        ))
        .0,
    );
    let occ = ok(read_occurrences(&f))
        .into_iter()
        .find(|(_, o)| o.def.as_ref().is_some_and(|d| d.table == T))
        .map(|(id, _)| id)
        .unwrap_or_else(|| panic!("no occurrence"));
    Io { f, ids, recs, occ }
}

impl Io {
    fn fields(&self) -> Vec<u32> {
        NAMES.iter().map(|n| self.ids[n]).collect()
    }
    /// Every field of the table, in id order (the five made with it
    /// first).
    fn all_fields(&self) -> Vec<u32> {
        ok(read_fields(&self.f, T)).fields.into_keys().collect()
    }
    fn options(&self, format: Format, charset: Charset) -> ExportOptions {
        ExportOptions {
            format,
            charset,
            occurrence: self.occ,
            fields: self.fields(),
            layout_formats: false,
        }
    }
    fn export(&self, file: &[u8], recs: &[u32], format: Format, charset: Charset) -> Vec<u8> {
        let o = self.options(format, charset);
        ok(export_text(file, T, recs, &o, fmlocale::fr_fr()))
    }
}

fn value(file: &[u8], id: u32, field: u32) -> String {
    let path = record_path(T, id).unwrap_or_else(|| panic!("no path"));
    let rec = ok(read_record(file, &path));
    let fid = ok(u16::try_from(field));
    rec.fields
        .get(&fid)
        .and_then(|r| r.get(&1))
        .cloned()
        .unwrap_or_default()
}

fn number(s: &str) -> Option<String> {
    let n = cal02::text_to_number(s, &cal02::Locale::FR_FR).ok()??;
    Some(n.to_text(&cal02::Locale::FR_FR))
}

fn date(s: &str) -> Option<i64> {
    let ctx = cal15::Ctx {
        locale: cal15::Locale::FrFr,
        current_year: 2026,
    };
    cal15::text::parse_date(s, &ctx).map(|d| d.0)
}

/// The step of `t` on file `name`, with its options stored (§2.6).
fn path_step(name: &str, t: &Transfer) -> Step {
    let paths = vec![SourcePath::file(name)];
    let s = match t {
        Transfer::Import(o) => import_records_step(paths, o),
        Transfer::Export(o) => export_records_step(paths, o),
    };
    s.unwrap_or_else(|| panic!("ids do not fit"))
}

/// A runtime on `io` with scripts `s0…` each holding one step after Set
/// Error Capture; the steps are stored in the file and read back from it
/// when run.
fn runtime(io: &Io, steps: Vec<Step>) -> (Runtime, Vec<u32>) {
    let mut f = io.f.clone();
    let mut sids = vec![];
    for (i, s) in steps.into_iter().enumerate() {
        let def = ScriptDef {
            name: format!("s{i}"),
            in_menu: true,
            full_access: false,
            steps: vec![set_error_capture(true), s],
        };
        sids.push(ok(create_script(
            &mut f,
            &def,
            None,
            WHO,
            Layout::default(),
        )));
    }
    let mut rt = ok(Runtime::new(f, Layout::default(), T));
    rt.path = PathBuf::from("/db/io.fmp12");
    rt.fs = Box::new(MemFs::default());
    (rt, sids)
}

fn import(io: &Io, cols: &[&str], format: Format) -> Transfer {
    let cols: Vec<u32> = cols.iter().map(|c| io.ids[c]).collect();
    Transfer::Import(ImportOptions::new(
        format,
        Charset::Windows,
        io.occ,
        &cols,
        &io.all_fields(),
    ))
}

fn import_step(io: &Io, name: &str, cols: &[&str], format: Format) -> Step {
    path_step(name, &import(io, cols, format))
}

#[test]
fn io01_text_import_export() {
    let mut t = Tally::default();
    let io = io();
    let all = io.recs.clone();

    // ---- Export, byte for byte ----
    let csv = io.export(&io.f, &all, Format::Csv, Charset::Windows);
    let want_csv_text = concat!(
        "\"a\"\"b\",\"16\",\"16/03/2020\",\"03:00:00\",\"16/03/2020 03:00:00\",\"29\"\r\n",
        "\"a\tb\",\"\",\"\",\"\",\"\",\"70\"\r\n",
        "\"l1\x0Bl2\",\"\",\"\",\"\",\"\",\"71\"\r\n",
        "\"c,d\",\"\",\"\",\"\",\"\",\"72\"\r\n",
        "\"  espaces  \",\"1,5\",\"15/01/2020\",\"08:30:00\",\"15/01/2020 08:30:00\",\"73\"\r\n",
        "\"mari\u{e9}\",\"\",\"\",\"\",\"\",\"74\"\r\n",
    );
    // é as the byte E9 (T06 checks that byte on its own).
    let want_csv = latin1(want_csv_text);
    t.check("CSV export, whole file", csv == want_csv, || h(&csv));
    let first = csv.split(|&b| b == b'\n').next().unwrap_or_default();
    t.check(
        "T01",
        first == b"\"a\"\"b\",\"16\",\"16/03/2020\",\"03:00:00\",\"16/03/2020 03:00:00\",\"29\"\r",
        || h(first),
    );

    let tab = io.export(&io.f, &all, Format::Tab, Charset::Windows);
    let want_tab = latin1(concat!(
        "a\"b\t16\t16/03/2020\t03:00:00\t16/03/2020 03:00:00\t29\r\n",
        "a b\t\t\t\t\t70\r\n",
        "l1\x0Bl2\t\t\t\t\t71\r\n",
        "c,d\t\t\t\t\t72\r\n",
        "  espaces  \t1,5\t15/01/2020\t08:30:00\t15/01/2020 08:30:00\t73\r\n",
        "mari\u{e9}\t\t\t\t\t74\r\n",
    ));
    t.check("Tab export, whole file", tab == want_tab, || h(&tab));
    let t02 = io.export(&io.f, &all[1..2], Format::Tab, Charset::Windows);
    t.check("T02", t02 == b"a b\t\t\t\t\t70\r\n", || h(&t02));

    let mer = io.export(&io.f, &all, Format::Merge, Charset::Windows);
    let want_mer = latin1(&format!(
        "t;n;d;h;ts;id\r\n{}",
        want_csv_text.replace("\",\"", "\";\"")
    ));
    t.check("Merge export, whole file", mer == want_mer, || h(&mer));
    t.check("T04", mer.starts_with(b"t;n;d;h;ts;id\r\n"), || h(&mer));

    let three = all[2..3].to_vec();
    let t03 = [Format::Tab, Format::Csv, Format::Merge].map(|fm| {
        let b = io.export(&io.f, &three, fm, Charset::Windows);
        b.windows(5).any(|w| w == b"l1\x0Bl2")
    });
    t.check("T03", t03 == [true; 3], || format!("{t03:?}"));

    let six = all[5..6].to_vec();
    let u8x = io.export(&io.f, &six, Format::Tab, Charset::Utf8);
    t.check(
        "T05",
        u8x.starts_with(&[0x6D, 0x61, 0x72, 0x69, 0xC3, 0xA9]),
        || h(&u8x),
    );
    let win = io.export(&io.f, &six, Format::Tab, Charset::Windows);
    t.check("T06", win.starts_with(b"mari\xE9\t"), || h(&win));
    t.check(
        "§2.1 default charset Windows",
        Charset::default() == Charset::Windows,
        String::new,
    );
    t.check(
        "§2.2 CR LF after the last line",
        [&csv, &tab, &mer].iter().all(|b| b.ends_with(b"\r\n")),
        String::new,
    );

    // ---- Import parsing ----
    let p = |s: &str, f| parse(s, f);
    let row = |v: &[&str]| v.iter().map(|s| s.to_string()).collect::<Vec<_>>();
    t.check(
        "T07 parse",
        p("\"i2 q\"\"q\",2,01/02/2020", Format::Csv) == vec![row(&["i2 q\"q", "2", "01/02/2020"])],
        || format!("{:?}", p("\"i2 q\"\"q\",2,01/02/2020", Format::Csv)),
    );
    t.check(
        "T08 parse",
        p("\"i4 multi\nline\",\"4\",\"\"\r\n", Format::Csv)
            == vec![row(&["i4 multi\rline", "4", ""])],
        String::new,
    );
    t.check(
        "§2.3 text after closing quote",
        p("\"i7 \"\"inner\"\" end\"x", Format::Csv) == vec![row(&["i7 \"inner\" endx"])],
        String::new,
    );
    t.check(
        "§2.3 unquoted kept with spaces",
        p("i3 plain ,x", Format::Csv) == vec![row(&["i3 plain ", "x"])],
        String::new,
    );
    t.check(
        "§2.3 VT in quotes, comma in quotes",
        p("\"a\x0Bb\",\"c,d\"", Format::Csv) == vec![row(&["a\rb", "c,d"])],
        String::new,
    );
    t.check(
        "§2.3 LF line ends, last line without end",
        p("a,1\nb,2\r\nc,3", Format::Csv)
            == vec![row(&["a", "1"]), row(&["b", "2"]), row(&["c", "3"])],
        String::new,
    );
    t.check(
        "T09 parse",
        p("\"j4 quoted\"\t4", Format::Tab) == vec![row(&["\"j4 quoted\"", "4"])],
        String::new,
    );
    t.check(
        "§2.3 tab: quotes as data, VT",
        p("j1 \"q\"\tl1\x0Bl2\r\n", Format::Tab) == vec![row(&["j1 \"q\"", "l1\rl2"])],
        String::new,
    );
    t.check(
        "§2.3 Windows été",
        decode(b"\xE9t\xE9") == "été",
        String::new,
    );
    t.check(
        "§2.3 UTF-8 été",
        decode("été".as_bytes()) == "été",
        String::new,
    );

    // ---- Import steps ----
    let csv_in = "\"i1\",\"1,5\",\"15/01/2020\"\r\n\"i2 q\"\"q\",2,01/02/2020\r\n\"i4 multi\nline\",\"4\",\"\"\r\ni3 plain , 3 ,1/2/2020\r\n\"i7 \"\"inner\"\" end\"x,6.5,2020-03-04\n\"i8 \u{e9}t\u{e9}\",8,";
    let tab_in = "\"j4 quoted\"\t4\r\nj1 \"q\"\t1\r\n";
    let utf8_in = "été,9\r\n";
    let cols = ["t", "n", "d"];
    let (mut rt, s) = runtime(
        &io,
        vec![
            import_step(&io, "in.csv", &cols, Format::Csv),
            import_step(&io, "in.tab", &cols, Format::Tab),
            import_step(&io, "absent.csv", &cols, Format::Csv),
            import_step(&io, "u8.csv", &cols, Format::Csv),
            path_step(
                "out.csv",
                &Transfer::Export(io.options(Format::Csv, Charset::Windows)),
            ),
        ],
    );
    // The CSV input in windows-1252 (é = E9): chars ≤ FF as bytes.
    let win_bytes = latin1(csv_in);
    rt.fs.write(Path::new("/db/in.csv"), &win_bytes);
    rt.fs.write(Path::new("/db/in.tab"), tab_in.as_bytes());
    rt.fs.write(Path::new("/db/u8.csv"), utf8_in.as_bytes());

    ok(rt.run(s[0], Value::empty(), &mut Lit));
    t.check("import CSV error 0", rt.last_error() == 0, || {
        rt.last_error().to_string()
    });
    let got = rt.found_ids();
    t.check("§2.4 found set = imported (6)", got.len() == 6, || {
        format!("{got:?}")
    });
    let (ft, fnum, fd, fs) = (io.ids["t"], io.ids["n"], io.ids["d"], io.ids["sN"]);
    let v = |rt: &Runtime, i: usize, f: u32| value(&rt.file, rt.found_ids()[i], f);
    t.check(
        "T07",
        v(&rt, 1, ft) == "i2 q\"q" && v(&rt, 1, fnum) == "2",
        || v(&rt, 1, ft),
    );
    t.check(
        "T07 date 1 February",
        date(&v(&rt, 1, fd)) == Some(cal15::cal::serial(2020, 2, 1)),
        || v(&rt, 1, fd),
    );
    t.check(
        "T08",
        v(&rt, 2, ft) == "i4 multi\rline" && v(&rt, 2, fnum) == "4" && v(&rt, 2, fd).is_empty(),
        || format!("{:?}", v(&rt, 2, ft)),
    );
    t.check("§2.3 i3 plain kept", v(&rt, 3, ft) == "i3 plain ", || {
        v(&rt, 3, ft)
    });
    t.check(
        "§2.4 ' 3 ' stored, reads 3",
        v(&rt, 3, fnum) == " 3 " && number(&v(&rt, 3, fnum)).as_deref() == Some("3"),
        || v(&rt, 3, fnum),
    );
    t.check(
        "§2.4 1/2/2020 = 1 February",
        date(&v(&rt, 3, fd)) == Some(cal15::cal::serial(2020, 2, 1)),
        || v(&rt, 3, fd),
    );
    t.check(
        "§2.4 1,5 reads 1.5, 15/01/2020",
        number(&v(&rt, 0, fnum)).as_deref() == Some("1,5")
            && date(&v(&rt, 0, fd)) == Some(cal15::cal::serial(2020, 1, 15)),
        || v(&rt, 0, fnum),
    );
    t.check(
        "§2.3 i7 appended",
        v(&rt, 4, ft) == "i7 \"inner\" endx",
        || v(&rt, 4, ft),
    );
    t.check(
        "T10",
        v(&rt, 4, fnum) == "6.5" && number(&v(&rt, 4, fnum)).as_deref() == Some("65"),
        || v(&rt, 4, fnum),
    );
    t.check(
        "§2.4 2020-03-04 not a date",
        v(&rt, 4, fd) == "2020-03-04" && date("2020-03-04").is_none(),
        || v(&rt, 4, fd),
    );
    t.check(
        "§2.3 Windows import été",
        v(&rt, 5, ft) == "i8 été",
        || v(&rt, 5, ft),
    );
    let serials: Vec<String> = (0..6).map(|i| v(&rt, i, fs)).collect();
    t.check(
        "REC-06 serials on imported records",
        serials == ["500", "501", "502", "503", "504", "505"],
        || format!("{serials:?}"),
    );
    t.check(
        "§2.5 invalid values: LastError 0",
        rt.last_error() == 0,
        String::new,
    );

    ok(rt.run(s[1], Value::empty(), &mut Lit));
    let n = rt.found_count();
    t.check(
        "T09",
        n == 2 && v(&rt, 0, ft) == "\"j4 quoted\"" && v(&rt, 1, ft) == "j1 \"q\"",
        || format!("{n} {}", v(&rt, 0, ft)),
    );
    let before = rt.found_ids();
    ok(rt.run(s[2], Value::empty(), &mut Lit));
    t.check(
        "T11",
        rt.last_error() == 100 && rt.found_ids() == before,
        || rt.last_error().to_string(),
    );
    ok(rt.run(s[3], Value::empty(), &mut Lit));
    t.check(
        "§2.3 UTF-8 import été",
        rt.found_count() == 1 && v(&rt, 0, ft) == "été",
        || v(&rt, 0, ft),
    );

    // ---- Export step over the found set (T09's two records) ----
    ok(rt.run(s[1], Value::empty(), &mut Lit));
    ok(rt.run(s[4], Value::empty(), &mut Lit));
    let out = rt.fs.read(Path::new("/db/out.csv")).unwrap_or_default();
    let want = b"\"\"\"j4 quoted\"\"\",\"4\",\"\",\"\",\"\",\"\"\r\n\"j1 \"\"q\"\"\",\"1\",\"\",\"\",\"\",\"\"\r\n";
    t.check("Export step on found set", out == want, || h(&out));

    // ---- Round trips: export, import into the table, export again ----
    for (fm, cs) in [
        (Format::Csv, Charset::Windows),
        (Format::Csv, Charset::Utf8),
        (Format::Tab, Charset::Windows),
        (Format::Tab, Charset::Utf8),
    ] {
        let label = format!("round trip {fm:?} {cs:?}");
        let (mut rt, s) = runtime(&io, vec![import_step(&io, "rt.txt", &NAMES, fm)]);
        let first = io.export(&io.f, &all, fm, cs);
        rt.fs.write(Path::new("/db/rt.txt"), &first);
        ok(rt.run(s[0], Value::empty(), &mut Lit));
        let again = io.export(&rt.file, &rt.found_ids(), fm, cs);
        t.check(&label, again == first && rt.found_count() == 6, || {
            h(&again)
        });
        if fm == Format::Csv {
            let back = value(&rt.file, rt.found_ids()[2], io.ids["t"]);
            let tabbed = value(&rt.file, rt.found_ids()[1], io.ids["t"]);
            t.check(
                &format!("{label}: ¶ and TAB back"),
                back == "l1\rl2" && tabbed == "a\tb",
                || format!("{back:?} {tabbed:?}"),
            );
        }
    }

    // ---- Steps: codes, no options ----
    t.check(
        "§2.1 codes",
        (IMPORT_RECORDS, EXPORT_RECORDS) == (35, 36),
        String::new,
    );
    let mut bare = path_step(
        "x.csv",
        &Transfer::Export(io.options(Format::Csv, Charset::Windows)),
    );
    bare.raw.clear();
    let (mut rt, s) = runtime(&io, vec![bare]);
    ok(rt.run(s[0], Value::empty(), &mut Lit));
    t.check("step without options: 5", rt.last_error() == 5, || {
        rt.last_error().to_string()
    });

    storage(&mut t, &io);

    t.report("IO-01");
}

fn hx(s: &str) -> Vec<u8> {
    let s: String = s.chars().filter(char::is_ascii_hexdigit).collect();
    (0..s.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(&s[i..i + 2], 16).unwrap_or(0))
        .collect()
}

/// §2.6: the stored samples, byte for byte, and a round trip through the
/// file.
fn storage(t: &mut Tally, io: &Io) {
    let occ = |_: u32| "04 03D00001";
    t.check("§2.6 occurrence 1 = 03D00001", io.occ == 1_065_089, || {
        io.occ.to_string()
    });
    t.check(
        "§2.6 fields t…id = 6…11",
        io.fields() == [6, 7, 8, 9, 10, 11] && io.all_fields().len() == 12,
        || format!("{:?} {:?}", io.fields(), io.all_fields()),
    );

    // Records: code, parameter and flags.
    let rec = |s: &Step| {
        let r = ok(encode_step(s));
        (h(&r[20..22]), h(&r[22..26]), h(&r[26..28]))
    };
    let want = |c: &str, p: &str, f: &str| (c.to_string(), p.to_string(), f.to_string());
    let tab8 = Transfer::Export(io.options(Format::Tab, Charset::Utf8));
    let exp = path_step("out.tab", &tab8);
    t.check(
        "§2.6 Export record 0024 00000200 82A0",
        exp.code == EXPORT_RECORDS && rec(&exp) == want("00 24", "00 00 02 00", "82 A0"),
        || format!("{:?}", rec(&exp)),
    );
    let mut imp_o = import(io, &["t", "n", "d"], Format::Csv);
    if let Transfer::Import(o) = &mut imp_o {
        o.charset = Charset::Utf8;
    }
    let imp = path_step("in_utf8.csv", &imp_o);
    t.check(
        "§2.6 Import record 0023 00010200 80A2",
        imp.code == IMPORT_RECORDS && rec(&imp) == want("00 23", "00 01 02 00", "80 A2"),
        || format!("{:?}", rec(&imp)),
    );

    // Key 85: the tab export in UTF-8 of t, n, d, h, ts, id.
    let mut want85 = String::from("0006");
    for f in 6..=11 {
        want85 += &format!(
            "{} 02 01 {f:02X} 00 01 02 01 00 02 01 00 00 01",
            occ(io.occ)
        );
    }
    want85 += "00 00 00 04 01";
    let k85 = exp.raw.get(&0x85).cloned().unwrap_or_default();
    t.check("§2.6 key 85 (tab, UTF-8)", k85 == hx(&want85), || h(&k85));
    let mut on = io.options(Format::Csv, Charset::Windows);
    on.layout_formats = true;
    let k = export_records_step(vec![], &on)
        .and_then(|s| s.raw.get(&0x85).cloned())
        .unwrap_or_default();
    t.check(
        "§2.6 key 85 tail: layout formats on, Windows",
        k.ends_with(&[0, 0, 1, 0, 1]),
        || h(&k),
    );
    // Keys 86 and 87.
    for (fm, w) in [
        (Format::Tab, "54 41 42 53 00 01"),
        (Format::Csv, "43 4F 4D 53 00 01"),
        (Format::Merge, "4D 52 47 45 00 01"),
    ] {
        let got = export_records_step(vec![], &io.options(fm, Charset::Windows))
            .and_then(|s| s.raw.get(&0x86).cloned())
            .unwrap_or_default();
        t.check(&format!("§2.6 key 86 {fm:?}"), got == hx(w), || h(&got));
    }
    let k87 = hx("FF FF FF FF FF FF 01 53");
    t.check(
        "§2.6 key 87",
        exp.raw.get(&0x87) == Some(&k87) && imp.raw.get(&0x87) == Some(&k87),
        String::new,
    );
    t.check(
        "§2.6 key 86 on import",
        imp.raw.get(&0x86) == Some(&hx("43 4F 4D 53 00 01")),
        String::new,
    );

    // Key 84: occurrence, 00 02, UTF-8 05, the 12 fields: 6, 7, 8
    // imported, then the others not imported.
    let mut want84 = format!("{} 00 02 05 000C", occ(io.occ));
    let order = [6, 7, 8]
        .map(|f| (f, 0))
        .into_iter()
        .chain([1, 2, 3, 4, 5, 9, 10, 11, 12].map(|f| (f, 1)));
    for (f, b) in order {
        want84 += &format!("02 01 {f:02X} {b:02X}");
    }
    let k84 = imp.raw.get(&0x84).cloned().unwrap_or_default();
    t.check(
        "§2.6 key 84 (CSV, UTF-8, t n d)",
        k84 == hx(&want84),
        || h(&k84),
    );
    let mut want_f0 = String::from("00 000C");
    for f in 1..=12 {
        want_f0 += &format!("02 01 {f:02X} {:02X}", if f <= 5 { 2 } else { 0 });
    }
    let f0 = imp.raw.get(&0xF0).cloned().unwrap_or_default();
    t.check("§2.6 key F0", f0 == hx(&want_f0), || h(&f0));
    let mut win = imp_o.clone();
    if let Transfer::Import(o) = &mut win {
        o.charset = Charset::Windows;
    }
    let k = path_step("x", &win)
        .raw
        .get(&0x84)
        .cloned()
        .unwrap_or_default();
    t.check("§2.6 key 84 Windows = 00", k.get(7) == Some(&0), || h(&k));

    // The path lists of part 0000 key 82 (SCH-05 §2.2).
    let var = encode_paths(&[SourcePath::parse("$f")]).unwrap_or_default();
    t.check(
        "§2.6 path $f = 00000001 00 00 02 7E3C",
        var == hx("00000001 00 00 02 7E3C"),
        || h(&var),
    );
    let p = imp.parts.get(&0).and_then(|p| p.paths.clone());
    t.check(
        "§2.6 import path file:in_utf8.csv",
        p == Some(vec![SourcePath::file("in_utf8.csv")]),
        || format!("{p:?}"),
    );

    // Decoding, and a round trip through the file.
    t.check(
        "§2.6 options read back",
        transfer_of(&exp) == Some(tab8.clone()) && transfer_of(&imp) == Some(imp_o.clone()),
        || format!("{:?}", transfer_of(&imp)),
    );
    let mut f = io.f.clone();
    let mut odd = exp.clone();
    odd.flags &= !0x8000;
    let def = ScriptDef {
        name: "st".into(),
        in_menu: true,
        full_access: false,
        steps: vec![exp.clone(), imp.clone(), odd.clone()],
    };
    let id = ok(create_script(&mut f, &def, None, WHO, Layout::default()));
    let back = ok(read_scripts(&f))
        .remove(&id)
        .map(|e| e.steps)
        .unwrap_or_default();
    let same = |a: &Step, b: &Step| a.raw == b.raw && a.parts == b.parts && rec(a) == rec(b);
    t.check(
        "§2.6 stored steps round-trip (🔸 flags kept)",
        back.len() == 3
            && same(&back[0], &exp)
            && same(&back[1], &imp)
            && same(&back[2], &odd)
            && transfer_of(&back[2]) == Some(tab8),
        || format!("{back:?}"),
    );
    let mut cs = exp.clone();
    if let Some(v) = cs.raw.get_mut(&0x85)
        && let Some(b) = v.iter_mut().rev().nth(1)
    {
        *b = 3;
    }
    t.check(
        "§2.6 unread character set: no options",
        transfer_of(&cs).is_none(),
        String::new,
    );
}
