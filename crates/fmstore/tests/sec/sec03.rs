//! SEC-03 on the repo's encrypted fixtures (FileMaker Server's developer
//! tool, passphrases from the repo's tests: `abc`, `TeSt Clé`, `test123`)
//! and on round trips with passphrases made here.
#![allow(clippy::unwrap_used)]

use fmstore::ear::{self, EarError, Encryption};
use fmstore::header::{Header, PAGE_SIZE};
use fmstore::tree::{Item, ItemKey, scan_items};

const FIX: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../fmp12/tests/fixtures/");
const BLANK: &[u8] = include_bytes!("../../../fmp12/assets/blank.fmp12");

fn fixture(name: &str) -> Vec<u8> {
    std::fs::read(format!("{FIX}{name}")).unwrap()
}

fn open(file: &[u8], pass: &str) -> Result<Vec<u8>, EarError> {
    ear::decrypt(file, &Encryption::open(file, pass)?)
}

/// The plain image is a valid plain file: `HBAM7`, EAR fields zeroed,
/// every page's free count within 4 076, the whole tree readable.
fn check_plain(plain: &[u8]) -> Vec<Item> {
    assert_eq!(&plain[15..20], b"HBAM7");
    assert!(plain[0x30..0x200].iter().all(|&b| b == 0));
    Header::open(plain).unwrap();
    for p in plain[PAGE_SIZE..].as_chunks::<PAGE_SIZE>().0.iter() {
        assert!(usize::from(u16::from_be_bytes([p[14], p[15]])) <= 4076);
    }
    scan_items(plain).unwrap()
}

#[test]
fn opens_the_fixtures() {
    let f = fixture("ear/blank_abc.fmp12");
    assert!(ear::is_encrypted(&f));
    let h = ear::read_header(&f).unwrap();
    assert_eq!((h.cipher, h.byte_31), (2, 1));
    assert_eq!(h.hint, "hintxyz");
    assert_eq!(h.shared_id, "bcshared");
    assert_eq!(
        Encryption::open(&f, "abd").unwrap_err(),
        EarError::WrongPassphrase
    );
    let plain = open(&f, "abc").unwrap();
    assert!(!check_plain(&plain).is_empty());

    let f = fixture("secure/ear/sec.fmp12");
    check_plain(&open(&f, "test123").unwrap());
    assert!(!ear::is_encrypted(&fixture("secure/plain/sec.fmp12")));
    assert_eq!(
        Encryption::open(BLANK, "x").unwrap_err(),
        EarError::NotEncrypted
    );
}

/// NFD (chosen, 🔸): the precomposed and decomposed forms both open the
/// file; case counts.
#[test]
fn passphrase_in_nfd() {
    let f = fixture("ear/blank_nfd.fmp12");
    assert!(open(&f, "TeSt Cl\u{e9}").is_ok());
    assert!(open(&f, "TeSt Cle\u{301}").is_ok());
    assert_eq!(
        Encryption::open(&f, "test cl\u{e9}").unwrap_err(),
        EarError::WrongPassphrase
    );
}

/// E08: one flipped ciphertext byte makes the page damaged.
#[test]
fn damaged_page() {
    let mut f = fixture("ear/blank_abc.fmp12");
    f[2 * PAGE_SIZE + 100] ^= 1;
    assert_eq!(open(&f, "abc").unwrap_err(), EarError::Damaged { page: 2 });
}

/// E07-like: decrypt, encrypt again with a new passphrase, reopen.
/// Saving with the same settings keeps the salt and draws new IVs.
#[test]
fn re_encrypts() {
    let f = fixture("ear/blank_abc.fmp12");
    let enc = Encryption::open(&f, "abc").unwrap();
    let plain = ear::decrypt(&f, &enc).unwrap();
    let same = ear::encrypt(&plain, &enc).unwrap();
    assert_eq!(same[..PAGE_SIZE], f[..PAGE_SIZE]);
    assert_ne!(same[PAGE_SIZE..2 * PAGE_SIZE], f[PAGE_SIZE..2 * PAGE_SIZE]);
    assert_eq!(open(&same, "abc").unwrap(), plain);

    let new = Encryption::new("re-key 9", "h9", "sid9").unwrap();
    let disk = ear::encrypt(&plain, &new).unwrap();
    assert_eq!(disk.len(), f.len());
    assert_eq!(
        Encryption::open(&disk, "abc").unwrap_err(),
        EarError::WrongPassphrase
    );
    let h = ear::read_header(&disk).unwrap();
    assert_eq!((h.hint.as_str(), h.shared_id.as_str()), ("h9", "sid9"));
    assert_eq!(open(&disk, "re-key 9").unwrap(), plain);
}

/// A plain file with full pages: the encrypted copy is laid out again
/// in 4 044-byte pages and reads back the same items.
#[test]
fn encrypts_full_pages() {
    let mut items = scan_items(BLANK).unwrap();
    for i in 0..400u32 {
        items.push((
            ItemKey::value(vec![vec![0x7F], vec![0x05], i.to_be_bytes().to_vec()]),
            vec![i as u8; 60],
        ));
    }
    items.sort_by(|a, b| a.0.cmp(&b.0));
    let header = Header::from_page(&BLANK[..PAGE_SIZE]).unwrap();
    let plain =
        fmstore::tree::build_items(header, &items, fmstore::update::Layout::default()).unwrap();
    let enc = Encryption::new("Cl\u{e9}", "", "").unwrap();
    let disk = ear::encrypt(&plain, &enc).unwrap();
    let full = |p: &[u8]| {
        p[PAGE_SIZE..]
            .as_chunks::<PAGE_SIZE>()
            .0
            .iter()
            .filter(|p| u16::from_be_bytes([p[14], p[15]]) < 32)
            .count()
    };
    assert!(full(&plain) > 0);
    let back = open(&disk, "Cle\u{301}").unwrap();
    assert_eq!(check_plain(&back), items);
}
