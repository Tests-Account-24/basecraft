//! PRN-02 v1.1 §2.8 (F09–F19) through [`fmstore::pdf`]: images (a JPEG
//! and PNGs built here), shapes, styled runs in several synthetic faces,
//! alignment and wrapping, a chart raster, a vector icon and conditional
//! formatting. Every file is re-read with [`PdfReader`] and its content
//! streams interpreted operator by operator. Run with `--nocapture` for
//! the summary.
#![allow(clippy::panic, clippy::type_complexity)]

mod common;

use common::Tally;
use fmstore::layouts::Bounds;
use fmstore::paginate::PageSetup;
use fmstore::pdf::{
    Align, Dash, FACE_CONDENSED, FACE_DOUBLE_UNDERLINE, FACE_EXTENDED, FACE_HIGHLIGHT, FACE_STRIKE,
    FACE_SUBSCRIPT, FACE_SUPERSCRIPT, FACE_UNDERLINE, FACE_WORD_UNDERLINE, Font, Geometry, Group,
    IconPath, OPERATORS, PdfDate, PdfObj, PdfOptions, PdfPage, PdfReader, Run, Seg, Shape, Stroke,
    TextBlock, image, subset_tag, write_pdf,
};
use fmstore::xlsx::{crc32, deflate, inflate};

fn ok<T, E: std::fmt::Debug>(r: Result<T, E>) -> T {
    match r {
        Ok(v) => v,
        Err(e) => panic!("unexpected error: {e:?}"),
    }
}

fn some<T>(o: Option<T>, what: &str) -> T {
    o.unwrap_or_else(|| panic!("missing {what}"))
}

// ------------------------------------------------------------ fonts

/// One square contour.
fn square(x0: i16, y0: i16, x1: i16, y1: i16) -> Vec<u8> {
    let mut g = vec![];
    for v in [1, x0, y0, x1, y1, 3, 0] {
        g.extend(v.to_be_bytes());
    }
    g.extend([1u8; 4]);
    for v in [x0, x1 - x0, 0, x0 - x1, y0, 0, y1 - y0, 0] {
        g.extend(v.to_be_bytes());
    }
    g
}

const GLYPHS: u16 = 96;

/// A synthetic face: ASCII 0x20–0x7E → glyphs 1–95, units 1000, ascent
/// 800, descent −200; advances 500 (space 250), or 600 everywhere when
/// `fixed`; OS/2 weight and post italic angle / fixed pitch as given.
fn face(weight: u16, italic: i16, fixed: bool) -> Vec<u8> {
    let (mut glyf, mut loca) = (vec![], vec![]);
    for g in 0..GLYPHS {
        loca.extend((glyf.len() as u32).to_be_bytes());
        if g > 1 {
            glyf.extend(square(50, 0, 50 + 3 * g as i16, 700));
            glyf.resize(glyf.len().div_ceil(4) * 4, 0);
        }
    }
    loca.extend((glyf.len() as u32).to_be_bytes());
    let mut head = vec![
        0, 1, 0, 0, 0, 1, 0, 0, 0, 0, 0, 0, 0x5F, 0x0F, 0x3C, 0xF5, 0, 0,
    ];
    head.extend(1000u16.to_be_bytes());
    head.extend([0u8; 16]);
    for v in [0i16, -200, 1000, 900, 0, 8, 2, 1, 0] {
        head.extend(v.to_be_bytes());
    }
    let mut hhea = vec![0, 1, 0, 0];
    for v in [800i16, -200, 0] {
        hhea.extend(v.to_be_bytes());
    }
    hhea.resize(34, 0);
    hhea.extend(GLYPHS.to_be_bytes());
    let mut maxp = vec![0, 0, 0x50, 0];
    maxp.extend(GLYPHS.to_be_bytes());
    let mut hmtx = vec![];
    for g in 0..GLYPHS {
        let adv: u16 = match (fixed, g) {
            (true, _) => 600,
            (false, 1) => 250,
            _ => 500,
        };
        hmtx.extend(adv.to_be_bytes());
        hmtx.extend(0u16.to_be_bytes());
    }
    let segs: [(u16, u16, u16); 2] = [(0x20, 0x7E, 1u16.wrapping_sub(0x20)), (0xFFFF, 0xFFFF, 1)];
    let mut f4 = vec![];
    for v in [4u16, 0, 0, 4, 2, 0, 0] {
        f4.extend(v.to_be_bytes());
    }
    segs.iter().for_each(|s| f4.extend(s.1.to_be_bytes()));
    f4.extend([0, 0]);
    segs.iter().for_each(|s| f4.extend(s.0.to_be_bytes()));
    segs.iter().for_each(|s| f4.extend(s.2.to_be_bytes()));
    segs.iter().for_each(|_| f4.extend([0, 0]));
    let len = f4.len() as u16;
    f4[2..4].copy_from_slice(&len.to_be_bytes());
    let mut cmap = vec![0, 0, 0, 1, 0, 3, 0, 1, 0, 0, 0, 12];
    cmap.extend(f4);
    let mut os2 = vec![0, 0, 0, 0];
    os2.extend(weight.to_be_bytes());
    os2.resize(78, 0);
    let mut post = vec![0, 3, 0, 0];
    post.extend((i32::from(italic) << 16).to_be_bytes());
    post.extend([0, 0, 0, 0]);
    post.extend(u32::from(fixed).to_be_bytes());
    post.resize(32, 0);

    let tables: [(&[u8; 4], Vec<u8>); 9] = [
        (b"OS/2", os2),
        (b"cmap", cmap),
        (b"glyf", glyf),
        (b"head", head),
        (b"hhea", hhea),
        (b"hmtx", hmtx),
        (b"loca", loca),
        (b"maxp", maxp),
        (b"post", post),
    ];
    let mut out = vec![0, 1, 0, 0, 0, 9, 0, 128, 0, 3, 0, 16];
    let mut body = vec![];
    for (tag, t) in &tables {
        out.extend(*tag);
        out.extend([0u8; 4]);
        out.extend(((12 + 16 * tables.len() + body.len()) as u32).to_be_bytes());
        out.extend((t.len() as u32).to_be_bytes());
        body.extend(t);
        body.resize(body.len().div_ceil(4) * 4, 0);
    }
    out.extend(body);
    out
}

/// The ASCII text of synthetic-face glyphs.
fn chars_of(hex: &str) -> String {
    (0..hex.len())
        .step_by(4)
        .map(|i| char::from(ok(u16::from_str_radix(&hex[i..i + 4], 16)) as u8 + 0x1F))
        .collect()
}

// ------------------------------------------------------------ images

fn zlib(d: &[u8]) -> Vec<u8> {
    let mut o = vec![0x78, 0x01];
    o.extend(deflate(d));
    let (mut a, mut b) = (1u32, 0u32);
    for &x in d {
        a = (a + u32::from(x)) % 65_521;
        b = (b + a) % 65_521;
    }
    o.extend(((b << 16) | a).to_be_bytes());
    o
}

/// A PNG of `raw` pixels (`bpp` bytes each), row `y` filtered with
/// filter type `y % 5` (all five exercised).
fn png(w: u32, h: u32, kind: u8, bpp: usize, raw: &[u8], extra: &[(&[u8; 4], &[u8])]) -> Vec<u8> {
    let chunk = |tag: &[u8; 4], body: &[u8]| {
        let mut c = (body.len() as u32).to_be_bytes().to_vec();
        let mut tb = tag.to_vec();
        tb.extend(body);
        c.extend(&tb);
        c.extend(crc32(&tb).to_be_bytes());
        c
    };
    let stride = w as usize * bpp;
    let mut data = vec![];
    for y in 0..h as usize {
        let f = (y % 5) as u8;
        data.push(f);
        let row = &raw[y * stride..(y + 1) * stride];
        let prev = (y > 0).then(|| &raw[(y - 1) * stride..y * stride]);
        for i in 0..stride {
            let a = if i >= bpp { row[i - bpp] } else { 0 };
            let b = prev.map_or(0, |p| p[i]);
            let c = if i >= bpp {
                prev.map_or(0, |p| p[i - bpp])
            } else {
                0
            };
            let pred = match f {
                0 => 0,
                1 => a,
                2 => b,
                3 => ((u16::from(a) + u16::from(b)) / 2) as u8,
                _ => {
                    let p = i16::from(a) + i16::from(b) - i16::from(c);
                    let (pa, pb, pc) = (
                        (p - i16::from(a)).abs(),
                        (p - i16::from(b)).abs(),
                        (p - i16::from(c)).abs(),
                    );
                    if pa <= pb && pa <= pc {
                        a
                    } else if pb <= pc {
                        b
                    } else {
                        c
                    }
                }
            };
            data.push(row[i].wrapping_sub(pred));
        }
    }
    let mut ihdr = w.to_be_bytes().to_vec();
    ihdr.extend(h.to_be_bytes());
    ihdr.extend([8, kind, 0, 0, 0]);
    let mut out = b"\x89PNG\r\n\x1a\n".to_vec();
    out.extend(chunk(b"IHDR", &ihdr));
    for (t, b) in extra {
        out.extend(chunk(t, b));
    }
    out.extend(chunk(b"IDAT", &zlib(&data)));
    out.extend(chunk(b"IEND", &[]));
    out
}

/// Pixel pattern: varied bytes so every filter matters.
fn pattern(n: usize, seed: u32) -> Vec<u8> {
    (0..n as u32)
        .map(|i| ((i.wrapping_mul(2_654_435_761) ^ seed) >> 13) as u8)
        .collect()
}

/// A minimal valid baseline JPEG, `w` × `h` (multiples of 8), 3
/// components, mid grey: one-code Huffman tables (DC category 0, AC EOB),
/// so each block is two 0 bits.
fn jpeg(w: u16, h: u16) -> Vec<u8> {
    let mut j = vec![0xFF, 0xD8, 0xFF, 0xE0, 0, 16];
    j.extend(b"JFIF\0");
    j.extend([1, 1, 0, 0, 1, 0, 1, 0, 0]);
    j.extend([0xFF, 0xDB, 0, 67, 0]);
    j.extend([1u8; 64]);
    j.extend([0xFF, 0xC0, 0, 17, 8]);
    j.extend(h.to_be_bytes());
    j.extend(w.to_be_bytes());
    j.push(3);
    for id in 1..=3 {
        j.extend([id, 0x11, 0]);
    }
    for class in [0x00, 0x10] {
        j.extend([0xFF, 0xC4, 0, 20, class, 1]);
        j.extend([0u8; 15]);
        j.push(0);
    }
    j.extend([0xFF, 0xDA, 0, 12, 3, 1, 0, 2, 0, 3, 0, 0, 63, 0]);
    let bits = usize::from(w / 8) * usize::from(h / 8) * 3 * 2;
    j.extend(vec![0u8; bits / 8]);
    if bits % 8 != 0 {
        j.push(0xFF >> (bits % 8));
    }
    j.extend([0xFF, 0xD9]);
    j
}

// ------------------------------------------------------------ reading

/// One content-stream operator with its operands (arrays and hex strings
/// kept whole).
#[derive(Debug, Clone, PartialEq)]
struct Op {
    op: String,
    args: Vec<String>,
}

fn ops(s: &str) -> Vec<Op> {
    let mut out = vec![];
    let mut args = vec![];
    let mut toks = s.split_ascii_whitespace();
    while let Some(t) = toks.next() {
        if t == "[" {
            let mut a = String::from("[");
            for x in toks.by_ref() {
                a.push(' ');
                a.push_str(x);
                if x == "]" {
                    break;
                }
            }
            args.push(a);
        } else if t.starts_with('<') || t.starts_with('/') || t.parse::<f64>().is_ok() {
            args.push(t.to_string());
        } else {
            out.push(Op {
                op: t.to_string(),
                args: std::mem::take(&mut args),
            });
        }
    }
    out
}

fn f(s: &str) -> f64 {
    ok(s.parse::<f64>())
}

/// A text object: Tm x, y, font resource, size, characters, rg, Tz.
#[derive(Debug, Clone, Default, PartialEq)]
struct Bt {
    x: f64,
    y: f64,
    font: String,
    size: f64,
    text: String,
    rgb: Vec<String>,
    tz: f64,
}

fn texts(ops: &[Op]) -> Vec<Bt> {
    let mut out = vec![];
    let mut cur: Option<Bt> = None;
    for o in ops {
        match (o.op.as_str(), cur.as_mut()) {
            ("BT", _) => cur = Some(Bt::default()),
            ("Tm", Some(b)) => {
                b.x = f(&o.args[4]);
                b.y = f(&o.args[5]);
            }
            ("Tf", Some(b)) => {
                b.font = o.args[0].clone();
                b.size = f(&o.args[1]);
            }
            ("Tj", Some(b)) => b.text += &chars_of(o.args[0].trim_matches(['<', '>'])),
            ("rg", Some(b)) => b.rgb = o.args.clone(),
            ("Tz", Some(b)) => b.tz = f(&o.args[0]),
            ("ET", Some(_)) => out.extend(cur.take()),
            _ => {}
        }
    }
    out
}

struct Doc<'a> {
    rd: PdfReader<'a>,
    pages: Vec<u32>,
}

fn doc(pdf: &[u8]) -> Doc<'_> {
    let rd = some(PdfReader::parse(pdf), "reader");
    let root = some(rd.get("Root").and_then(|r| rd.resolve(r)), "catalog");
    let node = some(root.get("Pages").and_then(|p| rd.resolve(p)), "Pages");
    let pages = match node.get("Kids") {
        Some(PdfObj::Array(a)) => a.iter().filter_map(PdfObj::reference).collect(),
        _ => vec![],
    };
    Doc { rd, pages }
}

impl Doc<'_> {
    fn page(&self, i: usize) -> PdfObj {
        some(self.rd.object(self.pages[i]), "page")
    }
    /// The page's content streams, decoded.
    fn streams(&self, i: usize) -> Vec<String> {
        let refs: Vec<u32> = match self.page(i).get("Contents") {
            Some(PdfObj::Ref(n, _)) => vec![*n],
            Some(PdfObj::Array(a)) => a.iter().filter_map(PdfObj::reference).collect(),
            _ => vec![],
        };
        refs.iter()
            .map(|&n| {
                let d = some(self.rd.object(n).and_then(|o| o.decoded()), "content");
                String::from_utf8_lossy(&d).into_owned()
            })
            .collect()
    }
    fn content(&self, i: usize) -> String {
        self.streams(i).concat()
    }
    /// Content with CR LF as spaces, for the spec's one-line excerpts.
    fn flat(&self, i: usize) -> String {
        self.content(i).replace("\r\n", " ")
    }
    fn resources(&self, i: usize) -> PdfObj {
        some(self.page(i).get("Resources").cloned(), "Resources")
    }
    fn xobject(&self, i: usize, name: &str) -> Option<u32> {
        self.resources(i).get("XObject")?.get(name)?.reference()
    }
    fn font(&self, i: usize, name: &str) -> Option<u32> {
        self.resources(i).get("Font")?.get(name)?.reference()
    }
    fn base_font(&self, n: u32) -> String {
        let o = some(self.rd.object(n), "font");
        o.get("BaseFont")
            .and_then(PdfObj::name)
            .unwrap_or("")
            .to_string()
    }
    fn obj(&self, o: &PdfObj) -> PdfObj {
        some(self.rd.resolve(o), "object")
    }
    fn proc_set(&self, i: usize) -> Vec<String> {
        match self.resources(i).get("ProcSet") {
            Some(PdfObj::Array(a)) => a
                .iter()
                .filter_map(|x| x.name().map(String::from))
                .collect(),
            _ => vec![],
        }
    }
}

fn name(o: &PdfObj, k: &str) -> String {
    o.get(k).and_then(PdfObj::name).unwrap_or("").to_string()
}

fn int(o: &PdfObj, k: &str) -> i64 {
    o.get(k).and_then(PdfObj::int).unwrap_or(-1)
}

fn raw(o: &PdfObj) -> Vec<u8> {
    match o {
        PdfObj::Stream(_, d) => d.clone(),
        _ => vec![],
    }
}

/// Checks every file gets: xref offsets, operator whitelist, first line,
/// q/Q balanced over each page's streams taken together.
fn general(t: &mut Tally, label: &str, pdf: &[u8]) {
    let d = doc(pdf);
    let bad: Vec<u32> =
        d.rd.xref
            .iter()
            .filter(|(n, o)| !pdf[**o..].starts_with(format!("{n} 0 obj\r\n").as_bytes()))
            .map(|(n, _)| *n)
            .collect();
    t.check(&format!("{label}: xref offsets"), bad.is_empty(), || {
        format!("{bad:?}")
    });
    let mut unknown = vec![];
    let mut balanced = true;
    let mut first = true;
    for i in 0..d.pages.len() {
        let s = d.content(i);
        first &= s.starts_with("1 0 0 -1 0 842 cm\r\n");
        let mut depth = 0i32;
        for o in ops(&s) {
            if !OPERATORS.contains(&o.op.as_str()) {
                unknown.push(o.op.clone());
            }
            depth += match o.op.as_str() {
                "q" => 1,
                "Q" => -1,
                _ => 0,
            };
            balanced &= depth >= 0;
        }
        balanced &= depth == 0;
    }
    t.check(
        &format!("{label}: operator whitelist (no J j gs Tr TL T* TJ)"),
        unknown.is_empty(),
        || format!("{unknown:?}"),
    );
    t.check(
        &format!("{label}: q/Q balanced across the page's streams"),
        balanced,
        String::new,
    );
    t.check(&format!("{label}: first line"), first, String::new);
}

// ------------------------------------------------------------ building

fn b(top: f64, left: f64, bottom: f64, right: f64) -> Bounds {
    Bounds {
        top,
        left,
        bottom,
        right,
    }
}

fn page(shapes: Vec<Shape>) -> PdfPage {
    PdfPage {
        groups: vec![Group {
            bounds: b(20.0, 12.0, 800.0, 583.0),
            shapes,
            cut: None,
            starts: true,
        }],
    }
}

fn opts() -> PdfOptions {
    PdfOptions {
        date: PdfDate {
            year: 2026,
            month: 12,
            day: 1,
            hour: 9,
            minute: 49,
            second: 24,
            offset_minutes: 60,
        },
        ..PdfOptions::default()
    }
}

fn write(pages: &[PdfPage], fonts: &[Font]) -> Vec<u8> {
    ok(write_pdf(pages, &PageSetup::default(), fonts, &opts()))
}

fn block(bounds: Bounds, runs: Vec<Run>, align: Align, wrap: bool) -> Shape {
    Shape::Block(TextBlock {
        bounds,
        runs,
        align,
        wrap,
    })
}

fn run(text: &str, font: usize, size: f64, face: u16) -> Run {
    Run {
        face,
        ..Run::new(text, font, size)
    }
}

fn close(a: f64, b: f64) -> bool {
    (a - b).abs() < 1e-6
}

// ------------------------------------------------------------ the vectors

#[test]
fn prn02v11_vectors() {
    let mut t = Tally::default();
    let (regular, bold, italic, courier, bold_italic) = (
        face(400, 0, false),
        face(700, 0, false),
        face(400, -12, false),
        face(400, 0, true),
        face(700, -12, false),
    );
    let fonts = [
        Font {
            name: "Synth",
            family: "Synth",
            data: &regular,
        },
        Font {
            name: "Synth-Bold",
            family: "Synth",
            data: &bold,
        },
        Font {
            name: "Synth-Italic",
            family: "Synth",
            data: &italic,
        },
        Font {
            name: "SynthMono",
            family: "SynthMono",
            data: &courier,
        },
        Font {
            name: "Synth-BoldItalic",
            family: "Synth",
            data: &bold_italic,
        },
    ];
    let (reg, bld, ita, mono, bi) = (0, 1, 2, 3, 4);

    t.check(
        "subset tags AAAAAB+ AAAAAC+ AAAAAD+ … AAAABA+",
        subset_tag(0) == "AAAAAB+"
            && subset_tag(1) == "AAAAAC+"
            && subset_tag(2) == "AAAAAD+"
            && subset_tag(24) == "AAAAAZ+"
            && subset_tag(25) == "AAAABA+",
        || subset_tag(25),
    );

    f09(&mut t);
    f10(&mut t);
    f11_f13(&mut t);
    f14(&mut t, &fonts, [reg, bld, ita, mono]);
    f15(&mut t, &fonts, reg);
    f16(&mut t, &fonts, reg);
    f17(&mut t);
    f18(&mut t);
    f19(&mut t, &fonts, [reg, bld, ita, bi]);

    t.report("PRN-02 v1.1");
}

/// F09: container with a JPEG; §2.8.1 second stream; XObject sharing.
fn f09(t: &mut Tally) {
    let jpg = jpeg(64, 48);
    t.check(
        "JPEG built here: SOF read as 64 × 48 × 3",
        image::jpeg_info(&jpg) == Some((64, 48, 3)),
        || format!("{:?}", image::jpeg_info(&jpg)),
    );
    let field = b(100.0, 50.0, 194.0, 176.0); // 126 × 94
    let img = Shape::Image {
        bounds: field,
        data: jpg.clone().into(),
    };
    let frame = Shape::Fill {
        bounds: b(0.0, 0.0, 1.0, 10.0),
        rgb: [0.5; 3],
    };
    let pdf = write(
        &[
            page(vec![frame.clone(), img.clone(), frame.clone()]),
            page(vec![frame.clone()]),
            page(vec![img]),
        ],
        &[],
    );
    general(t, "F09", &pdf);
    let d = doc(&pdf);
    let streams = d.streams(0);
    let contents_array =
        matches!(d.page(0).get("Contents"), Some(PdfObj::Array(a)) if a.len() == 2);
    t.check(
        "F09 /Contents [ a b ]: second stream starts at the image",
        contents_array
            && streams.len() == 2
            && streams[1].starts_with("q\r\n1 0 0 -1 31 71 cm\r\n/Fm1 Do\r\nQ\r\n")
            && !streams[0].contains("Do"),
        || format!("{streams:?}"),
    );
    let depth = |s: &str| {
        ops(s).iter().fold(0i32, |d, o| match o.op.as_str() {
            "q" => d + 1,
            "Q" => d - 1,
            _ => d,
        })
    };
    t.check(
        "F09 q/Q nesting continues across the two streams",
        streams.len() == 2
            && depth(&streams[0]) > 0
            && depth(&streams[0]) + depth(&streams[1]) == 0,
        String::new,
    );
    t.check(
        "F09 page without text: /ProcSet [ /PDF ], /XObject << /Fm1 >>",
        d.proc_set(0) == ["PDF"] && d.xobject(0, "Fm1").is_some(),
        || format!("{:?}", d.proc_set(0)),
    );
    t.check(
        "F09 page without image: one stream, no /XObject",
        matches!(d.page(1).get("Contents"), Some(PdfObj::Ref(..)))
            && d.resources(1).get("XObject").is_none(),
        String::new,
    );
    let fm = some(d.xobject(0, "Fm1"), "Fm1");
    t.check(
        "§2.8.1 the same image shares one XObject between pages",
        d.xobject(2, "Fm1") == Some(fm),
        String::new,
    );
    let form = some(d.rd.object(fm), "form");
    let body = String::from_utf8_lossy(&some(form.decoded(), "form data")).replace("\r\n", " ");
    let res = d.obj(some(form.get("Resources"), "form resources"));
    let im = d.obj(some(res.get("XObject").and_then(|x| x.get("Im1")), "Im1"));
    let bbox = match form.get("BBox") {
        Some(PdfObj::Array(a)) => a.iter().filter_map(PdfObj::int).collect(),
        _ => vec![],
    };
    t.check(
        "F09 Form XObject: /BBox = pixel size, q 64 0 0 48 0 0 cm /Im1 Do Q",
        name(&form, "Subtype") == "Form"
            && int(&form, "FormType") == 1
            && bbox == [0, 0, 64, 48]
            && body.trim() == "q 64 0 0 48 0 0 cm /Im1 Do Q",
        || body.clone(),
    );
    t.check(
        "F09 form /ProcSet [ /ImageC /PDF ]",
        matches!(res.get("ProcSet"), Some(PdfObj::Array(a))
            if a.iter().filter_map(PdfObj::name).collect::<Vec<_>>() == ["ImageC", "PDF"]),
        String::new,
    );
    t.check(
        "F09 image /DCTDecode /DeviceRGB 64 × 48, 8 bits, the file's bytes unchanged",
        name(&im, "Filter") == "DCTDecode"
            && name(&im, "ColorSpace") == "DeviceRGB"
            && int(&im, "Width") == 64
            && int(&im, "Height") == 48
            && int(&im, "BitsPerComponent") == 8
            && raw(&im) == jpg
            && im.get("SMask").is_none()
            && im.get("Decode").is_none()
            && im.get("Interpolate").is_none()
            && im.get("Intent").is_none(),
        String::new,
    );
    t.check(
        "F09 deterministic output",
        pdf == write(
            &[
                page(vec![
                    frame.clone(),
                    Shape::Image {
                        bounds: field,
                        data: jpg.clone().into(),
                    },
                    frame.clone(),
                ]),
                page(vec![frame.clone()]),
                page(vec![Shape::Image {
                    bounds: field,
                    data: jpg.into(),
                }]),
            ],
            &[],
        ),
        String::new,
    );
}

/// F10: PNGs (RGBA, RGB, grey, grey + alpha, palette + tRNS).
fn f10(t: &mut Tally) {
    let (w, h) = (64u32, 48u32);
    let n = (w * h) as usize;
    let rgba = pattern(n * 4, 7);
    let rgb: Vec<u8> = rgba.chunks(4).flat_map(|c| c[..3].to_vec()).collect();
    let alpha: Vec<u8> = rgba.chunks(4).map(|c| c[3]).collect();
    let grey = pattern(n, 3);
    let ga: Vec<u8> = grey
        .iter()
        .zip(&alpha)
        .flat_map(|(&g, &a)| [g, a])
        .collect();
    let pal: Vec<u8> = (0..16u8).flat_map(|i| [i * 16, 255 - i * 16, i]).collect();
    let trns: Vec<u8> = (0..16u8).map(|i| i * 17).collect();
    let idx: Vec<u8> = pattern(n, 11).iter().map(|v| v % 16).collect();
    let pal_rgb: Vec<u8> = idx
        .iter()
        .flat_map(|&i| pal[3 * usize::from(i)..3 * usize::from(i) + 3].to_vec())
        .collect();
    let pal_a: Vec<u8> = idx.iter().map(|&i| trns[usize::from(i)]).collect();

    let cases: [(&str, Vec<u8>, &str, Vec<u8>, Option<Vec<u8>>); 5] = [
        (
            "RGBA",
            png(w, h, 6, 4, &rgba, &[]),
            "DeviceRGB",
            rgb.clone(),
            Some(alpha.clone()),
        ),
        (
            "RGB opaque",
            png(w, h, 2, 3, &rgb, &[]),
            "DeviceRGB",
            rgb.clone(),
            None,
        ),
        (
            "grey",
            png(w, h, 0, 1, &grey, &[]),
            "DeviceGray",
            grey.clone(),
            None,
        ),
        (
            "grey + alpha",
            png(w, h, 4, 2, &ga, &[]),
            "DeviceGray",
            grey.clone(),
            Some(alpha.clone()),
        ),
        (
            "palette + tRNS",
            png(w, h, 3, 1, &idx, &[(b"PLTE", &pal), (b"tRNS", &trns)]),
            "DeviceRGB",
            pal_rgb.clone(),
            Some(pal_a.clone()),
        ),
    ];
    for (label, file, space, color, mask) in cases {
        let dec = image::decode_png(&file);
        t.check(
            &format!("F10 PNG decoder {label}: unfiltered pixels (filters 0–4)"),
            dec.as_ref()
                .is_some_and(|p| p.color == color && p.alpha == mask),
            String::new,
        );
        let pdf = write(
            &[page(vec![Shape::Image {
                bounds: b(0.0, 0.0, 100.0, 100.0),
                data: file.into(),
            }])],
            &[],
        );
        general(t, &format!("F10 {label}"), &pdf);
        let d = doc(&pdf);
        let fm = some(d.xobject(0, "Fm1"), "Fm1");
        let form = some(d.rd.object(fm), "form");
        let res = d.obj(some(form.get("Resources"), "res"));
        let im = d.obj(some(res.get("XObject").and_then(|x| x.get("Im1")), "Im1"));
        let pixels = inflate(&raw(&im)[2..]);
        t.check(
            &format!("F10 {label}: /FlateDecode {space} 8 bits, recompressed = the pixels"),
            name(&im, "Filter") == "FlateDecode"
                && name(&im, "ColorSpace") == space
                && int(&im, "BitsPerComponent") == 8
                && int(&im, "Width") == 64
                && int(&im, "Height") == 48
                && pixels.as_deref() == Some(color.as_slice()),
            || {
                format!(
                    "{} {}",
                    name(&im, "ColorSpace"),
                    pixels.map_or(0, |p| p.len())
                )
            },
        );
        let proc = if space == "DeviceGray" {
            "ImageB"
        } else {
            "ImageC"
        };
        t.check(
            &format!("F10 {label}: form /ProcSet [ /{proc} /PDF ]"),
            matches!(res.get("ProcSet"), Some(PdfObj::Array(a))
                if a.first().and_then(PdfObj::name) == Some(proc)),
            String::new,
        );
        let smask = im.get("SMask").map(|m| d.obj(m));
        match (&mask, smask) {
            (Some(a), Some(m)) => {
                t.check(
                    &format!("F10 {label}: /SMask DeviceGray 8 bits = the alpha"),
                    name(&m, "ColorSpace") == "DeviceGray"
                        && int(&m, "BitsPerComponent") == 8
                        && name(&m, "Filter") == "FlateDecode"
                        && int(&m, "Width") == 64
                        && inflate(&raw(&m)[2..]).as_deref() == Some(a.as_slice()),
                    String::new,
                );
                // The unused Form around the mask: a Form whose /Im1 is the mask.
                let mask_ref = im.get("SMask").and_then(PdfObj::reference);
                let wrappers: Vec<u32> =
                    d.rd.xref
                        .keys()
                        .copied()
                        .filter(|&n| {
                            let Some(o) = d.rd.object(n) else {
                                return false;
                            };
                            name(&o, "Subtype") == "Form"
                                && o.get("Resources")
                                    .and_then(|r| d.rd.resolve(r))
                                    .and_then(|r| r.get("XObject")?.get("Im1")?.reference())
                                    == mask_ref
                        })
                        .collect();
                let referenced = d.xobject(0, "Fm1");
                t.check(
                    &format!(
                        "F10 {label}: an unused Form wraps the mask (ImageB), no page uses it"
                    ),
                    wrappers.len() == 1 && referenced != wrappers.first().copied(),
                    || format!("{wrappers:?}"),
                );
            }
            (None, None) => t.check(&format!("F10 {label}: no mask"), true, String::new),
            _ => t.check(&format!("F10 {label}: mask presence"), false, String::new),
        }
    }
    t.check(
        "F10 unsupported PNG (16-bit) refused, draws nothing",
        {
            let mut p = png(1, 1, 2, 3, &[1, 2, 3], &[]);
            p[24] = 16;
            image::decode_png(&p).is_none()
                && !doc(&write(
                    &[page(vec![Shape::Image {
                        bounds: b(0.0, 0.0, 10.0, 10.0),
                        data: p.into(),
                    }])],
                    &[],
                ))
                .content(0)
                .contains("Do")
        },
        String::new,
    );
}

/// F11–F13: shapes and lines (§2.8.3).
fn f11_f13(t: &mut Tally) {
    let blue = Stroke {
        width: 2.0,
        rgb: [0.0, 0.0, 1.0],
    };
    let shapes = vec![
        Shape::Path {
            bounds: b(0.0, 0.0, 60.0, 160.0),
            geometry: Geometry::Rect { radius: 0.0 },
            fill: Some([1.0, 0.8, 0.0]),
            stroke: Some(blue),
            dash: Dash::Solid,
        },
        Shape::Path {
            bounds: b(100.0, 0.0, 160.0, 160.0),
            geometry: Geometry::Rect { radius: 10.0 },
            fill: Some([0.0, 1.0, 0.0]),
            stroke: Some(Stroke {
                width: 1.0,
                rgb: [1.0, 0.0, 0.0],
            }),
            dash: Dash::Solid,
        },
        Shape::Path {
            bounds: b(200.0, 0.0, 260.0, 120.0),
            geometry: Geometry::Ellipse,
            fill: Some([0.0, 1.0, 1.0]),
            stroke: Some(Stroke {
                width: 1.0,
                rgb: [0.0; 3],
            }),
            dash: Dash::Solid,
        },
        Shape::Path {
            bounds: b(300.0, 0.0, 301.0, 440.0),
            geometry: Geometry::Line,
            fill: None,
            stroke: Some(Stroke {
                width: 4.0,
                rgb: [0.0; 3],
            }),
            dash: Dash::Solid,
        },
        Shape::Path {
            bounds: b(320.0, 0.0, 321.0, 440.0),
            geometry: Geometry::Line,
            fill: None,
            stroke: Some(blue),
            dash: Dash::Dashed,
        },
        Shape::Path {
            bounds: b(340.0, 0.0, 341.0, 440.0),
            geometry: Geometry::Line,
            fill: None,
            stroke: Some(blue),
            dash: Dash::Dotted,
        },
    ];
    let pdf = write(&[page(shapes)], &[]);
    general(t, "F11–F13", &pdf);
    let d = doc(&pdf);
    let s = d.flat(0);
    t.check(
        "F11 rectangle: fill inset by the border, f*",
        s.contains("1 0.8 0 rg 2 2 m 158 2 l 158 58 l 2 58 l 2 2 l h h f*"),
        || s.clone(),
    );
    t.check(
        "F11 rectangle: 4 sides stroked separately on the border's centre line",
        s.contains(
            "2 w 0 0 1 RG 0 1 m 160 1 l S 2 w 0 0 1 RG 0 59 m 160 59 l S \
             2 w 0 0 1 RG 159 2 m 159 58 l S 2 w 0 0 1 RG 1 2 m 1 58 l S",
        ),
        String::new,
    );
    t.check(
        "F12 rounded corner: one c at 0.5523 × radius",
        s.contains("150 0 l 155.522848 0 160 4.477152 160 10 c"),
        String::new,
    );
    t.check(
        "F12 rounded border: filled ring (border colour as rg, outer + inner, f*)",
        s.contains("1 0 0 rg 10 0 m") && {
            let ring = &s[some(s.find("1 0 0 rg 10 0 m"), "ring")..];
            let end = some(ring.find("f*"), "f*");
            ring[..end].matches(" m ").count() == 2 && ring[..end].matches(" c ").count() == 8
        },
        String::new,
    );
    t.check(
        "F12 rounded fill: the inner path (inset 1, radius 9), f*, before the ring",
        s.contains("0 1 0 rg 10 1 m 150 1 l") && s.find("0 1 0 rg") < s.find("1 0 0 rg"),
        String::new,
    );
    t.check(
        "F12 ellipse: 4 c from the left end; ring f*",
        s.contains("0 0 0 rg 0 30 m 0 13.431456 26.862912 0 60 0 c")
            && s.contains("0 1 1 rg 1 30 m"),
        String::new,
    );
    t.check(
        "F13 line: w, extended by w/2 along its direction",
        s.contains("4 w 0 0 0 RG -1.995465 -0.004535 m 441.995465 1.004535 l S"),
        String::new,
    );
    t.check(
        "F13 dashed 2 pt: [ 6.054748 6.054748 ] 0 d; dotted: [ 1.999985 1.999985 ] 0 d",
        s.contains("[ 6.054748 6.054748 ] 0 d") && s.contains("[ 1.999985 1.999985 ] 0 d"),
        String::new,
    );
    let o = ops(&d.content(0));
    t.check(
        "F11–F13 no J, j, gs, cs, sc",
        !o.iter()
            .any(|x| ["J", "j", "gs", "cs", "sc", "CS", "SC"].contains(&x.op.as_str())),
        String::new,
    );
}

/// F14: runs in four faces; separate subsets; per-face descriptors.
fn f14(t: &mut Tally, fonts: &[Font], [reg, bld, ita, mono]: [usize; 4]) {
    let runs = vec![
        run("Normal ", reg, 12.0, 0),
        run("Gras ", bld, 12.0, 0),
        Run {
            rgb: [1.0, 0.0, 0.0],
            ..run("Mono ", mono, 12.0, 0)
        },
        run("Italique", ita, 12.0, 0),
    ];
    let sizes = vec![
        run("a", reg, 9.0, 0),
        run("b", reg, 16.0, 0),
        run("c", reg, 28.0, 0),
    ];
    let pdf = write(
        &[page(vec![
            block(b(0.0, 0.0, 40.0, 400.0), runs, Align::Left, false),
            block(b(50.0, 0.0, 90.0, 400.0), sizes, Align::Left, false),
        ])],
        fonts,
    );
    general(t, "F14", &pdf);
    let d = doc(&pdf);
    let tx = texts(&ops(&d.content(0)));
    let xs: Vec<f64> = tx.iter().take(4).map(|b| b.x).collect();
    // Advances: 6 pt per glyph, 3 pt per space; mono 7.2 pt.
    t.check(
        "F14 one BT per run, Tm x = the run's start, shared baseline",
        tx.len() == 7
            && tx[..4].iter().map(|b| b.text.as_str()).collect::<Vec<_>>()
                == ["Normal ", "Gras ", "Mono ", "Italique"]
            && close(xs[0], 0.0)
            && close(xs[1], 39.0)
            && close(xs[2], 66.0)
            && close(xs[3], 66.0 + 36.0)
            && tx[..4].iter().all(|b| close(b.y, 9.6)),
        || format!("{tx:?}"),
    );
    t.check(
        "F14 rg inside BT per run; 100 Tz",
        tx[2].rgb == ["1", "0", "0"]
            && tx[0].rgb == ["0", "0", "0"]
            && tx.iter().all(|b| b.tz == 100.0),
        String::new,
    );
    t.check(
        "F14 sizes 9 16 28 on one baseline (28 pt ascent), x advancing",
        tx[4..].iter().map(|b| b.size).collect::<Vec<_>>() == [9.0, 16.0, 28.0]
            && tx[4..].iter().all(|b| close(b.y, 22.4))
            && close(tx[5].x, 4.5)
            && close(tx[6].x, 12.5),
        || format!("{:?}", &tx[4..]),
    );
    let names: Vec<String> = (1..=4)
        .map(|k| d.base_font(some(d.font(0, &format!("FN{k}")), "FN")))
        .collect();
    t.check(
        "F14 one Type0 subset per face, tags in order of first use",
        names
            == [
                "AAAAAB+Synth",
                "AAAAAC+Synth-Bold",
                "AAAAAD+SynthMono",
                "AAAAAE+Synth-Italic",
            ],
        || format!("{names:?}"),
    );
    let desc = |k: usize| {
        let t0 = some(
            d.rd.object(some(d.font(0, &format!("FN{k}")), "FN")),
            "Type0",
        );
        let cid = match t0.get("DescendantFonts") {
            Some(PdfObj::Array(a)) => d.obj(&a[0]),
            _ => PdfObj::Null,
        };
        d.obj(some(cid.get("FontDescriptor"), "descriptor"))
    };
    let (dr, db, dm, di) = (desc(1), desc(2), desc(3), desc(4));
    t.check(
        "F14 descriptors: weight 700 bold, ItalicAngle -12 Flags 98, fixed Flags 35, else 400 / 0 / 34",
        int(&dr, "FontWeight") == 400
            && int(&dr, "Flags") == 34
            && int(&dr, "ItalicAngle") == 0
            && int(&db, "FontWeight") == 700
            && int(&db, "Flags") == 34
            && int(&di, "ItalicAngle") == -12
            && int(&di, "Flags") == 98
            && int(&dm, "Flags") == 35,
        String::new,
    );
    let o = ops(&d.content(0));
    t.check(
        "F14 no synthetic bold or slant (no Tr, upright Tm)",
        !o.iter().any(|x| x.op == "Tr")
            && o.iter()
                .filter(|x| x.op == "Tm")
                .all(|x| x.args[..4] == ["1", "0", "0", "-1"]),
        String::new,
    );
    t.check(
        "F14 each run in its own q q BT … ET Q Q",
        d.flat(0).matches("q q BT ").count() == 7 && d.flat(0).matches(" ET Q Q").count() == 7,
        String::new,
    );
}

/// F15: decorations, highlight, super/subscript, condensed / extended.
fn f15(t: &mut Tally, fonts: &[Font], reg: usize) {
    let r = |text: &str, face| run(text, reg, 12.0, face);
    let lines = [
        r("ab ", FACE_UNDERLINE),
        r("ab ", FACE_WORD_UNDERLINE),
        r("ab ", FACE_DOUBLE_UNDERLINE),
        r("ab", FACE_STRIKE),
        r("ab", FACE_HIGHLIGHT),
        r("ab", FACE_SUPERSCRIPT),
        r("ab", FACE_SUBSCRIPT),
        r("ab", FACE_CONDENSED),
        r("ab", FACE_EXTENDED),
    ];
    let shapes: Vec<Shape> = lines
        .iter()
        .enumerate()
        .map(|(i, x)| {
            let top = 40.0 * i as f64;
            block(
                b(top, 0.0, top + 30.0, 200.0),
                vec![x.clone()],
                Align::Left,
                false,
            )
        })
        .collect();
    let pdf = write(&[page(shapes)], fonts);
    general(t, "F15", &pdf);
    let d = doc(&pdf);
    let s = d.flat(0);
    // Baseline 9.6 (ascent 0.8 × 12); "ab " = 15 pt, "ab" = 12 pt.
    t.check(
        "F15 underline: 1 w at y+1 after ET, trailing space included",
        s.contains("ET 1 w 0 10.6 m 15 10.6 l S Q Q"),
        || s.clone(),
    );
    t.check(
        "F15 word underline: without the trailing space",
        s.contains("ET 1 w 0 10.6 m 12 10.6 l S Q Q"),
        String::new,
    );
    t.check(
        "F15 double underline: y+1 and y+3",
        s.contains("ET 1 w 0 10.6 m 15 10.6 l S 1 w 0 12.6 m 15 12.6 l S Q Q"),
        String::new,
    );
    t.check(
        "F15 strikethrough: y−5",
        s.contains("ET 1 w 0 4.6 m 12 4.6 l S Q Q"),
        String::new,
    );
    t.check(
        "F15 lines have no RG of their own",
        !s.contains(" RG "),
        String::new,
    );
    t.check(
        "F15 highlight: f rectangle in the highlight colour before the text",
        s.contains("q q 1 1 0 rg 0 0 m 12 0 l 12 12 l 0 12 l h f BT"),
        String::new,
    );
    let tx = texts(&ops(&d.content(0)));
    t.check(
        "F15 superscript / subscript: size 7, baseline −6 / +3",
        tx.len() == 9
            && tx[5].size == 7.0
            && close(tx[5].y, 3.6)
            && tx[6].size == 7.0
            && close(tx[6].y, 12.6),
        || format!("{:?}", &tx[5..7]),
    );
    t.check(
        "F15 condensed 90 Tz, extended 110 Tz",
        tx.len() == 9 && tx[7].tz == 90.0 && tx[8].tz == 110.0,
        String::new,
    );
}

/// F16 and §2.8.5: wrapping, pitch, alignment, overflow.
fn f16(t: &mut Tally, fonts: &[Font], reg: usize) {
    let text = "Le texte long est coupe entre les mots pour tenir dans le champ etroit";
    let pdf = write(
        &[page(vec![
            block(
                b(0.0, 0.0, 200.0, 160.0),
                vec![run(text, reg, 12.0, 0)],
                Align::Left,
                true,
            ),
            block(
                b(220.0, 0.0, 240.0, 300.0),
                vec![run("Droite", reg, 12.0, 0)],
                Align::Right,
                true,
            ),
            block(
                b(260.0, 0.0, 280.0, 300.0),
                vec![run("Centre", reg, 12.0, 0)],
                Align::Center,
                true,
            ),
            block(
                b(300.0, 0.0, 316.0, 100.0),
                vec![run("un deux trois quatre", reg, 12.0, 0)],
                Align::Left,
                true,
            ),
            block(
                b(340.0, 0.0, 380.0, 300.0),
                vec![run("a\rb", reg, 10.0, 0)],
                Align::Left,
                false,
            ),
        ])],
        fonts,
    );
    general(t, "F16", &pdf);
    let d = doc(&pdf);
    let tx = texts(&ops(&d.content(0)));
    let wrapped: Vec<&str> = tx
        .iter()
        .take_while(|b| b.x == 0.0 && b.size == 12.0)
        .map(|b| b.text.as_str())
        .collect();
    let width = |s: &str| {
        s.trim_end()
            .chars()
            .map(|c| if c == ' ' { 3.0 } else { 6.0 })
            .sum::<f64>()
    };
    let n = wrapped.len();
    t.check(
        "F16 one BT per line, breaks between words, each line within 160 pt",
        n > 2
            && wrapped.concat() == text
            && wrapped[..n - 1].iter().all(|l| l.ends_with(' '))
            && wrapped.iter().all(|l| width(l) <= 160.0)
            && wrapped.windows(2).all(|w| {
                width(&format!("{}{}", w[0], w[1].split(' ').next().unwrap_or(""))) > 160.0
            }),
        || format!("{wrapped:?}"),
    );
    let ys: Vec<f64> = tx.iter().take(n).map(|b| b.y).collect();
    t.check(
        "F16 pitch 15 pt for 12 pt text",
        ys.windows(2).all(|w| close(w[1] - w[0], 15.0)),
        || format!("{ys:?}"),
    );
    let right = tx.iter().find(|b| b.text == "Droite").map(|b| b.x);
    let centre = tx.iter().find(|b| b.text == "Centre").map(|b| b.x);
    t.check(
        "§2.8.5 right: x = width − line width; centred: half",
        right == Some(300.0 - 36.0) && centre == Some((300.0 - 36.0) / 2.0),
        || format!("{right:?} {centre:?}"),
    );
    let over: Vec<&Bt> = tx
        .iter()
        .filter(|b| b.text.starts_with("un") || b.text == "quatre")
        .collect();
    t.check(
        "§2.8.5 overflow: second line still written (y + 15), the clip hides it",
        over.len() == 2
            && close(over[1].y - over[0].y, 15.0)
            && d.flat(0)
                .contains("0 300 m 100 300 l 100 316 l 0 316 l h W n"),
        || format!("{over:?}"),
    );
    let ab: Vec<&Bt> = tx.iter().filter(|b| b.size == 10.0).collect();
    t.check(
        "§2.8.5 explicit return: new line at 1.25 × size (🔸 scaled pitch)",
        ab.len() == 2 && close(ab[1].y - ab[0].y, 12.5),
        String::new,
    );
    t.check(
        "F16 no TL, T*, ', \", TJ",
        !ops(&d.content(0))
            .iter()
            .any(|o| ["TL", "T*", "'", "\"", "TJ"].contains(&o.op.as_str())),
        String::new,
    );
}

/// F17: chart raster with SMask at 4 px per pt; vector frame.
fn f17(t: &mut Tally) {
    let (w, h) = (160u32, 80u32);
    let rgba = pattern((w * h * 4) as usize, 5);
    let chart = |top: f64| {
        vec![
            Shape::Path {
                bounds: b(top, 0.0, top + 40.0, 80.0),
                geometry: Geometry::Rect { radius: 0.0 },
                fill: None,
                stroke: Some(Stroke {
                    width: 1.0,
                    rgb: [0.839216, 0.831373, 0.792157],
                }),
                dash: Dash::Solid,
            },
            Shape::ChartImage {
                bounds: b(top, 0.0, top + 20.0, 40.0),
                width: w,
                height: h,
                rgba: rgba.clone(),
            },
        ]
    };
    let pdf = write(&[page(chart(0.0)), page(chart(100.0))], &[]);
    general(t, "F17", &pdf);
    let d = doc(&pdf);
    let s = d.flat(0);
    t.check(
        "F17 placed with 0.25 0 0 -0.25 0 h/4 cm /Fm1 Do; frame stays vector",
        s.contains("q 0.25 0 0 -0.25 0 20 cm /Fm1 Do Q")
            && s.contains("0.839216 0.831373 0.792157 RG"),
        || s.clone(),
    );
    let fm = some(d.xobject(0, "Fm1"), "Fm1");
    let form = some(d.rd.object(fm), "form");
    let body = String::from_utf8_lossy(&some(form.decoded(), "form")).replace("\r\n", " ");
    let res = d.obj(some(form.get("Resources"), "res"));
    let im = d.obj(some(res.get("XObject").and_then(|x| x.get("Im1")), "Im1"));
    let m = im.get("SMask").map(|m| d.obj(m));
    let rgb: Vec<u8> = rgba.chunks(4).flat_map(|c| c[..3].to_vec()).collect();
    let a: Vec<u8> = rgba.chunks(4).map(|c| c[3]).collect();
    t.check(
        "F17 RGB image + 8-bit grey SMask, form q 160 0 0 80 0 0 cm /Im1 Do Q",
        body.trim() == "q 160 0 0 80 0 0 cm /Im1 Do Q"
            && name(&im, "ColorSpace") == "DeviceRGB"
            && inflate(&raw(&im)[2..]).as_deref() == Some(rgb.as_slice())
            && m.as_ref().is_some_and(|m| {
                name(m, "ColorSpace") == "DeviceGray"
                    && inflate(&raw(m)[2..]).as_deref() == Some(a.as_slice())
            }),
        || body.clone(),
    );
    t.check(
        "§2.8.1 the chart's XObject is shared by both pages",
        d.xobject(1, "Fm1") == Some(fm),
        String::new,
    );
}

/// F18: the button icon as vector paths.
fn f18(t: &mut Tally) {
    let k = 0.552;
    let paths = vec![
        IconPath {
            segs: vec![
                Seg::Move(2.0, 2.0),
                Seg::Line(22.0, 2.0),
                Seg::Line(22.0, 22.0),
                Seg::Line(2.0, 22.0),
                Seg::Line(2.0, 2.0),
                Seg::Close,
            ],
            fill: Some([0.0; 3]),
            stroke: None,
        },
        IconPath {
            segs: vec![
                Seg::Move(12.0, 6.0),
                Seg::Curve(12.0 + 6.0 * k, 6.0, 18.0, 12.0 - 6.0 * k, 18.0, 12.0),
                Seg::Curve(18.0, 12.0 + 6.0 * k, 12.0 + 6.0 * k, 18.0, 12.0, 18.0),
                Seg::Curve(12.0 - 6.0 * k, 18.0, 6.0, 12.0 + 6.0 * k, 6.0, 12.0),
                Seg::Curve(6.0, 12.0 - 6.0 * k, 12.0 - 6.0 * k, 6.0, 12.0, 6.0),
                Seg::Close,
            ],
            fill: Some([1.0; 3]),
            stroke: None,
        },
        IconPath {
            segs: vec![Seg::Move(4.0, 20.0), Seg::Line(20.0, 4.0)],
            fill: Some([0.0, 145.0 / 255.0, 206.0 / 255.0]),
            stroke: Some(Stroke {
                width: 2.0,
                rgb: [1.0, 0.0, 0.0],
            }),
        },
    ];
    let pdf = write(
        &[page(vec![Shape::Icon {
            bounds: b(0.0, 0.0, 30.0, 100.0),
            size: 16.0,
            paths,
        }])],
        &[],
    );
    general(t, "F18", &pdf);
    let d = doc(&pdf);
    let s = d.flat(0);
    t.check(
        "F18 scaled 16/24, clip 0 0 24 24",
        s.contains("q 0.666667 0 0 0.666667 42 7 cm 0 0 m 24 0 l 24 24 l 0 24 l h W n"),
        || s.clone(),
    );
    t.check(
        "F18 square f*, circle as 4 c f*, stroked line as B in the icon colour",
        s.contains("0 0 0 rg 2 2 m 22 2 l 22 22 l 2 22 l 2 2 l h f*")
            && s.contains("1 1 1 rg 12 6 m 15.312 6 18 8.688 18 12 c")
            && s.matches(" c ").count() == 4
            && s.contains("2 w 0 0.568627 0.807843 rg 1 0 0 RG 4 20 m 20 4 l B"),
        String::new,
    );
    t.check(
        "F18 no image",
        !s.contains("Do") && d.resources(0).get("XObject").is_none(),
        String::new,
    );
}

/// F19 + §2.8.4 per-page `/FN`: conditional bold blue is just a style.
fn f19(t: &mut Tally, fonts: &[Font], [reg, bld, ita, bi]: [usize; 4]) {
    let field =
        |top: f64, r: Run| block(b(top, 0.0, top + 20.0, 200.0), vec![r], Align::Left, false);
    let blue_bold = Run {
        rgb: [0.0, 0.0, 1.0],
        ..run("12", bld, 16.0, 0)
    };
    let p1 = page(vec![
        field(0.0, blue_bold),
        field(30.0, run("x", reg, 12.0, 0)),
    ]);
    let p2 = page(vec![
        field(0.0, run("9", reg, 16.0, 0)),
        field(30.0, run("x", reg, 12.0, 0)),
    ]);
    let p3 = page(vec![
        field(0.0, run("y", bi, 12.0, 0)),
        field(30.0, run("z", ita, 12.0, 0)),
    ]);
    let pdf = write(&[p1, p2, p3], fonts);
    general(t, "F19", &pdf);
    let d = doc(&pdf);
    let s = d.flat(0);
    let fn1 = |i| d.base_font(some(d.font(i, "FN1"), "FN1"));
    let fn2 = |i| d.base_font(some(d.font(i, "FN2"), "FN2"));
    t.check(
        "F19 condition bold blue: 0 0 1 rg … /FN1 16 Tf with FN1 = the bold face",
        s.contains("BT 0 0 1 rg 100 Tz 1 0 0 -1 0 12.8 Tm /FN1 16 Tf")
            && fn1(0).ends_with("+Synth-Bold")
            && fn2(0).ends_with("+Synth"),
        || s.clone(),
    );
    t.check(
        "§2.8.4 /FN per page: regular is FN2 on page 1, FN1 on page 2",
        fn1(1).ends_with("+Synth") && d.font(1, "FN2").is_none(),
        String::new,
    );
    t.check(
        "F19 nothing else written for the condition",
        ops(&d.content(0))
            .iter()
            .map(|o| o.op.as_str())
            .collect::<Vec<_>>()
            == ops(&d.content(1))
                .iter()
                .map(|o| o.op.as_str())
                .collect::<Vec<_>>(),
        String::new,
    );
    let mut all: Vec<String> =
        d.rd.xref
            .keys()
            .filter_map(|&n| {
                let o = d.rd.object(n)?;
                (name(&o, "Subtype") == "Type0").then(|| d.base_font(n))
            })
            .collect();
    all.sort();
    t.check(
        "F19 the document holds every face used, AAAAAB+ … AAAAAE+ by first use",
        all == [
            "AAAAAB+Synth-Bold",
            "AAAAAC+Synth",
            "AAAAAD+Synth-BoldItalic",
            "AAAAAE+Synth-Italic",
        ],
        || format!("{all:?}"),
    );
}
