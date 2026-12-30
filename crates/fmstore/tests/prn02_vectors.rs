//! PRN-02 v1.0 §3 (F01–F08) through [`fmstore::pdf`], on a synthetic file:
//! layout `PR` (header 110 with `P={{PageNumber}}É` and a line, body 44
//! with `t`, `n`, `g`), pages from PRN-01's paginator, and a tiny
//! synthetic TrueType font built below (square glyphs, one composite).
//! Every PDF written is re-read with the crate's own reader and checked:
//! xref offsets, stream lengths, Flate data, object order, operator
//! whitelist, CR LF and TAB rules, font structure, subset glyphs.
//! Run with `--nocapture` for the summary.
#![allow(clippy::panic)]

mod common;

use std::collections::BTreeSet;

use common::Tally;
use fmfind::sort::FoundSet;
use fmfind::{FieldType, Language, RecordId, Table};
use fmstore::fields::{DataType, NewField, create_field};
use fmstore::header::Header;
use fmstore::layouts::{
    Bounds, DISPLAY_EDIT, NewKind, NewObject, OBJ_LINE, Object, PART_BODY, PART_HEADER, Part,
    Place, add_object, create_layout, field_record, read_layouts, read_objects, set_parts,
    set_text_flags, shape_record, text_record,
};
use fmstore::occurrences::read_occurrences;
use fmstore::paginate::{Page, PageSetup, PlacedPart, ReportPart, report_parts};
use fmstore::pdf::{
    CREATOR, Font, OPERATORS, PageLayout, PageMode, PdfDate, PdfObj, PdfOptions, PdfReader, Save,
    TrueType, lookup, records_pages, save_records_as_pdf,
};
use fmstore::scripts::FieldRef;
use fmstore::tables::{Author, create_table};
use fmstore::tree::build_items;
use fmstore::update::Layout;
use fmstore::xlsx::inflate;

const WHO: Author<'static> = Author {
    user: "user1ab",
    account: "Admin",
};
const T: u32 = 129;

fn ok<T, E: std::fmt::Debug>(r: Result<T, E>) -> T {
    match r {
        Ok(v) => v,
        Err(e) => panic!("unexpected error: {e:?}"),
    }
}

fn some<T>(o: Option<T>, what: &str) -> T {
    o.unwrap_or_else(|| panic!("missing {what}"))
}

// ------------------------------------------------------------ the font

/// A simple glyph: one square contour.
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

/// Glyph of `E` and of the unmapped accent; `É` is a composite of both.
const G_E: u16 = (b'E' - 0x1F) as u16;
const G_EACUTE: u16 = 96;
const G_ACCENT: u16 = 97;
const GLYPHS: u16 = 98;

/// A TrueType font made here: .notdef 0, ASCII 0x20–0x7E → 1–95 (space
/// empty), `É` → 96 (composite of 38 and 97), 97 an unmapped accent.
fn synthetic_font() -> Vec<u8> {
    let mut glyf = vec![];
    let mut loca = vec![];
    for g in 0..GLYPHS {
        loca.extend((glyf.len() as u32).to_be_bytes());
        let outline = match g {
            1 => vec![],
            G_EACUTE => {
                let mut c = vec![];
                for v in [-1i16, 0, 0, 500, 900] {
                    c.extend(v.to_be_bytes());
                }
                for (flags, glyph) in [(0x0023u16, G_E), (0x0003, G_ACCENT)] {
                    for v in [flags, glyph, 0, 0] {
                        c.extend(v.to_be_bytes());
                    }
                }
                c
            }
            G_ACCENT => square(200, 750, 300, 900),
            _ => square(50, 0, 50 + 4 * (g as i16 % 100), 700),
        };
        glyf.extend(outline);
        glyf.resize(glyf.len().div_ceil(4) * 4, 0);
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
        hmtx.extend((500 + g).to_be_bytes());
        hmtx.extend(0u16.to_be_bytes());
    }
    // cmap: one (3, 1) format 4 subtable, three segments.
    let segs: [(u16, u16, u16); 3] = [
        (0x20, 0x7E, 1u16.wrapping_sub(0x20)),
        (0xC9, 0xC9, G_EACUTE.wrapping_sub(0xC9)),
        (0xFFFF, 0xFFFF, 1),
    ];
    let mut f4 = vec![];
    for v in [4u16, 0, 0, 6, 4, 1, 2] {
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

    let tables: [(&[u8; 4], Vec<u8>); 7] = [
        (b"cmap", cmap),
        (b"glyf", glyf),
        (b"head", head),
        (b"hhea", hhea),
        (b"hmtx", hmtx),
        (b"loca", loca),
        (b"maxp", maxp),
    ];
    let mut out = vec![0, 1, 0, 0, 0, 7, 0, 64, 0, 2, 0, 48];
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

// ------------------------------------------------------------ the file

struct Fixture {
    parts: Vec<Part>,
    report: Vec<ReportPart>,
    objects: Vec<Object>,
    /// Field number → name.
    names: Vec<(u32, &'static str)>,
}

fn fixture() -> Fixture {
    let mut f = ok(build_items(Header::new(0x1000), &[], Layout::default()));
    ok(create_table(&mut f, "fnd", WHO, Layout::default()));
    let text = NewField::standard(DataType::Text);
    let number = NewField::standard(DataType::Number);
    let g = ok(create_field(
        &mut f,
        T,
        "g",
        &number,
        WHO,
        Layout::default(),
    ))
    .0;
    let t = ok(create_field(&mut f, T, "t", &text, WHO, Layout::default())).0;
    let n = ok(create_field(
        &mut f,
        T,
        "n",
        &number,
        WHO,
        Layout::default(),
    ))
    .0;
    let occ = some(
        ok(read_occurrences(&f))
            .into_iter()
            .find(|(_, o)| o.def.as_ref().is_some_and(|d| d.table == T))
            .map(|(id, _)| id),
        "occurrence",
    );
    let pr = ok(create_layout(
        &mut f,
        "PR",
        occ,
        NewKind::Form,
        true,
        None,
        WHO,
        Layout::default(),
    ));
    let parts = vec![
        Part::new(PART_HEADER, 0.0, 110.0),
        Part::new(PART_BODY, 110.0, 44.0),
    ];
    ok(set_parts(&mut f, pr, &parts, WHO, Layout::default()));
    let b = |top, left, bottom, right| Bounds {
        top,
        left,
        bottom,
        right,
    };
    let mut add = |o: NewObject| {
        ok(add_object(
            &mut f,
            pr,
            o,
            Place::Auto,
            WHO,
            Layout::default(),
        ))
    };
    // LAY-09 v1.5 §2.5: a text with a placeholder has bit 08.
    let mut page = text_record(b(10.0, 10.0, 30.0, 200.0));
    set_text_flags(&mut page, 8);
    add(NewObject {
        text: Some("P={{PageNumber}}É".into()),
        ..NewObject::from(page)
    });
    add(shape_record(b(100.0, 0.0, 101.0, 571.0), OBJ_LINE).into());
    for (field, left, right) in [(t, 10.0, 250.0), (n, 262.0, 337.0), (g, 338.0, 413.0)] {
        let fr = FieldRef {
            occurrence: occ,
            field,
        };
        add(field_record(b(120.0, left, 140.0, right), fr, DISPLAY_EDIT, None).into());
    }
    let objects = ok(read_objects(&f, pr)).objects;
    let parts = some(
        ok(read_layouts(&f)).remove(&pr).and_then(|l| l.parts),
        "parts",
    );
    let report = report_parts(&parts, |_| None);
    Fixture {
        parts,
        report,
        objects,
        names: vec![(g, "g"), (t, "t"), (n, "n")],
    }
}

/// Records `1..=n`, `g` = `Div ( id ; 10 )`.
struct Fnd(u64);

impl Table for Fnd {
    fn records(&self) -> Vec<RecordId> {
        (1..=self.0).collect()
    }
    fn field(&self, name: &str) -> Option<(FieldType, Language)> {
        ["g", "t", "n"]
            .contains(&name)
            .then_some((FieldType::Number, Language::English))
    }
    fn value(&self, record: RecordId, field: &str) -> String {
        match field {
            "g" => (record / 10).to_string(),
            "n" => "1".into(),
            _ => format!("r{record}"),
        }
    }
    fn locale(&self) -> &'static fmlocale::LocaleElements {
        fmlocale::fr_fr()
    }
}

const FONT_NAME: &str = "BaseCraftTest";

fn date() -> PdfDate {
    PdfDate {
        year: 2026,
        month: 12,
        day: 1,
        hour: 9,
        minute: 49,
        second: 24,
        offset_minutes: 60,
    }
}

/// The PDF of `pages`, appended to `existing` when given.
fn pdf(
    fx: &Fixture,
    font: &[u8],
    pages: &[Page],
    opts: &PdfOptions,
    existing: Option<&[u8]>,
) -> Vec<u8> {
    let table = Fnd(0);
    let content = |page: &Page, placed: &PlacedPart, o: &Object| -> Option<String> {
        if let Some(fo) = o.field {
            let name = fx.names.iter().find(|x| x.0 == fo.field.field)?.1;
            return match placed.placed {
                fmstore::paginate::Placed::Body(r) if r != 0 => Some(table.value(r, name)),
                _ => None,
            };
        }
        o.text
            .as_ref()
            .map(|t| t.replace("{{PageNumber}}", &page.number.to_string()))
    };
    ok(save_records_as_pdf(
        pages,
        &fx.parts,
        &fx.report,
        &fx.objects,
        content,
        Font {
            name: FONT_NAME,
            family: FONT_NAME,
            data: font,
        },
        &PageSetup::default(),
        opts,
        existing,
    ))
}

fn pages_for(fx: &Fixture, save: Save, n: u64) -> Vec<Page> {
    let mut found = FoundSet::new((1..=n).collect());
    found.current = 2;
    records_pages(save, &fx.report, &Fnd(n), &found, &PageSetup::default())
}

// ------------------------------------------------------------ checks

fn find_all(h: &[u8], n: &[u8]) -> Vec<usize> {
    h.windows(n.len())
        .enumerate()
        .filter(|(_, w)| *w == n)
        .map(|(i, _)| i)
        .collect()
}

fn contains(h: &[u8], n: &str) -> bool {
    !find_all(h, n.as_bytes()).is_empty()
}

fn adler(d: &[u8]) -> u32 {
    let (mut a, mut b) = (1u32, 0u32);
    for &x in d {
        a = (a + u32::from(x)) % 65_521;
        b = (b + a) % 65_521;
    }
    (b << 16) | a
}

fn get<'a>(o: &'a PdfObj, k: &str) -> &'a PdfObj {
    some(o.get(k), k)
}

fn name_of(o: &PdfObj, k: &str) -> String {
    o.get(k).and_then(PdfObj::name).unwrap_or("").to_string()
}

/// The page objects under `/Pages` node `n`, in order.
fn leaves(rd: &PdfReader, n: u32, out: &mut Vec<u32>) {
    let node = some(rd.object(n), "page tree node");
    if name_of(&node, "Type") == "Page" {
        out.push(n);
        return;
    }
    if let Some(PdfObj::Array(kids)) = node.get("Kids") {
        for k in kids {
            leaves(rd, some(k.reference(), "kid"), out);
        }
    }
}

/// The page tree's pages, from the trailer's `/Root`.
fn page_list(rd: &PdfReader) -> Vec<u32> {
    let root = some(rd.get("Root").and_then(PdfObj::reference), "Root");
    let cat = some(rd.object(root), "catalog");
    let mut out = vec![];
    leaves(rd, some(get(&cat, "Pages").reference(), "Pages"), &mut out);
    out
}

/// The structural checks on one file section (`from` = where the section
/// starts: 0, or the appended update), with `label` for the tally.
fn structure(t: &mut Tally, label: &str, pdf: &[u8], from: usize) {
    let rd = some(PdfReader::parse(pdf), "reader");
    let section: Vec<(u32, usize)> = rd
        .xref
        .iter()
        .filter(|(_, o)| **o >= from)
        .map(|(n, o)| (*n, *o))
        .collect();

    // xref offsets.
    let bad: Vec<u32> = rd
        .xref
        .iter()
        .filter(|(n, o)| !pdf[**o..].starts_with(format!("{n} 0 obj\r\n").as_bytes()))
        .map(|(n, _)| *n)
        .collect();
    t.check(&format!("{label}: xref offsets"), bad.is_empty(), || {
        format!("{bad:?}")
    });

    // Streams: indirect length, exact, Flate data inflating with its
    // Adler-32; stream payload ranges for the line checks.
    let mut payloads = vec![];
    let mut stream_ok = true;
    let objs: Vec<(u32, usize, PdfObj)> = section
        .iter()
        .map(|&(n, o)| (n, o, some(rd.object(n), "object")))
        .collect();
    for (n, off, o) in &objs {
        let PdfObj::Stream(d, raw) = o else { continue };
        let len_ref = lookup(d, "Length").and_then(PdfObj::reference);
        let len = len_ref.and_then(|l| rd.object(l)).and_then(|l| l.int());
        let start =
            off + some(
                find_all(&pdf[*off..], b"stream\r\n").first().copied(),
                "stream keyword",
            ) + 8;
        let end = start + raw.len();
        let data = o.decoded();
        let z_ok = data.as_ref().is_some_and(|d| {
            raw.len() > 6
                && raw[..2] == [0x78, 0x01]
                && raw[raw.len() - 4..] == adler(d).to_be_bytes()
                && inflate(&raw[2..]).as_deref() == Some(d.as_slice())
        });
        let next_is_len = len_ref.is_some_and(|l| l == n + 1)
            && rd
                .xref
                .get(&(n + 1))
                .is_some_and(|&lo| pdf[end..lo].iter().all(|c| b"\r\nendstreamobj".contains(c)));
        if len != Some(raw.len() as i64)
            || !pdf[end..].starts_with(b"\r\nendstream\r\nendobj\r\n")
            || name_of(o, "Filter") != "FlateDecode"
            || !z_ok
            || !next_is_len
        {
            stream_ok = false;
        }
        payloads.push(start..end);
    }
    t.check(
        &format!("{label}: streams Flate, indirect lengths after them"),
        stream_ok && !payloads.is_empty(),
        String::new,
    );

    // CR LF and TAB rules outside stream payloads.
    let mut lines_ok = true;
    let mut text = vec![];
    let mut at = from;
    for p in &payloads {
        text.push(&pdf[at..p.start]);
        at = p.end;
    }
    text.push(&pdf[at..]);
    for chunk in &text {
        for (i, &c) in chunk.iter().enumerate() {
            let prev = i.checked_sub(1).map(|j| chunk[j]);
            if (c == b'\n' && prev != Some(b'\r'))
                || (c == b'\r' && chunk.get(i + 1) != Some(&b'\n'))
            {
                lines_ok = false;
            }
        }
        let mut depth = false;
        for line in chunk.split(|&c| c == b'\n') {
            let line = line.strip_suffix(b"\r").unwrap_or(line);
            match line {
                b"<<" => depth = true,
                b">>" => depth = false,
                _ if depth && !line.starts_with(b"\t/") => lines_ok = false,
                _ => {}
            }
        }
    }
    t.check(
        &format!("{label}: CR LF line ends, TAB-indented entries"),
        lines_ok,
        String::new,
    );

    // Object order: (content length page)* fonts… Pages… Catalog Info.
    let pages = page_list(&rd);
    let contents: BTreeSet<u32> = pages
        .iter()
        .filter_map(|&p| rd.object(p)?.get("Contents")?.reference())
        .collect();
    let mut by_offset = objs.clone();
    by_offset.sort_by_key(|o| o.1);
    let classes: String = by_offset
        .iter()
        .map(|(n, _, o)| match (o, name_of(o, "Type").as_str()) {
            (PdfObj::Num(_), _) => 'L',
            (PdfObj::Stream(..), _) if contents.contains(n) => 'C',
            (_, "Page") => 'P',
            (_, "Pages") => 'N',
            (_, "Catalog") => 'K',
            _ if o.get("Creator").is_some() => 'I',
            _ => 'F',
        })
        .collect();
    let mut expect = String::new();
    let mut rest = classes.as_str();
    while let Some(r) = rest.strip_prefix("CLP") {
        expect += "CLP";
        rest = r;
    }
    let fonts = rest.trim_end_matches(['N', 'K', 'I']);
    let order_ok = !expect.is_empty()
        && fonts.chars().all(|c| c == 'F' || c == 'L')
        && !fonts.is_empty()
        && (rest[fonts.len()..] == *"NKI" || rest[fonts.len()..] == *"NNNKI");
    t.check(
        &format!("{label}: object order pages, fonts, Pages, Catalog, Info"),
        order_ok,
        || classes.clone(),
    );

    // Content streams: whitelist, first line, the glyphs used.
    let mut used = BTreeSet::new();
    let mut ops_ok = true;
    let mut first_ok = true;
    for &c in &contents {
        if section.iter().all(|s| s.0 != c) {
            continue;
        }
        let data = some(rd.object(c).and_then(|o| o.decoded()), "content");
        let s = String::from_utf8_lossy(&data);
        first_ok &= s.split("\r\n").next() == Some("1 0 0 -1 0 842 cm");
        for tok in s.split_ascii_whitespace() {
            if let Some(h) = tok.strip_prefix('<').and_then(|x| x.strip_suffix('>')) {
                for i in (0..h.len()).step_by(4) {
                    used.insert(ok(u16::from_str_radix(&h[i..i + 4], 16)));
                }
            } else if !(tok.starts_with('/') || tok.parse::<f64>().is_ok()) {
                ops_ok &= OPERATORS.contains(&tok);
            }
        }
    }
    t.check(&format!("{label}: operator whitelist"), ops_ok, String::new);
    t.check(
        &format!("{label}: first line 1 0 0 -1 0 842 cm"),
        first_ok,
        String::new,
    );

    // Font structure and subset (the section's font).
    let Some(&page) = pages.iter().find(|p| section.iter().any(|s| s.0 == **p)) else {
        t.check(&format!("{label}: a page"), false, String::new);
        return;
    };
    let pg = some(rd.object(page), "page");
    let res = get(&pg, "Resources");
    let fref = some(
        get(res, "Font").get("FN1").and_then(PdfObj::reference),
        "FN1",
    );
    let t0 = some(rd.object(fref), "Type0");
    let cid = some(
        match get(&t0, "DescendantFonts") {
            PdfObj::Array(a) => a.first().and_then(|r| rd.resolve(r)),
            _ => None,
        },
        "CIDFont",
    );
    let desc = some(rd.resolve(get(&cid, "FontDescriptor")), "descriptor");
    let file = some(rd.resolve(get(&desc, "FontFile2")), "FontFile2");
    let cidset = some(rd.resolve(get(&desc, "CIDSet")), "CIDSet");
    let tu = some(rd.resolve(get(&t0, "ToUnicode")), "ToUnicode");
    let base = name_of(&t0, "BaseFont");
    let info = some(rd.resolve(get(&cid, "CIDSystemInfo")), "CIDSystemInfo");
    let sub = some(file.decoded(), "subset");
    t.check(
        &format!("{label}: F05 Type0 AAAAAB+, Identity-H, CIDFontType2, FontFile2, CIDSet"),
        name_of(&t0, "Subtype") == "Type0"
            && base == format!("AAAAAB+{FONT_NAME}")
            && name_of(&t0, "Encoding") == "Identity-H"
            && name_of(&cid, "Subtype") == "CIDFontType2"
            && name_of(&cid, "BaseFont") == base
            && name_of(&cid, "CIDToGIDMap") == "Identity"
            && name_of(&desc, "FontName") == base
            && get(&desc, "Flags").int() == Some(34)
            && get(&file, "Length1").int() == Some(sub.len() as i64)
            && get(&info, "Ordering") == &PdfObj::Str(b"Identity".to_vec())
            && matches!(tu, PdfObj::Stream(..))
            && matches!(cidset, PdfObj::Stream(..))
            && matches!(res.get("ProcSet"), Some(PdfObj::Array(a)) if a.len() == 2),
        || base.clone(),
    );
    let tt = some(TrueType::parse(&sub), "subset font");
    let mut expect: BTreeSet<u16> = used.clone();
    expect.insert(0);
    if used.contains(&G_EACUTE) {
        expect.insert(G_E);
        expect.insert(G_ACCENT);
    }
    let kept: BTreeSet<u16> = (0..tt.num_glyphs)
        .filter(|&g| tt.outline(g).is_some_and(|o| !o.is_empty()))
        .collect();
    let mut w_gids = BTreeSet::new();
    if let PdfObj::Array(a) = get(&cid, "W") {
        for x in a.iter().step_by(2) {
            w_gids.insert(some(x.int(), "W gid") as u16);
        }
    }
    let bits = some(cidset.decoded(), "CIDSet");
    let set: BTreeSet<u16> = (0..bits.len() * 8)
        .filter(|&i| bits[i / 8] & (0x80 >> (i % 8)) != 0)
        .map(|i| i as u16)
        .collect();
    let tu_text = String::from_utf8_lossy(&some(tu.decoded(), "ToUnicode")).into_owned();
    t.check(
        &format!("{label}: subset has only the used glyphs (+ .notdef, components)"),
        kept == expect && w_gids == used && set == expect && used.contains(&G_EACUTE),
        || format!("kept {kept:?} expected {expect:?} W {w_gids:?} CIDSet {set:?}"),
    );
    t.check(
        &format!("{label}: ToUnicode maps glyphs to characters"),
        tu_text.contains(&format!("<{G_EACUTE:04X}> <00C9>"))
            && tu_text.contains(&format!("<{:04X}> <0050>", b'P' - 0x1F)),
        || tu_text.clone(),
    );
}

#[test]
fn prn02_vectors() {
    let mut t = Tally::default();
    let fx = fixture();
    let font = synthetic_font();
    let base = PdfOptions {
        date: date(),
        ..PdfOptions::default()
    };
    // 96 records, 16 per page: 6 pages (as the 6-page PDFs of §3).
    let pages = pages_for(&fx, Save::Browsed, 96);
    t.check("6 pages from PRN-01", pages.len() == 6, || {
        pages.len().to_string()
    });

    // F01, F06, no options.
    let plain = pdf(&fx, &font, &pages, &base, None);
    structure(&mut t, "plain", &plain, 0);
    t.check(
        "F01 header, no options: %PDF-1.6",
        plain.starts_with(b"%PDF-1.6\r\n%\xBD\xBE\xBC\xB5\r\n"),
        String::new,
    );
    let rd = some(PdfReader::parse(&plain), "reader");
    let info = some(rd.get("Info").and_then(|i| rd.resolve(i)), "Info");
    let keys: Vec<&str> = some(info.dict(), "Info")
        .iter()
        .map(|e| e.0.as_str())
        .collect();
    let d = PdfObj::Str(b"D:20261201094924+01'00'".to_vec());
    t.check(
        "/Info no options: Creator CreationDate ModDate (BaseCraft, no Producer)",
        keys == ["Creator", "CreationDate", "ModDate"]
            && get(&info, "Creator") == &PdfObj::Str(CREATOR.as_bytes().to_vec())
            && get(&info, "CreationDate") == &d
            && get(&info, "ModDate") == &d,
        || format!("{keys:?}"),
    );
    let id = get_ids(&rd);
    t.check(
        "/ID two equal 16-byte values",
        id.0 == id.1 && id.0.len() == 16,
        || format!("{id:?}"),
    );
    t.check(
        "§2.2 page / catalog numbers: Contents 1, FN1 3, page 4, Parent 5",
        contains(&plain, "\t/Parent 5 0 R\r\n")
            && contains(&plain, "/Font << /FN1 3 0 R >>")
            && contains(&plain, "\t/Contents 1 0 R\r\n")
            && contains(&plain, "\t/MediaBox [ 0 0 595 842 ]\r\n")
            && contains(&plain, "\t/OpenAction [ 4 0 R /XYZ null null 1 ]\r\n")
            && contains(&plain, "\t/PageLayout /SinglePage\r\n")
            && contains(&plain, "\t/PageMode /UseThumbs\r\n")
            && contains(&plain, "/ProcSet [ /PDF /Text ]"),
        String::new,
    );
    t.check(
        "deterministic output",
        plain == pdf(&fx, &font, &pages, &base, None),
        String::new,
    );
    t.check(
        "no object or xref streams",
        !contains(&plain, "/ObjStm")
            && !contains(&plain, "/XRef")
            && contains(&plain, "\r\nxref\r\n0 "),
        String::new,
    );

    // F02, F03: options with the four metadata.
    let meta = PdfOptions {
        stored: true,
        title: "Ti1".into(),
        subject: "Ob1".into(),
        author: "Au1".into(),
        keywords: "Kw1 Kw2".into(),
        ..base.clone()
    };
    let with = pdf(&fx, &font, &pages, &meta, None);
    t.check(
        "F02 header, with options: %PDF-1.4",
        with.starts_with(b"%PDF-1.4\r\n"),
        String::new,
    );
    let rd = some(PdfReader::parse(&with), "reader");
    let info = some(rd.get("Info").and_then(|i| rd.resolve(i)), "Info");
    let keys: Vec<&str> = some(info.dict(), "Info")
        .iter()
        .map(|e| e.0.as_str())
        .collect();
    t.check(
        "F03 /Info order Title Author Subject Keywords Creator CreationDate ModDate",
        keys == [
            "Title",
            "Author",
            "Subject",
            "Keywords",
            "Creator",
            "CreationDate",
            "ModDate",
        ] && get(&info, "Author") == &PdfObj::Str(b"Au1".to_vec())
            && get(&info, "Subject") == &PdfObj::Str(b"Ob1".to_vec())
            && get(&info, "Keywords") == &PdfObj::Str(b"Kw1 Kw2".to_vec()),
        || format!("{keys:?}"),
    );
    let partial = PdfOptions {
        title: "Ti1".into(),
        ..base.clone()
    };
    let rd2 = pdf(&fx, &font, &pages, &partial, None);
    t.check(
        "empty metadata left out",
        contains(&rd2, "\t/Title (Ti1)\r\n")
            && !contains(&rd2, "/Author")
            && !contains(&rd2, "/Producer"),
        String::new,
    );

    // F04: view.
    let view = PdfOptions {
        stored: true,
        zoom: 0.5,
        page_layout: PageLayout::TwoColumnRight,
        page_mode: PageMode::UseNone,
        ..base.clone()
    };
    let v = pdf(&fx, &font, &pages, &view, None);
    t.check(
        "F04 /PageLayout /TwoColumnRight /PageMode /UseNone /XYZ null null 0.5",
        contains(&v, "\t/PageLayout /TwoColumnRight\r\n")
            && contains(&v, "\t/PageMode /UseNone\r\n")
            && contains(&v, "\t/OpenAction [ 4 0 R /XYZ null null 0.5 ]\r\n"),
        String::new,
    );

    // F07: current and blank record.
    for (save, name) in [(Save::Current, "current"), (Save::Blank, "blank")] {
        let p = pages_for(&fx, save, 96);
        let one = pdf(&fx, &font, &p, &base, None);
        let rd = some(PdfReader::parse(&one), "reader");
        let n = page_list(&rd).len();
        t.check(
            &format!("F07 {name} record: 1 page"),
            p.len() == 1 && n == 1,
            || format!("{} {n}", p.len()),
        );
        let body = p[0].records();
        let want = if save == Save::Current {
            vec![3]
        } else {
            vec![0]
        };
        t.check(&format!("F07 {name}: its body"), body == want, || {
            format!("{body:?}")
        });
    }

    // F08: append 6 pages to a 6-page PDF.
    let app = pdf(&fx, &font, &pages, &base, Some(&plain));
    t.check(
        "F08 original kept byte-identical",
        app.starts_with(&plain),
        String::new,
    );
    t.check(
        "F08 two %%EOF",
        find_all(&app, b"%%EOF").len() == 2,
        String::new,
    );
    let rd = some(PdfReader::parse(&app), "reader");
    let first = some(PdfReader::parse(&plain), "reader").startxref;
    let root = some(rd.get("Root").and_then(|r| rd.resolve(r)), "catalog");
    let top = some(rd.resolve(get(&root, "Pages")), "root Pages");
    let kids: Vec<u32> = match get(&top, "Kids") {
        PdfObj::Array(a) => a.iter().filter_map(PdfObj::reference).collect(),
        _ => vec![],
    };
    t.check(
        "F08 root /Pages /Count 12 /Kids [ 5 0 R 36 0 R ]",
        get(&top, "Count").int() == Some(12) && kids == [5, 36],
        || format!("{kids:?} {:?}", top.get("Count")),
    );
    t.check(
        "F08 /Prev = first startxref",
        rd.get("Prev").and_then(PdfObj::int) == Some(first as i64),
        String::new,
    );
    let root_n = some(top_ref(&root), "root Pages ref");
    let parents_ok = kids.iter().all(|&k| {
        rd.object(k)
            .and_then(|o| o.get("Parent").and_then(PdfObj::reference))
            == Some(root_n)
    });
    t.check(
        "F08 old /Pages rewritten and new node, both with /Parent the root",
        parents_ok && page_list(&rd).len() == 12,
        String::new,
    );
    let new_id = get_ids(&rd);
    let old_id = get_ids(&some(PdfReader::parse(&plain), "reader"));
    t.check(
        "F08 /ID: first value kept, second new",
        new_id.0 == old_id.0 && new_id.1 != old_id.1,
        String::new,
    );
    t.check(
        "F08 /OpenAction still the original first page",
        contains(
            &app[plain.len()..],
            "\t/OpenAction [ 4 0 R /XYZ null null 1 ]\r\n",
        ),
        String::new,
    );
    let size = rd.get("Size").and_then(PdfObj::int);
    t.check(
        "F08 /Size the new total",
        size == rd.xref.keys().last().map(|&k| i64::from(k) + 1),
        || format!("{size:?}"),
    );
    structure(&mut t, "append", &app, plain.len());

    t.report("PRN-02");
}

fn top_ref(catalog: &PdfObj) -> Option<u32> {
    catalog.get("Pages")?.reference()
}

fn get_ids(rd: &PdfReader) -> (Vec<u8>, Vec<u8>) {
    match rd.get("ID") {
        Some(PdfObj::Array(a)) => match (a.first(), a.get(1)) {
            (Some(PdfObj::Str(x)), Some(PdfObj::Str(y))) => (x.clone(), y.clone()),
            _ => panic!("ID"),
        },
        _ => panic!("ID"),
    }
}

/// Each page's text runs, in drawing order (synthetic face: glyph `g` is
/// the character `g + 0x1F`).
fn page_texts(pdf: &[u8]) -> Vec<Vec<String>> {
    let rd = some(PdfReader::parse(pdf), "reader");
    page_list(&rd)
        .iter()
        .map(|&p| {
            let c = some(
                rd.object(p).and_then(|o| o.get("Contents")?.reference()),
                "contents",
            );
            let data = some(rd.object(c).and_then(|o| o.decoded()), "content");
            String::from_utf8_lossy(&data)
                .split("\r\n")
                .filter_map(|l| {
                    let h = l.strip_prefix('<')?.strip_suffix("> Tj")?;
                    let s: String = (0..h.len())
                        .step_by(4)
                        .filter_map(|i| {
                            let g = u16::from_str_radix(&h[i..i + 4], 16).ok()?;
                            char::from_u32(u32::from(g) + 0x1F)
                        })
                        .collect();
                    Some(s.trim().to_string())
                })
                .collect()
        })
        .collect()
}

/// PRN-01 v1.6 §2.7 (PR12, PR13): a body cut across two pages is drawn
/// on both, the rest moved up so the cut lies at the top of the free area
/// and clipped there; each line lands wholly on one page, none twice; a
/// wrapped paragraph is split between its wrapped lines.
#[test]
fn prn01_v16_cut() {
    use fmstore::paginate::{PartKind, Placed};
    use fmstore::pdf::{
        Align, Group, LEADING, PdfPage, Run, Shape, TextBlock, draw_pages, write_pdf,
    };
    let mut t = Tally::default();
    let mut fx = fixture();
    let font = synthetic_font();
    let tt = some(TrueType::parse(&font), "font");
    let opts = PdfOptions {
        date: date(),
        ..PdfOptions::default()
    };
    // Body 110–510, `t` from 120 to 360 holding L01…L20, lines of 12 pt
    // (size 12, the face's ascent − descent = 1 em): line k ends at
    // 10 + 12 k in the part. The cut falls after L05, at 70.
    for r in &mut fx.report {
        if r.kind == PartKind::Body {
            r.height = 400.0;
        }
    }
    let tid = some(fx.names.iter().find(|n| n.1 == "t"), "t").0;
    let obj = some(
        fx.objects
            .iter_mut()
            .find(|o| o.field.is_some_and(|f| f.field.field == tid)),
        "t object",
    );
    let mut b = some(obj.bounds, "bounds");
    b.bottom = 360.0;
    obj.bounds = Some(b);
    let oid = obj.id;
    let text: Vec<String> = (1..=20).map(|k| format!("L{k:02}")).collect();
    let placed = |from, height| PlacedPart {
        placed: Placed::Body(1),
        y: 122.0,
        from,
        height,
        clip: height,
        column: 0,
    };
    let header = PlacedPart {
        placed: Placed::Header,
        y: 12.0,
        from: 0.0,
        height: 110.0,
        clip: 110.0,
        column: 0,
    };
    let page = |number, body| Page {
        number,
        printed: number,
        parts: vec![header.clone(), body],
    };
    let pages = [page(1, placed(0.0, 70.0)), page(2, placed(70.0, 330.0))];
    let content = |_: &Page, _: &PlacedPart, o: &Object| (o.id == oid).then(|| text.join("\r"));
    let drawn = draw_pages(
        &pages,
        &fx.parts,
        &fx.report,
        &fx.objects,
        content,
        &tt,
        &PageSetup::default(),
        &opts,
    );
    let body = |i: usize| -> Option<(Bounds, f64)> {
        let g = drawn.get(i)?.groups.get(1)?;
        let s = g.shapes.iter().find(|s| matches!(s, Shape::Text { .. }))?;
        Some((g.bounds, s.bounds().top))
    };
    let (p1, p2) = (body(0), body(1));
    t.check(
        "PR13 page 1 clipped at the cut, page 2 from the top of the free area",
        p1.is_some_and(|(g, _)| g.top == 122.0 && g.bottom == 192.0)
            && p2.is_some_and(|(g, _)| g.top == 122.0 && g.bottom == 452.0),
        || format!("{p1:?} {p2:?}"),
    );
    t.check(
        "PR13 the rest drawn at its own place, moved up by the cut",
        p1.is_some_and(|x| x.1 == 10.0) && p2.is_some_and(|x| x.1 == -60.0),
        || format!("{p1:?} {p2:?}"),
    );
    let fonts = [Font {
        name: FONT_NAME,
        family: FONT_NAME,
        data: &font,
    }];
    let bytes = ok(write_pdf(&drawn, &PageSetup::default(), &fonts, &opts));
    let texts = page_texts(&bytes);
    let lines = |i: usize| -> Vec<String> {
        texts
            .get(i)
            .map(|p| p.iter().filter(|s| s.starts_with('L')).cloned().collect())
            .unwrap_or_default()
    };
    t.check(
        "PR12 L01–L05 on page 1, L06–L20 on page 2, none twice",
        lines(0) == text[..5] && lines(1) == text[5..],
        || format!("{:?} {:?}", lines(0), lines(1)),
    );

    // PR13: a paragraph wrapped one word per line (`W01` is 18 pt, the
    // block 20 wide), lines of 1.25 × 12 pt, cut after its 5th line.
    let words: Vec<String> = (1..=26).map(|k| format!("W{k:02}")).collect();
    let l = LEADING * 12.0;
    let wrapped = |top: f64, bottom: f64, at: f64| PdfPage {
        groups: vec![Group {
            bounds: Bounds {
                top,
                left: 12.0,
                bottom,
                right: 583.0,
            },
            shapes: vec![Shape::Block(TextBlock {
                bounds: Bounds {
                    top: at,
                    left: 0.0,
                    bottom: at + 26.0 * l,
                    right: 20.0,
                },
                runs: vec![Run::new(&words.join(" "), 0, 12.0)],
                align: Align::Left,
                wrap: true,
            })],
            cut: None,
            starts: at >= 0.0,
        }],
    };
    let bytes = ok(write_pdf(
        &[
            wrapped(100.0, 100.0 + 5.0 * l, 0.0),
            wrapped(100.0, 700.0, -5.0 * l),
        ],
        &PageSetup::default(),
        &fonts,
        &opts,
    ));
    let w = page_texts(&bytes);
    t.check(
        "PR13 a wrapped paragraph is split between its wrapped lines",
        w.first().is_some_and(|p| *p == words[..5]) && w.get(1).is_some_and(|p| *p == words[5..]),
        || format!("{w:?}"),
    );
    t.report("PRN-01 v1.6");
}

/// PRN-01 v1.7 §2.7 (PR14, PR15): beside `L01…L20` (12-point lines from
/// 10), `G01…G12` half a line lower (from 16); 70 points of room. The
/// page bottom falls inside G05 (64–76): the cut is raised to its top,
/// L05 (58–70) is drawn whole on page 1, and a line hidden by a page's
/// clip is not written into that page's content.
#[test]
fn prn01_v17_line_across_the_cut() {
    use fmfind::MemTable;
    use fmstore::paginate::{PartKind, Placed, paginate_lines};
    use fmstore::pdf::{Group, PdfPage, Shape, write_pdf};
    let mut t = Tally::default();
    let font = synthetic_font();
    let fonts = [Font {
        name: FONT_NAME,
        family: FONT_NAME,
        data: &font,
    }];
    let opts = PdfOptions {
        date: date(),
        ..PdfOptions::default()
    };
    let l: Vec<String> = (1..=20).map(|k| format!("L{k:02}")).collect();
    let g: Vec<String> = (1..=12).map(|k| format!("G{k:02}")).collect();
    let boxes = |top: f64, n: usize| {
        (0..n).map(move |k| (top + 12.0 * k as f64, top + 12.0 * (k + 1) as f64))
    };
    let lines: Vec<(f64, f64)> = boxes(10.0, 20).chain(boxes(16.0, 12)).collect();
    let mut mt = MemTable::new(fmlocale::fr_fr());
    mt.add_field("t", FieldType::Text, Language::French);
    mt.add_record(1, &[("t", "x")]);
    let parts = [
        ReportPart::new(PartKind::Header, 100.0),
        ReportPart {
            options: 64,
            ..ReportPart::new(PartKind::Body, 300.0)
        },
    ];
    let setup = PageSetup {
        width: 595.0,
        height: 170.0,
        margin: 0.0,
        ..PageSetup::default()
    };
    let pages = paginate_lines(&parts, &mt, &FoundSet::new(vec![1]), &setup, &|_| {
        lines.clone()
    });
    let text = |top: f64, s: &[String]| Shape::Text {
        bounds: Bounds {
            top,
            left: 0.0,
            bottom: top + 12.0 * s.len() as f64,
            right: 100.0,
        },
        text: s.join("\r"),
        font: 0,
        size: 12.0,
        rgb: [0.0; 3],
    };
    // As `draw_pages` draws a piece: clipped to `clip`, lines below the
    // cut left out.
    let drawn: Vec<PdfPage> = pages
        .iter()
        .map(|p| PdfPage {
            groups: p
                .parts
                .iter()
                .filter(|x| x.placed == Placed::Body(1))
                .map(|x| Group {
                    bounds: Bounds {
                        top: x.y,
                        left: 0.0,
                        bottom: x.y + x.clip,
                        right: 595.0,
                    },
                    shapes: vec![text(10.0 - x.from, &l), text(16.0 - x.from, &g)],
                    cut: (x.clip > x.height).then_some(x.y + x.height),
                    starts: x.from == 0.0,
                })
                .collect(),
        })
        .collect();
    let first = pages[0].parts.iter().find(|x| x.placed == Placed::Body(1));
    t.check(
        "PR14 the cut raised to G05's top",
        first.is_some_and(|x| x.height == 64.0 && x.clip == 70.0),
        || format!("{first:?}"),
    );
    let bytes = ok(write_pdf(&drawn, &setup, &fonts, &opts));
    let texts = page_texts(&bytes);
    let on = |i: usize, s: &str| texts.get(i).is_some_and(|p| p.iter().any(|x| x == s));
    t.check(
        "PR14 L05 and G04 end page 1; G05 and L06 start page 2",
        on(0, "L05")
            && on(0, "G04")
            && !on(0, "G05")
            && !on(0, "L06")
            && on(1, "G05")
            && on(1, "L06")
            && !on(1, "L05"),
        || format!("{texts:?}"),
    );
    let once = l
        .iter()
        .chain(&g)
        .all(|s| texts.iter().flatten().filter(|x| *x == s).count() == 1);
    t.check(
        "PR15 each line written once, on the page where it shows",
        once,
        || format!("{texts:?}"),
    );
    let lines: Vec<String> = fmstore::pdf::text::text(&bytes)
        .split('\r')
        .map(str::to_string)
        .collect();
    t.check(
        "GetTextFromPDF reads the same lines",
        lines == texts.concat(),
        || format!("{lines:?}"),
    );
    t.report("PRN-01 v1.7");
}
