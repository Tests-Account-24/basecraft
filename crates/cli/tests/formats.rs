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
