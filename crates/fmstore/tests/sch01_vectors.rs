//! SCH-01 v1.0 vectors (§2.1–§2.5, §3), the STO-04 v1.1 points, and the
//! create / rename / delete property test. Synthetic buffers only; names
//! "user1" / "Admin". Run with `--nocapture` for the summary.
#![allow(clippy::panic)]

mod common;

use std::collections::{BTreeMap, BTreeSet};

use common::{Rng, Tally};
use fmstore::header::Header;
use fmstore::pages::check_links;
use fmstore::record::{Record, read_record, write_record};
use fmstore::stream::{FullKey, Key};
use fmstore::tables::{
    Author, FIRST_OCCURRENCE_ID, NameError, OCCURRENCES, TABLES, WARNING, check_name,
    collation_key, create_table, delete_table, id_value, key_number, parse_id_value,
    parse_key_number, read_catalog, rename_table, warns,
};
use fmstore::text::decode_text;
use fmstore::tree::{Item, ItemKey, ItemKind, build_items, scan_items};
use fmstore::update::{Layout, check_layout, put};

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

#[test]
fn sch01_vectors() {
    let mut t = Tally::default();

    // §2.1 key numbers, STO-04 v1.1 §2.5.
    for (n, k) in [
        (1u32, "01"),
        (127, "7F"),
        (128, "8000"),
        (129, "8001"),
        (130, "8002"),
        (16_511, "BFFF"),
        (16_512, "C00000"),
        (1_065_089, "D00001"),
        (1_065_090, "D00002"),
    ] {
        t.check(
            &format!("key {n}"),
            key_number(n) == Some(hex(k)) && parse_key_number(&hex(k)) == Some(n),
            || format!("{:02X?}", key_number(n)),
        );
    }
    t.check(
        "id values",
        id_value(130) == Some(hex("028002"))
            && id_value(1_065_090) == Some(hex("03D00002"))
            && parse_id_value(&hex("028002")) == Some(130),
        || format!("{:02X?}", id_value(130)),
    );

    // §2.3 collation keys.
    let ck = |s: &str| collation_key(s);
    t.check(
        "key cal03_test",
        ck("cal03_test")
            == (
                hex("123D 120F 1330 1205 1208 021D 1433 126B 1410 1433 000000"),
                true,
            ),
        || format!("{:02X?}", ck("cal03_test")),
    );
    t.check(
        "key T2",
        ck("T2") == (hex("1433 1207 000000"), true),
        || format!("{:02X?}", ck("T2")),
    );
    t.check(
        "key T = t",
        ck("T").0 == ck("t").0 && ck("T").0 == hex("1433 000000"),
        String::new,
    );
    t.check(
        "key unknown (🔸)",
        // ʃ is in the REC-03c table now; unknown means above U+FFFF,
        // outside the emoji and mathematical letters of REC-03c v1.1
        // §2.4b (`😀` was unknown, `13DA D83D DE00`, before v1.1).
        ck("rʃ") == (hex("13DA 1421 000000"), true)
            && ck("RƩ").0 == ck("rʃ").0
            && ck("r😀") == (hex("13DA FFE1 F600 000000"), true)
            && ck("r\u{20000}") == (hex("13DA D840 DC00 000000"), false)
            && ck("REL") == (hex("13DA 126B 1330 000000"), true),
        || format!("{:02X?}", ck("rʃ")),
    );

    // §3.2 names.
    let taken = ["enc_types"];
    let name = |s: &str| check_name(s, taken);
    for (id, s) in [
        ("N01", "enc_types"),
        ("N02", "ENC_TYPES"),
        ("N03", "Enc_Types "),
    ] {
        t.check(id, name(s) == Err(NameError::Taken), || {
            format!("{:?}", name(s))
        });
    }
    t.check("N04", name("") == Err(NameError::Empty), String::new);
    t.check("N04b", name("   ") == Err(NameError::Empty), String::new);
    t.check(
        "N05",
        name(&"n".repeat(100)).is_ok_and(|n| n.name.len() == 100),
        String::new,
    );
    t.check(
        "N06",
        name(&"m".repeat(101)) == Err(NameError::TooLong),
        String::new,
    );
    let stored = |s: &str| name(s).map(|n| n.name).unwrap_or_default();
    t.check("N07", stored(" lead") == "lead", || stored(" lead"));
    t.check("N08", stored("trail ") == "trail", || stored("trail "));
    t.check("N09", stored("a\r\nb") == "a", || stored("a\r\nb"));
    t.check("N10", stored("tab\tx") == "tab x", || stored("tab\tx"));
    for s in [
        "a::b", "a:b", "1abc", "AND", "a\"b", "a/b", "a,b", "a;b", "a+b", "a&b", "a(b", "a=b",
        "a<b", "a$b", "a\\b", "a[b",
    ] {
        t.check(
            &format!("N11 {s}"),
            name(s).is_ok_and(|n| n.warning && n.name == s) && warns(s),
            || format!("{:?}", name(s)),
        );
    }
    for s in [
        "Abs", "Get", "a.b", "a b", "é日本", "_x", "a%b", "a'b", "a|b", "a{b",
    ] {
        t.check(
            &format!("N12 {s}"),
            name(s).is_ok_and(|n| !n.warning && n.name == s),
            || format!("{:?}", name(s)),
        );
    }
    t.check(
        "messages",
        NameError::Empty.message()
            == "Vous devez indiquer un nom ne comportant pas plus de 100 caractères pour cet élément."
            && NameError::TooLong.message()
                == "La longueur du texte sélectionné est limitée à 100 caractère(s)."
            && NameError::Taken.message()
                == "Ce nom est déjà utilisé. Veuillez indiquer un nom unique."
            && WARNING.starts_with("Le nom sélectionné n'est pas aisément utilisable")
            && WARNING.ends_with("Continuer quand même ?"),
        String::new,
    );

    // §3.1 identifiers, on a two-table file built from scratch.
    let mut f = empty();
    let a = ok(create_table(&mut f, "cal03_test", WHO, Layout::default()));
    let b = ok(create_table(&mut f, "rel", WHO, Layout::default()));
    t.check("I01", (a.id, b.id) == (129, 130), || {
        format!("{} {}", a.id, b.id)
    });
    t.check(
        "I02",
        text(&f, "03/10/05/8001/10").as_deref() == Some("cal03_test")
            && text(&f, "03/10/05/8002/10").as_deref() == Some("rel"),
        String::new,
    );
    t.check(
        "I03",
        (a.occurrence, b.occurrence) == (FIRST_OCCURRENCE_ID, 1_065_090)
            && text(&f, "03/11/05/D00001/10").is_some()
            && text(&f, "03/11/05/D00002/10").is_some(),
        || format!("{} {}", a.occurrence, b.occurrence),
    );
    t.check(
        "I04",
        text(&f, "03/11/05/D00001/10").as_deref() == Some("cal03_test")
            && text(&f, "03/11/05/D00002/10").as_deref() == Some("rel"),
        String::new,
    );
    t.skip("I05: FieldIDs belong to SCH-02 (default fields not written)");
    t.check(
        "I07",
        text(&f, "03/10/05/8001/FC02").as_deref() == Some("Admin"),
        String::new,
    );
    t.check(
        "I08",
        text(&f, "03/10/05/8001/FC01").is_some_and(|u| u.chars().count() == 7),
        String::new,
    );
    let cat = ok(read_catalog(&f, &TABLES));
    let names: Vec<&str> = cat.list().iter().map(|e| e.name.as_str()).collect();
    t.check("reader order", names == ["cal03_test", "rel"], || {
        format!("{names:?}")
    });
    t.check(
        "D8 16 bytes, distinct",
        cat.uid.as_ref().is_some_and(|u| u.len() == 16)
            && cat
                .entries
                .values()
                .all(|e| e.uid.as_ref().is_some_and(|u| u.len() == 16))
            && cat.entries[&129].uid != cat.entries[&130].uid,
        String::new,
    );
    t.check("both clean", clean(&f).is_ok(), || {
        format!("{:?}", clean(&f))
    });

    // §3.3 disk changes, on a one-table file.
    let mut f = empty();
    ok(create_table(&mut f, "enc_types", WHO, Layout::default()));
    // A synthetic layout entry named like the next table (🔸 analogy).
    ok(put(
        &mut f,
        ItemKey::value(p("04/05/01/10")),
        fmstore::text::encode_text("T2"),
        Layout::default(),
    ));
    let d01 = ok(create_table(&mut f, "T2", WHO, Layout::default()));
    t.check(
        "D01",
        d01.id == 130
            && text(&f, "03/10/05/8002/10").as_deref() == Some("T2")
            && val(&f, "03/10/05/8002/FC") == Some(hex("0101"))
            && val(&f, "03/10/01/00") == Some(hex("028002"))
            && val(&f, "03/10/01/04") == Some(hex("00000002"))
            && val(&f, "03/10/01/01/14331207000000") == Some(hex("028002"))
            && val(&f, "03/10/01/03/00000002") == Some(hex("028002"))
            && text(&f, "03/11/05/D00002/10").as_deref() == Some("T2")
            && val(&f, "03/11/05/D00002/02")
                .is_some_and(|l| l.len() == 35 && l.starts_with(&hex("02 01 00 03 02 80 02")))
            // SCH-04 v1.7 §2.9: no field-use node (FileMaker builds it at
            // open); a deliberate change from the observed empty node.
            && under(&f, "03/11/01/0E/8002") == 0
            && items(&f).contains_key(&ItemKey::marker(p("8002"))),
        String::new,
    );
    t.check(
        "D01 headers touched",
        val(&f, "03/10/01/FC") == Some(hex("0102")) && val(&f, "03/11/01/FC") == Some(hex("0102")),
        || format!("{:02X?}", val(&f, "03/10/01/FC")),
    );
    // Fields and a record in the subtree, to be deleted with it.
    ok(put(
        &mut f,
        ItemKey::value(p("8002/03/06/10")),
        vec![1],
        Layout::default(),
    ));
    let mut rec = Record::default();
    rec.fields.entry(6).or_default().insert(1, "x".into());
    ok(write_record(
        &mut f,
        &p("8002/05/01"),
        &rec,
        Layout::default(),
    ));

    let n = ok(rename_table(&mut f, 130, "T2x", WHO, Layout::default()));
    t.check(
        "D02",
        n.name == "T2x"
            && text(&f, "03/10/05/8002/10").as_deref() == Some("T2x")
            && val(&f, "03/10/05/8002/FC") == Some(hex("0102"))
            && val(&f, "03/10/01/01/143312071497000000") == Some(hex("028002"))
            && val(&f, "03/10/01/01/14331207000000").is_none()
            && text(&f, "03/11/05/D00002/10").as_deref() == Some("T2x")
            && val(&f, "03/11/01/01/143312071497000000") == Some(hex("03D00002"))
            && text(&f, "04/05/01/10").as_deref() == Some("T2x")
            && val(&f, "03/10/01/00") == Some(hex("028002")),
        String::new,
    );
    t.check(
        "D02 rename to taken",
        rename_table(&mut f, 130, "ENC_TYPES", WHO, Layout::default())
            == Err(fmstore::tables::TableError::Name(NameError::Taken)),
        String::new,
    );

    ok(delete_table(&mut f, 130, WHO, Layout::default()));
    t.check(
        "D03",
        under(&f, "03/10/05/8002") == 0
            && under(&f, "8002") == 0
            && under(&f, "03/11/01/0E/8002") == 0
            && val(&f, "03/10/01/01/143312071497000000").is_none()
            && val(&f, "03/10/01/03/00000002").is_none()
            && val(&f, "03/10/01/04") == Some(hex("00000001"))
            && val(&f, "03/10/01/00") == Some(hex("028002"))
            && text(&f, "03/11/05/D00002/10").as_deref() == Some("T2x")
            && ok(read_catalog(&f, &OCCURRENCES)).count == 2,
        String::new,
    );

    let d04 = ok(create_table(&mut f, "T3", WHO, Layout::default()));
    t.check(
        "D04",
        d04.id == 131
            && text(&f, "03/10/05/8003/10").as_deref() == Some("T3")
            && val(&f, "03/10/01/03/00000002") == Some(hex("028003"))
            && val(&f, "03/10/01/00") == Some(hex("028003")),
        String::new,
    );

    // I06: §2.4 FC = 01 + count, 21 = 0115.
    for i in 0..20 {
        let n = if i % 2 == 0 { "T3a" } else { "T3" };
        ok(rename_table(&mut f, 131, n, WHO, Layout::default()));
    }
    t.check(
        "I06",
        val(&f, "03/10/05/8003/FC") == Some(hex("0115"))
            && ok(read_catalog(&f, &TABLES)).entries[&131].meta.count == Some(21),
        || format!("{:02X?}", val(&f, "03/10/05/8003/FC")),
    );
    t.check("D clean", clean(&f).is_ok(), || format!("{:?}", clean(&f)));

    t.report("SCH-01");
}

/// STO-04 v1.1: header bytes unmasked, `80` on every text node (records
/// and catalog names), `FC` settled.
#[test]
fn sto04_v11_points() {
    let mut t = Tally::default();
    let rp: Vec<Key> = p("8001/05/01");
    let mut f = ok(build_items(
        Header::new(0x1000),
        &[(ItemKey::marker(rp.clone()), vec![]) as Item],
        Layout::default(),
    ));
    let mut rec = Record::default();
    rec.fields.entry(6).or_default().insert(1, "éàü€".into());
    rec.fields.entry(7).or_default().insert(1, "L".repeat(1001));
    rec.fields.entry(8).or_default().insert(1, "Hello".into());
    ok(write_record(&mut f, &rp, &rec, Layout::default()));
    let it = items(&f);
    t.check(
        "node marker, short",
        it.contains_key(&ItemKey::marker(p("8001/05/01/06"))),
        String::new,
    );
    t.check(
        "node marker, sliced",
        it.contains_key(&ItemKey::marker(p("8001/05/01/07"))),
        String::new,
    );
    t.check(
        "no marker on direct",
        !it.contains_key(&ItemKey::marker(p("8001/05/01/08"))),
        String::new,
    );
    t.check(
        "header unmasked E13",
        val(&f, "8001/05/01/06/00") == Some(hex("00000005 00000004")),
        || format!("{:02X?}", val(&f, "8001/05/01/06/00")),
    );
    t.check(
        "header unmasked E16",
        val(&f, "8001/05/01/07/00") == Some(hex("000003E9 000003E9 00000004")),
        String::new,
    );
    t.check(
        "text masked E13",
        val(&f, "8001/05/01/06/01")
            == Some(hex("E9 E0 FC 06 2C").iter().map(|b| b ^ 0x5A).collect()),
        String::new,
    );
    t.check("reads back", ok(read_record(&f, &rp)) == rec, String::new);
    // A text that becomes direct loses its marker.
    rec.fields.entry(6).or_default().insert(1, "abc".into());
    ok(write_record(&mut f, &rp, &rec, Layout::default()));
    t.check(
        "marker removed",
        !items(&f).contains_key(&ItemKey::marker(p("8001/05/01/06"))),
        String::new,
    );
    // Reader: a stored node without its marker still reads (accepted).
    let raw = ok(build_items(
        Header::new(0x1000),
        &[
            (ItemKey::marker(rp.clone()), vec![]),
            (
                ItemKey::value(p("8001/05/01/06/00")),
                hex("00000002 00000001"),
            ),
            (
                ItemKey::value(p("8001/05/01/06/01")),
                vec![0x06 ^ 0x5A, 0x2C ^ 0x5A],
            ),
        ],
        Layout::default(),
    ));
    t.check(
        "reader without marker",
        ok(read_record(&raw, &rp)).fields[&6][&1] == "€",
        String::new,
    );
    // A catalog name stored as a node carries the marker too.
    let mut f = empty();
    ok(create_table(&mut f, "é€", WHO, Layout::default()));
    t.check(
        "name node marker",
        items(&f).contains_key(&ItemKey::marker(p("03/10/05/8001/10")))
            && val(&f, "03/10/05/8001/10/00") == Some(hex("00000003 00000002"))
            && ok(read_catalog(&f, &TABLES)).entries[&129].name == "é€",
        String::new,
    );
    t.check(
        "markers only before data",
        items(&f)
            .iter()
            .all(|(k, v)| k.kind == ItemKind::Value || v.is_empty()),
        String::new,
    );
    t.report("STO-04 v1.1");
}

const ALPHABET: &[&str] = &[
    "t", "T", "a", "c", "e", "l", "s", "x", "0", "2", "3", "_", "é", " ", "r",
];

fn random_name(rng: &mut Rng) -> String {
    (0..1 + rng.below(5))
        .map(|_| ALPHABET[rng.below(ALPHABET.len())])
        .collect()
}

#[test]
fn catalog_property() {
    let mut rng = Rng(0x5C01_0001);
    // Small pages, so that catalogs span several leaves and index pages.
    let lay = Layout {
        leaf: 200,
        index: 200,
    };
    let mut f = empty();
    let mut model: BTreeMap<u32, String> = BTreeMap::new();
    let mut ever: BTreeSet<u32> = BTreeSet::new();
    for step in 0..70 {
        let op = rng.below(4);
        let ids: Vec<u32> = model.keys().copied().collect();
        if op <= 1 || ids.is_empty() {
            let n = random_name(&mut rng);
            let want = check_name(&n, model.values().map(String::as_str));
            match create_table(&mut f, &n, WHO, lay) {
                Ok(c) => {
                    assert_eq!(Ok(&c.name), want.as_ref(), "step {step}");
                    assert!(ever.iter().all(|&e| c.id > e), "step {step}: id reused");
                    ever.insert(c.id);
                    model.insert(c.id, c.name.name);
                }
                Err(e) => assert!(want.is_err(), "step {step}: {e:?}"),
            }
        } else if op == 2 {
            let id = ids[rng.below(ids.len())];
            let n = random_name(&mut rng);
            let want = check_name(
                &n,
                model
                    .iter()
                    .filter(|(i, _)| **i != id)
                    .map(|(_, s)| s.as_str()),
            );
            match rename_table(&mut f, id, &n, WHO, lay) {
                Ok(name) => {
                    model.insert(id, name.name);
                }
                Err(e) => assert!(want.is_err(), "step {step}: {e:?}"),
            }
        } else {
            let id = ids[rng.below(ids.len())];
            ok(delete_table(&mut f, id, WHO, lay));
            model.remove(&id);
        }
        if let Err(e) = clean(&f) {
            panic!("step {step}: {e}");
        }
        let c = ok(read_catalog(&f, &TABLES));
        let got: BTreeMap<u32, String> =
            c.entries.values().map(|e| (e.id, e.name.clone())).collect();
        assert_eq!(got, model, "step {step}");
        assert_eq!(c.count as usize, model.len(), "step {step}");
        assert_eq!(c.last_id, ever.last().copied(), "step {step}");
        let names: BTreeMap<Key, u32> = model
            .iter()
            .map(|(&i, n)| (collation_key(n).0, i))
            .collect();
        assert_eq!(c.names, names, "step {step}");
        let order: BTreeSet<u32> = c.order.values().copied().collect();
        assert_eq!(order, model.keys().copied().collect(), "step {step}");
        assert_eq!(c.order.len(), model.len(), "step {step}");
        assert!(
            c.order.keys().all(|&p| p >= 1 && p as usize <= ever.len()),
            "step {step}: positions {:?}",
            c.order.keys()
        );
        let o = ok(read_catalog(&f, &OCCURRENCES));
        assert_eq!(o.count as usize, o.entries.len(), "step {step}");
        assert_eq!(o.names.len(), o.entries.len(), "step {step}");
    }
    assert!(ever.len() > 10, "too few creates");
    assert!(fmstore::pages::page_count(&f) > 4, "pages not split");
}
