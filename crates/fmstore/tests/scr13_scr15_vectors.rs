//! SCR-15 §2.1–§2.3, §3 (F01–F05) and SCR-13 §2.1, §3 (V01–V04) through
//! [`fmstore::scripts`] and [`fmstore::runtime`], on a synthetic `sf`-like
//! file: table `fnd` (occurrence `D00001`), fields `t` (6), `n` (7), `d`,
//! `h`, `ts`, `r` (3 repetitions) and `sN` (serial, next 120), and 69
//! records with ids 1–33, 52–68 and 76–94.
//!
//! The data is chosen to give the vectors' results: `t` = `Jean Dupont`
//! (2), `jean-pierre Martin` (3), `Marie` / `marié` / `MARIE` (4, 5, 6),
//! `Paul Jean` (31); `n` = 10, `1,5`, `−3` for 4, 5, 6, 18 for 31, above 5
//! for the 16 other ids F01 leaves out, 5 or less (or empty) elsewhere.
//!
//! One session runs the vectors in the order the spec's file states imply:
//! F02, F03, F04 (records 3–6 as created), then SCR-13 V01 (record 3 loses
//! `jean`), V02, V03 (4, 5, 6 get `n` ≥ 100), then F01. V01 runs after a
//! Show All, since F04 leaves a 3-record found set.
//!
//! The test [`Calc`] knows the vectors' formulas: `LOG label` appends
//! `label=LastError/fcFoundCount/rnRecordNumber/idRecordID/ssSortState/
//! wmWindowMode/[ids ];` to `$$L`, `RNUM` is `"R" & Get ( RecordNumber )`,
//! and a few named logs. Run with `--nocapture` for the summaries.
#![allow(clippy::panic)]

mod common;

use std::collections::{BTreeMap, HashMap};

use cal01::Value;
use common::Tally;
use fmstore::fields::{DataType, NewField, SideKeys, create_field};
use fmstore::header::Header;
use fmstore::occurrences::read_occurrences;
use fmstore::options::Options;
use fmstore::record::Record;
use fmstore::records::{FieldInfo, create_record, delete_record, next_serial_value};
use fmstore::runtime::{Calc, Now, Runtime};
use fmstore::scripts::{
    self, FieldRef, GoTo, Part, Replace, ScriptDef, SortEntry, Step, StoredRequest, commit_records,
    constrain_found_set, create_script, encode_step, enter_find_mode, extend_found_set,
    go_to_record, insert_current_date, insert_current_time, insert_current_user_name,
    insert_from_index, insert_text, modify_last_find, omit_multiple, omit_record, perform_find,
    perform_find_with, read_scripts, relookup, replace_field_contents, revert_record, set_field,
    set_variable, show_all, show_omitted, sort_records, unsort,
};
use fmstore::stream::FullKey;
use fmstore::tables::{Author, create_table};
use fmstore::tree::{ItemKey, build_items, scan_items};
use fmstore::update::Layout;

const WHO: Author<'static> = Author {
    user: "user1ab",
    account: "Admin",
};
const T: u32 = 129;

/// A stored value, or nothing.
type Bytes = Option<Vec<u8>>;
const DATE: &str = "30/11/2026";
const TIME: &str = "10:20:30";
const TS: &str = "01/01/2026 10:00:00";

fn ok<T, E: std::fmt::Debug>(r: Result<T, E>) -> T {
    match r {
        Ok(v) => v,
        Err(e) => panic!("unexpected error: {e:?}"),
    }
}

fn lay() -> Layout {
    Layout::default()
}

fn c(src: &str) -> scripts::Calc {
    scripts::Calc {
        source: src.as_bytes().to_vec(),
        exec: src.as_bytes().to_vec(),
    }
}

fn text(v: &Value) -> String {
    match v {
        Value::Text(s) => s.clone(),
        v => v.to_text(fmlocale::fr_fr()),
    }
}

fn hex(s: &str) -> Vec<u8> {
    let h: String = s.split_whitespace().collect();
    (0..h.len() / 2)
        .map(|i| u8::from_str_radix(&h[2 * i..2 * i + 2], 16).unwrap_or(0))
        .collect()
}

fn x(b: &[u8]) -> String {
    b.iter().map(|b| format!("{b:02X}")).collect()
}

/// A text as stored: ASCII, XOR `5A`.
fn xor(s: &str) -> String {
    x(&s.bytes().map(|b| b ^ 0x5A).collect::<Vec<_>>())
}

/// Bytes 18–27 (repetition, code, param, flags) as `rrrr cccc pppppppp ffff`.
fn tail(s: &Step) -> String {
    let r = ok(encode_step(s));
    format!(
        "{} {} {} {}",
        x(&r[18..20]),
        x(&r[20..22]),
        x(&r[22..26]),
        x(&r[26..28])
    )
}

/// The `sf`-like file.
struct Sf {
    f: Vec<u8>,
    fr: HashMap<&'static str, FieldRef>,
}

fn n_of(i: u32) -> String {
    const OUT: [u32; 16] = [8, 9, 10, 12, 17, 18, 19, 20, 21, 23, 25, 26, 27, 28, 29, 30];
    match i {
        2 => "2".into(),
        4 => "10".into(),
        5 => "1,5".into(),
        6 => "-3".into(),
        31 => "18".into(),
        32 => "7".into(),
        i if OUT.contains(&i) => (6 + i % 5).to_string(),
        i if i % 3 == 0 => String::new(),
        i => (i % 6).to_string(),
    }
}

fn t_of(i: u32) -> String {
    match i {
        1 => String::new(),
        2 => "Jean Dupont".into(),
        3 => "jean-pierre Martin".into(),
        4 => "Marie".into(),
        5 => "marié".into(),
        6 => "MARIE".into(),
        31 => "Paul Jean".into(),
        i => format!("nom {i}"),
    }
}

impl Sf {
    fn new() -> Self {
        let mut f = ok(build_items(Header::new(0x1000), &[], lay()));
        ok(create_table(&mut f, "fnd", WHO, lay()));
        let occ = ok(read_occurrences(&f))
            .into_iter()
            .find(|(_, o)| o.def.as_ref().is_some_and(|d| d.table == T))
            .map(|(id, _)| id)
            .unwrap_or_else(|| panic!("no occurrence"));
        let mut ids = HashMap::new();
        let add = |f: &mut Vec<u8>,
                   ids: &mut HashMap<&'static str, u32>,
                   name: &'static str,
                   spec: NewField| {
            ids.insert(name, ok(create_field(f, T, name, &spec, WHO, lay())).0);
        };
        add(&mut f, &mut ids, "t", NewField::standard(DataType::Text));
        add(&mut f, &mut ids, "n", NewField::standard(DataType::Number));
        add(&mut f, &mut ids, "d", NewField::standard(DataType::Date));
        add(&mut f, &mut ids, "h", NewField::standard(DataType::Time));
        add(
            &mut f,
            &mut ids,
            "ts",
            NewField::standard(DataType::Timestamp),
        );
        add(
            &mut f,
            &mut ids,
            "r",
            NewField {
                repetitions: 3,
                ..NewField::standard(DataType::Text)
            },
        );
        let info = ok(FieldInfo::from_catalog(&f, T));
        let id = |n: &str| ok(u16::try_from(ids[n]));
        let (tf, nf, tsf, rf) = (id("t"), id("n"), id("ts"), id("r"));
        for i in 1..=94u32 {
            let mut r = Record::default();
            let mut put = |f: u16, rep: u16, v: String| {
                if !v.is_empty() {
                    r.fields.entry(f).or_default().insert(rep, v);
                }
            };
            put(tf, 1, t_of(i));
            put(nf, 1, n_of(i));
            let ts = match i {
                4 => "01/02/2020 12:00:00",
                5 => "29/02/2020 23:59:59",
                6 => "31/12/2019 00:00:00",
                _ => "",
            };
            put(tsf, 1, ts.into());
            if i == 2 {
                for (rep, v) in [(1, "1"), (2, "abc"), (3, "3")] {
                    put(rf, rep, v.into());
                }
            }
            ok(create_record(&mut f, T, &r, &info, lay()));
        }
        for i in (34..=51).chain(69..=75) {
            ok(delete_record(&mut f, T, i, lay()));
        }
        // Created after the records, so none of them got a serial.
        add(
            &mut f,
            &mut ids,
            "sN",
            NewField {
                options: Options::PLAIN
                    .with_serial_on_create(true)
                    .with_serial_increment(1),
                side: SideKeys {
                    next_serial: Some("120".into()),
                    ..SideKeys::default()
                },
                ..NewField::standard(DataType::Number)
            },
        );
        let fr = ids
            .into_iter()
            .map(|(n, field)| {
                (
                    n,
                    FieldRef {
                        occurrence: occ,
                        field,
                    },
                )
            })
            .collect();
        Sf { f, fr }
    }

    fn script(f: &mut Vec<u8>, name: &str, steps: Vec<Step>) -> u32 {
        let def = ScriptDef {
            name: name.into(),
            in_menu: true,
            full_access: false,
            steps,
        };
        ok(create_script(f, &def, None, WHO, lay()))
    }
}

/// The field references, for building requests while the file is borrowed.
static FR: std::sync::OnceLock<HashMap<&'static str, FieldRef>> = std::sync::OnceLock::new();

fn req(omit: bool, crit: &[(&str, &str)]) -> StoredRequest {
    let fr = FR.get().unwrap_or_else(|| panic!("no fields"));
    StoredRequest {
        omit,
        criteria: crit
            .iter()
            .map(|(f, t)| (fr[f], (*t).to_string()))
            .collect(),
    }
}

/// The test evaluator.
struct Eval {
    fid: HashMap<&'static str, u16>,
}

impl Eval {
    fn field(&self, rt: &Runtime, name: &str, rep: u16) -> String {
        rt.window()
            .record
            .record(&rt.file)
            .ok()
            .and_then(|r| r.fields.get(&self.fid[name])?.get(&rep).cloned())
            .unwrap_or_default()
    }
}

fn log(rt: &Runtime, label: &str) -> String {
    let ids: String = if rt.window_mode() == 1 {
        String::new()
    } else {
        rt.found_ids().iter().map(|i| format!("{i} ")).collect()
    };
    format!(
        "{label}={}/fc{}/rn{}/id{}/ss{}/wm{}/[{ids}];",
        rt.last_error(),
        rt.found_count(),
        rt.record_number(),
        rt.record_id(),
        rt.sort_state(),
        rt.window_mode()
    )
}

impl Calc for Eval {
    fn eval(&mut self, f: &scripts::Calc, rt: &mut Runtime) -> Result<Value, u16> {
        let src = String::from_utf8_lossy(&f.source).into_owned();
        let l = text(&rt.variable("$$L", 1));
        let b = |b: bool| u8::from(b);
        let out = match src.as_str() {
            "RNUM" => format!("R{}", rt.record_number()),
            "V01ins" => format!("{l}ins={}/{};", rt.last_error(), self.field(rt, "t", 1)),
            "V01dt" => format!(
                "{l}date={}/time={}/open={};",
                b(self.field(rt, "d", 1) == DATE),
                b(self.field(rt, "h", 1) == TIME),
                rt.window().record.open_state()
            ),
            "V01user" => format!(
                "{l}user={}/{};",
                b(self.field(rt, "t", 1) == rt.user_name),
                rt.window().record.open_state()
            ),
            "V02" => format!(
                "{l}rep={}/{},{},{};",
                rt.last_error(),
                self.field(rt, "r", 1),
                self.field(rt, "r", 2),
                self.field(rt, "r", 3)
            ),
            s => match s.strip_prefix("LOG ") {
                Some(label) => format!("{l}{}", log(rt, label)),
                None => s.trim_matches('"').to_string(),
            },
        };
        Ok(Value::Text(out))
    }
    fn text(&self, v: &Value) -> String {
        text(v)
    }
    fn truth(&self, v: &Value) -> bool {
        let s = text(v);
        !s.is_empty() && s != "0"
    }
}

fn lg(label: &str) -> Step {
    set_variable("$$L", c(&format!("LOG {label}")), c("1"))
}

fn named(src: &str) -> Step {
    set_variable("$$L", c(src), c("1"))
}

fn go(n: u32) -> Step {
    go_to_record(GoTo::ByCalc(c(&n.to_string())))
}

fn run(rt: &mut Runtime, id: u32, ev: &mut Eval) -> String {
    rt.set_variable("$$L", 1, Value::empty());
    ok(rt.run(id, Value::empty(), ev));
    text(&rt.variable("$$L", 1))
}

/// The stored value at `path` (`/`-separated hex keys).
fn val(f: &[u8], path: &str) -> Option<Vec<u8>> {
    let p: FullKey = path.split('/').map(hex).collect();
    ok(scan_items(f))
        .into_iter()
        .collect::<BTreeMap<_, _>>()
        .get(&ItemKey::value(p))
        .cloned()
}

fn key(id: u32) -> String {
    assert!(id < 128);
    format!("{id:02X}")
}

#[test]
fn scr13_scr15_vectors() {
    let mut s15 = Tally::default();
    let mut s13 = Tally::default();
    let mut sf = Sf::new();
    let _ = FR.set(sf.fr.clone());
    let (t, n) = (sf.fr["t"], sf.fr["n"]);
    let occ = t.occurrence;

    // ---- SCR-15 §2.1: step records ----
    let marie = || vec![req(false, &[("t", "Marie")])];
    let order = vec![
        SortEntry::new(occ, t.field, false),
        SortEntry::new(occ, n.field, true),
    ];
    let cases: Vec<(&str, Step, &str)> = vec![
        ("Show All", show_all(), "0000 0017 00000000 0000"),
        (
            "Show Omitted Only",
            show_omitted(),
            "0000 001B 00000000 0000",
        ),
        ("Omit Record", omit_record(), "0000 0019 00000000 0000"),
        (
            "Omit Multiple",
            omit_multiple(c("2"), false),
            "0000 001A 00000000 4080",
        ),
        (
            "Sort Records [restore; no dialog]",
            sort_records(Some(order.clone()), false),
            "0000 0027 00000200 8080",
        ),
        ("Unsort", unsort(), "0000 0015 00000000 0000"),
        (
            "Modify Last Find",
            modify_last_find(),
            "0000 0018 00000000 0000",
        ),
        (
            "Perform Find [restore]",
            perform_find_with(marie()),
            "0000 001C 00000200 8000",
        ),
        ("Perform Find", perform_find(), "0000 001C 00000000 0000"),
        (
            "Constrain [restore]",
            constrain_found_set(marie()),
            "0000 007E 00000200 8000",
        ),
        (
            "Extend [restore]",
            extend_found_set(marie()),
            "0000 007F 00000200 8000",
        ),
        (
            "Enter Find Mode",
            enter_find_mode(),
            "0000 0016 00000000 0000",
        ),
    ];
    for (name, step, want) in cases {
        let got = tail(&step);
        s15.check(&format!("§2.1 {name}"), got == want, || got.clone());
    }

    // ---- F05: stored nodes ----
    let zx = Sf::script(
        &mut sf.f,
        "zx",
        vec![sort_records(Some(order.clone()), false)],
    );
    let f2s = Sf::script(
        &mut sf.f,
        "f2s",
        vec![perform_find_with(vec![
            req(false, &[("t", "Marie")]),
            req(true, &[("n", ">5")]),
        ])],
    );
    let one = Sf::script(&mut sf.f, "one", vec![perform_find_with(marie())]);
    let node = |id: u32, rest: &str| format!("11/05/{}/05/01/{rest}", key(id));
    let sort_hex = "00000002 \
        0403D00001 020106 0001 020100 020100 0001 00 00 00000000 \
        0403D00001 020107 0001 020100 020100 0001 00 01 00000000";
    let checks: Vec<(String, String, Bytes)> = vec![
        ("sort 0A".into(), node(zx, "0A"), Some(hex(sort_hex))),
        (
            "06/06 count 2".into(),
            node(f2s, "06/06/00"),
            Some(hex("0102")),
        ),
        (
            "06/05 two requests".into(),
            node(f2s, "06/05/00"),
            Some(hex("00000006")),
        ),
        (
            "06/06/01 t = Marie".into(),
            node(f2s, "06/06/01/0003D000010106"),
            Some(hex(&xor("Marie"))),
        ),
        (
            "06/06/02 omit marker".into(),
            node(f2s, "06/06/02/00"),
            Some(vec![]),
        ),
        (
            "06/06/02 n = >5".into(),
            node(f2s, "06/06/02/0003D000010107"),
            Some(hex(&xor(">5"))),
        ),
        (
            "06/06/01 no omit marker".into(),
            node(f2s, "06/06/01/00"),
            None,
        ),
        (
            "06/06 count 1".into(),
            node(one, "06/06/00"),
            Some(hex("0101")),
        ),
        (
            "06/05 one request".into(),
            node(one, "06/05/01"),
            Some(vec![]),
        ),
    ];
    for (name, path, want) in checks {
        let got = val(&sf.f, &path);
        s15.check(&format!("F05 {name}"), got == want, || {
            format!("{path}: {:?}", got.as_deref().map(x))
        });
    }
    let all = ok(read_scripts(&sf.f));
    let back = &all[&f2s].steps[0];
    s15.check(
        "F05 requests read back",
        back.requests
            == Some(vec![
                req(false, &[("t", "Marie")]),
                req(true, &[("n", ">5")]),
            ]),
        || format!("{:?}", back.requests),
    );
    let back = &all[&zx].steps[0];
    s15.check(
        "F05 sort read back",
        back.sort.as_ref() == Some(&order),
        || format!("{:?}", back.sort),
    );

    // ---- SCR-13 §2.1 / V04: step records ----
    let v04: Vec<(&str, Step, &str)> = vec![
        (
            "Set Field r[2]",
            Step {
                repetition: 2,
                ..set_field(sf.fr["r"], c("\"v\""))
            },
            "0002 004C 00000000 4001",
        ),
        (
            "Insert Text",
            insert_text(t, "ins"),
            "0001 003D 00000000 1005",
        ),
        (
            "Insert Current Date",
            insert_current_date(sf.fr["d"]),
            "0001 000D 00000000 1001",
        ),
        (
            "Insert Current Time",
            insert_current_time(sf.fr["h"]),
            "0001 000E 00000000 1001",
        ),
        (
            "Insert Current User Name",
            insert_current_user_name(t),
            "0001 003C 00000000 1001",
        ),
        (
            "Insert From Index (code)",
            insert_from_index(t),
            "0001 000B 00000000 1001",
        ),
        ("Relookup (code)", relookup(t), "0001 0028 00000000 0080"),
        (
            "Replace [calc]",
            replace_field_contents(t, Replace::Calc(c("RNUM"))),
            "0001 005B 00000000 4081",
        ),
        (
            "Replace [serial, custom]",
            replace_field_contents(
                n,
                Replace::Serial {
                    start: "100".into(),
                    increment: 2,
                    entry_options: false,
                    update: false,
                },
            ),
            "0001 005B 00000000 0085",
        ),
        (
            "Replace [current contents]",
            replace_field_contents(sf.fr["ts"], Replace::Current),
            "0001 005B 00000000 0081",
        ),
    ];
    for (name, step, want) in &v04 {
        let got = tail(step);
        s13.check(&format!("§2.1 {name}"), got == *want, || got.clone());
    }
    let steps: Vec<Step> = v04.iter().map(|v| v.1.clone()).collect();
    let zy = Sf::script(&mut sf.f, "zy", steps);
    let p = |step: u32, rest: &str| val(&sf.f, &format!("11/05/{}/05/{step:02X}/{rest}", key(zy)));
    let parts: Vec<(&str, Bytes, Bytes)> = vec![
        (
            "Insert Text 0000/01",
            p(2, "0000/01"),
            Some(hex(&xor("ins"))),
        ),
        ("Replace calc mode", p(8, "0001/03"), Some(hex("00000003"))),
        (
            "Replace calc 0000/05",
            p(8, "0000/05/06"),
            Some(b"RNUM".to_vec()),
        ),
        (
            "Replace serial mode",
            p(9, "0001/03"),
            Some(hex("00000002")),
        ),
        ("Replace increment", p(9, "0002/03"), Some(hex("00000002"))),
        ("Replace start", p(9, "0003/01"), Some(hex(&xor("100")))),
        ("Replace 0004", p(9, "0004/03"), Some(vec![0])),
        ("Replace 0005", p(9, "0005/03"), Some(vec![0])),
        ("Replace 0006", p(9, "0006/03"), Some(vec![0])),
        (
            "Replace current mode",
            p(10, "0001/03"),
            Some(hex("00000001")),
        ),
    ];
    for (name, got, want) in parts {
        s13.check(&format!("V04 {name}"), got == want, || {
            format!("{:?}", got.as_deref().map(x))
        });
    }
    let read = ok(read_scripts(&sf.f));
    let back: Vec<Step> = read[&zy].steps.clone();
    let same = back
        .iter()
        .zip(&v04)
        .all(|(b, v)| tail(b) == v.2 && b.parts == v.1.parts && b.reference == v.1.reference);
    s13.check("V04 read back", same && back.len() == v04.len(), || {
        format!("{} steps", back.len())
    });
    s13.check(
        "V04 replace mode parsed",
        scripts::replace_mode(&back[8])
            == Some(Replace::Serial {
                start: "100".into(),
                increment: 2,
                entry_options: false,
                update: false,
            }),
        || format!("{:?}", scripts::replace_mode(&back[8])),
    );

    // ---- the session ----
    let f02 = Sf::script(
        &mut sf.f,
        "f2",
        vec![
            perform_find_with(marie()),
            lg("find"),
            constrain_found_set(vec![req(false, &[("n", ">0")])]),
            lg("constrain"),
            extend_found_set(vec![req(false, &[("t", "jean")])]),
            lg("extend"),
            modify_last_find(),
            lg("modLast"),
            perform_find(),
            lg("perform"),
        ],
    );
    let f03 = Sf::script(
        &mut sf.f,
        "f3",
        vec![
            show_all(),
            go(3),
            omit_record(),
            lg("omit"),
            omit_multiple(c("2"), false),
            lg("omitN"),
            show_omitted(),
            lg("omittedOnly"),
            show_all(),
            lg("all"),
        ],
    );
    let f04 = Sf::script(
        &mut sf.f,
        "f4",
        vec![
            perform_find_with(marie()),
            sort_records(Some(order.clone()), false),
            lg("sorted"),
            unsort(),
            lg("unsorted"),
        ],
    );
    let show = Sf::script(&mut sf.f, "showAll", vec![show_all()]);
    let g1 = Sf::script(
        &mut sf.f,
        "g1",
        vec![
            go(3),
            insert_text(t, "ins"),
            named("V01ins"),
            insert_current_date(sf.fr["d"]),
            insert_current_time(sf.fr["h"]),
            // V01 read open state 0 here and after the Revert, which
            // v1.1 says is not a rule of the insert steps (they do not
            // commit, V06–V08; 🔸 unexplained): committed explicitly to
            // keep the state the later vectors were read on.
            commit_records(false),
            named("V01dt"),
            insert_current_user_name(t),
            commit_records(false),
            revert_record(false),
            named("V01user"),
        ],
    );
    let g6 = Sf::script(&mut sf.f, "g6", vec![go(2), insert_text(t, "XX")]);
    let g6r = Sf::script(&mut sf.f, "g6r", vec![revert_record(false)]);
    let mut rep_calc = set_field(sf.fr["r"], c("\"v\""));
    rep_calc.parts.insert(
        0x000A,
        Part {
            calc: Some(c("1 + 2")),
            ..Part::default()
        },
    );
    let g2 = Sf::script(&mut sf.f, "g2", vec![go(2), rep_calc, named("V02")]);
    let g3 = Sf::script(
        &mut sf.f,
        "g3",
        vec![
            perform_find_with(marie()),
            replace_field_contents(t, Replace::Calc(c("RNUM"))),
            replace_field_contents(
                n,
                Replace::Serial {
                    start: "100".into(),
                    increment: 2,
                    entry_options: false,
                    update: false,
                },
            ),
            replace_field_contents(
                sf.fr["sN"],
                Replace::Serial {
                    start: "1".into(),
                    increment: 1,
                    entry_options: true,
                    update: true,
                },
            ),
            go(1),
            set_field(sf.fr["ts"], c(TS)),
            commit_records(false),
            replace_field_contents(sf.fr["ts"], Replace::Current),
            lg("g3"),
        ],
    );
    let f01 = Sf::script(
        &mut sf.f,
        "f1c",
        vec![
            perform_find_with(vec![
                req(false, &[("t", "jean")]),
                req(true, &[("n", ">5")]),
            ]),
            lg("incl_then_omit"),
            perform_find_with(vec![
                req(true, &[("n", ">5")]),
                req(false, &[("t", "jean")]),
            ]),
            lg("omit_then_incl"),
            perform_find_with(vec![req(false, &[("t", "jean"), ("n", "<5")])]),
            lg("and"),
        ],
    );
    let fid = sf.fr.iter().map(|(k, v)| (*k, v.field as u16)).collect();
    let mut ev = Eval { fid };
    let mut rt = ok(Runtime::new(sf.f.clone(), lay(), T));
    rt.clock = Box::new(|| Now {
        date: DATE.into(),
        time: TIME.into(),
        today: cal15::cal::serial(2026, 11, 30),
    });
    rt.user_name = "user1ab".into();

    let exact = |tally: &mut Tally, id: &str, got: &str, want: &str| {
        tally.check(id, got == want, || format!("got {got}"));
    };

    let got = run(&mut rt, f02, &mut ev);
    exact(
        &mut s15,
        "F02",
        &got,
        "find=0/fc3/rn1/id4/ss0/wm0/[4 5 6 ];constrain=0/fc2/rn1/id4/ss0/wm0/[4 5 ];\
         extend=0/fc5/rn1/id2/ss0/wm0/[2 3 4 5 31 ];modLast=0/fc1/rn1/id1/ss0/wm1/[];\
         perform=0/fc3/rn1/id2/ss0/wm0/[2 3 31 ];",
    );

    let got = run(&mut rt, f03, &mut ev);
    let parts: Vec<&str> = got.split(';').collect();
    let starts = |i: usize, p: &str| parts.get(i).is_some_and(|s| s.starts_with(p));
    s15.check(
        "F03",
        starts(0, "omit=0/fc68/rn3/id4/")
            && starts(1, "omitN=0/fc66/rn3/id6/")
            && starts(2, "omittedOnly=0/fc3/rn1/id3/ss0/wm0/[3 4 5 ]")
            && starts(3, "all=0/fc69/rn3/id3/"),
        || got.clone(),
    );

    let got = run(&mut rt, f04, &mut ev);
    exact(
        &mut s15,
        "F04",
        &got,
        "sorted=0/fc3/rn1/id4/ss1/wm0/[4 6 5 ];unsorted=0/fc3/rn1/id4/ss0/wm0/[4 5 6 ];",
    );

    run(&mut rt, show, &mut ev);
    let got = run(&mut rt, g1, &mut ev);
    // 🔸 time=0 in the spec (unexplained); the clock hook gives the same
    // time to the step and the check, so 1 here.
    exact(
        &mut s13,
        "V01 (time: 🔸 1 here, 0 observed)",
        &got,
        "ins=0/ins;date=1/time=1/open=0;user=1/0;",
    );
    s13.check(
        "V01 record 3 kept the user name",
        rt.window().record.id == 3 && ev.field(&rt, "t", 1) == "user1ab",
        || ev.field(&rt, "t", 1),
    );
    // v1.1 V06: an insert step alone leaves the record open (2), and
    // Revert Record gives the old value back.
    run(&mut rt, g6, &mut ev);
    let open = rt.window().record.open_state();
    let inserted = ev.field(&rt, "t", 1);
    run(&mut rt, g6r, &mut ev);
    s13.check(
        "V06 insert does not commit",
        open == 2 && inserted == "XX" && ev.field(&rt, "t", 1) == "Jean Dupont",
        || format!("{open} {inserted} {}", ev.field(&rt, "t", 1)),
    );

    let got = run(&mut rt, g2, &mut ev);
    exact(&mut s13, "V02", &got, "rep=0/v,abc,3;");

    let dump = |rt: &Runtime, ev: &Eval| {
        let mut out = String::new();
        for id in rt.found_ids() {
            let r = ok(fmstore::records::record_path(T, id)
                .ok_or("path")
                .map(|p| fmstore::record::read_record(&rt.file, &p)));
            let r = ok(r);
            let v = |f: &str| {
                r.fields
                    .get(&ev.fid[f])
                    .and_then(|m| m.get(&1))
                    .cloned()
                    .unwrap_or_default()
            };
            out += &format!("{},{},{},{} ", v("t"), v("n"), v("sN"), v("ts"));
        }
        out
    };
    let next = |rt: &Runtime| ok(next_serial_value(&rt.file, T, "sN"));
    let before = format!("{}[{}]", next(&rt), {
        let mut file = rt.file.clone();
        let only = Sf::script(&mut file, "probe", vec![perform_find_with(marie())]);
        let mut probe = ok(Runtime::new(file, lay(), T));
        run(&mut probe, only, &mut ev);
        dump(&probe, &ev)
    });
    exact(
        &mut s13,
        "V03 before",
        &before,
        "120[Marie,10,,01/02/2020 12:00:00 marié,1,5,,29/02/2020 23:59:59 \
         MARIE,-3,,31/12/2019 00:00:00 ]",
    );
    let log3 = run(&mut rt, g3, &mut ev);
    let after = format!("{}/{}[{}]", rt.last_error(), next(&rt), dump(&rt, &ev));
    // The spec shows `ts` as displayed (`01/01/2026 10:00`); the stored
    // text is compared.
    exact(
        &mut s13,
        "V03 after",
        &after,
        "0/123[R1,100,120,01/01/2026 10:00:00 R2,102,121,01/01/2026 10:00:00 \
         R3,104,122,01/01/2026 10:00:00 ]",
    );
    s13.check(
        "V03 current record back at 1",
        log3 == "g3=0/fc3/rn1/id4/ss0/wm0/[4 5 6 ];",
        || log3.clone(),
    );

    let got = run(&mut rt, f01, &mut ev);
    let parts: Vec<&str> = got.split(';').collect();
    s15.check(
        "F01 incl_then_omit",
        parts.first() == Some(&"incl_then_omit=0/fc1/rn1/id2/ss0/wm0/[2 ]"),
        || got.clone(),
    );
    let oti = parts.get(1).copied().unwrap_or_default();
    s15.check(
        "F01 omit_then_incl",
        oti.starts_with(
            "omit_then_incl=0/fc49/rn1/id1/ss0/wm0/[1 2 3 7 11 13 14 15 16 22 24 31 33 52 ",
        ) && oti.ends_with(" 94 ]"),
        || oti.to_string(),
    );
    s15.check(
        "F01 and",
        parts.get(2) == Some(&"and=0/fc1/rn1/id2/ss0/wm0/[2 ]"),
        || got.clone(),
    );

    s15.report("SCR-15");
    s13.report("SCR-13");
}

/// SCR-13 v1.1 §2.1.1: part `0004` is « update entry options », `0005`
/// « use entry options », `0006` « perform auto-enter options ».
#[test]
fn replace_option_parts() {
    let f = FieldRef {
        occurrence: 1_065_089,
        field: 7,
    };
    let how = Replace::Serial {
        start: "100".into(),
        increment: 2,
        entry_options: true,
        update: false,
    };
    let s = replace_field_contents(f, how.clone());
    let k03 = |p: u16| s.parts.get(&p).and_then(|p| p.k03.clone());
    assert_eq!(k03(4), Some(vec![0]));
    assert_eq!(k03(5), Some(vec![1]));
    assert_eq!(k03(6), Some(vec![0]));
    assert_eq!(scripts::replace_mode(&s), Some(how));
}
