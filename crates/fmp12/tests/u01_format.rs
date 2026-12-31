//! STO-D3 R2, CNV-D1 R1–R3: the format number of a file, key `05` of root
//! node `02`, decides whether it is opened; one that is not is never
//! written.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use fmp12::{Error, File};
use fmstore::header::{Header, HeaderError, format_number};
use fmstore::recover::{Mode, Options, recover};
use fmstore::session::{MemIo, Session, SessionError};
use fmstore::text::encode_text;
use fmstore::tree::{ItemKey, build_items, scan_items};

/// A new BaseCraft file with `number` as its format number and `made` as
/// the version that made it.
fn file(number: Option<&[u8]>, made: Option<&str>) -> Vec<u8> {
    let b = fmp12::schema_edit::new_file("T").unwrap();
    let key = |k: u8| ItemKey::value(vec![vec![2], vec![k]]);
    let mut items = scan_items(&b).unwrap();
    items.retain(|(k, _)| *k != key(5) && *k != key(3));
    items.extend(number.map(|n| (key(5), n.to_vec())));
    items.extend(made.map(|m| (key(3), encode_text(m))));
    items.sort();
    build_items(Header::parse(&b).unwrap(), &items, Default::default()).unwrap()
}

fn refused(b: &[u8]) -> Option<HeaderError> {
    let read = match File::from_bytes(b.to_vec()) {
        Ok(_) => None,
        Err(Error::Header(e)) => Some(e),
        Err(e) => panic!("{e}"),
    };
    // Nor is it opened to be written in place.
    let written = match Session::open(MemIo::new(b.to_vec())) {
        Ok(_) => None,
        Err(SessionError::Open(e)) => Some(e),
        Err(e) => panic!("{e}"),
    };
    assert_eq!(read, written);
    read
}

#[test]
fn a_new_file_has_the_number_of_filemaker_12_to_26() {
    let b = fmp12::schema_edit::new_file("T").unwrap();
    assert_eq!(format_number(&b), Some(1208));
    let mut ed = fmp12::schema_edit::Editor::open(&File::from_bytes(b).unwrap()).unwrap();
    ed.add_table("U").unwrap();
    assert_eq!(format_number(&ed.finish().unwrap()), Some(1208));
}

#[test]
fn only_known_formats_are_opened() {
    // 0, 1208, 2600, and a longer value whose first bytes are 1208.
    for ok in [&[0, 0][..], &[4, 0xB8], &[0x0A, 0x28], &[4, 0xB8, 9]] {
        assert_eq!(refused(&file(Some(ok), Some("26.0"))), None, "{ok:?}");
    }
    // 1, an .fp7's, 1207: to convert.
    for old in [1u16, 1100, 1207] {
        let e = refused(&file(Some(&old.to_be_bytes()), None)).unwrap();
        assert_eq!((e, e.format_error()), (HeaderError::OldFormat, Some(816)));
    }
    // 2601 and later, by the version's text, else the number.
    for (n, made, shown) in [
        (2601u16, Some("27.0"), "27.0"),
        (2601, None, "2601"),
        (
            65535,
            Some("a text that is much too long for a version"),
            "65535",
        ),
    ] {
        let e = refused(&file(Some(&n.to_be_bytes()), made)).unwrap();
        assert_eq!(e.format_error(), Some(806));
        let fr = e.alert("x.fmp12");
        assert_eq!(
            fr,
            format!(
                "“x.fmp12” a été créé par la version {shown} de FileMaker et ne peut pas être ouvert par cette version. Utilisez la version {shown} pour afficher ce fichier."
            )
        );
        assert_eq!(
            fmstore::english::english(&fr),
            format!(
                "“x.fmp12” was created by version {shown} of FileMaker and cannot be opened by this version. Use version {shown} to view this file."
            )
        );
        assert!(e.to_string().contains(shown), "{e}");
    }
    let old = HeaderError::OldFormat.alert("x.fp7");
    assert_ne!(fmstore::english::english(&old), old);
}

#[test]
fn recover_knows_the_format_too() {
    let opts = Options {
        mode: Mode::Rebuild,
        ..Default::default()
    };
    for (n, code) in [(1100u16, 816), (2601, 806)] {
        let b = file(Some(&n.to_be_bytes()), Some("27.0"));
        let e = recover("x.fmp12", &b, &opts).err().unwrap();
        assert_eq!(e.code, code);
    }
    // Lost: FileMaker refuses such a file, so the recovered one has it.
    let (b, _) = recover("x.fmp12", &file(None, None), &opts).unwrap();
    assert_eq!(format_number(&b), Some(1208));
    File::from_bytes(b).unwrap();
}
