//! What the catalogs' readers accept and their writers keep: names in
//! pieces (SCH-02 §2.8), counts from 128 on (STO-04 §2.5), a table's order
//! index closed up (REC-01 §2.8), accented names FileMaker indexed.
//! Synthetic buffers only.
#![allow(clippy::unwrap_used)]

use fmstore::fields::{DataType, NewField, create_field, read_fields, rename_field};
use fmstore::header::Header;
use fmstore::stream::FullKey;
use fmstore::tables::{Author, TABLES, create_table, delete_table, read_catalog, rename_table};
use fmstore::text::encode_text;
use fmstore::tree::{ItemKey, build_items};
use fmstore::update::{Changes, Layout, commit};

const WHO: Author<'static> = Author {
    user: "user1ab",
    account: "Admin",
};
const LAY: fn() -> Layout = Layout::default;

fn put(f: &mut Vec<u8>, v: &[(FullKey, Option<Vec<u8>>)]) {
    let changes: Changes = v
        .iter()
        .map(|(k, v)| (ItemKey::value(k.clone()), v.clone()))
        .collect();
    commit(f, &changes, LAY()).unwrap();
}

/// Tables 129, 130, 131 named A, B, C and field 6 `fT` in A.
fn file() -> Vec<u8> {
    let mut f = build_items(Header::new(0x1000), &[], LAY()).unwrap();
    for n in ["A", "B", "C"] {
        create_table(&mut f, n, WHO, LAY()).unwrap();
    }
    let ty = NewField::standard(DataType::Text);
    create_field(&mut f, 129, "fT", &ty, WHO, LAY()).unwrap();
    f
}

fn key(segs: &[&[u8]]) -> FullKey {
    segs.iter().map(|s| s.to_vec()).collect()
}

const FT: [&[u8]; 5] = [&[0x80, 1], &[3], &[5], &[6], &[0x10]];

/// N01 to N03.
#[test]
fn a_name_in_pieces_is_read() {
    let head = [0, 0, 0, 2, 0, 0, 0, 2].to_vec();
    let at = |k: u8| key(&[&FT[..], &[&[k]]].concat());
    for pieces in [
        vec![
            (at(0), Some(head.clone())),
            (at(1), Some(encode_text("f"))),
            (at(2), Some(encode_text("T"))),
        ],
        vec![
            (at(1), Some(encode_text("f"))),
            (at(2), Some(encode_text("T"))),
        ],
        vec![(at(0), Some(head)), (at(1), Some(encode_text("fT")))],
    ] {
        let mut f = file();
        put(&mut f, &[(key(&FT), None)]);
        put(&mut f, &pieces);
        assert_eq!(read_fields(&f, 129).unwrap().fields[&6].name, "fT");
    }
}

#[test]
fn a_count_goes_past_127() {
    let mut f = file();
    let fc = key(&[FT[0], FT[1], FT[2], FT[3], &[0xFC]]);
    // The last two: 300, and what BaseCraft wrote for 200 before.
    for (stored, next) in [
        (vec![1, 127], 128),
        (vec![2, 0x80, 0xAC], 301),
        (vec![1, 200], 201),
    ] {
        put(&mut f, &[(fc.clone(), Some(stored))]);
        rename_field(&mut f, 129, 6, &format!("n{next}"), WHO, LAY()).unwrap();
        assert_eq!(
            read_fields(&f, 129).unwrap().fields[&6].meta.count,
            Some(next)
        );
    }
}

#[test]
fn a_deleted_table_leaves_no_hole_in_the_order() {
    let mut f = file();
    delete_table(&mut f, 130, WHO, LAY()).unwrap();
    let d = create_table(&mut f, "D", WHO, LAY()).unwrap().id;
    let c = read_catalog(&f, &TABLES).unwrap();
    assert_eq!(c.order, [(1, 129), (2, 131), (3, d)].into());
    // REC-01 §2.8: a version 4 UUID in Microsoft's byte order.
    for e in c.entries.values() {
        assert_eq!(e.uid.as_ref().unwrap()[7] >> 4, 4);
    }
}

#[test]
fn an_accented_name_leaves_the_index() {
    let mut f = file();
    // Any key but ours, as FileMaker's with its accent weights.
    let own = [0x12, 0x3D, 0, 0, 1, 0x13, 0];
    put(
        &mut f,
        &[(
            key(&[&[3], &[0x10], &[1], &[1], &own]),
            Some(vec![2, 0x80, 1]),
        )],
    );
    rename_table(&mut f, 129, "Auteur", WHO, LAY()).unwrap();
    let names = read_catalog(&f, &TABLES).unwrap().names;
    assert_eq!(names.values().filter(|i| **i == 129).count(), 1);
}
