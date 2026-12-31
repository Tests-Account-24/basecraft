//! What Recover does to the indexes (STO-06 §2.3, REC-03b §2.1 I1 and I2,
//! REC-05 §2.4): after it, every index is exact, or gone with its flags;
//! and the check of a file left open, on a zeroed page (STO-05 §2.5).
//! Synthetic files only.
#![allow(clippy::unwrap_used)]

mod common;

use fmstore::fields::{DataType, NewField, create_field, read_fields};
use fmstore::header::Header;
use fmstore::index::{Lang, read_index, verify_index};
use fmstore::options::{IndexLang, Options as FieldOptions};
use fmstore::record::Record;
use fmstore::records::{WriteWith, create_record_with};
use fmstore::recover::{IndexTiming, Options, Report, recover};
use fmstore::session::Recovery;
use fmstore::stream::Key;
use fmstore::tables::{Author, create_table};
use fmstore::tree::{ItemKey, build_items, scan_items};
use fmstore::update::{Layout, delete, put};

const WHO: Author<'static> = Author {
    user: "user1ab",
    account: "Admin",
};
const LAY: Layout = Layout {
    leaf: 1500,
    index: 3000,
};

/// A table with an indexed text and an indexed number field, 40 records.
fn sample() -> (Vec<u8>, u32, [u16; 2]) {
    let mut f = build_items(Header::new(0x1000), &[], LAY).unwrap();
    common::french(&mut f);
    let t = create_table(&mut f, "r", WHO, LAY).unwrap().id;
    let value = FieldOptions::PLAIN
        .with_value_index(true)
        .with_index_lang(IndexLang::Known(Lang::French));
    let mut field = |name, ty, options| {
        let spec = NewField {
            options,
            ..NewField::standard(ty)
        };
        let id = create_field(&mut f, t, name, &spec, WHO, LAY).unwrap().0;
        u16::try_from(id).unwrap()
    };
    let k = field("Nom", DataType::Text, value.with_word_index(true));
    let n = field("Nb", DataType::Number, value);
    for i in 0..40 {
        let mut r = Record::default();
        r.fields
            .entry(k)
            .or_default()
            .insert(1, format!("mot{i} commun"));
        r.fields.entry(n).or_default().insert(1, i.to_string());
        create_record_with(&mut f, t, &r, WriteWith::default(), LAY).unwrap();
    }
    fmstore::update::declare(&mut f, LAY).unwrap();
    (f, t, [k, n])
}

/// `t/01/f`.
fn node(f: &[u8], field: u16) -> Vec<Key> {
    scan_items(f)
        .unwrap()
        .into_iter()
        .map(|(k, _)| k.full)
        .find(|k| k.len() == 3 && k[1] == [1] && k[2] == [field as u8])
        .unwrap()
}

fn run(f: &[u8], timing: IndexTiming) -> (Vec<u8>, Report) {
    let o = Options {
        index_timing: timing,
        ..Options::default()
    };
    recover("r.fmp12", f, &o).unwrap()
}

fn flagged(f: &[u8], t: u32, field: u16) -> bool {
    read_fields(f, t).unwrap().fields[&u32::from(field)]
        .options()
        .indexed()
}

fn exact(f: &[u8], t: u32, fields: &[u16]) {
    for &x in fields {
        assert!(flagged(f, t, x) && !read_index(f, t, x).unwrap().is_empty());
        let d = verify_index(f, t, x, Lang::French).unwrap();
        assert!(d.is_empty(), "{x}: {d:?}");
    }
}

#[test]
fn later_drops_the_flags_with_the_indexes() {
    let (f, t, fields) = sample();
    exact(&f, t, &fields);
    let (out, _) = run(&f, IndexTiming::Later);
    for x in fields {
        assert!(!flagged(&out, t, x), "I1: flagged, no index");
        assert!(read_index(&out, t, x).unwrap().is_empty());
    }
}

#[test]
fn now_rebuilds_lost_and_damaged_indexes() {
    let (good, t, fields) = sample();
    // The text index lost whole, its flags left.
    let mut lost = good.clone();
    let at = node(&good, fields[0]);
    for (k, _) in scan_items(&good).unwrap() {
        if k.full.starts_with(&at) {
            delete(&mut lost, &k, LAY).unwrap();
        }
    }
    assert!(flagged(&lost, t, fields[0]) && read_index(&lost, t, fields[0]).unwrap().is_empty());
    // A record set of 6 bytes, in both.
    let mut bad = good.clone();
    for x in fields {
        let at = node(&good, x);
        let set = scan_items(&good).unwrap().into_iter().map(|i| i.0);
        let mut set = set.filter(|k| k.full.starts_with(&at) && k.full.len() == at.len() + 3);
        put(&mut bad, set.next().unwrap(), vec![1; 6], LAY).unwrap();
        assert!(read_index(&bad, t, x).is_err());
    }
    for f in [lost, bad] {
        let (out, rep) = run(&f, IndexTiming::Now);
        exact(&out, t, &fields);
        for name in ["Nom", "Nb"] {
            let made = format!("Index de valeurs reconstitué pour la rubrique '{name}' ;");
            assert!(rep.lines.iter().any(|l| l.message.starts_with(&made)));
        }
    }
}

/// A character no index can hold: the index goes, never a stale one.
#[test]
fn now_drops_an_index_it_cannot_make() {
    let (mut f, t, [k, n]) = sample();
    let first = |f: &[u8]| {
        let all = scan_items(f).unwrap().into_iter().map(|i| i.0);
        let mut all =
            all.filter(|x| x.full.len() == 4 && x.full[1] == [5] && x.full[3] == [k as u8]);
        all.next().unwrap()
    };
    let v = fmstore::text::encode_text("\u{20BB7}");
    let at: ItemKey = first(&f);
    put(&mut f, at, v, LAY).unwrap();
    let (out, rep) = run(&f, IndexTiming::Now);
    assert!(!flagged(&out, t, k) && read_index(&out, t, k).unwrap().is_empty());
    exact(&out, t, &[n]);
    let line = "Index supprimé pour la rubrique 'Nom' ;";
    assert!(rep.lines.iter().any(|l| l.message.starts_with(line)));
}

/// STO-05 §2.5: a file left open with a page of zeros that the index names
/// is refused; one that no index names holds nothing (STO-01 C10).
#[test]
fn a_zeroed_page_of_an_unclean_file_is_damage() {
    let (mut f, ..) = sample();
    f[0x800] = 0;
    assert!(Recovery::of(&f).unwrap().ok());
    let mut more = f.clone();
    more.resize(f.len() + common::PAGE, 0);
    assert!(Recovery::of(&more).unwrap().ok());
    let p = fmstore::tree::leaf_starts(&f).unwrap()[3].1 as usize;
    f[p * common::PAGE..(p + 1) * common::PAGE].fill(0);
    let r = Recovery::of(&f).unwrap();
    assert!(!r.ok());
    assert_eq!(
        r.before[0].message,
        format!("ERREUR : page {p}, structure incorrecte")
    );
    assert!(scan_items(&f).is_err());
}

/// REC-03c W12: a value of returns only is under `01`, as an empty one.
#[test]
fn returns_alone_are_an_empty_value() {
    use fmstore::index::{EMPTY_KEY, Sub, value_keys};
    for l in [Lang::French, Lang::Unicode] {
        for s in ["", "\r", "\r\r"] {
            let want = [(Sub::Whole, EMPTY_KEY.to_vec())].into();
            assert_eq!(value_keys(s, l).unwrap(), want, "{s:?}");
        }
    }
}

/// A repeating number field: a full build lists every repetition (IDX-D1
/// R17), a save the one written last (REC-04 §2.5, r27), and a save of
/// another field leaves the keys there are.
#[test]
fn a_full_build_lists_every_repetition() {
    use fmstore::index::update_indexes;
    let (mut f, t, [k, n]) = sample();
    let mut r = Record::default();
    let reps = [(1, "700"), (2, "800"), (3, "900")];
    let reps = reps.map(|(i, v)| (i, v.to_string())).into();
    r.fields.insert(n, reps);
    let id = create_record_with(&mut f, t, &r, WriteWith::default(), LAY).unwrap();
    let keys = |f: &[u8]| -> Vec<Key> {
        let all = read_index(f, t, n).unwrap().into_iter();
        let mine = all.filter(|(_, ids)| ids.contains(&id));
        mine.map(|((_, key), _)| key).collect()
    };
    let [k7, k8, k9] = [0x81, 0x91, 0xA1].map(|d| vec![0x80, 0x03, d, 0x10]);
    assert_eq!(keys(&f), std::slice::from_ref(&k9));
    let (mut f, _) = run(&f, IndexTiming::Now);
    let all = [k7.clone(), k8, k9];
    assert_eq!(keys(&f), all);
    let (at, _) = scan_items(&f)
        .unwrap()
        .into_iter()
        .rfind(|(x, v)| {
            x.full.len() == 4 && x.full[1] == [5] && *v == fmstore::text::encode_text("800")
        })
        .unwrap();
    let save = |f: &mut Vec<u8>, key: Vec<u8>, v: &str| {
        let old = f.clone();
        let at = ItemKey::value([&at.full[..3], &[key]].concat());
        put(f, at, fmstore::text::encode_text(v), LAY).unwrap();
        update_indexes(f, &old, t, &[id].into(), LAY).unwrap();
    };
    save(&mut f, vec![k as u8], "autre");
    assert_eq!(keys(&f), all, "another field");
    save(&mut f, vec![n as u8], "7000");
    assert_eq!(keys(&f), [vec![0x80, 0x04, 0x81, 0x11]]);
}

/// Random values and random damage under `t/01`: after Recover every index
/// is exact, or gone with its flags; no index damage changes a record.
#[test]
fn random_index_damage_leaves_no_index_wrong() {
    let mut rng = common::Rng(0x2026_1229);
    let texts = [
        "",
        "\r",
        "\r\r",
        "a\r\rb",
        "e\u{301}t\u{e9}",
        "\u{627}\u{653}",
        " ",
        "?",
        "3,5",
        "deux mots",
        "\u{1100}\u{1161}",
        "\n",
    ];
    for round in 0..12 {
        let (mut f, t, [k, n]) = sample();
        let astral = round % 4 == 0;
        for i in 0..12 {
            let mut r = Record::default();
            for x in [k, n] {
                for rep in 1..=1 + rng.below(3) as u16 {
                    let v = texts[rng.below(texts.len())].to_string();
                    r.fields.entry(x).or_default().insert(rep, v);
                }
            }
            if astral && i == 0 {
                r.fields.entry(k).or_default().insert(1, "abc".into());
            }
            create_record_with(&mut f, t, &r, WriteWith::default(), LAY).unwrap();
        }
        let table = node(&f, k)[0].clone();
        let under = |f: &[u8], sub: u8| -> Vec<_> {
            let mut all = scan_items(f).unwrap();
            all.retain(|(x, _)| x.full.len() > 2 && x.full[0] == table && x.full[1] == [sub]);
            all
        };
        let keys = under(&f, 1);
        if astral {
            let v = fmstore::text::encode_text("abc");
            let (at, _) = under(&f, 5).into_iter().find(|i| i.1 == v).unwrap();
            put(&mut f, at, fmstore::text::encode_text("\u{20BB7}"), LAY).unwrap();
        }
        for _ in 0..rng.below(20) {
            let at = keys[rng.below(keys.len())].0.clone();
            if rng.below(2) == 0 {
                delete(&mut f, &at, LAY).unwrap();
            } else if at.kind == fmstore::tree::ItemKind::Value {
                let v = rng.bytes(9);
                put(&mut f, at, v, LAY).unwrap();
            }
        }
        let was = under(&f, 5);
        for timing in [IndexTiming::Now, IndexTiming::Later] {
            let (out, _) = run(&f, timing);
            assert!(under(&out, 5) == was, "{round}");
            for x in [k, n] {
                if !flagged(&out, t, x) {
                    assert!(read_index(&out, t, x).unwrap().is_empty(), "{round}: {x}");
                    let dropped = timing == IndexTiming::Later || (astral && x == k);
                    assert!(dropped, "{round}: {x} dropped");
                    continue;
                }
                assert!(timing == IndexTiming::Now, "{round}: {x} kept");
                let d = verify_index(&out, t, x, Lang::French).unwrap();
                assert!(d.is_empty(), "{round}: {x}: {d:?}");
            }
        }
    }
}
