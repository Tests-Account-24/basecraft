use super::*;
use engine::Order;
use fmp12::layouts::{Bounds, HIDE_WHEN_PRINTING, Part, SLIDE_LEFT, SLIDE_UP};
use fmp12::schema::{Summary, SummaryOp};

const T: u32 = 130;

/// What field `f` shows on `band` of the pages of `found` sorted by `sort`.
fn field_text(
    db: &Database,
    layout: &Layout,
    found: &[usize],
    sort: &[SortedBy],
    band: &Band,
    f: u32,
) -> String {
    let ctx = Ctx {
        db,
        layout,
        theme: None,
        found,
        sort,
        sums: &Default::default(),
        row: None,
        print: &Default::default(),
        slid: None,
    };
    let kind = layout.parts[band.part].kind;
    let group = &found[band.group.clone()];
    ctx.field_text(
        (0x104000 | u64::from(T), f.into(), 1),
        None,
        band.record,
        group,
        kind,
    )
}
const NAME: u32 = 1;
const CITY: u32 = 2;
const AMOUNT: u32 = 3;
const TOTAL: u32 = 4;

thread_local! {
    /// Makes `Out::font` act as if no TrueType face were installed.
    pub(crate) static NO_SYSTEM_FONTS: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// How far apart the lines of 12-point Helvetica are ([`fp::line`]).
const LINE: f64 = if cfg!(target_os = "macos") {
    12.0
} else {
    15.0
};

fn field(id: u32, name: &str, kind: u8, dt: u8) -> engine::Field {
    let def = fmp12::schema::Field {
        name: name.into(),
        options: vec![kind, dt],
        ..Default::default()
    };
    engine::Field {
        id,
        name: name.into(),
        kind: def.kind(),
        data_type: def.data_type(),
        calc: None,
        auto_calc: None,
        validation_calc: None,
        range: None,
        context: 0,
        def,
    }
}

fn obj(id: u64, top: f64, left: f64, f: Option<u32>, text: Option<&str>) -> LayoutObject {
    LayoutObject {
        id,
        kind: if f.is_some() { 1 } else { 2 },
        bounds: Bounds {
            top,
            left,
            bottom: top + 18.0,
            right: left + 120.0,
        },
        field: f.map(|f| (0x104000 | T as u64, f as u64, 1)),
        text: text.map(str::to_string),
        ..Default::default()
    }
}

fn part(kind: u64, top: f64, height: f64) -> Part {
    Part {
        kind,
        top,
        height,
        ..Default::default()
    }
}

/// People with a report layout: header, sub-summary by City, body, grand
/// summary, footer.
fn db(rows: &[(&str, &str, &str)]) -> Database {
    let mut total = field(TOTAL, "Total", 3, 2);
    total.def.summary_raw = fmp12::schema::Field::summary_bytes(Summary {
        op: SummaryOp::Total,
        field: AMOUNT,
    });
    let mut t = engine::Table::new(
        T,
        "People",
        vec![
            field(NAME, "Name", 1, 1),
            field(CITY, "City", 1, 1),
            field(AMOUNT, "Amount", 1, 2),
            total,
        ],
    );
    for (n, c, a) in rows {
        let r = t.new_record();
        t.records[r].values = [(NAME, n), (CITY, c), (AMOUNT, a)]
            .into_iter()
            .filter(|(_, v)| !v.is_empty())
            .map(|(k, v)| (k, v.to_string()))
            .collect();
    }
    let mut sub = part(part::LEADING_SUB_SUMMARY, 40.0, 20.0);
    sub.break_field = Some((T, CITY));
    let layout = Layout {
        id: 1,
        name: "Report".into(),
        table_occurrence: 0x104000 | T as u64,
        width: 500.0,
        parts: vec![
            part(part::HEADER, 0.0, 40.0),
            sub,
            part(part::BODY, 60.0, 20.0),
            part(part::TRAILING_GRAND_SUMMARY, 80.0, 20.0),
            part(part::FOOTER, 100.0, 20.0),
        ],
        objects: vec![
            obj(1, 10.0, 0.0, None, Some("People (report)")),
            obj(2, 41.0, 0.0, None, Some("City: <<City>>")),
            obj(3, 41.0, 200.0, Some(TOTAL), None),
            obj(4, 61.0, 0.0, Some(NAME), None),
            obj(5, 61.0, 200.0, Some(AMOUNT), None),
            obj(6, 81.0, 0.0, None, Some("Grand")),
            obj(7, 81.0, 200.0, Some(TOTAL), None),
            obj(
                8,
                101.0,
                0.0,
                None,
                Some("Page {{PageNumber}} of {{PageCount}}"),
            ),
        ],
        ..Default::default()
    };
    Database {
        tables: vec![t],
        occurrences: vec![fmp12::graph::TableOccurrence {
            id: T,
            name: "People".into(),
            base_table: T,
            ..Default::default()
        }],
        relationships: vec![],
        custom_functions: Default::default(),
        base_folder: String::new(),
        container_dir: None,
        container_folders: Vec::new(),
        open_folders: Default::default(),
        encrypted_at_rest: false,
        pictures: Default::default(),
        saved: Default::default(),
        recalc: Default::default(),
        windows: Default::default(),
        external_lists: Default::default(),
        scripts: Vec::new(),
        external: Default::default(),
        closed: Vec::new(),
        origin: None,
        reached: Default::default(),
        joins: Default::default(),
        visited: Default::default(),
        auto_off: Default::default(),
        typed: Default::default(),
        layouts: vec![layout],
        themes: vec![],
        value_lists: vec![],
        accounts: vec![],
        data_entry: Default::default(),
        access: Default::default(),
        privilege_sets: vec![],
        locale: Default::default(),
    }
}

const PEOPLE: [(&str, &str, &str); 5] = [
    ("Ada", "Rome", "10"),
    ("Bob", "Paris", "20"),
    ("Cy", "Rome", "30"),
    ("Di", "Oslo", "40"),
    ("Ed", "Rome", ""),
];

fn sorted(db: &Database) -> Vec<usize> {
    let mut found: Vec<usize> = (0..db.tables[0].records.len()).collect();
    engine::sort(db, T, &mut found, &[(CITY, Order::Ascending)]);
    found
}

#[test]
fn parts_follow_preview_order() {
    let db = db(&PEOPLE);
    let found = sorted(&db);
    let sort = [(CITY, Order::Ascending).into()];
    let pages = paginate(&db, &db.layouts[0], &found, &sort, &Paper::letter());
    assert_eq!(pages.len(), 1);
    let kinds: Vec<(u64, Option<usize>)> = pages[0]
        .bands
        .iter()
        .map(|b| (db.layouts[0].parts[b.part].kind, b.record))
        .collect();
    // Oslo: Di; Paris: Bob; Rome: Ada, Cy, Ed.
    let s = part::LEADING_SUB_SUMMARY;
    let b = part::BODY;
    assert_eq!(
        kinds,
        vec![
            (part::HEADER, Some(3)),
            (s, Some(3)),
            (b, Some(3)),
            (s, Some(1)),
            (b, Some(1)),
            (s, Some(0)),
            (b, Some(0)),
            (b, Some(2)),
            (b, Some(4)),
            (part::TRAILING_GRAND_SUMMARY, Some(4)),
            (part::FOOTER, Some(4)),
        ]
    );
    // Footer sits at the bottom of the printable area.
    assert_eq!(pages[0].bands.last().unwrap().y, 720.0 - 20.0);
    // Unsorted: no sub-summaries.
    let pages = paginate(&db, &db.layouts[0], &[0, 1, 2], &[], &Paper::letter());
    assert_eq!(pages[0].bands.len(), 1 + 3 + 1 + 1);
}

fn page_count(pdf: &[u8]) -> usize {
    pdf.windows(13).filter(|w| w == b"/Type /Page\r\n").count()
}

/// The PDF as text: its bytes, then each page's content streams inflated,
/// each `<glyphs> Tj` shown as `(text) Tj` through its font's ToUnicode
/// map (text escaped as in a PDF string).
fn view(pdf: &[u8]) -> String {
    String::from_utf8_lossy(pdf).into_owned() + &page_views(pdf).concat()
}

/// Each page's content streams as [`view`] shows them, in object order.
fn page_views(pdf: &[u8]) -> Vec<String> {
    use fmstore::pdf::{PdfObj, PdfReader};
    use std::collections::HashMap;
    let rd = PdfReader::parse(pdf).unwrap();
    let get = |o: &PdfObj| rd.resolve(o).unwrap();
    let mut pages = Vec::new();
    for &n in rd.xref.keys() {
        let Some(page) = rd.object(n) else { continue };
        if page.get("Type").and_then(PdfObj::name) != Some("Page") {
            continue;
        }
        pages.push(String::new());
        let Some(out) = pages.last_mut() else {
            continue;
        };
        let res = get(page.get("Resources").unwrap());
        let mut fonts: HashMap<String, HashMap<String, String>> = HashMap::new();
        if let Some(f) = res.get("Font") {
            for (name, font) in get(f).dict().unwrap() {
                let uni = get(get(font).get("ToUnicode").unwrap()).decoded().unwrap();
                let uni = String::from_utf8(uni).unwrap();
                let map = uni
                    .lines()
                    .filter_map(|l| {
                        let (g, u) = l.strip_prefix('<')?.split_once("> <")?;
                        let u: Vec<u16> = (0..u.len() - 1)
                            .step_by(4)
                            .map(|i| u16::from_str_radix(&u[i..i + 4], 16).unwrap())
                            .collect();
                        Some((g.to_string(), String::from_utf16(&u).ok()?))
                    })
                    .collect();
                fonts.insert(name.clone(), map);
            }
        }
        let streams = match get(page.get("Contents").unwrap()) {
            PdfObj::Array(a) => a.iter().map(get).collect(),
            s => vec![s],
        };
        let mut font = String::new();
        for st in streams {
            for line in String::from_utf8(st.decoded().unwrap()).unwrap().lines() {
                out.push('\n');
                if line.ends_with(" Tf")
                    && let Some(f) = line.strip_prefix('/').and_then(|l| l.split(' ').next())
                {
                    font = f.to_string();
                }
                let Some(hex) = line.strip_prefix('<').and_then(|l| l.strip_suffix("> Tj")) else {
                    out.push_str(line);
                    continue;
                };
                out.push('(');
                for i in (0..hex.len()).step_by(4) {
                    for c in fonts[&font][&hex[i..i + 4]].chars() {
                        if matches!(c, '(' | ')' | '\\') {
                            out.push('\\');
                        }
                        out.push(c);
                    }
                }
                out.push_str(") Tj");
            }
        }
    }
    pages
}

/// `/BaseFont` of font resource `name` (`FN1`…) of the first page.
fn base_font(pdf: &[u8], name: &str) -> String {
    use fmstore::pdf::{PdfObj, PdfReader};
    let rd = PdfReader::parse(pdf).unwrap();
    let get = |o: &PdfObj| rd.resolve(o).unwrap();
    let page = rd
        .xref
        .keys()
        .filter_map(|&n| rd.object(n))
        .find(|o| o.get("Type").and_then(PdfObj::name) == Some("Page"))
        .unwrap();
    let fonts = get(get(page.get("Resources").unwrap()).get("Font").unwrap());
    let font = get(fonts.get(name).unwrap());
    font.get("BaseFont").unwrap().name().unwrap().to_string()
}

fn has(pdf: &[u8], s: &str) -> bool {
    view(pdf).contains(s)
}

#[test]
fn pdf_smoke() {
    let db = db(&PEOPLE);
    let found = sorted(&db);
    let (bytes, n) = pdf(
        &db,
        &Charts::new(),
        1,
        &found,
        &[(CITY, Order::Ascending).into()],
        &Paper::letter(),
        None,
    )
    .unwrap();
    // PRN-02 §2.2: no options stored in a step, PDF 1.6; CR LF line ends.
    assert!(bytes.starts_with(b"%PDF-1.6\r\n"));
    assert!(bytes.ends_with(b"%%EOF\r\n"));
    assert_eq!((n, page_count(&bytes)), (1, 1));
    for s in [
        "(People \\(report\\)) Tj",
        "(City: Rome) Tj",
        "(Ada) Tj",
        "(Grand) Tj",
        "(Page 1 of 1) Tj",
    ] {
        assert!(has(&bytes, s), "{s}");
    }
    // Sub-summary totals: Oslo 40, Paris 20, Rome 40; grand total 100.
    assert!(has(&bytes, "(20) Tj") && has(&bytes, "(40) Tj") && has(&bytes, "(100) Tj"));
}

/// Without an installed TrueType face (the web build) text is drawn in
/// egui's bundled Ubuntu Light, embedded with its ToUnicode map.
#[test]
fn pdf_text_in_the_fallback_font() {
    NO_SYSTEM_FONTS.with(|c| c.set(true));
    let db = db(&PEOPLE);
    let found = sorted(&db);
    let (bytes, _) = pdf(&db, &Charts::new(), 1, &found, &[], &Paper::letter(), None).unwrap();
    NO_SYSTEM_FONTS.with(|c| c.set(false));
    assert!(base_font(&bytes, "FN1").ends_with("Ubuntu-Light"));
    for s in ["(People \\(report\\)) Tj", "(Ada) Tj", "(Page 1 of 1) Tj"] {
        assert!(has(&bytes, s), "{s}");
    }
}

/// A graphic object (kind 3) prints its picture from the file's store,
/// once per PDF however many pages show it; `\r` breaks text lines.
#[test]
fn pdf_pictures_and_line_breaks() {
    let mut db = db(&PEOPLE);
    let mut bmp = b"BM".to_vec();
    for v in [62u32, 0, 54, 40, 1, 1] {
        bmp.extend(v.to_le_bytes());
    }
    bmp.extend(1u16.to_le_bytes());
    bmp.extend(24u16.to_le_bytes());
    bmp.extend([0; 24]);
    bmp.extend([0, 255, 0, 0]);
    db.pictures.insert(
        7,
        fmp12::containers::Stored {
            streams: [(*b"BMPf", bmp)].into(),
            ..Default::default()
        },
    );
    let l = &mut db.layouts[0];
    l.objects[0].text = Some("Two\rlines".into());
    let mut g = obj(9, 2.0, 300.0, None, None);
    g.kind = 3;
    g.picture = Some(7);
    l.objects.push(g);
    let found = sorted(&db);
    let paper = Paper::letter();
    let (bytes, _) = pdf(&db, &Charts::new(), 1, &found, &[], &paper, None).unwrap();
    assert!(has(&bytes, "(Two) Tj") && has(&bytes, "(lines) Tj"));
    // 120 × 18 at (36 + 300, 36 + 2) from the top-left corner: the
    // 1 × 1 picture as large as that allows, centred.
    assert!(has(
        &bytes,
        "1 0 0 1 336 38 cm\nq\n18 0 0 -18 51 18 cm\n/Fm1 Do\nQ"
    ));
    assert!(has(
        &bytes,
        "/Width 1\r\n\t/Height 1\r\n\t/BitsPerComponent 8\r\n\t/ColorSpace /DeviceRGB\r\n"
    ));
    // Its one green pixel.
    let rd = fmstore::pdf::PdfReader::parse(&bytes).unwrap();
    let images: Vec<Vec<u8>> = rd
        .xref
        .keys()
        .filter_map(|&n| rd.object(n))
        .filter(|o| o.get("Subtype").and_then(|s| s.name()) == Some("Image"))
        .map(|o| o.decoded().unwrap())
        .collect();
    assert_eq!(images, [vec![0, 255, 0]]);
}

/// A button's icon prints as vector outlines in the icon colour (the
/// text colour without one), its label beside it; an icon-only popover
/// button prints no label.
#[test]
fn pdf_button_icons() {
    use fmp12::layouts::{Icon, icon_position};
    let mut db = db(&PEOPLE);
    let svg = br#"<svg viewBox="0 0 24 24"><g class="fm_fill"><path d="M3 10 L21 10 L21 14 L3 14 Z"/></g></svg>"#;
    db.pictures
        .insert(5, fmp12::containers::Stored::new_icon("minus.svg", svg));
    let l = &mut db.layouts[0];
    let mut b = obj(20, 2.0, 300.0, None, Some("Go"));
    b.kind = 10;
    b.icon = Some(Icon {
        picture: 5,
        size: 12,
        position: icon_position::LEFT,
    });
    l.objects.push(b);
    let mut p = obj(21, 2.0, 440.0, None, Some("Hidden"));
    p.kind = 14;
    p.icon = Some(Icon {
        picture: 5,
        size: 12,
        position: icon_position::ICON_ONLY,
    });
    l.objects.push(p);
    let (bytes, _) = pdf(
        &db,
        &Charts::new(),
        1,
        &sorted(&db),
        &[],
        &Paper::letter(),
        None,
    )
    .unwrap();
    // An icon (PRN-02 §2.8.6: clipped to its 24 × 24 view) filled black
    // (the text colour): the minus bar's outline, even-odd.
    let v = view(&bytes);
    let icon = "0 0 m\n24 0 l\n24 24 l\n0 24 l\nh\nW\nn\n0 0 0 rg\n";
    let path = &v[v.find(icon).expect("icon") + icon.len()..];
    let path = &path[..path.find("Q\n").unwrap()];
    assert!(
        path.contains(" m\n") && path.ends_with(" l\nh\nf*\n"),
        "{path}"
    );
    assert!(has(&bytes, "(Go) Tj"));
    assert!(!has(&bytes, "(Hidden) Tj"));
}

/// APP-09 v1.4 §2.8: a vertical button bar's segments print one under the
/// other, at their own bounds.
#[test]
fn pdf_vertical_button_bar() {
    let mut db = db(&PEOPLE);
    let l = &mut db.layouts[0];
    l.parts = vec![part(part::BODY, 0.0, 140.0)];
    l.objects.clear();
    let mut bar = obj(20, 2.0, 300.0, None, None);
    (bar.kind, bar.flags) = (18, 1);
    (bar.bounds.bottom, bar.bounds.right) = (134.0, 400.0);
    l.objects.push(bar);
    for (id, top, text) in [(21, 1.0, "One"), (22, 44.0, "Two")] {
        let mut s = obj(id, top, 1.0, None, Some(text));
        (s.kind, s.parent) = (10, Some(20));
        (s.bounds.bottom, s.bounds.right) = (top + 43.0, 99.0);
        l.objects.push(s);
    }
    let (order, paper) = (sorted(&db), Paper::letter());
    let (bytes, _) = pdf(&db, &Charts::new(), 1, &order, &[], &paper, None).unwrap();
    let v = view(&bytes);
    let y = |s: &str| -> f64 {
        let to = v.find(s).unwrap_or_else(|| panic!("no {s} in {v}"));
        let at = v[..to].lines().rfind(|l| l.ends_with(" cm"));
        at.unwrap()
            .split(' ')
            .rev()
            .nth(1)
            .unwrap()
            .parse()
            .unwrap()
    };
    // The page is flipped: down is more.
    assert_eq!((y("(Two) Tj") - y("(One) Tj")).round(), 43.0);
}

/// Style runs of a text object (FORMAT.md §10): "Big" 24 pt bold red,
/// " ital" italic; a centred second paragraph.
#[test]
fn pdf_styled_text() {
    let mut db = db(&PEOPLE);
    let style = |mask: u16, face: u16, size: u16, rgba: [u8; 4]| {
        let mut v: Vec<u8> = [mask, 0, face, size]
            .iter()
            .flat_map(|x| x.to_be_bytes())
            .collect();
        v.extend(rgba);
        v.push(0);
        v
    };
    let block = |runs: &[(u32, u32)], styles: &[Vec<u8>]| {
        let mut b = (runs.len() as u32).to_be_bytes().to_vec();
        for (s, i) in runs {
            b.extend(s.to_be_bytes());
            b.extend(i.to_be_bytes());
        }
        b.extend((styles.len() as u32).to_be_bytes());
        for st in styles {
            b.extend(1u32.to_be_bytes());
            b.extend((st.len() as u32).to_be_bytes());
            b.extend(st);
        }
        b
    };
    let mut centre = vec![0u8; 36];
    centre[1] = 0x80;
    centre[29] = 2;
    let o = &mut db.layouts[0].objects[0];
    o.text = Some("Big ital\rSecond".into());
    o.text_runs = vec![
        (
            1,
            block(
                &[(0, 0), (3, 1)],
                &[
                    // LAY-04 v1.7 §2.12: bold 256, italic 512.
                    style(0x16, 256, 24, [255, 0, 0, 255]),
                    style(0x20, 512, 0, [0; 4]),
                ],
            ),
        ),
        (2, block(&[(0, 0), (9, 1)], &[vec![0; 36], centre])),
    ];
    let found = sorted(&db);
    let (bytes, _) = pdf(&db, &Charts::new(), 1, &found, &[], &Paper::letter(), None).unwrap();
    // Each run piece is its own text object (PRN-02 §2.8.4) in its face's
    // font: "Big" red, 24 pt, bold; " ital" black, italic.
    let v = view(&bytes);
    let object = |tj: &str| {
        let end = v.find(tj).expect(tj);
        let start = v[..end].rfind("BT\n").unwrap();
        let font = v[start..end].rsplit_once("/").unwrap().1;
        let font = &font[..font.find(' ').unwrap()];
        (v[start..end].to_string(), base_font(&bytes, font))
    };
    let (big, font) = object("(Big) Tj");
    assert!(
        big.contains("1 0 0 rg\n") && big.contains(" 24 Tf\n"),
        "{big}"
    );
    assert!(font.ends_with("-Bold"), "{font}");
    let (ital, font) = object("( ital) Tj");
    assert!(
        ital.contains("0 0 0 rg\n") && ital.contains(" 12 Tf\n"),
        "{ital}"
    );
    assert!(font.ends_with("-Italic"), "{font}");
    assert!(has(&bytes, "(Second) Tj"));
}

#[test]
fn running_totals_in_bodies_and_sub_summaries() {
    // Total becomes a running total restarting for each City group.
    let mut db = db(&PEOPLE);
    let mut raw = vec![1, 0x15, 2, 1, 0, 0, 0, 0, 2, 1, AMOUNT as u8, 0, 0, 0, 0, 1];
    raw.extend([
        4,
        3,
        0xD0,
        0,
        (T - 128) as u8,
        0x7F,
        2,
        1,
        CITY as u8,
        0,
        0,
        0,
        0,
        1,
    ]);
    db.tables[0].fields[3].def.summary_raw = raw;
    let found = sorted(&db);
    let sort = [(CITY, Order::Ascending).into()];
    let layout = &db.layouts[0];
    let pages = paginate(&db, layout, &found, &sort, &Paper::letter());
    let shown = |kind: u64| -> Vec<String> {
        pages[0]
            .bands
            .iter()
            .filter(|b| layout.parts[b.part].kind == kind)
            .map(|b| field_text(&db, layout, &found, &sort, b, TOTAL))
            .collect()
    };
    // Oslo: Di 40; Paris: Bob 20; Rome: Ada 10, Cy 30, Ed (empty).
    assert_eq!(shown(part::BODY), ["40", "20", "10", "40", "40"]);
    assert_eq!(shown(part::LEADING_SUB_SUMMARY), ["40", "20", "40"]);
    // PRT-D2 R20: the other parts have the final total, restarted nowhere.
    for whole in [part::HEADER, part::TRAILING_GRAND_SUMMARY, part::FOOTER] {
        assert_eq!(shown(whole), ["100"], "part {whole}");
    }
    // Unsorted, it does not restart.
    let all = [3, 1, 0, 2, 4];
    let pages = paginate(&db, layout, &all, &[], &Paper::letter());
    let body: Vec<String> = pages[0]
        .bands
        .iter()
        .filter(|b| layout.parts[b.part].kind == part::BODY)
        .map(|b| field_text(&db, layout, &all, &[], b, TOTAL))
        .collect();
    assert_eq!(body, ["40", "60", "70", "100", "100"]);
}

/// PRT-D2 R9 (V23): the current record alone, with no sub-summary in a
/// sorted found set, and in each part; its totals cover the found set.
#[test]
fn the_current_record_prints_alone_with_the_totals_of_all() {
    let db = db(&PEOPLE);
    let (found, sort) = (sorted(&db), [(CITY, Order::Ascending).into()]);
    let layout = &db.layouts[0];
    let print = PrintOptions {
        only: Some(2),
        ..Default::default()
    };
    let pages = paginate_as(&db, layout, &found, &sort, &Paper::letter(), &print);
    assert_eq!(pages.len(), 1);
    let bands: Vec<_> = (pages[0].bands.iter())
        .map(|b| {
            let total = field_text(&db, layout, &found, &sort, b, TOTAL);
            (layout.parts[b.part].kind, b.record, total)
        })
        .collect();
    let kinds = [
        part::HEADER,
        part::BODY,
        part::TRAILING_GRAND_SUMMARY,
        part::FOOTER,
    ];
    assert_eq!(bands, kinds.map(|k| (k, Some(2), "100".to_string())));
    let paper = Paper::letter();
    let (bytes, n) = pdf_from(&db, &Charts::new(), 1, &found, &sort, &paper, None, &print).unwrap();
    assert_eq!(n, 1);
    assert!(has(&bytes, "(Cy) Tj") && has(&bytes, "(100) Tj"));
    assert!(!has(&bytes, "(Ada) Tj") && !has(&bytes, "City: "));
}

/// LAY-D4 R23, R24: what is merged in a text has the text's own formats,
/// whatever placeholder it comes from.
#[test]
fn merged_values_have_the_texts_own_formats() {
    let mut db = db(&PEOPLE);
    let mut own = fmp12::formats::Format::new_default();
    own.fmt.number.style = fmp12::formats::NumberStyle::Percent;
    (db.windows.globals).insert(("$$rate".into(), 1), calc::Value::int(3));
    let o = &mut db.layouts[0].objects[0];
    o.text = Some("<<Total>> {{FoundCount}} <<$$rate>>".into());
    let shown = |db: &Database| {
        let (bytes, _) = pdf(db, &Charts::new(), 1, &[0, 1], &[], &Paper::letter(), None).unwrap();
        ["(30 2 3) Tj", "(3000% 200% 300%) Tj"].map(|s| has(&bytes, s))
    };
    assert_eq!(shown(&db), [true, false]);
    db.layouts[0].objects[0].format = Some(own);
    assert_eq!(shown(&db), [false, true]);
}

/// Two records on a layout whose body is 600 pt with option 64 and holds a
/// 30-line text filling 72–527 (lines of 15 pt from 75, padding 3 above and
/// 2 below; on a Mac 72–437, lines of 12 pt):
/// record 2 has 60 pt left on page 1 (720 − 40 − 600 − 20), so its cut
/// falls after L3.
fn cut_db() -> Database {
    let mut db = db(&[("Ada", "X", "1"), ("Bob", "X", "1")]);
    let l = &mut db.layouts[0];
    l.parts[2].height = 600.0;
    l.parts[2].options = 64;
    for p in &mut l.parts[3..] {
        p.top += 580.0;
    }
    for o in &mut l.objects[5..] {
        o.bounds.top += 580.0;
        o.bounds.bottom += 580.0;
    }
    let text: Vec<String> = (1..=30).map(|k| format!("L{k}")).collect();
    let mut t = obj(9, 72.0, 300.0, None, Some(&text.join("\r")));
    t.bounds.bottom = 77.0 + 30.0 * LINE;
    l.objects.push(t);
    db
}

/// PRN-01 v1.6 §2.7 (PR12, PR13): a body cut across pages (option 64) is
/// drawn on both, clipped at the cut: its text splits between its lines,
/// each line wholly on one page, none printed twice.
#[test]
fn cut_text_splits_between_lines() {
    let db = cut_db();
    let (bytes, n) = pdf(&db, &Charts::new(), 1, &[0, 1], &[], &Paper::letter(), None).unwrap();
    assert_eq!(n, 2);
    let pages = page_views(&bytes);
    let count = |p: &str, k: usize| p.matches(&format!("(L{k}) Tj")).count();
    let first: Vec<usize> = (1..=30).filter(|&k| count(&pages[0], k) == 2).collect();
    // Page 1: record 1 whole, record 2's first lines; page 2 the rest.
    assert_eq!(first, [1, 2, 3]);
    for k in 1..=30 {
        assert_eq!(count(&pages[0], k) + count(&pages[1], k), 2, "L{k}");
    }
}

/// PRN-01 v1.7 §2.7 (PR14): beside the 30 lines (15 pt from 15 in the
/// body), a text `G1…G12` half a line lower (from 22.5). The cut (60)
/// falls inside G3 (52.5–67.5): it is raised to one point above G3, L3
/// (45–60) is printed whole on page 1, G3 and L4 on page 2; no line is
/// printed twice or split.
#[test]
fn line_across_the_cut_moves_whole() {
    let mut db = cut_db();
    let g: Vec<String> = (1..=12).map(|k| format!("G{k}")).collect();
    let mut t = obj(10, 79.5, 450.0, None, Some(&g.join("\r")));
    // 12 lines and the padding (3 pt above, 2 below): from 82.5.
    t.bounds.bottom = 84.5 + 12.0 * LINE;
    db.layouts[0].objects.push(t);
    let paper = Paper::letter();
    let (bytes, n) = pdf(&db, &Charts::new(), 1, &[0, 1], &[], &paper, None).unwrap();
    assert_eq!(n, 2);
    let pages = page_views(&bytes);
    let count = |p: &str, s: &str| p.matches(&format!("({s}) Tj")).count();
    let first = |pre: &str, n: usize| -> Vec<usize> {
        (1..=n)
            .filter(|&k| count(&pages[0], &format!("{pre}{k}")) == 2)
            .collect()
    };
    // G3 crosses the limit of 15-point lines, L4 that of 12-point ones.
    let (lines, raised) = if cfg!(target_os = "macos") {
        (3, 50.0)
    } else {
        (2, 51.5)
    };
    assert_eq!(first("L", 30), [1, 2, 3]);
    assert_eq!(first("G", 12), (1..=lines).collect::<Vec<_>>());
    for (pre, n) in [("L", 30), ("G", 12)] {
        for k in 1..=n {
            let s = format!("{pre}{k}");
            assert_eq!(count(&pages[0], &s) + count(&pages[1], &s), 2, "{s}");
        }
    }
    // Page 1's piece: clipped at the page's limit (60), lines from the
    // raised cut on left out.
    let (out, _, _) = drawn(
        &db,
        &Charts::new(),
        1,
        &[0, 1],
        &[],
        &paper,
        &PrintOptions::default(),
    )
    .unwrap();
    let g1 = out.pages[0]
        .groups
        .iter()
        .find(|g| g.cut.is_some())
        .unwrap();
    let top = g1.bounds.top;
    assert_eq!(
        (g1.bounds.bottom - top, g1.cut.map(|c| c - top)),
        (60.0, Some(raised))
    );
}

/// The next page starts one point above the first line that doesn't fit, or
/// that starts right at the page's end; an empty field counts as one line
/// (FileMaker Pro 26.0.1).
#[test]
fn a_page_ends_one_point_above_a_line() {
    // Where record 2 with object `o` is cut, if not after the 60 points that
    // are left on page 1.
    let cut = |o: LayoutObject, name: &str| {
        let mut db = cut_db();
        let l = &mut db.layouts[0];
        l.objects.retain(|o| o.id != 9);
        l.objects.push(o);
        db.set_values(T, 1, &[(NAME, name.into())]);
        let (paper, options) = (Paper::letter(), PrintOptions::default());
        let none = Charts::new();
        let (out, ..) = drawn(&db, &none, 1, &[0, 1], &[], &paper, &options).unwrap();
        let piece = out.pages[0].groups.iter().find(|g| g.cut.is_some());
        piece.and_then(|g| Some(g.cut? - g.bounds.top))
    };
    // Two lines, the first `top` under the body's top (60): the text has room
    // of 3 points above them and 2 below.
    let lines = |top: f64| {
        let mut o = obj(10, 57.0 + top, 450.0, None, Some("Ada\rBob"));
        o.bounds.bottom = o.bounds.top + 5.0 + 2.0 * LINE;
        cut(o, "")
    };
    let cuts = [30.0, 52.0, 60.0, 62.0].map(lines);
    assert_eq!(cuts, [None, Some(51.0), Some(59.0), None]);
    let field = |name| cut(obj(10, 112.0, 450.0, Some(NAME), None), name);
    assert!(field("").is_some());
    assert_eq!(field(""), field("Bob"));
}

/// PRN-01 v1.6 §2.7 (PR13): a text with a fill and a 2-point border
/// crossing the cut is drawn on both pages, clipped at the cut: page 1
/// keeps the fill and the top and side borders (the bottom one is past
/// the clip), page 2 the fill, sides and bottom (the top one above it).
#[test]
fn cut_box_open_at_the_cut() {
    use fmp12::theme::{Length, NORMAL, Rgba, SELF, Theme, Unit, Value, prop};
    let mut db = cut_db();
    let mut own = fmp12::theme::Props::new();
    let red = Value::Color(Rgba {
        r: 1.0,
        g: 0.0,
        b: 0.0,
        a: 1.0,
    });
    own.insert(prop::BACKGROUND_COLOR, red.clone());
    for i in 0..4 {
        own.insert(prop::BORDER_COLOR + i, red.clone());
        let w = Length {
            value: 2.0,
            unit: Unit::Pt,
        };
        own.insert(prop::BORDER_WIDTH + i, Value::Length(w));
    }
    let mut theme = Theme::default();
    theme
        .styles
        .insert((0, String::new()), [((SELF, NORMAL), own)].into());
    db.themes = vec![theme];
    let paper = Paper::letter();
    let (out, _, _) = drawn(
        &db,
        &Charts::new(),
        1,
        &[0, 1],
        &[],
        &paper,
        &PrintOptions::default(),
    )
    .unwrap();
    let ml = paper.margins[3];
    // Nothing past the printable width (PR40).
    let mut groups = out.pages.iter().flat_map(|p| &p.groups);
    assert!(groups.all(|g| g.bounds.right == paper.width - paper.margins[1]));
    // The cut band's group on page `i`: its height, the text's fill and
    // its horizontal borders' y, in the group's coordinates.
    let piece = |i: usize| {
        let g = out.pages[i]
            .groups
            .iter()
            .find(|g| g.bounds.top > 0.0)
            .unwrap();
        let ours = |s: &&Shape| (s.bounds().left - (ml + 300.0)).abs() < 1e-6;
        let fill = g
            .shapes
            .iter()
            .filter(ours)
            .any(|s| matches!(s, Shape::Path { fill: Some(_), .. }));
        // The border is one path: its top and bottom edges.
        let rules: Vec<f64> = g
            .shapes
            .iter()
            .filter(ours)
            .filter(|s| {
                matches!(
                    s,
                    Shape::Path {
                        stroke: Some(_),
                        ..
                    }
                )
            })
            .flat_map(|s| [s.bounds().top, s.bounds().bottom])
            .collect();
        (g.bounds.bottom - g.bounds.top, fill, rules)
    };
    let (h1, fill1, r1) = piece(0);
    let (h2, fill2, r2) = piece(1);
    assert!(fill1 && fill2);
    assert_eq!(r1.len(), 2, "{r1:?}");
    assert_eq!(r2.len(), 2, "{r2:?}");
    // Page 1: top border inside, bottom border past the clip.
    assert!(r1[0] >= 0.0 && r1[0] < h1 && r1[1] > h1, "{h1} {r1:?}");
    // Page 2: top border above the clip, bottom border inside.
    assert!(r2[0] < 0.0 && r2[1] > 0.0 && r2[1] <= h2, "{h2} {r2:?}");
}

/// LAY-04 v1.6 §2.11: a style change the layout holds (key `21`) is
/// printed over the theme's.
#[test]
fn pending_style_change_printed() {
    use fmstore::themes as th;
    let mut db = cut_db();
    db.themes = vec![fmp12::theme::Theme::default()];
    let reds = |db: &Database| {
        let o = PrintOptions::default();
        let paper = Paper::letter();
        let (out, _, _) = drawn(db, &Charts::new(), 1, &[0, 1], &[], &paper, &o).unwrap();
        let shapes = out
            .pages
            .iter()
            .flat_map(|p| &p.groups)
            .flat_map(|g| &g.shapes);
        shapes
            .filter(|s| {
                matches!(
                    s,
                    Shape::Path {
                        fill: Some([1.0, 0.0, 0.0]),
                        ..
                    }
                )
            })
            .count()
    };
    assert_eq!(reds(&db), 0);
    let mut s = th::ObjectStyle::default_for(0);
    let red = fmstore::layouts::Prop::Color([1.0, 0.0, 0.0, 1.0]);
    s.local.insert(fmstore::layouts::PROP_FILL, red);
    let held = th::with_style_change(&[], "", 0, &s.encode().encode()).unwrap();
    db.layouts[0].styles_raw = held;
    assert!(reds(&db) > 0);
}

#[test]
fn page_breaks_at_paper_size() {
    let names: Vec<String> = (0..100).map(|i| format!("P{i}")).collect();
    let rows: Vec<(&str, &str, &str)> = names.iter().map(|n| (n.as_str(), "X", "1")).collect();
    let db = db(&rows);
    let found: Vec<usize> = (0..100).collect();
    // 720 pt minus header 40 and footer 20 leaves 33 bodies a page;
    // 100 bodies and the grand summary need 4 pages.
    let (bytes, n) = pdf(&db, &Charts::new(), 1, &found, &[], &Paper::letter(), None).unwrap();
    assert_eq!((n, page_count(&bytes)), (4, 4));
    assert!(has(&bytes, "/Count 4"));
    assert!(has(&bytes, "(Page 4 of 4) Tj"));
    assert!(has(&bytes, "(P99) Tj"));
    // Landscape letter: 540 - 60 = 480, 24 a page: 5 pages.
    let (_, n) = pdf(
        &db,
        &Charts::new(),
        1,
        &found,
        &[],
        &Paper::letter().landscape(),
        None,
    )
    .unwrap();
    assert_eq!(n, 5);
    let (_, n) = pdf(
        &db,
        &Charts::new(),
        1,
        &found,
        &[],
        &Paper::a4().with_margins(0.0),
        None,
    )
    .unwrap();
    assert_eq!(n, 3);
    // Empty found set: one page with header, grand summary and footer.
    let (bytes, n) = pdf(&db, &Charts::new(), 1, &[], &[], &Paper::letter(), None).unwrap();
    assert_eq!(n, 1);
    assert!(has(&bytes, "(Grand) Tj"));
}

/// File › Print Setup… (PRN-01 v1.9 §2.8): the paper and orientation
/// chosen give the PDF's `MediaBox`; A4 portrait by default (§2.3), and a
/// landscape A4 page is 571 points high inside 12-point margins (§2.7).
#[test]
fn page_setup_paper() {
    let a4 = PageSetup::default().paper([12.0; 4]);
    assert_eq!((a4.width, a4.height), (595.0, 842.0));
    let wide = PageSetup {
        landscape: true,
        ..PageSetup::default()
    }
    .paper([12.0; 4]);
    assert_eq!((wide.width, wide.height), (842.0, 595.0));
    assert_eq!(wide.height - wide.margins[0] - wide.margins[2], 571.0);
    let db = db(&[("A", "X", "1")]);
    let letter = PageSetup {
        size: 1,
        landscape: true,
        ..PageSetup::default()
    };
    let comm = fmstore::scripts::PageComm::default();
    let custom = PageSetup::stored(&comm.with(200.0, 300.0, true).unwrap(), false);
    for (setup, media) in [
        (PageSetup::default(), "[ 0 0 595 842 ]"),
        (letter, "[ 0 0 792 612 ]"),
        (custom, "[ 0 0 300 200 ]"),
    ] {
        let paper = setup.paper([12.0; 4]);
        let (bytes, _) = pdf(&db, &Charts::new(), 1, &[0], &[], &paper, None).unwrap();
        assert!(has(&bytes, media), "{media}");
    }
    for (w, h) in [
        (10.0, 500.0),
        (500.0, 20_000.0),
        (f32::NAN, 500.0),
        (500.0, f32::INFINITY),
    ] {
        assert_eq!(comm.with(w, h, false), None, "{w} {h}");
    }
}

#[test]
fn template_list_layout() {
    let dir =
        std::path::PathBuf::from(r"C:\Program Files\FileMaker\FileMaker Pro\DynamicTemplates");
    let path = dir.join("Assets").join("en.fmp12");
    if !path.exists() {
        return;
    }
    let mut db = Database::open(path).unwrap();
    let ti = db.tables.iter().position(|t| t.name == "Assets").unwrap();
    let tid = db.tables[ti].id;
    let name = db.tables[ti].field_by_name("Name").unwrap().id;
    let price = db.tables[ti].field_by_name("Price").unwrap().id;
    for (n, p) in [("Laptop", "1200"), ("Desk", "300.5")] {
        let r = db.new_record(tid).unwrap();
        db.tables[ti].records[r].values.insert(name, n.into());
        db.tables[ti].records[r].values.insert(price, p.into());
    }
    let layout = db
        .layouts
        .iter()
        .find(|l| l.name == "Asset List")
        .unwrap()
        .id;
    let (bytes, n) = pdf(
        &db,
        &Charts::new(),
        layout,
        &[0, 1],
        &[],
        &Paper::letter().landscape(),
        None,
    )
    .unwrap();
    assert_eq!((n, page_count(&bytes)), (1, 1));
    for s in [
        "(Laptop) Tj",
        "(Desk) Tj",
        "(Purchase Date) Tj",
        // The total with the field object's currency format. The object
        // uses the system's separators (flag 4000, LAY-03 v1.3 §2.9), so
        // on the default (French) system locale FileMaker shows it
        // grouped with a narrow no-break space and a decimal comma.
        "($1\u{202F}500,50) Tj",
    ] {
        assert!(has(&bytes, s), "{s}");
    }
    // Themed: the body text is not plain black everywhere.
    assert!(has(&bytes, " rg\n"));
}

/// The charts of `fmp12/tests/fixtures/charts.fmp12` (made in FileMaker
/// Pro 26) in a PDF: titles, legends, category labels and filled marks.
#[test]
fn charts_in_pdf() {
    let f = fmp12::File::open(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../fmp12/tests/fixtures/charts.fmp12"
    ))
    .unwrap();
    let mut db = engine::Database::load(&f).unwrap();
    let charts = Charts::new();
    let l = db.layouts.iter().position(|l| l.name == "Sales").unwrap();
    // The body (110–768, 658 pt) holds four rows of charts; with
    // « Autoriser le chevauchement » (64), as in PR16, it is cut across
    // pages.
    db.layouts[l].parts[1].options = 64;
    let layout = &db.layouts[l];
    let t = db
        .table_of((layout.table_occurrence & 0xFFF) as u32)
        .unwrap();
    let found: Vec<usize> = (0..t.records.len()).collect();
    // Letter landscape (612 pt tall, 540 printable): page 1 holds the
    // body's first 540 pt, so the lowest row of charts (485–635 in the
    // body) is cut and its labels (680) are on page 2.
    let paper = Paper::letter().landscape();
    let (bytes, _) = pdf(&db, &charts, layout.id, &found, &[], &paper, None).unwrap();
    let pv = page_views(&bytes);
    assert!(!pv[0].contains("(North) Tj") && pv[1].contains("(North) Tj"));
    // PRN-01 v1.7 (PR16): a chart crossing the cut is drawn on both pages,
    // clipped, at the same place and scale: its shapes on page 2 are those
    // of page 1 moved up by the cut.
    let (out, _, _) = drawn(
        &db,
        &charts,
        layout.id,
        &found,
        &[],
        &paper,
        &PrintOptions::default(),
    )
    .unwrap();
    let cut_group = |i: usize| {
        out.pages[i]
            .groups
            .iter()
            .find(|g| g.bounds.top > 0.0)
            .unwrap()
    };
    let (g1, g2) = (cut_group(0), cut_group(1));
    let cut = g1.bounds.bottom - g1.bounds.top;
    let across = g1.shapes.iter().any(|s| {
        let b = s.bounds();
        b.top < cut
            && b.bottom > cut
            && g2.shapes.iter().any(|t| {
                let c = t.bounds();
                (c.top - (b.top - cut)).abs() < 1e-6
                    && (c.bottom - c.top - (b.bottom - b.top)).abs() < 1e-6
                    && c.left == b.left
            })
    });
    assert!(across && cut == 540.0, "{cut}");
    for s in [
        "(Two series) Tj",
        "(Cost) Tj",
        "(Jan) Tj",
        "(May) Tj",
        "(North) Tj",
        "(200) Tj",
        // Filled marks: polygons (pie slices, areas) as filled icon paths
        // in their 24 × 24 view (PRN-02 §2.8.6).
        "\n0 0 m\n24 0 l\n24 24 l\n0 24 l\nh\nW\nn\n",
        " l\nh\nf*\n",
    ] {
        assert!(has(&bytes, s), "{s}");
    }
}

/// The chart's values in the body, for the first record of `found`, unsorted.
fn chart_data(
    db: &Database,
    c: &fmstore::charts::Chart,
    to: u32,
    records: &[usize],
) -> chart::Data {
    let set = engine::FoundSet {
        table: db.table_of(to).unwrap().id,
        records,
        sort: &[],
    };
    chart::data(
        db,
        c,
        to,
        set,
        records.first().copied(),
        &Default::default(),
    )
}

/// CHT-D1 R13 to R15a: the points of a chart over a sorted source, and what
/// a summary field, a running one and a plain field are worth there, by the
/// part the chart is in (V5, V19, V23 to V28, V65).
#[test]
fn chart_points_follow_the_sort_and_the_part() {
    use fmstore::charts::{ChartTheme, Settings, Source, Y_DATA};
    let mut db = db(&[
        ("a", "A", "10"),
        ("b", "A", "20"),
        ("c", "B", "5"),
        ("d", "B", "7"),
    ]);
    let mut running = field(RUNNING, "Running", 3, 2);
    // As « Total », running, without a restart.
    running.def.summary_raw = vec![1, 0x15, 2, 1, 0, 0, 0, 0, 2, 1, AMOUNT as u8, 0, 0, 0, 0, 0];
    db.tables[0].fields.push(running);
    let chart = |per_group: bool, y: &str| {
        let s = Settings::default_block(&ChartTheme::basecraft_default());
        let mut bytes = s.bytes;
        bytes[116] = if per_group { 2 } else { 0 };
        let mut s = Settings::new(bytes);
        s.set_source(Source::FoundSet).unwrap();
        let mut c = fmstore::charts::Chart::new(CHART, s).unwrap();
        let k = fmp12::calc::compile(y, T, &People).unwrap();
        let (source, exec) = (k.tokens, k.compiled);
        c.set_calc(Y_DATA, Some(fmstore::scripts::Calc { source, exec }));
        c
    };
    let at = |kind: u64, per_group: bool, y: &str, record: usize, sort: &[u32]| {
        let sort: Vec<SortedBy> = (sort.iter())
            .map(|f| (*f, Order::Ascending).into())
            .collect();
        let mut p = part(kind, 0.0, 20.0);
        if kind == part::TRAILING_SUB_SUMMARY {
            p.break_field = Some((T, CITY));
        }
        let set = engine::FoundSet {
            table: T,
            records: &[0, 1, 2, 3],
            sort: &sort,
        };
        let place = chart::Place::of(&db, Some(&p), set, Some(record), None);
        let d = chart::data(&db, &chart(per_group, y), T, set, Some(record), &place);
        d.series[0].1.clone()
    };
    let (body, footer, sub) = (part::BODY, part::FOOTER, part::TRAILING_SUB_SUMMARY);
    let by = &[CITY][..];
    assert_eq!(at(body, true, "People::Total", 0, by), [30.0, 12.0], "V23");
    assert_eq!(at(body, false, "People::Total", 0, by), [42.0; 4], "V24");
    assert_eq!(at(sub, false, "People::Total", 1, by), [30.0; 2], "V25, A");
    assert_eq!(at(sub, false, "People::Total", 3, by), [12.0; 2], "V25, B");
    assert_eq!(
        at(body, true, "People::Running", 0, by),
        [10.0, 35.0],
        "V26"
    );
    assert_eq!(
        at(footer, true, "People::Running", 0, by),
        [30.0, 42.0],
        "V26"
    );
    assert_eq!(at(body, true, "People::Amount", 0, by), [10.0, 5.0], "V27");
    assert_eq!(
        at(footer, true, "People::Amount", 0, by),
        [20.0, 7.0],
        "V27"
    );
    assert_eq!(at(sub, true, "People::Total", 1, &[]), [42.0; 4], "V65");
    // V19: a point per value of the next sort field.
    assert_eq!(
        at(sub, true, "People::Amount", 1, &[CITY, NAME]),
        [10.0, 20.0],
        "V19"
    );
}

/// CHT-D1 R14 (V28): related records in the chart's own sort: a group's
/// point has its first record, whatever the part.
#[test]
fn chart_points_of_sorted_related_records() {
    use fmstore::charts::{ChartTheme, Settings, Source, Y_DATA};
    let mut db = db(&[
        ("a", "B", "5"),
        ("b", "A", "10"),
        ("c", "B", "7"),
        ("d", "A", "20"),
    ]);
    let mut other = db.occurrences[0].clone();
    (other.id, other.name) = (T + 1, "Others".into());
    db.occurrences.push(other);
    db.relationships = vec![fmp12::graph::Relationship {
        left: T,
        right: T + 1,
        predicates: vec![fmp12::graph::Predicate {
            op: fmp12::graph::JoinOp::Cartesian,
            left_field: NAME,
            right_field: NAME,
        }],
        ..Default::default()
    }];
    let mut s = Settings::default_block(&ChartTheme::basecraft_default());
    s.set_source(Source::Related).unwrap();
    s.set_related_table(Some(0x104000 | (T + 1))).unwrap();
    let own = fmstore::scripts::SortEntry::new(T + 1, CITY, false);
    s.set_related_sort(&[own]).unwrap();
    let k = fmp12::calc::compile("Others::Amount", T + 1, &People).unwrap();
    let y = fmstore::scripts::Calc {
        source: k.tokens,
        exec: k.compiled,
    };
    let values = |options: u8| {
        let mut bytes = s.bytes.clone();
        bytes[116] = options;
        let settings = Settings::new(bytes);
        let mut c = fmstore::charts::Chart::new(CHART, settings).unwrap();
        c.set_calc(Y_DATA, Some(y.clone()));
        let footer = part(part::FOOTER, 0.0, 20.0);
        let set = engine::FoundSet {
            table: T,
            records: &[0, 1],
            sort: &[],
        };
        let place = chart::Place::of(&db, Some(&footer), set, Some(0), None);
        let d = chart::data(&db, &c, T, set, Some(0), &place);
        d.series[0].1.clone()
    };
    assert_eq!(values(3), [10.0, 5.0], "sorted, by group");
    assert_eq!(values(1), [10.0, 20.0, 5.0, 7.0], "sorted");
    assert_eq!(values(0), [5.0, 10.0, 7.0, 20.0], "as related");
}

/// CHT-01 v1.1 §2.4: a *Bulles* series takes its X data and radius from its
/// own sub-nodes; without X data, from the chart's.
#[test]
fn bubbles_use_their_own_data() {
    use fmstore::charts::{SUB_0004, bubble_radius, y_data};
    let f = fmp12::File::open(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../fmp12/tests/fixtures/charts.fmp12"
    ))
    .unwrap();
    let db = engine::Database::load(&f).unwrap();
    let l = db.layouts.iter().find(|l| l.name == "Sales").unwrap();
    let o = l.objects.iter().find(|o| o.id == 11).unwrap();
    let mut c = o.chart.as_deref().unwrap().clone();
    c.set_calc(bubble_radius(2, 1), c.calc(y_data(1)).cloned());
    c.set_calc(SUB_0004, c.calc(y_data(2)).cloned());
    let to = (l.table_occurrence & 0xFFF) as u32;
    let d = chart_data(&db, &c, to, &[0, 1, 2]);
    let (a, b) = (&d.bubbles[0], &d.bubbles[1]);
    assert_eq!(a.radius, d.series[0].1);
    // Series 2 has no radius: the size BaseCraft wrote before v1.1.
    assert_eq!(b.radius, d.series[1].1);
    assert!(a.x.len() == 3 && b.x.is_empty());
}

/// CHT-02 v1.5 §2.8: the Y axis' limits are evaluated, only while their
/// flags say so, after the calculations of a *Bulles* chart's series too.
#[test]
fn chart_limits_are_evaluated() {
    let f = fmp12::File::open(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../fmp12/tests/fixtures/charts.fmp12"
    ))
    .unwrap();
    let db = engine::Database::load(&f).unwrap();
    let l = db.layouts.iter().find(|l| l.name == "Sales").unwrap();
    let to = (l.table_occurrence & 0xFFF) as u32;
    let limits = |id: u64, flags: bool, v: [&str; 2]| {
        let o = l.objects.iter().find(|o| o.id == id).unwrap();
        let mut c = o.chart.as_deref().unwrap().clone();
        for (sub, v) in c.y_limit_subs().into_iter().zip(v) {
            let source = fmp12::save::text_literal_tokens(v);
            let exec = fmp12::calc::compiled(&source).unwrap();
            c.set_calc(sub, Some(fmstore::scripts::Calc { source, exec }));
        }
        let s = c.settings.as_mut().unwrap();
        s.set_y_minimum(flags).unwrap();
        s.set_y_maximum(flags).unwrap();
        chart_data(&db, &c, to, &[0, 1, 2]).y_limits
    };
    assert_eq!(limits(2, true, ["10", "200"]), [Some(10.0), Some(200.0)]);
    assert_eq!(limits(2, true, ["", "none"]), [None, None]);
    assert_eq!(limits(2, false, ["10", "200"]), [None, None]);
    assert_eq!(limits(11, true, ["10", "200"]), [Some(10.0), Some(200.0)]);
}

const RUNNING: u32 = 9;
const CHART: fmstore::layouts::Bounds = fmstore::layouts::Bounds {
    top: 0.0,
    left: 0.0,
    bottom: 200.0,
    right: 400.0,
};

/// The names of [`db`]'s fields, for a chart's calculations.
struct People;
impl fmp12::calc::Resolve for People {
    fn occurrences(&self) -> Vec<(u32, String)> {
        vec![(T, "People".into()), (T + 1, "Others".into())]
    }
    fn fields(&self, _: u32) -> Vec<(u32, String)> {
        let f = [(NAME, "Name"), (CITY, "City"), (AMOUNT, "Amount")];
        let f = f
            .into_iter()
            .chain([(TOTAL, "Total"), (RUNNING, "Running")]);
        f.map(|(id, n)| (id, n.into())).collect()
    }
}

/// CAL-02 §2.4 and CHT-02 §2.7: a chart draws its values, not the digits of
/// their text: decimal commas, times and dates in a French file, over the
/// found set, over delimited data, and for the axis' limits.
#[test]
fn chart_values_are_not_their_digits() {
    use fmp12::schema::{DataType, DateOrder};
    use fmstore::charts::{
        ChartKind, ChartTheme, Settings, Source, X_DATA, Y_DATA, bubble_radius, bubble_x,
    };
    let mut db = db(&[
        ("0:59:00", "31/12/2026", "3,5"),
        ("1:00:00", "01/01/2027", "12,75"),
    ]);
    db.locale.language = 24;
    db.locale.decimal = ',';
    db.locale.date_order = DateOrder::Dmy;
    for (id, kind) in [(NAME, DataType::Time), (CITY, DataType::Date)] {
        let f = db.tables[0].fields.iter_mut().find(|f| f.id == id);
        f.unwrap().data_type = kind;
    }
    let data = |kind, source, calcs: &[(u16, &str)]| {
        let mut s = Settings::default_block(&ChartTheme::basecraft_default());
        s.set_kind(kind).unwrap();
        s.set_source(source).unwrap();
        s.set_y_minimum(true).unwrap();
        s.set_y_maximum(true).unwrap();
        let mut c = fmstore::charts::Chart::new(CHART, s).unwrap();
        for (sub, v) in calcs {
            let k = fmp12::calc::compile(v, T, &People).unwrap();
            let (source, exec) = (k.tokens, k.compiled);
            c.set_calc(*sub, Some(fmstore::scripts::Calc { source, exec }));
        }
        chart_data(&db, &c, T, &[0, 1])
    };
    let y = |source, calc| {
        let d = data(ChartKind::Column, source, &[(Y_DATA, calc)]);
        d.series[0].1.clone()
    };
    assert_eq!(y(Source::FoundSet, "People::Amount"), [3.5, 12.75]);
    assert_eq!(y(Source::FoundSet, "People::Amount / 5"), [0.7, 2.55]);
    assert_eq!(y(Source::FoundSet, "People::Name"), [3540.0, 3600.0]);
    let days = y(Source::FoundSet, "People::City");
    assert_eq!(days[1] - days[0], 1.0);
    assert_eq!(
        y(Source::CurrentRecord, "List ( 3.5 ; 12.75 )"),
        [3.5, 12.75]
    );
    assert_eq!(
        y(Source::CurrentRecord, "\"3,5¶abc¶,25\""),
        [3.5, 0.0, 0.25]
    );
    assert_eq!(y(Source::CurrentRecord, "People::Name"), [3540.0]);

    // CHT-D1 R10: so does *Nuage de points* take a series' own X data.
    let own = [(Y_DATA, "1"), (bubble_x(1, 1), "People::Amount")];
    let d = data(ChartKind::Scatter, Source::FoundSet, &own);
    assert_eq!(d.bubbles[0].x, [3.5, 12.75]);

    let d = data(
        ChartKind::Bubble,
        Source::FoundSet,
        &[
            (X_DATA, "People::Amount"),
            (Y_DATA, "1"),
            (bubble_x(1, 1), "People::Name"),
            (bubble_radius(1, 1), "People::Amount"),
            // One series: the Y axis' minimum and maximum.
            (0x0E, "0.5"),
            (0x0F, "Time ( 8 ; 0 ; 0 )"),
        ],
    );
    assert_eq!((d.x, d.categories.len()), (vec![3.5, 12.75], 2));
    assert_eq!(d.categories[0], "3,5");
    assert_eq!(d.bubbles[0].x, [3540.0, 3600.0]);
    assert_eq!(d.bubbles[0].radius, [3.5, 12.75]);
    assert_eq!(d.y_limits, [Some(0.5), Some(28800.0)]);
}

/// CHT-02 §2.2, byte 161: a chart's X labels at 45° in the PDF, turned about
/// their start; its Y title a quarter turn.
#[test]
fn chart_labels_turn_in_pdf() {
    let f = fmp12::File::open(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../fmp12/tests/fixtures/charts.fmp12"
    ))
    .unwrap();
    let mut db = engine::Database::load(&f).unwrap();
    let l = db.layouts.iter().position(|l| l.name == "Sales").unwrap();
    let id = db.layouts[l].id;
    let made = |db: &Database| {
        pdf(db, &Charts::new(), id, &[0], &[], &Paper::letter(), None)
            .unwrap()
            .0
    };
    let flat = made(&db);
    assert!(
        !has(&flat, "0.707")
            && has(
                &flat,
                "
0 -1 1 0 "
            )
    );
    for o in &mut db.layouts[l].objects {
        if let Some(s) = o.chart.as_mut().and_then(|c| c.settings.as_mut()) {
            s.set_x_label_angle(45).unwrap();
        }
    }
    assert!(has(
        &made(&db),
        "
0.707"
    ));
}

/// `Get ( PageNumber )` and `Get ( PageCount )` while saving as PDF, in a
/// footer calculation and in symbols (any case); 0 and nothing after.
#[test]
fn page_flags_while_printing() {
    let mut db = db(&PEOPLE);
    let mut c = field(9, "PageLabel", 2, 1);
    c.calc = Some("\"P\" & Get ( PageNumber ) & \"/\" & Get ( PageCount )".into());
    db.tables[0].fields.push(c);
    let l = &mut db.layouts[0];
    l.objects.push(obj(9, 101.0, 200.0, Some(9), None));
    l.objects.push(obj(
        10,
        101.0,
        350.0,
        None,
        Some("{{pagenumber}} {{No Such}} {{x"),
    ));
    let found = sorted(&db);
    // Room for header, footer and two body rows a page.
    let paper = Paper {
        height: 72.0 + 40.0 + 20.0 + 45.0,
        ..Paper::letter()
    };
    let (bytes, n) = pdf(&db, &Charts::new(), 1, &found, &[], &paper, None).unwrap();
    assert_eq!(n, 3);
    for s in [
        "(Page 1 of 3) Tj",
        "(Page 3 of 3) Tj",
        "(P1/3) Tj",
        "(P2/3) Tj",
        "(P3/3) Tj",
        "(2 {{No Such}} {{x) Tj",
    ] {
        assert!(has(&bytes, s), "{s}");
    }
    let get = |f: &str| {
        db.eval_source(&format!("Get ( {f} )"), T, T, None)
            .to_text()
    };
    assert_eq!(
        (get("PageNumber"), get("PageCount")),
        ("0".into(), String::new())
    );
}

/// PRN-01 v1.2 §2.5 through `fmstore::paginate`: « page break before
/// each occurrence », title header and leading grand summary, hide when
/// printing and slide left.
#[test]
fn prn01_breaks_titles_hiding_sliding() {
    let mut db = db(&PEOPLE);
    let found = sorted(&db);
    let sort = [(CITY, Order::Ascending).into()];
    db.layouts[0].parts[1].options = fmstore::layouts::PART_PAGE_BREAK_BEFORE;
    let pages = paginate(&db, &db.layouts[0], &found, &sort, &Paper::letter());
    // Oslo, Paris, Rome: each group but the first on a new page.
    assert_eq!(pages.len(), 3);

    let l = &mut db.layouts[0];
    l.parts[1].options = 0;
    l.parts.insert(0, part(part::TITLE_HEADER, 0.0, 30.0));
    l.parts
        .insert(2, part(part::LEADING_GRAND_SUMMARY, 70.0, 10.0));
    let l = &db.layouts[0];
    let pages = paginate(&db, l, &found, &sort, &Paper::letter());
    let kinds: Vec<u64> = pages[0]
        .bands
        .iter()
        .map(|b| l.parts[b.part].kind)
        .collect();
    assert_eq!(
        kinds[..3],
        [
            part::TITLE_HEADER,
            part::LEADING_GRAND_SUMMARY,
            part::LEADING_SUB_SUMMARY
        ]
    );
    assert_eq!(pages[0].bands[1].y, 30.0);
    assert_eq!(pages[0].bands[2].y, 40.0);
    // Page 1's room: 720 less title header 30, leading summary 10 and
    // footer 20; page 2 has the header (40) instead.
    let rows: Vec<(String, &str, &str)> = (0..60).map(|i| (format!("P{i}"), "X", "1")).collect();
    let rows: Vec<(&str, &str, &str)> = rows.iter().map(|r| (r.0.as_str(), r.1, r.2)).collect();
    let mut many = self::db(&rows);
    many.layouts[0].parts = l.parts.clone();
    let all: Vec<usize> = (0..60).collect();
    let pages = paginate(&many, &many.layouts[0], &all, &[], &Paper::letter());
    let bodies = |p: &Page| {
        p.bands
            .iter()
            .filter(|b| many.layouts[0].parts[b.part].kind == part::BODY)
            .count()
    };
    // (720 - 30 - 10 - 20) / 20 = 33 on page 1; (720 - 40 - 20) / 20 = 33.
    assert_eq!((bodies(&pages[0]), bodies(&pages[1])), (33, 27));

    let mut db = self::db(&PEOPLE);
    let l = &mut db.layouts[0];
    l.objects[3].options = fmp12::layouts::SLIDE_LEFT;
    l.objects[4].options = fmp12::layouts::SLIDE_LEFT;
    l.objects[5].options = fmp12::layouts::HIDE_WHEN_PRINTING;
    // Name shrinks; Amount keeps its 80-point gap after it.
    let (out, _) = print_records(&db, &[0]);
    let b = blocks(&out);
    let left = |s: &str| b.iter().find(|b| b.0 == s).unwrap().1.left;
    let wide = line_width(&out, "Ada").round() + 1.0 + 14.0;
    assert_eq!(left("10") - left("Ada"), wide + 80.0);
    let (bytes, _) = pdf(&db, &Charts::new(), 1, &[0], &[], &Paper::letter(), None).unwrap();
    assert!(has(&bytes, "(Ada) Tj"));
    assert!(!has(&bytes, "(Grand) Tj"));
}

/// PRN-01 v1.9 §2.8: « Numéroter les pages à partir de : 5 » numbers the
/// first page 5 (`{{PageNumber}}`); the page count is unchanged.
#[test]
fn first_page_number() {
    let db = db(&PEOPLE);
    let found = sorted(&db);
    let sort = [(CITY, Order::Ascending).into()];
    let paper = Paper::letter();
    let five = PrintOptions {
        first_page: 5,
        ..Default::default()
    };
    let (bytes, n) = pdf_from(&db, &Charts::new(), 1, &found, &sort, &paper, None, &five).unwrap();
    assert_eq!((n, page_count(&bytes)), (1, 1));
    let pages = page_views(&bytes);
    assert!(pages[0].contains("(Page 5 of 1) Tj"), "{}", pages[0]);
    // The default stays 1.
    let (bytes, _) = pdf(&db, &Charts::new(), 1, &found, &sort, &paper, None).unwrap();
    assert!(page_views(&bytes)[0].contains("(Page 1 of 1) Tj"));
}

/// LAY-09 v1.5 §2.5: a text object holding `data`, pasted as layout XML
/// with `<TextObj flags>` (none when `flags` is `None`) into a layout of
/// the blank file, as read back: its stored text and 7.1.
fn pasted_text(flags: Option<u64>, data: &str) -> LayoutObject {
    let mut file = include_bytes!("../../fmp12/assets/blank.fmp12").to_vec();
    let layout = fmstore::layouts::read_layouts(&file)
        .unwrap()
        .into_values()
        .find(|l| l.occurrence().is_some())
        .unwrap()
        .id;
    let tag = flags.map_or(String::new(), |f| format!("<TextObj flags=\"{f}\"/>"));
    let xml = format!(
        "<fmxmlsnippet type=\"LayoutObjectList\"><Layout><Object type=\"Text\" name=\"pasted\"><Bounds top=\"0\" left=\"0\" bottom=\"20\" right=\"120\"/><Text><StyledText><Data>{data}</Data></StyledText></Text>{tag}</Object></Layout></fmxmlsnippet>"
    );
    let who = fmstore::tables::Author {
        user: "u",
        account: "Admin",
    };
    let target = fmstore::clipboard::Target::Layout(layout);
    fmstore::clipboard::paste(&mut file, &xml, target, None, who, Default::default()).unwrap();
    let f = fmp12::File::from_bytes(file).unwrap();
    fmp12::layouts::layouts(&f)
        .unwrap()
        .into_iter()
        .flat_map(|l| l.objects)
        .find(|o| o.name == "pasted")
        .unwrap()
}

/// PRN-02 v1.3 F23: with « Numéroter les pages à partir de » 5, the
/// page-number symbol (`{{1015}}`, LAY-09) prints the page's position + 4
/// on every page: 5 on page 1, n + 4 on the last; the records are not
/// moved. LAY-09 v1.5 §2.5 (P06): pasted from layout XML with
/// `<TextObj flags="8">`, `{{NuméroPage}}` is stored as `{{1015}}` and
/// prints the number too; with `flags="0"` both print literally.
#[test]
fn f23_number_from_five_on_every_page() {
    let names: Vec<String> = (0..100).map(|i| format!("N{i:03}")).collect();
    let rows: Vec<(&str, &str, &str)> = names.iter().map(|n| (n.as_str(), "", "")).collect();
    let mut db = db(&rows);
    let live = pasted_text(Some(8), "P{{1015}} {{NuméroPage}}");
    assert_eq!(live.text.as_deref(), Some("P{{1015}} {{1015}}"));
    assert_eq!(live.text_flags, Some(8));
    let o = &mut db.layouts[0].objects[7];
    (o.text, o.text_flags) = (live.text, live.text_flags);
    let found: Vec<usize> = (0..100).collect();
    let paper = Paper::letter();
    let five = PrintOptions {
        first_page: 5,
        ..Default::default()
    };
    let (bytes, n) = pdf_from(&db, &Charts::new(), 1, &found, &[], &paper, None, &five).unwrap();
    assert!(n > 2, "{n} pages");
    let pages = page_views(&bytes);
    assert_eq!(pages.len(), n);
    let shown = |i: usize| format!("(P{} {}) Tj", i + 5, i + 5);
    for (i, p) in pages.iter().enumerate() {
        assert!(p.contains(&shown(i)), "page {}: {p}", i + 1);
    }
    // The same pages and records as numbered from 1.
    let (one, m) = pdf(&db, &Charts::new(), 1, &found, &[], &paper, None).unwrap();
    assert_eq!(m, n);
    let one = page_views(&one);
    assert!(one[0].contains("(P1 1) Tj"));
    assert!(pages[0].contains("(N000) Tj") && one[0].contains("(N000) Tj"));
    assert!(pages[n - 1].contains("(N099) Tj"));
    // `flags="0"` (and no `TextObj`): stored as given, printed literally.
    for flags in [Some(0), None] {
        let literal = pasted_text(flags, "P{{1015}} {{NuméroPage}}");
        assert_eq!(literal.text_flags, Some(0));
        let o = &mut db.layouts[0].objects[7];
        (o.text, o.text_flags) = (literal.text, literal.text_flags);
        let (bytes, _) =
            pdf_from(&db, &Charts::new(), 1, &found, &[], &paper, None, &five).unwrap();
        let p = &page_views(&bytes)[0];
        assert!(p.contains("(P{{1015}} {{NuméroPage}}) Tj"), "{p}");
    }
}

/// PRN-02 v1.2 F22: numbering from 5 keeps the page count (the cut
/// layout's two records on two pages).
#[test]
fn first_page_number_keeps_pages() {
    let db = cut_db();
    let five = PrintOptions {
        first_page: 5,
        ..Default::default()
    };
    let paper = Paper::letter();
    let (_, n) = pdf_from(&db, &Charts::new(), 1, &[0, 1], &[], &paper, None, &five).unwrap();
    assert_eq!(n, 2);
}

/// PRN-02 v1.5 §2.1b (F26, F29): numbering from 9 with pages 2 to 3:
/// only those two pages, which keep their numbers in the whole output
/// (10, 11); a range past the last page is refused.
#[test]
fn page_range_keeps_numbers() {
    let names: Vec<String> = (0..100).map(|i| format!("N{i:03}")).collect();
    let rows: Vec<(&str, &str, &str)> = names.iter().map(|n| (n.as_str(), "", "")).collect();
    let mut db = db(&rows);
    db.layouts[0].objects[7].text = Some("P{{1015}}".into());
    let found: Vec<usize> = (0..100).collect();
    let paper = Paper::letter();
    let (whole, n) = pdf(&db, &Charts::new(), 1, &found, &[], &paper, None).unwrap();
    assert!(n > 3, "{n} pages");
    let whole = page_views(&whole);
    let o = PrintOptions {
        first_page: 9,
        pages: Some((2, 3)),
        ..Default::default()
    };
    let (bytes, m) = pdf_from(&db, &Charts::new(), 1, &found, &[], &paper, None, &o).unwrap();
    let pages = page_views(&bytes);
    assert_eq!((m, pages.len()), (2, 2));
    assert!(
        pages[0].contains("(P10) Tj") && pages[1].contains("(P11) Tj"),
        "{pages:?}"
    );
    // The records of pages 2 and 3.
    let first = |p: &str| {
        p.split(") Tj")
            .find(|x| x.contains("(N"))
            .map(str::to_string)
    };
    assert_eq!(first(&pages[0]), first(&whole[1]));
    assert_eq!(first(&pages[1]), first(&whole[2]));
    let past = PrintOptions {
        pages: Some((n + 1, n + 2)),
        ..Default::default()
    };
    assert!(pdf_from(&db, &Charts::new(), 1, &found, &[], &paper, None, &past).is_err());
}

/// PRN-02 v1.2 §2.1a, F20: one blank record on one page, every field
/// empty; *formatées* draws the fields as on the layout (no box here),
/// *avec des cases* a white box with a thin dark border, *soulignées*
/// only a line under each field; the placeholder choice as formatted.
#[test]
fn blank_record_appearances() {
    let mut db = db(&[]);
    let r = db.tables[0].new_record();
    let paper = Paper::letter();
    let look = |a: Appearance| {
        let o = PrintOptions {
            appearance: a,
            ..Default::default()
        };
        let (out, _, n) = drawn(&db, &Charts::new(), 1, &[r], &[], &paper, &o).unwrap();
        assert_eq!(n, 1, "{a:?}");
        let shapes: Vec<&Shape> = out.pages[0].groups.iter().flat_map(|g| &g.shapes).collect();
        // A line's path stops half its width before each end.
        let wide = |s: &Shape| (s.bounds().right - s.bounds().left - 120.0).abs() < 0.6;
        let boxes = shapes
            .iter()
            .filter(|s| wide(s))
            .filter(|s| matches!(s, Shape::Path { fill: Some(c), .. } | Shape::Fill { rgb: c, .. } if *c == [1.0; 3]))
            .count();
        let lines = shapes
            .iter()
            .filter(|s| wide(s) && s.bounds().top == s.bounds().bottom)
            .count();
        let (bytes, _) = pdf_from(&db, &Charts::new(), 1, &[r], &[], &paper, None, &o).unwrap();
        // The labels print; the fields are empty.
        assert!(has(&bytes, "(People \\(report\\)) Tj"), "{a:?}");
        (boxes, lines)
    };
    let (b, l) = look(Appearance::AsFormatted);
    assert_eq!((b, l), (0, 0));
    assert_eq!(look(Appearance::Placeholder), (b, l));
    let (b, _) = look(Appearance::Boxes);
    assert!(b > 0, "boxes");
    let (b, l) = look(Appearance::Underlines);
    assert!(b == 0 && l > 0, "underlines {b} {l}");
}

pub(crate) struct NoNames;
impl fmp12::calc::Resolve for NoNames {
    fn occurrences(&self) -> Vec<(u32, String)> {
        Vec::new()
    }
    fn fields(&self, _: u32) -> Vec<(u32, String)> {
        Vec::new()
    }
}

/// LAY-02 v1.21 §2.11.1, E08–E09: the placeholder is not printed. Name
/// (object 4) has the placeholder `"PHX"`; the PDF of a record whose Name
/// is empty, and of a blank record (default options), has no `PHX`.
#[test]
fn e08_e09_placeholder_not_printed() {
    let mut db = db(&[("", "Paris", "5")]);
    let ph = fmp12::calc::compile("\"PHX\"", 0, &NoNames).unwrap().tokens;
    let o = db.layouts[0]
        .objects
        .iter_mut()
        .find(|o| o.id == 4)
        .unwrap();
    o.set_placeholder(Some(ph));
    let blank = db.tables[0].new_record();
    let paper = Paper::letter();
    let o = PrintOptions::default();
    for (case, r) in [("E08", 0), ("E09", blank)] {
        let (bytes, _) = pdf_from(&db, &Charts::new(), 1, &[r], &[], &paper, None, &o).unwrap();
        assert!(has(&bytes, "(People \\(report\\)) Tj"), "{case}");
        assert!(!has(&bytes, "PHX"), "{case}: no placeholder");
    }
}

/// PRN-02 v1.6 §2.1a, F30; PRN-01 v1.10 §2.8; LAY-02 v1.22 E12: a blank
/// record *with placeholder text* draws each field's placeholder in light
/// grey (#CCCCCC), whatever its Find-mode setting, evaluated at output time
/// (`Get ( PageNumber )` = 1); fields without one are empty. The other
/// appearances draw no placeholder.
#[test]
fn f30_blank_record_with_placeholder_text() {
    let mut db = db(&[]);
    let ph = |s: &str| fmp12::calc::compile(s, 0, &NoNames).unwrap().tokens;
    for o in &mut db.layouts[0].objects {
        match o.id {
            4 => o.set_placeholder(Some(ph("\"PHX\""))),
            5 => {
                o.set_placeholder(Some(ph("\"PC \" & Get ( PageNumber )")));
                o.field_flags |= fmp12::layouts::field_flags::FO_PLACEHOLDER_NO_FIND;
                assert!(!o.placeholder_in_find());
            }
            _ => {}
        }
    }
    let r = db.tables[0].new_record();
    let paper = Paper::letter();
    let out = |a: Appearance| {
        let o = PrintOptions {
            appearance: a,
            ..Default::default()
        };
        pdf_from(&db, &Charts::new(), 1, &[r], &[], &paper, None, &o)
            .unwrap()
            .0
    };
    let bytes = out(Appearance::Placeholder);
    let v = view(&bytes);
    for tj in ["(PHX) Tj", "(PC 1) Tj"] {
        let end = v.find(tj).expect(tj);
        let start = v[..end].rfind("BT\n").unwrap();
        let object = &v[start..end];
        assert!(object.contains("0.8 0.8 0.8 rg\n"), "{tj}: {object}");
    }
    assert!(has(&bytes, r"(People \(report\)) Tj"));
    for a in [
        Appearance::AsFormatted,
        Appearance::Boxes,
        Appearance::Underlines,
    ] {
        let b = out(a);
        assert!(!has(&b, "PHX") && !has(&b, "PC 1"), "{a:?}");
    }
}

/// LAY-09 v1.6 §2.5, P07: a text read from a file (7.1 known) with bit
/// `08` merges only the identifier form; `<<People::Name>>` by name prints
/// as written. BaseCraft's own unwritten text (no 7.1) still merges names.
#[test]
fn p07_name_form_merge_field_stays_literal() {
    let mut db = db(&[("Ada", "Paris", "5")]);
    let text = |id: u64, left: f64, s: &str, flags: Option<u64>| {
        let mut o = obj(id, 61.0, left, None, Some(s));
        o.bounds.right = left + 150.0;
        o.text_flags = flags;
        o
    };
    let r = fmp12::layouts::merge_ref_text(T, NAME, true);
    let objs = &mut db.layouts[0].objects;
    objs.retain(|o| !matches!(o.id, 4 | 5));
    objs.extend([
        text(20, 0.0, "PZ <<People::Name>>", Some(8)),
        text(21, 160.0, &format!("PX <<{r}>>"), Some(8)),
        text(22, 320.0, "PB <<People::Name>>", None),
    ]);
    let paper = Paper::letter();
    let o = PrintOptions::default();
    let (bytes, _) = pdf_from(&db, &Charts::new(), 1, &[0], &[], &paper, None, &o).unwrap();
    for s in ["(PZ <<People::Name>>) Tj", "(PX Ada) Tj", "(PB Ada) Tj"] {
        assert!(has(&bytes, s), "{s}");
    }
}

/// A field or table deleted since is named in a text and in a field object,
/// as FileMaker prints it. On a blank record nothing stands there.
#[test]
fn missing_fields_are_named_on_paper() {
    let mut db = db(&[("Ada", "Paris", "5")]);
    let text = |to, f| format!("A <<{}>> b", fmp12::layouts::merge_ref_text(to, f, false));
    let gone = |id, top, to: u32, f| LayoutObject {
        field: Some((0x104000 | u64::from(to), f, 1)),
        ..obj(id, top, 0.0, Some(NAME), None)
    };
    let objects = vec![
        obj(20, 0.0, 0.0, None, Some(&text(T, 99))),
        obj(21, 20.0, 0.0, None, Some(&text(T + 1, NAME))),
        obj(22, 40.0, 0.0, None, Some(&text(T, NAME))),
        gone(23, 60.0, T, 99),
        gone(24, 80.0, T + 1, u64::from(NAME)),
    ];
    body_only(&mut db, 100.0, objects);
    let words = ["A <Field Missing> b", "A <Table Missing> b", "A Ada b"];
    let (_, page) = print_records(&db, &[0]);
    for s in words.iter().chain(&["<Field Missing>", "<Table Missing>"]) {
        assert_eq!(page.matches(&format!("({s}) Tj")).count(), 1, "{s}");
    }
    let o = PrintOptions {
        blank: true,
        ..Default::default()
    };
    let paper = Paper::letter();
    let (bytes, _) = pdf_from(&db, &Charts::new(), 1, &[0], &[], &paper, None, &o).unwrap();
    assert!(!has(&bytes, "Missing"));
}

/// The lines of a label as printed, each with its top and alignment; the
/// last one, from character `right` on, is aligned right. `calcs`: its
/// layout calculations.
fn printed_label(
    text: &str,
    city: &str,
    right: Option<u32>,
    calcs: Vec<Vec<u8>>,
) -> Vec<(String, f64, String)> {
    use fmstore::styled::{ParaStyle, align, encode_runs};
    let mut db = db(&[("Ada", city, "5")]);
    let mut o = obj(20, 0.0, 0.0, None, Some(text));
    o.bounds.bottom = 100.0;
    o.text_calcs = calcs;
    if let Some(from) = right {
        let own = ParaStyle::new(0, 1.0, align::LEFT);
        let mut last = own;
        last.set_align(align::RIGHT);
        o.text_runs = vec![(2, encode_runs(&[(0, own.0), (from, last.0)]))];
    }
    body_only(&mut db, 100.0, vec![o]);
    let (out, _) = print_records(&db, &[0]);
    let shapes = out.pages[0].groups.iter().flat_map(|g| &g.shapes);
    let lines = shapes.filter_map(|s| match s {
        Shape::Block(b) => {
            let text: String = b.runs.iter().map(|r| r.text.as_str()).collect();
            Some((text, b.bounds.top, format!("{:?}", b.align)))
        }
        _ => None,
    });
    lines.collect()
}

/// Claris, "Placing merge fields on a layout": an empty merge field that is
/// by itself on its line leaves no blank line, such as a label's second
/// address line. The lines below move up and keep their own alignment. A
/// line left blank in the layout stays, and one that holds a space.
#[test]
fn an_empty_merge_field_leaves_no_blank_line() {
    let label = |text: &str, city: &str, right| printed_label(text, city, right, vec![]);
    let (three, two) = ("<<Name>>\r<<City>>\r<<Amount>>", "<<Name>>\r<<Amount>>");
    let full = label(three, "Paris", None);
    let texts: Vec<_> = full.iter().map(|l| l.0.as_str()).collect();
    assert_eq!(texts, ["Ada", "Paris", "5"]);
    for (long, short) in [(None, None), (Some(18), Some(9))] {
        let closed = label(three, "", long);
        assert_eq!(closed, label(two, "", short));
        assert_eq!(closed[1].2, if long.is_some() { "Right" } else { "Left" });
    }
    for blank in ["", " ", " <<City>>"] {
        let text = format!("<<Name>>\r{blank}\r<<Amount>>");
        assert_eq!(label(&text, "", None).last(), full.last(), "{blank:?}");
    }
}

/// LAY-09 §2.1.4: a layout calculation whose formula has several lines
/// shows its value, in a plain text and in a styled one. The line below it
/// keeps its own alignment.
#[test]
fn a_layout_calculation_of_several_lines() {
    let formula = "Let ( [\ra = 1 ] ;\ra )";
    let calc = fmp12::calc::compile(formula, 0, &NoNames).unwrap().tokens;
    let text = format!("Row <<ƒ:{formula}>>\r<<Amount>>");
    let last = text.chars().count() - "<<Amount>>".len();
    for right in [None, Some(last as u32)] {
        let lines = printed_label(&text, "", right, vec![calc.clone()]);
        let texts: Vec<_> = lines.iter().map(|l| l.0.as_str()).collect();
        assert_eq!(texts, ["Row 1", "5"], "{right:?}");
        let want = ["Left", if right.is_some() { "Right" } else { "Left" }];
        assert_eq!([&lines[0].2, &lines[1].2], want, "{right:?}");
    }
}

/// The text blocks of the first page: (text, bounds, colour).
fn blocks(out: &Out) -> Vec<(String, PdfBounds, [f64; 3])> {
    out.pages[0]
        .groups
        .iter()
        .flat_map(|g| &g.shapes)
        .filter_map(|s| match s {
            Shape::Block(b) => Some((
                b.runs.iter().map(|r| r.text.as_str()).collect(),
                b.bounds,
                b.runs.first()?.rgb,
            )),
            _ => None,
        })
        .collect()
}

/// PRN-02 v1.7 §2.1a, F31–F32: the placeholder of a blank record with
/// placeholder text and the value of the current record are drawn in the
/// same block: same box, same clip (the field's text box: its bounds less
/// the padding, cut at the text box's bottom), same baseline (the block's
/// top + the font's ascent); only the colour differs.
#[test]
fn f31_f32_placeholder_placed_and_clipped_as_the_value() {
    let ph = fmp12::calc::compile("\"PHX\"", 0, &NoNames).unwrap().tokens;
    let paper = Paper::letter();
    let shown = |rows: &[(&str, &str, &str)], blank: bool| {
        let mut db = db(rows);
        db.layouts[0].objects.retain(|o| o.id == 4);
        db.layouts[0].objects[0].set_placeholder(Some(ph.clone()));
        let (r, a) = if blank {
            (db.tables[0].new_record(), Appearance::Placeholder)
        } else {
            (0, Appearance::AsFormatted)
        };
        let o = PrintOptions {
            appearance: a,
            ..Default::default()
        };
        let (out, _, _) = drawn(&db, &Charts::new(), 1, &[r], &[], &paper, &o).unwrap();
        let b = blocks(&out);
        assert_eq!(b.len(), 1, "{b:?}");
        b[0].clone()
    };
    let (pt, pb, pc) = shown(&[], true);
    let (vt, vb, vc) = shown(&[("PHX", "Paris", "5")], false);
    assert_eq!((pt.as_str(), vt.as_str()), ("PHX", "PHX"));
    assert_eq!(pb, vb, "F31/F32: same box, clip and baseline");
    assert!(pc.iter().all(|c| (c - 0.8).abs() < 1e-6), "F30 grey {pc:?}");
    assert_ne!(vc, pc);
    let lk = resolve(None, &ObjectStyle::default());
    let [t, r, bo, l] = lk.padding.map(f64::from);
    assert!(
        (pb.right - pb.left - (120.0 - l - r)).abs() < 1e-6,
        "inset across: {pb:?}"
    );
    // The clip ends at the text box's bottom (the field is 18 high), the
    // line placed in the text box as the look aligns it (v1.8 F33–F34:
    // a line box of the font's ascent and descent, rounded up; on a Mac
    // FileMaker's line).
    let ch = 18.0 - t - bo;
    let size = f64::from(lk.font_size.max(4.0));
    let mut out = Out::default();
    let run = out.run(
        lk.family.as_deref(),
        lk.bold,
        lk.italic,
        "PHX",
        size,
        lk.color,
        0,
    );
    let known = out.text_line(&run).map(|l| (l.height(), l.ascent));
    let (a, d) = out.metrics(&(run, Align::Left, size));
    let (high, base) = known.unwrap_or_else(|| fp::line_box(a, d));
    let down = match lk.valign {
        0 => base - a,
        2 => ch - high + base - a,
        _ => (ch - high) / 2.0 + base - a,
    };
    assert!(
        (pb.bottom - pb.top - (ch - down)).abs() < 1e-6,
        "clip at the text box: {pb:?}"
    );
}

/// PRN-02 v1.8 §2.1a, F33–F34: in a 160 × 60 field inset 9 / 7 / 9 / 6,
/// Arial 16 pt, the line box (19 = ascent 15 + descent 4, from the font)
/// is centred in the text box (baseline = field top + 36) or put at its
/// bottom (baseline = field bottom − 10) or its top (baseline = field top +
/// 22, F31). The value and the placeholder go through the same
/// drawing (F31), so this holds for both. On a Mac the line is 18 high:
/// ascent 14, descent 3 and gap 1.
#[test]
fn f33_f34_centre_and_bottom_baselines() {
    let baseline = |valign: u8| {
        let mut out = Out::default();
        out.page(&Paper::letter());
        let lk = look::Look {
            font_size: 16.0,
            family: Some("arial,sans-serif".into()),
            padding: [7.0, 9.0, 6.0, 9.0],
            valign,
            ..Default::default()
        };
        let (y, h) = (100.0, 60.0);
        out.text(&lk, (50.0, y, 160.0, h), "PHX");
        let g = out.pages[0].groups.last().unwrap();
        let b = g
            .shapes
            .iter()
            .find_map(|s| match s {
                Shape::Block(b) => Some(b),
                _ => None,
            })
            .unwrap();
        assert!((b.bounds.left - 59.0).abs() < 1e-6, "left edge field + 9");
        assert!(
            b.bounds.bottom <= y + h - 6.0 + 1e-6,
            "clip: {:?}",
            b.bounds
        );
        let r = &b.runs[0];
        let a = out.fonts[r.font].ascent * r.size;
        (b.bounds.top + a - y, a)
    };
    // Exact with Arial's metrics (15 / 4 once rounded up); another face
    // where Arial is missing is within a point.
    let mac = cfg!(target_os = "macos");
    let (at_top, at_centre) = if mac { (21.0, 35.5) } else { (22.0, 36.0) };
    let (top, a) = baseline(0);
    let whole = if mac { a.round() } else { a.ceil() };
    assert!((top - (7.0 + whole)).abs() < 1e-6, "F31 top: {top}");
    assert!((top - at_top).abs() < 1.0, "F31 top: {top}");
    let (centre, _) = baseline(1);
    assert!((centre - at_centre).abs() < 1.0, "F33 centre: {centre}");
    let (bottom, _) = baseline(2);
    assert!((bottom - 50.0).abs() < 1.0, "F34 bottom: {bottom}");
}

/// Measured in Preview of FileMaker Pro 26.0.1 on a Mac: three lines of
/// 12-point Helvetica Neue (11 + 3 points) in a text box of 98 points, and how
/// tall their field is once it slides up. The last line is at least as high as
/// it is single-spaced; in a field that slides up it is just that high.
#[cfg(target_os = "macos")]
#[test]
fn a_macs_line_spacing() {
    use fmp12::theme::{INNER_BORDER, Length, SELF, Unit, Value, prop};
    for (value, unit, middle, bottom, tall) in [
        (1.0, Unit::Line, 39.0, 67.0, 44.0),
        (1.5, Unit::Line, 28.5, 46.0, 58.0),
        (0.8, Unit::Line, 41.8, 72.6, 39.0),
        (0.5, Unit::Line, 46.0, 81.0, 30.0),
        (10.0, Unit::Pt, 43.0, 75.0, 36.0),
        (20.0, Unit::Pt, 30.0, 49.0, 56.0),
    ] {
        let mut o = slider(1, 4.0, Some(NAME), None);
        o.bounds.bottom = 64.0;
        style(&mut o, SELF, prop::FONT_FAMILY, Value::Enum(0));
        style(
            &mut o,
            SELF,
            prop::LINE_HEIGHT,
            Value::Length(Length { value, unit }),
        );
        let none = Value::Length(Length {
            value: 0.0,
            unit: Unit::Pt,
        });
        for side in 0..4 {
            style(&mut o, INNER_BORDER, prop::PADDING + side, none.clone());
        }
        let mut db = filled("1\r2\r3");
        db.themes[0].fonts = std::sync::Arc::new([(128, "Helvetica Neue".to_string())].into());
        let own = fmp12::theme::ObjectStyle::parse(&o.style_raw);
        for (valign, first) in [(0, 11.0), (1, middle), (2, bottom)] {
            let lk = look::Look {
                valign,
                ..look::resolve(Some(&db.themes[0]), &own)
            };
            let mut out = Out::default();
            out.page(&Paper::letter());
            // (One point stays free on each side.)
            out.text(&lk, (50.0, 99.0, 160.0, 100.0), "1\r2\r3");
            let shapes = out.pages[0].groups.iter().flat_map(|g| &g.shapes);
            let line = shapes.filter_map(|s| match s {
                Shape::Block(b) => Some(b),
                _ => None,
            });
            let b = line
                .min_by(|a, b| a.bounds.top.total_cmp(&b.bounds.top))
                .unwrap();
            let ascent = out.fonts[b.runs[0].font].ascent * 12.0;
            let is = b.bounds.top + ascent - 100.0;
            assert!(
                (is - first).abs() < 1e-3,
                "{value} {unit:?}, {valign}: {is}"
            );
        }
        assert_eq!(height_slid(&mut db, vec![o]), tall, "{value} {unit:?}");
    }
}

/// Two texts of one family, the second in a face of its own: the PDF holds
/// both faces, each by its name.
#[test]
fn a_pdf_holds_the_face_a_font_names() {
    use fmp12::theme::{NORMAL, SELF, Value, prop};
    let find = |bold| fonts::find("sans-serif", bold, false);
    let (Some(regular), Some(bold)) = (find(false), find(true).filter(|f| !f.fake_bold)) else {
        return;
    };
    let face = fonts::postscript_name(&bold).unwrap();
    let theme = fmp12::theme::Theme {
        fonts: std::sync::Arc::new([128, 129].map(|id| (id, regular.family.clone())).into()),
        faces: std::sync::Arc::new([(129, face.clone())].into()),
        ..Default::default()
    };
    let mut out = Out::default();
    out.page(&Paper::letter());
    for id in [0, 1] {
        let mut own = fmp12::theme::ObjectStyle::default();
        let own_props = own.local.entry((SELF, NORMAL)).or_default();
        own_props.insert(prop::FONT_FAMILY, Value::Enum(id));
        let lk = look::resolve(Some(&theme), &own);
        out.text(&lk, (50.0, 99.0, 250.0, 120.0), "Text");
    }
    let shapes = out.pages[0].groups.iter().flat_map(|g| &g.shapes);
    let used: Vec<_> = shapes
        .filter_map(|s| match s {
            Shape::Block(b) => Some(&out.fonts[b.runs[0].font]),
            _ => None,
        })
        .collect();
    assert_eq!(used.len(), 2);
    assert!(used[0].data != used[1].data);
    assert_eq!(used[1].name, face);
}

/// LAY-08 §2.3: a field too low for its lines shows the first of them,
/// centred or aligned at the bottom too, and draws nothing above its box.
#[test]
fn lines_that_do_not_fit_start_at_the_top() {
    for valign in 0..3 {
        let mut out = Out::default();
        out.page(&Paper::letter());
        let lk = look::Look {
            valign,
            ..Default::default()
        };
        let (y, h) = (100.0, 20.0);
        out.text(&lk, (50.0, y, 160.0, h), "one\rtwo\rthree\rfour");
        let shapes = out.pages[0].groups.iter().flat_map(|g| &g.shapes);
        let first = shapes
            .filter_map(|s| match s {
                Shape::Block(b) => Some((b.runs[0].text.as_str(), b.bounds.top)),
                _ => None,
            })
            .next()
            .unwrap();
        let top = y + f64::from(lk.padding[0] + lk.insets()[0]);
        // (The first baseline is in whole points: PRN-02 F16.)
        let drop = first.1 - top;
        assert!(
            first.0 == "one" && (-0.5..2.0).contains(&drop),
            "{valign}: {drop}"
        );
    }
}

/// LAY-09 v1.7 §2.5, P09: a text with 7.1 = 2 wraps between words
/// inside the text box, starting at its top when it does not fit, and
/// the lines past its bottom are not drawn, the one across it is cut there;
/// with 7.1 = 0 it is one line, clipped to the text box. A text with no 7.1
/// (BaseCraft's own) keeps one line per paragraph.
#[test]
fn p09_bit_02_wraps_inside_the_object() {
    // Longer than the spec's text, so that it passes the box's bottom
    // whatever the installed fonts.
    let text = "W2 aaaa bbbb cccc dddd eeee ffff gggg hhhh iiii jjjj kkkk llll mmmm";
    let paper = Paper::letter();
    let rows = |flags: Option<u64>| {
        let mut db = db(&[]);
        let mut o = obj(30, 0.0, 300.0, None, Some(text));
        o.bounds.bottom = 60.0;
        o.bounds.right = 380.0;
        o.text_flags = flags;
        db.layouts[0].objects = vec![o];
        db.layouts[0].parts = vec![part(part::BODY, 0.0, 80.0)];
        let o = PrintOptions::default();
        let (out, _, _) = drawn(&db, &Charts::new(), 1, &[0], &[], &paper, &o).unwrap();
        blocks(&out)
    };
    let [_, r, bo, l] = resolve(None, &ObjectStyle::default())
        .padding
        .map(f64::from);
    let w2 = rows(Some(2));
    assert!(w2.len() >= 3, "P09 wrapped: {w2:?}");
    let joined: String = w2.iter().map(|b| b.0.as_str()).collect();
    assert!(text.starts_with(&joined), "{joined}");
    assert!(
        !joined.contains("mmmm"),
        "P09 lines past the bottom: {w2:?}"
    );
    let first = w2[0].1;
    let bottom = paper.margins[0] + 60.0 - bo;
    for (_, b, _) in &w2 {
        assert_eq!(
            (b.left, b.right, b.bottom),
            (first.left, first.right, bottom)
        );
        assert!(b.top < bottom, "it begins in the box: {b:?}");
    }
    for flags in [Some(0), None] {
        let w0 = rows(flags);
        assert_eq!(w0.len(), 1, "{flags:?}: one line {w0:?}");
        assert_eq!(w0[0].0, text, "{flags:?}");
        let b = w0[0].1;
        assert!(
            (b.right - b.left - (80.0 - r - l)).abs() < 1e-6,
            "{flags:?}: clipped to the text box {b:?}"
        );
    }
}

/// [`lines_printed`] of a text object.
fn text_lines_printed(
    text: &str,
    high: f64,
    border: f64,
    pad: Option<f64>,
) -> Vec<(String, f64, f64, f64)> {
    lines_printed(70, text, high, border, pad)
}

/// A text object (style type 70) or an edit box (61) of the lines `text`,
/// `high` points high, with a border of `border` points and a padding of
/// `pad` (`None`: none given), printed: each line's text, left edge, top and
/// lower edge in the object.
fn lines_printed(
    style_type: u32,
    text: &str,
    high: f64,
    border: f64,
    pad: Option<f64>,
) -> Vec<(String, f64, f64, f64)> {
    use fmp12::theme::{
        INNER_BORDER, Length, NORMAL, Rgba, SELF, Unit, Value, prop, with_local_prop,
        with_object_type,
    };
    let pt = |value| {
        Value::Length(Length {
            value,
            unit: Unit::Pt,
        })
    };
    let mut db = db(&[(text, "", "")]);
    db.themes = vec![roomy()];
    let mut o = match style_type {
        70 => obj(30, 0.0, 10.0, None, Some(text)),
        _ => obj(30, 0.0, 10.0, Some(NAME), None),
    };
    o.bounds.bottom = high;
    o.text_flags = o.text.is_some().then_some(fmstore::layouts::TEXT_WRAP);
    o.style_raw = with_object_type(&[], style_type);
    let mut set = |element, p, v: Value| {
        o.style_raw = with_local_prop(&o.style_raw, element, NORMAL, p, Some(&v));
    };
    for side in 0..4 {
        if border > 0.0 {
            let black = Rgba {
                r: 0.0,
                g: 0.0,
                b: 0.0,
                a: 1.0,
            };
            set(SELF, prop::BORDER_WIDTH + side, pt(border));
            set(SELF, prop::BORDER_STYLE + side, Value::Enum(5));
            set(SELF, prop::BORDER_COLOR + side, Value::Color(black));
        }
        if let Some(pad) = pad {
            set(INNER_BORDER, prop::PADDING + side, pt(pad));
        }
    }
    body_only(&mut db, 100.0, vec![o]);
    let (out, _) = print_records(&db, &[0]);
    let margins = Paper::letter().margins;
    blocks(&out)
        .into_iter()
        .map(|(t, b, _)| {
            let (x, y) = (margins[3] + 10.0, margins[0]);
            (t, b.left - x, b.top - y, b.bottom - y)
        })
        .collect()
}

/// A field's text stands on paper where it does on the screen: inside the
/// padding the Inspector shows, 3 points above, 2 below and 6 at each side
/// where the theme has them, and inside the border or, without one, 1 point. The
/// line across the text box's lower edge is cut there. Measured in Browse
/// mode and in Preview of FileMaker Pro 26.0.1.
#[test]
fn a_fields_text_stands_as_on_the_screen() {
    for (border, pad, left, below) in [
        (0.0, None, 7.0, 3.0),
        (1.0, None, 7.0, 3.0),
        (3.0, None, 9.0, 5.0),
        (0.0, Some(0.0), 1.0, 1.0),
        (2.0, Some(4.0), 6.0, 6.0),
    ] {
        let shown = lines_printed(61, "one\rtwo", 30.0, border, pad);
        let case = format!("border {border}, padding {pad:?}: {shown:?}");
        assert_eq!(shown.len(), 2, "{case}");
        assert!(
            shown.iter().all(|l| (l.1, l.3) == (left, 30.0 - below)),
            "{case}"
        );
        // (Its letters begin a little below the top of the first line, or
        // up to half a point above it.)
        let above = pad.unwrap_or(3.0) + border.max(1.0);
        assert!((above - 0.5..above + 3.0).contains(&shown[0].2), "{case}");
    }
}

/// A text object as high as FileMaker makes it for its lines (2 points and,
/// for 12-point letters, 14 a line on a Mac or 15 on Windows) shows all of
/// them; a lower one cuts the line across its lower edge. Measured in
/// Preview of FileMaker Pro 26.0.1: the text box is the object less the
/// padding, and less the border or, without one, 1 point.
#[test]
fn a_text_shows_its_last_line() {
    let words = ["one", "two", "three", "four", "five"];
    for (n, a_line) in [(2, 14.0), (3, 14.0), (2, 15.0), (5, 15.0)] {
        let high = f64::from(n as u32) * a_line + 2.0;
        let shown = text_lines_printed(&words[..n].join("\r"), high, 0.0, None);
        assert_eq!(shown.len(), n, "{high} points: {shown:?}");
        assert!(
            shown.iter().all(|l| (l.1, l.3) == (1.0, high - 1.0)),
            "{high}: {shown:?}"
        );
    }
    // Two lines in a lower box: its lower edge cuts the second one, which
    // begins a line below the first.
    for (high, border, pad, lines, left, cut) in [
        (LINE + 1.0, 0.0, None, 1, 1.0, LINE),
        (20.0, 0.0, None, 2, 1.0, 19.0),
        (28.0, 0.0, Some(2.0), 2, 3.0, 25.0),
        (36.0, 0.0, Some(8.0), 2, 9.0, 27.0),
        (36.0, 4.0, Some(2.0), 2, 6.0, 30.0),
    ] {
        let shown = text_lines_printed("one\rtwo", high, border, pad);
        let case = format!("{high} points, border {border}, padding {pad:?}: {shown:?}");
        assert_eq!(shown.len(), lines, "{case}");
        assert!(shown.iter().all(|l| (l.1, l.3) == (left, cut)), "{case}");
    }
}

/// APP-11: a styled field value prints with its runs: « Ada » with « da »
/// bold, as the Browse-mode Format menu stores it.
#[test]
fn pdf_styled_field_value() {
    use fmstore::styled::{CharStyle, mask};
    let mut db = db(&PEOPLE);
    let r = db.tables[0]
        .records
        .iter()
        .position(|r| r.values.get(&NAME).map(String::as_str) == Some("Ada"))
        .unwrap();
    let mut s = engine::Styled::plain("Ada");
    s.apply_chars(1..3, CharStyle::plain(12, [0, 0, 0, 255]), |c| {
        c.set_face_attr(mask::BOLD, true);
    });
    db.tables[0].set_styled(r, NAME, Some(s));
    let found = sorted(&db);
    let (bytes, _) = pdf(&db, &Charts::new(), 1, &found, &[], &Paper::letter(), None).unwrap();
    let v = view(&bytes);
    let font_of = |tj: &str| {
        let end = v.find(tj).expect(tj);
        let start = v[..end].rfind("BT\n").unwrap();
        let font = v[start..end].rsplit_once("/").unwrap().1;
        base_font(&bytes, &font[..font.find(' ').unwrap()])
    };
    assert!(font_of("(da) Tj").ends_with("-Bold"));
    assert!(!font_of("(A) Tj").ends_with("-Bold"));
}

const FIVE: [&str; 5] = ["Un", "Deux", "Trois", "Quatre", "Cinq"];
const TWELVE: [&str; 12] = [
    "Janvier",
    "Février",
    "Mars",
    "Avril",
    "Mai",
    "Juin",
    "Juillet",
    "Août",
    "Septembre",
    "Octobre",
    "Novembre",
    "Décembre",
];

/// A set's items as drawn: per row, the texts in order, a cut one ending
/// in `…`, one whose text starts past the edge left out.
fn set_rows(w: f64, h: f64, values: &[&str]) -> Vec<Vec<String>> {
    let tw = |s: &str| f64::from(chart::text_width(s, 16.0, false));
    let widths: Vec<f64> = values.iter().map(|v| tw(v)).collect();
    let it = SetItem::new(16.0, None, None, [0.0; 4]);
    let mut rows: Vec<Vec<String>> = Vec::new();
    for (i, x, y) in set_cells(w, h, &it, &widths) {
        let r = (y / it.pitch) as usize;
        if rows.len() <= r {
            rows.resize(r + 1, Vec::new());
        }
        let start = x + it.text;
        if start >= w {
            rows[r].push("□".into());
        } else if start + widths[i] <= w {
            rows[r].push(values[i].into());
        } else {
            rows[r].push(format!("{}…", &values[i][..1]));
        }
    }
    rows
}

/// LAY-08 v1.2 §2.7, K01–K10: rows = height ÷ 24 pt (16 pt text), at
/// least one; down the columns first; each column as wide as its widest
/// item; cut at the right edge, no wrapping.
#[test]
fn lay08_value_set_vectors() {
    let s = |v: &[&str]| v.iter().map(|x| x.to_string()).collect::<Vec<_>>();
    // K01: `Un  Deux  Trois  Qua` (cut).
    assert_eq!(
        set_rows(253.0, 21.0, &FIVE),
        [s(&["Un", "Deux", "Trois", "Q…"])]
    );
    // K02: all five.
    assert_eq!(set_rows(400.0, 21.0, &FIVE), [s(&FIVE)]);
    // K03: `Un  Deux`, then a cut item (its box at the edge).
    assert_eq!(set_rows(120.0, 21.0, &FIVE), [s(&["Un", "Deux", "□"])]);
    // K04, K09 (radio buttons: the same rule).
    for _ in 0..2 {
        assert_eq!(
            set_rows(253.0, 60.0, &FIVE),
            [s(&["Un", "Trois", "Cinq"]), s(&["Deux", "Quatre"])]
        );
    }
    // K05: one column of five.
    let col: Vec<Vec<String>> = FIVE.iter().map(|v| s(&[v])).collect();
    assert_eq!(set_rows(100.0, 120.0, &FIVE), col);
    // K06: `Janvier  Mars  Mai  J…` / `Février  Avril  Juin  …`.
    assert_eq!(
        set_rows(253.0, 60.0, &TWELVE),
        [
            s(&["Janvier", "Mars", "Mai", "J…"]),
            s(&["Février", "Avril", "Juin", "A…"])
        ]
    );
    // K07: five columns; Novembre and Décembre not drawn (with these
    // widths a sixth column's box starts just inside the edge, no text).
    let mut rows = set_rows(400.0, 60.0, &TWELVE);
    rows.iter_mut().for_each(|r| r.retain(|x| x != "□"));
    assert_eq!(
        rows,
        [
            s(&["Janvier", "Mars", "Mai", "Juillet", "Septembre"]),
            s(&["Février", "Avril", "Juin", "Août", "Octobre"])
        ]
    );
    // K08: one column of eight (the next one's text starts past the edge).
    let rows = set_rows(100.0, 200.0, &TWELVE);
    assert_eq!(rows.len(), 8);
    for (r, m) in rows.iter().zip(TWELVE) {
        assert_eq!(r[0], m);
        assert!(r[1..].iter().all(|x| x == "□"), "{r:?}");
    }
    // K10: radio, 400 × 80: three rows, four columns.
    assert_eq!(
        set_rows(400.0, 80.0, &TWELVE),
        [
            s(&["Janvier", "Avril", "Juillet", "Octobre"]),
            s(&["Février", "Mai", "Août", "Novembre"]),
            s(&["Mars", "Juin", "Septembre", "Décembre"])
        ]
    );
}

/// How many rows a set holds, seen in FileMaker Pro 26.0.1 on a Mac with
/// rows 14 points apart: the last one may lack a point.
#[test]
fn a_sets_last_row_may_lack_a_point() {
    let it = SetItem {
        pitch: 14.0,
        ..SetItem::new(12.0, None, None, [0.0; 4])
    };
    let rows = |h: f64| {
        let cells = set_cells(66.0, h, &it, &[12.0; 6]);
        cells.iter().filter(|c| c.1 == 0.0).count()
    };
    let two = [(26.0, 1), (27.0, 2), (40.0, 2)];
    let more = [(42.0, 3), (54.0, 3), (56.0, 4), (68.0, 4), (70.0, 5)];
    for (h, n) in two.into_iter().chain(more) {
        assert_eq!(rows(h), n, "{h} points high");
    }
}

/// Where a set's items stand in FileMaker Pro 26.0.1 on a Mac, in six sizes:
/// the boxes are as large as the text, and a column begins 3⅓ times the
/// text's size after the one before it, plus that one's widest text.
#[test]
fn a_sets_columns_grow_with_the_text() {
    let set = |size: f64, left: f32, border: f32| {
        let line = fp::Line {
            ascent: size,
            ..Default::default()
        };
        let place = (left, (size * 4.0 / 3.0) as f32);
        SetItem::new(size, Some(line), Some(place), [border; 4])
    };
    let seen = [(9.0, 30.0), (12.0, 40.0), (14.0, 46.7)];
    let more = [(16.0, 53.3), (18.0, 60.0), (24.0, 80.0)];
    for (size, step) in seen.into_iter().chain(more) {
        let it = set(size, 0.0, 1.0);
        assert_eq!(it.drawn(size), (0.0, size));
        let left: Vec<f64> = set_cells(900.0, size, &it, &[50.0, 20.0, 70.0])
            .iter()
            .map(|c| c.1)
            .collect();
        for (x, y) in left.iter().zip([0.0, 50.0 + step, 70.0 + 2.0 * step]) {
            assert!((x - y).abs() < 0.1, "{size} pt: {left:?}");
        }
    }
    // The theme moves the set as a whole; without a border a point is free.
    let first = |left, border| {
        let c = set_cells(900.0, 28.0, &set(12.0, left, border), &[5.0; 3]);
        [(c[0].1, c[0].2), (c[1].1, c[1].2), (c[2].1.round(), c[2].2)]
    };
    assert_eq!(first(0.0, 1.0), [(0.0, 0.0), (0.0, 12.0), (45.0, 0.0)]);
    assert_eq!(first(6.0, 1.0), [(6.0, 0.0), (6.0, 12.0), (51.0, 0.0)]);
    assert_eq!(first(6.0, 0.0), [(7.0, 1.0), (7.0, 13.0), (52.0, 1.0)]);
    // A column whose box doesn't fit is left out.
    let columns = |w| set_cells(w, 12.0, &set(12.0, 0.0, 1.0), &[5.0; 3]).len();
    assert_eq!([columns(102.0), columns(101.0)], [3, 2]);
}

/// On paper a set's rows are as far apart as the lines of a text in the same
/// style (FileMaker Pro 26.0.1 on a Mac), so three values fit below each
/// other where three lines do. Elsewhere LAY-08 v1.2 §2.7 holds.
#[test]
fn a_printed_sets_rows_are_lines_apart() {
    let lk = look::Look {
        font_size: 12.0,
        family: Some("arial,sans-serif".into()),
        padding: [0.0; 4],
        valign: 0,
        item: Some((6.0, 16.0)),
        ..Default::default()
    };
    // Each text's left edge, and how far it is below the first one.
    let places = |out: &Out| -> Vec<(f64, f64)> {
        let b = blocks(out);
        let place = |x: &(String, PdfBounds, [f64; 3])| (x.1.left, x.1.top - b[0].1.top);
        b.iter().map(place).collect()
    };
    let mut text = Out::default();
    text.page(&Paper::letter());
    text.text(&lk, (0.0, 100.0, 160.0, 80.0), "one\rtwo\rthree");
    let (apart, start) = if cfg!(target_os = "macos") {
        (places(&text)[1].1, 23.0)
    } else {
        (18.0, 22.0)
    };
    let mut set = Out::default();
    set.page(&Paper::letter());
    let items = ["one", "two", "three"].map(|v| (v.to_string(), v == "two"));
    paint_set(
        &mut set,
        &lk,
        (0.0, 100.0, 160.0, 3.0 * apart),
        false,
        &items,
    );
    let below = |n: f64| (start, n * apart);
    assert_eq!(places(&set), [below(0.0), below(1.0), below(2.0)]);
}

/// LAY-08 v1.2 §2.7 in print: a checkbox set prints its value list's
/// items, cut at its right edge (K01: `Qua`), not the field's text.
#[test]
fn pdf_checkbox_set_items() {
    let mut db = db(&PEOPLE);
    db.value_lists.push(fmp12::valuelists::ValueList {
        id: 1,
        name: "v5".into(),
        source: fmp12::valuelists::Source::Custom(FIVE.join("\r")),
        raw: Vec::new(),
    });
    let l = &mut db.layouts[0];
    let o = l.objects.iter_mut().find(|o| o.id == 4).unwrap();
    o.display = 3;
    o.value_list = Some(1);
    o.bounds.right = o.bounds.left + 253.0;
    o.bounds.bottom = o.bounds.top + 19.0;
    o.style_raw = Vec::new();
    let found = sorted(&db);
    let (bytes, _) = pdf(
        &db,
        &Charts::new(),
        1,
        &found,
        &[(CITY, Order::Ascending).into()],
        &Paper::letter(),
        None,
    )
    .unwrap();
    for t in ["(Un) Tj", "(Deux) Tj", "(Trois) Tj"] {
        assert!(has(&bytes, t), "{t}");
    }
    assert!(!has(&bytes, "(Ada) Tj") && !has(&bytes, "(Cinq) Tj"));
}

/// SCH-06 §2.3 in print: the items of a list of related values only are the
/// printed record's.
#[test]
fn pdf_checkbox_set_of_related_values() {
    let mut db = db(&PEOPLE);
    let to = db.layouts[0].table_occurrence as u32 & 0xFFF;
    let o = db.layouts[0].objects.iter_mut().find(|o| o.id == 4);
    let o = o.unwrap();
    (o.display, o.value_list) = (3, Some(1));
    let field = o.field.unwrap().1 as u32;
    db.value_lists.push(fmp12::valuelists::ValueList {
        id: 1,
        name: "own".into(),
        source: fmp12::valuelists::Source::Field {
            to,
            field,
            second: None,
            second_only: false,
            sort_by_second: false,
            related_from: Some(to),
            resort: None,
        },
        raw: Vec::new(),
    });
    let found = sorted(&db);
    let sort = [(CITY, Order::Ascending).into()];
    let paper = Paper::letter();
    let (bytes, _) = pdf(&db, &Charts::new(), 1, &found, &sort, &paper, None).unwrap();
    assert!(has(&bytes, "(Ada) Tj"));
}

/// SCH-06 §2.3.1 in print, as FileMaker Pro 26 does: a pop-up menu, a
/// checkbox set and a radio button set print what their value list shows,
/// its second field alone or after the value. A drop-down list prints the
/// value itself.
#[test]
fn pdf_lists_print_what_they_show() {
    let mut db = db(&PEOPLE);
    let to = db.layouts[0].table_occurrence as u32 & 0xFFF;
    // Di's record alone: a name is stored, the list has its city.
    db.layouts[0].parts = vec![part(part::BODY, 60.0, 120.0)];
    db.layouts[0].objects.retain(|o| o.id == 4);
    let o = &mut db.layouts[0].objects[0];
    (o.bounds.bottom, o.value_list) = (o.bounds.top + 110.0, Some(1));
    for (display, second_only, shown, others) in [
        (1, true, "Di", vec![]),
        (1, false, "Di", vec![]),
        (2, true, "Oslo", vec![]),
        (2, false, "Di Oslo", vec![]),
        (3, true, "Oslo", vec!["Paris", "Rome"]),
        (3, false, "Di Oslo", vec!["Bob Paris", "Ada Rome"]),
        (4, true, "Oslo", vec!["Paris", "Rome"]),
        (4, false, "Di Oslo", vec!["Bob Paris", "Ada Rome"]),
    ] {
        db.value_lists = vec![fmp12::valuelists::ValueList {
            id: 1,
            name: "cities".into(),
            source: fmp12::valuelists::Source::Field {
                to,
                field: NAME,
                second: Some((to, CITY)),
                second_only,
                sort_by_second: false,
                related_from: None,
                resort: None,
            },
            raw: Vec::new(),
        }];
        db.layouts[0].objects[0].display = display;
        let paper = Paper::letter();
        let (bytes, _) = pdf(&db, &Charts::new(), 1, &[3], &[], &paper, None).unwrap();
        let case = format!("display {display}, second only: {second_only}");
        for text in ["Di", "Oslo", "Di Oslo"] {
            let there = has(&bytes, &format!("({text}) Tj"));
            assert_eq!(there, text == shown, "{case}: {text}");
        }
        for text in others {
            assert!(has(&bytes, &format!("({text}) Tj")), "{case}: {text}");
        }
    }
}

/// An account of a copy of [Read-Only Access] changed by `change`.
fn access(change: impl FnOnce(&mut fmp12::security::PrivilegeSet)) -> engine::Access {
    use fmp12::security::{Account, Security};
    let blank = include_bytes!("../../fmp12/assets/blank.fmp12").to_vec();
    let mut sec = Security::load(&fmp12::File::from_bytes(blank).unwrap()).unwrap();
    let mut set = sec.sets[2].clone();
    change(&mut set);
    let id = sec.add_set(set);
    sec.add_account(Account::new("v", "test123", id));
    engine::Access {
        session: Some(sec.login("v", "test123").unwrap()),
        ..Default::default()
    }
}

/// SEC-02 §2.5: a PDF holds no value the account cannot see, in a field
/// object nor in a merge field: `<No Access>`, as Browse mode.
#[test]
fn pdf_leaves_unseen_values_out() {
    use fmp12::security::{NO_ACCESS, TableAccess};
    let mut db = db(&PEOPLE);
    db.access = access(|s| {
        let mut t = TableAccess {
            access: fmp12::security::RecordAccess::ALL,
            ..Default::default()
        };
        t.fields.insert(NAME, NO_ACCESS);
        t.fields.insert(CITY, NO_ACCESS);
        s.tables.insert(T, t);
    });
    let sort = [(CITY, Order::Ascending).into()];
    let found = sorted(&db);
    let (bytes, _) = pdf(
        &db,
        &Charts::new(),
        1,
        &found,
        &sort,
        &Paper::letter(),
        None,
    )
    .unwrap();
    for (s, there) in [
        ("(Ada) Tj", false),
        ("Rome", false),
        ("(<No Access>) Tj", true),
        ("(City: <No Access>) Tj", true),
        ("(30) Tj", true),
    ] {
        assert_eq!(has(&bytes, s), there, "{s}");
    }
    // In the program's language.
    let french = PrintOptions {
        tr: |s| if s == "<No Access>" { "<Non>" } else { s },
        ..Default::default()
    };
    let paper = Paper::letter();
    let made = pdf_from(&db, &Charts::new(), 1, &found, &sort, &paper, None, &french);
    let (bytes, _) = made.unwrap();
    assert!(has(&bytes, "(<Non>) Tj") && has(&bytes, "(City: <Non>) Tj"));
}

/// A style's drawn values reach the PDF: a bottom border alone, dashed;
/// capitals and underline; an outer shadow as a picture;
/// a portal's rows, the second in the alternate fill.
#[test]
fn style_effects_in_pdf() {
    use fmp12::layouts::setup;
    use fmp12::theme::{
        self as th, Length, NORMAL, ROW, ROW_ALT, Rgba, SELF, TEXT, Unit, Value, prop,
    };
    let pt = |value| Length {
        value,
        unit: Unit::Pt,
    };
    let black = Rgba {
        r: 0.0,
        g: 0.0,
        b: 0.0,
        a: 1.0,
    };
    let red = Rgba { r: 1.0, ..black };
    let set = |s: &[u8], e, id, v: Value| th::with_local_prop(s, e, NORMAL, id, Some(&v));
    let mut db = db(&PEOPLE[..1]);
    db.layouts[0].options = setup::USUAL & !setup::DELINEATE;
    let r = db.tables[0].id;
    let mut theme = th::Theme::default();
    theme.number = db.layouts[0].theme;
    db.themes = vec![theme];
    let o = &mut db.layouts[0].objects;
    let mut s = set(&[], SELF, prop::BORDER_WIDTH + 2, Value::Length(pt(2.0)));
    s = set(&s, SELF, prop::BORDER_STYLE + 2, Value::Enum(look::DASHED));
    s = set(&s, SELF, prop::BORDER_COLOR + 2, Value::Color(red));
    s = set(&s, TEXT, prop::TEXT_TRANSFORM, Value::Enum(3));
    s = set(&s, TEXT, prop::UNDERLINE, Value::Enum(1));
    o[3].style_raw = s;
    let shadow = Value::Shadow {
        inset: false,
        color: black,
        x: pt(3.0),
        y: pt(3.0),
        blur: pt(2.0),
        spread: pt(0.0),
    };
    o[0].style_raw = set(&[], SELF, prop::BOX_SHADOW, shadow);
    let mut portal = obj(20, 61.0, 340.0, None, None);
    portal.kind = 9;
    portal.portal = Some((0x104000 | u64::from(r), 2, 1));
    let s = set(&[], ROW, prop::BACKGROUND_COLOR, Value::Color(black));
    let s = set(&s, ROW_ALT, prop::BACKGROUND_COLOR, Value::Color(red));
    portal.style_raw = set(&s, SELF, 610, Value::Enum(1));
    o.push(portal);
    let (out, _, _) = drawn(
        &db,
        &Charts::new(),
        1,
        &[0],
        &[],
        &Paper::letter(),
        &PrintOptions::default(),
    )
    .unwrap();
    let shapes: Vec<&Shape> = out.pages[0].groups.iter().flat_map(|g| &g.shapes).collect();
    let strokes: Vec<_> = shapes
        .iter()
        .filter_map(|s| match s {
            Shape::Path {
                bounds,
                geometry: Geometry::Line,
                stroke: Some(k),
                dash,
                ..
            } => Some((bounds.bottom - bounds.top, k.width, k.rgb, *dash)),
            _ => None,
        })
        .collect();
    assert_eq!(strokes, [(0.0, 2.0, [1.0, 0.0, 0.0], Dash::Dashed)]);
    assert!(blocks(&out).iter().any(|b| b.0 == "ADA"));
    let underlined = shapes.iter().any(
        |s| matches!(s, Shape::Block(b) if b.runs.iter().any(|r| r.face & fp::FACE_UNDERLINE != 0)),
    );
    assert!(underlined);
    let pictures = shapes
        .iter()
        .filter(|s| matches!(s, Shape::Image { .. }))
        .count();
    assert_eq!(pictures, 1);
    let fills: Vec<_> = shapes
        .iter()
        .filter_map(|s| match s {
            Shape::Path {
                bounds,
                fill: Some(c),
                ..
            } if bounds.right - bounds.left == 120.0 => Some((bounds.bottom - bounds.top, *c)),
            _ => None,
        })
        .collect();
    assert_eq!(fills, [(9.0, [0.0; 3]), (9.0, [1.0, 0.0, 0.0])]);
}

/// A portal from its second record in Claris's Apex Blue look: the first
/// row shown is the alternate one, black at 2 %, blended and not opaque.
#[test]
fn translucent_alternate_row_in_pdf() {
    use fmp12::theme::{self as th, NORMAL, ROW, ROW_ALT, Rgba, SELF, Value, prop};
    let set = |s: &[u8], e, id, v: Value| th::with_local_prop(s, e, NORMAL, id, Some(&v));
    let mut db = db(&PEOPLE[..1]);
    let r = db.tables[0].id;
    let mut theme = th::Theme::default();
    theme.number = db.layouts[0].theme;
    db.themes = vec![theme];
    let color = |r, a| {
        Value::Color(Rgba {
            r,
            g: 0.0,
            b: 0.0,
            a,
        })
    };
    let mut portal = obj(20, 61.0, 340.0, None, None);
    portal.kind = 9;
    portal.portal = Some((0x104000 | u64::from(r), 2, 2));
    let s = set(&[], ROW, prop::BACKGROUND_COLOR, color(1.0, 1.0));
    let s = set(&s, ROW_ALT, prop::BACKGROUND_COLOR, color(0.0, 0.02));
    portal.style_raw = set(&s, SELF, 610, Value::Enum(1));
    db.layouts[0].objects.push(portal);
    let (paper, o) = (Paper::letter(), PrintOptions::default());
    let (out, _, _) = drawn(&db, &Charts::new(), 1, &[0], &[], &paper, &o).unwrap();
    let rows: Vec<(bool, f64)> = (out.pages[0].groups.iter().flat_map(|g| &g.shapes))
        .filter(|s| (s.bounds().right - s.bounds().left - 120.0).abs() < 1e-6)
        .filter(|s| format!("{s:?}").contains("fill: Some"))
        .map(|s| (format!("{s:?}").starts_with("Faded"), s.bounds().top))
        .collect();
    assert_eq!(rows.iter().map(|r| r.0).collect::<Vec<_>>(), [true, false]);
    assert!(rows[0].1 < rows[1].1);
    let (bytes, _) = pdf_from(&db, &Charts::new(), 1, &[0], &[], &paper, None, &o).unwrap();

    assert!(has(&bytes, "/ExtGState << /GS1 << /ca 0.02 /CA 0.02 >> >>"));
}

/// PRN-01 §2.9: a portal prints its rows as in Browse mode, by its sort
/// and no further than its rows, without what hides when printing.
#[test]
fn portal_prints_sorted_rows() {
    let mut db = db(&PEOPLE);
    let l = &mut db.layouts[0];
    l.parts = vec![part(part::BODY, 0.0, 100.0)];
    let mut portal = obj(1, 10.0, 0.0, None, None);
    portal.kind = 9;
    portal.bounds.bottom = 50.0;
    portal.portal = Some((T as u64, 2, 1));
    let descending = fmp12::scripts::SortOrder::Descending;
    portal.portal_sort = vec![fmp12::graph::SortKey::new(T, NAME, descending)];
    let mut name = obj(2, 0.0, 0.0, Some(NAME), None);
    name.parent = Some(1);
    let mut unprinted = obj(3, 0.0, 130.0, None, Some("Delete"));
    unprinted.parent = Some(1);
    unprinted.options = fmstore::layouts::OBJ_HIDE_WHEN_PRINTING;
    let mut merged = obj(4, 0.0, 260.0, None, Some("of <<City>>"));
    merged.parent = Some(1);
    l.objects = vec![portal, name, unprinted, merged];
    // Inside a border: equal rows in what it leaves.
    let l = &db.layouts[0];
    let cells = portal_cells(&db, l, &l.objects[0], [4.0, 1.0, 6.0, 3.0], 0, &[0, 1]);
    let names = cells.iter().filter(|c| c.object == 1);
    let at: Vec<_> = names.map(|c| (c.rect.0, c.rect.1)).collect();
    let row = (l.objects[0].bounds.bottom - l.objects[0].bounds.top - 10.0) / 2.0;
    let own = &l.objects[1].bounds;
    let (x, y) = (3.0 + own.left, 4.0 + own.top);
    assert_eq!(at, [(x, y), (x, y + row)]);
    let found: Vec<usize> = (0..5).collect();
    let paper = Paper::letter();
    let (bytes, _) = pdf(&db, &Charts::new(), 1, &found, &[], &paper, None).unwrap();
    assert!(has(&bytes, "(Ed) Tj") && has(&bytes, "(Di) Tj"));
    assert!(!has(&bytes, "(Ada) Tj") && !has(&bytes, "(Cy) Tj"));
    assert!(!has(&bytes, "(Delete) Tj"));
    // A row's merge fields: that record's values.
    assert!(has(&bytes, "(of Rome) Tj") && has(&bytes, "(of Oslo) Tj"));
}

/// A portal's rows print what their groups hold, at its place in the row,
/// but not a group that hides when printing, nor a popover's objects.
#[test]
fn portal_rows_print_their_groups() {
    let mut db = db(&PEOPLE);
    let mut portal = obj(1, 10.0, 50.0, None, None);
    (portal.kind, portal.bounds.bottom) = (9, 50.0);
    portal.portal = Some((T as u64, 2, 1));
    let held = |mut o: LayoutObject, by| {
        o.parent = Some(by);
        o
    };
    let group = |id, top, left, by| {
        let mut g = held(obj(id, top, left, None, None), by);
        g.kind = fmstore::layouts::OBJ_GROUP;
        g
    };
    let mut popover = held(obj(7, 0.0, 0.0, None, None), 1);
    popover.kind = fmp12::layouts::kind::POPOVER;
    let objects = vec![
        portal,
        group(2, 1.0, 5.0, 1),
        held(obj(3, 2.0, 10.0, Some(NAME), None), 2),
        group(4, 0.0, 130.0, 2),
        held(obj(5, 3.0, 20.0, None, Some("of <<City>>")), 4),
        popover,
        held(obj(8, 0.0, 0.0, None, Some("aside")), 7),
    ];
    body_only(&mut db, 100.0, objects);
    let l = &db.layouts[0];
    let cells = portal_cells(&db, l, &l.objects[0], [0.0; 4], 0, &[0, 1]);
    let places = |id: u64| {
        let of = |c: &&PortalCell| l.objects[c.object].id == id;
        (cells.iter().filter(of).map(|c| (c.rect.0, c.rect.1))).collect::<Vec<_>>()
    };
    // Rows of 20 points.
    assert_eq!(places(3), [(15.0, 3.0), (15.0, 23.0)]);
    assert_eq!(places(5), [(155.0, 4.0), (155.0, 24.0)]);
    assert!(places(8).is_empty(), "a popover's text");
    let shown = |db: &Database| {
        let texts = blocks(&print_records(db, &[0]).0).into_iter();
        texts.map(|b| b.0).collect::<Vec<_>>()
    };
    let all = shown(&db);
    assert!(all.contains(&"Ada".into()) && all.contains(&"of Rome".into()));
    // The inner group, by its option; then the outer, by its calculation.
    db.layouts[0].objects[3].options = HIDE_WHEN_PRINTING;
    assert_eq!(shown(&db), ["Ada"]);
    let hide = fmp12::calc::compile("1", 0, &NoNames).unwrap().tokens;
    db.layouts[0].objects[1].hide = Some(hide);
    assert!(shown(&db).is_empty());
}

/// An object style's faces other than bold and italic, and its line
/// spacing, are printed.
#[test]
fn object_faces_and_line_spacing() {
    use fmp12::layouts::face;
    let blocks = |lk: &Look| {
        let mut out = Out::default();
        out.page(&Paper::letter());
        out.text(lk, (0.0, 0.0, 200.0, 100.0), "ab\rcd");
        let shapes = out.pages.remove(0).groups.remove(0).shapes;
        let blocks = shapes.into_iter().filter_map(|s| match s {
            Shape::Block(b) => Some((b.bounds.top, b.runs[0].text.clone(), b.runs[0].face)),
            _ => None,
        });
        blocks.collect::<Vec<_>>()
    };
    let plain = blocks(&Look::default());
    let lk = Look {
        faces: face::UNDERLINE | face::UPPERCASE,
        spacing: 2.0,
        ..Default::default()
    };
    let b = blocks(&lk);
    assert_eq!((b[0].1.as_str(), b[1].1.as_str()), ("AB", "CD"));
    assert_eq!(b[0].2, fp::FACE_UNDERLINE);
    let pitch = |b: &[(f64, String, u16)]| b[1].0 - b[0].0;
    assert!((pitch(&b) - 2.0 * pitch(&plain)).abs() < 1e-6);
}

/// LAY-04 v1.7 §2.12: a superscript object (property 506 = 2) with one word
/// in lower case and highlighted: the word keeps the object's style. A line
/// height in points is that whatever the size.
#[test]
fn runs_over_an_objects_faces() {
    use fmp12::layouts::face;
    use fmp12::theme::{Length, Props, Unit, Value, prop};
    use fmstore::styled::{CharStyle, attr, encode_runs};
    let mut own = Props::new();
    own.insert(prop::GLYPH_VARIANT, Value::Enum(2));
    let (value, unit) = (30.0, Unit::Pt);
    own.insert(prop::LINE_HEIGHT, Value::Length(Length { value, unit }));
    let lk = Look {
        faces: look::text_faces(&own, &Props::new()),
        spacing: look::line_spacing(&own, &Props::new(), 20.0, fp::LEADING),
        pitch: look::line_pitch(&own, &Props::new()),
        font_size: 20.0,
        ..Default::default()
    };
    assert_eq!(lk.faces, face::SUPERSCRIPT);
    let mut run = CharStyle::plain(20, [0, 0, 0, 255]);
    let plain = run;
    run.set_attr(attr::LOWER, true);
    run.set_attr(attr::HIGHLIGHT, true);
    let o = LayoutObject {
        text: Some("Alpha Beta\rGamma".into()),
        text_runs: vec![(1, encode_runs(&[(0, run.0), (5, plain.0)]))],
        ..Default::default()
    };
    let mut out = Out::default();
    out.page(&Paper::letter());
    let rect = (0.0, 0.0, 300.0, 100.0);
    paint_styled(&mut out, &lk, rect, &o, str::to_string);
    let shapes = out.pages.remove(0).groups.remove(0).shapes;
    let blocks = shapes.into_iter().filter_map(|s| match s {
        Shape::Block(b) => Some(b),
        _ => None,
    });
    let blocks: Vec<_> = blocks.collect();
    let runs = blocks.iter().flat_map(|b| &b.runs);
    let runs: Vec<_> = runs.map(|r| (r.text.as_str(), r.face)).collect();
    let up = fp::FACE_SUPERSCRIPT;
    let want = [
        ("alpha", up | fp::FACE_HIGHLIGHT),
        (" Beta", up),
        ("Gamma", up),
    ];
    assert_eq!(runs, want);
    assert!((blocks[1].bounds.top - blocks[0].bounds.top - 30.0).abs() < 1e-3);
}

/// LAY-04 v1.8 §2.12.1: lowercase, subscript and a highlight of another
/// colour set on the object are printed; one of the cases, `.self`'s, when
/// `.text` sets another; a run's own highlight is yellow.
#[test]
fn an_objects_case_script_and_highlight() {
    use fmp12::layouts::face;
    use fmp12::theme::{NORMAL, Props, Rgba, SELF, Value, prop};
    use fmstore::styled::{CharStyle, attr, encode_runs};
    let (mut own, mut text) = (Props::new(), Props::new());
    own.insert(prop::TEXT_TRANSFORM, Value::Enum(4));
    text.insert(prop::TEXT_TRANSFORM, Value::Enum(3));
    text.insert(prop::GLYPH_VARIANT, Value::Enum(3));
    let green = Rgba {
        r: 0.0,
        g: 1.0,
        b: 0.0,
        a: 1.0,
    };
    own.insert(prop::HIGHLIGHT_COLOR, Value::Color(green));
    let sub = face::SUBSCRIPT | face::HIGHLIGHT;
    assert_eq!(look::text_faces(&own, &text), face::LOWERCASE | sub);
    own.insert(prop::TEXT_TRANSFORM, Value::Enum(2));
    let title = face::UPPERCASE | face::LOWERCASE;
    assert_eq!(look::text_faces(&own, &text), title | sub);
    let mut style = fmp12::theme::ObjectStyle::default();
    style.local.insert((SELF, NORMAL), own);
    let lk = look::resolve(Some(&fmp12::theme::Theme::default()), &style);
    let mut run = CharStyle::plain(20, [0, 0, 0, 255]);
    let plain = run;
    run.set_attr(attr::HIGHLIGHT, true);
    let o = LayoutObject {
        text: Some("alpha BETA".into()),
        text_runs: vec![(1, encode_runs(&[(0, plain.0), (5, run.0)]))],
        ..Default::default()
    };
    let mut out = Out::default();
    out.page(&Paper::letter());
    paint_styled(&mut out, &lk, (0.0, 0.0, 300.0, 100.0), &o, str::to_string);
    let shapes = out.pages.remove(0).groups.remove(0).shapes;
    let blocks = shapes.into_iter().filter_map(|s| match s {
        Shape::Block(b) => Some(b.runs),
        _ => None,
    });
    let runs: Vec<_> = blocks.flatten().collect();
    let got: Vec<_> = (runs.iter())
        .map(|r| (r.text.as_str(), r.face, r.highlight))
        .collect();
    let hl = fp::FACE_HIGHLIGHT;
    let want = [
        ("Alpha", hl, [0.0, 1.0, 0.0]),
        (" Beta", hl, [1.0, 1.0, 0.0]),
    ];
    assert_eq!(got, want);
}

/// Characters the text's font lacks print in an installed font that has
/// them, on the same baseline, and are measured in it; one no font has
/// keeps the text's own. Skipped where the fonts are not installed.
#[test]
fn characters_the_font_lacks() {
    let has_arial = std::path::Path::new("C:/Windows/Fonts/arial.ttf").exists();
    let (kana, star) = ('\u{3042}', '\u{2605}');
    let there = |c| fonts::covering(c, false, false).is_some();
    if !has_arial || !there(kana) || !there(star) {
        return;
    }
    let lk = Look {
        family: Some("arial".into()),
        valign: 0,
        ..Default::default()
    };
    let mut out = Out::default();
    out.page(&Paper::letter());
    // é, Greek and Cyrillic are Arial's; U+0378 is no character.
    let text = format!("a\u{e9}\u{3b1}\u{436}{kana}{star}\u{378}b");
    out.text(&lk, (0.0, 0.0, 400.0, 40.0), &format!("ab\r{text}"));
    let blocks: Vec<_> = (out.pages[0].groups[0].shapes.iter())
        .filter_map(|s| match s {
            Shape::Block(b) => Some(b.clone()),
            _ => None,
        })
        .collect();
    let runs = &blocks[1].runs;
    assert_eq!(
        runs.iter().map(|r| r.text.as_str()).collect::<String>(),
        text
    );
    assert_eq!(runs[0].text, "a\u{e9}\u{3b1}\u{436}");
    assert_eq!(runs.last().unwrap().text, "\u{378}b");
    let tt = |r: &Run| fp::TrueType::parse(&out.fonts[r.font].data).unwrap();
    for r in &runs[..runs.len() - 1] {
        assert!(r.text.chars().all(|c| tt(r).glyph(c) != 0), "{}", r.text);
    }
    let base = |b: &fp::TextBlock| {
        let up = |r: &Run| out.fonts[r.font].ascent * r.size;
        b.bounds.top + b.runs.iter().map(up).fold(0.0, f64::max)
    };
    let pitch = base(&blocks[1]) - base(&blocks[0]);
    assert!((pitch - fp::LEADING * 12.0).abs() < 1e-6, "{pitch}");
}

/// Record `r`'s container field `PHOTO` of a table that has one, holding `c`.
const PHOTO: u32 = 9;
fn hold(db: &mut Database, r: usize, c: calc::value::Container) {
    if db.tables[0].field(PHOTO).is_none() {
        db.tables[0].fields.push(field(PHOTO, "Photo", 1, 6));
        assert_eq!(
            db.tables[0].field(PHOTO).unwrap().data_type,
            fmp12::schema::DataType::Container
        );
    }
    let text = db.store_value(T, PHOTO, &calc::Value::Container(c));
    db.tables[0].records[r].values.insert(PHOTO, text);
}

/// A PNG file of `w` × `h` pixels, 8 or 16 bits per component.
fn png(w: u32, h: u32, deep: bool) -> Vec<u8> {
    let mut out = std::io::Cursor::new(Vec::new());
    let kind = image::ImageFormat::Png;
    if deep {
        image::DynamicImage::new_rgb16(w, h).write_to(&mut out, kind)
    } else {
        image::DynamicImage::new_rgb8(w, h).write_to(&mut out, kind)
    }
    .unwrap();
    out.into_inner()
}

fn file(name: &str, data: Vec<u8>) -> calc::value::Container {
    calc::value::Container {
        name: name.into(),
        data,
        ..Default::default()
    }
}

/// The body alone, `h` high, with `objects`.
fn body_only(db: &mut Database, h: f64, objects: Vec<LayoutObject>) {
    let l = &mut db.layouts[0];
    l.parts = vec![part(part::BODY, 0.0, h)];
    l.objects = objects;
}

fn print_records(db: &Database, found: &[usize]) -> (Out, String) {
    let (paper, o) = (Paper::letter(), PrintOptions::default());
    let (out, _, _) = drawn(db, &Charts::new(), 1, found, &[], &paper, &o).unwrap();
    let (bytes, _) = pdf(db, &Charts::new(), 1, found, &[], &paper, None).unwrap();
    (out, view(&bytes))
}

/// A field in a leading grand summary prints the found set's first record,
/// in a trailing one its last.
#[test]
fn grand_summaries_show_the_first_and_last_record() {
    let mut db = db(&[
        ("Ada", "", "1"),
        ("Ben", "", "2"),
        ("Cora", "", "3"),
        ("Dan", "", "4"),
    ]);
    let l = &mut db.layouts[0];
    l.parts = vec![
        part(part::LEADING_GRAND_SUMMARY, 0.0, 20.0),
        part(part::BODY, 20.0, 20.0),
        part(part::TRAILING_GRAND_SUMMARY, 40.0, 20.0),
    ];
    l.objects = vec![
        obj(1, 1.0, 0.0, Some(NAME), None),
        obj(2, 21.0, 0.0, Some(AMOUNT), None),
        obj(3, 41.0, 130.0, Some(TOTAL), None),
        obj(4, 41.0, 0.0, Some(NAME), None),
    ];
    // (Dan, the table's last record, isn't found.)
    let texts = |found: &[usize]| {
        let (out, _) = print_records(&db, found);
        blocks(&out).into_iter().map(|b| b.0).collect::<Vec<_>>()
    };
    assert_eq!(texts(&[1, 0, 2]), ["Ben", "2", "1", "3", "Cora", "6"]);
    // One record is both.
    assert_eq!(texts(&[3]), ["Dan", "4", "Dan", "4"]);
}

/// The label of a button and of a popover button wraps: between words, and
/// inside a word wider than the button.
#[test]
fn button_labels_wrap() {
    use fmp12::layouts::kind::{BUTTON, POPOVER_BUTTON};
    for kind in [BUTTON, POPOVER_BUTTON] {
        let mut db = db(&PEOPLE[..1]);
        let text = "Show members Donaudampfschifffahrt";
        let mut o = obj(1, 0.0, 0.0, None, Some(text));
        o.kind = kind;
        (o.bounds.right, o.bounds.bottom) = (80.0, 100.0);
        body_only(&mut db, 120.0, vec![o]);
        let b = blocks(&print_records(&db, &[0]).0);
        let lines: Vec<_> = b.iter().map(|b| b.0.trim()).collect();
        assert_eq!(lines[..2], ["Show", "members"], "kind {kind}");
        assert!(lines.len() > 3, "kind {kind}: {lines:?}");
        assert_eq!(lines.concat(), text.replace(' ', ""), "nothing lost");
    }
}

/// PRN-02 §2.8.5: a field's value wraps to its text box, a word longer than
/// the line between letters; the lines past the box are written too, under
/// the field's clip.
#[test]
fn field_values_wrap() {
    let text = "one two three four five six seven eight nine ten Donaudampfschifffahrt end";
    let mut db = db(&[(text, "", "")]);
    let mut o = obj(1, 0.0, 0.0, Some(NAME), None);
    (o.bounds.right, o.bounds.bottom) = (60.0, 40.0);
    body_only(&mut db, 60.0, vec![o]);
    let (out, _) = print_records(&db, &[0]);
    let b = blocks(&out);
    assert!(b.len() > 6, "{b:?}");
    let letters = |s: &str| s.replace(' ', "");
    let all: String = b.iter().map(|b| b.0.as_str()).collect();
    assert_eq!(letters(&all), letters(text), "nothing lost");
    assert!(b.windows(2).all(|w| w[0].1.top <= w[1].1.top));
    assert!(
        b.iter()
            .all(|b| b.1.bottom <= 36.0 + 40.0 || b.1.bottom == b.1.top),
        "clip: {b:?}"
    );
    assert!(!b.iter().any(|b| b.0.contains("Donaudampfschifffahrt")));
}

/// PRN-02 §2.8.2: a container's picture prints at 1 point per pixel, centred,
/// a larger one reduced to fit; one used by several records is stored once.
/// What the PDF writer cannot embed (16 bits) is converted.
#[test]
fn container_pictures_print() {
    let mut db = db(&PEOPLE[..4]);
    hold(&mut db, 0, file("a.png", png(10, 20, false)));
    hold(&mut db, 1, file("a.png", png(10, 20, false)));
    hold(&mut db, 2, file("big.png", png(400, 100, false)));
    hold(&mut db, 3, file("deep.png", png(12, 6, true)));
    let mut o = obj(1, 0.0, 0.0, Some(PHOTO), None);
    (o.bounds.right, o.bounds.bottom) = (100.0, 50.0);
    body_only(&mut db, 60.0, vec![o]);
    let (_, v) = print_records(&db, &[0, 1, 2, 3]);
    assert_eq!(v.matches(" Do").count(), 4, "one per record");
    assert_eq!(v.matches("/Subtype /Image").count(), 3, "stored once");
    assert_eq!(v.matches("q\n1 0 0 -1 45 35 cm").count(), 2, "{v}");
    assert!(v.contains("q\n0.25 0 0 -0.25 0 37.5 cm"), "reduced");
    assert!(v.contains("q\n1 0 0 -1 44 28 cm"), "16-bit");
    assert!(!v.contains("a.png"));
}

/// Another file prints as on screen, an icon and its name; so does a picture
/// kept outside the file that cannot be read.
#[test]
fn other_containers_print_an_icon_and_a_name() {
    let mut db = db(&PEOPLE[..3]);
    hold(&mut db, 0, file("notes.pdf", b"%PDF-1.4".to_vec()));
    for (r, path) in [(1, "image:here.png"), (2, "image:gone.png")] {
        let path = path.to_string();
        let c = calc::value::Container {
            path,
            ..Default::default()
        };
        hold(&mut db, r, c);
    }
    let mut o = obj(1, 0.0, 0.0, Some(PHOTO), None);
    (o.bounds.right, o.bounds.bottom) = (100.0, 50.0);
    body_only(&mut db, 60.0, vec![o]);
    let references = |p: &str| p.contains("here.png").then(|| png(10, 10, false));
    let print = PrintOptions {
        references: Some(&references),
        ..Default::default()
    };
    let paper = Paper::letter();
    let found = [0, 1, 2];
    let (bytes, _) = pdf_from(&db, &Charts::new(), 1, &found, &[], &paper, None, &print).unwrap();
    let v = view(&bytes);
    assert!(v.contains("(notes.pdf) Tj") && v.contains("(gone.png) Tj"));
    let (out, _, _) = drawn(&db, &Charts::new(), 1, &found, &[], &paper, &print).unwrap();
    let shapes = out
        .pages
        .iter()
        .flat_map(|p| &p.groups)
        .flat_map(|g| &g.shapes);
    let page = |s: &&Shape| matches!(s, Shape::Icon { paths, .. } if paths[0].segs.len() == 6);
    assert_eq!(shapes.filter(page).count(), 2, "two page icons");

    assert!(v.matches(" Do").count() == 1 && !v.contains("here.png"));
}

/// A file's name prints under its icon, or beside it in a low field, such as
/// Table view's.
#[test]
fn a_files_name_prints_beside_its_icon_in_a_low_field() {
    for (high, beside) in [(60.0, false), (22.0, true)] {
        let mut db = db(&PEOPLE[..1]);
        hold(&mut db, 0, file("notes.pdf", b"%PDF-1.4".to_vec()));
        let mut o = obj(1, 0.0, 0.0, Some(PHOTO), None);
        (o.bounds.right, o.bounds.bottom) = (100.0, high);
        body_only(&mut db, high, vec![o]);
        let print = PrintOptions::default();
        let paper = Paper::letter();
        let (out, _, _) = drawn(&db, &Charts::new(), 1, &[0], &[], &paper, &print).unwrap();
        let shapes = || out.pages[0].groups.iter().flat_map(|g| &g.shapes);
        let icon = shapes().find(|s| matches!(s, Shape::Icon { .. })).unwrap();
        let name = shapes().find(|s| matches!(s, Shape::Block(_))).unwrap();
        let (icon, name) = (icon.bounds(), name.bounds());
        let middle = (name.top + name.bottom) / 2.0;
        assert_eq!(name.left > icon.right, beside, "{high}: {icon:?} {name:?}");
        assert_eq!(middle > icon.bottom, !beside, "{high}: {icon:?} {name:?}");
        assert!(
            name.bottom - name.top >= 14.0,
            "{high}: {name:?}, a line is cut"
        );
    }
}

/// A portal's rows print as any object does: pictures, conditional formats,
/// checkbox sets, and each row's own value.
#[test]
fn portal_rows_print_as_other_objects() {
    use fmp12::theme::{self, prop};
    let mut db = db(&PEOPLE);
    db.themes = vec![theme::Theme {
        number: db.layouts[0].theme,
        ..Default::default()
    }];
    hold(&mut db, 0, file("a.png", png(10, 20, false)));
    hold(&mut db, 1, file("b.txt", b"b".to_vec()));
    db.value_lists.push(fmp12::valuelists::ValueList {
        id: 1,
        name: "cities".into(),
        source: fmp12::valuelists::Source::Custom("Rome\rParis".into()),
        raw: Vec::new(),
    });
    let mut portal = obj(1, 0.0, 0.0, None, None);
    portal.kind = 9;
    portal.bounds.right = 500.0;
    portal.bounds.bottom = 100.0;
    portal.portal = Some((T as u64, 2, 1));
    let ascending = fmp12::scripts::SortOrder::Ascending;
    portal.portal_sort = vec![fmp12::graph::SortKey::new(T, NAME, ascending)];
    let mut photo = obj(2, 0.0, 0.0, Some(PHOTO), None);
    photo.bounds.bottom = 40.0;
    let mut set = obj(3, 0.0, 130.0, Some(CITY), None);
    (set.display, set.value_list) = (3, Some(1));
    let mut name = obj(4, 0.0, 260.0, Some(NAME), None);
    let red = theme::Value::Color(theme::Rgba {
        r: 1.0,
        g: 0.0,
        b: 0.0,
        a: 1.0,
    });
    let fill = theme::with_local_prop(
        &[],
        theme::SELF,
        theme::NORMAL,
        prop::BACKGROUND_COLOR,
        Some(&red),
    );
    let calc = fmp12::calc::compile("Self = \"Bob\"", 0, &NoNames).unwrap();
    let k = fmp12::layouts::Condition {
        op: fmp12::layouts::op::FORMULA,
        calc: Some(calc.tokens),
        ..Default::default()
    };
    name.conditions = vec![fmp12::layouts::Condition {
        format: k.with_style(&fill, 5),
        ..k
    }];
    for o in [&mut photo, &mut set, &mut name] {
        o.parent = Some(1);
    }
    body_only(&mut db, 120.0, vec![portal, photo, set, name]);
    // On its own occurrence: the found records, on each of their two bodies.
    let (out, v) = print_records(&db, &[0, 1]);
    assert_eq!(v.matches(" Do").count(), 2, "the first row's picture");
    assert!(v.contains("(b.txt) Tj"), "its file: {:?}", blocks(&out));
    // Each row's set lists both items.
    assert_eq!(v.matches("(Paris) Tj").count(), 4);
    let reds: Vec<f64> = (out.pages[0].groups.iter().flat_map(|g| &g.shapes))
        .filter_map(|s| match s {
            Shape::Path {
                bounds,
                fill: Some([1.0, 0.0, 0.0]),
                ..
            } => Some(bounds.top),
            _ => None,
        })
        .collect();
    assert_eq!(reds, [86.0, 206.0], "Bob's row alone");
}

/// "Delineate fields on current row only", which is on where a layout stores
/// no options, keeps a field's own fill and border off the page in every
/// part. Its text stays where it stands in the box, a text object with merge
/// fields keeps its box, and a condition's fill prints inside the border's
/// place (all measured in Preview of FileMaker Pro 26.0.1).
#[test]
fn a_layouts_option_keeps_fields_boxes_off_the_page() {
    use fmp12::layouts::{Condition, op, setup};
    use fmp12::theme::{Length, NORMAL, Rgba, SELF, Unit, Value, prop, with_local_prop};
    let color = |r, g| {
        Value::Color(Rgba {
            r,
            g,
            b: 0.0,
            a: 1.0,
        })
    };
    let with = |s: &[u8], p, v: &Value| with_local_prop(s, SELF, NORMAL, p, Some(v));
    let two = Value::Length(Length {
        value: 2.0,
        unit: Unit::Pt,
    });
    let mut style = with(&[], prop::BACKGROUND_COLOR, &color(1.0, 1.0));
    for side in 0..4 {
        style = with(&style, prop::BORDER_WIDTH + side, &two);
        style = with(&style, prop::BORDER_STYLE + side, &Value::Enum(5));
        style = with(&style, prop::BORDER_COLOR + side, &color(0.0, 0.0));
    }
    let mut db = db(&PEOPLE[..1]);
    db.themes = vec![Default::default()];
    let mut portal = obj(5, 60.0, 0.0, None, None);
    portal.kind = 9;
    portal.portal = Some((T as u64, 1, 1));
    let mut objects = vec![
        obj(1, 5.0, 0.0, Some(NAME), None),
        obj(2, 35.0, 0.0, Some(CITY), None),
        obj(3, 35.0, 130.0, None, Some("<<Name>>")),
        obj(4, 35.0, 260.0, Some(NAME), None),
        portal,
        obj(6, 0.0, 0.0, Some(NAME), None),
        obj(7, 95.0, 0.0, Some(TOTAL), None),
    ];
    for o in objects.iter_mut().filter(|o| o.kind != 9) {
        o.style_raw.clone_from(&style);
    }
    objects[5].parent = Some(5);
    let always = fmp12::calc::compile("1", 0, &NoNames).unwrap().tokens;
    let k = Condition {
        op: op::FORMULA,
        calc: Some(always),
        ..Default::default()
    };
    let red = with(&[], prop::BACKGROUND_COLOR, &color(1.0, 0.0));
    objects[3].conditions = vec![Condition {
        format: k.with_style(&red, 5),
        ..k
    }];
    let l = &mut db.layouts[0];
    l.parts = vec![
        part(part::HEADER, 0.0, 30.0),
        part(part::BODY, 30.0, 60.0),
        part(part::TRAILING_GRAND_SUMMARY, 90.0, 30.0),
    ];
    l.objects = objects;
    // Every box on the page: its place, size, fill (its green) and border.
    let page = |db: &Database, o: &PrintOptions| {
        let (out, _, _) = drawn(db, &Charts::new(), 1, &[0], &[], &Paper::letter(), o).unwrap();
        let shapes = out.pages[0].groups.iter().flat_map(|g| &g.shapes);
        let mut boxes: Vec<_> = shapes
            .filter_map(|s| match s {
                Shape::Path {
                    bounds: b,
                    fill,
                    stroke,
                    ..
                } => Some((
                    (b.top - 36.0, b.left - 36.0),
                    (b.right - b.left, b.bottom - b.top),
                    fill.map(|c| c[1]),
                    stroke.as_ref().map(|k| k.width),
                )),
                _ => None,
            })
            .collect();
        boxes.sort_by(|a, b| a.partial_cmp(b).unwrap());
        (boxes, format!("{:?}", blocks(&out)))
    };
    let whole = |at, green| (at, (120.0, 18.0), Some(green), Some(2.0));
    let all = [
        whole((5.0, 0.0), 1.0),
        whole((35.0, 0.0), 1.0),
        whole((35.0, 130.0), 1.0),
        whole((35.0, 260.0), 0.0),
        whole((60.0, 0.0), 1.0),
        whole((95.0, 0.0), 1.0),
    ];
    let usual = PrintOptions::default();
    db.layouts[0].options = setup::USUAL & !setup::DELINEATE;
    let (boxes, text) = page(&db, &usual);
    assert_eq!(boxes, all);
    for options in [0, setup::USUAL, setup::DELINEATE] {
        db.layouts[0].options = options;
        let (boxes, same) = page(&db, &usual);
        let fill = ((37.0, 262.0), (116.0, 14.0), Some(0.0), None);
        assert_eq!(boxes, [whole((35.0, 130.0), 1.0), fill], "{options:x}");
        assert_eq!(same, text, "{options:x}");
        // 🔸 A blank record shows its fields' boxes whatever the option says.
        let blank = PrintOptions {
            blank: true,
            ..usual
        };
        assert_eq!(page(&db, &blank).0, all, "{options:x}");
        // Table view's cells have a look of their own.
        let mut cells = db.layouts[0].clone();
        cells.parts = vec![part(part::BODY, 0.0, 20.0)];
        cells.objects.truncate(1);
        let table = PrintOptions {
            table: Some(&cells),
            ..usual
        };
        assert_eq!(page(&db, &table).0, [all[0]], "{options:x}");
    }
}

/// A part's borders print.
#[test]
fn part_borders_print() {
    use fmp12::theme::{self as th, Length, NORMAL, Rgba, SELF, Unit, Value, prop};
    let mut db = db(&PEOPLE[..1]);
    let mut theme = th::Theme::default();
    theme.number = db.layouts[0].theme;
    db.themes = vec![theme];
    body_only(&mut db, 60.0, vec![]);
    let red = Value::Color(Rgba {
        r: 1.0,
        g: 0.0,
        b: 0.0,
        a: 1.0,
    });
    let two = Value::Length(Length {
        value: 2.0,
        unit: Unit::Pt,
    });
    let mut s = Vec::new();
    for (id, v) in [
        (prop::BORDER_WIDTH + 2, two),
        (prop::BORDER_STYLE + 2, Value::Enum(look::DASHED)),
        (prop::BORDER_COLOR + 2, red),
    ] {
        s = th::with_local_prop(&s, SELF, NORMAL, id, Some(&v));
    }
    db.layouts[0].parts[0].style_raw = s;
    let (out, _) = print_records(&db, &[0]);
    let lines: Vec<_> = (out.pages[0].groups.iter().flat_map(|g| &g.shapes))
        .filter_map(|s| match s {
            Shape::Path {
                bounds,
                stroke: Some(k),
                ..
            } => Some((bounds.top, bounds.right - bounds.left, k.width, k.rgb)),
            _ => None,
        })
        .collect();
    // 🔸 Borders that would cover the whole part are left out.
    db.layouts[0].parts[0].height = 2.0;
    let (thin, _) = print_records(&db, &[0]);
    assert!(!format!("{:?}", thin.pages).contains("stroke: Some"));
    // Inside the part's bottom edge, across the layout's width (less the
    // stroke's half width at each end, as an object's).
    assert_eq!(lines, [(36.0 + 60.0 - 1.0, 498.0, 2.0, [1.0, 0.0, 0.0])]);
}

/// A concealed field prints eight bullets, in the body and in a portal's rows.
#[test]
fn concealed_fields_print_bullets() {
    let mut db = db(&PEOPLE[..1]);
    let mut o = obj(1, 0.0, 0.0, Some(NAME), None);
    o.field_flags = fmp12::layouts::field_flags::CONCEALED;
    let mut portal = obj(2, 20.0, 0.0, None, None);
    portal.kind = 9;
    portal.portal = Some((T as u64, 1, 1));
    let mut row = obj(3, 0.0, 0.0, Some(NAME), None);
    row.field_flags = o.field_flags;
    row.parent = Some(2);
    body_only(&mut db, 60.0, vec![o, portal, row]);
    let (_, v) = print_records(&db, &[0]);
    assert!(!v.contains("Ada"));
    let dots = format!("({}) Tj", "\u{2022}".repeat(8));
    assert_eq!(v.matches(&dots).count(), 2);
}

/// What a hidden object holds does not print either: a portal's rows, a
/// group's fields, a chart.
#[test]
fn what_a_hidden_object_holds_does_not_print() {
    let mut db = db(&PEOPLE[..1]);
    let hide = fmp12::calc::compile("1", 0, &NoNames).unwrap().tokens;
    let mut portal = obj(1, 0.0, 0.0, None, None);
    portal.kind = 9;
    portal.portal = Some((T as u64, 1, 1));
    let mut row = obj(2, 0.0, 0.0, Some(NAME), None);
    row.parent = Some(1);
    let mut group = obj(3, 30.0, 0.0, None, None);
    group.kind = fmstore::layouts::OBJ_GROUP;
    let mut inner = obj(4, 0.0, 0.0, Some(CITY), None);
    inner.parent = Some(3);
    let mut graph = obj(5, 30.0, 200.0, None, None);
    let theme = fmstore::charts::ChartTheme::basecraft_default();
    let settings = fmstore::charts::Settings::default_block(&theme);
    let at = bounds((200.0, 30.0, 120.0, 18.0));
    graph.chart = Some(Box::new(fmstore::charts::Chart::new(at, settings).unwrap()));
    body_only(&mut db, 60.0, vec![portal, row, group, inner, graph]);
    let texts = |db: &Database| print_records(db, &[0]).0;
    let all = texts(&db);
    let shown: Vec<_> = blocks(&all).into_iter().map(|b| b.0).collect();
    assert!(shown.contains(&"Ada".into()) && shown.contains(&"Rome".into()));
    let shapes = |o: &Out| {
        o.pages[0]
            .groups
            .iter()
            .map(|g| g.shapes.len())
            .sum::<usize>()
    };
    assert!(shapes(&all) > 2, "the chart's too");
    for i in [0, 2, 4] {
        db.layouts[0].objects[i].hide = Some(hide.clone());
    }
    let out = texts(&db);
    assert!(blocks(&out).is_empty(), "{:?}", blocks(&out));
    assert_eq!(shapes(&out), 0, "a chart's frame");
}

/// « Hide when printing » on a tab control, a slide control or a group hides
/// what it holds, however deep.
#[test]
fn what_hides_when_printing_prints_nothing_it_holds() {
    use fmp12::layouts::kind::{SLIDE_CONTROL, SLIDE_PANEL, TAB_CONTROL, TAB_PANEL};
    let group = fmstore::layouts::OBJ_GROUP;
    for (kind, panel) in [
        (TAB_CONTROL, Some(TAB_PANEL)),
        (SLIDE_CONTROL, Some(SLIDE_PANEL)),
        (group, None),
    ] {
        let mut db = db(&PEOPLE[..1]);
        let mut holder = obj(1, 0.0, 0.0, None, None);
        holder.kind = kind;
        let mut objects = vec![holder];
        if let Some(kind) = panel {
            let mut panel = obj(2, 0.0, 0.0, None, None);
            (panel.kind, panel.parent) = (kind, Some(1));
            objects.push(panel);
        }
        let mut name = obj(3, 0.0, 0.0, Some(NAME), None);
        name.parent = Some(panel.map_or(1, |_| 2));
        // A group in it, and beside it a field of its own.
        let mut inner = obj(4, 0.0, 0.0, None, None);
        (inner.kind, inner.parent) = (group, name.parent);
        let mut word = obj(5, 0.0, 130.0, None, Some("deep"));
        word.parent = Some(4);
        let city = obj(6, 30.0, 0.0, Some(CITY), None);
        objects.extend([name, inner, word, city]);
        body_only(&mut db, 60.0, objects);
        let shown = |db: &Database| {
            let mut texts: Vec<_> = (blocks(&print_records(db, &[0]).0).into_iter())
                .map(|b| b.0)
                .collect();
            texts.sort();
            texts
        };
        assert_eq!(shown(&db), ["Ada", "Rome", "deep"], "kind {kind}");
        db.layouts[0].objects[0].options = HIDE_WHEN_PRINTING;
        assert_eq!(shown(&db), ["Rome"], "kind {kind}");
    }
}

/// A tab control's tabs print with their names, the front one white, and a
/// slide control's dots, the front one dark, unless it has none. A theme that
/// gives them no look prints neither.
#[test]
fn tabs_and_dots_print() {
    use fmp12::layouts::{kind, slide::NO_DOTS};
    use fmp12::theme::{DOT, NORMAL, Props, TEXT, Theme, Value, prop};
    let mut db = db(&PEOPLE[..1]);
    let holder = |id, kind, top, front| {
        let mut o = obj(id, top, 20.0, None, None);
        (o.kind, o.active_child) = (kind, Some(front));
        (o.bounds.right, o.bounds.bottom) = (220.0, top + 100.0);
        o
    };
    let panel = |id, kind, parent, name: Option<&str>| {
        let mut o = obj(id, 0.0, 0.0, None, name);
        (o.kind, o.parent) = (kind, Some(parent));
        o
    };
    let mut objects = vec![
        holder(1, kind::TAB_CONTROL, 0.0, 3),
        // (The second has its place in the file, the first has none.)
        panel(2, kind::TAB_PANEL, 1, Some("Plants")),
        panel(3, kind::TAB_PANEL, 1, Some("Visits")),
        holder(4, kind::SLIDE_CONTROL, 120.0, 6),
    ];
    objects[2].tab = Some((0, 90));
    objects.extend([5, 6, 7].map(|id| panel(id, kind::SLIDE_PANEL, 4, None)));
    body_only(&mut db, 240.0, objects);
    let printed = |db: &Database| {
        let out = print_records(db, &[0]).0;
        let texts: Vec<_> = blocks(&out).into_iter().map(|b| b.0).collect();
        // The boxes and the dots: left edge, width and fill.
        let (mut boxes, mut dots) = (vec![], vec![]);
        for s in out.pages[0].groups.iter().flat_map(|g| &g.shapes) {
            if let Shape::Path {
                bounds: b,
                geometry,
                fill: Some(f),
                ..
            } = s
            {
                let one = (b.left, b.right - b.left, f.map(|c| (c * 255.0).round()));
                if matches!(geometry, Geometry::Ellipse) {
                    dots.push(one);
                } else {
                    boxes.push(one);
                }
            }
        }
        (texts, boxes, dots)
    };
    db.themes = vec![Theme::default()];
    assert_eq!(printed(&db), (vec![], vec![], vec![]));
    let look = Props::from([(prop::BORDER_STYLE, Value::Enum(5))]);
    let looks = [TEXT, DOT].map(|part| ((part, NORMAL), look.clone()));
    db.themes[0].styles = [((0, String::new()), looks.into())].into();
    let (texts, tabs, dots) = printed(&db);
    assert_eq!(texts, ["Visits", "Plants"]);
    let widths: Vec<_> = tabs.iter().map(|t| (t.0 - tabs[0].0, t.1, t.2)).collect();
    assert_eq!(widths, [(0.0, 90.0, [255.0; 3]), (90.0, 80.0, [232.0; 3])]);
    let grays: Vec<_> = dots.iter().map(|d| d.2[0]).collect();
    assert_eq!(grays, [190.0, 60.0, 190.0]);
    db.layouts[0].objects[3].flags |= NO_DOTS;
    assert!(printed(&db).2.is_empty());
}

/// A JPEG of no size, or of a number of colours a PDF does not have, is not
/// put in the PDF.
#[test]
fn jpegs_no_reader_draws_are_left_out() {
    // A JPEG up to its frame header: `w` × 7, `parts` components.
    let jpeg = |w: u8, parts: u8| {
        let mut d = vec![
            0xFF,
            0xD8,
            0xFF,
            0xC0,
            0,
            8 + 3 * parts,
            8,
            0,
            7,
            0,
            w,
            parts,
        ];
        d.extend(vec![0; 3 * usize::from(parts)]);
        d
    };
    for data in [jpeg(0, 3), jpeg(7, 2), jpeg(7, 5)] {
        let mut out = Out::default();
        out.page(&Paper::letter());
        out.image(&data, (10.0, 10.0, 50.0, 50.0));
        assert_eq!(out.pages[0].groups[0].shapes.len(), 0, "{:?}", &data[7..12]);
    }
}

/// A PNG whose transparent colour is given apart (`tRNS`), which the PDF
/// writer's decoder draws opaque, prints transparent as on screen.
#[test]
fn a_transparent_colour_prints_transparent() {
    let mut data = png(4, 4, false);
    // `tRNS` 0, 0, 0 before the first `IDAT`; the crate checks its sum.
    let at = data.windows(4).position(|w| w == b"IDAT").unwrap() - 4;
    let mut chunk = b"tRNS\0\0\0\0\0\0".to_vec();
    let crc = chunk.iter().fold(!0u32, |c, b| {
        (0..8).fold(c ^ u32::from(*b), |c, _| {
            (c >> 1) ^ (0xEDB8_8320 & (c & 1).wrapping_neg())
        })
    });
    chunk.extend((!crc).to_be_bytes());
    chunk.splice(0..0, 6u32.to_be_bytes());
    data.splice(at..at, chunk);
    let screen = picture::decode(&data).unwrap();
    assert_eq!(screen.get_pixel(0, 0).0[3], 0);
    let file = Out::default().file(&data).unwrap();
    let px = fp::image::decode_png(&file).unwrap();
    assert_eq!(px.alpha.map(|a| a[0]), Some(0));
}

/// LOC-01 §2.4: a merge field, and a calculated field without a format,
/// show a value in the system's form, as the field beside them.
#[test]
fn values_print_in_the_active_form() {
    const DAY: u32 = 5;
    let mut db = db(&[("Ada", "Rome", "1.5")]);
    db.tables[0].fields.push(field(DAY, "Day", 1, 3));
    db.set_values(T, 0, &[(DAY, "3/4/2026".into())]);
    db.layouts[0].objects = vec![
        obj(1, 80.0, 0.0, None, Some("on <<Day>> at <<Amount>>")),
        obj(2, 80.0, 200.0, Some(DAY), None),
    ];
    let paper = Paper::letter();
    let printed = || {
        pdf(&db, &Charts::new(), 1, &[0], &[], &paper, None)
            .unwrap()
            .0
    };
    let bytes = printed();
    assert!(has(&bytes, "(on 04/03/2026 at 1,5) Tj"));
    assert!(has(&bytes, "(04/03/2026) Tj"));
    calc::functions::set_use_system_formats(false);
    assert!(has(&printed(), "(on 3/4/2026 at 1.5) Tj"));
    calc::functions::set_use_system_formats(true);
}

/// LAY-09 §2.1.4: each `<<ƒ:…>>` of a text object shows the layout
/// calculation of its rank, also when a style run starts between two of
/// them (the first in bold here).
#[test]
fn two_layout_calculations_in_a_styled_text() {
    let calc = |s: &str| fmp12::calc::compile(s, 0, &NoNames).unwrap().tokens;
    let shown = |styled: bool| {
        let mut db = db(&PEOPLE);
        let mut o = obj(1, 0.0, 0.0, None, Some("<<ƒ:1>> and <<ƒ:2>>"));
        o.bounds.right = 400.0;
        o.text_calcs = vec![calc("\"one\""), calc("\"two\"")];
        if styled {
            // Two character runs: bold from 0, italic from 7 (after the
            // first placeholder), as `pdf_styled_text` stores them.
            let style = |mask: u16, face: u16| {
                let mut v: Vec<u8> = [mask, 0, face, 0]
                    .iter()
                    .flat_map(|x| x.to_be_bytes())
                    .collect();
                v.extend([0; 5]);
                v
            };
            let mut b = 2u32.to_be_bytes().to_vec();
            for (s, i) in [(0u32, 0u32), (7, 1)] {
                b.extend(s.to_be_bytes());
                b.extend(i.to_be_bytes());
            }
            b.extend(2u32.to_be_bytes());
            for st in [style(0x04, 256), style(0x20, 512)] {
                b.extend(1u32.to_be_bytes());
                b.extend((st.len() as u32).to_be_bytes());
                b.extend(st);
            }
            o.text_runs = vec![(1, b)];
            assert_eq!(o.char_runs().len(), 2, "two style runs");
        }
        body_only(&mut db, 20.0, vec![o]);
        let (out, _) = print_records(&db, &[0]);
        blocks(&out)[0].0.clone()
    };
    assert_eq!(shown(false), "one and two", "without style runs");
    assert_eq!(shown(true), "one and two", "a style run between the two");
}

/// PRN-01 §2.5: a field that slides left is as wide as its value: the
/// value is whole in Preview and PDF, not cut by the field's padding.
#[test]
fn a_field_slid_left_shows_its_whole_value() {
    let mut db = db(&[("Ada", "Rome", "1")]);
    let mut o = obj(1, 0.0, 0.0, Some(NAME), None);
    o.options = fmp12::layouts::SLIDE_LEFT;
    body_only(&mut db, 20.0, vec![o]);
    let (out, _) = print_records(&db, &[0]);
    let b = blocks(&out);
    assert_eq!(b.len(), 1, "{b:?}");
    let lk = resolve(None, &ObjectStyle::default());
    // The narrowest « Ada » can be: the width the sliding itself uses.
    let needed = f64::from(chart::text_width("Ada", lk.font_size, lk.bold));
    let clip = b[0].1.right - b[0].1.left;
    assert!(
        clip >= needed - 1e-6,
        "« Ada » needs {needed} pt, its clip is {clip} pt wide (padding {:?})",
        lk.padding
    );
    // Its neighbour comes to its edge, never over the value.
    let o = &mut db.layouts[0].objects[0];
    o.bounds.right = 200.0;
    let mut next = obj(2, 0.0, 200.0, Some(CITY), None);
    next.options = fmp12::layouts::SLIDE_LEFT;
    db.layouts[0].objects.push(next);
    let (out, _) = print_records(&db, &[0]);
    let b = blocks(&out);
    let at = |s: &str| b.iter().find(|b| b.0 == s).expect(s).1;
    let pad = f64::from(lk.padding[1] + lk.padding[3]);
    assert!((at("Rome").left - at("Ada").right - pad).abs() < 1e-6);
}

/// A web viewer's address, which may hold a key, is not printed.
#[test]
fn a_web_viewer_does_not_print_its_address() {
    let mut db = db(&[("Ada", "Rome", "1")]);
    let mut o = obj(1, 0.0, 0.0, None, None);
    o.kind = fmp12::layouts::kind::EXTERNAL;
    let url = "\"https://maps.example/?key=secret\"";
    o.url = Some(fmp12::calc::compile(url, 0, &NoNames).unwrap().tokens);
    body_only(&mut db, 20.0, vec![o]);
    let (out, _) = print_records(&db, &[0]);
    assert!(blocks(&out).is_empty(), "{:?}", blocks(&out));
}

/// Sliding up, with « Also resize enclosing part ».
const UP: u64 = SLIDE_UP | fmp12::layouts::RESIZE_PART;

/// [`obj`] that slides up, its part with it, its text at its top.
fn slider(id: u64, top: f64, f: Option<u32>, text: Option<&str>) -> LayoutObject {
    let mut o = obj(id, top, 0.0, f, text);
    o.options = UP;
    let kind = if f.is_some() { 61 } else { 70 };
    o.style_raw = fmp12::theme::with_object_type(&[], kind);
    o
}

/// [`db`] with a theme whose edit boxes have some room.
fn themed(rows: &[(&str, &str, &str)]) -> Database {
    let mut db = db(rows);
    db.themes = vec![roomy()];
    db
}

/// A theme that leaves an edit box the room that BaseCraft gives by itself,
/// as the theme of a new file does.
fn roomy() -> fmp12::theme::Theme {
    use fmp12::theme::{INNER_BORDER, Length, NORMAL, Theme, Unit, Value, prop};
    let padding = (0..4).zip(look::PADDING).map(|(i, room)| {
        let (value, unit) = (f64::from(room), Unit::Pt);
        (prop::PADDING + i, Value::Length(Length { value, unit }))
    });
    let rules = [((INNER_BORDER, NORMAL), padding.collect())].into();
    Theme {
        styles: [((61, String::new()), rules)].into(),
        ..Default::default()
    }
}

/// « Sliding up » with « also resize enclosing part » (Inspector): records
/// whose first line is empty print closer together, so more of them fit on
/// the page: the second line takes the first one's place, 2 points below its
/// end, and the record ends 22 points below, as in the layout.
#[test]
fn sliding_up_closes_an_empty_line() {
    let mut db = themed(&[("", "Rome", ""); 14]);
    let name = slider(1, 0.0, Some(NAME), None);
    let city = slider(2, 20.0, Some(CITY), None);
    body_only(&mut db, 60.0, vec![name, city]);
    let found: Vec<usize> = (0..14).collect();
    let (out, _) = print_records(&db, &found);
    assert_eq!(
        out.pages.len(),
        1,
        "14 times 60 points are more than a page"
    );
    let tops: Vec<f64> = blocks(&out).iter().map(|b| b.1.top).collect();
    assert_eq!(tops.len(), 14);
    let steps: Vec<f64> = tops.windows(2).map(|w| w[1] - w[0]).collect();
    assert_eq!(steps, [42.0; 13]);
}

/// The height that the objects at the top of a record have once slid up:
/// they take 4 to 64 points, "after" follows 8 points below them, and the
/// record ends 10 points below "after". All of these gaps stay.
fn height_slid(db: &mut Database, mut objects: Vec<LayoutObject>) -> f64 {
    objects.push(slider(90, 72.0, None, Some("after")));
    body_only(db, 100.0, objects);
    let tops = |db: &Database| {
        let b = blocks(&print_records(db, &[0, 0]).0).into_iter();
        let tops = b.filter(|b| b.0 == "after").map(|b| b.1.top);
        tops.collect::<Vec<f64>>()
    };
    let slid = tops(db);
    let height = slid[1] - slid[0] - 40.0;
    let options: Vec<u64> = db.layouts[0].objects.iter().map(|o| o.options).collect();
    db.layouts[0].objects.iter_mut().for_each(|o| o.options = 0);
    let up = tops(db)[0] - slid[0];
    assert!((up - (60.0 - height)).abs() < 1e-6, "{up} {height}");
    for (o, options) in db.layouts[0].objects.iter_mut().zip(options) {
        o.options = options;
    }
    height
}

/// One record whose name is `lines`, and value list 1.
fn filled(lines: &str) -> Database {
    let mut db = themed(&[(lines, "Rome", "")]);
    db.value_lists.push(fmp12::valuelists::ValueList {
        id: 1,
        name: "sizes".into(),
        source: fmp12::valuelists::Source::Custom("small\rlarge".into()),
        raw: Vec::new(),
    });
    db
}

/// Gives `o` the style property `p` of its own.
fn style(o: &mut LayoutObject, element: u32, p: u32, v: fmp12::theme::Value) {
    use fmp12::theme::{NORMAL, with_local_prop};
    o.style_raw = with_local_prop(&o.style_raw, element, NORMAL, p, Some(&v));
}

/// `o` with a padding of 8 points and a border of 3 on every side.
fn framed(mut o: LayoutObject) -> LayoutObject {
    use fmp12::theme::{INNER_BORDER, Length, Rgba, SELF, Unit, Value, prop};
    let pt = |value| {
        Value::Length(Length {
            value,
            unit: Unit::Pt,
        })
    };
    let black = Rgba {
        r: 0.0,
        g: 0.0,
        b: 0.0,
        a: 1.0,
    };
    for side in 0..4 {
        style(&mut o, INNER_BORDER, prop::PADDING + side, pt(8.0));
        style(&mut o, SELF, prop::BORDER_WIDTH + side, pt(3.0));
        style(&mut o, SELF, prop::BORDER_STYLE + side, Value::Enum(5));
        style(&mut o, SELF, prop::BORDER_COLOR + side, Value::Color(black));
    }
    o
}

/// docs/SLIDING.md, "What shrinks": how tall an object of 60 points prints
/// once it slides up, one of BaseCraft's lines being 15 points high.
#[test]
fn what_slides_up_is_as_tall_as_its_content() {
    use fmp12::theme::{SELF, Value, prop};
    let tall = |f: Option<u32>, text: Option<&str>| {
        let mut o = slider(1, 4.0, f, text);
        o.bounds.bottom = 64.0;
        o
    };
    let height = |lines: &str, o: LayoutObject| height_slid(&mut filled(lines), vec![o]);

    // A field: its lines, its padding (3 above, 2 below), and a point.
    let box_ = || tall(Some(NAME), None);
    for (lines, high) in [
        ("", 0.0),
        ("1", LINE + 7.0),
        ("1\r2\r3", 3.0 * LINE + 7.0),
        ("1\r2\r3\r4\r5", 60.0),
    ] {
        assert_eq!(height(lines, box_()), high, "{lines:?}");
        let mut list = box_();
        (list.display, list.value_list) = (1, Some(1));
        assert_eq!(height(lines, list), high, "a list with {lines:?}");
    }
    let framed = framed(box_());
    assert_eq!(height("1", framed.clone()), LINE + 16.0 + 6.0);
    assert_eq!(height("", framed), 0.0, "with its border");
    // Turned a quarter: its longest line, however many they are.
    let mut turned = box_();
    turned.style_raw = fmstore::themes::with_rotation(&turned.style_raw, 900);
    let one = height("long", turned.clone());
    assert!((15.0..45.0).contains(&one), "{one}");
    assert_eq!(height("long\r1\r2", turned), one);

    // Neither text at the middle or bottom, nor a set, nor a plain text.
    for align in [1, 2] {
        let mut o = box_();
        style(&mut o, SELF, prop::VERTICAL_ALIGN, Value::Enum(align));
        assert_eq!((height("", o.clone()), height("1", o)), (60.0, 60.0));
    }
    let mut set = box_();
    (set.display, set.value_list) = (3, Some(1));
    assert_eq!(height("", set), 60.0);
    assert_eq!(height("", tall(None, Some("plain"))), 60.0);

    // A text's merge fields: a line with none filled goes, but the line end
    // before the last one stays.
    for (text, lines, high) in [
        ("<<Name>>\r<<City>>", "1", 2.0 * LINE + 2.0),
        ("<<Name>>\r<<City>>", "", LINE + 2.0),
        ("<<City>>\r<<Name>>", "", 2.0 * LINE + 2.0),
        ("<<Name>>\r<<Amount>>", "", 2.0),
    ] {
        assert_eq!(height(lines, tall(None, Some(text))), high, "{text:?}");
    }

    // A portal: its filled rows, here one for each record found.
    for (first, high) in [(1, 40.0), (2, 20.0), (3, 0.0)] {
        let mut portal = tall(None, None);
        (portal.kind, portal.portal) = (9, Some((T as u64, 3, first)));
        let mut row = obj(2, 0.0, 0.0, Some(CITY), None);
        row.parent = Some(1);
        let objects = vec![portal, row];
        assert_eq!(height_slid(&mut filled(""), objects), high, "from {first}");
    }

    // Repetitions, each in its own third: the third follows the first.
    let mut db = filled("1");
    repeating(&mut db, NAME, 3);
    db.set_values(T, 0, &[(engine::rep_key(NAME, 3), "3".into())]);
    let mut o = box_();
    o.repetitions = 3;
    let each = (LINE + 7.0).min(20.0);
    assert_eq!(height_slid(&mut db, vec![o]), 2.0 * each);
    let b = blocks(&print_records(&db, &[0]).0);
    let top = |s: &str| b.iter().find(|b| b.0 == s).map(|b| b.1.top);
    assert_eq!(top("3").unwrap() - top("1").unwrap(), each);

    // Hidden, it is as tall as an empty one, and nothing of it prints.
    let mut hidden = box_();
    hidden.hide = Some(fmp12::calc::compile("1", 0, &NoNames).unwrap().tokens);
    let mut db = filled("1");
    assert_eq!(height_slid(&mut db, vec![hidden]), 0.0);
    assert_eq!(blocks(&print_records(&db, &[0]).0).len(), 1, "\"after\"");
}

/// How wide the printed line `text` is.
fn line_width(out: &Out, text: &str) -> f64 {
    let shapes = out.pages[0].groups.iter().flat_map(|g| &g.shapes);
    let lines = shapes.filter_map(|s| match s {
        Shape::Block(b) => Some(&b.runs),
        _ => None,
    });
    let line = lines.into_iter().find(|runs| {
        let line: String = runs.iter().map(|r| r.text.as_str()).collect();
        line.trim_end() == text
    });
    let run = &line.expect(text)[0];
    let tt = fp::TrueType::parse(&out.fonts[run.font].data).unwrap();
    text.chars().map(|c| fp::run_advance(&tt, run, c)).sum()
}

/// Where "after", 120 points from the left in the layout, begins on paper
/// after `objects`, and the page.
fn after_slid(db: &mut Database, mut objects: Vec<LayoutObject>) -> (f64, Out) {
    let mut after = slider(90, 0.0, None, Some("after"));
    after.options = SLIDE_LEFT;
    (after.bounds.left, after.bounds.right) = (120.0, 180.0);
    objects.push(after);
    body_only(db, 100.0, objects);
    let (out, _) = print_records(db, &[0]);
    let b = blocks(&out);
    // (Its text begins 1 point inside it.)
    let left = b.iter().find(|b| b.0 == "after").unwrap().1.left;
    (left - 36.0 - 1.0, out)
}

/// An object that slides left, from 10 to 110 points and 60 high.
fn left_slider(f: Option<u32>, text: Option<&str>) -> LayoutObject {
    let mut o = slider(1, 0.0, f, text);
    o.options = SLIDE_LEFT;
    (o.bounds.left, o.bounds.right, o.bounds.bottom) = (10.0, 110.0, 60.0);
    o
}

/// docs/SLIDING.md, "Sliding left": how wide an object of 100 points prints
/// once it slides left, by the place of what follows it.
#[test]
fn what_slides_left_is_as_wide_as_its_lines() {
    use fmp12::theme::{SELF, Value, prop};
    // The object is `line` and `more` points wide; the distance stays.
    let as_wide = |db: &mut Database, o: LayoutObject, line: &str, more: f64| {
        let (after, out) = after_slid(db, vec![o]);
        let width = line_width(&out, line).round() + 1.0 + more;
        assert_eq!(after, 10.0 + width + 10.0, "{line:?}");
    };
    let after = |lines: &str, o: LayoutObject| after_slid(&mut filled(lines), vec![o]).0;
    let field = || left_slider(Some(NAME), None);

    // A field: its widest line, its padding (6 on each side) and a point on
    // each side. Without a value it takes no space, nor does the distance.
    let mut list = field();
    (list.display, list.value_list) = (1, Some(1));
    for o in [field(), list] {
        as_wide(&mut filled("one"), o.clone(), "one", 14.0);
        let mut db = filled("one\rseven   \rtwo");
        as_wide(&mut db, o.clone(), "seven", 14.0);
        assert_eq!(after("", o), 10.0);
    }
    as_wide(&mut filled("one"), framed(field()), "one", 22.0);
    assert_eq!(after("", framed(field())), 10.0);
    // Its lines break as in the layout.
    let long = "seven seven seven seven seven";
    let lines = |options| {
        let mut o = field();
        o.options = options;
        let (_, out) = after_slid(&mut filled(long), vec![o]);
        let lines = blocks(&out).into_iter().map(|b| b.0);
        lines.filter(|b| b != "after").collect::<Vec<_>>()
    };
    assert!(lines(0).len() > 1);
    assert_eq!(lines(SLIDE_LEFT), lines(0));
    // Turned a quarter: as wide as its lines are high.
    let mut turned = field();
    turned.style_raw = fmstore::themes::with_rotation(&turned.style_raw, 900);
    assert_eq!(after("one", turned.clone()), 10.0 + LINE + 7.0 + 10.0);
    assert_eq!(after("one\rtwo", turned), 10.0 + 2.0 * LINE + 7.0 + 10.0);

    // Neither one aligned otherwise, even empty, nor a set, a container or a
    // text without merge fields.
    for align in [2, 3, 4] {
        let mut o = field();
        style(&mut o, SELF, prop::TEXT_ALIGN, Value::Enum(align));
        assert_eq!((after("", o.clone()), after("one", o)), (120.0, 120.0));
    }
    let mut set = field();
    (set.display, set.value_list) = (3, Some(1));
    assert_eq!(after("", set), 120.0);
    let mut db = filled("");
    hold(&mut db, 0, file("a.txt", Vec::new()));
    db.tables[0].records[0].values.remove(&PHOTO);
    let photo = left_slider(Some(PHOTO), None);
    assert_eq!(after_slid(&mut db, vec![photo]).0, 120.0);
    assert_eq!(after("", left_slider(None, Some("plain"))), 120.0);

    // A text's merge fields: its lines, and a point on each side. With none
    // filled it keeps these and one more, and the distance stays.
    let text = |text| left_slider(None, Some(text));
    as_wide(&mut filled("one"), text("Dear <<Name>>,"), "Dear one,", 2.0);
    assert_eq!(after("", text("<<Name>>")), 10.0 + 3.0 + 10.0);
    // One line longer than the text is wide: it never gets wider.
    assert_eq!(after(long, text("<<Name>>")), 120.0);

    // Repetitions: the widest of them.
    let mut db = filled("1");
    repeating(&mut db, NAME, 3);
    db.set_values(T, 0, &[(engine::rep_key(NAME, 3), "seven".into())]);
    let mut reps = field();
    reps.repetitions = 3;
    as_wide(&mut db, reps, "seven", 14.0);

    // A portal, here with one row: as wide as it is, but nothing when no
    // row is left to show.
    for (first, at) in [(1, 120.0), (2, 10.0)] {
        let mut portal = left_slider(None, None);
        (portal.kind, portal.portal) = (9, Some((T as u64, 3, first)));
        let mut row = obj(2, 0.0, 0.0, Some(CITY), None);
        row.parent = Some(1);
        let objects = vec![portal, row];
        assert_eq!(after_slid(&mut filled(""), objects).0, at, "from {first}");
    }

    // Both ways at once: each as if there were no other. One that slides
    // only left holds what is below it, even empty.
    let mut both = field();
    (both.bounds.top, both.bounds.bottom) = (4.0, 64.0);
    assert_eq!(height_slid(&mut filled(""), vec![both.clone()]), 60.0);
    both.options |= UP;
    as_wide(&mut filled("one"), both.clone(), "one", 14.0);
    assert_eq!(height_slid(&mut filled("one"), vec![both]), LINE + 7.0);
}

/// docs/SLIDING.md, "What is in the way", sliding left: a hidden object is
/// not, or it is as an empty one when it slides; a group's members are each
/// for themselves, and a tab control moves with what it holds.
#[test]
fn what_is_in_the_way_of_sliding_left() {
    let mut db = filled("");
    let field = |options| {
        let mut o = left_slider(Some(CITY), None);
        o.options = options;
        o
    };
    assert_eq!(after_slid(&mut db, vec![field(0)]).0, 120.0);
    // With nothing beside it, "after" stays.
    assert_eq!(
        after_slid(&mut db, vec![field(HIDE_WHEN_PRINTING)]).0,
        120.0
    );
    let hidden = field(HIDE_WHEN_PRINTING | SLIDE_LEFT);
    let (after, out) = after_slid(&mut db, vec![hidden]);
    assert_eq!((after, blocks(&out).len()), (10.0, 1));

    let group = |own, member| {
        let mut g = left_slider(None, None);
        (g.kind, g.options) = (fmstore::layouts::OBJ_GROUP, own);
        let mut name = obj(2, 0.0, 0.0, Some(NAME), None);
        (name.parent, name.options, name.bounds.right) = (Some(1), member, 100.0);
        vec![g, name]
    };
    assert_eq!(after_slid(&mut db, group(SLIDE_LEFT, 0)).0, 120.0);
    assert_eq!(after_slid(&mut db, group(0, SLIDE_LEFT)).0, 10.0);

    // The control after an empty field takes its place.
    let mut tabs = obj(2, 0.0, 120.0, None, None);
    (tabs.kind, tabs.options) = (fmp12::layouts::kind::TAB_CONTROL, SLIDE_LEFT);
    let mut panel = obj(3, 0.0, 0.0, None, None);
    (panel.kind, panel.parent) = (fmp12::layouts::kind::TAB_PANEL, Some(2));
    let mut inside = obj(4, 0.0, 40.0, Some(CITY), None);
    (inside.parent, inside.options) = (Some(3), SLIDE_LEFT);
    let name = left_slider(Some(NAME), None);
    let rome = |out: &Out| {
        let b = blocks(out);
        b.iter().find(|b| b.0 == "Rome").unwrap().1.left
    };
    let (_, out) = after_slid(&mut db, vec![name, tabs, panel, inside]);
    let slid = rome(&out);
    db.layouts[0].objects.iter_mut().for_each(|o| o.options = 0);
    let still = rome(&print_records(&db, &[0]).0);
    assert_eq!(still - slid, 110.0, "as far as its control");
}

/// 🔸 A blank record, to be filled in by hand, keeps its places.
#[test]
fn nothing_slides_on_a_blank_record() {
    let (mut db, r) = filled("").with_blank_record(T).unwrap();
    let mut field = left_slider(Some(NAME), None);
    field.options |= UP;
    let mut after = left_slider(None, Some("after"));
    (after.id, after.bounds.left) = (2, 120.0);
    body_only(&mut db, 100.0, vec![field, after]);
    let o = PrintOptions {
        blank: true,
        ..Default::default()
    };
    let (out, _, _) = drawn(&db, &Charts::new(), 1, &[r], &[], &Paper::letter(), &o).unwrap();
    assert_eq!(blocks(&out)[0].1.left, 36.0 + 120.0 + 1.0);
}

/// docs/SLIDING.md, "What is in the way": a hidden object is not, a group's
/// members are each for themselves, and a tab control moves with what it
/// holds.
#[test]
fn what_is_in_the_way_of_sliding_up() {
    let mut db = themed(&[("", "Rome", "")]);
    let empty = || slider(1, 4.0, Some(NAME), None);
    // The empty field takes 18 points, and 42 follow to the end of what
    // "after" keeps its distance from.
    let mut still = obj(2, 46.0, 0.0, None, Some("still"));
    assert_eq!(height_slid(&mut db, vec![empty(), still.clone()]), 60.0);
    still.hide = Some(fmp12::calc::compile("1", 0, &NoNames).unwrap().tokens);
    assert_eq!(height_slid(&mut db, vec![empty(), still]), 42.0);

    // The group's own option does nothing, its members' do.
    let group = |own, members| {
        let mut g = obj(1, 4.0, 0.0, None, None);
        (g.kind, g.options, g.bounds.bottom) = (fmstore::layouts::OBJ_GROUP, own, 64.0);
        let mut name = slider(2, 0.0, Some(NAME), None);
        let mut city = slider(3, 42.0, Some(CITY), None);
        for o in [&mut name, &mut city] {
            (o.parent, o.options) = (Some(1), members);
        }
        vec![g, name, city]
    };
    assert_eq!(height_slid(&mut db, group(UP, 0)), 60.0);
    assert_eq!(height_slid(&mut db, group(0, UP)), 42.0);

    // A tab control's members stay at their places in it, whatever their
    // options.
    let mut tabs = obj(2, 24.0, 0.0, None, None);
    (tabs.kind, tabs.options, tabs.bounds.bottom) = (fmp12::layouts::kind::TAB_CONTROL, UP, 64.0);
    let mut panel = obj(3, 0.0, 0.0, None, None);
    (panel.kind, panel.parent, panel.bounds.bottom) =
        (fmp12::layouts::kind::TAB_PANEL, Some(2), 40.0);
    let mut inside = slider(4, 20.0, Some(CITY), None);
    inside.parent = Some(3);
    assert_eq!(
        height_slid(&mut db, vec![empty(), tabs, panel, inside]),
        42.0
    );
    let rome = |db: &Database| {
        let b = blocks(&print_records(db, &[0]).0);
        b.iter().find(|b| b.0 == "Rome").unwrap().1.top
    };
    let slid = rome(&db);
    db.layouts[0].objects.iter_mut().for_each(|o| o.options = 0);
    assert_eq!(rome(&db) - slid, 18.0, "as far as its control");
}

/// A header keeps its height, and records in columns start a new row below
/// the tallest one of the row before.
#[test]
fn parts_with_objects_slid_up() {
    let names = ["1\r2\r3", "1", "", "1\r2"];
    let mut db = themed(&names.map(|name| (name, "", "")));
    let field = |top: f64| {
        let mut o = slider(top as u64, top, Some(NAME), None);
        o.bounds.bottom = top + 60.0;
        o
    };
    body_only(&mut db, 80.0, vec![field(100.0), field(10.0)]);
    let l = &mut db.layouts[0];
    l.parts = vec![part(part::HEADER, 0.0, 90.0), part(part::BODY, 90.0, 80.0)];
    let bands = |db: &Database| {
        let pages = paginate(db, &db.layouts[0], &[0, 1, 2, 3], &[], &Paper::letter());
        let bands = pages[0].bands.iter().map(|b| (b.y, b.height, b.column));
        bands.collect::<Vec<_>>()
    };
    // Three lines, one, none and two, each field 7 points higher than its
    // lines, and 10 above and below.
    let [a, b, c, d] = [3.0, 1.0, 0.0, 2.0].map(|n: f64| match n {
        0.0 => 20.0,
        n => n * LINE + 27.0,
    });
    let header = (0.0, 90.0, 0);
    let rows = [
        (90.0, a, 0),
        (90.0 + a, b, 0),
        (90.0 + a + b, c, 0),
        (90.0 + a + b + c, d, 0),
    ];
    assert_eq!(bands(&db)[..], [&[header][..], &rows].concat());
    let l = &mut db.layouts[0];
    l.columns = 2;
    l.options |= fmstore::labels::F1_COLUMNS;
    let rows = [
        (90.0, a, 0),
        (90.0, b, 1),
        (90.0 + a, c, 0),
        (90.0 + a, d, 1),
    ];
    assert_eq!(bands(&db)[..], [&[header][..], &rows].concat());
}

/// Makes field `f` a repeating one of `n` repetitions.
fn repeating(db: &mut Database, f: u32, n: u8) {
    let t = &mut db.tables[0];
    let f = t.fields.iter_mut().find(|x| x.id == f).unwrap();
    f.def.options.resize(26, 0);
    f.def.options[25] = n;
}

/// LAY-02 §2.3: a field object prints the repetitions 8.2.3 and 8.3 say, one
/// below the other in its height, no more than its field has; in a portal's
/// row too.
#[test]
fn repetitions_print() {
    let mut db = db(&PEOPLE[..1]);
    repeating(&mut db, NAME, 4);
    let set = [(2, "two"), (3, "three"), (4, "four")];
    let set = set.map(|(r, v)| (engine::rep_key(NAME, r), v.to_string()));
    db.set_values(T, 0, &set);
    let mut o = obj(1, 0.0, 0.0, Some(NAME), None);
    let printed = |db: &mut Database, o: &LayoutObject, first, n| {
        let mut o = o.clone();
        (o.field.as_mut().unwrap().2, o.repetitions) = (first, n);
        o.bounds.bottom = 60.0;
        let mut objects = vec![o];
        if objects[0].parent.is_some() {
            let mut portal = obj(2, 0.0, 0.0, None, None);
            (portal.kind, portal.bounds.bottom) = (9, 60.0);
            portal.portal = Some((T as u64, 1, 1));
            objects.insert(0, portal);
        }
        body_only(db, 60.0, objects);
        let out = print_records(db, &[0]).0;
        blocks(&out)
            .into_iter()
            .map(|b| (b.0, b.1.top))
            .collect::<Vec<_>>()
    };
    for parent in [None, Some(2)] {
        o.parent = parent;
        let all = printed(&mut db, &o, 2, 9);
        let words: Vec<&str> = all.iter().map(|b| b.0.as_str()).collect();
        assert_eq!(words, ["two", "three", "four"]);
        assert!((all[1].1 - all[0].1 - 20.0).abs() < 1e-6, "{all:?}");
        let one = printed(&mut db, &o, 3, 1);
        assert_eq!(one.len(), 1);
        assert_eq!(one[0].0, "three");
    }
}

/// LAY-11 §2.2, §2.4.1: a layout that prints in columns puts its bodies in
/// cells side by side, each clipped to its cell.
#[test]
fn bodies_print_in_columns() {
    let mut db = db(&PEOPLE);
    let mut long = obj(1, 0.0, 10.0, Some(NAME), None);
    long.bounds.right = 400.0;
    // Two rows of 360 points on a page of 720.
    body_only(&mut db, 360.0, vec![long]);
    let l = &mut db.layouts[0];
    l.columns = 3;
    l.options |= fmstore::labels::F1_COLUMNS | fmstore::labels::F1_VERTICAL;
    let cells = |db: &Database| -> Vec<(String, f64, f64)> {
        let (out, _) = print_records(db, &[0, 1, 2, 3, 4]);
        assert_eq!(out.pages.len(), 1);
        let groups = out.pages[0].groups.iter();
        let mut cells = Vec::new();
        for g in groups.filter(|g| !g.shapes.is_empty()) {
            assert!((g.bounds.right - g.bounds.left - 180.0).abs() < 1e-6);
            for s in &g.shapes {
                if let Shape::Block(b) = s {
                    let text = b.runs.iter().map(|r| r.text.as_str()).collect();
                    assert!(b.bounds.left < 30.0, "from the cell's edge");
                    cells.push((text, g.bounds.left, g.bounds.top));
                }
            }
        }
        cells
    };
    let at = |v: [(&str, f64, f64); 5]| v.map(|(s, x, y)| (s.to_string(), x, y));
    let down = [
        ("Ada", 36.0, 36.0),
        ("Bob", 36.0, 396.0),
        ("Cy", 216.0, 36.0),
        ("Di", 216.0, 396.0),
        ("Ed", 396.0, 36.0),
    ];
    assert_eq!(cells(&db), at(down));
    db.layouts[0].options &= !fmstore::labels::F1_VERTICAL;
    let across = [
        ("Ada", 36.0, 36.0),
        ("Bob", 216.0, 36.0),
        ("Cy", 396.0, 36.0),
        ("Di", 36.0, 396.0),
        ("Ed", 216.0, 396.0),
    ];
    assert_eq!(cells(&db), at(across));
}

/// Down first, a summary prints in its column too, clipped to it; the footer
/// keeps the page's width.
#[test]
fn summaries_print_in_their_column() {
    let mut db = db(&PEOPLE);
    let text = |id, top, says: &str| {
        let mut o = obj(id, top, 10.0, None, Some(says));
        o.bounds.right = 400.0;
        o
    };
    // Two records of 300 points a column, on a page of 720 with a footer.
    body_only(&mut db, 300.0, vec![obj(1, 0.0, 10.0, Some(NAME), None)]);
    let l = &mut db.layouts[0];
    l.parts
        .push(part(part::TRAILING_GRAND_SUMMARY, 300.0, 50.0));
    l.parts.push(part(part::FOOTER, 350.0, 40.0));
    l.objects.push(text(2, 300.0, "total"));
    l.objects.push(text(3, 350.0, "foot"));
    l.columns = 3;
    l.options |= fmstore::labels::F1_COLUMNS | fmstore::labels::F1_VERTICAL;
    let (out, _) = print_records(&db, &[0, 1, 2]);
    assert_eq!(out.pages.len(), 1);
    let place = |says: &str| {
        let holds =
            |s: &Shape| matches!(s, Shape::Block(b) if b.runs.iter().any(|r| r.text == says));
        let group = out.pages[0]
            .groups
            .iter()
            .find(|g| g.shapes.iter().any(holds));
        group.map(|g| (g.bounds.left, g.bounds.top, g.bounds.right - g.bounds.left))
    };
    assert_eq!(place("Cy"), Some((216.0, 36.0, 180.0)));
    assert_eq!(place("total"), Some((216.0, 336.0, 180.0)));
    assert!(
        place("foot").is_none_or(|p| p.2 > 180.0),
        "{:?}",
        place("foot")
    );
}

/// LAY-09 §2.2, §4: merge variables print; a `<<` typed before a merge field,
/// an unknown name and, in a file's text, an English symbol name stay as they
/// are; what a placeholder shows is not searched for others.
#[test]
fn placeholders_are_replaced_once() {
    let mut db = db(&[("x << {{1015}}", "Rome", "1")]);
    let v = calc::Value::text("VAL");
    db.windows.globals.insert(("$$v".into(), 1), v);
    let calc = |s: &str| fmp12::calc::compile(s, 0, &NoNames).unwrap().tokens;
    let city = fmp12::layouts::merge_ref_text(T, CITY, false);
    let mut printed = |text: &str, flags: Option<u64>, calcs: Vec<Vec<u8>>| {
        let mut o = obj(1, 0.0, 0.0, None, Some(text));
        o.bounds.right = 500.0;
        (o.text_flags, o.text_calcs) = (flags, calcs);
        body_only(&mut db, 20.0, vec![o]);
        blocks(&print_records(&db, &[0]).0)[0].0.clone()
    };
    assert_eq!(printed("V=<<$$V>>/<<$$none>>.", Some(8), vec![]), "V=VAL/.");
    let stray = format!("a << b <<{city}>>");
    assert_eq!(printed(&stray, Some(8), vec![]), "a << b Rome");
    let names = "P={{PageNumber}} {{1015}}";
    assert_eq!(printed(names, Some(8), vec![]), "P={{PageNumber}} 1");
    assert_eq!(printed("N=<<v>> <<City>>", None, vec![]), "N=<<v>> Rome");
    let made = vec![calc("\"{{1015}} <<$$v>> <<\"")];
    let after = format!("<<ƒ:1>> <<{city}>>");
    assert_eq!(printed(&after, Some(8), made), "{{1015}} <<$$v>> << Rome");
    assert_eq!(
        printed("<<Name>> <<City>>", None, vec![]),
        "x << {{1015}} Rome"
    );
}

/// PRN-02 §2.1a: on a blank record global fields and calculations are empty
/// too.
#[test]
fn a_blank_record_shows_no_global_nor_calculation() {
    const G: u32 = 5;
    const C: u32 = 6;
    let mut db = db(&[]);
    let mut global = field(G, "gCompany", 1, 1);
    let def = global.def.definition();
    global.def.options = def.with_options(def.options().with_global(true)).0.to_vec();
    let mut made = field(C, "Made", 2, 1);
    made.calc = Some("\"made\"".into());
    db.tables[0].fields.extend([global, made]);
    db.tables[0].globals.insert(G, "Acme".into());
    let (db, r) = db.with_blank_record(T).unwrap();
    let mut db = db;
    let objects = vec![
        obj(1, 0.0, 0.0, Some(G), None),
        obj(2, 20.0, 0.0, Some(C), None),
        obj(3, 40.0, 0.0, None, Some("Label")),
    ];
    body_only(&mut db, 60.0, objects);
    let shown = |blank| {
        let o = PrintOptions {
            blank,
            ..Default::default()
        };
        let (out, _, _) = drawn(&db, &Charts::new(), 1, &[r], &[], &Paper::letter(), &o).unwrap();
        let mut words: Vec<String> = blocks(&out).into_iter().map(|b| b.0).collect();
        words.sort();
        words
    };
    assert_eq!(shown(false), ["Acme", "Label", "made"]);
    assert_eq!(shown(true), ["Label"]);
}

/// PRN-02 §2.1a: the plain boxes and lines of a blank record have square
/// ends, and are those of a field with conditional formatting too.
#[test]
fn blank_boxes_are_plain() {
    let mut db = db(&PEOPLE[..1]);
    db.themes = vec![fmp12::theme::Theme::default()];
    let mut o = obj(1, 0.0, 0.0, Some(NAME), None);
    let pt = fmp12::theme::Length {
        value: 6.0,
        unit: fmp12::theme::Unit::Pt,
    };
    for corner in 0..4 {
        o.style_raw = fmp12::theme::with_local_prop(
            &o.style_raw,
            fmp12::theme::SELF,
            fmp12::theme::NORMAL,
            fmp12::theme::prop::BORDER_RADIUS + corner,
            Some(&fmp12::theme::Value::Pair(pt, pt)),
        );
    }
    o.conditions = vec![Default::default()];
    body_only(&mut db, 20.0, vec![o]);
    for appearance in [Appearance::Boxes, Appearance::Underlines] {
        let o = PrintOptions {
            appearance,
            ..Default::default()
        };
        let (out, _, _) = drawn(&db, &Charts::new(), 1, &[0], &[], &Paper::letter(), &o).unwrap();
        let shapes = out.pages[0].groups.iter().flat_map(|g| &g.shapes);
        let wide = shapes
            .filter(|s| (s.bounds().right - s.bounds().left - 120.0).abs() < 0.6)
            .collect::<Vec<_>>();
        let want = |s: &&&Shape| match appearance {
            Appearance::Boxes => matches!(
                s,
                Shape::Path {
                    geometry: Geometry::Rect { radius: 0.0 },
                    fill: Some([1.0, 1.0, 1.0]),
                    stroke: Some(_),
                    ..
                }
            ),
            _ => matches!(
                s,
                Shape::Path {
                    geometry: Geometry::Line,
                    ..
                }
            ),
        };
        assert_eq!(wide.iter().filter(want).count(), 1, "{wide:?}");
    }
}

/// PRN-02 §2.8.5, F16: the baselines of a wrapped 12 pt value are 12, 27, 42…
/// below its text box's top (Arial; another face is within a point).
#[test]
fn f16_first_baseline_of_several_lines() {
    let mut out = Out::default();
    out.page(&Paper::letter());
    let lk = look::Look {
        font_size: 12.0,
        family: Some("arial,sans-serif".into()),
        padding: [0.0; 4],
        valign: 0,
        ..Default::default()
    };
    out.text(&lk, (0.0, 100.0, 160.0, 80.0), "one\rtwo\rthree");
    let base = |b: &(String, PdfBounds, [f64; 3])| b.1.top - 100.0 + out.fonts[0].ascent * 12.0;
    let bases: Vec<f64> = blocks(&out).iter().map(base).collect();
    let want = if cfg!(target_os = "macos") {
        [11.0, 25.0, 39.0]
    } else {
        [12.0, 27.0, 42.0]
    };
    for (b, want) in bases.iter().zip(want) {
        assert!((b - want).abs() < 1.0, "{bases:?}");
        assert!((b - b.round()).abs() < 1e-6, "{bases:?}");
    }
    assert_eq!(bases.len(), 3);
}

/// PRN-02 §2.3: the page starts with a clip to the printable area.
#[test]
fn pages_are_clipped_to_the_printable_area() {
    let db = db(&PEOPLE);
    let paper = Paper {
        margins: [12.0, 13.0, 14.0, 15.0],
        ..Paper::a4()
    };
    let (bytes, _) = pdf(&db, &Charts::new(), 1, &[0], &[], &paper, None).unwrap();
    let page = page_views(&bytes).concat();
    let clip: Vec<&str> = page.lines().filter(|l| !l.is_empty()).take(6).collect();
    let clip = clip.join(" ");
    assert!(
        clip.contains("15 12 m") && clip.contains("582 828 l"),
        "{clip}"
    );
}

/// LAY-05 §2.2: the second value of « is between » is read in the field's
/// type and the file's formats, as the first one is.
#[test]
fn between_reads_its_second_value_by_type() {
    let mut db = db(&[("Ada", "Rome", "10")]);
    db.tables[0].fields.push(field(5, "At", 1, 4));
    db.locale.elements = Some(calc::value::preset(24));
    let holds = |ty, first: &str, second: &str, v: calc::Value| {
        let k = fmp12::layouts::Condition {
            op: fmp12::layouts::op::BETWEEN,
            value1: first.into(),
            value2: second.into(),
            ..Default::default()
        };
        // (Its operand, as FileMaker stores it.)
        let k = fmp12::layouts::Condition {
            calc: Some(fmp12::calc::compile(first, 0, &NoNames).unwrap().tokens),
            ..k
        };
        let c = objects::Context {
            table: T,
            to: T,
            record: Some(0),
            found: None,
        };
        objects::holds(&db, &k, &v, Some(ty), c)
    };
    use fmp12::schema::DataType::{Number, Text, Time};
    let n = |s: &str| db.eval_source(s, T, T, None);
    assert!(!holds(Number, "1.5", "5,5", n("10")));
    assert!(holds(Number, "1.5", "5,5", n("5")));
    let at = |s: &str| db.eval_source(s, T, T, None);
    let early = "Time ( 2 ; 0 ; 0 )";
    assert!(holds(Time, early, "10:30:00", at("Time ( 9 ; 0 ; 0 )")));
    assert!(!holds(Time, early, "10:30:00", at("Time ( 23 ; 0 ; 0 )")));
    assert!(holds(Text, "\"a\"", "10", calc::Value::text("a")) == ("a" <= "10"));
}

/// Avery 5160 on US Letter, as FileMaker 26 prints it for 40 people: three
/// columns of nine, down first, 198 points apart (header field 10), labels
/// of 72 points with the address in the middle.
#[test]
fn avery_5160_labels() {
    use fmstore::labels::{F1_COLUMNS, F1_VERTICAL, LabelFormat, label_plan};
    let names: Vec<String> = (1..=40).map(|i| format!("Name{i}")).collect();
    let rows: Vec<_> = names.iter().map(|n| (n.as_str(), "Rome", "1")).collect();
    let mut db = db(&rows);
    let plan = label_plan(&LabelFormat::custom(3, 6.985, 2.54, None));
    let mut o = obj(1, 0.0, 0.0, None, Some("<<Name>>\r<<City>>"));
    let b = plan.bounds;
    o.bounds = Bounds {
        top: b.top,
        left: b.left,
        bottom: b.bottom,
        right: b.right,
    };
    let centre = Some(fmp12::theme::Value::Enum(1));
    o.style_raw = fmp12::theme::with_local_prop(
        &fmp12::theme::with_object_type(&[], 70),
        fmp12::theme::SELF,
        fmp12::theme::NORMAL,
        fmp12::theme::prop::VERTICAL_ALIGN,
        centre.as_ref(),
    );
    db.themes = vec![fmp12::theme::Theme::default()];
    let l = &mut db.layouts[0];
    let parts = plan.parts.iter();
    l.parts = parts
        .map(|p| part(p.kind().unwrap(), p.top().unwrap(), p.height().unwrap()))
        .collect();
    l.objects = vec![o];
    l.width = plan.stored.layout_width;
    l.options |= F1_COLUMNS | F1_VERTICAL;
    l.columns = plan.stored.columns.into();
    l.column_width = plan.stored.column_width;
    let paper = Paper::letter().with_margins(12.0);
    let found: Vec<usize> = (0..40).collect();
    let print = PrintOptions::default();
    let (out, _, n) = drawn(&db, &Charts::new(), 1, &found, &[], &paper, &print).unwrap();
    assert_eq!(n, 2);
    let mut seen = 0;
    for page in &out.pages {
        let labels = page.groups.iter().filter(|g| !g.shapes.is_empty());
        for (i, g) in labels.enumerate() {
            let at = |k: usize| k as f64;
            let (x, y) = (12.0 + 198.0 * at(i / 9), 72.0 + 72.0 * at(i % 9));
            assert_eq!((g.bounds.left, g.bounds.top), (x, y), "label {i}");
            assert_eq!(g.bounds.bottom - g.bounds.top, 72.0);
            // The last column ends at the printable area's edge.
            assert_eq!(g.bounds.right, (x + 198.0).min(600.0));
            let lines = g.shapes.iter().filter_map(|s| match s {
                Shape::Block(b) => Some((b.runs[0].text.as_str(), b.bounds.top)),
                _ => None,
            });
            let lines: Vec<_> = lines.collect();
            assert_eq!([lines[0].0, lines[1].0], [&names[seen], "Rome"]);
            let middle = (lines[0].1 + lines[1].1 + 15.0) / 2.0;
            assert!((middle - 36.0).abs() < 2.0, "{lines:?}");
            seen += 1;
        }
    }
    assert_eq!(seen, 40, "each once");
}

/// A line centred in a box lower than it begins above the box: at the top of
/// a label or of a cut body it is still written.
#[test]
fn a_line_above_its_cell_is_written() {
    let mut db = db(&PEOPLE);
    let mut o = obj(1, 0.0, 0.0, None, Some("Label"));
    o.kind = 14;
    o.bounds.bottom = 8.0;
    body_only(&mut db, 72.0, vec![o]);
    let l = &mut db.layouts[0];
    (l.columns, l.column_width) = (2, 200.0);
    l.options |= fmstore::labels::F1_COLUMNS;
    let (out, page) = print_records(&db, &[0, 1]);
    let tops: Vec<f64> = blocks(&out).iter().map(|b| b.1.top).collect();
    assert!(tops.len() == 2 && tops.iter().all(|t| *t < 0.0), "{tops:?}");
    assert_eq!(page.matches("(Label) Tj").count(), 2);
}

/// A font as tall as its line keeps its first baseline at or below the box's
/// top, so that no line goes to the page before its own (PRN-01 PR14; on a
/// Mac `fp::Group::lines` sees to that).
#[cfg(not(target_os = "macos"))]
#[test]
fn several_lines_never_start_above_their_box() {
    let mut out = Out::default();
    out.page(&Paper::letter());
    let lk = Look {
        padding: [0.0; 4],
        valign: 0,
        ..Default::default()
    };
    out.text(&lk, (0.0, 0.0, 200.0, 100.0), "x");
    for f in &mut out.fonts {
        (f.ascent, f.descent) = (1.03, 0.3);
    }
    out.pages.clear();
    out.page(&Paper::letter());
    for size in 8..40 {
        let lk = Look {
            font_size: size as f32,
            ..lk.clone()
        };
        out.text(&lk, (0.0, 0.0, 200.0, 900.0), "one\rtwo");
    }
    let tops = blocks(&out).into_iter().map(|b| b.1.top);
    assert!(tops.clone().count() == 64 && tops.clone().all(|t| t >= 0.0));
}

/// LAY-11 §2.4: damaged column settings lose no record and end.
#[test]
fn damaged_columns_print() {
    let mut db = db(&PEOPLE);
    let o = obj(1, 0.0, 0.0, Some(NAME), None);
    body_only(&mut db, 300.0, vec![o]);
    db.layouts[0].options |= fmstore::labels::F1_COLUMNS;
    for vertical in [0, fmstore::labels::F1_VERTICAL] {
        db.layouts[0].options |= vertical;
        for (n, width) in [
            (0, 0.0),
            (1, f64::NAN),
            (3, -1.0),
            (3, f64::INFINITY),
            (3, 1e300),
            (u64::MAX, 0.0),
        ] {
            (db.layouts[0].columns, db.layouts[0].column_width) = (n, width);
            for h in [0.0, 300.0, 5000.0] {
                db.layouts[0].parts[0].height = h;
                let pages = paginate(&db, &db.layouts[0], &[0, 1, 2, 3, 4], &[], &Paper::letter());
                let bands = pages.iter().flat_map(|p| &p.bands);
                let mut records: Vec<_> = bands.filter_map(|b| b.record).collect();
                records.dedup();
                assert_eq!(records, [0, 1, 2, 3, 4], "{n} {width} {h}");
                let (_, page) = print_records(&db, &[0, 1, 2, 3, 4]);
                assert!(!page.contains("inf") && !page.contains("NaN"));
            }
        }
    }
}

/// A number too long for its field prints as "?", not as its first digits
/// (FileMaker Pro 26.0.1). A text breaks into lines.
#[test]
fn a_number_too_long_for_its_field() {
    let mut db = db(&[("12345678", "Oslo", "12345678")]);
    let wide = |id, f, width| {
        let mut o = obj(id, 30.0 * id as f64, 10.0, Some(f), None);
        o.bounds.right = o.bounds.left + width;
        o
    };
    let objects = vec![
        wide(1, AMOUNT, 200.0),
        wide(2, AMOUNT, 40.0),
        wide(3, NAME, 40.0),
    ];
    body_only(&mut db, 200.0, objects);
    let (out, _) = print_records(&db, &[0]);
    let texts: Vec<String> = blocks(&out).into_iter().map(|b| b.0).collect();
    let times = |s: &str| texts.iter().filter(|t| *t == s).count();
    assert_eq!(["12345678", "?"].map(times), [1; 2], "{texts:?}");
    // (How many digits a line takes depends on the system's font.)
    let lines = texts.iter().filter(|t| *t != "12345678" && *t != "?");
    let digits: Vec<usize> = lines.map(String::len).collect();
    assert!(
        digits.len() > 1 && digits.iter().sum::<usize>() == 8,
        "{texts:?}"
    );
}
