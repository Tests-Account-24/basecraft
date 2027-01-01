//! REC-08 test vectors through BaseCraft's own paths: `Database::
//! insert_file` / `store_value`, `save`, `write_external_containers`,
//! `GetAsText`, then the saved file read back by the clean reader
//! (`fmstore::containers::read_store_of`) and by `Database::load`.
//! The file: the secure-storage fixture (`fmp12/tests/fixtures/secure`)
//! with its field `Photo` set to open storage, plus an embedded field.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use calc::Value;
use engine::Database;
use fmp12::containers::{Storage, set_field_storage};
use fmp12::schema::DataType;
use fmp12::schema_edit::FieldSpec;
use fmstore::containers::{FILE, FNAM, encode_remote, md5, read_store_of, swap_case};

const FIX: &str = concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../fmp12/tests/fixtures/secure/plain/sec.fmp12"
);

/// A 1 × 1 grey PNG, no `pHYs` (so no `DPI_`, as the spec's `p.png`).
const PNG: &str = "89504e470d0a1a0a0000000d4948445200000001000000010800000000\
3a7e9b550000000a4944415478da63600000000200015ee5e6e10000000049454e44ae426082";

fn unhex(s: &str) -> Vec<u8> {
    (0..s.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(&s[i..i + 2], 16).unwrap())
        .collect()
}

#[test]
fn rec08_vectors_round_trip() {
    let out = std::env::temp_dir().join(format!("basecraft-rec08-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&out);
    std::fs::create_dir_all(&out).unwrap();
    let plain = fmp12::File::open(FIX).unwrap();
    let secure = Storage::Secure {
        fewer_folders: false,
    };
    let mut file =
        fmp12::File::from_bytes(set_field_storage(&plain, secure, Storage::Open).unwrap()).unwrap();
    let mut db = Database::load(&file).unwrap();
    let (t, fe) = (db.tables[0].id, db.tables[0].fields[0].id);
    let fc = db
        .add_field(&mut file, t, &FieldSpec::new("fC", DataType::Container))
        .unwrap();
    let hello = b"Hello world".to_vec();
    let png = unhex(PNG);
    let big: Vec<u8> = (0..2306).map(|i| b'a' + (i % 26) as u8).collect();
    let mut recs = Vec::new();
    for (name, data) in [
        ("hello.txt", hello.clone()),
        ("p.png", png.clone()),
        ("big.txt", big.clone()),
        ("hello.txt", hello.clone()),
    ] {
        let r = db.new_record(t).unwrap();
        db.insert_file(t, r, fc, 1, name, data.clone());
        db.insert_file(t, r, fe, 1, name, data);
        recs.push(r);
    }
    // C07: a reference is the two path lines, in either field.
    let r3 = db.new_record(t).unwrap();
    let path = "file:ref.txt\rfilewin:/C:/db/ref.txt";
    for f in [fc, fe] {
        let v = Value::Container(calc::value::Container {
            path: path.into(),
            ..Default::default()
        });
        let text = db.store_value(t, f, &v);
        db.set_values(t, r3, &[(f, text)]);
    }
    // C09: a name outside ASCII.
    let r6 = db.new_record(t).unwrap();
    db.insert_file(t, r6, fe, 1, "é€.txt", b"Hi".to_vec());

    let saved = db.save(&file).unwrap();
    std::fs::write(out.join("sec.fmp12"), &saved).unwrap();
    db.write_external_containers(&out).unwrap();
    let file = file.replaced(saved.clone()).unwrap();
    let mut db = Database::load(&file).unwrap();
    db.read_external_containers(&out);

    let raw = |db: &Database, r: usize, f: u32| db.tables[0].raw(r, f).cloned().unwrap_or_default();
    let id = |s: String| -> u32 {
        // C06: two upper-case hex digits (v1.3 H01), then U+E000.
        let d = s.strip_suffix('\u{E000}').expect("store reference");
        assert_eq!(d.len(), 2, "{s:?}");
        u32::from_str_radix(d, 16).unwrap()
    };
    let store = read_store_of(&saved, t).unwrap();
    let entry = |r: usize, f: u32| &store.entries[&id(raw(&db, r, f))];
    // C01 / C02 / C03: k5 shares k1's entries, counted twice.
    assert_eq!(raw(&db, recs[0], fc), raw(&db, recs[3], fc));
    assert_eq!(raw(&db, recs[0], fe), raw(&db, recs[3], fe));
    assert_ne!(raw(&db, recs[0], fc), raw(&db, recs[0], fe));
    assert_eq!(entry(recs[0], fc).refs, 2);
    assert_eq!(entry(recs[0], fe).refs, 2);
    assert_eq!(entry(recs[0], fc).streams[&FILE], hello);
    // C04: size, MD5 of `Hello world`, name.
    let md5_hello = unhex("3E25960A79DBC69B674CD4EC67A72C62");
    assert_eq!(md5(&hello).to_vec(), md5_hello);
    assert_eq!(
        entry(recs[0], fe).streams[&swap_case(FILE)],
        encode_remote(11, md5(&hello), "hello.txt")
    );
    // C05: big.txt whole after its pieces are joined.
    assert_eq!(entry(recs[2], fc).streams[&FILE], big);
    // C09: FNAM counts characters; the remote name is raw UTF-8.
    let e9 = entry(r6, fe);
    assert!(e9.streams[&FNAM].ends_with(&unhex("0006B35C76742E222E")));
    assert!(
        e9.streams[&swap_case(FILE)].ends_with(&unhex("C3A9E282AC2E74787400")),
        "{:02x?}",
        e9.streams[&swap_case(FILE)]
    );

    // §2.6 / C08: GetAsText of each form.
    let to = db
        .occurrences
        .iter()
        .find(|o| o.base_table == t)
        .unwrap()
        .id;
    let text = |r: usize, f: &str| {
        db.eval_source(&format!("GetAsText ( {f} )"), t, to, Some(r))
            .to_text()
    };
    assert_eq!(text(recs[0], "fC"), "hello.txt");
    assert_eq!(text(recs[1], "fC"), "p.png");
    assert_eq!(
        text(recs[0], "Photo"),
        "remote:hello.txt\rFILE:T/Photo/hello.txt"
    );
    assert_eq!(
        text(recs[1], "Photo"),
        "remote:p.png\rsize:1,1\rPNGf:T/Photo/p.png"
    );
    assert_eq!(text(r3, "fC"), path);
    assert_eq!(text(r3, "Photo"), path);
    // The content is read through (§2.6, Base64Encode of either copy).
    let b64 = |f: &str| {
        db.eval_source(
            &format!("Length ( Base64Encode ( {f} ) )"),
            t,
            to,
            Some(recs[2]),
        )
        .to_text()
    };
    assert_eq!(b64("fC"), b64("Photo"));

    // §2.5: the files on disk, byte for byte; read back the same.
    let base = out.join("Files/sec/T/Photo");
    assert_eq!(std::fs::read(base.join("hello.txt")).unwrap(), hello);
    assert_eq!(std::fs::read(base.join("p.png")).unwrap(), png);
    assert_eq!(std::fs::read(base.join("big.txt")).unwrap(), big);
    assert_eq!(std::fs::read(base.join("é€.txt")).unwrap(), b"Hi");
    let photo = |db: &Database, r: usize| match db.value(t, r, fe) {
        Value::Container(c) => c.data,
        v => panic!("{v:?}"),
    };
    assert_eq!(photo(&db, recs[2]), big);

    // Saved again unchanged: the same store, the same files.
    let again = db.save(&file).unwrap();
    assert_eq!(read_store_of(&again, t).unwrap(), store);
    assert!(db.write_external_containers(&out).unwrap().is_empty());
    std::fs::remove_dir_all(&out).unwrap();
}

/// GetTextFromPDF on an embedded PDF, whose name does not count; « ? »
/// for another file, a text and an empty field.
#[test]
fn text_from_pdf() {
    let mut pdf = b"%PDF-1.4\n".to_vec();
    let mut table = String::from("xref\n0 6\n0000000000 65535 f \n");
    for (i, o) in [
        "<< /Pages 2 0 R >>",
        "<< /Kids [3 0 R] >>",
        "<< /Contents 4 0 R /Resources << /Font << /F 5 0 R >> >> >>",
        "<< /Length 56 >>\nstream\nBT /F 9 Tf 9 50 Td (Hello) Tj 0 -11 Td (\\351t\\351) Tj ET\nendstream",
        "<< /Subtype /Type1 /BaseFont /Helvetica /Encoding /WinAnsiEncoding >>",
    ]
    .iter()
    .enumerate()
    {
        table += &format!("{:010} 00000 n \n", pdf.len());
        pdf.extend(format!("{} 0 obj\n{o}\nendobj\n", i + 1).bytes());
    }
    let at = pdf.len();
    pdf.extend(format!("{table}trailer\n<< /Root 1 0 R >>\nstartxref\n{at}\n%%EOF").bytes());

    let mut file = fmp12::File::from_bytes(fmp12::schema_edit::new_file("Pdf").unwrap()).unwrap();
    let mut db = Database::load(&file).unwrap();
    let t = db.tables[0].id;
    let doc = db
        .add_field(&mut file, t, &FieldSpec::new("Doc", DataType::Container))
        .unwrap();
    let to = db.occurrences[0].id;
    let records: Vec<usize> = [("a.dat", pdf), ("b.pdf", b"Hello".to_vec())]
        .into_iter()
        .map(|(name, data)| {
            let r = db.new_record(t).unwrap();
            db.insert_file(t, r, doc, 1, name, data);
            r
        })
        .collect();
    let empty = db.new_record(t).unwrap();
    let ask = |r: usize, f: &str| db.eval_source(f, t, to, Some(r)).to_text();
    assert_eq!(ask(records[0], "GetTextFromPDF ( Doc )"), "Hello\rété");
    assert_eq!(ask(records[1], "GetTextFromPDF ( Doc )"), "?");
    assert_eq!(ask(empty, "GetTextFromPDF ( Doc )"), "?");
    assert_eq!(ask(empty, "GetTextFromPDF ( \"%PDF-1.4\" )"), "?");
}

/// The secure fixture with `Photo` in open storage and one record whose
/// file `x.bat` is said, by the saved file itself, to lie in `folder`.
fn crafted(folder: &str, payload: &[u8]) -> Database {
    use fmstore::containers::{REMO, encode_remo};
    let plain = fmp12::File::open(FIX).unwrap();
    let secure = Storage::Secure {
        fewer_folders: false,
    };
    let file =
        fmp12::File::from_bytes(set_field_storage(&plain, secure, Storage::Open).unwrap()).unwrap();
    let mut db = Database::load(&file).unwrap();
    let (t, photo) = (db.tables[0].id, db.tables[0].fields[0].id);
    let r = db.new_record(t).unwrap();
    db.insert_file(t, r, photo, 1, "x.bat", payload.to_vec());
    for s in db.tables[0].containers.values_mut() {
        if s.external().is_some_and(|x| x.file == "x.bat") {
            s.streams.insert(REMO, encode_remo(folder));
            s.external_data = None;
        }
    }
    let file = file.replaced(db.save(&file).unwrap()).unwrap();
    let db = Database::load(&file).unwrap();
    let paths: Vec<String> = db.tables[0]
        .containers
        .values()
        .filter_map(|s| s.external()?.path())
        .collect();
    assert_eq!(paths, [format!("{folder}x.bat")], "the crafted file");
    db
}

fn read_files(db: &Database) -> usize {
    let read = |s: &&fmp12::containers::Stored| s.external_data.is_some();
    db.tables[0].containers.values().filter(read).count()
}

fn scratch(name: &str) -> std::path::PathBuf {
    let root = std::path::Path::new(env!("CARGO_TARGET_TMPDIR")).join(name);
    let _ = std::fs::remove_dir_all(&root);
    root
}

/// Opening a file reads external containers only under the database's
/// folder: neither a `../` folder nor an absolute one (a UNC path is one
/// too) taken from the file is read.
#[test]
fn external_container_paths_of_the_file_are_not_read_outside_its_folder() {
    let root = scratch("verif-external-read");
    let payload = b"echo outside\r\n";
    let dir = root.join("pkg/db");
    std::fs::create_dir_all(dir.join("Files/sec")).unwrap();
    for sub in ["pkg/outside", "abs"] {
        std::fs::create_dir_all(root.join(sub)).unwrap();
        std::fs::write(root.join(sub).join("x.bat"), payload).unwrap();
    }
    let absolute =
        format!("{}/", root.join("abs").display()).replace(std::path::MAIN_SEPARATOR, "/");
    let mut got = Vec::new();
    for folder in ["../../../outside/", absolute.as_str()] {
        let mut db = crafted(folder, payload);
        db.read_external_containers(&dir);
        got.push(read_files(&db));
    }
    std::fs::remove_dir_all(&root).unwrap();
    assert_eq!(
        got,
        [0, 0],
        "files read through `../`, through an absolute folder"
    );
}

/// Save As into a folder writes the external containers under that
/// folder only, whatever folder the file names for them.
#[test]
fn external_container_paths_of_the_file_are_not_written_outside_the_chosen_folder() {
    let root = scratch("verif-external-write");
    let payload = b"echo outside\r\n";
    // The package as received: the database, and the payload where the
    // file's `../` folder leads from it.
    let dir = root.join("pkg/db");
    std::fs::create_dir_all(dir.join("Files/sec")).unwrap();
    std::fs::create_dir_all(root.join("pkg/escaped")).unwrap();
    std::fs::write(root.join("pkg/escaped/x.bat"), payload).unwrap();
    let mut db = crafted("../../../escaped/", payload);
    db.read_external_containers(&dir);
    // Save As into `save/chosen`.
    let chosen = root.join("save/chosen");
    std::fs::create_dir_all(&chosen).unwrap();
    let written = db.write_external_containers(&chosen);
    let outside = root.join("save/escaped/x.bat");
    let escaped = std::fs::read(&outside).ok();
    std::fs::remove_dir_all(&root).unwrap();
    assert_eq!(
        escaped.as_deref().map(String::from_utf8_lossy),
        None,
        "written beside the chosen folder, at save/escaped/x.bat; the call gave {written:?}"
    );
}

/// Every file under `root` that is not under `inside`, relative to `root`.
fn files_outside(root: &std::path::Path, inside: &std::path::Path) -> Vec<String> {
    let mut out = Vec::new();
    let mut todo = vec![root.to_path_buf()];
    while let Some(d) = todo.pop() {
        for e in std::fs::read_dir(&d).unwrap().flatten() {
            let p = e.path();
            if p.is_dir() {
                todo.push(p);
            } else if !p.starts_with(inside) {
                let rel = p.strip_prefix(root).unwrap().display().to_string();
                out.push(rel.replace(std::path::MAIN_SEPARATOR, "/"));
            }
        }
    }
    out.sort();
    out
}

/// A file a script puts in an open-storage container (Set Field with
/// Base64Decode ( data ; name )) is written, at the next save, under the
/// database's folder only: neither the base folder the file names
/// (`../`, absolute) nor a name holding `../` leads out of it.
#[test]
fn a_container_set_by_a_calculation_is_not_written_outside_the_database_folder() {
    let root = scratch("verif-external-setfield");
    let absolute =
        format!("{}/", root.join("abs").display()).replace(std::path::MAIN_SEPARATOR, "/");
    let cases = [
        (Some("../startup/"), "x.cmd"),
        (Some(absolute.as_str()), "x.cmd"),
        // The fixture's own base folder (`Files/sec/`), then Table/Field/.
        (None, "../../../../../named/x.cmd"),
    ];
    let mut got = Vec::new();
    for (i, (folder, name)) in cases.into_iter().enumerate() {
        let dir = root.join(format!("pkg{i}/db"));
        std::fs::create_dir_all(&dir).unwrap();
        let plain = fmp12::File::open(FIX).unwrap();
        let secure = Storage::Secure {
            fewer_folders: false,
        };
        let mut bytes = set_field_storage(&plain, secure, Storage::Open).unwrap();
        if folder.is_some() {
            let lay = fmstore::update::Layout::default();
            fmstore::containers::set_base_folder(&mut bytes, folder, lay).unwrap();
        }
        // The file as received, opened from `dir`.
        let file = fmp12::File::from_bytes(bytes).unwrap();
        let mut db = Database::load(&file).unwrap();
        assert_eq!(db.base_folder, folder.unwrap_or("Files/sec/"), "case {i}");
        let (t, photo, to) = (
            db.tables[0].id,
            db.tables[0].fields[0].id,
            db.occurrences[0].id,
        );
        let r = db.new_record(t).unwrap();
        // "echo outside" in Base64.
        let calc = format!("Base64Decode ( \"ZWNobyBvdXRzaWRl\" ; \"{name}\" )");
        let v = db.eval_source(&calc, t, to, Some(r));
        let text = db.store_value(t, photo, &v);
        db.set_values(t, r, &[(photo, text)]);
        let written = db.write_external_containers(&dir).map(|w| w.len());
        got.push((files_outside(&root, &dir), written.ok()));
    }
    std::fs::remove_dir_all(&root).unwrap();
    let none: Vec<(Vec<String>, Option<usize>)> = Vec::new();
    let outside: Vec<_> = got.into_iter().filter(|g| !g.0.is_empty()).collect();
    assert_eq!(
        outside, none,
        "files written outside the database's folder (and the count the save gave)"
    );
}

/// A file inserted into a global container field is still there after a
/// save and a reopen, as one inserted into a record's field is.
#[test]
fn a_file_in_a_global_container_survives_a_save() {
    let mut file = fmp12::File::from_bytes(fmp12::schema_edit::new_file("Items").unwrap()).unwrap();
    let mut db = Database::load(&file).unwrap();
    let t = db.tables[0].id;
    let mut logo = FieldSpec::new("gLogo", DataType::Container);
    logo.storage.global = true;
    let logo = db.add_field(&mut file, t, &logo).unwrap();
    let pic = db
        .add_field(&mut file, t, &FieldSpec::new("Pic", DataType::Container))
        .unwrap();
    let file = fmp12::File::from_bytes(db.save(&file).unwrap()).unwrap();
    let mut db = Database::load(&file).unwrap();
    let r = db.new_record(t).unwrap();
    db.insert_file(t, r, pic, 1, "a.txt", b"of a record".to_vec());
    db.insert_file(t, r, logo, 1, "logo.txt", b"of the global".to_vec());
    let files = |db: &Database| -> Vec<String> {
        let all = db.table(t).unwrap().containers.values();
        let mut v: Vec<_> = all
            .map(|s| String::from_utf8_lossy(s.data()).into_owned())
            .collect();
        v.sort();
        v
    };
    assert_eq!(files(&db), ["of a record", "of the global"]);
    let reference = db.table(t).unwrap().globals[&logo].clone();
    let file = fmp12::File::from_bytes(db.save(&file).unwrap()).unwrap();
    let db = Database::load(&file).unwrap();
    assert_eq!(
        db.table(t).unwrap().globals.get(&logo),
        Some(&reference),
        "the global still refers to its file"
    );
    assert_eq!(
        files(&db),
        ["of a record", "of the global"],
        "the files of the table's store after save and reopen"
    );
}

/// A 17 MB file inserted into an embedded container field comes back
/// whole after a save and a reopen.
#[test]
fn a_large_embedded_container_file_is_read_back_whole() {
    let mut file = fmp12::File::from_bytes(fmp12::schema_edit::new_file("Items").unwrap()).unwrap();
    let mut db = Database::load(&file).unwrap();
    let t = db.tables[0].id;
    let pic = db
        .add_field(&mut file, t, &FieldSpec::new("Pic", DataType::Container))
        .unwrap();
    let file = fmp12::File::from_bytes(db.save(&file).unwrap()).unwrap();
    let mut db = Database::load(&file).unwrap();
    let r = db.new_record(t).unwrap();
    let data: Vec<u8> = (0..17_000_000u32).map(|i| (i % 251) as u8).collect();
    db.insert_file(t, r, pic, 1, "big.bin", data.clone());
    let file = fmp12::File::from_bytes(db.save(&file).unwrap()).unwrap();
    let db = Database::load(&file).unwrap();
    let all = &db.table(t).unwrap().containers;
    assert_eq!(all.len(), 1);
    let back = all.values().next().unwrap().data();
    assert_eq!(back.len(), data.len(), "bytes read back");
    assert!(back[..] == data[..], "the same bytes");
}

/// A base folder elsewhere on the disk: used once the user agreed to it.
/// Without that nothing is read or written there, the links stay, and a
/// file inserted meanwhile is kept in the database.
#[test]
fn a_base_folder_elsewhere_is_used_only_when_agreed_to() {
    let root = scratch("fix-agreed-folder");
    let (dir, elsewhere) = (root.join("db"), root.join("elsewhere"));
    std::fs::create_dir_all(&dir).unwrap();
    let base = format!("{}/", elsewhere.display()).replace(std::path::MAIN_SEPARATOR, "/");
    let plain = fmp12::File::open(FIX).unwrap();
    let secure = Storage::Secure {
        fewer_folders: false,
    };
    let mut bytes = set_field_storage(&plain, secure, Storage::Open).unwrap();
    let lay = fmstore::update::Layout::default();
    fmstore::containers::set_base_folder(&mut bytes, Some(&base), lay).unwrap();
    let mut file = fmp12::File::from_bytes(bytes).unwrap();
    let mut db = Database::load(&file).unwrap();
    let (t, photo) = (db.tables[0].id, db.tables[0].fields[0].id);
    let agreed = db.container_base(&dir);
    let mut insert = |db: &mut Database, name: &str| {
        let r = db.new_record(t).unwrap();
        db.insert_file(t, r, photo, 1, name, name.as_bytes().to_vec());
        file = file.replaced(db.save(&file).unwrap()).unwrap();
        let written = db.write_external_containers(&dir).unwrap().len();
        (Database::load(&file).unwrap(), written)
    };
    let data = |db: &Database, name: &str| {
        let all = &db.tables[0].containers;
        let s = all.values().find(|s| s.name == name).unwrap();
        (s.external().is_some(), s.data().to_vec())
    };
    // Agreed to: written there, and read again.
    db.container_folders = vec![agreed.clone()];
    db.read_external_containers(&dir);
    let (mut db, written) = insert(&mut db, "a.txt");
    assert_eq!(written, 1);
    assert_eq!(files_outside(&root, &dir).len(), 1);
    // Opened without it: the folder to ask about, nothing read.
    let ask = db.outside_container_folders(&dir);
    assert!(ask.iter().eq([&agreed]), "{ask:?}");
    db.read_external_containers(&dir);
    assert_eq!(data(&db, "a.txt"), (true, vec![]));
    let (mut db, written) = insert(&mut db, "b.txt");
    assert_eq!(written, 0);
    assert_eq!(files_outside(&root, &dir).len(), 1);
    assert_eq!(data(&db, "b.txt"), (false, b"b.txt".to_vec()));
    // Agreed to later: the link was not lost.
    db.container_folders = vec![agreed];
    db.read_external_containers(&dir);
    assert!(db.outside_container_folders(&dir).is_empty());
    assert_eq!(data(&db, "a.txt"), (true, b"a.txt".to_vec()));
    std::fs::remove_dir_all(&root).unwrap();
}

/// CNT-D1 R6: each file outside is looked for under the base folder its
/// entry names, which the user agrees to like the first; one the database
/// does not have finds nothing, and the entries are kept as they are.
#[test]
fn a_file_is_read_under_its_own_base_folder() {
    use fmstore::tree::ItemKey;
    let root = scratch("fix-second-base");
    let (dir, elsewhere) = (root.join("db"), root.join("elsewhere"));
    std::fs::create_dir_all(&dir).unwrap();
    let second = format!("{}/", elsewhere.display()).replace(std::path::MAIN_SEPARATOR, "/");
    let plain = fmp12::File::open(FIX).unwrap();
    for storage in [
        Storage::Open,
        Storage::Secure {
            fewer_folders: true,
        },
    ] {
        let mut bytes = set_field_storage(&plain, storage, Storage::Open).unwrap();
        let lay = fmstore::update::Layout::default();
        fmstore::containers::set_base_folder(&mut bytes, Some("first/"), lay).unwrap();
        // The second base folder's entry, `00000001`.
        let entry = vec![vec![38], vec![5], vec![0, 0, 0, 1]];
        let text = [entry.clone(), vec![vec![16]]].concat();
        let text_key = ItemKey::value(text);
        let value = fmstore::text::encode_text(&second);
        fmstore::update::put(&mut bytes, text_key, value, lay).unwrap();
        let mut file = fmp12::File::from_bytes(bytes).unwrap();
        let mut db = Database::load(&file).unwrap();
        assert_eq!(db.open_folders.other_bases, [(1, second.clone())].into());
        let (t, photo) = (db.tables[0].id, db.tables[0].fields[0].id);
        db.read_external_containers(&dir);
        for name in ["a.txt", "lost.txt"] {
            let r = db.new_record(t).unwrap();
            db.insert_file(t, r, photo, 1, name, name.as_bytes().to_vec());
        }
        // As FileMaker names them: base folder 1, and one the file lacks.
        for s in db.tables[0].containers.values_mut() {
            let id = match s.name.as_str() {
                "a.txt" => 1,
                _ => 7,
            };
            if let Some(remo) = s.streams.get_mut(b"REMO") {
                remo[4] = id;
            }
        }
        let own = |db: &mut Database, folder: &str| {
            db.container_folders = vec![db.container_base(&dir).join(folder)];
        };
        own(&mut db, "../../elsewhere");
        file = file.replaced(db.save(&file).unwrap()).unwrap();
        let _ = db.write_external_containers(&dir);
        assert_eq!(files_outside(&root, &dir).len(), 1, "{storage:?}");
        let mut db = Database::load(&file).unwrap();
        let data = |db: &Database, name: &str| {
            let all = &db.tables[0].containers;
            all.values().find(|s| s.name == name).unwrap().clone()
        };
        // Not agreed to: asked for, and nothing read.
        db.read_external_containers(&dir);
        assert!(data(&db, "a.txt").data().is_empty());
        assert_eq!(db.outside_container_folders(&dir).len(), 1);
        own(&mut db, "../../elsewhere");
        assert!(db.outside_container_folders(&dir).is_empty());
        db.read_external_containers(&dir);
        assert_eq!(data(&db, "a.txt").data(), b"a.txt", "{storage:?}");
        assert!(data(&db, "lost.txt").data().is_empty());
        let again = Database::load(&file.replaced(db.save(&file).unwrap()).unwrap()).unwrap();
        for name in ["a.txt", "lost.txt"] {
            assert_eq!(data(&again, name).streams, data(&db, name).streams);
        }
        std::fs::remove_dir_all(&elsewhere).unwrap();
    }
    std::fs::remove_dir_all(&root).unwrap();
}

/// REC-08 v1.10 §2.5.1 (X03–X13): a file outside goes with the last record
/// that holds it, or when that one's container is emptied, and the empty
/// folders with it, in open and in secure storage. One that somebody
/// changed since stays.
#[test]
fn files_nothing_holds_are_deleted() {
    for storage in [
        Storage::Open,
        Storage::Secure {
            fewer_folders: false,
        },
    ] {
        let secure = storage != Storage::Open;
        let dir = scratch(&format!("fix-unused-{secure}"));
        let plain = fmp12::File::open(FIX).unwrap();
        let from = Storage::Secure {
            fewer_folders: false,
        };
        let bytes = set_field_storage(&plain, from, storage).unwrap();
        let mut file = fmp12::File::from_bytes(bytes).unwrap();
        let mut db = Database::load(&file).unwrap();
        let (t, f) = (db.tables[0].id, db.tables[0].fields[0].id);
        let all: Vec<usize> = (0..db.tables[0].records.len()).collect();
        db.delete_records(t, &all);
        let write = |db: &mut Database, file: &mut fmp12::File| {
            *file = file.replaced(db.save(file).unwrap()).unwrap();
            db.write_external_containers(&dir).unwrap();
            db.containers_placed();
            db.delete_unused_container_files(file, &dir).unwrap();
            files(&dir)
        };
        for (name, data) in [("one.txt", "1"), ("two.txt", "2"), ("two.txt", "2")] {
            let r = db.new_record(t).unwrap();
            db.insert_file(t, r, f, 1, name, data.into());
        }
        assert_eq!(write(&mut db, &mut file).len(), 2, "{storage:?}");
        // The file as opened again: nothing was read from the folder yet.
        db = Database::load(&file).unwrap();
        // One of the two that share a file.
        db.delete_records(t, &[2]);
        assert_eq!(write(&mut db, &mut file).len(), 2, "{storage:?}");
        db.delete_records(t, &[0]);
        let left = write(&mut db, &mut file);
        assert_eq!(left.len(), 1, "{storage:?}");
        assert!(secure || left[0].ends_with("two.txt"), "{left:?}");
        // The last one is emptied.
        db.set_values(t, 0, &[(f, String::new())]);
        assert!(write(&mut db, &mut file).is_empty(), "{storage:?}");
        assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 0, "{storage:?}");
        // It does not come back, and can be inserted again.
        assert!(write(&mut db, &mut file).is_empty(), "{storage:?}");
        db.insert_file(t, 0, f, 1, "two.txt", b"2".to_vec());
        let there = write(&mut db, &mut file);
        assert_eq!(there.len(), 1, "{storage:?}");
        // Somebody wrote another content there.
        std::fs::write(&there[0], "theirs").unwrap();
        db.delete_records(t, &[0]);
        assert_eq!(write(&mut db, &mut file), there, "{storage:?}");
        std::fs::remove_dir_all(&dir).unwrap();
    }
}

/// The files in `dir` and its folders.
fn files(dir: &std::path::Path) -> Vec<std::path::PathBuf> {
    let mut out = Vec::new();
    for e in std::fs::read_dir(dir).unwrap() {
        let p = e.unwrap().path();
        match p.is_dir() {
            true => out.extend(files(&p)),
            false => out.push(p),
        }
    }
    out.sort();
    out
}
