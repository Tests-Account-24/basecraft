//! CNT-D2 R4: a HEIC or a TIFF kept in the database has beside it the JPEG
//! that shows it, made by the application's system
//! ([`engine::set_previews`]). Entries built here from the rules, no
//! FileMaker file.

#![allow(clippy::unwrap_used, clippy::panic)]

use std::sync::atomic::{AtomicUsize, Ordering};

use calc::Value;
use calc::value::Container;
use engine::Database;
use fmp12::containers::{Storage, set_field_storage};
use fmp12::schema::DataType;
use fmp12::schema_edit::FieldSpec;

const FIX: &str = concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../fmp12/tests/fixtures/secure/plain/sec.fmp12"
);

/// A JPEG of `w` × 2 pixels as far as its size goes.
fn jpeg(w: u8) -> Vec<u8> {
    let mut p = vec![0xFF, 0xD8, 0xFF, 0xC0, 0, 11, 8, 0, 2, 0, w, 1, 1, 0x11, 0];
    p.extend([0xFF, 0xD9]);
    p
}

/// How often the system was asked for a JPEG.
static ASKED: AtomicUsize = AtomicUsize::new(0);

/// The system reads every picture but a broken one.
fn system(picture: &[u8]) -> Option<Vec<u8>> {
    ASKED.fetch_add(1, Ordering::Relaxed);
    (!picture.ends_with(b"broken")).then(|| jpeg(3))
}

/// The streams of the entry that the value of `field` refers to.
fn streams(db: &Database, record: usize, field: u32) -> Vec<String> {
    let raw = db.tables[0].raw(record, field).unwrap();
    let Some(fmstore::containers::Value::Entry(id)) = fmstore::containers::Value::parse(raw) else {
        panic!("{raw:?}");
    };
    let tags = db.tables[0].containers[&id].streams.keys();
    tags.map(|t| String::from_utf8_lossy(t).into()).collect()
}

fn held(db: &Database, record: usize, field: u32) -> Container {
    match db.value(db.tables[0].id, record, field) {
        Value::Container(c) => c,
        v => panic!("{v:?}"),
    }
}

#[test]
fn a_photo_is_kept_with_the_jpeg_that_shows_it() {
    engine::set_previews(system);
    let heic = ["FNAM", "HEIC", "JPEG"];
    let tiff = ["FNAM", "JPEG", "SIZE", "TIFF"];
    let file = ["FILE", "FNAM"];
    // Its name, its bytes and its streams in the database.
    let photos: [(&str, &[u8], &[&str]); 7] = [
        (
            "1.HEIC",
            b"\0\0\0\x18ftypheic\0\0\0\0mif1heic a photo",
            &heic,
        ),
        // A HEIC as well, but not in the first place.
        (
            "2.HEIC",
            b"\0\0\0\x18ftypmif1\0\0\0\0mif1heic a photo",
            &heic,
        ),
        ("scan.tif", b"II*\0 a scan", &tiff),
        ("scan.tiff", b"MM\0* a scan", &tiff),
        // The system cannot read it.
        ("bad.tif", b"II*\0 broken", &file),
        // The words come after the kinds it says it is.
        (
            "film.mov",
            b"\0\0\0\x14ftypqt  \0\0\0\0qt  heic a film",
            &file,
        ),
        ("short.heic", b"\0\0\0\x18ftyp", &file),
    ];
    let secure = Storage::Secure {
        fewer_folders: false,
    };
    for storage in [Storage::Open, secure] {
        let dir = std::path::Path::new(env!("CARGO_TARGET_TMPDIR")).join("photos");
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let mut f = fmp12::File::open(FIX).unwrap();
        if storage != secure {
            f = fmp12::File::from_bytes(set_field_storage(&f, secure, storage).unwrap()).unwrap();
        }
        let mut db = Database::load(&f).unwrap();
        let (t, outside) = (db.tables[0].id, db.tables[0].fields[0].id);
        let spec = FieldSpec::new("Inside", DataType::Container);
        let inside = db.add_field(&mut f, t, &spec).unwrap();
        let mut recs = Vec::new();
        for (name, data, _) in photos {
            let r = db.new_record(t).unwrap();
            db.insert_file(t, r, inside, 1, name, data.to_vec());
            db.insert_file(t, r, outside, 1, name, data.to_vec());
            recs.push(r);
        }
        // Asked for the five pictures only, and not for those outside.
        assert_eq!(ASKED.swap(0, Ordering::Relaxed), 5);
        // The same photo again is the same entry.
        let entries = db.tables[0].containers.len();
        let r = db.new_record(t).unwrap();
        db.insert_file(t, r, inside, 1, photos[0].0, photos[0].1.to_vec());
        assert_eq!(db.tables[0].containers.len(), entries);

        // Saved, and opened again.
        let saved = db.save(&f).unwrap();
        db.write_external_containers(&dir).unwrap();
        let f = f.replaced(saved).unwrap();
        let mut db = Database::load(&f).unwrap();
        db.read_external_containers(&dir);
        for (&r, (name, data, tags)) in recs.iter().zip(photos) {
            assert_eq!(streams(&db, r, inside), tags, "{name}");
            // Outside the database a photo is a file as any other.
            let far: &[&str] = match storage {
                Storage::Open => &["FNAM", "REMO", "file"],
                _ => &["ENCR", "FNAM", "REMO", "file"],
            };
            assert_eq!(streams(&db, r, outside), far, "{name}");
            // What an export gives, and what is drawn.
            for (field, shown) in [(inside, tags != file), (outside, false)] {
                let c = held(&db, r, field);
                assert_eq!((c.name.as_str(), &c.data[..]), (name, data));
                let drawn = if shown { &jpeg(3) } else { data };
                assert_eq!(c.picture(), drawn, "{name}");
            }
        }

        // A copy brings its JPEG along: the system is not asked.
        ASKED.store(0, Ordering::Relaxed);
        let copy = Value::Container(Container {
            name: "copy.tif".into(),
            data: photos[4].1.to_vec(),
            preview: jpeg(5),
            ..Default::default()
        });
        let text = db.store_value(t, inside, &copy);
        db.set_values(t, r, &[(inside, text)]);
        assert_eq!(streams(&db, r, inside), tiff);
        assert_eq!(held(&db, r, inside).picture(), jpeg(5));
        assert_eq!(ASKED.load(Ordering::Relaxed), 0);
    }
}
