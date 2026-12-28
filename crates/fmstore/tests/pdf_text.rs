//! `GetTextFromPDF`'s extractor (`fmstore::pdf::text`) on files built here:
//! classic and compressed cross-references, predictors, fonts, layout,
//! encrypted, damaged and hostile files.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use fmstore::pdf::text::text;
use fmstore::xlsx::deflate;

fn zlib(d: &[u8]) -> Vec<u8> {
    [&[0x78, 0x9C][..], &deflate(d), &[0; 4]].concat()
}

fn stream(dict: &str, data: &[u8]) -> Vec<u8> {
    let head = format!("<< {dict} /Length {} >>\nstream\n", data.len());
    [head.as_bytes(), data, b"\nendstream"].concat()
}

/// Objects 1… at their offsets.
fn body(objects: &[Vec<u8>]) -> (Vec<u8>, Vec<usize>) {
    let mut out = b"%PDF-1.7\n%\xE2\xE3\xCF\xD3\n".to_vec();
    let mut at = vec![];
    for (i, o) in objects.iter().enumerate() {
        at.push(out.len());
        out.extend(format!("{} 0 obj\n", i + 1).bytes());
        out.extend(o);
        out.extend(b"\nendobj\n");
    }
    (out, at)
}

/// A file with a classic table; object 1 is the catalog.
fn classic(objects: &[Vec<u8>], trailer: &str) -> Vec<u8> {
    let (mut out, at) = body(objects);
    let xref = out.len();
    out.extend(format!("xref\n0 {}\n0000000000 65535 f \n", at.len() + 1).bytes());
    for a in &at {
        out.extend(format!("{a:010} 00000 n \n").bytes());
    }
    let n = at.len() + 1;
    out.extend(
        format!("trailer\n<< /Size {n} /Root 1 0 R {trailer} >>\nstartxref\n{xref}\n%%EOF\n")
            .bytes(),
    );
    out
}

/// One page: `content`, its fonts F1…, more objects from number 5 +
/// fonts on.
fn page(content: &[u8], fonts: &[&str], more: Vec<Vec<u8>>) -> Vec<Vec<u8>> {
    let names: String = (0..fonts.len())
        .map(|i| format!("/F{} {} 0 R ", i + 1, i + 5))
        .collect();
    let mut o = vec![
        b"<< /Type /Catalog /Pages 2 0 R >>".to_vec(),
        format!("<< /Type /Pages /Count 1 /Kids [3 0 R] /Resources << /Font << {names}>> /XObject << /X 5 0 R >> >> >>").into_bytes(),
        b"<< /Type /Page /Parent 2 0 R /Contents 4 0 R >>".to_vec(),
        stream("", content),
    ];
    o.extend(fonts.iter().map(|f| f.as_bytes().to_vec()));
    o.extend(more);
    o
}

const HELVETICA: &str =
    "<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica /Encoding /WinAnsiEncoding >>";

fn shown(content: &str) -> String {
    text(&classic(
        &page(content.as_bytes(), &[HELVETICA], vec![]),
        "",
    ))
}

/// One line per line of text, a space for a gap, every way to move.
#[test]
fn lines_and_spaces() {
    let s = r"BT /F1 12 Tf 14 TL 72 700 Td (Caf\351 \200) Tj T* (second) Tj 0 -14 Td [(thi) 20 (rd) -300 (line)] TJ (next) ' ET
        BT /F1 12 Tf 1 0 0 1 72 600 Tm (left) Tj 1 0 0 1 300 600 Tm (right) Tj 1 0 0 1 330 604 Tm (2) Tj ET";
    assert_eq!(shown(s), "Café €\rsecond\rthird line\rnext\rleft right 2");
    // The matrix, a rotated page, an inline image, no font.
    assert_eq!(
        shown(
            "q 0 1 -1 0 500 0 cm BT /F1 10 Tf 5 5 Td (up) Tj ( ward) Tj 0 -12 Td (two) Tj ET Q BI /W 1 ID \x01(x) Tj EI BT (none) Tj ET"
        ),
        "up ward\rtwo"
    );
    assert_eq!(shown("BT /F1 12 Tf (one) Tj (two) Tj ET"), "onetwo");
}

/// A `ToUnicode` map of a composite font, `Differences`, `ASCII85Decode`
/// with Flate, a form and the pages in tree order.
#[test]
fn fonts_forms_and_pages() {
    let cmap = "/CIDInit /ProcSet findresource begin 1 begincodespacerange <0000> <FFFF> endcodespacerange \
        1 beginbfchar <0003> <00660069> endbfchar \
        2 beginbfrange <0010> <0012> <0041> <0020> <0021> [<4E2D> <D83DDE00>] endbfrange end";
    let form = r"BT /F2 9 Tf (\001\002z) Tj ET";
    let fonts = [
        HELVETICA,
        "<< /Type /Font /Subtype /Type1 /BaseFont /ABCDEF+My /FirstChar 1 /Widths [500 500] /Encoding << /Differences [1 /eacute /f_l] >> >>",
        "<< /Type /Font /Subtype /Type0 /BaseFont /Z /Encoding /Identity-H /DescendantFonts [<< /Subtype /CIDFontType2 /DW 500 /W [16 [600 600] 18 20 700] >>] /ToUnicode 10 0 R >>",
    ];
    let mut o = page(b"BT /F1 12 Tf 10 700 Td (one) Tj ET", &[], vec![]);
    o[1] = b"<< /Type /Pages /Count 2 /Kids [6 0 R 3 0 R] /Resources << /XObject << /X 5 0 R >> /Font << /F1 7 0 R /F2 8 0 R /F3 9 0 R >> >> >>".to_vec();
    o.push(stream(
        "/Type /XObject /Subtype /Form /Matrix [1 0 0 1 0 50] /Filter /FlateDecode",
        &zlib(form.as_bytes()),
    ));
    o.push(b"<< /Type /Page /Contents [11 0 R 12 0 R] >>".to_vec());
    o.extend(fonts.iter().map(|f| f.as_bytes().to_vec()));
    o.push(stream("/Filter [/FlateDecode]", &zlib(cmap.as_bytes())));
    o.push(stream(
        "",
        b"BT /F3 12 Tf 10 100 Td <0003001000110012002000210099> Tj",
    ));
    // « ET /X Do » in ASCII85.
    o.push(stream("/Filter /ASCII85Decode", b"78tB_=<L\"M~>"));
    let got = text(&classic(&o, ""));
    let (first, rest) = got.split_once('\r').unwrap();
    assert_eq!(first, "fiABC中😀");
    assert!(rest.ends_with("one"), "{got:?}");
}

/// PDF 1.5: the objects in an object stream, the cross-reference a stream
/// under PNG's « up » predictor; the previous one is a classic table.
#[test]
fn compressed_cross_reference() {
    let objects = page(b"", &[HELVETICA], vec![]);
    let packed: Vec<(usize, &Vec<u8>)> =
        [1, 2, 3, 5].iter().map(|&n| (n, &objects[n - 1])).collect();
    let (mut head, mut data) = (String::new(), vec![]);
    for (n, o) in &packed {
        head += &format!("{n} {} ", data.len());
        data.extend(*o);
        data.push(b' ');
    }
    let pack = stream(
        &format!(
            "/Type /ObjStm /N 4 /First {} /Filter /FlateDecode",
            head.len()
        ),
        &zlib(&[head.as_bytes(), &data].concat()),
    );
    let content = stream(
        "/Filter /FlateDecode",
        &zlib(b"BT /F1 12 Tf 72 700 Td (packed) Tj ET"),
    );
    // 4 the content; 6 the pack; 7 the table.
    let mut out = b"junk\n%PDF-1.7\n".to_vec();
    let mut place = |n: usize, o: &[u8]| {
        let at = out.len() - 5;
        out.extend(format!("{n} 0 obj\n").bytes());
        out.extend(o);
        out.extend(b"\nendobj\n");
        at
    };
    let (c, p) = (place(4, &content), place(6, &pack));
    let row = |kind: u8, at: usize, i: u8| [kind, (at >> 8) as u8, at as u8, i];
    let rows = [
        row(0, 0, 0),
        row(2, 6, 0),
        row(2, 6, 1),
        row(2, 6, 2),
        row(1, c, 0),
        row(2, 6, 3),
        row(1, p, 0),
    ];
    let mut up = vec![];
    let mut last = [0; 4];
    for r in rows {
        up.push(2);
        up.extend((0..4).map(|i| r[i].wrapping_sub(last[i])));
        last = r;
    }
    let table = |filter: &str, d: &[u8]| {
        stream(
            &format!("/Type /XRef /Size 8 /W [1 2 1] /Root 1 0 R {filter}"),
            d,
        )
    };
    let x = place(
        7,
        &table(
            "/Filter /FlateDecode /DecodeParms << /Predictor 12 /Columns 4 >>",
            &zlib(&up),
        ),
    );
    out.extend(format!("startxref\n{x}\n%%EOF").bytes());
    assert_eq!(text(&out), "packed");
}

/// Encrypted, damaged and foreign files: empty or what still reads, no
/// panic.
#[test]
fn unreadable_files() {
    let o = page(b"BT /F1 12 Tf (secret) Tj ET", &[HELVETICA], vec![]);
    let good = classic(&o, "");
    assert_eq!(text(&good), "secret");
    assert_eq!(text(&classic(&o, "/Encrypt << /Filter /Standard >>")), "");
    for bad in [&b""[..], b"hello", b"%PDF-1.4", b"%PDF-1.4 startxref 9"] {
        assert_eq!(text(bad), "");
    }
    for i in 0..good.len() {
        text(&good[..i]);
        for x in [0x01, 0x10, 0x80, 0xFF] {
            let mut b = good.clone();
            b[i] ^= x;
            text(&b);
        }
    }
}

/// Files made to run forever or to fill the memory.
#[test]
fn hostile_files() {
    let start = std::time::Instant::now();
    // A form that draws itself 50 times, a page tree that loops, a length
    // that is its own object.
    let own = "/X Do ".repeat(50);
    let form = stream("/Subtype /Form", own.as_bytes());
    assert_eq!(text(&classic(&page(b"/X Do", &[], vec![form]), "")), "");
    let mut o = page(b"", &[], vec![]);
    o[1] = b"<< /Kids [2 0 R 3 0 R 2 0 R] >>".to_vec();
    o[3] = b"<< /Length 4 0 R >>\nstream\n\nendstream".to_vec();
    assert_eq!(text(&classic(&o, "")), "");
    // A megabyte packed a thousand times, drawn a thousand times.
    let bomb = stream("/Filter /FlateDecode", &zlib(&vec![b' '; 1 << 20]));
    let mut o = page(b"", &[], vec![bomb]);
    o[2] = format!("<< /Contents [{}] >>", "5 0 R ".repeat(1000)).into_bytes();
    assert_eq!(text(&classic(&o, "")), "");
    // Operands without an operator; a range of every code.
    text(&classic(&page(&b"0 ".repeat(5 << 20), &[], vec![]), ""));
    let map = "1 beginbfrange <00000000> <FFFFFFFF> <0041> endbfrange ".repeat(100);
    let font = "<< /Subtype /Type0 /ToUnicode 6 0 R >>";
    let o = page(b"/F1 1 Tf", &[font], vec![stream("", map.as_bytes())]);
    text(&classic(&o, ""));
    assert!(start.elapsed().as_secs() < 120, "{:?}", start.elapsed());
}
