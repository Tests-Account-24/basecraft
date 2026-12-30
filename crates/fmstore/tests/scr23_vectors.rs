//! SCR-23 v1.0 §3 (P01–P16), the §2.2 storage, the §2.5 errors and
//! alerts and the §2.6 file form, through [`fmstore::pdfsteps`] and
//! [`fmstore::runtime`] on a synthetic file `s23` with an in-memory file
//! system that knows folders.
//!
//! The sources p0 (6 pages: 3 written, 3 appended by an incremental
//! update), p4 and p5 (1 page each) are written by PRN-02's writer with a
//! tiny synthetic TrueType font. Every PDF written is re-read with
//! [`fmstore::pdf::PdfReader`]. Each step runs as its own script (the PDF
//! outlives the script, §2.3), with error capture on unless the vector is
//! about alerts. Run with `--nocapture` for the summary.
#![allow(clippy::panic)]

mod common;

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

use cal01::Value;
use common::Tally;
use fmstore::header::Header;
use fmstore::layouts::Bounds;
use fmstore::occurrences::SourcePath;
use fmstore::paginate::PageSetup;
use fmstore::pdf::{
    CREATOR, Font, Group, PdfDate, PdfObj, PdfOptions, PdfPage, PdfReader, Shape, append_pdf,
    lookup, write_pdf,
};
use fmstore::pdfsteps::{
    self, APPEND_TO_PDF, CANCEL_PDF, CLOSE_PDF, CREATE_PDF, CloseTarget, CreateOptions, OPEN_PDF,
    PRINT_PDF, PdfAction, PdfSource, PdfStep,
};
use fmstore::runtime::{Calc, FileSystem, Now, Runtime};
use fmstore::scripts::{
    self, Part, ScriptDef, Step, create_script, read_scripts, set_error_capture,
};
use fmstore::tables::{Author, create_table};
use fmstore::tree::build_items;
use fmstore::update::Layout;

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

// ------------------------------------------------------------ the font (as PRN-02's test)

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

/// .notdef 0, ASCII 0x20–0x7E → 1–95 (space empty).
fn synthetic_font() -> Vec<u8> {
    let mut glyf = vec![];
    let mut loca = vec![];
    for g in 0..GLYPHS {
        loca.extend((glyf.len() as u32).to_be_bytes());
        if g != 1 {
            glyf.extend(square(50, 0, 50 + 4 * (g as i16 % 100), 700));
        }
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
    let segs: [(u16, u16, u16); 2] = [(0x20, 0x7E, 1u16.wrapping_sub(0x20)), (0xFFFF, 0xFFFF, 1)];
    let mut f4 = vec![];
    for v in [4u16, 0, 0, 4, 4, 1, 0] {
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

// ------------------------------------------------------------ sources

fn page(text: &str) -> PdfPage {
    let b = Bounds {
        top: 0.0,
        left: 0.0,
        bottom: 40.0,
        right: 300.0,
    };
    PdfPage {
        groups: vec![Group {
            bounds: b,
            shapes: vec![Shape::Text {
                bounds: b,
                text: text.into(),
                font: 0,
                size: 12.0,
                rgb: [0.0; 3],
            }],
            cut: None,
            starts: true,
        }],
    }
}

fn pages(prefix: &str, from: usize, n: usize) -> Vec<PdfPage> {
    (from..from + n)
        .map(|i| page(&format!("{prefix}-{i}")))
        .collect()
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

/// A PRN-02 file of `n` pages, plus `more` appended by an update.
fn source(font: &[u8], prefix: &str, n: usize, more: usize) -> Vec<u8> {
    let f = [Font {
        name: "Synth",
        family: "Synth",
        data: font,
    }];
    let s = PageSetup::default();
    let p = ok(write_pdf(&pages(prefix, 1, n), &s, &f, &opts()));
    if more == 0 {
        return p;
    }
    ok(append_pdf(&p, &pages(prefix, n + 1, more), &s, &f, &opts()))
}

// ------------------------------------------------------------ reading

fn leaves(rd: &PdfReader, n: u32, out: &mut Vec<u32>) {
    let node = some(rd.object(n), "page tree node");
    if node.get("Type").and_then(PdfObj::name) == Some("Page") {
        out.push(n);
        return;
    }
    if let Some(PdfObj::Array(kids)) = node.get("Kids") {
        for k in kids {
            leaves(rd, some(k.reference(), "kid"), out);
        }
    }
}

fn page_list(rd: &PdfReader) -> Vec<u32> {
    let root = some(rd.get("Root").and_then(PdfObj::reference), "Root");
    let cat = some(rd.object(root), "catalog");
    let mut out = vec![];
    leaves(
        rd,
        some(cat.get("Pages").and_then(PdfObj::reference), "Pages"),
        &mut out,
    );
    out
}

/// Each page's decoded content stream, in order.
fn contents(pdf: &[u8]) -> Vec<Vec<u8>> {
    let rd = some(PdfReader::parse(pdf), "readable PDF");
    page_list(&rd)
        .into_iter()
        .map(|p| {
            let pg = some(rd.object(p), "page");
            let c = some(rd.resolve(some(pg.get("Contents"), "Contents")), "content");
            some(c.decoded(), "decoded content")
        })
        .collect()
}

/// The font objects the pages use (resolved through `/Resources`).
fn fonts_used(pdf: &[u8]) -> BTreeSet<u32> {
    let rd = some(PdfReader::parse(pdf), "readable PDF");
    let mut out = BTreeSet::new();
    for p in page_list(&rd) {
        let pg = some(rd.object(p), "page");
        let res = some(rd.resolve(some(pg.get("Resources"), "Resources")), "res");
        if let Some(f) = res.get("Font").and_then(|f| rd.resolve(f))
            && let Some(d) = f.dict()
        {
            out.extend(d.iter().filter_map(|(_, v)| v.reference()));
        }
    }
    out
}

fn info(pdf: &[u8]) -> Vec<(String, PdfObj)> {
    let rd = some(PdfReader::parse(pdf), "readable PDF");
    let i = some(rd.get("Info").and_then(|i| rd.resolve(i)), "Info");
    some(i.dict(), "Info dict").to_vec()
}

fn str_of(d: &[(String, PdfObj)], k: &str) -> Option<String> {
    match lookup(d, k) {
        Some(PdfObj::Str(s)) => Some(String::from_utf8_lossy(s).into_owned()),
        _ => None,
    }
}

fn pdf_id(pdf: &[u8]) -> (Vec<u8>, Vec<u8>) {
    let rd = some(PdfReader::parse(pdf), "readable PDF");
    match rd.get("ID") {
        Some(PdfObj::Array(a)) => match (a.first(), a.get(1)) {
            (Some(PdfObj::Str(x)), Some(PdfObj::Str(y))) => (x.clone(), y.clone()),
            _ => panic!("ID"),
        },
        _ => panic!("no ID"),
    }
}

fn find(h: &[u8], n: &[u8]) -> bool {
    h.windows(n.len()).any(|w| w == n)
}

/// §2.6 form checks shared by every file Close writes.
fn form(t: &mut Tally, label: &str, pdf: &[u8], version: &str) {
    let head = [
        format!("%PDF-{version}\r\n%").as_bytes(),
        &[0xA1, 0xB3, 0xC5, 0xD7],
        b"\r\n1 0 obj\r\n<<",
    ]
    .concat();
    t.check(&format!("{label} header"), pdf.starts_with(&head), || {
        String::from_utf8_lossy(&pdf[..40.min(pdf.len())]).into_owned()
    });
    let Some(rd) = PdfReader::parse(pdf) else {
        t.check(&format!("{label} readable"), false, String::new);
        return;
    };
    // Every object reads back at its xref offset, in number order.
    let offs: Vec<usize> = rd.xref.values().copied().collect();
    let all = rd.xref.keys().all(|&n| rd.object(n).is_some());
    t.check(
        &format!("{label} xref"),
        all && offs.windows(2).all(|w| w[0] < w[1]) && rd.xref.keys().take(3).eq([1, 2, 3].iter()),
        || format!("{:?}", rd.xref),
    );
    // Direct lengths, no indirect one.
    let direct = rd.xref.keys().all(|&n| match rd.object(n) {
        Some(PdfObj::Stream(d, raw)) => {
            matches!(lookup(&d, "Length"), Some(PdfObj::Num(v)) if *v as usize == raw.len())
        }
        _ => true,
    });
    t.check(&format!("{label} direct lengths"), direct, String::new);
    t.check(
        &format!("{label} no incremental update"),
        pdf.windows(5).filter(|w| w == b"%%EOF").count() == 1 && !find(pdf, b"/Prev"),
        String::new,
    );
    let root = rd.get("Root").and_then(PdfObj::reference);
    let inf = rd.get("Info").and_then(PdfObj::reference);
    t.check(
        &format!("{label} catalog 1, info 3"),
        root == Some(1) && inf == Some(3),
        || format!("{root:?} {inf:?}"),
    );
    let pages = rd.object(2);
    t.check(
        &format!("{label} pages 2"),
        pages
            .as_ref()
            .and_then(|p| p.get("Type"))
            .and_then(PdfObj::name)
            == Some("Pages"),
        String::new,
    );
}

// ------------------------------------------------------------ the runtime

/// Files by path and the folders that exist.
#[derive(Default)]
struct DirFs {
    files: BTreeMap<PathBuf, Vec<u8>>,
    dirs: BTreeSet<PathBuf>,
}

impl FileSystem for DirFs {
    fn is_file(&self, path: &Path) -> bool {
        self.files.contains_key(path)
    }
    fn read(&self, path: &Path) -> Option<Vec<u8>> {
        self.files.get(path).cloned()
    }
    fn write(&mut self, path: &Path, data: &[u8]) -> bool {
        if !path.parent().is_some_and(|d| self.dirs.contains(d)) {
            return false;
        }
        self.files.insert(path.to_path_buf(), data.to_vec());
        true
    }
    fn create_dir_all(&mut self, path: &Path) -> bool {
        for a in path.ancestors() {
            self.dirs.insert(a.to_path_buf());
        }
        true
    }
}

struct Lit;

fn text(v: &Value) -> String {
    v.to_text(fmlocale::fr_fr())
}

impl Calc for Lit {
    fn eval(&mut self, f: &scripts::Calc, rt: &mut Runtime) -> Result<Value, u16> {
        let s = String::from_utf8_lossy(&f.source);
        if s.starts_with('$') {
            return Ok(rt.variable(&s, 1));
        }
        Ok(Value::Text(s.trim_matches('"').to_string()))
    }
    fn text(&self, v: &Value) -> String {
        text(v)
    }
    fn truth(&self, v: &Value) -> bool {
        !text(v).is_empty() && text(v) != "0"
    }
}

fn step(code: u16, flags: u16) -> Step {
    Step {
        code,
        enabled: true,
        flags,
        ..Step::default()
    }
}

/// Part `0000` key `82`: `line` as a path list.
fn on_path(code: u16, flags: u16, line: &str) -> Step {
    let mut s = step(code, flags);
    s.parts.insert(
        0,
        Part {
            paths: Some(vec![SourcePath::parse(line)]),
            ..Part::default()
        },
    );
    s
}

/// A variable *Source* / *Cible* (part `0020`).
fn on_var(mut s: Step, var: &str) -> Step {
    s.reference = Some(scripts::ObjRef::Variable);
    s.repetition = 1;
    s.parts.insert(
        scripts::TARGET_PART,
        Part {
            name: Some(var.into()),
            ..Part::default()
        },
    );
    s
}

fn create() -> Step {
    step(CREATE_PDF, 0)
}
fn cancel() -> Step {
    step(CANCEL_PDF, 0)
}
fn append(f: &str) -> Step {
    on_path(APPEND_TO_PDF, 0, f)
}
fn open(f: &str) -> Step {
    on_path(OPEN_PDF, 0, f)
}
fn close(f: &str) -> Step {
    on_path(CLOSE_PDF, 0, f)
}
fn close_dirs(f: &str) -> Step {
    on_path(CLOSE_PDF, 0x0200, f)
}
/// *Fermer le PDF* to `var`, *Nom de fichier* `name` (part `0001`).
fn close_var(var: &str, name: &str) -> Step {
    let mut s = on_var(step(CLOSE_PDF, 0), var);
    s.parts.insert(
        1,
        Part {
            calc: Some(scripts::Calc {
                source: name.as_bytes().to_vec(),
                exec: name.as_bytes().to_vec(),
            }),
            ..Part::default()
        },
    );
    s
}

// ------------------------------------------------------------ §2.2

const XML_CREATE: &str = r#"<Step enable="True" id="243" name="Créer un PDF"><DisableStepCollapsed state="False"></DisableStepCollapsed><Restore state="False"></Restore><CreatePDFFile><Document><Pages AllPages="True"><NumberFrom><Calculation><![CDATA[1]]></Calculation></NumberFrom><PageRange><From><Calculation><![CDATA[1]]></Calculation></From><To><Calculation><![CDATA[1]]></Calculation></To></PageRange></Pages></Document><Security allowScreenReader="True" enableCopying="True" controlEditing="AnyExceptExtractingPages" controlPrinting="HighResolution" requireControlEditPassword="False" requireOpenPassword="False"></Security><View magnification="100" pageLayout="SinglePage" show="PagesPanelAndPage"></View></CreatePDFFile></Step>"#;
const XML_APPEND_FILE: &str = r#"<Step enable="True" id="244" name="Ajouter au PDF"><Option state="False"></Option><DisableStepCollapsed state="False"></DisableStepCollapsed><UniversalPathList>file:p0.pdf</UniversalPathList><AppendPDFFile><PDFSaveType>File</PDFSaveType></AppendPDFFile></Step>"#;
const XML_APPEND_TARGET: &str = r#"<Step enable="True" id="244" name="Ajouter au PDF"><Option state="False"></Option><DisableStepCollapsed state="False"></DisableStepCollapsed><Text></Text><Field>$v</Field><AppendPDFFile><PDFSaveType>Target</PDFSaveType></AppendPDFFile></Step>"#;
const XML_CLOSE_FILE: &str = r#"<Step enable="True" id="245" name="Fermer le PDF"><CreateDirectories state="False"></CreateDirectories><DisableStepCollapsed state="False"></DisableStepCollapsed><AutoOpen state="False"></AutoOpen><CreateEmail state="False"></CreateEmail><UniversalPathList>$f</UniversalPathList><ClosePDFFile><PDFSaveType>File</PDFSaveType></ClosePDFFile></Step>"#;
const XML_CLOSE_TARGET: &str = r#"<Step enable="True" id="245" name="Fermer le PDF"><CreateDirectories state="False"></CreateDirectories><DisableStepCollapsed state="False"></DisableStepCollapsed><AutoOpen state="False"></AutoOpen><CreateEmail state="False"></CreateEmail><UniversalPathList>$f</UniversalPathList><Text></Text><Field>$v</Field><ClosePDFFile><PDFSaveType>Target</PDFSaveType><PDFName><Calculation><![CDATA["nom.pdf"]]></Calculation></PDFName></ClosePDFFile></Step>"#;
const XML_CANCEL: &str = r#"<Step enable="True" id="247" name="Annuler le PDF"><DisableStepCollapsed state="False"></DisableStepCollapsed></Step>"#;
const XML_PRINT: &str = r#"<Step enable="True" id="242" name="Imprimer le PDF"><NoInteract state="True"></NoInteract><Option state="False"></Option><UsePrintOptionsFromEnabled state="False"></UsePrintOptionsFromEnabled><SavePrintOptionsToEnabled state="False"></SavePrintOptionsToEnabled><DisableStepCollapsed state="False"></DisableStepCollapsed><Restore state="False"></Restore></Step>"#;

fn storage(t: &mut Tally) {
    let open_xml = XML_APPEND_FILE
        .replace(
            "id=\"244\" name=\"Ajouter au PDF\"",
            "id=\"246\" name=\"Ouvrir un PDF\"",
        )
        .replace("AppendPDFFile", "OpenPDFFile");
    let target = || PdfSource::Target {
        text: String::new(),
        field: "$v".into(),
    };
    let cases: Vec<(&str, String, PdfAction)> = vec![
        (
            "create",
            XML_CREATE.into(),
            PdfAction::Create {
                restore: false,
                options: CreateOptions::default(),
            },
        ),
        (
            "append file",
            XML_APPEND_FILE.into(),
            PdfAction::Append {
                option: false,
                source: PdfSource::File("file:p0.pdf".into()),
            },
        ),
        (
            "append target",
            XML_APPEND_TARGET.into(),
            PdfAction::Append {
                option: false,
                source: target(),
            },
        ),
        (
            "open file",
            open_xml.clone(),
            PdfAction::Open {
                option: false,
                source: PdfSource::File("file:p0.pdf".into()),
            },
        ),
        (
            "close file",
            XML_CLOSE_FILE.into(),
            PdfAction::Close {
                create_directories: false,
                auto_open: false,
                create_email: false,
                paths: "$f".into(),
                target: None,
            },
        ),
        (
            "close target keeps the path list",
            XML_CLOSE_TARGET.into(),
            PdfAction::Close {
                create_directories: false,
                auto_open: false,
                create_email: false,
                paths: "$f".into(),
                target: Some(CloseTarget {
                    text: String::new(),
                    field: "$v".into(),
                    name: "\"nom.pdf\"".into(),
                }),
            },
        ),
        ("cancel", XML_CANCEL.into(), PdfAction::Cancel),
        (
            "print defaults",
            XML_PRINT.into(),
            PdfAction::Print {
                no_interact: true,
                option: false,
                use_print_options_from: false,
                save_print_options_to: false,
                restore: false,
            },
        ),
    ];
    for (id, xml, action) in cases {
        let parsed = PdfStep::from_xml(&xml);
        let want = PdfStep::new(action);
        t.check(
            &format!("§2.2 read {id}"),
            parsed.as_ref() == Some(&want),
            || format!("{parsed:?}"),
        );
        t.check(&format!("§2.2 write {id}"), want.to_xml() == xml, || {
            want.to_xml()
        });
    }
    // Only `Target` is a target; anything else becomes `File`.
    for other in ["Variable", "Container", "Field", "Memory"] {
        let xml = XML_APPEND_TARGET.replace(">Target<", &format!(">{other}<"));
        let p = PdfStep::from_xml(&xml);
        t.check(
            &format!("§2.2 PDFSaveType {other} → File"),
            matches!(
                p.map(|s| s.action),
                Some(PdfAction::Append {
                    source: PdfSource::File(_),
                    ..
                })
            ),
            String::new,
        );
    }
    // Observed View values survive a round trip.
    let view = XML_CREATE
        .replace("magnification=\"100\"", "magnification=\"50\"")
        .replace("SinglePage", "ContinuousFacing")
        .replace("PagesPanelAndPage", "PageOnly");
    let p = PdfStep::from_xml(&view);
    t.check(
        "§2.2 View values",
        p.as_ref().map(PdfStep::to_xml).as_deref() == Some(view.as_str())
            && matches!(&p.map(|s| s.action), Some(PdfAction::Create { options, .. })
                if options.magnification == "50" && options.page_layout == "ContinuousFacing"
                    && options.show == "PageOnly"),
        String::new,
    );
    let disabled = XML_CANCEL.replace("enable=\"True\"", "enable=\"False\"");
    t.check(
        "§2.2 disabled step",
        PdfStep::from_xml(&disabled).is_some_and(|s| !s.enabled && s.to_xml() == disabled),
        String::new,
    );
    // §2.1 codes and names.
    let all = [
        (PRINT_PDF, 242, "Imprimer le PDF", XML_PRINT),
        (CREATE_PDF, 243, "Créer un PDF", XML_CREATE),
        (APPEND_TO_PDF, 244, "Ajouter au PDF", XML_APPEND_FILE),
        (CLOSE_PDF, 245, "Fermer le PDF", XML_CLOSE_FILE),
        (OPEN_PDF, 246, "Ouvrir un PDF", open_xml.as_str()),
        (CANCEL_PDF, 247, "Annuler le PDF", XML_CANCEL),
    ];
    for (c, n, name, xml) in all {
        let s = PdfStep::from_xml(xml);
        t.check(
            &format!("§2.1 {name} = {n}"),
            c == n && s.as_ref().map(PdfStep::code) == Some(n) && s.map(|s| s.name()) == Some(name),
            String::new,
        );
    }
}

// ------------------------------------------------------------ the test

#[test]
fn scr23_vectors() {
    let mut t = Tally::default();
    storage(&mut t);

    let font = synthetic_font();
    let p0 = source(&font, "P0", 3, 3);
    let p4 = source(&font, "P4", 1, 0);
    let p5 = source(&font, "P5", 1, 0);
    t.check("p0 has 6 pages", contents(&p0).len() == 6, String::new);

    // (label, step, error capture, expected error).
    let plan: Vec<(&str, Step, bool, u16)> = vec![
        ("P01 cancel", cancel(), true, 0),
        ("P02 append", append("p0.pdf"), true, 829),
        ("P03 close", close("f.pdf"), true, 5),
        ("P04 create", create(), true, 0),
        ("P04 create again", create(), true, 833),
        ("P04 cancel", cancel(), true, 0),
        ("P05 create", create(), true, 0),
        ("P05 append p0", append("p0.pdf"), true, 0),
        ("P05 append p4", append("p4.pdf"), true, 0),
        ("P05 append t.txt", append("t.txt"), true, 830),
        ("P05 append nope", append("nope.pdf"), true, 100),
        ("P05 close a", close("a.pdf"), true, 0),
        ("P06 open p0", open("p0.pdf"), true, 0),
        ("P06 append p5", append("p5.pdf"), true, 0),
        ("P06 open p4", open("p4.pdf"), true, 833),
        ("P06 close b", close("b.pdf"), true, 0),
        ("P07 create", create(), true, 0),
        ("P07 cancel", cancel(), true, 0),
        ("P07 close g", close("g.pdf"), true, 5),
        ("P08 open nope", open("nope.pdf"), true, 100),
        ("P08 open t.txt", open("t.txt"), true, 830),
        ("P08 nothing open", close("h.pdf"), true, 5),
        ("P09 create", create(), true, 0),
        ("P09 close e", close("e.pdf"), true, 0),
        ("P10 create", create(), true, 0),
        ("P10 append p4", append("p4.pdf"), true, 0),
        ("P10 close $$v", close_var("$$v", "\"nom.pdf\""), true, 0),
        ("P11 create", create(), true, 0),
        (
            "P11 append $$v",
            on_var(step(APPEND_TO_PDF, 0), "$$v"),
            true,
            0,
        ),
        ("P11 append p5", append("p5.pdf"), true, 0),
        ("P11 close i", close("i.pdf"), true, 0),
        ("P12 create", create(), true, 0),
        // (Save Records as PDF c.pdf here, below.)
        ("P12 close d", close("d.pdf"), true, 0),
        ("P13 create", create(), true, 0),
        ("P13 append p4", append("p4.pdf"), true, 0),
        ("P13 close a", close("a.pdf"), true, 0),
        ("P14 create", create(), true, 0),
        ("P14 close sub/x no", close("file:sub/x.pdf"), true, 800),
        ("P14 still open", create(), true, 833),
        ("P14 close sub/x yes", close_dirs("file:sub/x.pdf"), true, 0),
        ("P15 create", create(), true, 0),
        (
            "P15 append empty",
            on_var(step(APPEND_TO_PDF, 0), "$$empty"),
            true,
            3,
        ),
        ("P15 cancel", cancel(), true, 0),
        ("P16 script 1 create", create(), true, 0),
        ("P16 script 2 create", create(), true, 833),
        ("P16 cancel", cancel(), true, 0),
        ("print (no-op)", step(PRINT_PDF, 0), true, 0),
        // §2.5 alerts, error capture off.
        ("A cancel", cancel(), false, 0),
        ("A close nothing", close("z.pdf"), false, 5),
        ("A append nothing", append("p0.pdf"), false, 829),
        ("A open t.txt", open("t.txt"), false, 830),
        ("A open nope", open("nope.pdf"), false, 100),
        ("A create", create(), false, 0),
        ("A create again", create(), false, 833),
        ("A append nope", append("nope.pdf"), false, 100),
        ("A close y", close("file:none/y.pdf"), false, 800),
        (
            "A append empty",
            on_var(step(APPEND_TO_PDF, 0), "$$empty"),
            false,
            3,
        ),
        ("A cancel last", cancel(), false, 0),
    ];

    let mut f = ok(build_items(Header::new(0x1000), &[], Layout::default()));
    ok(create_table(&mut f, "fnd", WHO, Layout::default()));
    let ids: Vec<u32> = plan
        .iter()
        .enumerate()
        .map(|(i, (_, s, capture, _))| {
            let mut steps = vec![];
            if *capture {
                steps.push(set_error_capture(true));
            }
            steps.push(s.clone());
            let def = ScriptDef {
                name: format!("s{i}"),
                in_menu: true,
                full_access: false,
                steps,
            };
            ok(create_script(&mut f, &def, None, WHO, Layout::default()))
        })
        .collect();

    // Stored steps read back as written, and as the §2.2 model.
    let back = ok(read_scripts(&f));
    let same = plan.iter().zip(&ids).all(|((_, s, _, _), id)| {
        let b = some(back[id].steps.last(), "step");
        b.code == s.code && b.flags == s.flags && b.parts == s.parts
    });
    t.check("stored steps round trip", same, String::new);
    let model = |s: &Step| PdfStep::from_step(s).map(|p| p.action);
    t.check(
        "stored → model",
        model(&close_dirs("file:sub/x.pdf"))
            == Some(PdfAction::Close {
                create_directories: true,
                auto_open: false,
                create_email: false,
                paths: "file:sub/x.pdf".into(),
                target: None,
            })
            && model(&on_var(step(APPEND_TO_PDF, 0), "$$v"))
                == Some(PdfAction::Append {
                    option: false,
                    source: PdfSource::Target {
                        text: String::new(),
                        field: "$$v".into(),
                    },
                }),
        String::new,
    );

    let mut rt = ok(Runtime::new(f, Layout::default(), T));
    rt.path = PathBuf::from("/db/s23.fmp12");
    let db = PathBuf::from("/db");
    let at = |n: &str| db.join(n);
    let mut fs = DirFs::default();
    fs.dirs.insert(db.clone());
    fs.files.insert(at("p0.pdf"), p0.clone());
    fs.files.insert(at("p4.pdf"), p4.clone());
    fs.files.insert(at("p5.pdf"), p5.clone());
    fs.files.insert(at("t.txt"), b"not a pdf\r\n".to_vec());
    rt.fs = Box::new(fs);
    rt.clock = Box::new(|| Now {
        date: "01/12/2026".into(),
        time: "14:41:01".into(),
        today: cal15::cal::serial(2026, 12, 1),
    });

    let mut a_first = None;
    let mut c_pdf = None;
    let mut alerts_from = None;
    for ((label, _, _, want), id) in plan.iter().zip(&ids) {
        if label.starts_with("A ") && alerts_from.is_none() {
            alerts_from = Some(rt.alerts.len());
        }
        if *label == "P12 close d" {
            // P12: Save Records as PDF while a PDF is open: PRN-02's file,
            // the PDF in memory untouched.
            let before = rt.pdf.doc.clone();
            let c = source(&font, "P0", 3, 3);
            t.check(
                "P12 c.pdf written",
                rt.fs.write(&at("c.pdf"), &c),
                String::new,
            );
            t.check(
                "P12 memory PDF untouched",
                rt.pdf.doc == before,
                String::new,
            );
            c_pdf = Some(c);
        }
        ok(rt.run(*id, Value::empty(), &mut Lit));
        let e = rt.last_error();
        t.check(label, e == *want, || format!("error {e}, want {want}"));
        if *label == "P05 close a" {
            a_first = rt.fs.read(&at("a.pdf"));
        }
    }

    // ---- the files.
    let file = |n: &str| rt.fs.read(&at(n));
    for n in ["f.pdf", "g.pdf", "h.pdf", "z.pdf"] {
        t.check(&format!("no {n}"), file(n).is_none(), String::new);
    }

    // P05: p0 (6) + p4 (1), in order, fonts of each source apart.
    let a = some(a_first, "P05 a.pdf");
    form(&mut t, "P05 a.pdf", &a, "1.7");
    let want: Vec<Vec<u8>> = contents(&p0).into_iter().chain(contents(&p4)).collect();
    t.check("P05 7 pages in order", contents(&a) == want, || {
        format!("{} pages", contents(&a).len())
    });
    let nf = fonts_used(&p0).len() + fonts_used(&p4).len();
    t.check("P05 fonts kept apart", fonts_used(&a).len() == nf, || {
        format!("{} vs {nf}", fonts_used(&a).len())
    });
    t.check(
        "P05 font names kept",
        find(&a, b"/BaseFont/AAAAAB+Synth") && find(&a, b"/FN1 "),
        String::new,
    );
    let ai = info(&a);
    t.check(
        "§2.6 Info creator = producer = BaseCraft",
        str_of(&ai, "Creator").as_deref() == Some(CREATOR)
            && str_of(&ai, "Producer").as_deref() == Some(CREATOR)
            && str_of(&ai, "CreationDate").as_deref() == Some("D:20261201144101")
            && !find(&a, b"FileMaker"),
        || format!("{ai:?}"),
    );
    let (i0, i1) = pdf_id(&a);
    t.check(
        "§2.6 ID two equal values",
        i0 == i1 && i0.len() == 16,
        String::new,
    );
    t.check(
        "§2.6 catalog only /Pages and /Type",
        find(&a, b"1 0 obj\r\n<</Pages 2 0 R /Type/Catalog>>\r\nendobj"),
        String::new,
    );
    t.check(
        "§2.6 pages dict compact",
        find(
            &a,
            b"2 0 obj\r\n<</Count 7/Kids[4 0 R 5 0 R 6 0 R 7 0 R 8 0 R 9 0 R",
        ),
        String::new,
    );

    // P06: Open p0 + p5: 7 pages, version and catalog kept, Producer
    // added, first ID kept.
    let b = some(file("b.pdf"), "b.pdf");
    form(&mut t, "P06 b.pdf", &b, "1.6");
    let want: Vec<Vec<u8>> = contents(&p0).into_iter().chain(contents(&p5)).collect();
    t.check("P06 7 pages in order", contents(&b) == want, String::new);
    let rd = some(PdfReader::parse(&b), "b");
    let cat = some(rd.object(1), "catalog");
    let first = page_list(&rd).first().copied();
    let open_action = match cat.get("OpenAction") {
        Some(PdfObj::Array(x)) => x.first().and_then(PdfObj::reference),
        _ => None,
    };
    t.check(
        "P06 original catalog",
        cat.get("PageLayout").and_then(PdfObj::name) == Some("SinglePage")
            && cat.get("PageMode").and_then(PdfObj::name) == Some("UseThumbs")
            && open_action.is_some()
            && open_action == first,
        || format!("{cat:?}"),
    );
    let (bi, pi) = (info(&b), info(&p0));
    t.check(
        "P06 original Info + Producer",
        str_of(&bi, "Creator") == str_of(&pi, "Creator")
            && str_of(&bi, "CreationDate") == str_of(&pi, "CreationDate")
            && str_of(&bi, "ModDate") == str_of(&pi, "ModDate")
            && str_of(&bi, "Producer").as_deref() == Some(CREATOR),
        || format!("{bi:?}"),
    );
    let (b0, b1) = pdf_id(&b);
    t.check(
        "P06 ID: first kept, second new",
        b0 == pdf_id(&p0).0 && b1 != b0,
        String::new,
    );

    // P09: the empty PDF, byte for byte (but the creator's length).
    let e = some(file("e.pdf"), "e.pdf");
    form(&mut t, "P09 e.pdf", &e, "1.7");
    let head = [
        b"%PDF-1.7\r\n%".as_slice(),
        &[0xA1, 0xB3, 0xC5, 0xD7],
        b"\r\n1 0 obj\r\n<</Pages 2 0 R /Type/Catalog>>\r\nendobj\r\n2 0 obj\r\n<</Count 0/Kids[]/Type/Pages>>\r\nendobj\r\n3 0 obj\r\n<</CreationDate(D:20261201144101)/Creator(",
        CREATOR.as_bytes(),
        b")>>\r\nendobj\r\nxref\r\n0 4\r\n0000000000 65535 f\r\n",
    ]
    .concat();
    let x = 185 - 6 + CREATOR.len();
    let tail = format!("]>>\r\nstartxref\r\n{x}\r\n%%EOF\r\n");
    t.check(
        "P09 0 pages, 422 bytes with a creator of 6",
        e.starts_with(&head)
            && e.ends_with(tail.as_bytes())
            && e.len() == 422 - 6 + CREATOR.len()
            && find(
                &e,
                b"trailer\r\n<<\r\n/Root 1 0 R\r\n/Info 3 0 R\r\n/Size 4/ID[<",
            )
            && contents(&e).is_empty(),
        || {
            format!(
                "{} {} {} {:?}",
                e.starts_with(&head),
                e.ends_with(tail.as_bytes()),
                e.len(),
                String::from_utf8_lossy(&e[e.len().saturating_sub(30)..]),
            )
        },
    );
    t.check(
        "P09 no Producer when empty",
        str_of(&info(&e), "Producer").is_none(),
        String::new,
    );

    // P10 / P11: through a variable.
    let v = rt.variable("$$v", 1);
    t.check(
        "P10 $$v = nom.pdf, a PDF",
        text(&v) == "nom.pdf"
            && matches!(&v, Value::Container { bytes, .. } if contents(bytes) == contents(&p4)),
        || text(&v),
    );
    let i = some(file("i.pdf"), "i.pdf");
    form(&mut t, "P11 i.pdf", &i, "1.7");
    let want: Vec<Vec<u8>> = contents(&p4).into_iter().chain(contents(&p5)).collect();
    t.check("P11 2 pages", contents(&i) == want, String::new);

    // P12: c.pdf is PRN-02's file, d.pdf empty.
    t.check(
        "P12 c.pdf = PRN-02 (6 pages)",
        file("c.pdf") == c_pdf && contents(&some(file("c.pdf"), "c")).len() == 6,
        String::new,
    );
    let d = some(file("d.pdf"), "d.pdf");
    form(&mut t, "P12 d.pdf", &d, "1.7");
    t.check("P12 d.pdf empty", contents(&d).is_empty(), String::new);

    // P13: a.pdf replaced, 1 page.
    let a2 = some(file("a.pdf"), "a.pdf");
    form(&mut t, "P13 a.pdf", &a2, "1.7");
    t.check(
        "P13 replaced: 1 page",
        contents(&a2) == contents(&p4),
        String::new,
    );

    // P14: the folder was created.
    let x = some(file("sub/x.pdf"), "sub/x.pdf");
    form(&mut t, "P14 x.pdf", &x, "1.7");
    t.check("P14 x.pdf 0 pages", contents(&x).is_empty(), String::new);

    // §2.5 alerts, capture off: none for 0 and for Close with no PDF.
    let shown: Vec<(u16, Option<String>)> = rt.alerts[alerts_from.unwrap_or(0)..]
        .iter()
        .map(|a| (a.code, a.text.clone()))
        .collect();
    let want: Vec<(u16, Option<String>)> = vec![
        (829, Some(pdfsteps::NO_PDF_OPEN_TEXT.into())),
        (830, Some(pdfsteps::NOT_A_PDF_TEXT.into())),
        (100, Some(pdfsteps::missing_text("nope.pdf"))),
        (833, Some(pdfsteps::PDF_ALREADY_OPEN_TEXT.into())),
        (100, Some(pdfsteps::missing_text("nope.pdf"))),
        (800, Some(pdfsteps::cannot_create_text("y.pdf"))),
        (3, None),
    ];
    t.check("§2.5 alerts", shown == want, || format!("{shown:#?}"));
    t.check(
        "§2.5 texts",
        pdfsteps::missing_text("nope.pdf")
            == "Le fichier “nope.pdf” est requis pour effectuer cette opération mais est introuvable."
            && pdfsteps::cannot_create_text("y.pdf").starts_with("“y.pdf” n'a pu être créé sur ce disque. Changez son nom,")
            && pdfsteps::NO_PDF_OPEN_TEXT == "Aucun fichier PDF n'est ouvert pour effectuer un ajout."
            && pdfsteps::NOT_A_PDF_TEXT
                == "Impossible d'ouvrir le fichier PDF car le format n'est pas valide."
            && pdfsteps::PDF_ALREADY_OPEN_TEXT.starts_with("Un fichier PDF est déjà ouvert. Les scripts"),
        String::new,
    );
    t.check("session ends closed", rt.pdf.doc.is_none(), String::new);

    // The XML form runs too (P10's close through the model).
    let mut r = 0;
    for (s, name) in [
        (PdfStep::from_xml(XML_CANCEL), None),
        (
            Some(PdfStep::new(PdfAction::Create {
                restore: false,
                options: CreateOptions::default(),
            })),
            None,
        ),
        (PdfStep::from_xml(XML_CLOSE_TARGET), Some("nom.pdf")),
    ] {
        r += rt.pdf_step(&some(s, "xml step"), name);
    }
    // `$v` is a local: dropped outside a script, but the PDF was closed.
    t.check("XML steps run", r == 0 && rt.pdf.doc.is_none(), String::new);

    t.report("SCR-23");
}

/// « Append to existing PDF » on a protected PDF (its trailer has
/// `/Encrypt`): refused, or the file written still says it is encrypted.
/// Written in clear with a trailer without `/Encrypt`, the old pages can
/// no longer be decoded.
#[test]
fn append_to_a_protected_pdf() {
    let font = synthetic_font();
    let plain = source(&font, "E", 1, 0);
    // The same file with `/Encrypt` in its trailer (after the xref table,
    // so no offset moves). Its objects are not really encrypted: the
    // writer does not look, which is the point.
    let at = some(
        plain.windows(7).rposition(|w| w == b"trailer"),
        "the trailer",
    );
    let open = at + some(plain[at..].windows(2).position(|w| w == b"<<"), "<<") + 2;
    let mut old = plain[..open].to_vec();
    old.extend(b"\r\n\t/Encrypt 9999 0 R");
    old.extend(&plain[open..]);
    let rd = some(PdfReader::parse(&old), "readable");
    assert!(rd.get("Encrypt").is_some(), "the fixture is protected");
    let f = [Font {
        name: "Synth",
        family: "Synth",
        data: &font,
    }];
    let out = append_pdf(&old, &pages("E", 2, 1), &PageSetup::default(), &f, &opts());
    let kept = out
        .as_ref()
        .is_ok_and(|b| PdfReader::parse(b).is_some_and(|rd| rd.get("Encrypt").is_some()));
    assert!(
        out.is_err() || kept,
        "appended: {} bytes written, the newest trailer has no /Encrypt",
        out.map_or(0, |b| b.len())
    );
}

/// `old` with its one `from` replaced by `to`, of the same length.
fn altered(old: &[u8], from: &str, to: &str) -> Vec<u8> {
    let (from, to) = (from.as_bytes(), to.as_bytes());
    assert_eq!(from.len(), to.len());
    let at = some(old.windows(from.len()).rposition(|w| w == from), "from");
    let mut out = old.to_vec();
    out[at..at + to.len()].copy_from_slice(to);
    out
}

/// A PDF that would lose pages is not added to: a page tree that does not
/// hold what it counts, a page gone, an update cut short after its end.
/// Nor is a protected one opened or added by the PDF steps, whose file
/// could take its place.
#[test]
fn a_damaged_or_protected_pdf_is_refused() {
    let font = synthetic_font();
    let f = [Font {
        name: "Synth",
        family: "Synth",
        data: &font,
    }];
    let old = source(&font, "E", 3, 0);
    let add = |old: &[u8]| append_pdf(old, &pages("E", 4, 2), &PageSetup::default(), &f, &opts());
    let count = |b: &[u8]| {
        PdfReader::parse(b)
            .and_then(|rd| rd.pages())
            .map(|p| p.len())
    };
    let both = ok(add(&old));
    assert_eq!((count(&old), count(&both)), (Some(3), Some(5)));
    assert_eq!(count(&ok(add(&both))), Some(7), "added to twice");

    let rd = some(PdfReader::parse(&old), "readable");
    let last = some(some(rd.pages(), "pages").last().copied(), "a page");
    let gone = altered(&old, &format!("\n{last} 0 obj"), &format!("\n{last} 0 xbj"));
    let cut = both[..both.len() - 200].to_vec();
    for (what, bad) in [
        ("count", altered(&old, "/Count 3", "/Count 4")),
        ("page gone", gone),
        ("update cut short", cut),
    ] {
        assert!(add(&bad).is_err(), "{what}: added to");
    }
    // A wrong /Size does not let the new objects take the old ones' place.
    let size = some(rd.get("Size").and_then(PdfObj::int), "size");
    let low = altered(
        &old,
        &format!("/Size {size}"),
        &format!("/Size {}", "1".repeat(size.to_string().len())),
    );
    let out = ok(add(&low));
    assert_eq!(count(&out), Some(5));
    let new = some(PdfReader::parse(&out), "readable");
    for n in some(rd.pages(), "pages") {
        assert_eq!(new.object(n), rd.object(n), "page object {n}");
    }

    let at = some(old.windows(7).rposition(|w| w == b"trailer"), "trailer") + 7;
    let open = at + some(old[at..].windows(2).position(|w| w == b"<<"), "<<") + 2;
    let mut protected = old.clone();
    protected.splice(open..open, *b"/Encrypt 9999 0 R ");
    assert!(pdfsteps::PdfDoc::open(&protected, String::new()).is_none());
    let mut doc = some(pdfsteps::PdfDoc::open(&old, String::new()), "opens");
    assert!(doc.append(&protected).is_none());
    assert_eq!(doc.pages.len(), 3);
}
