//! SCH-02 v1.0 vectors (§2.1–§2.6, §3) and the field create / rename /
//! retype / delete property test. Synthetic buffers only; names "user1ab"
//! / "Admin". Run with `--nocapture` for the summary.
#![allow(clippy::panic)]

mod common;

use std::collections::{BTreeMap, BTreeSet};

use common::{Rng, Tally};
use fmstore::fields::{
    DEFAULT_FIELDS, DataType, Definition, FieldCatalog, FieldError, Kind, NewField, create_field,
    delete_field, read_fields, rename_field, set_type, type_key,
};
use fmstore::header::Header;
use fmstore::pages::check_links;
use fmstore::record::{Record, read_record, write_record};
use fmstore::stream::{FullKey, Key};
use fmstore::tables::{Author, NameError, check_name, collation_key, create_table};
use fmstore::text::decode_text;
use fmstore::tree::{ItemKey, build_items, scan_items};
use fmstore::update::{Layout, check_layout};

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

fn hex(s: &str) -> Vec<u8> {
    s.split_whitespace()
        .flat_map(|w| {
            (0..w.len())
                .step_by(2)
                .map(move |i| ok(u8::from_str_radix(&w[i..i + 2], 16)))
        })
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

fn text(f: &[u8], s: &str) -> Option<String> {
    val(f, s).and_then(|v| decode_text(&v).ok())
}

fn under(f: &[u8], s: &str) -> usize {
    let pre = p(s);
    items(f).keys().filter(|k| k.full.starts_with(&pre)).count()
}

fn empty() -> Vec<u8> {
    ok(build_items(Header::new(0x1000), &[], Layout::default()))
}

fn clean(f: &[u8]) -> Result<(), String> {
    Header::open(f).map_err(|e| format!("open: {e:?}"))?;
    check_links(f).map_err(|e| format!("links: {e:?}"))?;
    match check_layout(f) {
        Ok(v) if v.is_empty() => Ok(()),
        r => Err(format!("layout: {r:?}")),
    }
}

fn ck(s: &str) -> Key {
    collation_key(s).0
}

fn def_of(c: &FieldCatalog, id: u32) -> Definition {
    match c.fields.get(&id).and_then(|f| f.definition) {
        Some(d) => d,
        None => panic!("no definition for {id}"),
    }
}

/// The catalog is consistent: count, and the three indexes match the
/// entries; order positions are 1..=n.
fn consistent(c: &FieldCatalog) -> Result<(), String> {
    let n = c.fields.len();
    if c.count as usize != n {
        return Err(format!("count {} != {n}", c.count));
    }
    let names: BTreeMap<Key, u32> = c.fields.values().map(|f| (ck(&f.name), f.id)).collect();
    if c.names != names {
        return Err(format!("names {:02X?}", c.names));
    }
    let types: BTreeMap<Key, u32> = c
        .fields
        .values()
        .map(|f| {
            let d = f.definition.map_or([0; 26], |d| d.0);
            (type_key(d[0], d[1], &f.name), f.id)
        })
        .collect();
    if c.types != types {
        return Err(format!("types {:02X?}", c.types));
    }
    let pos: Vec<u32> = c.order.keys().copied().collect();
    let ids: BTreeSet<u32> = c.order.values().copied().collect();
    if pos != (1..=n as u32).collect::<Vec<_>>() || ids != c.fields.keys().copied().collect() {
        return Err(format!("order {:?}", c.order));
    }
    Ok(())
}

fn calc(ty: DataType, reps: u16) -> NewField {
    let mut f = NewField::standard(ty);
    f.kind = Kind::Calculation;
    f.repetitions = reps;
    // Opaque formula subtree: `04` = occurrence D00001, `05` / `06` forms.
    f.formula
        .insert(ItemKey::value(vec![vec![0x04]]), hex("03D00001"));
    f.formula
        .insert(ItemKey::value(vec![vec![0x05]]), hex("0102"));
    f.formula
        .insert(ItemKey::value(vec![vec![0x06]]), hex("0304"));
    f
}

fn rec(fields: &[(u16, u16, &str)], fc: Option<u8>) -> Record {
    let mut r = Record::default();
    for &(f, rep, t) in fields {
        r.fields.entry(f).or_default().insert(rep, t.to_string());
    }
    if let Some(c) = fc {
        r.other.insert(vec![vec![0xFC]], vec![1, c]);
    }
    r
}

#[test]
fn sch02_vectors() {
    let mut t = Tally::default();
    let lay = Layout::default();
    let mut f = empty();
    let tid = ok(create_table(&mut f, "enc_types", WHO, lay)).id;
    t.check("table 129", tid == 129, || format!("{tid}"));

    // §2.6 default fields.
    let c = ok(read_fields(&f, tid));
    for (id, name, ty, comment, da) in DEFAULT_FIELDS {
        let fl = &c.fields[&id];
        t.check(
            &format!("default {id}"),
            fl.name == name
                && fl.comment.as_deref() == Some(comment)
                && fl.definition.map(|d| (d.0[0], d.0[1], d.repetitions()))
                    == Some((1, ty as u8, 1))
                && fl
                    .da
                    .as_deref()
                    .and_then(|d| decode_text(d).ok())
                    .as_deref()
                    == Some(da)
                && fl.uid.as_ref().is_some_and(|u| u.len() == 16)
                && fl.fb.is_none()
                && fl.meta.count == Some(1),
            || format!("{fl:?}"),
        );
    }
    t.check(
        "default DA",
        text(&f, "8001/03/05/01/DA").as_deref() == Some("#^FMI* #_FMI_0 ")
            && text(&f, "8001/03/05/02/DA").as_deref() == Some("#_FMI_0 "),
        || format!("{:?}", text(&f, "8001/03/05/01/DA")),
    );
    t.check(
        "G03 Clé primaire",
        def_of(&c, 1).field_type(true).as_deref() == Some("Standard Text Indexed 1"),
        || format!("{:?}", def_of(&c, 1).field_type(true)),
    );
    t.check(
        "default Timestamp",
        def_of(&c, 2).field_type(false).as_deref() == Some("Standard Timestamp Unindexed 1"),
        || format!("{:?}", def_of(&c, 2).field_type(false)),
    );
    t.check(
        "default header",
        c.last_id == Some(5)
            && val(&f, "8001/03/01/00") == Some(hex("0105"))
            && val(&f, "8001/03/01/04") == Some(hex("00000005"))
            && consistent(&c).is_ok(),
        || format!("{:?} {:?}", c.last_id, consistent(&c)),
    );

    // §2.3 / §3.1: the fields of sch_f1 (and F1's four), ids 6–14.
    let specs: Vec<(&str, NewField, &str, &str)> = vec![
        (
            "fT",
            NewField::standard(DataType::Text),
            "0101",
            "Standard Text Unindexed 1",
        ),
        (
            "fN",
            NewField::standard(DataType::Number),
            "0102",
            "Standard Number Unindexed 1",
        ),
        (
            "fD",
            NewField::standard(DataType::Date),
            "0103",
            "Standard Date Unindexed 1",
        ),
        (
            "fH",
            NewField::standard(DataType::Time),
            "0104",
            "Standard Time Unindexed 1",
        ),
        (
            "fTS",
            NewField::standard(DataType::Timestamp),
            "0105",
            "Standard Timestamp Unindexed 1",
        ),
        (
            "fC",
            NewField::standard(DataType::Container),
            "0106",
            "Standard Container Unindexed 1",
        ),
        (
            "fS",
            NewField {
                kind: Kind::Summary,
                ..NewField::standard(DataType::Number)
            },
            "0302",
            "Summary Number Unindexed 1",
        ),
        (
            "cC",
            calc(DataType::Container, 1),
            "0206",
            "StoredCalc Container Unindexed 1",
        ),
        (
            "cR2",
            calc(DataType::Text, 2),
            "0201",
            "StoredCalc Text Unindexed 2",
        ),
    ];
    for (i, (name, spec, _, _)) in specs.iter().enumerate() {
        let (id, n) = ok(create_field(&mut f, tid, name, spec, WHO, lay));
        t.check(
            &format!("id {name}"),
            id == 6 + i as u32 && n.name == *name,
            || format!("{id} {n:?}"),
        );
    }
    let c = ok(read_fields(&f, tid));
    for (i, (name, _, d01, ft)) in specs.iter().enumerate() {
        let id = 6 + i as u32;
        let d = def_of(&c, id);
        t.check(
            &format!("def {name}"),
            d.0[..2] == hex(d01)[..] && d.field_type(false).as_deref() == Some(*ft),
            || format!("{:02X?} {:?}", d.0, d.field_type(false)),
        );
    }
    t.check(
        "plain options",
        def_of(&c, 6).0[2..8] == hex("000000000018")[..],
        || format!("{:02X?}", def_of(&c, 6).0),
    );
    t.check(
        "F1 entries 0B-0E",
        val(&f, "8001/03/05/0B/02").map(|v| v[..2].to_vec()) == Some(hex("0106"))
            && val(&f, "8001/03/05/0C/02").map(|v| v[..2].to_vec()) == Some(hex("0302"))
            && val(&f, "8001/03/05/0D/02").map(|v| v[..2].to_vec()) == Some(hex("0206"))
            && val(&f, "8001/03/05/0E/02").map(|v| [&v[..2], &v[24..]].concat())
                == Some(hex("0201 0002")),
        || format!("{:02X?}", val(&f, "8001/03/05/0E/02")),
    );
    t.check(
        "F1 formula subnodes",
        val(&f, "8001/03/05/0D/05/04") == Some(hex("03D00001"))
            && val(&f, "8001/03/05/0E/05/06") == Some(hex("0304"))
            && items(&f).contains_key(&ItemKey::marker(p("8001/03/05/0D/05")))
            && under(&f, "8001/03/05/06/05") == 0
            && c.fields[&13].formula.len() == 4,
        || format!("{:?}", c.fields[&13].formula),
    );
    t.check(
        "FB on calc",
        c.fields[&13].fb == Some(hex("0101")) && c.fields[&6].fb.is_none(),
        || format!("{:?}", c.fields[&13].fb),
    );
    let ids: Vec<u32> = c.list().iter().map(|f| f.id).skip(5).collect();
    let names: Vec<&str> = c.list().iter().map(|f| f.name.as_str()).skip(5).collect();
    t.check(
        "G01/G02 (catalog order)",
        ids == (6..=14).collect::<Vec<_>>() && names.join("¶") == "fT¶fN¶fD¶fH¶fTS¶fC¶fS¶cC¶cR2",
        || format!("{ids:?} {names:?}"),
    );
    t.skip(
        "G01/G02 list the fields placed on a layout (LAY); the catalog order is checked instead",
    );
    t.check(
        "§2.2 header",
        val(&f, "8001/03/01/00") == Some(hex("010E"))
            && val(&f, "8001/03/01/04") == Some(hex("0000000E"))
            && val(&f, &format!("8001/03/01/06/0104{}", hexs(&ck("fT")))) == Some(hex("0106"))
            && val(&f, &format!("8001/03/01/01/{}", hexs(&ck("fT")))) == Some(hex("0106"))
            && consistent(&c).is_ok(),
        || format!("{:?}", consistent(&c)),
    );
    t.check(
        "§2.4 key fT",
        ck("fT") == hex("12A3 1433 000000") && collation_key("fText").1,
        || format!("{:02X?}", ck("fT")),
    );

    // Records 1–13; values of fT (6), fN (7), fH (9) in records 1–5.
    for r in 1..=13u8 {
        let vals: Vec<(u16, u16, &str)> = if r <= 5 {
            vec![
                (6, 1, "abc"),
                (7, 1, "12"),
                (9, 1, "13:45:30,5"),
                (14, 2, "x"),
            ]
        } else {
            vec![]
        };
        // Odd records 1–5 have no `FC` (absent counts as 0).
        let fc = (r % 2 == 0 || r > 5).then_some(r);
        let path = vec![hex("8001"), vec![0x05], vec![r]];
        ok(write_record(&mut f, &path, &rec(&vals, fc), lay));
    }
    let records = |f: &[u8]| -> Vec<Record> {
        (1..=13u8)
            .map(|r| ok(read_record(f, &[hex("8001"), vec![0x05], vec![r]])))
            .collect()
    };
    let recs0 = records(&f);

    // F2 rename fT → fText.
    let before = items(&f);
    ok(rename_field(&mut f, tid, 6, "fText", WHO, lay));
    let after = items(&f);
    let changed: BTreeSet<FullKey> = before
        .iter()
        .filter(|(k, v)| after.get(*k) != Some(v))
        .map(|(k, _)| k.full.clone())
        .chain(
            after
                .keys()
                .filter(|k| !before.contains_key(*k))
                .map(|k| k.full.clone()),
        )
        .collect();
    let c = ok(read_fields(&f, tid));
    t.check(
        "F2 rename",
        text(&f, "8001/03/05/06/10").as_deref() == Some("fText")
            && val(&f, "8001/03/05/06/FC") == Some(hex("0102"))
            && val(&f, "8001/03/01/01/12A3143312 6B14971433000000") == Some(hex("0106"))
            && val(&f, "8001/03/01/01/12A31433000000").is_none()
            && val(&f, &format!("8001/03/01/06/0104{}", hexs(&ck("fText")))) == Some(hex("0106"))
            && val(&f, &format!("8001/03/01/06/0104{}", hexs(&ck("fT")))).is_none()
            && records(&f) == recs0
            && consistent(&c).is_ok()
            && changed.iter().all(|k| k.starts_with(&p("8001/03"))),
        || format!("{changed:02X?}"),
    );

    // F3 fN Nombre → Texte.
    ok(set_type(&mut f, tid, 7, DataType::Text, lay));
    let c = ok(read_fields(&f, tid));
    t.check(
        "F3 retype",
        def_of(&c, 7).0[..2] == hex("0101")[..]
            && val(&f, "8001/03/05/07/FB") == Some(hex("0101"))
            && val(&f, &format!("8001/03/01/06/0104{}", hexs(&ck("fN")))) == Some(hex("0107"))
            && val(&f, &format!("8001/03/01/06/0108{}", hexs(&ck("fN")))).is_none()
            && records(&f) == recs0
            && consistent(&c).is_ok(),
        || format!("{:?}", consistent(&c)),
    );
    // §4 🔸 refused changes.
    t.check(
        "retype refused",
        matches!(
            set_type(&mut f, tid, 11, DataType::Text, lay),
            Err(FieldError::Unsupported(_))
        ) && matches!(
            set_type(&mut f, tid, 6, DataType::Container, lay),
            Err(FieldError::Unsupported(_))
        ) && matches!(
            set_type(&mut f, tid, 12, DataType::Text, lay),
            Err(FieldError::Unsupported(_))
        ) && matches!(
            set_type(&mut f, tid, 13, DataType::Text, lay),
            Err(FieldError::Unsupported(_))
        ),
        String::new,
    );

    // F4 delete fH.
    let count0 = ok(read_fields(&f, tid)).count;
    ok(delete_field(&mut f, tid, 9, WHO, lay));
    let c = ok(read_fields(&f, tid));
    let recs1 = records(&f);
    let fc_ok = recs0.iter().zip(&recs1).all(|(a, b)| {
        let n = |r: &Record| r.other.get(&vec![vec![0xFC]]).map_or(0, |v| v[1]);
        n(b) == n(a) + 1
    });
    let vals_ok = recs0.iter().zip(&recs1).all(|(a, b)| {
        let mut a = a.fields.clone();
        a.remove(&9);
        a == b.fields
    });
    t.check(
        "F4 delete",
        under(&f, "8001/03/05/09") == 0
            && !c.names.values().any(|&i| i == 9)
            && !c.types.values().any(|&i| i == 9)
            && c.count == count0 - 1
            && c.last_id == Some(14)
            && consistent(&c).is_ok()
            && c.order.get(&9) == Some(&10)
            && fc_ok
            && vals_ok
            && recs0[0].fields.contains_key(&9),
        || format!("{:?} {:?}", consistent(&c), c.order),
    );
    // §2.1 ids never reused.
    let (id, _) = ok(create_field(
        &mut f,
        tid,
        "fH",
        &NewField::standard(DataType::Time),
        WHO,
        lay,
    ));
    t.check("id not reused", id == 15, || format!("{id}"));
    t.check("clean", clean(&f).is_ok(), || format!("{:?}", clean(&f)));

    // §3.3 names.
    let mut try_name = |n: &str| {
        create_field(
            &mut f,
            tid,
            n,
            &NewField::standard(DataType::Text),
            WHO,
            lay,
        )
    };
    for n in ["fT", "FT", "fn "] {
        // fT was renamed: create it again first.
        let r = try_name(n);
        let want_taken = n != "fT";
        let msg = r.as_ref().err().map(ToString::to_string);
        t.check(
            &format!("R01 {n:?}"),
            if want_taken {
                matches!(r, Err(FieldError::Taken(_)))
                    && msg.as_deref()
                        == Some(&format!(
                            "Le nom “{}” est déjà utilisé. Veuillez indiquer un nom unique.",
                            n.trim_end()
                        ))
            } else {
                r.is_ok()
            },
            || format!("{r:?}"),
        );
    }
    t.check(
        "R01 fT again",
        matches!(try_name("fT"), Err(FieldError::Taken(n)) if n == "fT"),
        String::new,
    );
    let r = try_name("");
    t.check(
        "R02 empty",
        r == Err(FieldError::Name(NameError::Empty))
            && r.as_ref().err().map(ToString::to_string).as_deref()
                == Some("Vous devez indiquer un nom ne comportant pas plus de 100 caractères pour cet élément."),
        || format!("{r:?}"),
    );
    t.check("R03 100 n", try_name(&"n".repeat(100)).is_ok(), String::new);
    let r = try_name(&"m".repeat(101));
    t.check(
        "R04 101 m",
        r == Err(FieldError::Name(NameError::TooLong))
            && r.as_ref().err().map(ToString::to_string).as_deref()
                == Some("La longueur du texte sélectionné est limitée à 100 caractère(s)."),
        || format!("{r:?}"),
    );
    t.check(
        "R05 trail",
        try_name("trail ").is_ok_and(|(_, n)| n.name == "trail"),
        String::new,
    );
    t.check(
        "R06 line break, tab",
        try_name("a\r\nb").is_ok_and(|(_, n)| n.name == "a")
            && try_name("t\tx").is_ok_and(|(_, n)| n.name == "t x"),
        String::new,
    );
    for n in ["a::b", "1abc", "AND", "a\"b"] {
        t.check(
            &format!("R07 {n}"),
            try_name(n).is_ok_and(|(_, n)| n.warning),
            String::new,
        );
    }
    for n in ["Abs", "a.b", "é日本", "a%b", "enc_types", "Get", "a b"] {
        t.check(
            &format!("R08 {n}"),
            try_name(n).is_ok_and(|(_, n)| !n.warning),
            String::new,
        );
    }
    t.check(
        "0 repetitions",
        create_field(
            &mut f,
            tid,
            "z",
            &NewField {
                repetitions: 0,
                ..NewField::standard(DataType::Text)
            },
            WHO,
            lay,
        ) == Err(FieldError::Repetitions),
        String::new,
    );
    t.check(
        "no table",
        matches!(try_field(&mut f, 130), Err(FieldError::NoTable(130))),
        String::new,
    );
    t.check(
        "r: 3 repetitions",
        Definition::new(Kind::Standard, DataType::Number, 3, [0; 22]).0[24..] == hex("0003")[..],
        String::new,
    );
    let c = ok(read_fields(&f, tid));
    t.check(
        "final consistent",
        consistent(&c).is_ok() && clean(&f).is_ok(),
        || format!("{:?} {:?}", consistent(&c), clean(&f)),
    );
    t.skip("§2.5 layout placement (04/05) belongs to LAY");
    t.skip("stored calculation results in records (STO-04 §2.2, CAL)");
    t.report("SCH-02");
}

fn try_field(f: &mut Vec<u8>, table: u32) -> Result<(u32, fmstore::tables::Name), FieldError> {
    create_field(
        f,
        table,
        "x",
        &NewField::standard(DataType::Text),
        WHO,
        Layout::default(),
    )
}

fn hexs(b: &[u8]) -> String {
    b.iter().map(|x| format!("{x:02X}")).collect()
}

#[test]
fn id_128_two_byte_key() {
    let mut f = empty();
    let tid = ok(create_table(&mut f, "t", WHO, Layout::default())).id;
    let mut last = 0;
    for i in 0..123 {
        last = ok(try_field_named(&mut f, tid, &format!("f{i}"))).0;
    }
    assert_eq!(last, 128);
    assert_eq!(val(&f, "8001/03/01/00"), Some(hex("028000")));
    assert!(text(&f, "8001/03/05/8000/10").is_some());
    let c = ok(read_fields(&f, tid));
    assert!(consistent(&c).is_ok());
}

fn try_field_named(
    f: &mut Vec<u8>,
    table: u32,
    name: &str,
) -> Result<(u32, fmstore::tables::Name), FieldError> {
    create_field(
        f,
        table,
        name,
        &NewField::standard(DataType::Text),
        WHO,
        Layout::default(),
    )
}

const ALPHABET: &[char] = &['a', 'B', 'c', 'e', 'f', 't', 'X', '2', '_', 'é'];

fn random_name(rng: &mut Rng) -> String {
    (0..1 + rng.below(4))
        .map(|_| ALPHABET[rng.below(ALPHABET.len())])
        .collect()
}

const TYPES: [DataType; 5] = [
    DataType::Text,
    DataType::Number,
    DataType::Date,
    DataType::Time,
    DataType::Timestamp,
];

#[test]
fn field_property() {
    let mut rng = Rng(0x5C02_0001);
    let lay = Layout {
        leaf: 300,
        index: 300,
    };
    let mut f = empty();
    let tables: Vec<u32> = ["T1", "T2"]
        .iter()
        .map(|n| ok(create_table(&mut f, n, WHO, lay)).id)
        .collect();
    // Model per table: id → (name, type); records r → (values, FC).
    type Fields = BTreeMap<u32, (String, DataType)>;
    type Recs = BTreeMap<u8, (BTreeMap<u16, BTreeMap<u16, String>>, u8)>;
    let mut fields: BTreeMap<u32, Fields> = BTreeMap::new();
    let mut recs: BTreeMap<u32, Recs> = BTreeMap::new();
    let mut ever: BTreeMap<u32, u32> = BTreeMap::new();
    for &t in &tables {
        let fm = fields.entry(t).or_default();
        for (id, name, ty, _, _) in DEFAULT_FIELDS {
            fm.insert(id, (name.to_string(), ty));
        }
        ever.insert(t, 5);
        recs.insert(t, BTreeMap::new());
    }
    let rpath = |t: u32, r: u8| -> Vec<Key> {
        vec![
            ok(fmstore::tables::key_number(t).ok_or("key")),
            vec![0x05],
            vec![r],
        ]
    };
    for step in 0..100 {
        let t = tables[rng.below(tables.len())];
        let fm = fields.get_mut(&t).unwrap_or_else(|| panic!("table"));
        let ids: Vec<u32> = fm.keys().copied().collect();
        let op = rng.below(6);
        if op <= 1 || ids.is_empty() {
            let n = random_name(&mut rng);
            let ty = TYPES[rng.below(TYPES.len())];
            let reps = 1 + rng.below(2) as u16;
            let want = check_name(&n, fm.values().map(|(s, _)| s.as_str()));
            let spec = NewField {
                repetitions: reps,
                ..NewField::standard(ty)
            };
            match create_field(&mut f, t, &n, &spec, WHO, lay) {
                Ok((id, name)) => {
                    assert_eq!(Ok(&name), want.as_ref(), "step {step}");
                    assert_eq!(id, ever[&t] + 1, "step {step}: id");
                    ever.insert(t, id);
                    fm.insert(id, (name.name, ty));
                }
                Err(e) => assert!(want.is_err(), "step {step}: {e:?}"),
            }
        } else if op == 2 {
            let id = ids[rng.below(ids.len())];
            let n = random_name(&mut rng);
            let want = check_name(
                &n,
                fm.iter()
                    .filter(|(i, _)| **i != id)
                    .map(|(_, (s, _))| s.as_str()),
            );
            match rename_field(&mut f, t, id, &n, WHO, lay) {
                Ok(name) => {
                    if let Some(e) = fm.get_mut(&id) {
                        e.0 = name.name;
                    }
                }
                Err(e) => assert!(want.is_err(), "step {step}: {e:?}"),
            }
        } else if op == 3 {
            let id = ids[rng.below(ids.len())];
            let ty = TYPES[rng.below(TYPES.len())];
            ok(set_type(&mut f, t, id, ty, lay));
            if let Some(e) = fm.get_mut(&id) {
                e.1 = ty;
            }
        } else if op == 4 {
            // Write a record with random values of existing fields.
            let r = 1 + rng.below(4) as u8;
            let rm = recs.get_mut(&t).unwrap_or_else(|| panic!("recs"));
            let mut vals: BTreeMap<u16, BTreeMap<u16, String>> = BTreeMap::new();
            for _ in 0..1 + rng.below(4) {
                let id = ids[rng.below(ids.len())] as u16;
                let rep = 1 + rng.below(2) as u16;
                vals.entry(id)
                    .or_default()
                    .insert(rep, format!("v{}", rng.below(1000)));
            }
            let fc = rng.below(5) as u8;
            let mut rec = Record {
                fields: vals.clone(),
                ..Record::default()
            };
            rec.other.insert(vec![vec![0xFC]], vec![1, fc]);
            ok(write_record(&mut f, &rpath(t, r), &rec, lay));
            rm.insert(r, (vals, fc));
        } else {
            let id = ids[rng.below(ids.len())];
            ok(delete_field(&mut f, t, id, WHO, lay));
            fm.remove(&id);
            for (vals, fc) in recs.get_mut(&t).into_iter().flat_map(|m| m.values_mut()) {
                vals.remove(&(id as u16));
                *fc += 1;
            }
        }
        if let Err(e) = clean(&f) {
            panic!("step {step}: {e}");
        }
        for &t in &tables {
            let c = ok(read_fields(&f, t));
            if let Err(e) = consistent(&c) {
                panic!("step {step} table {t}: {e}");
            }
            let got: Fields = c
                .fields
                .values()
                .map(|fl| {
                    let d = def_of(&c, fl.id);
                    (
                        fl.id,
                        (
                            fl.name.clone(),
                            d.data_type().unwrap_or(DataType::Container),
                        ),
                    )
                })
                .collect();
            assert_eq!(got, fields[&t], "step {step} table {t}");
            assert_eq!(c.last_id, Some(ever[&t]), "step {step} table {t}");
            for (&r, (vals, fc)) in &recs[&t] {
                let got = ok(read_record(&f, &rpath(t, r)));
                assert_eq!(&got.fields, vals, "step {step} table {t} record {r}");
                assert_eq!(
                    got.other.get(&vec![vec![0xFC]]),
                    Some(&vec![1, *fc]),
                    "step {step} table {t} record {r}"
                );
            }
        }
    }
    assert!(ever.values().all(|&n| n > 8), "too few creates: {ever:?}");
}
