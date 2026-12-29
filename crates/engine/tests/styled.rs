//! APP-11: styled field values through the engine: saved as the styled
//! node, read back with their runs, seen as plain text by calculations,
//! and kept through typing and Replace & Find Again (APP-12).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use engine::{Database, Styled};
use fmp12::schema::DataType;
use fmp12::schema_edit::FieldSpec;
use fmstore::styled::{CharStyle, mask};

const GREY: [u8; 4] = [0x28, 0x28, 0x28, 0xFF];

/// `text` with characters `range` bold (APP-11 T16's form).
fn bold(text: &str, range: std::ops::Range<usize>) -> Styled {
    let mut s = Styled::plain(text);
    s.apply_chars(range, CharStyle::plain(16, GREY), |c| {
        c.set_face_attr(mask::BOLD, true);
    });
    s
}

fn file_with(fields: &[(&str, DataType, bool)]) -> (fmp12::File, Database, u32, Vec<u32>) {
    let mut file = fmp12::File::from_bytes(fmp12::schema_edit::new_file("S").unwrap()).unwrap();
    let mut db = Database::load(&file).unwrap();
    let t = db.tables[0].id;
    let ids = fields
        .iter()
        .map(|(n, ty, global)| {
            let mut f = FieldSpec::new(n, *ty);
            f.storage.global = *global;
            db.add_field(&mut file, t, &f).unwrap()
        })
        .collect();
    (file, db, t, ids)
}

#[test]
fn styled_values_saved_and_read_back() {
    let (file, mut db, t, ids) = file_with(&[
        ("t", DataType::Text, false),
        ("n", DataType::Number, false),
        ("g", DataType::Text, true),
        ("c", DataType::Text, false),
    ]);
    let (tf, nf, gf, cf) = (ids[0], ids[1], ids[2], ids[3]);
    let r = db.new_record(t).unwrap();
    db.set_values(
        t,
        r,
        &[
            (tf, "abcd".into()),
            (nf, "123".into()),
            (gf, "glob".into()),
            (cf, "plain".into()),
        ],
    );
    let tb = db.tables.iter_mut().find(|x| x.id == t).unwrap();
    tb.set_styled(r, tf, Some(bold("abcd", 1..3)));
    tb.set_styled(r, nf, Some(bold("123", 0..3)));
    tb.set_styled(r, gf, Some(bold("glob", 0..1)));
    // Plain runs: no style kept (T15).
    tb.set_styled(r, cf, Some(Styled::plain("plain")));
    assert!(db.styled_rep(t, r, cf, 1).is_none());

    let file = fmp12::File::from_bytes(db.save(&file).unwrap()).unwrap();
    let back = Database::load(&file).unwrap();
    // Plain text everywhere text is read.
    assert_eq!(back.value(t, 0, tf).to_text(), "abcd");
    assert_eq!(back.value(t, 0, nf).to_text(), "123");
    assert_eq!(back.value(t, 0, gf).to_text(), "glob");
    let sum = back.eval_source("${n} + 1", t, 0, Some(0));
    assert_eq!(sum.to_text(), "124");
    assert_eq!(back.styled_rep(t, 0, tf, 1), Some(bold("abcd", 1..3)));
    assert_eq!(back.styled_rep(t, 0, nf, 1), Some(bold("123", 0..3)));
    assert_eq!(back.styled_rep(t, 0, gf, 1), Some(bold("glob", 0..1)));
    assert!(back.styled_rep(t, 0, cf, 1).is_none());

    // T15: the style removed, the value is plain on disk again.
    let mut db = back;
    let tb = db.tables.iter_mut().find(|x| x.id == t).unwrap();
    tb.set_styled(0, tf, None);
    let file = fmp12::File::from_bytes(db.save(&file).unwrap()).unwrap();
    let back = Database::load(&file).unwrap();
    assert!(back.styled_rep(t, 0, tf, 1).is_none());
    assert_eq!(back.value(t, 0, tf).to_text(), "abcd");
    assert!(back.styled_rep(t, 0, nf, 1).is_some());
}

#[test]
fn typing_and_replacing_keep_the_runs() {
    let (_, mut db, t, ids) = file_with(&[("t", DataType::Text, false)]);
    let tf = ids[0];
    let r = db.new_record(t).unwrap();
    db.set_values(t, r, &[(tf, "abcd".into())]);
    db.tables[0].set_styled(r, tf, Some(bold("abcd", 1..3)));
    // Typing inside the bold run: bold too.
    db.set_values(t, r, &[(tf, "abXcd".into())]);
    assert_eq!(db.styled_rep(t, r, tf, 1), Some(bold("abXcd", 1..4)));
    // Replace & Find Again: `bXc` → `yy` keeps the bold of `bXc`.
    let q = engine::replace::FindReplace {
        find: "bXc".into(),
        replace: "yy".into(),
        ..Default::default()
    };
    let hit = engine::replace::Hit {
        pos: 0,
        field: tf,
        range: 1..4,
    };
    assert!(engine::replace::replace_hit(&mut db, t, &[r], &q, &hit));
    assert_eq!(db.value(t, r, tf).to_text(), "ayyd");
    assert_eq!(db.styled_rep(t, r, tf, 1), Some(bold("ayyd", 1..3)));
    // A value replaced as a whole (Set Field) is plain.
    db.set_values(t, r, &[(tf, "zz".into())]);
    assert!(db.styled_rep(t, r, tf, 1).is_none());
}

/// CAL-11 / APP-11 §2.4: a stored calculation's styled result keeps its
/// runs, saved and read back; a calculation copying it sees them.
#[test]
fn styled_calculation_results_are_stored_styled() {
    let (mut file, mut db, t, ids) = file_with(&[("src", DataType::Text, false)]);
    let f = FieldSpec::calculated(
        "colored",
        DataType::Text,
        "TextStyleAdd ( TextColor ( src ; 255 ) ; Bold )",
    );
    let cf = db.add_field(&mut file, t, &f).unwrap();
    let r = db.new_record(t).unwrap();
    db.set_values(t, r, &[(ids[0], "ab".into())]);
    let want = "<span style=\"color: #0000FF;font-weight: bold;\" >ab</span>";
    let css = |db: &Database| {
        db.eval_source("GetAsCSS ( colored )", t, 0, Some(0))
            .to_text()
    };
    assert_eq!(db.value(t, r, cf).to_text(), "ab");
    let s = db.styled_rep(t, r, cf, 1).expect("runs kept");
    assert_eq!(s.chars[0].1.mask(), mask::COLOR | mask::BOLD);
    assert_eq!(css(&db), want);
    let file = fmp12::File::from_bytes(db.save(&file).unwrap()).unwrap();
    let back = Database::load(&file).unwrap();
    assert_eq!(back.styled_rep(t, 0, cf, 1), Some(s));
    assert_eq!(css(&back), want);
}

/// APP-11 v1.2 §2.3: a calculation's styles with no v1.1 stored form are
/// saved too, and read back from the runs alone.
#[test]
fn every_calculated_style_is_saved() {
    let (mut file, mut db, t, ids) = file_with(&[("src", DataType::Text, false)]);
    let f = FieldSpec::calculated(
        "styled",
        DataType::Text,
        "TextStyleAdd ( src ; SmallCaps + Subscript + Titlecase + DoubleUnderline + Condense )",
    );
    let cf = db.add_field(&mut file, t, &f).unwrap();
    let r = db.new_record(t).unwrap();
    db.set_values(t, r, &[(ids[0], "ab".into())]);
    let css = |db: &Database| {
        db.eval_source("GetAsCSS ( styled )", t, 0, Some(0))
            .to_text()
    };
    let want = css(&db);
    assert!(
        want.contains("capitalize") && want.contains("small-caps"),
        "{want}"
    );
    let s = db.styled_rep(t, r, cf, 1).expect("runs kept");
    let file = fmp12::File::from_bytes(db.save(&file).unwrap()).unwrap();
    let back = Database::load(&file).unwrap();
    assert_eq!(back.styled_rep(t, 0, cf, 1), Some(s));
    assert_eq!(css(&back), want);
}

/// Duplicate Record keeps the text formatting of the values it copies: the
/// copy shows the same runs and is saved with them.
#[test]
fn duplicate_keeps_the_style_runs() {
    let (file, mut db, t, ids) = file_with(&[("t", DataType::Text, false)]);
    let tf = ids[0];
    let r = db.new_record(t).unwrap();
    db.set_values(t, r, &[(tf, "abcd".into())]);
    let tb = db.tables.iter_mut().find(|x| x.id == t).unwrap();
    tb.set_styled(r, tf, Some(bold("abcd", 1..3)));
    assert_eq!(db.styled_rep(t, r, tf, 1), Some(bold("abcd", 1..3)));

    let copy = db.duplicate_record(t, r).unwrap();
    assert_eq!(db.value(t, copy, tf).to_text(), "abcd");
    assert_eq!(
        db.styled_rep(t, r, tf, 1),
        Some(bold("abcd", 1..3)),
        "the original"
    );
    assert_eq!(
        db.styled_rep(t, copy, tf, 1),
        Some(bold("abcd", 1..3)),
        "the copy"
    );

    let file = fmp12::File::from_bytes(db.save(&file).unwrap()).unwrap();
    let back = Database::load(&file).unwrap();
    assert_eq!(
        back.styled_rep(t, copy, tf, 1),
        Some(bold("abcd", 1..3)),
        "the copy, saved"
    );
}

/// Runs that go back, as only a damaged or crafted value has: a
/// calculation reads each character once.
#[test]
fn runs_that_go_back_repeat_no_text() {
    let (_, db, _, _) = file_with(&[("t", DataType::Text, false)]);
    let mut s = bold("abcdé", 0..5);
    let style = s.chars[0].1;
    s.chars = [0, 3, 1, 3, 90].map(|at| (at, style)).to_vec();
    let calc::Value::Styled { text, runs } = db.styled_value(&s) else {
        panic!("styled")
    };
    let all: String = runs.iter().map(|r| r.text.as_str()).collect();
    assert_eq!((text.as_str(), all.as_str()), ("abcdé", "abcdé"));
}
