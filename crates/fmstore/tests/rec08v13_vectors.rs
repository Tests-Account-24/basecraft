//! REC-08 v1.3: hexadecimal entry numbers (H01), key `04` as an MD5 of
//! the streams (§2.3, H07), JPEG / GIF tags, `SIZE` and `DPI_` (H03–H05),
//! the name of a clashing external file (H06).

use fmstore::containers::{
    DPI, FILE, FNAM, GIFF, Image, JPEG, PNGF, REMO, SIZE, Value, entry_md5, free_name, image_info,
    md5, streams_of, swap_case,
};

fn png(w: u32, h: u32, ppm: Option<u32>) -> Vec<u8> {
    let mut b = vec![0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A];
    b.extend(13u32.to_be_bytes());
    b.extend(b"IHDR");
    b.extend(w.to_be_bytes());
    b.extend(h.to_be_bytes());
    b.extend([8, 6, 0, 0, 0, 0, 0, 0, 0]);
    if let Some(p) = ppm {
        b.extend(9u32.to_be_bytes());
        b.extend(b"pHYs");
        b.extend(p.to_be_bytes());
        b.extend(p.to_be_bytes());
        b.extend([1, 0, 0, 0, 0]);
    }
    b
}

fn jpeg(dpi: u16) -> Vec<u8> {
    let mut b = vec![0xFF, 0xD8, 0xFF, 0xE0, 0x00, 0x10];
    b.extend(b"JFIF\0");
    b.extend([1, 1, 1]);
    b.extend(dpi.to_be_bytes());
    b.extend(dpi.to_be_bytes());
    b.extend([0, 0]);
    // SOF0: height 2, width 3.
    b.extend([0xFF, 0xC0, 0x00, 0x11, 0x08, 0x00, 0x02, 0x00, 0x03, 0x03]);
    b.extend([0; 12]);
    b
}

#[test]
fn h01_hex_entry_numbers() {
    let marker = '\u{E000}';
    for (id, text) in [(9, "09"), (10, "0A"), (15, "0F"), (16, "10"), (26, "1A")] {
        let t = format!("{text}{marker}");
        assert_eq!(Value::Entry(id).text(), t);
        assert_eq!(Value::parse(&t), Some(Value::Entry(id)));
    }
    assert_eq!(
        Value::parse(&format!("0a{marker}")),
        None,
        "upper case only"
    );
}

#[test]
fn h03_h05_images() {
    let i = |b: &[u8]| image_info(b);
    assert_eq!(
        i(&png(3, 2, Some(3780))),
        Some(Image {
            tag: PNGF,
            size: (3, 2),
            dpi: Some((96, 96))
        })
    );
    assert_eq!(i(&png(3, 2, Some(11811))).unwrap().dpi, Some((300, 300)));
    assert_eq!(i(&png(3, 2, None)).unwrap().dpi, None);
    assert_eq!(
        i(&jpeg(300)),
        Some(Image {
            tag: JPEG,
            size: (3, 2),
            dpi: Some((300, 300))
        })
    );
    let gif = [b"GIF89a".as_slice(), &[3, 0, 2, 0, 0, 0, 0]].concat();
    assert_eq!(
        i(&gif),
        Some(Image {
            tag: GIFF,
            size: (3, 2),
            dpi: None
        })
    );
    assert_eq!(i(b"hello"), None);
    // H03, H04: the streams, in tag order.
    let tags = |b: &[u8], ext: Option<(&str, &str)>| -> Vec<[u8; 4]> {
        streams_of("x", b, ext).unwrap().into_keys().collect()
    };
    assert_eq!(tags(&png(3, 2, Some(3780)), None), [DPI, FNAM, PNGF, SIZE]);
    assert_eq!(tags(&png(3, 2, None), None), [FNAM, PNGF, SIZE]);
    assert_eq!(tags(&jpeg(96), None), [DPI, FNAM, JPEG, SIZE]);
    assert_eq!(tags(&gif, None), [FNAM, GIFF, SIZE]);
    // H05: external.
    let ext = Some(("fnd/fE/", "x"));
    assert_eq!(
        tags(&png(3, 2, Some(3780)), ext),
        [DPI, FNAM, REMO, SIZE, *b"pngF"]
    );
    assert_eq!(tags(&jpeg(96), ext).last(), Some(b"jpeg"));
    assert_eq!(tags(&gif, ext), [FNAM, REMO, SIZE, *b"gifF"]);
    assert_eq!(tags(b"Hello world", ext), [FNAM, REMO, *b"file"]);
    let s = streams_of("x", &png(3, 2, Some(3780)), None).unwrap();
    assert_eq!(s[&SIZE], [0, 3, 0, 2], "width then height");
    assert_eq!(s[&DPI], [0, 0x60, 0, 0x60]);
}

/// §2.3 key `04`: tag + bytes of each stream in tag order; an external
/// entry counts its content stream as the embedded one.
#[test]
fn h07_key_04() {
    let bytes = b"Hello world";
    let cat = |s: &fmstore::containers::Streams| -> Vec<u8> {
        s.iter()
            .flat_map(|(t, v)| [t.as_slice(), v].concat())
            .collect()
    };
    let emb = streams_of("hello.txt", bytes, None).unwrap();
    assert_eq!(entry_md5(&emb, bytes), md5(&cat(&emb)));
    let ext = streams_of("hello.txt", bytes, Some(("fnd/fE/", "hello.txt"))).unwrap();
    let mut as_embedded = ext.clone();
    as_embedded.remove(&swap_case(FILE));
    as_embedded.insert(FILE, bytes.to_vec());
    assert_eq!(entry_md5(&ext, bytes), md5(&cat(&as_embedded)));
    assert_ne!(entry_md5(&ext, bytes), entry_md5(&emb, bytes));
    // H02: another name, another key.
    let other = streams_of("other.txt", bytes, None).unwrap();
    assert_ne!(entry_md5(&other, bytes), entry_md5(&emb, bytes));
    // H06: the name on disk is not part of it.
    let renamed = streams_of("hello.txt", bytes, Some(("fnd/fE/", "hello_1.txt"))).unwrap();
    assert_eq!(entry_md5(&renamed, bytes), entry_md5(&ext, bytes));
}

/// R01–R05: the reference lines, the relative one computed.
#[test]
fn r01_r05_reference_lines() {
    use fmstore::containers::{reference_text, relative_path};
    let abs = "/C:/u/sto8src/ref.txt";
    let rel = relative_path("/C:/u/ctn/", abs);
    assert_eq!(rel, "../sto8src/ref.txt");
    assert_eq!(relative_path("/C:/u/ctn/", "/C:/u/ctn/ref.txt"), "ref.txt");
    assert_eq!(
        reference_text(None, &rel, abs, "win"),
        "file:../sto8src/ref.txt\rfilewin:/C:/u/sto8src/ref.txt"
    );
    assert_eq!(
        reference_text(
            Some((3, 2)),
            "../sto8src/pn.png",
            "/C:/u/sto8src/pn.png",
            "win"
        ),
        "size:3,2\rimage:../sto8src/pn.png\rimagewin:/C:/u/sto8src/pn.png"
    );
}

#[test]
fn h06_name_clash() {
    assert_eq!(free_name("p.png", |_| false), "p.png");
    assert_eq!(free_name("p.png", |n| n == "p.png"), "p_1.png");
    assert_eq!(free_name("p.png", |n| n != "p_2.png"), "p_2.png");
    assert_eq!(free_name("README", |n| n == "README"), "README_1");
}
