//! APP-11 v1.0 §3: the stored form of styled field values, T01–T19, byte
//! for byte, written ([`Styled::items`], [`write_record`]) and read
//! ([`styled::read`], [`record_of`]).
//!
//! The vectors give the attributes set; the bytes they leave open are
//! filled as §2.3 says: size and colour of the context (the field: 16 pt,
//! `282828FF`), font `0000`, face `00 00`; a paragraph's spacing 1.0 and
//! alignment `01` when not set, byte 35 `01`. The text is `abcd` in field
//! `t` (1), `TT` for T01, `123` in field `n` (2) for T17.
#![allow(clippy::unwrap_used, clippy::panic, clippy::type_complexity)]

use std::collections::BTreeMap;

use fmstore::record::{Record, record_of};
use fmstore::styled::{self, CharStyle, ParaStyle, Styled};
use fmstore::tree::{ItemKey, ItemKind};

/// Hex, blanks ignored.
fn h(s: &str) -> Vec<u8> {
    let s: String = s.split_whitespace().collect();
    (0..s.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(&s[i..i + 2], 16).unwrap())
        .collect()
}

/// XOR-5A of an ASCII text (its SCSU form is its bytes).
fn xor(t: &str) -> Vec<u8> {
    t.bytes().map(|b| b ^ 0x5A).collect()
}

/// One run at 0 over a single style record of `len` bytes.
fn one_run(len: &str, record: &str) -> Vec<u8> {
    h(&format!(
        "00000001 00000000 00000000 00000001 00000001 {len} {record}"
    ))
}

/// A character record: mask, font, face, size, colour (§2.3).
fn chr(mask: &str, font: &str, face: &str, size: &str, rgba: &str) -> String {
    format!("{mask} {font} {face} {size} {rgba} 00")
}

/// A 36-byte paragraph record.
fn par(mask: &str, spacing: &str, align: &str) -> String {
    format!(
        "{mask} {} {spacing} {} {align} 0000000000 01",
        "00".repeat(12),
        "00".repeat(11)
    )
}

/// What the vectors store: the field, the text, then the node's items
/// (header flags, character runs, paragraph runs), or `None` for a plain
/// value.
struct Vector {
    id: &'static str,
    field: u8,
    text: &'static str,
    node: Option<(u32, Option<Vec<u8>>, Option<Vec<u8>>)>,
}

const SIZE16: &str = "0010";
const GREY: &str = "282828FF";

fn chars(id: &'static str, mask: &str, font: &str, face: &str, size: &str, rgba: &str) -> Vector {
    Vector {
        id,
        field: 1,
        text: "abcd",
        node: Some((
            5,
            Some(one_run("0000000D", &chr(mask, font, face, size, rgba))),
            None,
        )),
    }
}

fn paras(id: &'static str, mask: &str, spacing: &str, align: &str) -> Vector {
    Vector {
        id,
        field: 1,
        text: "abcd",
        node: Some((
            6,
            None,
            Some(one_run("00000024", &par(mask, spacing, align))),
        )),
    }
}

fn vectors() -> Vec<Vector> {
    let one = "3F800000";
    let two = "40000000";
    vec![
        Vector {
            id: "T01",
            field: 1,
            text: "TT",
            node: Some((
                7,
                Some(one_run(
                    "0000000D",
                    &chr("0017", "0007", "0100", "0012", "002939FF"),
                )),
                Some(one_run("00000024", &par("0088", two, "02"))),
            )),
        },
        Vector {
            id: "T02",
            field: 1,
            text: "abcd",
            node: None,
        },
        chars("T03", "0011", "0007", "0100", SIZE16, GREY),
        chars("T04", "0021", "0008", "0200", SIZE16, GREY),
        chars("T05", "0100", "0000", "0400", SIZE16, GREY),
        chars("T06", "0002", "0000", "0000", "0012", GREY),
        chars("T07", "0004", "0000", "0000", SIZE16, "C0EDFEFF"),
        paras("T08", "0080", one, "02"),
        paras("T09", "0080", one, "03"),
        paras("T10", "0008", two, "01"),
        chars("T11", "0001", "0009", "0000", SIZE16, GREY),
        chars("T12", "0080", "0000", "1000", SIZE16, GREY),
        chars("T13", "1000", "0000", "0010", SIZE16, GREY),
        chars("T14", "2000", "0000", "0004", SIZE16, GREY),
        Vector {
            id: "T15",
            field: 1,
            text: "abcd",
            node: None,
        },
        Vector {
            id: "T16",
            field: 1,
            text: "abcd",
            node: Some((
                5,
                Some(h(&format!(
                    "00000003 00000000 00000000 00000001 00000001 00000003 00000000 \
                     00000002 00000002 0000000D {} 00000001 0000000D {}",
                    chr("0000", "0000", "0000", SIZE16, GREY),
                    chr("0011", "0007", "0100", SIZE16, GREY)
                ))),
                None,
            )),
        },
        Vector {
            id: "T17",
            field: 2,
            text: "123",
            node: Some((
                5,
                Some(one_run(
                    "0000000D",
                    &chr("0011", "0007", "0100", SIZE16, GREY),
                )),
                None,
            )),
        },
        chars("T18", "0400", "0000", "0001", SIZE16, GREY),
        chars("T19", "0002", "0000", "0000", "0012", GREY),
    ]
}

/// The leaf items a vector stores under record path `rec`.
fn stored(v: &Vector, rec: &[Vec<u8>]) -> Vec<(ItemKey, Vec<u8>)> {
    let at: Vec<Vec<u8>> = rec.iter().cloned().chain([vec![v.field]]).collect();
    let k = |rest: &[&[u8]]| -> Vec<Vec<u8>> {
        at.iter()
            .cloned()
            .chain(rest.iter().map(|x| x.to_vec()))
            .collect()
    };
    let Some((flags, c, p)) = &v.node else {
        return vec![(ItemKey::value(at.clone()), xor(v.text))];
    };
    let n = v.text.len() as u32;
    let header = [n, n, *flags]
        .iter()
        .flat_map(|w| w.to_be_bytes())
        .collect();
    let mut out = vec![
        (ItemKey::marker(at.clone()), vec![]),
        (ItemKey::value(k(&[&[0]])), header),
        (ItemKey::value(k(&[&[1]])), xor(v.text)),
        (ItemKey::marker(k(&[&[0xFF]])), vec![]),
    ];
    if let Some(c) = c {
        out.push((ItemKey::value(k(&[&[0xFF], &[1]])), c.clone()));
    }
    if let Some(p) = p {
        out.push((ItemKey::value(k(&[&[0xFF], &[2]])), p.clone()));
    }
    out
}

/// The styled value a vector describes, built from its attributes.
fn model(v: &Vector) -> Styled {
    let grey = [0x28, 0x28, 0x28, 0xFF];
    let plain = CharStyle::plain(16, grey);
    let bold = CharStyle::new(0x0011, 7, 0x0100, 16, grey);
    let c = |mask, font, face, size, rgba| vec![(0, CharStyle::new(mask, font, face, size, rgba))];
    let p = |mask, sp, al| vec![(0, ParaStyle::new(mask, sp, al))];
    let (chars, paras) = match v.id {
        "T01" => (
            c(0x0017, 7, 0x0100, 18, [0x00, 0x29, 0x39, 0xFF]),
            p(0x0088, 2.0, 2),
        ),
        "T02" | "T15" => (vec![], vec![]),
        "T03" | "T17" => (vec![(0, bold)], vec![]),
        "T04" => (c(0x0021, 8, 0x0200, 16, grey), vec![]),
        "T05" => (c(0x0100, 0, 0x0400, 16, grey), vec![]),
        "T06" | "T19" => (c(0x0002, 0, 0, 18, grey), vec![]),
        "T07" => (c(0x0004, 0, 0, 16, [0xC0, 0xED, 0xFE, 0xFF]), vec![]),
        "T08" => (vec![], p(0x0080, 1.0, 2)),
        "T09" => (vec![], p(0x0080, 1.0, 3)),
        "T10" => (vec![], p(0x0008, 2.0, 1)),
        "T11" => (c(0x0001, 9, 0, 16, grey), vec![]),
        "T12" => (c(0x0080, 0, 0x1000, 16, grey), vec![]),
        "T13" => (c(0x1000, 0, 0x0010, 16, grey), vec![]),
        "T14" => (c(0x2000, 0, 0x0004, 16, grey), vec![]),
        "T16" => (vec![(0, plain), (1, bold), (3, plain)], vec![]),
        "T18" => (c(0x0400, 0, 0x0001, 16, grey), vec![]),
        id => panic!("{id}"),
    };
    Styled {
        text: v.text.into(),
        chars,
        paras,
    }
}

#[test]
fn nineteen_vectors_written() {
    let vs = vectors();
    assert_eq!(vs.len(), 19);
    for v in &vs {
        let at = vec![vec![v.field]];
        assert_eq!(model(v).items(&at).unwrap(), stored(v, &[]), "{}", v.id);
    }
}

#[test]
fn nineteen_vectors_read() {
    for v in vectors() {
        let path = vec![vec![0x81], vec![5], vec![1]];
        let items: BTreeMap<ItemKey, Vec<u8>> = stored(&v, &path).into_iter().collect();
        let rec = record_of(&items, &path);
        assert_eq!(rec.fields[&u16::from(v.field)][&1], v.text, "{}", v.id);
        let want = model(&v);
        let got = rec.styles.get(&u16::from(v.field)).and_then(|r| r.get(&1));
        match &v.node {
            Some(_) => assert_eq!(got, Some(&want), "{}", v.id),
            None => assert!(got.is_none() && rec.other.is_empty(), "{}", v.id),
        }
        // The codec alone reads the same.
        if v.node.is_some() {
            let view = items
                .iter()
                .filter(|(k, _)| k.kind == ItemKind::Value)
                .map(|(k, v)| (k.full[3..].to_vec(), v.clone()))
                .collect();
            let (s, _) = styled::read(&view, &[vec![v.field]]).unwrap();
            assert_eq!(s, want, "{}", v.id);
        }
    }
}

/// A record holding a styled value and a plain one, written into a file
/// and read back: the styled node exactly as the vectors have it, the
/// plain value direct, as before. Styles made for another text are not
/// written: the value goes plain.
#[test]
fn record_round_trip() {
    use fmstore::header::Header;
    use fmstore::record::{read_record, write_record};
    use fmstore::tree::{build_items, scan_items};
    use fmstore::update::Layout;
    let vs = vectors();
    let t16 = vs.iter().find(|v| v.id == "T16").unwrap();
    let path = vec![vec![0x80, 0x01], vec![5], vec![1]];
    let mut f = build_items(
        Header::new(0x1000),
        &[(ItemKey::marker(path.clone()), vec![])],
        Layout::default(),
    )
    .unwrap();
    let mut rec = Record::default();
    rec.fields.entry(1).or_default().insert(1, "abcd".into());
    rec.fields.entry(2).or_default().insert(1, "plain".into());
    rec.styles.entry(1).or_default().insert(1, model(t16));
    write_record(&mut f, &path, &rec, Layout::default()).unwrap();
    let under = |f: &[u8]| -> Vec<(ItemKey, Vec<u8>)> {
        scan_items(f)
            .unwrap()
            .into_iter()
            .filter(|(k, _)| k.full.len() > path.len() && k.full.starts_with(&path))
            .collect()
    };
    let mut want = stored(t16, &path);
    want.push((
        ItemKey::value([path.clone(), vec![vec![2]]].concat()),
        xor("plain"),
    ));
    want.sort();
    assert_eq!(under(&f), want);
    assert_eq!(read_record(&f, &path).unwrap(), rec);
    rec.fields.get_mut(&1).unwrap().insert(1, "abXd".into());
    write_record(&mut f, &path, &rec, Layout::default()).unwrap();
    let got = under(&f);
    assert_eq!(
        got[0],
        (
            ItemKey::value([path.clone(), vec![vec![1]]].concat()),
            xor("abXd")
        )
    );
    assert_eq!(got.len(), 2);
}

/// §2.3.1 (v1.3): bold « prix 10 € », made by a calculation in FileMaker,
/// has the third word 1; it was read as an empty field.
#[test]
fn a_styled_text_with_a_euro_sign() {
    let at = [vec![1u8]];
    let run = one_run("0000000D", &chr("0010", "0000", "0100", "000C", "000000FF"));
    for text in ["prix 10 €", "l’été", "a\nb", "日本"] {
        let bytes = fmstore::text::encode_text(text);
        let words = [bytes.len() as u32, text.chars().count() as u32, 1];
        let header = words.iter().flat_map(|w| w.to_be_bytes()).collect();
        let want: Vec<(ItemKey, Vec<u8>)> = vec![
            (ItemKey::marker(at.to_vec()), vec![]),
            (ItemKey::value(vec![vec![1], vec![0]]), header),
            (ItemKey::value(vec![vec![1], vec![1]]), bytes),
            (ItemKey::marker(vec![vec![1], vec![0xFF]]), vec![]),
            (
                ItemKey::value(vec![vec![1], vec![0xFF], vec![1]]),
                run.clone(),
            ),
        ];
        let view = want.iter().filter(|(k, _)| k.kind == ItemKind::Value);
        let view = view.map(|(k, v)| (k.full.clone(), v.clone())).collect();
        let (s, keys) = styled::read(&view, &at).unwrap();
        assert_eq!((s.text.as_str(), keys.len()), (text, 3));
        assert_eq!(s.items(&at).unwrap(), want, "{text}");
    }
}
