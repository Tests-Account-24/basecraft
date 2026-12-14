//! LAY-06 v1.0 (anchors, tab order) and LAY-09 v1.0 (merge fields and
//! symbols) vectors on a file rebuilt through the API, after `an6`: table
//! `C` (`n` number, `a`, `b`, `c` text, `k` key) related to `R` (`k`,
//! `x`) by `k`; form layout `LC` (1024 × 768) with the field objects `gn`,
//! `gd`, `gh`, `gts` (253 × 32, placed so that their window bounds at
//! 1100 × 700 are §2.1's), the text objects `tx`, `tv` and `tr`. A01–A06
//! and §2.3's stored samples, M01–M07 and §2.3's `tv` sample.
//! `--nocapture` prints the summary.
#![allow(clippy::panic)]

use std::collections::BTreeMap;

use cal01::{LocaleElements, Value};
use fmformula::script_calc::{Clock, ScriptCalc, UNIX_EPOCH_US, file_names};
use fmformula::{NameTable, compile};
use fmstore::fields::{DataType, NewField, create_field};
use fmstore::header::Header;
use fmstore::layouts::{
    ANCHOR_BOTTOM, ANCHOR_LEFT, ANCHOR_RIGHT, ANCHOR_TOP, Bounds, DISPLAY_EDIT, NewKind, NewObject,
    Place, add_object, create_layout, field_record, read_objects, set_anchors, set_conditions,
    set_object_hide, set_tab_order, set_text_flags, text_flags, text_flags_for, text_record,
};
use fmstore::merge::{decode_ref, encode_ref, to_display, to_stored};
use fmstore::record::Record;
use fmstore::records::{FieldInfo, create_record};
use fmstore::relations::{Criterion, Op, RelDef, create_relationship};
use fmstore::runtime::{Calc, Runtime};
use fmstore::scripts::{self, FieldRef};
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

/// 2026-12-01 at `h:m:s`.
fn clock(h: i128, m: i128, s: i128) -> Clock {
    Clock {
        utc_us: UNIX_EPOCH_US + (20_788 * 86_400 + h * 3600 + m * 60 + s) * 1_000_000,
        offset_secs: 0,
    }
}

const TX: &str = "J=<<C::n>> K={{NuméroPage}} L={{NuméroEnreg}} M={{DateActuelle}} N=<<v>> P={{PageNumber}} Q={{HeureActuelle}}";

struct An6 {
    f: Vec<u8>,
    names: NameTable,
    table: u32,
    lc: u32,
    n: FieldRef,
    /// gn, gd, gh, gts, tx, tv, tr.
    ids: BTreeMap<&'static str, u32>,
}

impl An6 {
    fn new() -> Self {
        let mut f = ok(build_items(Header::new(0x1000), &[], lay()));
        let c = ok(create_table(&mut f, "C", WHO, lay()));
        let r = ok(create_table(&mut f, "R", WHO, lay()));
        let mut field = |t: &fmstore::tables::Created, n: &str, ty| FieldRef {
            occurrence: t.occurrence,
            field: ok(create_field(
                &mut f,
                t.id,
                n,
                &NewField::standard(ty),
                WHO,
                lay(),
            ))
            .0,
        };
        let n = field(&c, "n", DataType::Number);
        let a = field(&c, "a", DataType::Text);
        let b = field(&c, "b", DataType::Text);
        let cc = field(&c, "c", DataType::Text);
        let ck = field(&c, "k", DataType::Number);
        let rk = field(&r, "k", DataType::Number);
        let rx = field(&r, "x", DataType::Text);
        let u = |r: FieldRef| u16::try_from(r.field).unwrap_or(0);
        let info = ok(FieldInfo::from_catalog(&f, c.id));
        for (nv, kv) in [("5", "1"), ("1", "2"), ("100", "3")] {
            let mut rec = Record::default();
            rec.fields.entry(u(n)).or_default().insert(1, nv.into());
            rec.fields.entry(u(ck)).or_default().insert(1, kv.into());
            ok(create_record(&mut f, c.id, &rec, &info, lay()));
        }
        let info = ok(FieldInfo::from_catalog(&f, r.id));
        let mut rec = Record::default();
        rec.fields.entry(u(rk)).or_default().insert(1, "2".into());
        rec.fields
            .entry(u(rx))
            .or_default()
            .insert(1, "rel2".into());
        ok(create_record(&mut f, r.id, &rec, &info, lay()));
        let def = RelDef::new(
            c.occurrence,
            r.occurrence,
            vec![Criterion {
                op: Op::Eq,
                field1: ck.field,
                field2: rk.field,
            }],
        );
        ok(create_relationship(&mut f, &def, WHO, lay()));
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
        // Layout bounds = §2.1's 1100 × 700 window bounds less (8, 135),
        // less the +43 growth on anchored right edges.
        let bx = |left: f64, top: f64, right: f64, bottom: f64| Bounds {
            top,
            left,
            bottom,
            right,
        };
        let mut ids = BTreeMap::new();
        for (name, r, bnd) in [
            ("gn", n, bx(309.0, 259.0, 562.0, 291.0)),
            ("gd", a, bx(309.0, 200.0, 562.0, 232.0)),
            ("gh", b, bx(309.0, 150.0, 562.0, 182.0)),
            ("gts", cc, bx(309.0, 100.0, 562.0, 132.0)),
        ] {
            let o = NewObject::from(field_record(bnd, r, DISPLAY_EDIT, None));
            ids.insert(name, ok(add_object(&mut f, lc, o, Place::Auto, WHO, lay())));
        }
        for (name, top, display) in [
            ("tx", 465.0, TX),
            ("tv", 500.0, "V=<<$$v>>"),
            ("tr", 530.0, "W=<<R::x>>"),
        ] {
            let text = to_stored(&f, Some(c.occurrence), display);
            // LAY-09 v1.5 §2.5: typed text with placeholders has bit 08.
            let mut rec = text_record(bx(359.0, top, 1200.0, top + 23.0));
            set_text_flags(&mut rec, text_flags_for(&text));
            let o = NewObject {
                text: Some(text),
                ..NewObject::from(rec)
            };
            ids.insert(name, ok(add_object(&mut f, lc, o, Place::Auto, WHO, lay())));
        }
        let mut names = ok(file_names(&f));
        names.context = c.occurrence;
        An6 {
            f,
            names,
            table: c.id,
            lc,
            n,
            ids,
        }
    }

    fn id(&self, name: &str) -> u32 {
        self.ids.get(name).copied().unwrap_or(0)
    }

    fn c(&self, src: &str) -> scripts::Calc {
        let c = compile(src, loc(), &self.names).unwrap_or_else(|e| panic!("{src}: {e}"));
        scripts::Calc {
            source: c.source,
            exec: c.exec,
        }
    }

    fn key(&self, rest: &[&[u8]]) -> ItemKey {
        let k = |n: u32| ok(key_number(n).ok_or("key"));
        let mut full = vec![vec![0x04], vec![0x05], k(self.lc)];
        full.extend(rest.iter().map(|r| r.to_vec()));
        ItemKey::value(full)
    }

    /// A runtime on `LC` at record `rec` (from 1), the clock fixed.
    fn at(&self, f: &[u8], rec: usize) -> (Runtime, ScriptCalc) {
        let mut rt = ok(Runtime::new(f.to_vec(), lay(), self.table));
        for (name, id) in &self.ids {
            rt.object_names.insert((self.lc, *id), (*name).to_string());
        }
        ok(rt.enter_layout(self.lc));
        let mut calc = ScriptCalc::new(loc(), "an6");
        calc.clock = Box::new(|| clock(10, 20, 30));
        ok(rt.user_go_to_record(rec, &mut calc));
        (rt, calc)
    }

    fn eval(&self, rt: &mut Runtime, calc: &mut ScriptCalc, src: &str) -> String {
        let v = calc
            .eval(&self.c(src), rt)
            .unwrap_or_else(|e| Value::Text(format!("ERR {e}")));
        v.to_text(loc())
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

#[test]
fn lay06_lay09_vectors() {
    let an = An6::new();
    let mut t = Tally::default();
    let mut f = an.f.clone();
    let (gn, gd, gh, gts) = (an.id("gn"), an.id("gd"), an.id("gh"), an.id("gts"));

    // §2.3: anchors, the hide condition on gn, a condition on gd.
    ok(set_anchors(
        &mut f,
        an.lc,
        gn,
        ANCHOR_LEFT | ANCHOR_TOP | ANCHOR_RIGHT,
        WHO,
        lay(),
    ));
    ok(set_anchors(
        &mut f,
        an.lc,
        gd,
        ANCHOR_TOP | ANCHOR_RIGHT,
        WHO,
        lay(),
    ));
    ok(set_anchors(
        &mut f,
        an.lc,
        gh,
        ANCHOR_LEFT | ANCHOR_BOTTOM,
        WHO,
        lay(),
    ));
    let hide = an.c("C::n > 50");
    ok(set_object_hide(&mut f, an.lc, gn, Some(&hide), WHO, lay()));
    let cond = ok(fmformula::script_calc::formula_condition(
        "1",
        &fmstore::layouts::CondStyle::default(),
        loc(),
        &an.names,
    ));
    ok(set_conditions(&mut f, an.lc, gd, &[cond], WHO, lay()));
    ok(set_tab_order(&mut f, an.lc, &[gd, gn, gh, gts], WHO, lay()));

    let m = t.mark();
    let objs = ok(read_objects(&f, an.lc));
    // New objects carry 00400000 (selected at saving, LAY-06 v1.7).
    let flags = |id: u32| objs.get(id).map_or(0, |o| o.flags & !0x0040_0000);
    for (id, obj, want) in [
        ("§2.3 gn flags 70000004", gn, 0x7000_0004),
        ("§2.3 gd flags 60000001", gd, 0x6000_0001),
        ("A06 gh flags 90000000", gh, 0x9000_0000),
        ("§2.3 gts flags 30000000 (default)", gts, 0x3000_0000),
    ] {
        t.check(id, flags(obj) == want, || format!("{:08X}", flags(obj)));
    }
    let mut g = f.clone();
    ok(set_object_hide(&mut g, an.lc, gn, None, WHO, lay()));
    ok(set_conditions(&mut g, an.lc, gd, &[], WHO, lay()));
    let o2 = ok(read_objects(&g, an.lc));
    let fl = |id: u32| o2.get(id).map_or(0, |o| o.flags & !0x0040_0000);
    t.check(
        "§2.3 bits 4 and 1 cleared with 8D / 8A",
        fl(gn) == 0x7000_0000 && fl(gd) == 0x6000_0000,
        || format!("{:08X} {:08X}", fl(gn), fl(gd)),
    );
    t.section("§2.3 / A06 flags word", m);

    let m = t.mark();
    let items: BTreeMap<_, _> = ok(scan_items(&f)).into_iter().collect();
    let get = |k: &ItemKey| items.get(k).cloned().unwrap_or_else(|| vec![0xEE]);
    let k = |n: u32| ok(key_number(n).ok_or("key"));
    for (pos, obj) in [(1u16, gd), (2, gn), (3, gh), (4, gts)] {
        let v = get(&an.key(&[&[0x15], &pos.to_be_bytes()]));
        let want = format!("000201{obj:02X}0000000001");
        t.check(&format!("§2.3 15/{pos:04X}"), x(&v) == want, || x(&v));
        let r = get(&an.key(&[&[0x05], &k(obj), &[0x07]]));
        t.check(
            &format!("§2.3 05/{obj}/07 = {pos:04X}"),
            r == pos.to_be_bytes(),
            || x(&r),
        );
    }
    t.check(
        "tab order read back (15)",
        objs.tab_order == [gd, gn, gh, gts],
        || format!("{:?}", objs.tab_order),
    );
    t.check(
        "tab ranks read back (07)",
        [gn, gd, gh, gts].map(|i| objs.get(i).and_then(|o| o.tab_rank))
            == [Some(2), Some(1), Some(3), Some(4)],
        String::new,
    );
    t.section("§2.3 tab order storage", m);

    // A01–A03, text object tx fixed.
    let m = t.mark();
    let (mut rt, mut calc) = an.at(&f, 2);
    let attr = |rt: &mut Runtime, calc: &mut ScriptCalc, o: &str, a: &str| {
        an.eval(
            rt,
            calc,
            &format!("GetLayoutObjectAttribute ( \"{o}\" ; \"{a}\" )"),
        )
    };
    let bounds_of = |s: String| s.trim_end_matches(" 0").to_string();
    for (w, h, gn_b, gd_b, gh_b) in [
        (
            1100,
            700,
            "317 394 613 426",
            "360 335 613 367",
            "317 285 570 317",
        ),
        (
            1400,
            984,
            "317 394 930 426",
            "677 335 930 367",
            "317 358 570 390",
        ),
        (
            1660,
            1000,
            "317 394 1190 426",
            "937 335 1190 367",
            "317 374 570 406",
        ),
    ] {
        ok(rt.user_resize(w, h, &mut calc));
        for (id, o, want) in [
            ("A01 gn", "gn", gn_b),
            ("A02 gd", "gd", gd_b),
            ("A03 gh", "gh", gh_b),
            ("§2.1 gts", "gts", "317 235 570 267"),
            ("§2.1 tx", "tx", "367 600 1208 623"),
        ] {
            let got = bounds_of(attr(&mut rt, &mut calc, o, "bounds"));
            t.check(&format!("{id} at {w} × {h}"), got == want, || got.clone());
        }
        let width = attr(&mut rt, &mut calc, "gd", "width");
        let height = attr(&mut rt, &mut calc, "gh", "height");
        let left = attr(&mut rt, &mut calc, "gd", "left");
        let top = attr(&mut rt, &mut calc, "gh", "top");
        let want_left = gd_b.split(' ').next().unwrap_or("");
        let want_top = gh_b.split(' ').nth(1).unwrap_or("");
        t.check(
            &format!("A02/A03 width 253, height 32, left / top at {w} × {h}"),
            width == "253" && height == "32" && left == want_left && top == want_top,
            || format!("{width} {height} {left} {top}"),
        );
    }
    t.section("§2.1 / A01–A03 anchors", m);

    // LAY-06 v1.7 (V25): `rotation` in degrees (2700 → 270), the same
    // angle as the fifth value of `bounds`; 0 for an unrotated object.
    let m = t.mark();
    let tx = an.id("tx");
    let mut st = ok(objs
        .get(tx)
        .and_then(fmstore::themes::object_style)
        .ok_or("no style"));
    st.local.insert(
        fmstore::themes::PROP_ROTATION,
        fmstore::layouts::Prop::Int(2700),
    );
    let mut g = f.clone();
    ok(fmstore::themes::set_object_style(
        &mut g,
        an.lc,
        tx,
        &st,
        WHO,
        lay(),
    ));
    let (mut rt2, mut calc2) = an.at(&g, 2);
    ok(rt2.user_resize(1100, 700, &mut calc2));
    let rot = attr(&mut rt2, &mut calc2, "tx", "rotation");
    let b = attr(&mut rt2, &mut calc2, "tx", "bounds");
    let plain = attr(&mut rt2, &mut calc2, "gn", "rotation");
    t.check(
        "V25 rotation 270, bounds' fifth value 270",
        rot == "270" && b.split(' ').nth(4) == Some("270") && plain == "0",
        || format!("{rot} / {b} / {plain}"),
    );
    t.section("LAY-06 v1.7 V25 rotation", m);

    // A04–A05: Tab from no active field.
    let m = t.mark();
    let tabs = |rec: usize| {
        let (mut rt, mut calc) = an.at(&f, rec);
        (0..5)
            .map(|_| {
                ok(rt.user_tab(&mut calc));
                rt.active_layout_object_name()
            })
            .collect::<Vec<_>>()
            .join(" ")
    };
    let a04 = tabs(2);
    t.check(
        "A04 record 2: gd gn gh gts gd",
        a04 == "gd gn gh gts gd",
        || a04.clone(),
    );
    let a05 = tabs(3);
    t.check(
        "A05 gn hidden (record 3): gd gh gts gd",
        a05.starts_with("gd gh gts gd"),
        || a05.clone(),
    );
    t.section("§2.2 / A04–A05 tab order", m);

    // LAY-09 storage: M06, M07, the tv sample.
    let m = t.mark();
    let cn = ok(encode_ref(an.n).ok_or("ref"));
    let stored_tx = format!(
        "J=<<\u{1}\u{2}\u{e}{cn}>> K={{{{1015}}}} L={{{{1020}}}} M={{{{1002}}}} N=<<v>> P={{{{PageNumber}}}} Q={{{{1029}}}}"
    );
    let got = to_stored(&f, None, TX);
    t.check("M06/M07 stored form of tx", got == stored_tx, || {
        got.clone()
    });
    t.check("display form back", to_display(&f, &got) == TX, || {
        to_display(&f, &got)
    });
    let spec = FieldRef {
        occurrence: 1_065_090,
        field: 7,
    };
    t.check(
        "M06 <<C::n>> (occurrence 03D00002, field 7) = 0003D000020107",
        encode_ref(spec).as_deref() == Some("0003D000020107")
            && decode_ref("0003D000020107") == Some(spec),
        || format!("{:?}", encode_ref(spec)),
    );
    let tx = objs.get(an.id("tx")).and_then(|o| o.text.clone());
    t.check(
        "tx key 01 holds the stored form",
        tx.as_deref() == Some(&stored_tx[..]),
        || format!("{tx:?}"),
    );
    let tv = get(&an.key(&[&[0x05], &k(an.id("tv")), &[0x01]]));
    t.check(
        "§2.3 tv key 01 = 0C 67 66 66 7E 7E 2C 64 64",
        x(&tv) == "0C6766667E7E2C6464",
        || x(&tv),
    );
    t.check(
        // v1.11 §2.1.3: 1000 + `UserName` (`1F`), deduced by the spec.
        "{{NomUtilisateur}} stored as {{1031}}",
        to_stored(&f, None, "{{NomUtilisateur}}") == "{{1031}}",
        || to_stored(&f, None, "{{NomUtilisateur}}"),
    );
    // v1.2 MF03: `<<n>>` (the layout's occurrence) gets U+0001 U+0001
    // U+000E, `<<C::n>>` U+0001 U+0002 U+000E; both read back.
    let qd = to_stored(&f, Some(an.n.occurrence), "QD <<n>> <<C::n>>");
    t.check(
        "MF03 QD prefixes 01 01 0E, 01 02 0E",
        qd == format!("QD <<\u{1}\u{1}\u{e}{cn}>> <<\u{1}\u{2}\u{e}{cn}>>")
            && to_display(&f, &qd) == "QD <<n>> <<C::n>>",
        || format!("{qd:?}"),
    );
    t.section("§2.3 / M06–M07 storage", m);

    // M01–M05: browse-mode content, record 2, $$v = VAL.
    let m = t.mark();
    let (mut rt, mut calc) = an.at(&f, 2);
    let tv_before = attr(&mut rt, &mut calc, "tv", "content");
    t.check("tv before $$v: V=", tv_before == "V=", || tv_before.clone());
    rt.set_variable("$$v", 1, Value::Text("VAL".into()));
    let want = "J=1 K=? L=2 M=01/12/2026 N=<<v>> P={{PageNumber}} Q=10:20:30";
    let got = attr(&mut rt, &mut calc, "tx", "content");
    t.check("M01–M03, M05 content of tx", got == want, || got.clone());
    let got = attr(&mut rt, &mut calc, "tv", "content");
    t.check("M04 content of tv = V=VAL", got == "V=VAL", || got.clone());
    let got = calc.object_text(&mut rt, an.lc, an.id("tx"));
    t.check(
        "object_text (UI) = content",
        got.as_deref() == Some(want),
        || format!("{got:?}"),
    );
    let got = attr(&mut rt, &mut calc, "tr", "content");
    t.check(
        "related merge field: R::x of the related record",
        got == "W=rel2",
        || got.clone(),
    );
    calc.clock = Box::new(|| clock(10, 24, 5));
    let got = attr(&mut rt, &mut calc, "tx", "content");
    t.check(
        "§2.2 time recomputed at each read",
        got.ends_with("Q=10:24:05"),
        || got.clone(),
    );
    let (mut rt, mut calc) = an.at(&f, 3);
    let got = attr(&mut rt, &mut calc, "tx", "content");
    t.check(
        "record 3: J=100, L=3",
        got.starts_with("J=100 K=? L=3 "),
        || got.clone(),
    );
    t.section("§2.2 / M01–M05 content", m);

    // LAY-09 v1.5 §2.5, P01–P06: the placeholder bit (7.1 = 8).
    let m = t.mark();
    let mut g = f.clone();
    let lc = an.lc;
    for (name, flags, top) in [("pa0", 0, 560.0), ("pa8", 8, 590.0)] {
        let mut rec = text_record(Bounds {
            top,
            left: 359.0,
            bottom: top + 23.0,
            right: 900.0,
        });
        set_text_flags(&mut rec, flags);
        let o = NewObject {
            text: Some("PA {{1015}}".into()),
            name: Some(name.into()),
            ..NewObject::from(rec)
        };
        ok(add_object(&mut g, lc, o, Place::Auto, WHO, lay()));
    }
    let obj = |name: &str, x: &str| {
        let tag = match name {
            "" => String::new(),
            f => format!("<TextObj flags=\"{f}\"/>"),
        };
        format!(
            "<Object type=\"Text\" name=\"{x}\"><Bounds top=\"620\" left=\"359\" bottom=\"643\" right=\"900\"/><Text><StyledText><Data><![CDATA[{x} {}]]></Data></StyledText></Text>{tag}</Object>",
            match x {
                "PX" => "{{NuméroPage}} <<C::n>>",
                "PY" => "{{1015}} <<C::n>> {{1020}}",
                _ => "<<C::n>>",
            }
        )
    };
    let xml = format!(
        "<fmxmlsnippet type=\"LayoutObjectList\"><Layout>{}{}{}{}</Layout></fmxmlsnippet>",
        obj("8", "PX"),
        obj("8", "PY"),
        obj("0", "PZ"),
        obj("", "PW"),
    );
    ok(fmstore::clipboard::paste(
        &mut g,
        &xml,
        fmstore::clipboard::Target::Layout(lc),
        None,
        WHO,
        lay(),
    ));
    let objs = ok(read_objects(&g, lc));
    let named = |n: &str| objs.objects.iter().find(|o| o.name.as_deref() == Some(n));
    let stored = |n: &str| named(n).and_then(|o| o.text.clone()).unwrap_or_default();
    let bit = |n: &str| named(n).and_then(text_flags);
    t.check(
        "P01 same stored {{1015}}, 7.1 = 0 vs 8",
        stored("pa0") == stored("pa8") && bit("pa0") == Some(0) && bit("pa8") == Some(8),
        || format!("{:?} {:?}", bit("pa0"), bit("pa8")),
    );
    let (mut rt, mut calc) = an.at(&g, 2);
    let pa0 = attr(&mut rt, &mut calc, "pa0", "content");
    let pa8 = attr(&mut rt, &mut calc, "pa8", "content");
    t.check(
        "P01/P03 bit clear: PA {{1015}}; set: PA ?",
        pa0 == "PA {{1015}}" && pa8 == "PA ?",
        || format!("{pa0} / {pa8}"),
    );
    let (px, py, pz, pw) = (stored("PX"), stored("PY"), stored("PZ"), stored("PW"));
    t.check(
        "P06 flags 8: symbol names and merge fields converted, bit kept",
        px == format!("PX {{{{1015}}}} <<\u{1}\u{2}\u{e}{cn}>>")
            && py == format!("PY {{{{1015}}}} <<\u{1}\u{2}\u{e}{cn}>> {{{{1020}}}}")
            && bit("PX") == Some(8)
            && bit("PY") == Some(8),
        || format!("{px:?} {py:?}"),
    );
    t.check(
        "P02/P06 flags 0 or no TextObj: as given, bit clear",
        pz == "PZ <<C::n>>" && pw == "PW <<C::n>>" && bit("PZ") == Some(0) && bit("PW") == Some(0),
        || format!("{pz:?} {pw:?} {:?}", bit("PZ")),
    );
    let shown: Vec<String> = ["PX", "PY", "PZ", "PW"]
        .iter()
        .map(|n| attr(&mut rt, &mut calc, n, "content"))
        .collect();
    t.check(
        "P06 Browse: PX ? 1, PY ? 1 2, PZ literal",
        shown == ["PX ? 1", "PY ? 1 2", "PZ <<C::n>>", "PW <<C::n>>"],
        || format!("{shown:?}"),
    );
    let copy = |n: &str| {
        let ids = named(n).map(|o| vec![o.id]).unwrap_or_default();
        let sel = fmstore::clipboard::Selection::LayoutObjects {
            layout: lc,
            ids: &ids,
        };
        ok(fmstore::clipboard::copy(&g, sel, None))
            .map(|c| c.1)
            .unwrap_or_default()
    };
    let (cx, cz) = (copy("PX"), copy("PZ"));
    t.check(
        "P05 copy: <TextObj flags=\"8\">, symbols and fields by name",
        cx.contains("<TextObj flags=\"8\">")
            && cx.contains("PX {{NuméroPage}} <<C::n>>")
            && cz.contains("<TextObj flags=\"0\">")
            && cz.contains("PZ <<C::n>>"),
        || format!("{cx}\n{cz}"),
    );
    t.section("v1.5 §2.5 / P01–P06 placeholder flag", m);

    // LAY-09 v1.7 §2.5, P08: bit 02 plays no part in placeholders; every
    // `flags` value comes back unchanged on copy.
    let m = t.mark();
    let b_obj = |x: &str, f: u64| {
        format!(
            "<Object type=\"Text\" name=\"{x}\"><Bounds top=\"650\" left=\"359\" bottom=\"673\" right=\"900\"/><Text><StyledText><Data><![CDATA[{x} {{{{NuméroPage}}}}]]></Data></StyledText></Text><TextObj flags=\"{f}\"/></Object>"
        )
    };
    let bs = [("B0", 0), ("B2", 2), ("B8", 8), ("BA", 10)];
    let xml = format!(
        "<fmxmlsnippet type=\"LayoutObjectList\"><Layout>{}</Layout></fmxmlsnippet>",
        bs.iter().map(|(x, f)| b_obj(x, *f)).collect::<String>()
    );
    ok(fmstore::clipboard::paste(
        &mut g,
        &xml,
        fmstore::clipboard::Target::Layout(lc),
        None,
        WHO,
        lay(),
    ));
    let objs = ok(read_objects(&g, lc));
    let named = |n: &str| objs.objects.iter().find(|o| o.name.as_deref() == Some(n));
    let (mut rt, mut calc) = an.at(&g, 2);
    for (x, f) in bs {
        let o = named(x);
        let stored = o.and_then(|o| o.text.clone()).unwrap_or_default();
        let shown = attr(&mut rt, &mut calc, x, "content");
        let ids = o.map(|o| vec![o.id]).unwrap_or_default();
        let sel = fmstore::clipboard::Selection::LayoutObjects {
            layout: lc,
            ids: &ids,
        };
        let back = ok(fmstore::clipboard::copy(&g, sel, None))
            .map(|c| c.1)
            .unwrap_or_default();
        let live = f & 8 != 0;
        let want_stored = if live {
            format!("{x} {{{{1015}}}}")
        } else {
            format!("{x} {{{{NuméroPage}}}}")
        };
        let want_shown = if live {
            format!("{x} ?")
        } else {
            want_stored.clone()
        };
        t.check(
            &format!("P08 {x}: flags {f} kept, stored and drawn"),
            o.and_then(text_flags) == Some(f)
                && stored == want_stored
                && shown == want_shown
                && back.contains(&format!("<TextObj flags=\"{f}\">")),
            || format!("{:?} {stored:?} {shown:?} {back}", o.and_then(text_flags)),
        );
    }
    t.section("v1.7 §2.5 / P08 bit 02 and placeholders", m);

    println!("LAY-06 / LAY-09 summary:");
    for l in &t.lines {
        println!("  {l}");
    }
    let total = t.pass + t.fails.len();
    println!("  total: {}/{total} pass", t.pass);
    assert!(t.fails.is_empty(), "{:#?}", t.fails);
}

/// LAY-06 v1.1 §2.4 (A01): the four 150 × 19 objects at layout left 712
/// (window left = layout + 8) in content areas 1247, 1067, 867 and 667
/// wide, for the 1024-wide layout; the tops do not move.
#[test]
fn lay06_v11_smaller_windows_and_centred_objects() {
    let anchored = |flags: u64| {
        let mut o = fmstore::layouts::Object::new(
            fmstore::layouts::OBJ_TEXT,
            1,
            Bounds {
                top: 110.0,
                left: 712.0,
                bottom: 129.0,
                right: 862.0,
            },
        );
        o.flags = flags;
        o
    };
    let objects = [
        ("aDef", anchored(0)),
        ("aR", anchored(ANCHOR_LEFT | ANCHOR_RIGHT)),
        ("aLR", anchored(ANCHOR_RIGHT)),
        ("aB", anchored(ANCHOR_TOP | ANCHOR_BOTTOM)),
    ];
    // Content width, height, then left … right of each object.
    type Row = (f64, f64, [(i64, i64); 4]);
    let want: [Row; 4] = [
        (
            1247.0,
            657.0,
            [(832, 982), (720, 1093), (943, 1093), (832, 982)],
        ),
        (
            1067.0,
            657.0,
            [(742, 892), (720, 913), (763, 913), (742, 892)],
        ),
        (867.0, 640.0, [(720, 870); 4]),
        (667.0, 640.0, [(720, 870); 4]),
    ];
    for (w, h, expect) in want {
        for ((name, o), e) in objects.iter().zip(expect) {
            let b = o
                .bounds_in((1024.0, 768.0), (w, h))
                .unwrap_or_else(|| panic!("{name}: no bounds"));
            let got = (
                (b.left + 8.0).round() as i64,
                (b.right + 8.0).round() as i64,
            );
            assert_eq!(got, e, "{name} at {w} wide");
            assert_eq!(b.top, 110.0, "{name} top at {w} wide");
        }
    }
}

/// LAY-06 v1.2 §2.5 (V01): on a layout 931 points tall, the tops of `vN`
/// (left + top), `vT` (no anchor) and `vB` (top + bottom) in content areas
/// 657, 857, 1057 and 1247 high: `vT` moves down by half the growth.
#[test]
fn lay06_v12_vertical_centring() {
    let anchored = |flags: u64| {
        let mut o = fmstore::layouts::Object::new(
            fmstore::layouts::OBJ_TEXT,
            1,
            Bounds {
                top: 500.0,
                left: 1500.0,
                bottom: 519.0,
                right: 1650.0,
            },
        );
        o.flags = flags;
        o
    };
    let objects = [
        ("vN", anchored(ANCHOR_LEFT | ANCHOR_TOP), [0.0; 4]),
        ("vT", anchored(0), [0.0, 0.0, 63.0, 158.0]),
        ("vB", anchored(ANCHOR_TOP | ANCHOR_BOTTOM), [0.0; 4]),
    ];
    for (name, o, moves) in &objects {
        for (h, dy) in [657.0, 857.0, 1057.0, 1247.0].into_iter().zip(moves) {
            let b = o
                .bounds_in((1830.0, 931.0), (1830.0, h))
                .unwrap_or_else(|| panic!("{name}: no bounds"));
            assert_eq!(b.top, 500.0 + dy, "{name} top at {h} high");
        }
    }
}
