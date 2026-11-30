//! SCH-03 v1.1 vectors (§3 O01–O34, §2.5 the 5 default fields), FieldInfo
//! from the catalog, auto-enter, and the option / serial property tests.
//! Synthetic buffers only; names "user1ab" / "Admin". Run with
//! `--nocapture` for the summary.
#![allow(clippy::panic)]

mod common;

use std::collections::BTreeMap;

use common::{Rng, Tally};
use fmstore::fields::{
    DataType, Definition, Field, FieldCatalog, Kind, NewField, SideKeys, create_field,
    default_options, read_fields, set_options,
};
use fmstore::header::Header;
use fmstore::index::Lang;
use fmstore::options::{AutoValue, IndexLang, Options, next_serial};
use fmstore::pages::check_links;
use fmstore::record::{Record, read_record};
use fmstore::records::{
    AutoContext, FieldInfo, RecordError, WriteWith, create_record_with, record_path,
    update_record_with,
};
use fmstore::stream::FullKey;
use fmstore::tables::{Author, create_table};
use fmstore::tree::{ItemKey, build_items, scan_items};
use fmstore::update::{Layout, check_layout, put};

const WHO: Author<'static> = Author {
    user: "user1ab",
    account: "Admin",
};
const CTX: AutoContext<'static> = AutoContext {
    user: "user1ab",
    account: "Admin",
    date: "29/11/2026",
    time: "10:20:30",
    timestamp: "29/11/2026 10:20:30",
};

fn ok<T, E: std::fmt::Debug>(r: Result<T, E>) -> T {
    match r {
        Ok(v) => v,
        Err(e) => panic!("unexpected error: {e:?}"),
    }
}

fn hex(s: &str) -> Vec<u8> {
    let s: String = s.split_whitespace().collect();
    (0..s.len())
        .step_by(2)
        .map(|i| ok(u8::from_str_radix(&s[i..i + 2], 16)))
        .collect()
}

fn p(s: &str) -> FullKey {
    s.split('/').map(hex).collect()
}

fn items(f: &[u8]) -> BTreeMap<ItemKey, Vec<u8>> {
    ok(scan_items(f)).into_iter().collect()
}

fn val(f: &[u8], s: &str) -> Option<Vec<u8>> {
    items(f).get(&ItemKey::value(p(s))).cloned()
}

fn clean(f: &[u8]) -> Result<(), String> {
    Header::open(f).map_err(|e| format!("open: {e:?}"))?;
    check_links(f).map_err(|e| format!("links: {e:?}"))?;
    match check_layout(f) {
        Ok(v) if v.is_empty() => Ok(()),
        r => Err(format!("layout: {r:?}")),
    }
}

fn table() -> (Vec<u8>, u32) {
    let mut f = ok(build_items(Header::new(0x1000), &[], Layout::default()));
    let id = ok(create_table(&mut f, "sch3", WHO, Layout::default())).id;
    (f, id)
}

/// W1 W3 W4 W5 W7 W9 W11 (the §3 column order) into W1–W11.
fn words(w: [u16; 7]) -> Options {
    let mut o = [0; 11];
    for (i, n) in [1, 3, 4, 5, 7, 9, 11].into_iter().enumerate() {
        o[n - 1] = w[i];
    }
    Options(o)
}

fn text(s: &str) -> Option<String> {
    Some(s.to_string())
}

/// The lists `FF00`, `FF01`, `FF02` as read.
fn lists(fl: &Field) -> [Option<u8>; 3] {
    [[0xFF, 0x00], [0xFF, 0x01], [0xFF, 0x02]].map(|k| {
        fl.lists
            .get(&k[..])
            .and_then(|v| v.first().copied())
            .filter(|_| fl.lists[&k[..]].len() == 1)
    })
}

struct Vector {
    id: &'static str,
    name: &'static str,
    kind: Kind,
    ty: DataType,
    reps: u16,
    /// §3: W1 W3 W4 W5 W7 W9 W11 (elided words: as O01, or a plain field).
    expect: [u16; 7],
    build: fn() -> Options,
    decode: fn(&Options) -> bool,
    side: SideKeys,
    lists: [Option<u8>; 3],
}

const P: u16 = 0x0018;

fn auto(v: AutoValue) -> Options {
    Options::PLAIN.with_auto_value(Some(v))
}

fn is_auto(o: &Options, v: AutoValue) -> bool {
    o.auto_value() == Some(v) && o.serial_increment() == 1
}

#[allow(clippy::too_many_arguments)]
fn v(
    id: &'static str,
    name: &'static str,
    kind: Kind,
    ty: DataType,
    expect: [u16; 7],
    build: fn() -> Options,
    decode: fn(&Options) -> bool,
    side: &SideKeys,
    lists: [Option<u8>; 3],
) -> Vector {
    Vector {
        id,
        name,
        kind,
        ty,
        reps: 1,
        expect,
        build,
        decode,
        side: side.clone(),
        lists,
    }
}

fn vectors() -> Vec<Vector> {
    use AutoValue as A;
    use DataType::*;
    use Kind::*;
    let serial1 = SideKeys {
        next_serial: text("1"),
        ..SideKeys::default()
    };
    let none = SideKeys::default();
    let create = [Some(1), None, None];
    let both = [Some(1), None, Some(1)];
    let calc = [Some(0), Some(0), None];
    let no = [None, None, None];
    let mut out = vec![
        v(
            "O01",
            "aCrD",
            Standard,
            Text,
            [0, P, 0, 1, 0, 1, 0],
            || auto(A::CreationDate),
            |o| is_auto(o, A::CreationDate) && o.at_create() && !o.at_commit(),
            &serial1,
            create,
        ),
        v(
            "O02",
            "aCrH",
            Standard,
            Text,
            [1, P, 0, 1, 0, 1, 0],
            || auto(A::CreationTime),
            |o| is_auto(o, A::CreationTime),
            &serial1,
            create,
        ),
        v(
            "O03",
            "aCrTS",
            Standard,
            Text,
            [2, P, 0, 1, 0, 1, 0],
            || auto(A::CreationTimestamp),
            |o| is_auto(o, A::CreationTimestamp),
            &serial1,
            create,
        ),
        v(
            "O04",
            "aCrN",
            Standard,
            Text,
            [3, P, 0, 1, 0, 1, 0],
            || auto(A::CreationName),
            |o| is_auto(o, A::CreationName),
            &serial1,
            create,
        ),
        v(
            "O05",
            "aCrA",
            Standard,
            Text,
            [4, P, 0, 1, 0, 1, 0],
            || auto(A::CreationAccount),
            |o| is_auto(o, A::CreationAccount),
            &serial1,
            create,
        ),
        v(
            "O06",
            "aMoD",
            Standard,
            Text,
            [5, P, 0, 1, 0, 1, 0],
            || auto(A::ModificationDate),
            |o| is_auto(o, A::ModificationDate) && o.at_create() && o.at_commit(),
            &serial1,
            both,
        ),
        v(
            "O07",
            "aMoTS",
            Standard,
            Text,
            [7, P, 0, 1, 0, 1, 0],
            || auto(A::ModificationTimestamp),
            |o| is_auto(o, A::ModificationTimestamp) && o.at_commit(),
            &serial1,
            both,
        ),
        v(
            "O08",
            "aMoA",
            Standard,
            Text,
            [9, P, 0, 1, 0, 1, 0],
            || auto(A::ModificationAccount),
            |o| is_auto(o, A::ModificationAccount) && o.at_commit(),
            &serial1,
            both,
        ),
        v(
            "O09",
            "aSer",
            Standard,
            Number,
            [0, P, 0, 2, 0, 2, 0],
            || {
                Options::PLAIN
                    .with_serial_on_create(true)
                    .with_serial_increment(2)
            },
            |o| {
                o.serial_on_create()
                    && !o.serial_on_commit()
                    && o.serial_increment() == 2
                    && o.auto_value().is_none()
            },
            &SideKeys {
                next_serial: text("5"),
                ..SideKeys::default()
            },
            create,
        ),
        v(
            "O10",
            "aSerC",
            Standard,
            Text,
            [0, P, 0, 0x0200, 0, 1, 0],
            || Options::PLAIN.with_serial_on_commit(true),
            |o| o.serial_on_commit() && !o.serial_on_create() && !o.at_create() && o.at_commit(),
            &SideKeys {
                next_serial: text("A7"),
                ..SideKeys::default()
            },
            [None, None, Some(1)],
        ),
        v(
            "O11",
            "aPrev",
            Standard,
            Text,
            [0, P, 0, 0x0010, 0, 1, 0],
            || Options::PLAIN.with_last_visited(true),
            |o| o.last_visited() && o.at_create(),
            &serial1,
            create,
        ),
        v(
            "O12",
            "aData",
            Standard,
            Text,
            [0, P, 0, 0x0004, 0, 1, 0],
            || Options::PLAIN.with_auto_data(true),
            |o| o.auto_data() && o.at_create(),
            &SideKeys {
                next_serial: text("1"),
                data: text("XYZ"),
                ..SideKeys::default()
            },
            create,
        ),
        v(
            "O13",
            "aProh",
            Standard,
            Text,
            [0, P, 0, 0x0101, 0, 1, 0],
            || auto(A::CreationDate).with_prohibit_modification(true),
            |o| is_auto(o, A::CreationDate) && o.prohibit_modification(),
            &serial1,
            create,
        ),
        v(
            "O14",
            "aCalc",
            Standard,
            Text,
            [0, P, 0, 0x0008, 0, 1, 0],
            || Options::PLAIN.with_auto_calc(true),
            |o| o.auto_calc() && !o.calc_replaces(),
            &serial1,
            create,
        ),
        v(
            "O15",
            "aCalcR",
            Standard,
            Text,
            [0, P, 0, 0x0088, 0, 1, 0],
            || Options::PLAIN.with_auto_calc(true).with_calc_replaces(true),
            |o| o.auto_calc() && o.calc_replaces(),
            &serial1,
            create,
        ),
        v(
            "O16",
            "vNE",
            Standard,
            Text,
            [0, P, 0, 0, 0x0008, 0, 0],
            || Options::PLAIN.with_not_empty(true),
            |o| o.not_empty() && !o.validate_always() && !o.no_override() && !o.has_auto_enter(),
            &none,
            no,
        ),
        v(
            "O17",
            "vAlw",
            Standard,
            Text,
            [0, P, 0, 0, 0x0408, 0, 0],
            || {
                Options::PLAIN
                    .with_not_empty(true)
                    .with_validate_always(true)
            },
            |o| o.not_empty() && o.validate_always(),
            &none,
            no,
        ),
        v(
            "O18",
            "vNoOv",
            Standard,
            Text,
            [0, P, 0, 0, 0x000C, 0, 0],
            || Options::PLAIN.with_not_empty(true).with_no_override(true),
            |o| o.not_empty() && o.no_override(),
            &none,
            no,
        ),
        v(
            "O19",
            "vUn",
            Standard,
            Text,
            [0, P, 0x8000, 0, 0x0010, 0, 0],
            || Options::PLAIN.with_value_index(true).with_unique(true),
            |o| o.unique() && o.value_index() && !o.word_index() && o.indexed(),
            &none,
            no,
        ),
        v(
            "O20",
            "vEx",
            Standard,
            Text,
            [0, P, 0x8000, 0, 0x0020, 0, 0],
            || Options::PLAIN.with_value_index(true).with_existing(true),
            |o| o.existing() && o.value_index(),
            &none,
            no,
        ),
        v(
            "O21",
            "vTyN",
            Standard,
            Text,
            [0, P, 0, 0, 0x1000, 0, 0],
            || Options::PLAIN.with_numeric_only(true),
            |o| o.numeric_only() && !o.four_digit_year(),
            &none,
            no,
        ),
        v(
            "O22",
            "vTy4",
            Standard,
            Date,
            [0, P, 0, 0, 0x2000, 0, 0],
            || Options::PLAIN.with_four_digit_year(true),
            |o| o.four_digit_year() && !o.numeric_only(),
            &none,
            no,
        ),
        v(
            "O23",
            "vRng",
            Standard,
            Number,
            [0, P, 0, 0, 0x0040, 0, 0],
            || Options::PLAIN.with_in_range(true),
            |o| o.in_range(),
            &SideKeys {
                range_low: text("1"),
                range_high: text("10"),
                ..SideKeys::default()
            },
            no,
        ),
        v(
            "O24",
            "vMax",
            Standard,
            Text,
            [0, P, 0, 0, 0x0200, 0, 5],
            || Options::PLAIN.with_max_chars(true).with_max_length(5),
            |o| o.max_chars() && o.max_length() == 5,
            &none,
            no,
        ),
        v(
            "O25",
            "sGlob",
            Standard,
            Text,
            [0, P, 0x0001, 0, 0, 0, 0],
            || Options::PLAIN.with_global(true),
            |o| o.global() && !o.indexed(),
            &none,
            no,
        ),
        v(
            "O26",
            "sRep3",
            Standard,
            Text,
            [0, P, 0, 0, 0, 0, 0],
            || Options::PLAIN,
            |o| *o == Options::PLAIN,
            &none,
            no,
        ),
        v(
            "O27",
            "sIdxMin",
            Standard,
            Text,
            [0, P, 0x8000, 0, 0, 0, 0],
            || Options::PLAIN.with_value_index(true),
            |o| o.value_index() && !o.word_index(),
            &none,
            no,
        ),
        v(
            "O28",
            "sIdxAll",
            Standard,
            Text,
            [0, P, 0xA000, 0, 0, 0, 0],
            || Options::PLAIN.with_value_index(true).with_word_index(true),
            |o| o.value_index() && o.word_index(),
            &none,
            no,
        ),
        v(
            "O29",
            "sNoAuto",
            Standard,
            Text,
            [0, P, 0x4000, 0, 0, 0, 0],
            || Options::PLAIN.with_auto_index_off(true),
            |o| o.auto_index_off() && !o.indexed(),
            &none,
            no,
        ),
        v(
            "O30",
            "sLangEn",
            Standard,
            Text,
            [0, 0x0015, 0, 0, 0, 0, 0],
            || Options::PLAIN.with_index_lang(IndexLang::Known(Lang::English)),
            |o| o.index_lang() == IndexLang::Known(Lang::English),
            &none,
            no,
        ),
        v(
            "O31",
            "plain",
            Standard,
            Text,
            [0, 0x0002, 0, 0, 0, 0, 0],
            || Options::PLAIN.with_index_lang(IndexLang::Known(Lang::Unicode)),
            |o| o.index_lang() == IndexLang::Known(Lang::Unicode),
            &none,
            no,
        ),
        v(
            "O32",
            "uS",
            Calculation,
            Number,
            [0, P, 0x000A, 0, 0, 0, 0],
            || {
                let mut o = Options::PLAIN.with_unstored(true);
                o.0[3] |= 0x0008;
                o
            },
            |o| o.unstored() && o.word(4) & 0x0008 != 0 && !o.skip_if_refs_empty(),
            &none,
            calc,
        ),
        v(
            "O33",
            "kS",
            Calculation,
            Number,
            [0, P, 0x0008, 0, 0, 0, 0],
            || {
                let mut o = Options::PLAIN;
                o.0[3] |= 0x0008;
                o
            },
            |o| !o.unstored() && o.word(4) == 0x0008,
            &none,
            calc,
        ),
        v(
            "O34a",
            "cDef",
            Calculation,
            Text,
            [0, 0x0003, 0xA000, 0, 0, 0, 0],
            || {
                Options::PLAIN
                    .with_index_lang(IndexLang::Known(Lang::Default))
                    .with_value_index(true)
                    .with_word_index(true)
            },
            |o| o.index_lang() == IndexLang::Known(Lang::Default) && o.indexed(),
            &none,
            calc,
        ),
        v(
            "O34b",
            "cDe",
            Calculation,
            Text,
            [0, 0x0019, 0xA000, 0, 0, 0, 0],
            || {
                Options::PLAIN
                    .with_index_lang(IndexLang::Known(Lang::German))
                    .with_value_index(true)
                    .with_word_index(true)
            },
            |o| o.index_lang() == IndexLang::Known(Lang::German),
            &none,
            calc,
        ),
        v(
            "O34c",
            "cSv",
            Calculation,
            Text,
            [0, 0x0029, 0xA000, 0, 0, 0, 0],
            || {
                Options::PLAIN
                    .with_index_lang(IndexLang::Known(Lang::Swedish))
                    .with_value_index(true)
                    .with_word_index(true)
            },
            |o| o.index_lang() == IndexLang::Known(Lang::Swedish),
            &none,
            calc,
        ),
    ];
    out[25].reps = 3;
    out
}

/// The opaque formula subtree of an auto-enter calculation / calculation
/// field (CAL-42: synthetic bytes, only the occurrence key is §2.2's).
fn formula() -> BTreeMap<ItemKey, Vec<u8>> {
    [
        (vec![vec![0x04]], hex("03D00001")),
        (vec![vec![0x05]], hex("0102")),
    ]
    .into_iter()
    .map(|(k, v)| (ItemKey::value(k), v))
    .collect()
}

fn entry(c: &FieldCatalog, name: &str) -> Field {
    match c.named(name) {
        Some(f) => f.clone(),
        None => panic!("no field {name}"),
    }
}

#[test]
fn sch03_vectors() {
    let mut t = Tally::default();
    let (mut f, tid) = table();
    let vs = vectors();
    for v in &vs {
        let expect = words(v.expect);
        let mut def = [0u8; 26];
        def[0] = v.kind as u8;
        def[1] = v.ty as u8;
        def[2..24].copy_from_slice(&expect.bytes());
        def[24..].copy_from_slice(&v.reps.to_be_bytes());
        let d = match Definition::parse(&def) {
            Some(d) => d,
            None => panic!("26 bytes"),
        };
        t.check(
            &format!("{} decode", v.id),
            (v.decode)(&d.options()) && d.repetitions() == v.reps,
            || format!("{:04X?}", d.options().0),
        );
        let built = (v.build)();
        t.check(
            &format!("{} build", v.id),
            built.bytes() == expect.bytes(),
            || format!("{:04X?} != {:04X?}", built.0, expect.0),
        );
        let spec = NewField {
            kind: v.kind,
            data_type: v.ty,
            repetitions: v.reps,
            options: built,
            side: v.side.clone(),
            comment: None,
            formula: if v.kind == Kind::Calculation || built.auto_calc() {
                formula()
            } else {
                BTreeMap::new()
            },
        };
        let (id, _) = ok(create_field(
            &mut f,
            tid,
            v.name,
            &spec,
            WHO,
            Layout::default(),
        ));
        let c = ok(read_fields(&f, tid));
        let fl = &c.fields[&id];
        let back = fl.definition.map(|d| d.0);
        t.check(&format!("{} written", v.id), back == Some(def), || {
            format!("{back:02X?}")
        });
        t.check(&format!("{} side keys", v.id), fl.side == v.side, || {
            format!("{:?}", fl.side)
        });
        t.check(&format!("{} lists", v.id), lists(fl) == v.lists, || {
            format!("{:?}", fl.lists)
        });
        if v.id >= "O25" && v.id <= "O31" {
            // `26` (🔸 opaque) survives an options change.
            let at = ItemKey::value(p(&format!("8001/03/05/{id:02X}/26")));
            ok(put(&mut f, at, hex("00000000"), Layout::default()));
            ok(set_options(
                &mut f,
                tid,
                id,
                built,
                &v.side,
                WHO,
                Layout::default(),
            ));
            let after = entry(&ok(read_fields(&f, tid)), v.name);
            t.check(
                &format!("{} key 26 kept", v.id),
                after.key26 == Some(hex("00000000")) && after.definition.map(|d| d.0) == Some(def),
                || format!("{after:?}"),
            );
        }
    }
    t.check("clean", clean(&f).is_ok(), || format!("{:?}", clean(&f)));

    // §2.5: the 5 default fields.
    let c = ok(read_fields(&f, tid));
    let defaults: [(u32, [u16; 5], [Option<u8>; 3]); 5] = [
        (
            1,
            [0x0000, 0x0002, 0x8000, 0x0188, 0x001C],
            [Some(1), None, None],
        ),
        (
            2,
            [0x0002, 0x0018, 0x0000, 0x0101, 0x200C],
            [Some(1), None, None],
        ),
        (
            3,
            [0x0004, 0x0018, 0x0000, 0x0101, 0x000C],
            [Some(1), None, None],
        ),
        (
            4,
            [0x0007, 0x0018, 0x0000, 0x0101, 0x200C],
            [Some(1), None, Some(1)],
        ),
        (
            5,
            [0x0009, 0x0018, 0x0000, 0x0101, 0x000C],
            [Some(1), None, Some(1)],
        ),
    ];
    for (id, w, l) in defaults {
        let fl = &c.fields[&id];
        let o = fl.options();
        let got = [o.word(1), o.word(3), o.word(4), o.word(5), o.word(7)];
        t.check(
            &format!("D{id} words"),
            got == w && default_options(id) == o,
            || format!("{got:04X?}"),
        );
        t.check(
            &format!("D{id} lists"),
            lists(fl) == l && fl.side.next_serial.as_deref() == Some("1"),
            || format!("{:?} {:?}", fl.lists, fl.side),
        );
        t.check(
            &format!("D{id} formula absent (CAL-42)"),
            fl.formula.is_empty(),
            || format!("{:?}", fl.formula),
        );
    }
    let o1 = c.fields[&1].options();
    t.check(
        "D1 meaning",
        o1.auto_calc()
            && o1.calc_replaces()
            && o1.prohibit_modification()
            && o1.index_lang() == IndexLang::Known(Lang::Unicode)
            && o1.not_empty()
            && o1.unique(),
        || format!("{o1:?}"),
    );
    t.check(
        "D1 FieldType",
        c.fields[&1]
            .definition
            .and_then(|d| d.field_type())
            .as_deref()
            == Some("Standard Text Indexed 1"),
        String::new,
    );
    t.check(
        "D2 FieldType",
        c.fields[&2]
            .definition
            .and_then(|d| d.field_type())
            .as_deref()
            == Some("Standard Timestamp Unindexed 1"),
        String::new,
    );
    t.check(
        "lists node marker",
        items(&f).contains_key(&ItemKey::marker(p("8001/03/01/0E/FFF0/01"))),
        String::new,
    );
    t.check(
        "W12 = SCH-02 repetitions",
        vs[25].reps == 3 && entry(&c, "sRep3").definition.map(|d| d.repetitions()) == Some(3),
        String::new,
    );
    t.check(
        "FF02 raw",
        val(&f, "8001/03/01/0E/FFF0/04/FF02") == Some(vec![1]),
        String::new,
    );

    // Options changes keep the lists in step.
    let id = entry(&c, "vNE").id;
    ok(set_options(
        &mut f,
        tid,
        id,
        auto(AutoValue::ModificationTimestamp),
        &SideKeys::default(),
        WHO,
        Layout::default(),
    ));
    let fl = entry(&ok(read_fields(&f, tid)), "vNE");
    t.check(
        "set_options lists on",
        lists(&fl) == [Some(1), None, Some(1)] && fl.side.next_serial.as_deref() == Some("1"),
        || format!("{fl:?}"),
    );
    ok(set_options(
        &mut f,
        tid,
        id,
        Options::PLAIN,
        &SideKeys::default(),
        WHO,
        Layout::default(),
    ));
    let fl = entry(&ok(read_fields(&f, tid)), "vNE");
    t.check(
        "set_options lists off",
        fl.lists.is_empty()
            && fl.side == SideKeys::default()
            && !items(&f)
                .contains_key(&ItemKey::marker(p(&format!("8001/03/01/0E/FFF0/{id:02X}")))),
        || format!("{fl:?}"),
    );

    // FieldInfo from the catalog.
    let info = ok(FieldInfo::from_catalog(&f, tid));
    let g = entry(&c, "sGlob").id as u16;
    t.check(
        "FieldInfo globals",
        info.globals.iter().copied().collect::<Vec<_>>() == vec![g],
        || format!("{info:?}"),
    );
    let want: BTreeMap<u16, Lang> = [
        (1, Lang::Unicode),
        (entry(&c, "vUn").id as u16, Lang::French),
        (entry(&c, "vEx").id as u16, Lang::French),
        (entry(&c, "sIdxMin").id as u16, Lang::French),
        (entry(&c, "sIdxAll").id as u16, Lang::French),
        (entry(&c, "cDef").id as u16, Lang::Default),
        (entry(&c, "cDe").id as u16, Lang::German),
        (entry(&c, "cSv").id as u16, Lang::Swedish),
    ]
    .into_iter()
    .collect();
    t.check("FieldInfo langs", info.langs == want, || {
        format!("{:?}", info.langs)
    });
    let mut r = Record::default();
    r.fields.entry(g).or_default().insert(1, "x".into());
    let e = create_record_with(&mut f, tid, &r, WriteWith::default(), Layout::default());
    t.check(
        "global refused from W4",
        e == Err(RecordError::GlobalValue(g)),
        || format!("{e:?}"),
    );
    t.check(
        "unknown language",
        IndexLang::from_code(0x0042) == IndexLang::Other(0x42)
            && IndexLang::Other(0x42).code() == 0x42,
        String::new,
    );

    // Auto-enter at creation and commit.
    let how = WriteWith {
        info: None,
        auto: Some(&CTX),
        drop_weighted: false,
    };
    let field = |n: &str| entry(&c, n).id as u16;
    let mut r = Record::default();
    r.fields
        .entry(field("aCrA"))
        .or_default()
        .insert(1, "typed".into());
    r.fields
        .entry(field("aProh"))
        .or_default()
        .insert(1, "typed".into());
    let rid = ok(create_record_with(&mut f, tid, &r, how, Layout::default()));
    let got = ok(read_record(&f, &record_path(tid, rid).unwrap_or_default()));
    let at = |n: &str| got.fields.get(&field(n)).and_then(|r| r.get(&1)).cloned();
    let checks: [(&str, Option<&str>); 16] = [
        ("aCrD", Some(CTX.date)),
        ("aCrH", Some(CTX.time)),
        ("aCrTS", Some(CTX.timestamp)),
        ("aCrN", Some(CTX.user)),
        ("aCrA", Some("typed")),
        ("aMoD", Some(CTX.date)),
        ("aMoTS", Some(CTX.timestamp)),
        ("aMoA", Some(CTX.account)),
        ("aSer", Some("5")),
        ("aSerC", Some("A7")),
        ("aPrev", None),
        ("aData", Some("XYZ")),
        ("aProh", Some(CTX.date)),
        ("aCalc", None),
        ("Horodatage de création", Some(CTX.timestamp)),
        ("Modifié par", Some(CTX.account)),
    ];
    for (n, want) in checks {
        t.check(
            &format!("auto create {n}"),
            at(n).as_deref() == want,
            || format!("{:?}", at(n)),
        );
    }
    let c2 = ok(read_fields(&f, tid));
    t.check(
        "serials advanced",
        entry(&c2, "aSer").side.next_serial.as_deref() == Some("7")
            && entry(&c2, "aSerC").side.next_serial.as_deref() == Some("A8"),
        || format!("{:?}", entry(&c2, "aSer").side),
    );
    let later = AutoContext {
        account: "Admin2",
        timestamp: "30/11/2026 08:00:00",
        ..CTX
    };
    let how2 = WriteWith {
        info: None,
        auto: Some(&later),
        drop_weighted: false,
    };
    ok(update_record_with(
        &mut f,
        tid,
        rid,
        &got,
        how2,
        Layout::default(),
    ));
    let got2 = ok(read_record(&f, &record_path(tid, rid).unwrap_or_default()));
    let at2 = |n: &str| got2.fields.get(&field(n)).and_then(|r| r.get(&1)).cloned();
    t.check(
        "commit: modification values",
        at2("aMoTS").as_deref() == Some(later.timestamp)
            && at2("Modifié par").as_deref() == Some("Admin2"),
        || format!("{:?}", at2("aMoTS")),
    );
    t.check(
        "commit: creation values kept",
        at2("aCrTS").as_deref() == Some(CTX.timestamp)
            && at2("Créé par").as_deref() == Some("Admin")
            && at2("aSer").as_deref() == Some("5")
            && at2("aSerC").as_deref() == Some("A7"),
        || format!("{got2:?}"),
    );
    t.check("clean after records", clean(&f).is_ok(), || {
        format!("{:?}", clean(&f))
    });

    t.check(
        "next_serial",
        next_serial("A7", 1) == "A8"
            && next_serial("A09", 1) == "A10"
            && next_serial("99", 2) == "101"
            && next_serial("5", 2) == "7"
            && next_serial("X", 1) == "X1"
            && next_serial("1", 0) == "2",
        String::new,
    );
    t.check(
        "W1 6 / 8 presumed",
        AutoValue::from_code(6).is_some_and(|v| v.presumed())
            && AutoValue::from_code(8).is_some_and(|v| v.presumed())
            && AutoValue::from_code(10).is_none(),
        String::new,
    );
    t.report("SCH-03");
}

/// Each builder with the word and bits it may change.
type Op = (
    fn(Options, bool) -> Options,
    fn(&Options) -> bool,
    usize,
    u16,
);

fn ops() -> Vec<Op> {
    vec![
        (Options::with_global, Options::global, 4, 0x0001),
        (Options::with_unstored, Options::unstored, 4, 0x0002),
        (Options::with_value_index, Options::value_index, 4, 0x8000),
        (Options::with_word_index, Options::word_index, 4, 0x2000),
        (
            Options::with_auto_index_off,
            Options::auto_index_off,
            4,
            0x4000,
        ),
        (
            Options::with_auto_value_on,
            Options::auto_value_on,
            5,
            0x0001,
        ),
        (
            Options::with_serial_on_create,
            Options::serial_on_create,
            5,
            0x0002,
        ),
        (
            Options::with_serial_on_commit,
            Options::serial_on_commit,
            5,
            0x0200,
        ),
        (Options::with_auto_data, Options::auto_data, 5, 0x0004),
        (Options::with_auto_calc, Options::auto_calc, 5, 0x0008),
        (
            Options::with_calc_replaces,
            Options::calc_replaces,
            5,
            0x0080,
        ),
        (Options::with_last_visited, Options::last_visited, 5, 0x0010),
        (
            Options::with_prohibit_modification,
            Options::prohibit_modification,
            5,
            0x0100,
        ),
        (
            Options::with_skip_if_refs_empty,
            Options::skip_if_refs_empty,
            5,
            0x0020,
        ),
        (Options::with_not_empty, Options::not_empty, 7, 0x0008),
        (Options::with_unique, Options::unique, 7, 0x0010),
        (Options::with_existing, Options::existing, 7, 0x0020),
        (Options::with_in_range, Options::in_range, 7, 0x0040),
        (Options::with_max_chars, Options::max_chars, 7, 0x0200),
        (Options::with_numeric_only, Options::numeric_only, 7, 0x1000),
        (
            Options::with_four_digit_year,
            Options::four_digit_year,
            7,
            0x2000,
        ),
        (
            Options::with_validate_always,
            Options::validate_always,
            7,
            0x0400,
        ),
        (Options::with_no_override, Options::no_override, 7, 0x0004),
    ]
}

#[test]
fn options_property() {
    let mut rng = Rng(0x5C40_3A11_9E37_79B9);
    let ops = ops();
    for _ in 0..20_000 {
        let o = Options(std::array::from_fn(|_| rng.next() as u16));
        let b = o.bytes();
        assert_eq!(Options::from_bytes(&b), o);
        let mut def = [0u8; 26];
        def[..2].copy_from_slice(&[1, 1]);
        def[24..].copy_from_slice(&[0, 1]);
        let d = match Definition::parse(&def) {
            Some(d) => d.with_options(o),
            None => panic!("26 bytes"),
        };
        assert_eq!(d.options(), o);
        assert_eq!((d.0[0], d.0[1], d.repetitions()), (1, 1, 1));
        let (set, get, w, mask) = ops[rng.below(ops.len())];
        let on = rng.next() & 1 == 1;
        let n = set(o, on);
        assert_eq!(get(&n), on);
        for i in 1..=11 {
            let changed = n.word(i) ^ o.word(i);
            let allowed = match i {
                _ if i == w => mask,
                // An auto-enter option turned on gives a zero W9 its 1.
                9 if w == 5 && on && o.word(9) == 0 && mask & fmstore::options::AUTO_ANY != 0 => 1,
                _ => 0,
            };
            assert_eq!(changed & !allowed, 0, "op W{w} {mask:04X}: W{i} changed");
        }
        // Typed words round-trip.
        let l = IndexLang::from_code(o.word(3));
        assert_eq!(o.with_index_lang(l), o);
        let v = AutoValue::from_code(o.word(1));
        if let (Some(v), true) = (v, o.auto_value_on()) {
            assert_eq!(o.with_auto_value(Some(v)), o);
        }
        assert_eq!(o.with_serial_increment(o.serial_increment()), o);
        assert_eq!(o.with_max_length(o.max_length()), o);
    }
}

/// Random option sets through a file: lossless, the lists match.
#[test]
fn options_file_property() {
    let mut rng = Rng(0x0BAD_5EED_1234_5678);
    let (mut f, tid) = table();
    for i in 0..30 {
        let o = Options(std::array::from_fn(|_| rng.next() as u16)).with_global(false);
        let kind = [Kind::Standard, Kind::Calculation, Kind::Summary][rng.below(3)];
        let spec = NewField {
            kind,
            options: o,
            ..NewField::standard(DataType::Text)
        };
        let (id, _) = ok(create_field(
            &mut f,
            tid,
            &format!("r{i}"),
            &spec,
            WHO,
            Layout::default(),
        ));
        let o2 = Options(std::array::from_fn(|_| rng.next() as u16));
        if rng.below(2) == 0 {
            ok(set_options(
                &mut f,
                tid,
                id,
                o2,
                &SideKeys::default(),
                WHO,
                Layout::default(),
            ));
        }
        let fl = ok(read_fields(&f, tid)).fields[&id].clone();
        let want = if fl.options() == o { o } else { o2 };
        assert_eq!(fl.options(), want);
        let l = lists(&fl);
        match kind {
            Kind::Standard => {
                assert_eq!(l[0], want.at_create().then_some(1), "{want:04X?}");
                assert_eq!(l[2], want.at_commit().then_some(1));
                assert_eq!(fl.side.next_serial.is_some(), want.has_auto_enter());
            }
            Kind::Calculation => assert_eq!(l, [Some(0), Some(0), None]),
            Kind::Summary => assert!(fl.lists.is_empty()),
        }
    }
    assert!(clean(&f).is_ok());
}

/// Serial numbers over random creates and commits.
#[test]
fn serial_property() {
    let mut rng = Rng(0x00C0_FFEE_D00D_F00D);
    let (mut f, tid) = table();
    let start: u32 = rng.below(1000) as u32;
    let (inc_a, inc_b) = (1 + rng.below(4) as u16, 1 + rng.below(4) as u16);
    let mk = |o: Options, next: String| NewField {
        options: o,
        side: SideKeys {
            next_serial: Some(next),
            ..SideKeys::default()
        },
        ..NewField::standard(DataType::Text)
    };
    let a_spec = mk(
        Options::PLAIN
            .with_serial_on_create(true)
            .with_serial_increment(inc_a),
        format!("S{start}"),
    );
    let b_spec = mk(
        Options::PLAIN
            .with_serial_on_commit(true)
            .with_serial_increment(inc_b),
        start.to_string(),
    );
    let a = ok(create_field(
        &mut f,
        tid,
        "sa",
        &a_spec,
        WHO,
        Layout::default(),
    ))
    .0 as u16;
    let b = ok(create_field(
        &mut f,
        tid,
        "sb",
        &b_spec,
        WHO,
        Layout::default(),
    ))
    .0 as u16;
    let how = WriteWith {
        info: None,
        auto: Some(&CTX),
        drop_weighted: false,
    };
    let (mut na, mut nb) = (start, start);
    let mut model: BTreeMap<u32, (String, String)> = BTreeMap::new();
    for _ in 0..25 {
        if model.is_empty() || rng.below(2) == 0 {
            let id = ok(create_record_with(
                &mut f,
                tid,
                &Record::default(),
                how,
                Layout::default(),
            ));
            model.insert(id, (format!("S{na}"), nb.to_string()));
            na += u32::from(inc_a);
            nb += u32::from(inc_b);
        } else {
            let id = *model.keys().nth(rng.below(model.len())).unwrap_or(&1);
            let path = record_path(tid, id).unwrap_or_default();
            let mut r = ok(read_record(&f, &path));
            if rng.below(3) == 0 {
                // Cleared: the commit gives a new serial on commit.
                r.fields.remove(&b);
                if let Some(m) = model.get_mut(&id) {
                    m.1 = nb.to_string();
                }
                nb += u32::from(inc_b);
            }
            ok(update_record_with(
                &mut f,
                tid,
                id,
                &r,
                how,
                Layout::default(),
            ));
        }
        let c = ok(read_fields(&f, tid));
        assert_eq!(
            c.fields[&u32::from(a)].side.next_serial,
            Some(format!("S{na}"))
        );
        assert_eq!(
            c.fields[&u32::from(b)].side.next_serial,
            Some(nb.to_string())
        );
    }
    for (id, (sa, sb)) in &model {
        let r = ok(read_record(&f, &record_path(tid, *id).unwrap_or_default()));
        assert_eq!(r.fields[&a][&1], *sa, "record {id}");
        assert_eq!(r.fields[&b][&1], *sb, "record {id}");
    }
    assert!(clean(&f).is_ok());
}
