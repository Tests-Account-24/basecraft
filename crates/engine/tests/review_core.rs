//! Round trips that try to lose what the user has: container files,
//! values and links, over random saves, deletions and schema edits.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::collections::BTreeMap;

use calc::Value;
use engine::Database;
use fmp12::File;
use fmp12::containers::{Storage, set_field_storage};
use fmp12::schema::DataType;
use fmp12::schema_edit::{FieldSpec, new_file};

/// xorshift: a fixed seed, so that a failure comes again.
struct Rng(u64);
impl Rng {
    fn next(&mut self, n: u64) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0 % n
    }
    fn bytes(&mut self, n: usize) -> Vec<u8> {
        (0..n).map(|_| self.next(256) as u8).collect()
    }
}

fn data(db: &Database, t: u32, r: usize, f: u32, rep: u32) -> Vec<u8> {
    match db.value_rep(t, r, f, rep) {
        Value::Container(c) => c.data,
        _ => Vec::new(),
    }
}

fn container(name: &str, reps: u16, global: bool) -> FieldSpec {
    let mut s = FieldSpec::new(name, DataType::Container);
    s.storage.repetitions = reps;
    s.storage.global = global;
    s
}

/// Files of every size around the forms of a store's keys and values.
#[test]
fn container_files_of_every_size_come_back() {
    let mut file = File::from_bytes(new_file("Items").unwrap()).unwrap();
    let mut db = Database::load(&file).unwrap();
    let t = db.tables[0].id;
    let f = db
        .add_field(&mut file, t, &container("Pic", 1, false))
        .unwrap();
    let mut rng = Rng(7);
    let mut sizes = vec![
        1, 2, 999, 1000, 1001, 126_000, 127_000, 127_001, 128_000, 128_004,
    ];
    for last in [0, 1, 2, 4, 9, 256] {
        // The last slice around the first 3-byte key (16 512).
        sizes.push(16_511_000 + last);
        sizes.push(16_512_000 + last);
    }
    let all: Vec<Vec<u8>> = sizes.iter().map(|n| rng.bytes(*n)).collect();
    for part in all.chunks(8) {
        let mut db = Database::load(&file).unwrap();
        for d in part {
            let r = db.new_record(t).unwrap();
            db.insert_file(t, r, f, 1, "x.bin", d.clone());
        }
        let saved = File::from_bytes(db.save(&file).unwrap()).unwrap();
        // A first one goes, the others stay, over a second save.
        let mut db = Database::load(&saved).unwrap();
        db.tables[0].records.remove(0);
        let saved = File::from_bytes(db.save(&saved).unwrap()).unwrap();
        let db = Database::load(&saved).unwrap();
        for (r, d) in part[1..].iter().enumerate() {
            assert!(data(&db, t, r, f, 1) == *d, "{} bytes", d.len());
        }
        assert_eq!(db.tables[0].containers.len(), part.len() - 1);
    }
}

/// Random insertions, clearings, deletions, renames, saves and openings of
/// record, repeating and global containers, embedded, open and secure:
/// each value stays what was last put there.
#[test]
fn containers_survive_a_random_life() {
    let secure = Storage::Secure {
        fewer_folders: false,
    };
    for seed in 1..=8 {
        let mut rng = Rng(seed * 7919);
        let dir = std::path::Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!("life-{seed}"));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        // `Photo` (open or secure) comes from the fixture.
        let fix = concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../fmp12/tests/fixtures/secure/plain/sec.fmp12"
        );
        let mut file = File::open(fix).unwrap();
        if seed % 2 == 0 {
            let b = set_field_storage(&file, secure, Storage::Open).unwrap();
            file = File::from_bytes(b).unwrap();
        }
        let mut db = Database::load(&file).unwrap();
        let (t, photo) = (db.tables[0].id, db.tables[0].fields[0].id);
        while !db.tables[0].records.is_empty() {
            db.tables[0].records.remove(0);
        }
        let pic = db
            .add_field(&mut file, t, &container("Pic", 3, false))
            .unwrap();
        let logo = db
            .add_field(&mut file, t, &container("Logo", 3, true))
            .unwrap();
        db.read_external_containers(&dir);
        let mut want: BTreeMap<(u32, u32, u32), Vec<u8>> = BTreeMap::new();
        for step in 0..120 {
            let n = db.tables[0].records.len();
            match rng.next(10) {
                0 | 1 => drop(db.new_record(t).unwrap()),
                2 if n > 1 => {
                    let r = rng.next(n as u64) as usize;
                    let id = db.tables[0].records[r].id;
                    db.tables[0].records.remove(r);
                    want.retain(|k, _| k.0 != id);
                }
                3 => {
                    let f = [photo, pic, logo][rng.next(3) as usize];
                    db.edit_schema(&mut file, |ed| {
                        ed.rename_field(t, f, &format!("F{f} {step}"))
                    })
                    .unwrap();
                }
                4 | 5 => {
                    let bytes = db.save(&file).unwrap();
                    file = file.replaced(bytes).unwrap();
                    db.write_external_containers(&dir).unwrap();
                    db = Database::load(&file).unwrap();
                    db.read_external_containers(&dir);
                }
                _ if n > 0 => {
                    let r = rng.next(n as u64) as usize;
                    let (f, reps) = [(photo, 1), (pic, 3), (logo, 3)][rng.next(3) as usize];
                    let rep = 1 + rng.next(reps) as u32;
                    let id = if f == logo {
                        0
                    } else {
                        db.tables[0].records[r].id
                    };
                    if rng.next(4) == 0 {
                        db.set_values(t, r, &[(engine::rep_key(f, rep), String::new())]);
                        want.remove(&(id, f, rep));
                        continue;
                    }
                    let len = [3, 40, 1000, 5000][rng.next(4) as usize];
                    let d = rng.bytes(len);
                    let name = ["a.txt", "b.png", "é.bin"][rng.next(3) as usize];
                    db.insert_file(t, r, f, rep, name, d.clone());
                    want.insert((id, f, rep), d);
                }
                _ => {}
            }
            for ((id, f, rep), d) in &want {
                let recs = &db.tables[0].records;
                let r = recs.iter().position(|r| *id == 0 || r.id == *id).unwrap();
                let got = data(&db, t, r, *f, *rep);
                assert!(got == *d, "seed {seed} step {step}: {id} {f} {rep}");
            }
        }
        std::fs::remove_dir_all(&dir).unwrap();
    }
}

/// A container in a repetition the field no longer shows keeps its file:
/// the field given its repetitions back shows it again.
#[test]
fn a_hidden_repetition_keeps_its_file() {
    let mut file = File::from_bytes(new_file("Items").unwrap()).unwrap();
    let mut db = Database::load(&file).unwrap();
    let t = db.tables[0].id;
    let f = db
        .add_field(&mut file, t, &container("Pic", 3, false))
        .unwrap();
    let words = |reps| {
        let mut s = FieldSpec::new("Words", DataType::Text);
        s.storage.repetitions = reps;
        s
    };
    let w = db.add_field(&mut file, t, &words(3)).unwrap();
    let r = db.new_record(t).unwrap();
    db.set_values(t, r, &[(engine::rep_key(w, 2), "kept".into())]);
    db.insert_file(t, r, f, 1, "a.txt", b"one".to_vec());
    db.insert_file(t, r, f, 3, "c.txt", b"three".to_vec());
    file = file.replaced(db.save(&file).unwrap()).unwrap();
    let mut db = Database::load(&file).unwrap();
    db.edit_schema(&mut file, |ed| {
        ed.set_field(t, w, &words(1))?;
        ed.set_field(t, f, &container("Pic", 1, false))
    })
    .unwrap();
    file = file.replaced(db.save(&file).unwrap()).unwrap();
    let mut db = Database::load(&file).unwrap();
    // The store changes: written again.
    let r2 = db.new_record(t).unwrap();
    db.insert_file(t, r2, f, 1, "b.txt", b"two".to_vec());
    file = file.replaced(db.save(&file).unwrap()).unwrap();
    let mut db = Database::load(&file).unwrap();
    db.edit_schema(&mut file, |ed| {
        ed.set_field(t, w, &words(3))?;
        ed.set_field(t, f, &container("Pic", 3, false))
    })
    .unwrap();
    file = file.replaced(db.save(&file).unwrap()).unwrap();
    let db = Database::load(&file).unwrap();
    assert_eq!(data(&db, t, 0, f, 1), b"one");
    assert_eq!(data(&db, t, 1, f, 1), b"two");
    assert_eq!(db.value_rep(t, 0, w, 2).to_text(), "kept");
    assert_eq!(String::from_utf8_lossy(&data(&db, t, 0, f, 3)), "three");
}

/// BaseCraft 0.1.2 dropped the file of a global container at a save and
/// kept its reference: a file inserted since is not shown in its place.
#[test]
fn a_new_file_never_answers_an_old_reference() {
    let mut file = File::from_bytes(new_file("Items").unwrap()).unwrap();
    let mut db = Database::load(&file).unwrap();
    let t = db.tables[0].id;
    let logo = db
        .add_field(&mut file, t, &container("Logo", 1, true))
        .unwrap();
    let pic = db
        .add_field(&mut file, t, &container("Pic", 1, false))
        .unwrap();
    let r = db.new_record(t).unwrap();
    db.insert_file(t, r, logo, 1, "logo.txt", b"logo".to_vec());
    // As 0.1.2 left it.
    db.tables[0].containers.clear();
    file = file.replaced(db.save(&file).unwrap()).unwrap();
    let mut db = Database::load(&file).unwrap();
    db.insert_file(t, 0, pic, 1, "pic.txt", b"pic".to_vec());
    assert_eq!(data(&db, t, 0, pic, 1), b"pic");
    assert_eq!(data(&db, t, 0, logo, 1), b"");
}

/// The folders the user agreed to are still his after a schema change: a
/// file inserted then goes there, and the save does not fail.
#[test]
fn agreed_folders_stay_after_a_schema_change() {
    let root = std::path::Path::new(env!("CARGO_TARGET_TMPDIR")).join("agreed-schema");
    let _ = std::fs::remove_dir_all(&root);
    let (dir, elsewhere) = (root.join("db"), root.join("elsewhere"));
    std::fs::create_dir_all(&dir).unwrap();
    let fix = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../fmp12/tests/fixtures/secure/plain/sec.fmp12"
    );
    let secure = Storage::Secure {
        fewer_folders: false,
    };
    let mut bytes = set_field_storage(&File::open(fix).unwrap(), secure, Storage::Open).unwrap();
    let base = format!("{}/", elsewhere.display()).replace(std::path::MAIN_SEPARATOR, "/");
    fmstore::containers::set_base_folder(&mut bytes, Some(&base), Default::default()).unwrap();
    let mut file = File::from_bytes(bytes).unwrap();
    let mut db = Database::load(&file).unwrap();
    let (t, photo) = (db.tables[0].id, db.tables[0].fields[0].id);
    // As `--container-folder` may give it.
    db.container_folders = vec![root.join("db/../elsewhere")];
    db.read_external_containers(&dir);
    let r = db.new_record(t).unwrap();
    db.insert_file(t, r, photo, 1, "a.txt", b"first".to_vec());
    db.add_field(&mut file, t, &FieldSpec::new("Note", DataType::Text))
        .unwrap();
    let r = db.new_record(t).unwrap();
    db.insert_file(t, r, photo, 1, "b.txt", b"second".to_vec());
    db.save(&file).unwrap();
    let written = db.write_external_containers(&dir);
    assert_eq!(written.map(|w| w.len()).map_err(|e| e.to_string()), Ok(2));
    std::fs::remove_dir_all(&root).unwrap();
}

/// A stored result kept through a rename, and evaluated again when the
/// formula itself changes, in the same edit as a rename too.
#[test]
fn a_changed_formula_is_evaluated_whatever_is_renamed() {
    let mut file = File::from_bytes(new_file("T").unwrap()).unwrap();
    let mut db = Database::load(&file).unwrap();
    let t = db.tables[0].id;
    let num = |n: &str| FieldSpec::new(n, DataType::Number);
    let a = db.add_field(&mut file, t, &num("A")).unwrap();
    let b = db.add_field(&mut file, t, &num("B")).unwrap();
    let calc = |f: &str| FieldSpec {
        field_type: fmp12::schema_edit::FieldType::Calculated {
            formula: f.into(),
            stored: true,
            context: None,
            skip_empty: false,
        },
        ..FieldSpec::new("C", DataType::Number)
    };
    let c = db.add_field(&mut file, t, &calc("A + 1")).unwrap();
    let d = db
        .add_field(
            &mut file,
            t,
            &FieldSpec {
                name: "D".into(),
                ..calc("C * 10")
            },
        )
        .unwrap();
    let r = db.new_record(t).unwrap();
    db.set_values(t, r, &[(a, "5".into()), (b, "7".into())]);
    file = file.replaced(db.save(&file).unwrap()).unwrap();
    let mut db = Database::load(&file).unwrap();
    let v = |db: &Database, f: u32| db.value(t, 0, f).to_text();
    assert_eq!((v(&db, c), v(&db, d)), ("6".into(), "60".into()));
    db.edit_schema(&mut file, |ed| ed.set_field(t, c, &calc("B + 1")))
        .unwrap();
    assert_eq!((v(&db, c), v(&db, d)), ("8".into(), "80".into()));
    // Renamed and changed at once: the new text means another field.
    db.edit_schema(&mut file, |ed| {
        ed.rename_field(t, b, "X")?;
        ed.rename_field(t, a, "B")?;
        ed.set_field(t, c, &calc("B + 1"))
    })
    .unwrap();
    assert_eq!((v(&db, c), v(&db, d)), ("6".into(), "60".into()));
    db.edit_schema(&mut file, |ed| ed.rename_field(t, a, "Z"))
        .unwrap();
    assert_eq!((v(&db, c), v(&db, d)), ("6".into(), "60".into()));
    db.set_values(t, 0, &[(a, "9".into())]);
    file = file.replaced(db.save(&file).unwrap()).unwrap();
    let db = Database::load(&file).unwrap();
    assert_eq!((v(&db, c), v(&db, d)), ("10".into(), "100".into()));
}

/// A value Excel writes with a double's 17 digits is the decimal typed;
/// other numbers keep their digits, and never their value changes.
#[test]
fn excel_numbers_keep_their_value() {
    use fmstore::fields::DataType as Typed;
    use fmstore::xlsx::{XCell, import_text};
    let loc = fmlocale::en_us();
    let text = |v: &str, ty| import_text(&XCell::Num(v.into()), ty, loc);
    let mut rng = Rng(99);
    for i in 0..200_000 {
        let digits = 1 + rng.next(15) as u32;
        let n = rng.next(10u64.pow(digits)) as f64;
        let typed: f64 = format!("{n}e-{}", rng.next(18)).parse().unwrap();
        let typed = if i % 3 == 0 { -typed } else { typed };
        // As Excel: 17 significant digits, plain or with an exponent.
        let e = format!("{typed:.16e}");
        let (m, x) = e.split_once('e').unwrap();
        let x: i32 = x.parse().unwrap();
        let written = if (-5..16).contains(&x) {
            let p = usize::try_from(16 - x).unwrap();
            let s = format!("{typed:.p$}");
            if s.contains('.') {
                s.trim_end_matches('0').trim_end_matches('.').to_string()
            } else {
                s
            }
        } else {
            format!("{}E{x:+}", m.trim_end_matches('0').trim_end_matches('.'))
        };
        for ty in [Typed::Number, Typed::Text] {
            let got = text(&written, ty);
            assert_eq!(got.parse::<f64>().unwrap(), typed, "{written} {got}");
            assert!(got.len() <= written.len(), "{written} {got}");
        }
    }
    for v in [
        "0",
        "-0",
        "12345678901234567890",
        "1E+300",
        "-1.5",
        "0.5",
        "44197",
    ] {
        assert_eq!(text(v, Typed::Number), v);
    }
}

/// Values of every length, typed, emptied and typed again over saves and
/// openings, are those last typed: nothing emptied comes back.
#[test]
fn values_survive_a_random_life() {
    for seed in 1..=3 {
        let mut rng = Rng(seed * 104_729);
        let mut file = File::from_bytes(new_file("Items").unwrap()).unwrap();
        let mut db = Database::load(&file).unwrap();
        let t = db.tables[0].id;
        let mut fields = Vec::new();
        for n in 0..6 {
            let mut s = FieldSpec::new(&format!("F{n}"), DataType::Text);
            s.storage.repetitions = [1, 3, 200][n % 3];
            fields.push((
                db.add_field(&mut file, t, &s).unwrap(),
                s.storage.repetitions,
            ));
        }
        let mut want: BTreeMap<(u32, u32), String> = BTreeMap::new();
        for _ in 0..5 {
            db.new_record(t).unwrap();
        }
        for step in 0..40 {
            for _ in 0..4 {
                let r = rng.next(5) as usize;
                let (f, reps) = fields[rng.next(6) as usize];
                let key = engine::rep_key(f, 1 + rng.next(reps.into()) as u32);
                let len = [0, 0, 1, 5, 300, 999, 1001, 40_000][rng.next(8) as usize];
                let c = ['a', 'é', '\r', '漢'][rng.next(4) as usize];
                let text: String = std::iter::repeat_n(c, len).collect();
                db.set_values(t, r, &[(key, text.clone())]);
                want.insert((db.tables[0].records[r].id, key), text);
            }
            file = file.replaced(db.save(&file).unwrap()).unwrap();
            if rng.next(2) == 0 {
                db = Database::load(&file).unwrap();
            }
            let back = Database::load(&file).unwrap();
            for ((id, key), v) in &want {
                let r = back.tables[0].records.iter().find(|r| r.id == *id).unwrap();
                let got = r.values.get(key).map_or("", String::as_str);
                assert!(got == v, "seed {seed} step {step}: {id} {key}");
            }
        }
    }
}
