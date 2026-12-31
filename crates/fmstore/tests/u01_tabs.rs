//! APP-D3 R1, R2, R5, R6: a styled value whose paragraph records have tab
//! stops, or whose run tables are not made as BaseCraft makes them, is read
//! and keeps what it has.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use fmstore::stream::{Key, View};
use fmstore::styled::{CharStyle, ParaStyle, Styled, align, decode_runs, encode_runs, mask, read};
use fmstore::tree::ItemKind;

/// APP-D3 V21: one tab stop, 72 pt, aligned on `,`, fill `.`.
const V21: &str = "0100 00000000 00000000 00000000 3F800000 00 00000000 00 00000000 00 01 01 00000009 42900000 04 002E 002C 00";

fn hex(s: &str) -> Vec<u8> {
    let s: String = s.split_whitespace().collect();
    (0..s.len() / 2)
        .map(|i| u8::from_str_radix(&s[2 * i..2 * i + 2], 16).unwrap())
        .collect()
}

/// A run table of (start, index) and records.
fn table(runs: &[(u32, u32)], records: &[Vec<u8>]) -> Vec<u8> {
    let mut v = (runs.len() as u32).to_be_bytes().to_vec();
    for (c, i) in runs {
        v.extend([c.to_be_bytes(), i.to_be_bytes()].concat());
    }
    v.extend((records.len() as u32).to_be_bytes());
    for (n, r) in records.iter().enumerate() {
        let uses = runs.iter().filter(|x| x.1 == n as u32).count() as u32;
        v.extend([uses.to_be_bytes(), (r.len() as u32).to_be_bytes()].concat());
        v.extend(r);
    }
    v
}

fn view(s: &Styled, at: &[Key]) -> View {
    let items = s.items(at).unwrap().into_iter();
    items
        .filter(|(k, _)| k.kind == ItemKind::Value)
        .map(|(k, v)| (k.full, v))
        .collect()
}

#[test]
fn tab_stops_are_kept() {
    // Another stop, of a longer form: its bytes stay too.
    let one = hex(V21);
    let mut two = one[..30].to_vec();
    two.extend(hex(
        "02 0000000A 42900000 01 0000 0000 AA 43100000 03 0000 0000 BB 01",
    ));
    let paras = table(&[(0, 0), (3, 1)], &[one, two]);
    let at = vec![vec![1u8]];
    let bold = CharStyle::new(mask::BOLD, 0, 0x100, 12, [0, 0, 0, 255]);
    let st = Styled {
        text: "ab\rcd".into(),
        chars: vec![(0, bold)],
        paras: vec![(0, ParaStyle::new(1, 1.0, align::LEFT))],
    };
    let mut stored = view(&st, &at);
    let key = vec![vec![1], vec![0xFF], vec![2]];
    stored.insert(key.clone(), paras);

    // Read, and written back as it was.
    let (read_back, _) = read(&stored, &at).expect("a value with tab stops reads");
    assert_eq!(read_back.text, "ab\rcd");
    assert_ne!(read_back.paras[0].1, read_back.paras[1].1);
    assert_eq!(view(&read_back, &at), stored);

    // An edit of the text or of another setting keeps them.
    let mut edited = read_back.clone();
    edited.text.push('x');
    edited.paras[0].1.set_align(align::CENTER);
    let out = view(&edited, &at);
    let rec = &out[&key][24..];
    assert_eq!(rec[..4], [0, 0, 0, 1]);
    let mut want = hex(V21);
    want[1] |= 0x80;
    want[29] = align::CENTER;
    assert_eq!(rec[8..8 + want.len()], want);
    assert_eq!(
        out[&key][24 + 8 + want.len()..],
        stored[&key][24 + 8 + want.len()..]
    );
}

#[test]
fn a_record_keeps_its_tab_stops() {
    use fmstore::record::{read_record, write_record};
    let mut file = fmstore::tree::build_items(
        fmstore::header::Header::parse(include_bytes!("../../fmp12/assets/blank.fmp12")).unwrap(),
        &[],
        Default::default(),
    )
    .unwrap();
    let path = vec![vec![0x80, 1], vec![5], vec![1]];
    let paras = decode_runs(&table(&[(0, 0)], &[hex(V21)])).unwrap();
    let st = Styled {
        text: "a\tb".into(),
        chars: vec![],
        paras: paras.into_iter().map(|(c, p)| (c, ParaStyle(p))).collect(),
    };
    let mut rec = fmstore::record::Record::default();
    rec.fields.entry(1).or_default().insert(1, st.text.clone());
    rec.styles.entry(1).or_default().insert(1, st);
    write_record(&mut file, &path, &rec, Default::default()).unwrap();
    let mut again = read_record(&file, &path).unwrap();
    assert_eq!(again, rec);
    // Another field changes: the tab stops stay.
    again.fields.entry(2).or_default().insert(1, "n".into());
    write_record(&mut file, &path, &again, Default::default()).unwrap();
    let items = fmstore::tree::scan_items(&file).unwrap();
    let v21 = hex(V21);
    assert!(items.iter().any(|(_, v)| v.ends_with(&v21)));
}

#[test]
fn other_run_tables_are_read() {
    let bold = CharStyle::new(mask::BOLD, 0, 0x100, 12, [1, 2, 3, 255]);
    // 12 bytes: no text direction; after the 13th: skipped.
    let long = [&bold.0[..], &[9, 9]].concat();
    let t = table(&[(0, 0), (2, 1)], &[bold.0[..12].to_vec(), long]);
    // Two equal styles, and equal neighbours.
    assert_eq!(decode_runs(&t), Some(vec![(0, bold.0), (2, bold.0)]));
    // A run without a style, and no styles at all.
    let t = table(&[(0, 0), (2, u32::MAX)], &[bold.0.to_vec()]);
    assert_eq!(decode_runs(&t), Some(vec![(0, bold.0)]));
    assert_eq!(decode_runs::<13>(&table(&[(0, 0)], &[])), Some(vec![]));
    // Damage is still told from a table.
    assert_eq!(
        decode_runs::<13>(&table(&[(0, 1)], &[bold.0.to_vec()])),
        None
    );
    assert_eq!(decode_runs::<13>(&table(&[(0, 0)], &[vec![0; 11]])), None);
    assert_eq!(decode_runs::<36>(&table(&[(0, 0)], &[vec![0; 35]])), None);
    // What BaseCraft writes has not changed.
    let p = ParaStyle::new(0x88, 1.5, align::CENTER);
    assert_eq!(encode_runs(&[(0, p.0)]), table(&[(0, 0)], &[p.0.to_vec()]));
}
