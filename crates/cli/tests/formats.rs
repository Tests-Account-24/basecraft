//! The command line reads and writes numbers and dates in the file's
//! formats, whatever the computer's.
#![allow(clippy::unwrap_used)]

use std::process::Command;

use fmp12::schema::DataType;
use fmp12::schema_edit::FieldSpec;

/// A new file (French) made as if on a US computer: key `02 0D`, LAY-03
/// v1.6 and v1.10 §2.11.
fn us_file() -> fmp12::File {
    let mut bytes = fmp12::schema_edit::new_file("T").unwrap();
    let node = || vec![vec![2]];
    let mut v = fmstore::tree::lookup(&bytes, &node(), &[13])
        .unwrap()
        .unwrap();
    v[..4].copy_from_slice(&21u32.to_be_bytes());
    v[5] &= !0x60;
    for (at, c) in [(9, b','), (15, b','), (17, b'.')] {
        v[at..at + 2].copy_from_slice(&[0, c]);
    }
    v[24] = 0;
    let key = fmstore::tree::ItemKey::value([node(), vec![vec![13]]].concat());
    fmstore::update::put(&mut bytes, key, v, Default::default()).unwrap();
    fmp12::File::from_bytes(bytes).unwrap()
}

#[test]
fn criteria_are_in_the_files_formats() {
    let mut file = us_file();
    let mut db = engine::Database::load(&file).unwrap();
    let t = db.tables[0].id;
    let mut add = |n, ty| db.add_field(&mut file, t, &FieldSpec::new(n, ty)).unwrap();
    let (n, d) = (add("N", DataType::Number), add("D", DataType::Date));
    for (number, day) in [("1.5", "4/3/2026"), ("15", "3/4/2026")] {
        let r = db.new_record(t).unwrap();
        db.set_values(t, r, &[(n, number.into()), (d, day.into())]);
    }
    let dir = std::path::Path::new(env!("CARGO_TARGET_TMPDIR"));
    let path = dir.join(format!("formats-{}.fmp12", std::process::id()));
    std::fs::write(&path, db.save(&file).unwrap()).unwrap();
    for find in ["N=1.5", "D=4/3/2026"] {
        let o = Command::new(env!("CARGO_BIN_EXE_basecraft-cli"))
            .args(["records", path.to_str().unwrap(), "T", "--find", find])
            .output()
            .unwrap();
        let found: serde_json::Value = serde_json::from_slice(&o.stdout).unwrap();
        let text = found.to_string();
        assert!(text.contains("4/3/2026"), "{find}: {text}");
        assert!(!text.contains("3/4/2026"), "{find}: {text}");
    }
    std::fs::remove_file(&path).unwrap();
}

/// LOC-01 §2.1: `new-file` gives the file the computer's formats, on Linux
/// those the locale variables name; the first command that saves a clone,
/// which holds none (STO-07 §2.5), gives it them too.
#[test]
fn new_files_and_clones_have_the_computers_formats() {
    let dir = std::path::Path::new(env!("CARGO_TARGET_TMPDIR"));
    let [new, clone] = ["new", "clone"].map(|n| dir.join(format!("{n}-formats.fmp12")));
    let run = |args: &[&str]| {
        let out = Command::new(env!("CARGO_BIN_EXE_basecraft-cli"))
            .args(args)
            .env("LC_ALL", "pt_BR.UTF-8")
            .output()
            .unwrap();
        assert!(out.status.success(), "{out:?}");
    };
    let _ = std::fs::remove_file(&new);
    run(&["new-file", new.to_str().unwrap(), "--table", "T"]);
    let us = us_file();
    let bytes = fmstore::copies::save_copy(us.bytes(), fmstore::copies::CopyKind::Clone).unwrap();
    std::fs::write(&clone, &bytes).unwrap();
    let path = clone.to_str().unwrap();
    run(&["info", path]);
    assert_eq!(std::fs::read(&clone).unwrap(), bytes, "opened, not saved");
    run(&["schema", "add-field", path, "T", "A", "--in-place"]);
    for path in [new, clone] {
        let file = fmp12::File::open(&path).unwrap();
        let block = fmstore::tree::lookup(file.bytes(), &[vec![2]], &[13]).unwrap();
        let got = fmp12::schema::parse_locale(&block.unwrap()).unwrap();
        if cfg!(target_os = "linux") {
            assert_eq!((got.language, got.decimal), (21, ','));
        }
        if cfg!(windows) {
            let own = calc::functions::computer_formats().unwrap();
            let got = (got.date_separator, got.decimal, i64::from(got.language));
            assert_eq!(got, (own.date_sep, own.decimal_sep, own.id_num));
        }
        std::fs::remove_file(&path).unwrap();
    }
}
