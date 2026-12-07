//! Manage Database's editor reads tables, fields and options as
//! `schema::tables` does (fmstore, SCH-01/02/03): on every repository
//! fixture and, when installed, FileMaker's starter templates, as opened
//! and after a few edits.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use fmp12::schema_edit::{Editor, FieldSpec};
use fmp12::{File, schema};
use std::path::PathBuf;

fn files() -> Vec<PathBuf> {
    let mut out = Vec::new();
    let mut walk = vec![PathBuf::from(env!("CARGO_MANIFEST_DIR"))];
    let t = std::env::var_os("FMP12_TEMPLATES")
        .map(PathBuf::from)
        .unwrap_or_else(|| r"C:\Program Files\FileMaker\FileMaker Pro\DynamicTemplates".into());
    if t.is_dir() {
        walk.push(t);
    }
    while let Some(d) = walk.pop() {
        for e in std::fs::read_dir(&d).unwrap() {
            let p = e.unwrap().path();
            if p.is_dir() {
                if !p.ends_with("target") {
                    walk.push(p);
                }
            } else if p.extension().is_some_and(|x| x == "fmp12") {
                out.push(p);
            }
        }
    }
    out
}

fn check(name: &str, f: &File) {
    let ed = Editor::open(f).unwrap();
    assert_eq!(
        ed.names().tables,
        schema::tables(f).unwrap(),
        "{name}: editor vs schema::tables"
    );
}

#[test]
fn editor_reads_the_schema_as_the_file() {
    let mut n = 0;
    for p in files() {
        // Encrypted fixtures need their passphrase (ear.rs).
        let Ok(f) = File::open(&p) else { continue };
        let name = p.display().to_string();
        check(&name, &f);
        n += 1;
        let mut ed = Editor::open(&f).unwrap();
        let Ok((t, _, _)) = ed.add_table("Zz read") else {
            continue;
        };
        let mut spec = FieldSpec::new("a", schema::DataType::Number);
        spec.validation.range = Some(("1".into(), "9".into()));
        spec.auto_enter.constant = Some("7".into());
        spec.comment = "c".into();
        let a = ed.add_field(t, &spec).unwrap();
        let mut s2 = FieldSpec::new("b", schema::DataType::Text);
        s2.auto_enter.serial = Some("5".into());
        ed.add_field(t, &s2).unwrap();
        ed.rename_field(t, a, "a2").unwrap();
        // A type change (SCH-02 set_type) and new options (SCH-03
        // set_options) in one edit; the spec reads back as written.
        let mut s3 = ed.field_spec(t, a).unwrap();
        s3.data_type = schema::DataType::Text;
        s3.auto_enter.constant = None;
        s3.auto_enter.stamp = Some(schema::AutoStamp::ModificationTimestamp);
        s3.validation.not_empty = true;
        ed.set_field(t, a, &s3).unwrap();
        assert_eq!(ed.field_spec(t, a).unwrap(), s3, "{name}");
        // The editor's reading, kept between edits, is the edited file's.
        let kept = ed.names().tables;
        let back = File::from_bytes(ed.finish().unwrap()).unwrap();
        assert_eq!(kept, schema::tables(&back).unwrap(), "{name}: kept reading");
        // An editor opened on a file already read starts from that reading.
        let again = Editor::open(&back).unwrap();
        assert_eq!(again.names().tables, kept, "{name}: seeded reading");
        let fc = fmstore::fields::read_fields(back.bytes(), t).unwrap();
        let x = &fc.fields[&a];
        assert_eq!(x.fb.as_deref(), Some(&[1, 1][..]), "{name}: FB");
        assert!(x.at_create() && x.at_commit(), "{name}: FF00 / FF02");
        assert_eq!(x.side.data, None, "{name}: 0D");
        check(&format!("{name} edited"), &back);
        let tb = schema::tables(&back).unwrap();
        let x = &tb.iter().find(|x| x.id == t).unwrap().fields[&a];
        assert_eq!(
            (x.name.as_str(), x.comment.as_str(), x.auto_data.as_str()),
            ("a2", "c", "")
        );
        assert_eq!(x.range, ("1".into(), "9".into()));
        assert_eq!(x.data_type(), schema::DataType::Text);
    }
    assert!(n >= 3, "{n} files");
}
