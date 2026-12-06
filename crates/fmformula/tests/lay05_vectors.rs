//! LAY-05 v1.0 vectors: « Masquer objet quand » and conditional
//! formatting, on a file rebuilt through the API (table `C` with `n`
//! number and `d` date, layout `LC` with objects `gn` on `C::n` and `gd`
//! on `C::d`). K01–K02 through `GetLayoutObjectAttribute` in a script and
//! [`ScriptCalc::object_hidden`]; K03–K04 and §2.3's table through
//! [`ScriptCalc::object_style`]; K05–K06 and §2.4's stored samples from
//! the file's items, byte for byte. `--nocapture` prints the summary.
#![allow(clippy::panic)]

use std::collections::BTreeMap;

use cal01::{LocaleElements, Value};
use fmformula::script_calc::{
    Clock, ScriptCalc, UNIX_EPOCH_US, between_condition, file_names, formula_condition,
    operand_source, value_condition,
};
use fmformula::{NameTable, compile};
use fmstore::fields::{DataType, NewField, create_field};
use fmstore::header::Header;
use fmstore::layouts::{
    Bounds, CondStyle, DISPLAY_EDIT, Effects, NewKind, NewObject, PROP_BOLD, PROP_FILL,
    PROP_ICON_COLOR, PROP_ITALIC, PROP_STRIKE, PROP_TEXT_COLOR, PROP_UNDERLINE, Place, Prop,
    add_object, create_layout, field_record, read_objects, set_conditions, set_object_hide,
};
use fmstore::record::Record;
use fmstore::records::{FieldInfo, create_record};
use fmstore::runtime::Runtime;
use fmstore::scripts::{
    self, FieldRef, GoTo, ScriptDef, create_script, go_to_record, set_variable,
};
use fmstore::tables::{Author, create_table, key_number};
use fmstore::tree::{ItemKey, build_items, scan_items};
use fmstore::update::Layout;

const WHO: Author<'static> = Author {
    user: "user1ab",
    account: "Admin",
};

fn ok<T, E: std::fmt::Debug>(r: Result<T, E>) -> T {
    match r {
        Ok(v) => v,
        Err(e) => panic!("unexpected error: {e:?}"),
    }
}

fn lay() -> Layout {
    Layout::default()
}

fn loc() -> &'static LocaleElements {
    fmlocale::fr_fr()
}

fn x(b: &[u8]) -> String {
    b.iter().map(|b| format!("{b:02X}")).collect()
}

const RED: [f64; 4] = [1.0, 0.0, 0.0, 1.0];
const BLUE: [f64; 4] = [0.0, 0.0, 1.0, 1.0];

/// Records (spec record, `C::n`, `C::d`).
const RECORDS: [(u32, &str, &str); 5] = [
    (2, "1", "15/01/2020"),
    (8, "100", "15/06/2021"),
    (9, "1000", ""),
    (15, "4", ""),
    (22, "", "09/03/2020"),
];

struct Cf5 {
    f: Vec<u8>,
    names: NameTable,
    table: u32,
    lc: u32,
    gn: u32,
    gd: u32,
}

impl Cf5 {
    fn new() -> Self {
        let mut f = ok(build_items(Header::new(0x1000), &[], lay()));
        let c = ok(create_table(&mut f, "C", WHO, lay()));
        let mut field = |n: &str, ty| {
            let id = ok(create_field(
                &mut f,
                c.id,
                n,
                &NewField::standard(ty),
                WHO,
                lay(),
            ))
            .0;
            FieldRef {
                occurrence: c.occurrence,
                field: id,
            }
        };
        let n = field("n", DataType::Number);
        let d = field("d", DataType::Date);
        let info = ok(FieldInfo::from_catalog(&f, c.id));
        let u = |r: FieldRef| u16::try_from(r.field).unwrap_or(0);
        for (_, nv, dv) in RECORDS {
            let mut r = Record::default();
            r.fields.entry(u(n)).or_default().insert(1, nv.into());
            r.fields.entry(u(d)).or_default().insert(1, dv.into());
            ok(create_record(&mut f, c.id, &r, &info, lay()));
        }
        let lc = ok(create_layout(
            &mut f,
            "LC",
            c.occurrence,
            NewKind::Form,
            true,
            None,
            WHO,
            lay(),
        ));
        let obj = |f: &mut Vec<u8>, r: FieldRef, top: f64| {
            let b = Bounds {
                top,
                left: 10.0,
                bottom: top + 20.0,
                right: 200.0,
            };
            let o = NewObject::from(field_record(b, r, DISPLAY_EDIT, None));
            ok(add_object(f, lc, o, Place::Auto, WHO, lay()))
        };
        let gn = obj(&mut f, n, 120.0);
        let gd = obj(&mut f, d, 150.0);
        let mut names = ok(file_names(&f));
        names.context = c.occurrence;
        Cf5 {
            f,
            names,
            table: c.id,
            lc,
            gn,
            gd,
        }
    }

    fn c(&self, src: &str) -> scripts::Calc {
        let c = compile(src, loc(), &self.names).unwrap_or_else(|e| panic!("{src}: {e}"));
        scripts::Calc {
            source: c.source,
            exec: c.exec,
        }
    }

    /// The object node `04/05/<LC>/05/<object>` followed by `rest`.
    fn key(&self, object: u32, rest: &[&[u8]]) -> ItemKey {
        let k = |n: u32| ok(key_number(n).ok_or("key"));
        let mut full = vec![vec![0x04], vec![0x05], k(self.lc), vec![0x05], k(object)];
        full.extend(rest.iter().map(|r| r.to_vec()));
        ItemKey::value(full)
    }

    /// A runtime on `LC` at found-set record `i` (from 1), `$$L` set by
    /// `log` there.
    fn at(&self, f: &[u8], i: usize, log: &str) -> (Runtime, ScriptCalc) {
        let mut f = f.to_vec();
        let def = ScriptDef {
            name: format!("S{i}"),
            in_menu: true,
            full_access: false,
            steps: vec![
                go_to_record(GoTo::ByCalc(self.c(&i.to_string()))),
                set_variable("$$L", self.c(log), self.c("1")),
            ],
        };
        let id = ok(create_script(&mut f, &def, None, WHO, lay()));
        let mut rt = ok(Runtime::new(f, lay(), self.table));
        rt.object_names.insert((self.lc, self.gn), "gn".into());
        rt.object_names.insert((self.lc, self.gd), "gd".into());
        ok(rt.enter_layout(self.lc));
        let mut calc = ScriptCalc::new(loc(), "cf5");
        ok(rt.run(id, Value::empty(), &mut calc));
        (rt, calc)
    }
}

#[derive(Default)]
struct Tally {
    pass: usize,
    fails: Vec<String>,
    lines: Vec<String>,
}

impl Tally {
    fn check(&mut self, id: &str, good: bool, got: impl FnOnce() -> String) {
        if good {
            self.pass += 1;
        } else {
            self.fails.push(format!("{id}: {}", got()));
        }
    }
    fn section(&mut self, what: &str, before: (usize, usize)) {
        let (p, f) = (self.pass - before.0, self.fails.len() - before.1);
        self.lines.push(format!("{what}: {p}/{} pass", p + f));
    }
    fn mark(&self) -> (usize, usize) {
        (self.pass, self.fails.len())
    }
}

fn style(bold: bool, italic: bool, color: Option<[f64; 4]>) -> CondStyle {
    CondStyle {
        bold: bold.then_some(true),
        italic: italic.then_some(true),
        text_color: color,
        ..CondStyle::default()
    }
}

#[test]
fn lay05_vectors() {
    let cf = Cf5::new();
    let mut t = Tally::default();

    // §2.1, K01–K02: hide `C::n > 50` on gn.
    let mut f = cf.f.clone();
    let hide = cf.c("C::n > 50");
    ok(set_object_hide(
        &mut f,
        cf.lc,
        cf.gn,
        Some(&hide),
        WHO,
        lay(),
    ));
    let m = t.mark();
    let log = r#"GetLayoutObjectAttribute ( "gn" ; "isObjectHidden" ) & "|" & GetLayoutObjectAttribute ( "gn" ; "content" )"#;
    for (i, (rec, n, _)) in RECORDS.iter().enumerate().take(4) {
        let want_hidden = if n.parse::<u32>().unwrap_or(0) > 50 {
            "1"
        } else {
            "0"
        };
        let want = format!("{want_hidden}|{n}");
        let (mut rt, mut calc) = cf.at(&f, i + 1, log);
        let got = rt.variable("$$L", 1).to_text(loc());
        let id = match rec {
            8 => "K01/K02 record 8",
            _ => "§2.1 record",
        };
        t.check(&format!("{id} {rec}"), got == want, || {
            format!("got {got:?}, want {want:?}")
        });
        let api = calc.object_hidden(&mut rt, cf.lc, cf.gn);
        t.check(
            &format!("object_hidden record {rec}"),
            api == (want_hidden == "1"),
            || format!("{api}"),
        );
    }
    t.section("§2.1 / K01–K02 isObjectHidden and content", m);

    // §2.4: the stored hide calculation.
    let m = t.mark();
    let items: BTreeMap<_, _> = ok(scan_items(&f)).into_iter().collect();
    let get = |k: &ItemKey| items.get(k).cloned().unwrap_or_else(|| vec![0xEE]);
    let v = get(&cf.key(cf.gn, &[&[0x8D], &[0x04]]));
    t.check("8D/04 = 0100", v == [0x01, 0x00], || x(&v));
    let v = get(&cf.key(cf.gn, &[&[0x8D], &[0x05]]));
    t.check("8D/05 = source", v == hide.source, || x(&v));
    let v = get(&cf.key(cf.gn, &[&[0x8D], &[0x06]]));
    t.check("8D/06 = executable", v == hide.exec, || x(&v));
    let objs = ok(read_objects(&f, cf.lc));
    let back = objs.get(cf.gn).and_then(|o| o.hide.clone());
    t.check(
        "Object::hide read back",
        back.as_ref() == Some(&hide),
        || format!("{back:?}"),
    );
    t.section("§2.4 hide storage", m);

    // §2.2: a value condition becomes a calculation.
    let m = t.mark();
    let src = operand_source("01/01/2021", DataType::Date, loc());
    t.check(
        "< 01/01/2021 → Date(1;1;2021)",
        src == "Date(1;1;2021)",
        || src.clone(),
    );
    for (text, ty, want) in [
        ("50", DataType::Number, "50"),
        ("1,5", DataType::Number, "1,5"),
        ("abc", DataType::Text, "\"abc\""),
        ("a\"b", DataType::Text, "\"a\\\"b\""),
        ("13:05:00", DataType::Time, "Time(13;5;0)"),
    ] {
        let got = operand_source(text, ty, loc());
        t.check(&format!("operand {text}"), got == want, || got.clone());
    }
    t.section("§2.2 value conditions as calculations", m);

    // §2.3: the four conditions on gd.
    let c1 = ok(formula_condition(
        "Day ( Self ) > 10",
        &style(true, false, None),
        loc(),
        &cf.names,
    ));
    let c2 = ok(value_condition(
        6,
        "01/01/2021",
        DataType::Date,
        &style(false, true, None),
        loc(),
        &cf.names,
    ));
    let c3 = ok(formula_condition(
        "1",
        &style(false, false, Some(RED)),
        loc(),
        &cf.names,
    ));
    let c4 = ok(formula_condition(
        "1",
        &style(false, false, Some(BLUE)),
        loc(),
        &cf.names,
    ));
    let two = [c1.clone(), c2.clone()];
    let four = [c1, c2, c3, c4];
    let m = t.mark();
    let by_rec = |r: u32| RECORDS.iter().position(|x| x.0 == r).map_or(0, |i| i + 1);
    let gd_log = r#"GetAsCSS ( GetLayoutObjectAttribute ( "gd" ; "content" ) )"#;
    let cases: [(&str, &[_], u32, CondStyle); 4] = [
        (
            "§2.3 record 22, conditions 1–2",
            &two,
            22,
            style(false, true, None),
        ),
        (
            "K03 record 2, conditions 1–2",
            &two,
            2,
            style(true, true, None),
        ),
        (
            "§2.3 record 8, conditions 1–2",
            &two,
            8,
            style(true, false, None),
        ),
        (
            "K04 record 8, conditions 1–4",
            &four,
            8,
            style(true, false, Some(BLUE)),
        ),
    ];
    for (id, conds, rec, want) in cases {
        let mut f = cf.f.clone();
        ok(set_conditions(&mut f, cf.lc, cf.gd, conds, WHO, lay()));
        let (mut rt, mut calc) = cf.at(&f, by_rec(rec), gd_log);
        let got = calc.object_style(&mut rt, cf.lc, cf.gd);
        t.check(id, got == want, || format!("got {got:?}, want {want:?}"));
        if rec == 2 {
            let css = rt.variable("$$L", 1).to_text(loc());
            let want = r#"<span style="" >15/01/2020</span>"#;
            t.check("§2.3 GetAsCSS ( content ): no style", css == want, || css);
        }
    }
    t.section("§2.3 / K03–K04 conditions combined", m);

    // §2.4 / K05–K06: the stored conditions.
    let m = t.mark();
    let mut f = cf.f.clone();
    ok(set_conditions(&mut f, cf.lc, cf.gd, &four, WHO, lay()));
    let items: BTreeMap<_, _> = ok(scan_items(&f)).into_iter().collect();
    let get = |k: &ItemKey| items.get(k).cloned().unwrap_or_else(|| vec![0xEE]);
    let at = |i: u16, k: u8| cf.key(cf.gd, &[&[0x8A], &i.to_be_bytes(), &[k]]);
    let v = get(&cf.key(cf.gd, &[&[0x8A], &[0x04]]));
    t.check("8A/04 = 0004", v == [0x00, 0x04], || x(&v));
    let v = get(&at(1, 0x01));
    t.check(
        "K05 8A/0001/01 = 6A6B756A6B75686A686B",
        x(&v) == "6A6B756A6B75686A686B",
        || x(&v),
    );
    for i in [0u16, 2, 3] {
        let v = get(&at(i, 0x01));
        t.check(
            &format!("8A/{i:04X}/01 empty (formula)"),
            v.is_empty(),
            || x(&v),
        );
    }
    for i in 0u16..4 {
        let v = get(&at(i, 0x06));
        t.check(&format!("8A/{i:04X}/06 empty"), v.is_empty(), || x(&v));
        let k = cf.key(cf.gd, &[&[0x8A], &i.to_be_bytes(), &[0x05], &[0x04]]);
        let v = get(&k);
        t.check(&format!("8A/{i:04X}/05/04 = 0100"), v == [1, 0], || x(&v));
    }
    let fx: Vec<Effects> = (0u16..4)
        .map(|i| Effects::decode(&get(&at(i, 0x0D))).unwrap_or_default())
        .collect();
    t.check(
        "K05 operator of condition 2 = 6",
        fx[1].operator == 6,
        || fx[1].operator.to_string(),
    );
    for i in [0, 2, 3] {
        t.check(
            &format!("operator of formula {}", i + 1),
            fx[i].operator == 0,
            || fx[i].operator.to_string(),
        );
    }
    let p = |i: usize, n| fx[i].prop(n);
    t.check(
        "K06 condition 1 property 65 = 2",
        p(0, PROP_BOLD) == Some(Prop::Int(2)),
        || format!("{:?}", p(0, PROP_BOLD)),
    );
    t.check(
        "K06 condition 2 property 67 = 2",
        p(1, PROP_ITALIC) == Some(Prop::Int(2)),
        || format!("{:?}", p(1, PROP_ITALIC)),
    );
    t.check(
        "condition 1 property 67 = 1 (off)",
        p(0, PROP_ITALIC) == Some(Prop::Int(1)),
        || format!("{:?}", p(0, PROP_ITALIC)),
    );
    for (id, i, mask, color) in [
        ("condition 1", 0, 1, [0.0, 0.0, 0.0, 1.0]),
        ("condition 2", 1, 1, [0.0, 0.0, 0.0, 1.0]),
        ("condition 3 red", 2, 3, RED),
        ("condition 4 blue", 3, 3, BLUE),
    ] {
        t.check(&format!("{id} mask {mask}"), fx[i].mask == mask, || {
            fx[i].mask.to_string()
        });
        t.check(
            &format!("{id} property 70"),
            p(i, PROP_TEXT_COLOR) == Some(Prop::Color(color)),
            || format!("{:?}", p(i, PROP_TEXT_COLOR)),
        );
        t.check(
            &format!("{id} property 7 white"),
            p(i, PROP_FILL) == Some(Prop::Color([1.0; 4])),
            || format!("{:?}", p(i, PROP_FILL)),
        );
        t.check(
            &format!("{id} property 514 none"),
            p(i, PROP_ICON_COLOR) == Some(Prop::Color([0.0; 4])),
            || format!("{:?}", p(i, PROP_ICON_COLOR)),
        );
        for n in [504, 505] {
            t.check(
                &format!("{id} property {n} = 0"),
                p(i, n) == Some(Prop::Int(0)),
                || format!("{:?}", p(i, n)),
            );
        }
        let raw = get(&at(i as u16, 0x0D));
        t.check(
            &format!("{id} effects re-encode"),
            fx[i].encode() == raw,
            || x(&raw),
        );
    }
    let objs = ok(read_objects(&f, cf.lc));
    let back = objs.get(cf.gd).map(|o| o.conditions.clone());
    t.check(
        "Object::conditions read back",
        back.as_deref() == Some(&four[..]),
        || format!("{back:?}"),
    );
    t.section("§2.4 / K05–K06 condition storage", m);

    // v1.1: the two full effect blocks, byte for byte.
    let m = t.mark();
    let hexb = |h: &str| -> Vec<u8> {
        (0..h.len())
            .step_by(2)
            .map(|i| u8::from_str_radix(&h[i..i + 2], 16).unwrap_or(0xEE))
            .collect()
    };
    let ex1 = hexb(concat!(
        "0801127d0a790a54080110011a4e0a1808072a140d0000803f150000803f1d0000803f250000803f",
        "0a04084118020a04084318010a1808462a140d0000000015000000001d00000000250000803f",
        "0a0508f80318000a0508f90318000a21080410011a1b0a190882042a140d0000000015000000001d",
        "00000000250000000018001800"
    ));
    let ex3 = hexb(concat!(
        "0803127d0a790a54080110011a4e0a1808072a140d0000803f150000803f1d0000803f250000803f",
        "0a04084118010a04084318010a1808462a140d0000803f15000000001d00000000250000803f",
        "0a0508f80318000a0508f90318000a21080410011a1b0a190882042a140d0000000015000000001d",
        "00000000250000000018001800"
    ));
    for (id, st, want) in [
        ("condition 1 (bold)", style(true, false, None), &ex1),
        ("condition 3 (red)", style(false, false, Some(RED)), &ex3),
    ] {
        let got = Effects::new(&st, 0).encode();
        t.check(
            &format!("v1.1 {id} encodes byte for byte"),
            &got == want,
            || x(&got),
        );
        let back = Effects::decode(want).map(|e| (e.style(), e.encode()));
        t.check(
            &format!("v1.1 {id} decodes and re-encodes"),
            back.as_ref().is_some_and(|(s, b)| *s == st && b == want),
            || format!("{back:?}"),
        );
    }
    let fx3 = Effects::decode(&ex3).unwrap_or_default();
    t.check(
        "v1.1 red read as four 32-bit floats",
        fx3.prop(PROP_TEXT_COLOR) == Some(Prop::Color(RED)) && fx3.mask == 3,
        || format!("{fx3:?}"),
    );
    let su = CondStyle {
        strike: Some(true),
        underline: Some(true),
        ..CondStyle::default()
    };
    let e = Effects::new(&su, 0);
    t.check(
        "v1.1 504 / 505 = 1 when on, applied",
        e.prop(PROP_STRIKE) == Some(Prop::Int(1))
            && e.prop(PROP_UNDERLINE) == Some(Prop::Int(1))
            && Effects::decode(&e.encode()).map(|e| e.style()) == Some(su),
        || format!("{e:?}"),
    );
    t.section("v1.1 effect blocks", m);

    // v1.1: « est comprise entre » (1) and « x jours après » (17).
    let m = t.mark();
    let between = ok(between_condition(
        false,
        "10/01/2020",
        "20/01/2020",
        DataType::Date,
        &su,
        loc(),
        &cf.names,
    ));
    t.check(
        "v1.1 between: 01 = 01/10/2020, 06 = 01/20/2020 (month/day/year)",
        between.text == "01/10/2020" && between.second == "01/20/2020",
        || format!("{:?} {:?}", between.text, between.second),
    );
    let days = ok(value_condition(
        17,
        "2400",
        DataType::Date,
        &style(true, false, None),
        loc(),
        &cf.names,
    ));
    t.check(
        "v1.1 x days: 01 = the day count",
        days.text == "2400",
        || days.text.clone(),
    );
    let mut f = cf.f.clone();
    ok(set_conditions(
        &mut f,
        cf.lc,
        cf.gd,
        &[between.clone(), days.clone()],
        WHO,
        lay(),
    ));
    let items: BTreeMap<_, _> = ok(scan_items(&f)).into_iter().collect();
    let get = |k: &ItemKey| items.get(k).cloned().unwrap_or_else(|| vec![0xEE]);
    let at = |i: u16, k: u8| cf.key(cf.gd, &[&[0x8A], &i.to_be_bytes(), &[k]]);
    let xor = |s: &str| x(&s.bytes().map(|b| b ^ 0x5A).collect::<Vec<_>>());
    for (id, k, want) in [
        ("01", at(0, 0x01), xor("01/10/2020")),
        ("06", at(0, 0x06), xor("01/20/2020")),
        ("x days 01", at(1, 0x01), xor("2400")),
    ] {
        let v = get(&k);
        t.check(&format!("v1.1 stored {id} (XOR-5A)"), x(&v) == want, || {
            x(&v)
        });
    }
    let ops: Vec<u64> = (0u16..2)
        .map(|i| Effects::decode(&get(&at(i, 0x0D))).map_or(99, |e| e.operator))
        .collect();
    t.check("v1.1 operators 1 and 17", ops == [1, 17], || {
        format!("{ops:?}")
    });
    let back = ok(read_objects(&f, cf.lc));
    t.check(
        "v1.1 conditions read back (06 included)",
        back.get(cf.gd).map(|o| o.conditions.clone()) == Some(vec![between, days]),
        || format!("{:?}", back.get(cf.gd).map(|o| &o.conditions)),
    );
    let today = Clock {
        utc_us: UNIX_EPOCH_US + 20_788 * 86_400_000_000,
        offset_secs: 0,
    };
    for (rec, want) in [
        (2, style(true, false, None).then(su)),
        (8, CondStyle::default()),
        (22, style(true, false, None)),
    ] {
        let (mut rt, mut calc) = cf.at(&f, by_rec(rec), "1");
        calc.clock = Box::new(move || today);
        let got = calc.object_style(&mut rt, cf.lc, cf.gd);
        t.check(
            &format!("v1.1 record {rec}: between 10–20/01/2020; v1.3 17: today − v > 2400 days"),
            got == want,
            || format!("got {got:?}, want {want:?}"),
        );
    }
    t.section("v1.1 operators 1 and 17", m);

    // v1.2 §2.5, M01: the mask's bits (on, text colour, fill).
    let m = t.mark();
    let grey = [0.5, 0.5, 0.5, 1.0];
    let fill = CondStyle {
        fill: Some(grey),
        ..CondStyle::default()
    };
    let masks: Vec<u64> = [
        fill,
        style(false, false, Some(RED)),
        style(true, false, None),
    ]
    .iter()
    .map(|s| Effects::new(s, 0).mask)
    .collect();
    t.check("M01 masks 05, 03, 01", masks == [5, 3, 1], || {
        format!("{masks:?}")
    });
    let fx = Effects::decode(&Effects::new(&fill, 0).encode()).unwrap_or_default();
    t.check(
        "M01 fill under bit 4: property 7 applied",
        fx.prop(PROP_FILL) == Some(Prop::Color(grey)) && fx.style().fill == Some(grey),
        || format!("{fx:?}"),
    );
    let white = Effects::decode(&ex3).unwrap_or_default();
    t.check(
        "§2.4 condition 3 (mask 3): its white property 7 not applied",
        white.style().fill.is_none() && white.style().text_color == Some(RED),
        || format!("{:?}", white.style()),
    );
    let mut off = Effects::new(&style(false, true, None), 0);
    off.mask = 0;
    let off_fx = Effects::decode(&off.encode()).unwrap_or_default();
    t.check(
        "M01 cleared checkbox: mask 00, italic still stored (67 = 2)",
        !off_fx.is_on() && off_fx.prop(PROP_ITALIC) == Some(Prop::Int(2)),
        || format!("{off_fx:?}"),
    );
    // A cleared condition applies nothing: bold on, italic off, both `1`.
    let on = ok(formula_condition(
        "1",
        &style(true, false, None),
        loc(),
        &cf.names,
    ));
    let mut cleared = ok(formula_condition(
        "1",
        &style(false, true, None),
        loc(),
        &cf.names,
    ));
    cleared.effects = off.encode();
    let mut f = cf.f.clone();
    ok(set_conditions(
        &mut f,
        cf.lc,
        cf.gd,
        &[on, cleared],
        WHO,
        lay(),
    ));
    let (mut rt, mut calc) = cf.at(&f, by_rec(2), "1");
    let got = calc.object_style(&mut rt, cf.lc, cf.gd);
    t.check(
        "M01 a condition that is off is not applied",
        got == style(true, false, None),
        || format!("{got:?}"),
    );
    t.section("v1.2 mask bits", m);

    // v1.2 §2.5, M02: operators 2 and 18–20 as stored.
    let m = t.mark();
    let not = ok(between_condition(
        true,
        "1",
        "5",
        DataType::Number,
        &style(true, false, None),
        loc(),
        &cf.names,
    ));
    let last = |c: &fmstore::layouts::Condition| c.effects[c.effects.len() - 2..].to_vec();
    let xor = |s: &str| x(&s.bytes().map(|b| b ^ 0x5A).collect::<Vec<_>>());
    t.check(
        "M02 operator 2: last field 18 02, 01 = 1, 06 = 5",
        last(&not) == [0x18, 0x02] && xor(&not.text) == "6B" && xor(&not.second) == "6F",
        || format!("{:02X?} {:?} {:?}", last(&not), not.text, not.second),
    );
    for (op, byte) in [(18, 0x12), (19, 0x13), (20, 0x14)] {
        let c = ok(value_condition(
            op,
            "3",
            DataType::Number,
            &style(true, false, None),
            loc(),
            &cf.names,
        ));
        t.check(
            &format!("M02 operator {op}: last field 18 {byte:02X}, 01 = 3 (69), 06 empty"),
            last(&c) == [0x18, byte] && xor(&c.text) == "69" && c.second.is_empty(),
            || format!("{:02X?} {:?}", last(&c), c.text),
        );
    }
    // Operator 2 evaluated on `gn` (`n` = 1 on record 2, 100 on record 8).
    let mut f = cf.f.clone();
    ok(set_conditions(&mut f, cf.lc, cf.gn, &[not], WHO, lay()));
    for (rec, bold) in [(2, false), (8, true)] {
        let (mut rt, mut calc) = cf.at(&f, by_rec(rec), "1");
        let got = calc.object_style(&mut rt, cf.lc, cf.gn);
        t.check(
            &format!("v1.2 record {rec}: not between 1 and 5 → bold {bold} (🔸 bounds)"),
            got.bold == bold.then_some(true),
            || format!("{got:?}"),
        );
    }
    t.section("v1.2 operators 2, 18–20", m);

    // v1.3 §2.6, M04: « Appliquer en mode Recherche » is flag 0x100.
    let m = t.mark();
    t.check(
        "M04 flags 30000004 / 30000104",
        (0x3000_0004 | fmstore::layouts::HIDE_IN_FIND) == 0x3000_0104,
        || format!("{:X}", fmstore::layouts::HIDE_IN_FIND),
    );
    // M05: operators 14–20, x = 3, on `gd` = 15/01/2020 (record 2, day
    // 18 276 from 1970) = today + k, k from −7 to +7.
    let matched: [(u64, &[i64]); 7] = [
        (14, &[-7, -6, -5, -4, -3, -2, -1]),
        (15, &[0]),
        (16, &[1, 2, 3, 4, 5, 6, 7]),
        (17, &[-7, -6, -5, -4]),
        (18, &[4, 5, 6, 7]),
        (19, &[-2, -1, 0, 1, 2, 3, 4, 5, 6, 7]),
        (20, &[-7, -6, -5, -4, -3, -2, -1, 0, 1, 2]),
    ];
    for (op, want) in matched {
        let x = if op >= 17 { "3" } else { "" };
        let c = ok(value_condition(
            op,
            x,
            DataType::Date,
            &style(true, false, None),
            loc(),
            &cf.names,
        ));
        let mut f = cf.f.clone();
        ok(set_conditions(&mut f, cf.lc, cf.gd, &[c], WHO, lay()));
        let got: Vec<i64> = (-7i64..=7)
            .filter(|k| {
                let today = Clock {
                    utc_us: UNIX_EPOCH_US + (18_276 - i128::from(*k)) * 86_400_000_000,
                    offset_secs: 0,
                };
                let (mut rt, mut calc) = cf.at(&f, by_rec(2), "1");
                calc.clock = Box::new(move || today);
                calc.object_style(&mut rt, cf.lc, cf.gd).bold == Some(true)
            })
            .collect();
        t.check(
            &format!("M05 operator {op}: k {want:?}"),
            got == want,
            || format!("{got:?}"),
        );
    }
    // M06: the same condition pasted, without its calculation `05`.
    let mut pasted = ok(value_condition(
        15,
        "",
        DataType::Date,
        &style(true, false, None),
        loc(),
        &cf.names,
    ));
    pasted.calc = None;
    let mut f = cf.f.clone();
    ok(set_conditions(
        &mut f,
        cf.lc,
        cf.gd,
        &[pasted.clone()],
        WHO,
        lay(),
    ));
    let back = ok(read_objects(&f, cf.lc));
    let today = Clock {
        utc_us: UNIX_EPOCH_US + 18_276 * 86_400_000_000,
        offset_secs: 0,
    };
    let (mut rt, mut calc) = cf.at(&f, by_rec(2), "1");
    calc.clock = Box::new(move || today);
    let got = calc.object_style(&mut rt, cf.lc, cf.gd);
    t.check(
        "M06 pasted « est aujourd'hui » without 05: kept, not applied",
        back.get(cf.gd).map(|o| o.conditions.clone()) == Some(vec![pasted])
            && got == CondStyle::default(),
        || format!("{got:?}"),
    );
    t.section("v1.3 Find-mode flag, operators 14–20, pasted conditions", m);

    // v1.4 M07: the calculation `05` of operators 13–20 (x = 3).
    let m = t.mark();
    for (op, src) in [
        (13, "IsEmpty ( Self )"),
        (14, "GetAsDate ( Self ) < Get ( CurrentDate )"),
        (15, "GetAsDate ( Self ) = Get ( CurrentDate )"),
        (16, "GetAsDate ( Self ) > Get ( CurrentDate )"),
        (17, "( Get ( CurrentDate ) - GetAsDate ( Self ) ) > 3"),
        (18, "( GetAsDate ( Self ) - Get ( CurrentDate ) ) > 3"),
        (19, "( Get ( CurrentDate ) - GetAsDate ( Self ) ) < 3"),
        (20, "( GetAsDate ( Self ) - Get ( CurrentDate ) ) < 3"),
    ] {
        let c = ok(value_condition(
            op,
            if op >= 17 { "3" } else { "" },
            DataType::Date,
            &style(true, false, None),
            loc(),
            &cf.names,
        ));
        t.check(
            &format!("M07 operator {op}: 05 = {src}"),
            c.calc == Some(cf.c(src)),
            || format!("{:?}", c.calc),
        );
    }
    for (op, exec) in [(13, "4EFA00"), (14, "416BFA009B02")] {
        let c = ok(value_condition(
            op,
            "",
            DataType::Date,
            &style(true, false, None),
            loc(),
            &cf.names,
        ));
        let got = c.calc.map(|c| x(&c.exec)).unwrap_or_default();
        t.check(
            &format!("M07 operator {op}: 06 = {exec}"),
            got == exec,
            || got.clone(),
        );
    }
    t.section("v1.4 stored calculations of operators 13–20", m);

    println!("LAY-05 summary:");
    for l in &t.lines {
        println!("  {l}");
    }
    let total = t.pass + t.fails.len();
    println!("  total: {}/{total} pass", t.pass);
    assert!(t.fails.is_empty(), "{:#?}", t.fails);
}
