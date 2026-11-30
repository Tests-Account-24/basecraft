//! REC-03b v1.0 vectors (§3 I0–I4) on synthetic buffers, the writer's
//! rule (§2.2), and the never-stale property test. Only the file state the
//! spec prescribes for the writer is checked: FileMaker Pro's own rebuild
//! (I3) and its finds are not reproduced. Names "user1ab" / "Admin". Run
//! with `--nocapture` for the summary.
#![allow(clippy::panic)]

mod common;

use std::collections::BTreeSet;

use common::{Rng, Tally};
use fmstore::fields::{
    DataType, NewField, SideKeys, delete_field, read_fields, set_options, set_type,
};
use fmstore::header::Header;
use fmstore::index::{
    KeyError, Lang, Sub, build_index, read_index, unmaintained_indexes, value_keys, verify_index,
};
use fmstore::options::{IndexLang, Options};
use fmstore::record::{Record, read_record, write_record};
use fmstore::records::{
    FieldInfo, WriteWith, create_record_with, delete_record, duplicate_record, record_path,
    update_record_with,
};
use fmstore::tables::{Author, create_table};
use fmstore::tree::{ItemKey, build_items, scan_items};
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

/// Toutes (W4 `A000`) in `lang`, plus `extra` W4 bits.
fn indexed(lang: IndexLang, extra: u16) -> Options {
    let mut o = Options::PLAIN
        .with_value_index(true)
        .with_word_index(true)
        .with_index_lang(lang);
    o.0[3] |= extra;
    o
}

/// A table with text fields of the given options, in order; their ids.
fn file_with(opts: &[Options]) -> (Vec<u8>, Vec<u16>) {
    let mut f = ok(build_items(Header::new(0x1000), &[], Layout::default()));
    ok(create_table(&mut f, "rec3", WHO, Layout::default()));
    let ids = opts
        .iter()
        .enumerate()
        .map(|(i, &o)| {
            let spec = NewField {
                options: o,
                ..NewField::standard(DataType::Text)
            };
            let (id, _) = ok(fmstore::fields::create_field(
                &mut f,
                T,
                &format!("c{i}"),
                &spec,
                WHO,
                Layout::default(),
            ));
            id as u16
        })
        .collect();
    (f, ids)
}

fn rec(vals: &[(u16, &str)]) -> Record {
    let mut r = Record::default();
    for &(f, t) in vals {
        r.fields.entry(f).or_default().insert(1, t.to_string());
    }
    r
}

fn w4(f: &[u8], field: u16) -> u16 {
    ok(read_fields(f, T)).fields[&u32::from(field)]
        .options()
        .word(4)
}

/// Anything stored under `t/01/f`.
fn on_disk(f: &[u8], field: u16) -> bool {
    let node = vec![vec![0x80, 0x01], vec![0x01], vec![field as u8]];
    ok(scan_items(f))
        .iter()
        .any(|(k, _): &(ItemKey, Vec<u8>)| k.full.starts_with(&node))
}

fn hello(f: &[u8], field: u16, lang: Lang) -> BTreeSet<u32> {
    let k = ok(value_keys("hello", lang))
        .into_iter()
        .find(|(s, _)| *s == Sub::Words)
        .map(|(_, k)| k)
        .unwrap_or_default();
    ok(read_index(f, T, field))
        .get(&(Sub::Words, k))
        .cloned()
        .unwrap_or_default()
}

const CATALOG: WriteWith<'static> = WriteWith {
    info: None,
    auto: None,
    drop_weighted: false,
};

/// Field `cFr` (French, Toutes) with 3 records, `hello world` in record 2.
fn rec3() -> (Vec<u8>, u16) {
    let (mut f, ids) = file_with(&[indexed(IndexLang::Known(Lang::French), 0)]);
    let c = ids[0];
    for v in ["abc", "hello world", "xyz"] {
        ok(create_record_with(
            &mut f,
            T,
            &rec(&[(c, v)]),
            CATALOG,
            Layout::default(),
        ));
    }
    ok(build_index(&mut f, T, c, Lang::French, Layout::default()));
    (f, c)
}

fn langs(f: &[u8]) -> std::collections::BTreeMap<u16, Lang> {
    ok(FieldInfo::from_catalog(f, T)).langs
}

#[test]
fn rec03b_vectors() {
    let mut t = Tally::default();

    // I0: intact. The reader finds `hello` in record 2; verify is empty.
    let (f0, c) = rec3();
    t.check(
        "I0",
        w4(&f0, c) == 0xA000
            && hello(&f0, c, Lang::French) == [2].into()
            && ok(verify_index(&f0, T, c, Lang::French)).is_empty(),
        || format!("{:04X}", w4(&f0, c)),
    );

    // I1: subtree removed, W4 still A000. The reader opens without a
    // message and returns no index (the wrong, silent find of §2.1).
    let (f1, _) = {
        // Records written unindexed, then W4 set to A000 with no index.
        let (mut f, ids) = file_with(&[Options::PLAIN]);
        for v in ["abc", "hello world", "xyz"] {
            ok(create_record_with(
                &mut f,
                T,
                &rec(&[(ids[0], v)]),
                CATALOG,
                Layout::default(),
            ));
        }
        let o = indexed(IndexLang::Known(Lang::French), 0);
        let id = u32::from(ids[0]);
        ok(set_options(
            &mut f,
            T,
            id,
            o,
            &SideKeys::default(),
            WHO,
            Layout::default(),
        ));
        (f, ids[0])
    };
    let opened = Header::open(&f1).is_ok() && read_fields(&f1, T).is_ok();
    let d = ok(verify_index(&f1, T, c, Lang::French));
    t.check(
        "I1 reader",
        opened
            && !on_disk(&f1, c)
            && w4(&f1, c) == 0xA000
            && hello(&f1, c, Lang::French).is_empty()
            && d.extra.is_empty()
            && !d.missing.is_empty(),
        || format!("{d:?}"),
    );
    // Writer on I1, default mode: every weight known, so the index is
    // rebuilt exactly and W4 kept; opt-in mode: bits cleared.
    let mut g = f1.clone();
    ok(update_record_with(
        &mut g,
        T,
        1,
        &rec(&[(c, "abd")]),
        CATALOG,
        Layout::default(),
    ));
    t.check(
        "I1 writer exact",
        w4(&g, c) == 0xA000
            && on_disk(&g, c)
            && ok(verify_index(&g, T, c, Lang::French)).is_empty(),
        || format!("{:04X}", w4(&g, c)),
    );
    let drop = WriteWith {
        drop_weighted: true,
        ..CATALOG
    };
    let mut g = f1.clone();
    ok(update_record_with(
        &mut g,
        T,
        1,
        &rec(&[(c, "abd")]),
        drop,
        Layout::default(),
    ));
    t.check(
        "I1 writer drop",
        w4(&g, c) == 0x0000 && !on_disk(&g, c),
        || format!("{:04X}", w4(&g, c)),
    );

    // I2: value changed under the writer (raw write), index untouched.
    // The reader trusts the stale index: `hello` → record 2, `jello`
    // nothing. verify_index shows it; the writer's own update repairs it.
    let (mut f2, _) = rec3();
    let path = record_path(T, 2).unwrap_or_default();
    ok(write_record(
        &mut f2,
        &path,
        &rec(&[(c, "jello world")]),
        Layout::default(),
    ));
    let d = ok(verify_index(&f2, T, c, Lang::French));
    let jello = |f: &[u8]| {
        let k = ok(value_keys("jello", Lang::French))
            .into_iter()
            .find(|(s, _)| *s == Sub::Words)
            .map(|(_, k)| k)
            .unwrap_or_default();
        ok(read_index(f, T, c))
            .get(&(Sub::Words, k))
            .cloned()
            .unwrap_or_default()
    };
    t.check(
        "I2 reader",
        hello(&f2, c, Lang::French) == [2].into()
            && jello(&f2).is_empty()
            && !d.missing.is_empty()
            && !d.extra.is_empty(),
        || format!("{d:?}"),
    );
    ok(update_record_with(
        &mut f2,
        T,
        2,
        &rec(&[(c, "jello there")]),
        CATALOG,
        Layout::default(),
    ));
    t.check(
        "I2 writer",
        ok(verify_index(&f2, T, c, Lang::French)).is_empty()
            && jello(&f2) == [2].into()
            && hello(&f2, c, Lang::French).is_empty(),
        String::new,
    );

    // I3: removed and W4 0000. Not indexed for the reader; the writer
    // writes no index and leaves W4 alone (FileMaker Pro's rebuild on find
    // is its own, not checked).
    let (mut f3, ids) = file_with(&[Options::PLAIN]);
    let c3 = ids[0];
    ok(create_record_with(
        &mut f3,
        T,
        &rec(&[(c3, "hello world")]),
        CATALOG,
        Layout::default(),
    ));
    ok(update_record_with(
        &mut f3,
        T,
        1,
        &rec(&[(c3, "jello")]),
        CATALOG,
        Layout::default(),
    ));
    t.check(
        "I3",
        w4(&f3, c3) == 0 && !on_disk(&f3, c3) && !langs(&f3).contains_key(&c3),
        || format!("{:04X}", w4(&f3, c3)),
    );

    // I3 after FileMaker Pro's rebuild: W4 2000, a word index only. The
    // writer keeps the words exact and writes no `00`.
    let words_only = indexed(IndexLang::Known(Lang::French), 0).with_value_index(false);
    let (mut f, ids) = file_with(&[words_only]);
    let c = ids[0];
    ok(create_record_with(
        &mut f,
        T,
        &rec(&[(c, "hello world")]),
        CATALOG,
        Layout::default(),
    ));
    ok(build_index(&mut f, T, c, Lang::French, Layout::default()));
    ok(update_record_with(
        &mut f,
        T,
        1,
        &rec(&[(c, "jello world")]),
        CATALOG,
        Layout::default(),
    ));
    let idx = ok(read_index(&f, T, c));
    t.check(
        "I3 words only",
        w4(&f, c) == 0x2000
            && !idx.is_empty()
            && idx.keys().all(|(s, _)| *s == Sub::Words)
            && ok(verify_index(&f, T, c, Lang::French)).is_empty(),
        || format!("{idx:02X?}"),
    );

    // I4: removed and W4 4000. Same for the writer: no index, 4000 kept.
    let (mut f4, ids) = file_with(&[Options::PLAIN.with_auto_index_off(true)]);
    let c4 = ids[0];
    ok(create_record_with(
        &mut f4,
        T,
        &rec(&[(c4, "hello world")]),
        CATALOG,
        Layout::default(),
    ));
    t.check("I4", w4(&f4, c4) == 0x4000 && !on_disk(&f4, c4), || {
        format!("{:04X}", w4(&f4, c4))
    });

    // §2.2 drop: a weight outside the table → subtree gone, 8000 / 2000
    // cleared, 4000 and the language kept. Unicode stays exact with it.
    let odd = unknown_chars();
    let (mut f, ids) = file_with(&[
        indexed(IndexLang::Known(Lang::French), 0x4000),
        indexed(IndexLang::Known(Lang::Unicode), 0),
    ]);
    let (fr, uni) = (ids[0], ids[1]);
    ok(create_record_with(
        &mut f,
        T,
        &rec(&[(fr, "a"), (uni, "a")]),
        CATALOG,
        Layout::default(),
    ));
    ok(build_index(&mut f, T, fr, Lang::French, Layout::default()));
    ok(build_index(
        &mut f,
        T,
        uni,
        Lang::Unicode,
        Layout::default(),
    ));
    let v = format!("x{}", odd[0]);
    ok(create_record_with(
        &mut f,
        T,
        &rec(&[(fr, &v), (uni, &v)]),
        CATALOG,
        Layout::default(),
    ));
    let o = ok(read_fields(&f, T)).fields[&u32::from(fr)].options();
    t.check(
        "drop: unknown weight",
        w4(&f, fr) == 0x4000
            && o.index_lang() == IndexLang::Known(Lang::French)
            && !on_disk(&f, fr)
            && ok(verify_index(&f, T, uni, Lang::Unicode)).is_empty()
            && ok(unmaintained_indexes(&f, T, &langs(&f))).is_empty(),
        || format!("{:04X}", w4(&f, fr)),
    );
    // An unchanged value changes nothing; a later write on a dropped
    // index writes none.
    let before = f.clone();
    ok(update_record_with(
        &mut f,
        T,
        2,
        &rec(&[(fr, &v), (uni, &v)]),
        CATALOG,
        Layout::default(),
    ));
    ok(update_record_with(
        &mut f,
        T,
        1,
        &rec(&[(fr, "b"), (uni, "a")]),
        CATALOG,
        Layout::default(),
    ));
    t.check(
        "drop: stays dropped",
        !on_disk(&f, fr)
            && w4(&f, fr) == 0x4000
            && read_index(&before, T, uni) == read_index(&f, T, uni),
        String::new,
    );

    // Opt-in: every weight known, still dropped; Unicode exact.
    let (mut f, ids) = file_with(&[
        indexed(IndexLang::Known(Lang::Default), 0),
        indexed(IndexLang::Known(Lang::Unicode), 0),
    ]);
    ok(build_index(
        &mut f,
        T,
        ids[0],
        Lang::Default,
        Layout::default(),
    ));
    ok(build_index(
        &mut f,
        T,
        ids[1],
        Lang::Unicode,
        Layout::default(),
    ));
    ok(create_record_with(
        &mut f,
        T,
        &rec(&[(ids[0], "a"), (ids[1], "a")]),
        drop,
        Layout::default(),
    ));
    t.check(
        "drop_weighted",
        w4(&f, ids[0]) == 0
            && !on_disk(&f, ids[0])
            && w4(&f, ids[1]) == 0xA000
            && ok(verify_index(&f, T, ids[1], Lang::Unicode)).is_empty()
            && !ok(read_index(&f, T, ids[1])).is_empty(),
        String::new,
    );

    // An unnamed language code (`Other`): dropped on write.
    // (0x0030 is Hindi since REC-03c; 0x0042 is unnamed.)
    let (mut f, ids) = file_with(&[indexed(IndexLang::Other(0x0042), 0)]);
    ok(create_record_with(
        &mut f,
        T,
        &rec(&[(ids[0], "a")]),
        CATALOG,
        Layout::default(),
    ));
    ok(build_index(
        &mut f,
        T,
        ids[0],
        Lang::French,
        Layout::default(),
    ));
    let unm = ok(unmaintained_indexes(&f, T, &langs(&f)));
    ok(update_record_with(
        &mut f,
        T,
        1,
        &rec(&[(ids[0], "b")]),
        CATALOG,
        Layout::default(),
    ));
    t.check(
        "Other code",
        unm == [ids[0]]
            && w4(&f, ids[0]) == 0
            && !on_disk(&f, ids[0])
            && ok(unmaintained_indexes(&f, T, &langs(&f))).is_empty(),
        || format!("{unm:?}"),
    );

    // Bulk: set_type and delete_field drop the field's index.
    let (mut f, c) = rec3();
    ok(set_type(
        &mut f,
        T,
        u32::from(c),
        DataType::Number,
        Layout::default(),
    ));
    t.check("set_type", w4(&f, c) == 0 && !on_disk(&f, c), || {
        format!("{:04X}", w4(&f, c))
    });
    let (mut f, c) = rec3();
    ok(delete_field(
        &mut f,
        T,
        u32::from(c),
        WHO,
        Layout::default(),
    ));
    t.check("delete_field", !on_disk(&f, c), String::new);

    t.report("REC-03b");
}

/// Characters the §4 table lacks (REC-03b: no weight is invented).
fn unknown_chars() -> Vec<char> {
    // REC-03c v1.1 keys every BMP character and emoji: only the other
    // characters above U+FFFF (CJK extension B here) stay unknown.
    let out: Vec<char> = ['\u{2603}', '\u{0E01}', '\u{1F600}', '\u{20000}']
        .into_iter()
        .filter(|&c| {
            matches!(
                value_keys(&c.to_string(), Lang::French),
                Err(KeyError::UnknownWeight(_))
            )
        })
        .collect();
    assert!(!out.is_empty(), "no unknown-weight character found");
    out
}

/// After every step, each index is exact or absent with W4 cleared.
#[test]
fn never_stale_property() {
    let langs_of = [Lang::French, Lang::Unicode, Lang::Default];
    let (mut f, ids) = file_with(&langs_of.map(|l| indexed(IndexLang::Known(l), 0)));
    for (&c, &l) in ids.iter().zip(&langs_of) {
        ok(build_index(&mut f, T, c, l, Layout::default()));
    }
    let known: Vec<char> = "aAbéÉçäöß  -.,'12ΑωЖя日€’ĳŁ".chars().collect();
    let all: Vec<char> = known.iter().copied().chain(unknown_chars()).collect();
    let mut rng = Rng(0x5EED_03B0_8765_4321);
    let text = |rng: &mut Rng| -> String {
        let n = if rng.below(5) == 0 {
            0
        } else {
            1 + rng.below(7)
        };
        // One value in 8 may hold a character outside the weight table.
        let cs = if rng.below(8) == 0 { &all } else { &known };
        (0..n).map(|_| cs[rng.below(cs.len())]).collect()
    };
    let mut live: Vec<u32> = Vec::new();
    let (mut exact, mut dropped, mut rebuilds) = (0usize, 0usize, 0usize);
    for step in 0..300 {
        let mut r = Record::default();
        for &c in &ids {
            let s = text(&mut rng);
            if !s.is_empty() {
                r.fields.entry(c).or_default().insert(1, s);
            }
        }
        let how = WriteWith {
            drop_weighted: rng.below(10) == 0,
            ..CATALOG
        };
        match rng.below(10) {
            0..=4 => live.push(ok(create_record_with(
                &mut f,
                T,
                &r,
                how,
                Layout::default(),
            ))),
            5 if !live.is_empty() => {
                let id = live[rng.below(live.len())];
                live.push(ok(duplicate_record(&mut f, T, id, Layout::default())));
            }
            6 if !live.is_empty() => {
                let id = live.swap_remove(rng.below(live.len()));
                ok(delete_record(&mut f, T, id, Layout::default()));
            }
            7 => {
                // Re-index a dropped field: strip the characters outside
                // the weight table from its values (writer updates), then
                // build it and set W4 A000.
                let i = rng.below(ids.len());
                let (c, l) = (ids[i], langs_of[i]);
                if w4(&f, c) != 0 || rng.below(3) != 0 {
                    continue;
                }
                for &id in &live {
                    let path = record_path(T, id).unwrap_or_default();
                    let mut r = ok(read_record(&f, &path));
                    r.fields.retain(|_, reps| {
                        reps.values_mut()
                            .for_each(|s| s.retain(|ch| known.contains(&ch)));
                        reps.retain(|_, s| !s.is_empty());
                        !reps.is_empty()
                    });
                    ok(update_record_with(
                        &mut f,
                        T,
                        id,
                        &r,
                        CATALOG,
                        Layout::default(),
                    ));
                }
                if build_index(&mut f, T, c, l, Layout::default()).is_ok() {
                    let fl = ok(read_fields(&f, T)).fields[&u32::from(c)].clone();
                    let o = fl.options().with_value_index(true).with_word_index(true);
                    ok(set_options(
                        &mut f,
                        T,
                        u32::from(c),
                        o,
                        &SideKeys::default(),
                        WHO,
                        Layout::default(),
                    ));
                    rebuilds += 1;
                }
            }
            _ if !live.is_empty() => {
                let id = live[rng.below(live.len())];
                ok(update_record_with(
                    &mut f,
                    T,
                    id,
                    &r,
                    how,
                    Layout::default(),
                ));
            }
            _ => continue,
        }
        for (&c, &l) in ids.iter().zip(&langs_of) {
            if w4(&f, c) & 0xA000 != 0 {
                let d = ok(verify_index(&f, T, c, l));
                assert!(d.is_empty(), "step {step}: field {c} ({l:?}) stale: {d:?}");
                exact += 1;
            } else {
                assert!(
                    !on_disk(&f, c),
                    "step {step}: field {c} dropped but on disk"
                );
                assert!(l.weighted(), "step {step}: Unicode field {c} dropped");
                dropped += 1;
            }
        }
        assert!(ok(unmaintained_indexes(&f, T, &langs(&f))).is_empty());
    }
    println!("never stale: {exact} exact, {dropped} dropped, {rebuilds} re-indexed");
    assert!(exact > 0 && dropped > 0 && rebuilds > 0);
}
