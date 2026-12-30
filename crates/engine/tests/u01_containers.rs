//! CNT-D2 R4, R5: the content of a container is the stream `MAIN` names, or
//! the first by its kind, never the preview kept with it; what lies outside
//! the database, previews too, goes with a copy or is named. Entries built
//! here from the rules, no FileMaker file.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::path::{Path, PathBuf};

use calc::Value;
use engine::Database;
use fmp12::containers::{Storage, Stored, set_field_storage};
use fmp12::schema::DataType;
use fmp12::schema_edit::FieldSpec;
use fmstore::containers::{MemDisk, encode_fnam, encode_remo, encode_remote, md5};

const FIX: &str = concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../fmp12/tests/fixtures/secure/plain/sec.fmp12"
);

/// A PNG of 3 × 2 pixels as far as its size goes.
fn png() -> Vec<u8> {
    let mut p = b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR".to_vec();
    p.extend([0, 0, 0, 3, 0, 0, 0, 2, 8, 0, 0, 0, 0]);
    p
}

/// A JPEG of 3 × 2 pixels as far as its size goes.
fn jpeg() -> Vec<u8> {
    let mut p = vec![0xFF, 0xD8, 0xFF, 0xC0, 0, 11, 8, 0, 2, 0, 3, 1, 1, 0x11, 0];
    p.extend([0xFF, 0xD9]);
    p
}

const PDF: &[u8] = b"%PDF-1.4 the whole document";
const TIFF: &[u8] = b"II*\0 the whole picture";

/// An embedded entry: its streams and the name `name`.
fn entry(name: &str, streams: &[(&[u8; 4], &[u8])]) -> Stored {
    let all = streams.iter().map(|(t, b)| (**t, b.to_vec()));
    let fnam = encode_fnam("image", name).unwrap();
    Stored {
        kind: "image".into(),
        name: name.into(),
        streams: all.chain([(*b"FNAM", fnam)]).collect(),
        ..Default::default()
    }
}

/// The same kept outside in `fnd/fE/`: each stream a file of its name.
fn outside(name: &str, content: (&[u8; 4], &[u8]), others: &[(&[u8; 4], &[u8])]) -> Stored {
    let stream = |file: &str, b: &[u8]| encode_remote(b.len() as u64, md5(b), file);
    let mut s = entry(name, &[]);
    let content_stream = stream(name, content.1);
    s.streams.insert(*b"REMO", encode_remo("fnd/fE/"));
    s.streams.insert(*content.0, content_stream);
    s.external_data = Some(content.1.to_vec());
    for (tag, b) in others {
        if tag[0].is_ascii_lowercase() {
            let file = format!("{name}.preview");
            s.streams.insert(**tag, stream(&file, b));
            s.external_previews.insert(**tag, b.to_vec());
        } else {
            s.streams.insert(**tag, b.to_vec());
        }
    }
    s
}

/// The fixture's first table, its field `Photo` in open storage, a field
/// `fC` in the database and one record per entry of `entries`, in `Photo`.
struct Ctn {
    file: fmp12::File,
    db: Database,
    t: u32,
    photo: u32,
    inside: u32,
    recs: Vec<usize>,
}

fn ctn(entries: Vec<Stored>) -> Ctn {
    let plain = fmp12::File::open(FIX).unwrap();
    let secure = Storage::Secure {
        fewer_folders: false,
    };
    let bytes = set_field_storage(&plain, secure, Storage::Open).unwrap();
    let mut file = fmp12::File::from_bytes(bytes).unwrap();
    let mut db = Database::load(&file).unwrap();
    let (t, photo) = (db.tables[0].id, db.tables[0].fields[0].id);
    let spec = FieldSpec::new("fC", DataType::Container);
    let inside = db.add_field(&mut file, t, &spec).unwrap();
    let mut recs = Vec::new();
    for (n, s) in entries.into_iter().enumerate() {
        let r = db.new_record(t).unwrap();
        let id = 0x60 + n as u32;
        db.tables[0].containers.insert(id, s);
        let text = fmstore::containers::Value::Entry(id).text();
        db.set_values(t, r, &[(photo, text)]);
        recs.push(r);
    }
    Ctn {
        file,
        db,
        t,
        photo,
        inside,
        recs,
    }
}

impl Ctn {
    /// Saved into the folder `dir` and opened from there.
    fn saved_to(self, dir: &Path) -> Ctn {
        std::fs::create_dir_all(dir).unwrap();
        let bytes = self.db.save(&self.file).unwrap();
        self.db.write_external_containers(dir).unwrap();
        std::fs::write(dir.join("a.fmp12"), &bytes).unwrap();
        let file = self.file.replaced(bytes).unwrap();
        let mut db = Database::load(&file).unwrap();
        db.read_external_containers(dir);
        Ctn { file, db, ..self }
    }

    fn held(&self, r: usize, f: u32) -> calc::value::Container {
        match self.db.value(self.t, r, f) {
            Value::Container(c) => c,
            v => panic!("{v:?}"),
        }
    }

    fn eval(&self, r: usize, formula: &str) -> String {
        let mut to = self.db.occurrences.iter();
        let to = to.find(|o| o.base_table == self.t).unwrap().id;
        let v = self.db.eval_source(formula, self.t, to, Some(r));
        v.to_text()
    }
}

fn scratch(name: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("basecraft-u01-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}

/// ded2:211: E09, E30, E52 and an animated GIF.
#[test]
fn the_content_is_read_not_its_preview() {
    let dir = scratch("inside");
    let (png, jpeg) = (png(), jpeg());
    let size: &[u8] = &[0, 3, 0, 2];
    let gif = b"GIF89a\x03\0\x02\0 frames";
    let heic = b"\0\0\0\x18ftypheic picture";
    let webp = b"RIFF1234WEBP picture";
    let cases: Vec<(&str, &[u8], Stored)> = vec![
        (
            "doc.pdf",
            PDF,
            entry(
                "doc.pdf",
                &[
                    (b"MAIN", b"PDF "),
                    (b"PDF ", PDF),
                    (b"PNGf", &png),
                    (b"SIZE", size),
                ],
            ),
        ),
        (
            "p.tif",
            TIFF,
            entry(
                "p.tif",
                &[(b"JPEG", &jpeg), (b"SIZE", size), (b"TIFF", TIFF)],
            ),
        ),
        (
            "a.gif",
            gif,
            entry(
                "a.gif",
                &[
                    (b"FRM#", &[0, 4]),
                    (b"GIFf", gif),
                    (b"MAIN", b"GIFf"),
                    (b"SIZE", size),
                ],
            ),
        ),
        (
            "h.heic",
            heic,
            entry("h.heic", &[(b"HEIC", heic), (b"JPEG", &jpeg)]),
        ),
        (
            "w.webp",
            webp,
            entry(
                "w.webp",
                &[(b"JPEG", &jpeg), (b"MAIN", b"WEBP"), (b"WEBP", webp)],
            ),
        ),
        (
            "code.png",
            &png,
            entry(
                "code.png",
                &[(b"BAR#", b"12"), (b"BART", b"\0\x01"), (b"PNGf", &png)],
            ),
        ),
        ("t.txt", b"text", Stored::new("t.txt", b"text".to_vec())),
    ];
    let c = ctn(cases.iter().map(|c| c.2.clone()).collect());
    let mut c = c.saved_to(&dir);
    for (i, (name, data, _)) in cases.iter().enumerate() {
        let r = c.recs[i];
        let held = c.held(r, c.photo);
        assert_eq!((held.name.as_str(), &held.data[..]), (*name, *data));
        assert_eq!(
            c.eval(r, "GetContainerAttribute ( Photo ; \"fileSize\" )"),
            data.len().to_string(),
            "{name}"
        );
        // Copied to another field, and the first one emptied.
        let text = c.db.store_value(c.t, c.inside, &Value::Container(held));
        c.db.set_values(c.t, r, &[(c.inside, text), (c.photo, String::new())]);
    }
    // Shown by the preview, whose size is the content's.
    let r = c.recs[0];
    assert_eq!(c.held(r, c.inside).picture(), png);
    assert_eq!(
        c.eval(r, "GetWidth ( fC ) & \"x\" & GetHeight ( fC )"),
        "3x2"
    );
    let all = c.eval(r, "GetContainerAttribute ( fC ; \"all\" )");
    assert!(all.ends_with("\r\r[Image]\rWidth: 3\rHeight: 2"), "{all:?}");
    assert!(all.contains("Filename: doc.pdf"));

    let c = c.saved_to(&dir);
    for (i, (name, data, _)) in cases.iter().enumerate() {
        let held = c.held(c.recs[i], c.inside);
        assert_eq!((held.name.as_str(), &held.data[..]), (*name, *data));
        // The clean reader too.
        let raw = c.db.tables[0].raw(c.recs[i], c.inside).unwrap();
        let v = fmstore::containers::Value::parse(raw).unwrap();
        let read = fmstore::containers::read(c.file.bytes(), c.t, &v, &MemDisk::default()).unwrap();
        assert_eq!(read.bytes, *data, "{name}");
    }
    let _ = std::fs::remove_dir_all(&dir);
}

/// The files under `dir`, by their path in it.
fn disk(dir: &Path) -> MemDisk {
    let mut all = MemDisk::default();
    for f in ["doc.pdf", "doc.pdf.preview", "photo.jpg"] {
        if let Some(p) = find(dir, f) {
            let rel = p.strip_prefix(dir).unwrap().to_string_lossy();
            let rel = rel.replace('\\', "/");
            all.0.insert(rel, std::fs::read(&p).unwrap());
        }
    }
    all
}

/// ded2:212: E26 and E32, an outside PDF with its preview outside too and a
/// rotated photo, read, taken along by a copy, and named when they cannot.
#[test]
fn what_lies_outside_is_read_and_goes_with_a_copy() {
    let (one, two, three) = (scratch("one"), scratch("two"), scratch("three"));
    let (png, jpeg) = (png(), jpeg());
    let c = ctn(vec![
        outside(
            "doc.pdf",
            (b"pdf ", PDF),
            &[(b"MAIN", b"PDF "), (b"pngF", &png)],
        ),
        outside(
            "photo.jpg",
            (b"jpeg", &jpeg),
            &[
                (b"MAIN", b"JPEG"),
                (b"ROT8", &[0, 6]),
                (b"SIZE", &[0, 3, 0, 2]),
            ],
        ),
    ]);
    let c = c.saved_to(&one);
    let files = ["doc.pdf", "doc.pdf.preview", "photo.jpg"];
    // (The fixture's own container is in secure storage, its file not here.)
    let left = |db: &Database| {
        let mut all = db.containers_left_behind(&three);
        all.retain(|p| p.starts_with("fnd/"));
        all
    };
    let check = |c: &Ctn, dir: &Path| {
        for f in files {
            assert!(find(dir, f).is_some(), "{f}");
        }
        assert_eq!(c.held(c.recs[0], c.photo).data, PDF);
        assert_eq!(c.held(c.recs[0], c.photo).picture(), png);
        assert_eq!(c.held(c.recs[1], c.photo).data, jpeg);
        assert!(left(&c.db).is_empty());
        // Key 04: the embedded tags, in their order, with the files' bytes.
        let ours = c.db.tables[0].containers.values();
        for s in ours.filter(|s| s.external_data.is_some()) {
            assert_eq!(s.uid, Some(s.hash()), "{}", s.name);
        }
    };
    check(&c, &one);
    assert_eq!(
        c.eval(c.recs[0], "GetAsText ( Photo )"),
        "remote:doc.pdf\rPDF :fnd/fE/doc.pdf"
    );
    let c = c.saved_to(&two);
    check(&c, &two);

    // A self-contained copy brings all of them in.
    let bytes = c.file.bytes().to_vec();
    let own = fmstore::copies::self_contained_copy(&bytes, &disk(&two)).unwrap();
    let file = fmp12::File::from_bytes(own).unwrap();
    let db = Database::load(&file).unwrap();
    let store = &db.tables[0].containers;
    let pdf = store.values().find(|s| s.name == "doc.pdf").unwrap();
    assert!(!pdf.streams.contains_key(b"REMO"));
    assert_eq!((pdf.data(), pdf.picture()), (PDF, &png[..]));

    // A file that is gone: said, never silently.
    let gone = find(&two, "photo.jpg").unwrap();
    std::fs::remove_file(gone).unwrap();
    let mut db = Database::load(&c.file).unwrap();
    db.read_external_containers(&two);
    assert!(db.containers_left_behind(&two).is_empty());
    assert_eq!(left(&db), ["fnd/fE/photo.jpg"]);
    // The preview alone.
    std::fs::remove_file(find(&two, "doc.pdf.preview").unwrap()).unwrap();
    db.read_external_containers(&two);
    assert_eq!(left(&db), ["fnd/fE/doc.pdf.preview", "fnd/fE/photo.jpg"]);
    assert_eq!(db.container_in_the_way(&three).unwrap(), None);
    for d in [one, two, three] {
        let _ = std::fs::remove_dir_all(d);
    }
}

/// The file `name` under `dir`.
fn find(dir: &Path, name: &str) -> Option<PathBuf> {
    std::fs::read_dir(dir).ok()?.flatten().find_map(|e| {
        let p = e.path();
        match p.is_dir() {
            true => find(&p, name),
            false => (p.file_name()? == name).then_some(p),
        }
    })
}
