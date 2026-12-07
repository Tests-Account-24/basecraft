//! SEC-04: the spec's vectors, the repo's secure-storage fixture
//! (`fmp12/tests/fixtures/secure/plain`) and an insert / read round trip.
#![allow(clippy::unwrap_used)]

use fmstore::containers::{
    self, DirDisk, ENCR, FILE, FNAM, MemDisk, REMO, Storage, Streams, Value,
};

fn hex(s: &str) -> Vec<u8> {
    (0..s.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(&s[i..i + 2], 16).unwrap())
        .collect()
}

fn up(b: &[u8]) -> String {
    b.iter().map(|x| format!("{x:02X}")).collect()
}

const FIX: &str = concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../fmp12/tests/fixtures/secure/"
);

/// U01, U03: key `04`, P, the fewer-folders path, the encrypted file and
/// its MD5.
#[test]
fn hello_world_vectors() {
    let mut s = Streams::new();
    s.insert(FILE, b"Hello world".to_vec());
    s.insert(FNAM, containers::encode_fnam("file", "hello.txt").unwrap());
    s.insert(REMO, hex("0900000000000000"));
    s.insert(ENCR, vec![1; 32]);
    let uid = containers::entry_md5(&s, b"Hello world");
    assert_eq!(up(&uid), "1743B04BD9A9144184452A44C3254CC3");
    assert_eq!(
        containers::secure_name(&uid, FILE),
        "CD92B01B56174270A70BE8932DBAB457"
    );
    assert_eq!(
        containers::secure_path(&uid, FILE, true, "_129"),
        "Secure/C/D92B01B56174270A70BE8932DBAB/B457_129"
    );
    let key = hex("EE2677D1397B7595CC2CB3EE63F32717");
    let enc = containers::encrypt_secure(&key, b"Hello world").unwrap();
    assert_eq!(up(&enc), "ECF71ED9EF7A7C4EA54371283FCE7926");
    assert_eq!(
        up(&containers::md5(&enc)),
        "54C1BBE6F77D6A442B5B34E9EF737F5A"
    );
    assert_eq!(
        containers::decrypt_secure(&key, &enc, 11).unwrap(),
        b"Hello world"
    );
    assert_eq!(
        up(&containers::md5(b"Hello world")),
        "3E25960A79DBC69B674CD4EC67A72C62"
    );
    // 42 bytes give 48 (U05).
    assert_eq!(
        containers::encrypt_secure(&key, &[7; 42]).unwrap().len(),
        48
    );
}

/// The all-folders form (U02's split).
#[test]
fn all_folders_split() {
    let p = containers::secure_path(&[0; 16], FILE, false, "_129");
    let parts: Vec<usize> = p.split('/').map(str::len).collect();
    assert_eq!(parts, [6, 2, 2, 8, 8, 8, 8]);
}

/// The values of every store of `file`: (table, entry id).
fn entries(file: &[u8]) -> Vec<(u32, u32)> {
    (1..=300)
        .flat_map(|t| {
            containers::read_store_of(file, t)
                .map(|s| s.entries.keys().map(|&e| (t, e)).collect::<Vec<_>>())
                .unwrap_or_default()
        })
        .collect()
}

/// Every secure value of `file` (in `dir`): name, size, MD5 of the plain
/// content; each file's MD5 checked against the stored one (U06).
fn read_all(dir: &str, file: &[u8]) -> Vec<(String, usize, String)> {
    let disk = DirDisk(dir.into());
    let mut got = Vec::new();
    for (t, id) in entries(file) {
        let c = containers::read(file, t, &Value::Entry(id), &disk).unwrap();
        assert!(matches!(c.storage, Storage::Secure { .. }));
        let text = containers::get_as_text(file, t, &Value::Entry(id)).unwrap();
        let path = text.rsplit_once(":Secure/").unwrap().1;
        let store = containers::read_store_of(file, t).unwrap();
        let s = containers::secure_of(&store.entries[&id]).unwrap();
        let on_disk = std::fs::read(format!("{dir}Files/sec/Secure/{path}")).unwrap();
        assert_eq!(containers::md5(&on_disk), s.md5);
        got.push((c.name, c.bytes.len(), up(&containers::md5(&c.bytes))));
    }
    got.sort();
    got
}

const WANT: [(&str, usize, &str); 3] = [
    ("hello.txt", 54, "C34789F5E91B9A04DAF1214CBF6E59B0"),
    ("rand.bin", 771, "87DAA51868FC838745DDADA9D6ED6201"),
    ("red.png", 73, "9A866EECD60B4FB878738E16D4053441"),
];

fn same(got: &[(String, usize, String)]) {
    let got: Vec<(&str, usize, &str)> = got
        .iter()
        .map(|(n, l, h)| (n.as_str(), *l, h.as_str()))
        .collect();
    assert_eq!(got, WANT);
}

/// U06 on the repo's fixture, an image included (its path from
/// UTF-16BE `PNGf`, chosen).
#[test]
fn reads_the_fixture() {
    let dir = format!("{FIX}plain/");
    same(&read_all(
        &dir,
        &std::fs::read(format!("{dir}sec.fmp12")).unwrap(),
    ));
}

/// The same values in a copy encrypted at rest (🔸 out of SEC-04's
/// scope): `REMO` flag `02` and the whole 32-byte `ENCR` as an AES-256
/// key (chosen), the same paths and streams otherwise.
#[test]
fn reads_inside_ear() {
    let dir = format!("{FIX}ear/");
    let enc = std::fs::read(format!("{dir}sec.fmp12")).unwrap();
    let e = fmstore::ear::Encryption::open(&enc, "test123").unwrap();
    same(&read_all(&dir, &fmstore::ear::decrypt(&enc, &e).unwrap()));
}

/// Insert, share, read back and release on a temp copy.
#[test]
fn insert_round_trip() {
    use containers::{FEWER_FOLDERS, SECURE, SECURE_AT_REST};
    let dir = format!("{FIX}plain/");
    let mut file = std::fs::read(format!("{dir}sec.fmp12")).unwrap();
    let (t, _) = entries(&file)[0];
    assert_eq!(t, 129);
    let mut disk = MemDisk::default();
    let layout = fmstore::update::Layout::default();
    for flags in [SECURE | FEWER_FOLDERS, SECURE, SECURE_AT_REST] {
        let fewer = flags & FEWER_FOLDERS != 0;
        let body = format!("round trip {flags}").repeat(5);
        let v = containers::insert_secure(
            &mut file,
            t,
            "r.txt",
            body.as_bytes(),
            flags,
            &mut disk,
            layout,
        )
        .unwrap();
        let again = containers::insert_secure(
            &mut file,
            t,
            "r.txt",
            body.as_bytes(),
            flags,
            &mut disk,
            layout,
        )
        .unwrap();
        assert_eq!(v, again, "shared by key 04");
        let c = containers::read(&file, t, &v, &disk).unwrap();
        assert_eq!(c.bytes, body.as_bytes());
        let Value::Entry(id) = v else { panic!() };
        assert_eq!(c.storage, Storage::Secure { entry: id, fewer });
        let path = disk
            .0
            .keys()
            .find(|k| k.contains("Secure/"))
            .unwrap()
            .clone();
        assert!(path.ends_with("_129"));
        assert_ne!(disk.0[&path], body.as_bytes());
        containers::release(&mut file, t, &v, &mut disk, layout).unwrap();
        containers::release(&mut file, t, &v, &mut disk, layout).unwrap();
        assert!(disk.0.is_empty());
    }
}
