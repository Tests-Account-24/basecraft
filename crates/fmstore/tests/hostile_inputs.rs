//! Files from elsewhere made to break their reader (.xlsx, XML, .fmaddon,
//! PDF, pictures, SVG icons): each is refused or read in part, without a
//! panic, a stack overflow or an allocation out of proportion.
#![allow(clippy::unwrap_used)]

use std::time::{Duration, Instant};

use fmstore::pdf::PdfReader;
use fmstore::pdf::image::{decode_png, jpeg_info};
use fmstore::xlsx::{XCell, deflate, read_xlsx, zip};
use fmstore::xmlimport::parse;
use fmstore::{icons, xar};

/// An `.xlsx` with this sheet.
fn xlsx(sheet: &str) -> Vec<u8> {
    let parts = [
        (
            "[Content_Types].xml",
            r#"<Types><Override PartName="/xl/workbook.xml" ContentType="a.sheet.main+xml"/></Types>"#,
        ),
        (
            "xl/workbook.xml",
            r#"<workbook><sheets><sheet name="S" r:id="r1"/></sheets></workbook>"#,
        ),
        (
            "xl/_rels/workbook.xml.rels",
            r#"<R><Relationship Id="r1" Target="s.xml"/><Relationship Id="r2" Type="x/sharedStrings" Target="t.xml"/></R>"#,
        ),
        ("xl/t.xml", "<sst><si><t>shared</t></si></sst>"),
        ("xl/s.xml", sheet),
    ];
    let parts: Vec<_> = parts
        .iter()
        .map(|(n, x)| (*n, x.as_bytes().to_vec()))
        .collect();
    zip(&parts, (0, 0))
}

#[test]
fn sheet_with_far_cells() {
    let num = |s: &str| Some(XCell::Num(s.into()));
    // The last cell Excel has.
    let wb = read_xlsx(&xlsx(
        r#"<row r="1048576"><c r="XFD1048576"><v>1</v></c></row>"#,
    ))
    .unwrap();
    assert_eq!(
        (wb.rows.len(), wb.rows[1_048_575].len()),
        (1_048_576, 16_384)
    );
    // Rows and columns past it: the cell goes to the next place.
    for r in ["4000000000", "18446744073709551615", "99999999999999999999"] {
        let s = format!(r#"<row r="{r}"><c r="A{r}"><v>1</v></c></row><row><c><v>2</v></c></row>"#);
        let wb = read_xlsx(&xlsx(&s)).unwrap();
        assert_eq!(wb.rows, vec![vec![num("1")], vec![num("2")]], "{r}");
    }
    let far = format!(
        r#"<row r="1"><c r="{}1"><v>1</v></c></row>"#,
        "Z".repeat(40)
    );
    assert_eq!(read_xlsx(&xlsx(&far)).unwrap().rows, vec![vec![num("1")]]);
}

#[test]
fn sheet_with_broken_tags() {
    for s in [
        "<row><c><v>1</v></c></row><é",
        "<row><c><v>1</v></c></row><!--é",
        "<row a=é1é><c><v>1</v></c></row>",
        "<row><c><v>1</v></c></row><![CDATA[é",
        "<row><c><v>1</v></c></row><",
    ] {
        let wb = read_xlsx(&xlsx(s)).unwrap();
        assert_eq!(wb.rows, vec![vec![Some(XCell::Num("1".into()))]], "{s}");
    }
    let t = Instant::now();
    let s = format!(
        "<row><c t=\"str\"><v>{};</v></c></row>",
        "&".repeat(400_000)
    );
    let wb = read_xlsx(&xlsx(&s)).unwrap();
    assert!(matches!(&wb.rows[0][0], Some(XCell::Text(v)) if v.len() == 400_001));
    assert!(t.elapsed() < Duration::from_secs(20), "{:?}", t.elapsed());
}

/// 300 000 elements, and 40 000 attributes: both took the square of it.
/// Elements 1 000 deep fit the stack of a program's main thread.
#[test]
fn large_and_deep_xml() {
    let t = Instant::now();
    let many = format!("<r>{}</r>", "<a/>".repeat(300_000));
    assert_eq!(parse(&many).unwrap().children.len(), 300_000);
    let attrs: String = (0..40_000).map(|i| format!(" a{i}=''")).collect();
    assert_eq!(parse(&format!("<r{attrs}/>")).unwrap().attrs.len(), 40_000);
    assert!(parse("<r a='' b='' a=''/>").is_err());
    assert!(t.elapsed() < Duration::from_secs(20), "{:?}", t.elapsed());
    let e = parse("<r>\n<a>\n\n</b></r>").unwrap_err();
    assert_eq!(
        (e.message.as_str(), e.line),
        ("Opening and ending tag mismatch: a line 2 and b", 4)
    );
    let deep = std::thread::Builder::new().stack_size(1 << 20).spawn(|| {
        assert!(parse(&"<a>".repeat(100_000)).is_err());
        let ok = format!("{}{}", "<a>".repeat(1000), "</a>".repeat(1000));
        assert!(parse(&ok).is_ok());
    });
    deep.unwrap().join().unwrap();
}

#[test]
fn addon_archive_with_wrong_lengths() {
    let good = xar::write(&[("a".into(), None), ("a/b".into(), Some(b"data".to_vec()))]);
    assert!(xar::read(&good).is_ok());
    let mut huge = good.clone();
    huge[8..16].fill(0xFF); // the length of the table of contents
    assert!(xar::read(&huge).is_err());
    // The same table with a member's length and offset at the maximum.
    let zlen = u64::from_be_bytes(good[8..16].try_into().unwrap()) as usize;
    let toc = fmstore::xlsx::inflate(&good[28 + 2..28 + zlen]).unwrap();
    let toc = String::from_utf8(toc).unwrap();
    let max = u64::MAX.to_string();
    let from = toc.find("<data>").unwrap();
    for tag in ["length", "offset", "size"] {
        let at = from + toc[from..].find(&format!("<{tag}>")).unwrap() + tag.len() + 2;
        let end = at + toc[at..].find('<').unwrap();
        let t = format!("{}{max}{}", &toc[..at], &toc[end..]);
        let mut z = vec![0x78, 0x01];
        z.extend(deflate(t.as_bytes()));
        let (a, b) = t.bytes().fold((1u32, 0u32), |(a, b), x| {
            let a = (a + u32::from(x)) % 65_521;
            (a, (b + a) % 65_521)
        });
        z.extend(((b << 16) | a).to_be_bytes());
        let mut x = good[..8].to_vec();
        x.extend((z.len() as u64).to_be_bytes());
        x.extend((t.len() as u64).to_be_bytes());
        x.extend(&good[24..28]);
        x.extend(&z);
        x.extend(cal01::digest("sha1", &z).unwrap());
        x.extend(&good[28 + zlen + 20..]);
        assert!(xar::read(&x).is_err(), "{tag}");
    }
}

#[test]
fn pdf_with_wrong_offsets() {
    let pdf = |body: &str, at: &str| format!("%PDF-1.4\n{body}\nstartxref\n{at}\n%%EOF");
    let trailer = |t: &str| pdf(&format!("xref\n0 0\ntrailer {t}"), "9");
    assert!(PdfReader::parse(trailer("<< /Size 1 >>").as_bytes()).is_some());
    assert!(PdfReader::parse(pdf("", "99999999").as_bytes()).is_none());
    let over = pdf("xref\n4294967295 2\n0 0 n\n0 0 n\ntrailer << >>", "9");
    assert!(PdfReader::parse(over.as_bytes()).is_none());
    for open in ["[", "<< /A "] {
        assert!(PdfReader::parse(trailer(&open.repeat(100_000)).as_bytes()).is_none());
    }
    // An object past the end, and a stream longer than anything.
    let s = pdf(
        "xref\n1 2\n99999999 0 n\n67 0 n\ntrailer << >>\n2 0 obj << /Length 9223372036854775807 >> stream\nx",
        "9",
    );
    let at = s.find("2 0 obj").unwrap();
    let s = s.replace("<at>", &format!("{at:04}"));
    let rd = PdfReader::parse(s.as_bytes()).unwrap();
    assert_eq!((rd.object(1), rd.object(2)), (None, None));
}

#[test]
fn pictures_with_wrong_sizes() {
    // A frame header too short for its size.
    assert_eq!(jpeg_info(&[0xFF, 0xD8, 0xFF, 0xC0, 0, 4, 8, 0, 0]), None);
    let png = |w: u32, h: u32, raw: &[u8]| {
        let mut d = b"\x89PNG\r\n\x1a\n".to_vec();
        let mut chunk = |tag: &[u8], body: &[u8]| {
            d.extend((body.len() as u32).to_be_bytes());
            d.extend(tag);
            d.extend(body);
            d.extend([0; 4]);
        };
        let size = [w.to_be_bytes(), h.to_be_bytes()].concat();
        chunk(b"IHDR", &[&size[..], &[8, 6, 0, 0, 0]].concat());
        chunk(b"IDAT", &[&[0x78, 0x01][..], &deflate(raw)].concat());
        d
    };
    assert!(decode_png(&png(1, 1, &[0, 1, 2, 3, 4])).is_some());
    // A few pixels past the end are ignored, not megabytes of them.
    assert!(decode_png(&png(1, 1, &[0; 99])).is_some());
    assert!(decode_png(&png(1, 1, &vec![0; 1 << 20])).is_none());
    assert!(decode_png(&png(u32::MAX, u32::MAX, &[0; 99])).is_none());
}

#[test]
fn icons_with_odd_attributes() {
    let paint = |a: &str| {
        let svg = format!("<svg viewBox='0 0 24 24'><rect {a} width='9' height='9'/></svg>");
        icons::svg_icon_paths(&svg, [0.0; 3]).0.len()
    };
    // Three and six bytes, not as many characters; a `)` before the `(`.
    for a in [
        "fill='#aé'",
        "fill='#é1é1'",
        "transform=')scale(2)'",
        "transform=')('",
    ] {
        assert_eq!(paint(a), 1, "{a}");
    }
}
