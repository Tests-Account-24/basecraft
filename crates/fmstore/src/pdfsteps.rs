//! SCR-23 v1.0: the PDF script steps — *Créer un PDF* (243), *Ouvrir un
//! PDF* (246), *Ajouter au PDF* (244), *Fermer le PDF* (245), *Annuler le
//! PDF* (247) and *Imprimer le PDF* (242).
//!
//! - [`PdfStep`]: a step as its clipboard XML (§2.1–2.2),
//!   [`PdfStep::to_xml`] / [`PdfStep::from_xml`];
//!   [`PdfStep::from_step`] reads a stored step ([`Step`]);
//! - [`PdfDoc`]: the PDF in memory: pages copied from source PDFs with
//!   their resources, written by [`PdfDoc::write`] in §2.6's compact form;
//! - [`PdfSession`]: the one PDF of the session ([`Runtime::pdf`]); it
//!   outlives the script that made it (§2.3);
//! - [`Runtime::pdf_step`]: one step, its error code (§2.5).
//!
//! Choices (spec silent or 🔸):
//! - the stored step (no binary form in the spec) is read as the file
//!   steps of SCR-17 / IO-01: the path list in part `0000` key `82`, a
//!   variable target in part [`TARGET_PART`], « Créer des dossiers » flag
//!   `0200`, and *Nom de fichier* as the calculation of part `0001`;
//! - a *Source* / *Cible* that is a field (not a `$` variable) gives 5
//!   (no container field writes here); a variable that is not a container
//!   is read as its text's bytes (so a non-PDF text gives 830);
//! - after 800 the PDF stays open (observed, §2.3); *Imprimer le PDF*
//!   does nothing (0); the *Créer un PDF* options are stored only — the
//!   default file is written whatever they hold (§5);
//! - pages are numbered first (4, 5, …), then their resources in the
//!   order met; inherited page attributes (`/Resources`, `/MediaBox`,
//!   `/CropBox`, `/Rotate`) are copied onto each page; dictionary keys are
//!   written in sorted order (as observed);
//! - `/ID` and the date follow PRN-02: the MD5 of the bytes before the
//!   xref; `/CreationDate` from [`Runtime::clock`] when the PDF is
//!   created.

use std::collections::BTreeMap;
use std::path::Path;

use cal01::Value;

use crate::occurrences::SourcePath;
use crate::pdf::{CREATOR, Dict, PdfObj, PdfReader, hex, lookup, md5, num};
use crate::runtime::{COMMAND_INVALID, FILE_MISSING, Now, Runtime, StepAlert};
use crate::scripts::{Step, TARGET_PART};
use crate::textio::xml_escape;

pub const PRINT_PDF: u16 = 242;
pub const CREATE_PDF: u16 = 243;
pub const APPEND_TO_PDF: u16 = 244;
pub const CLOSE_PDF: u16 = 245;
pub const OPEN_PDF: u16 = 246;
pub const CANCEL_PDF: u16 = 247;
/// The six steps.
pub const PDF_STEPS: [u16; 6] = [
    PRINT_PDF,
    CREATE_PDF,
    APPEND_TO_PDF,
    CLOSE_PDF,
    OPEN_PDF,
    CANCEL_PDF,
];

/// *Ajouter au PDF* from an empty variable.
pub const EMPTY_SOURCE: u16 = 3;
/// *Fermer le PDF* to a missing folder without « Créer des dossiers ».
pub const CANNOT_CREATE: u16 = 800;
/// *Ajouter au PDF* with no PDF open.
pub const NO_PDF_OPEN: u16 = 829;
/// The source is not a PDF.
pub const NOT_A_PDF: u16 = 830;
/// *Créer* / *Ouvrir un PDF* while a PDF is open.
pub const PDF_ALREADY_OPEN: u16 = 833;

/// §2.5 alert texts.
pub const NO_PDF_OPEN_TEXT: &str = "Aucun fichier PDF n'est ouvert pour effectuer un ajout.";
pub const NOT_A_PDF_TEXT: &str =
    "Impossible d'ouvrir le fichier PDF car le format n'est pas valide.";
pub const PDF_ALREADY_OPEN_TEXT: &str = "Un fichier PDF est déjà ouvert. Les scripts doivent fermer le fichier PDF ouvert avant d'en créer ou d'en ouvrir un autre.";

/// §2.5, 100: « Le fichier “nope.pdf” est requis … ».
pub fn missing_text(name: &str) -> String {
    format!("Le fichier “{name}” est requis pour effectuer cette opération mais est introuvable.")
}

/// §2.5, 800: « “y.pdf” n'a pu être créé sur ce disque. … ».
pub fn cannot_create_text(name: &str) -> String {
    format!(
        "“{name}” n'a pu être créé sur ce disque. Changez son nom, libérez de l'espace sur le disque, déverrouillez-le ou sélectionnez un autre disque."
    )
}

// ------------------------------------------------------------ steps

/// *De* / *Enregistrer sous*: `PDFSaveType` `File` (a path list) or
/// `Target` (`Text` + `Field`: a field or a variable).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PdfSource {
    File(String),
    Target { text: String, field: String },
}

/// *Créer un PDF*'s *Définir options* (PRN-02 §2.1): `Document`,
/// `Security` and `View`, as stored.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CreateOptions {
    pub all_pages: bool,
    pub number_from: String,
    pub from: String,
    pub to: String,
    pub allow_screen_reader: bool,
    pub enable_copying: bool,
    pub control_editing: String,
    pub control_printing: String,
    pub require_control_edit_password: bool,
    pub require_open_password: bool,
    pub magnification: String,
    pub page_layout: String,
    pub show: String,
}

impl Default for CreateOptions {
    fn default() -> Self {
        Self {
            all_pages: true,
            number_from: "1".into(),
            from: "1".into(),
            to: "1".into(),
            allow_screen_reader: true,
            enable_copying: true,
            control_editing: "AnyExceptExtractingPages".into(),
            control_printing: "HighResolution".into(),
            require_control_edit_password: false,
            require_open_password: false,
            magnification: "100".into(),
            page_layout: "SinglePage".into(),
            show: "PagesPanelAndPage".into(),
        }
    }
}

/// *Fermer le PDF* to a *Cible*: the field or variable and *Nom de
/// fichier* (a calculation).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CloseTarget {
    pub text: String,
    pub field: String,
    pub name: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PdfAction {
    Create {
        restore: bool,
        options: CreateOptions,
    },
    Open {
        option: bool,
        source: PdfSource,
    },
    Append {
        option: bool,
        source: PdfSource,
    },
    /// The path list is kept when the target is set (§2.2).
    Close {
        create_directories: bool,
        auto_open: bool,
        create_email: bool,
        paths: String,
        target: Option<CloseTarget>,
    },
    Cancel,
    Print {
        no_interact: bool,
        option: bool,
        use_print_options_from: bool,
        save_print_options_to: bool,
        restore: bool,
    },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PdfStep {
    pub enabled: bool,
    /// `DisableStepCollapsed`.
    pub collapsed: bool,
    pub action: PdfAction,
}

fn tf(b: bool) -> &'static str {
    if b { "True" } else { "False" }
}

fn state(name: &str, b: bool) -> String {
    format!("<{name} state=\"{}\"></{name}>", tf(b))
}

fn calc(c: &str) -> String {
    format!("<Calculation><![CDATA[{c}]]></Calculation>")
}

fn source_xml(s: &PdfSource) -> String {
    match s {
        PdfSource::File(p) => format!("<UniversalPathList>{}</UniversalPathList>", xml_escape(p)),
        PdfSource::Target { text, field } => format!(
            "<Text>{}</Text><Field>{}</Field>",
            xml_escape(text),
            xml_escape(field)
        ),
    }
}

fn save_type(s: &PdfSource) -> &'static str {
    match s {
        PdfSource::File(_) => "File",
        PdfSource::Target { .. } => "Target",
    }
}

impl PdfStep {
    pub fn new(action: PdfAction) -> Self {
        Self {
            enabled: true,
            collapsed: false,
            action,
        }
    }

    pub fn code(&self) -> u16 {
        match self.action {
            PdfAction::Create { .. } => CREATE_PDF,
            PdfAction::Open { .. } => OPEN_PDF,
            PdfAction::Append { .. } => APPEND_TO_PDF,
            PdfAction::Close { .. } => CLOSE_PDF,
            PdfAction::Cancel => CANCEL_PDF,
            PdfAction::Print { .. } => PRINT_PDF,
        }
    }

    /// The step's name in the French application.
    pub fn name(&self) -> &'static str {
        match self.action {
            PdfAction::Create { .. } => "Créer un PDF",
            PdfAction::Open { .. } => "Ouvrir un PDF",
            PdfAction::Append { .. } => "Ajouter au PDF",
            PdfAction::Close { .. } => "Fermer le PDF",
            PdfAction::Cancel => "Annuler le PDF",
            PdfAction::Print { .. } => "Imprimer le PDF",
        }
    }

    /// The clipboard XML (§2.2), elements in the application's order.
    pub fn to_xml(&self) -> String {
        let collapsed = state("DisableStepCollapsed", self.collapsed);
        let body = match &self.action {
            PdfAction::Create {
                restore,
                options: o,
            } => format!(
                "{collapsed}{}<CreatePDFFile><Document><Pages AllPages=\"{}\"><NumberFrom>{}</NumberFrom><PageRange><From>{}</From><To>{}</To></PageRange></Pages></Document><Security allowScreenReader=\"{}\" enableCopying=\"{}\" controlEditing=\"{}\" controlPrinting=\"{}\" requireControlEditPassword=\"{}\" requireOpenPassword=\"{}\"></Security><View magnification=\"{}\" pageLayout=\"{}\" show=\"{}\"></View></CreatePDFFile>",
                state("Restore", *restore),
                tf(o.all_pages),
                calc(&o.number_from),
                calc(&o.from),
                calc(&o.to),
                tf(o.allow_screen_reader),
                tf(o.enable_copying),
                xml_escape(&o.control_editing),
                xml_escape(&o.control_printing),
                tf(o.require_control_edit_password),
                tf(o.require_open_password),
                xml_escape(&o.magnification),
                xml_escape(&o.page_layout),
                xml_escape(&o.show),
            ),
            PdfAction::Open { option, source } | PdfAction::Append { option, source } => {
                let tag = if self.code() == OPEN_PDF {
                    "OpenPDFFile"
                } else {
                    "AppendPDFFile"
                };
                format!(
                    "{}{collapsed}{}<{tag}><PDFSaveType>{}</PDFSaveType></{tag}>",
                    state("Option", *option),
                    source_xml(source),
                    save_type(source)
                )
            }
            PdfAction::Close {
                create_directories,
                auto_open,
                create_email,
                paths,
                target,
            } => {
                let mut s = format!(
                    "{}{collapsed}{}{}<UniversalPathList>{}</UniversalPathList>",
                    state("CreateDirectories", *create_directories),
                    state("AutoOpen", *auto_open),
                    state("CreateEmail", *create_email),
                    xml_escape(paths)
                );
                match target {
                    None => s += "<ClosePDFFile><PDFSaveType>File</PDFSaveType></ClosePDFFile>",
                    Some(t) => {
                        s += &format!(
                            "<Text>{}</Text><Field>{}</Field><ClosePDFFile><PDFSaveType>Target</PDFSaveType><PDFName>{}</PDFName></ClosePDFFile>",
                            xml_escape(&t.text),
                            xml_escape(&t.field),
                            calc(&t.name)
                        );
                    }
                }
                s
            }
            PdfAction::Cancel => collapsed,
            PdfAction::Print {
                no_interact,
                option,
                use_print_options_from,
                save_print_options_to,
                restore,
            } => format!(
                "{}{}{}{}{collapsed}{}",
                state("NoInteract", *no_interact),
                state("Option", *option),
                state("UsePrintOptionsFromEnabled", *use_print_options_from),
                state("SavePrintOptionsToEnabled", *save_print_options_to),
                state("Restore", *restore),
            ),
        };
        format!(
            "<Step enable=\"{}\" id=\"{}\" name=\"{}\">{body}</Step>",
            tf(self.enabled),
            self.code(),
            self.name()
        )
    }

    /// The first `Step` of `xml` when it is one of the six; `PDFSaveType`
    /// other than `Target` is `File` (§2.2).
    pub fn from_xml(xml: &str) -> Option<Self> {
        let root = parse_xml(xml)?;
        let st = root.find("Step")?;
        let code: u16 = st.attr("id")?.parse().ok()?;
        let on = |name: &str| st.child(name).and_then(|n| n.attr("state")) == Some("True");
        let text = |name: &str| st.child(name).map_or(String::new(), |n| n.text.clone());
        let source = |tag: &str| {
            let target = st
                .child(tag)
                .and_then(|n| n.child("PDFSaveType"))
                .is_some_and(|n| n.text.trim() == "Target");
            if target {
                PdfSource::Target {
                    text: text("Text"),
                    field: text("Field"),
                }
            } else {
                PdfSource::File(text("UniversalPathList"))
            }
        };
        let action = match code {
            CREATE_PDF => {
                let c = st.child("CreatePDFFile")?;
                let d = CreateOptions::default();
                let pages = c.child("Document").and_then(|n| n.child("Pages"));
                let range = pages.and_then(|n| n.child("PageRange"));
                let calc_of = |n: Option<&Node>, dflt: &str| {
                    n.and_then(|n| n.child("Calculation"))
                        .map_or(dflt.to_string(), |n| n.text.clone())
                };
                let sec = c.child("Security");
                let view = c.child("View");
                let sa =
                    |a: &str, dflt: &str| sec.and_then(|n| n.attr(a)).unwrap_or(dflt).to_string();
                let va =
                    |a: &str, dflt: &str| view.and_then(|n| n.attr(a)).unwrap_or(dflt).to_string();
                PdfAction::Create {
                    restore: on("Restore"),
                    options: CreateOptions {
                        all_pages: pages.and_then(|n| n.attr("AllPages")) != Some("False"),
                        number_from: calc_of(pages.and_then(|n| n.child("NumberFrom")), "1"),
                        from: calc_of(range.and_then(|n| n.child("From")), "1"),
                        to: calc_of(range.and_then(|n| n.child("To")), "1"),
                        allow_screen_reader: sa("allowScreenReader", "True") == "True",
                        enable_copying: sa("enableCopying", "True") == "True",
                        control_editing: sa("controlEditing", &d.control_editing),
                        control_printing: sa("controlPrinting", &d.control_printing),
                        require_control_edit_password: sa("requireControlEditPassword", "False")
                            == "True",
                        require_open_password: sa("requireOpenPassword", "False") == "True",
                        magnification: va("magnification", &d.magnification),
                        page_layout: va("pageLayout", &d.page_layout),
                        show: va("show", &d.show),
                    },
                }
            }
            OPEN_PDF => PdfAction::Open {
                option: on("Option"),
                source: source("OpenPDFFile"),
            },
            APPEND_TO_PDF => PdfAction::Append {
                option: on("Option"),
                source: source("AppendPDFFile"),
            },
            CLOSE_PDF => {
                let target = match source("ClosePDFFile") {
                    PdfSource::File(_) => None,
                    PdfSource::Target { text, field } => Some(CloseTarget {
                        text,
                        field,
                        name: st
                            .child("ClosePDFFile")
                            .and_then(|n| n.child("PDFName"))
                            .and_then(|n| n.child("Calculation"))
                            .map_or(String::new(), |n| n.text.clone()),
                    }),
                };
                PdfAction::Close {
                    create_directories: on("CreateDirectories"),
                    auto_open: on("AutoOpen"),
                    create_email: on("CreateEmail"),
                    paths: text("UniversalPathList"),
                    target,
                }
            }
            CANCEL_PDF => PdfAction::Cancel,
            PRINT_PDF => PdfAction::Print {
                no_interact: on("NoInteract"),
                option: on("Option"),
                use_print_options_from: on("UsePrintOptionsFromEnabled"),
                save_print_options_to: on("SavePrintOptionsToEnabled"),
                restore: on("Restore"),
            },
            _ => return None,
        };
        Some(Self {
            enabled: st.attr("enable") != Some("False"),
            collapsed: on("DisableStepCollapsed"),
            action,
        })
    }

    /// A stored step (module notes); `None` for another code.
    pub fn from_step(s: &Step) -> Option<Self> {
        let paths = s.parts.get(&0).and_then(|p| p.paths.as_ref()).map(|l| {
            l.iter()
                .map(SourcePath::display)
                .collect::<Vec<_>>()
                .join("\n")
        });
        let var = s.parts.get(&TARGET_PART).and_then(|p| p.name.clone());
        let source = match (&paths, &var) {
            (Some(p), _) => PdfSource::File(p.clone()),
            (None, Some(v)) => PdfSource::Target {
                text: String::new(),
                field: v.clone(),
            },
            _ => PdfSource::File(String::new()),
        };
        let action = match s.code {
            CREATE_PDF => PdfAction::Create {
                restore: false,
                options: CreateOptions::default(),
            },
            OPEN_PDF => PdfAction::Open {
                option: false,
                source,
            },
            APPEND_TO_PDF => PdfAction::Append {
                option: false,
                source,
            },
            CLOSE_PDF => PdfAction::Close {
                create_directories: s.flags & crate::scripts::NEWLINE_OR_FOLDERS != 0,
                auto_open: false,
                create_email: false,
                paths: paths.unwrap_or_default(),
                target: var.map(|field| CloseTarget {
                    text: String::new(),
                    field,
                    name: String::new(),
                }),
            },
            CANCEL_PDF => PdfAction::Cancel,
            PRINT_PDF => PdfAction::Print {
                no_interact: true,
                option: false,
                use_print_options_from: false,
                save_print_options_to: false,
                restore: false,
            },
            _ => return None,
        };
        Some(Self {
            enabled: s.enabled,
            collapsed: false,
            action,
        })
    }
}

// ------------------------------------------------------------ mini XML

#[derive(Debug, Default)]
pub(crate) struct Node {
    name: String,
    attrs: Vec<(String, String)>,
    kids: Vec<Node>,
    pub(crate) text: String,
}

impl Node {
    pub(crate) fn attr(&self, k: &str) -> Option<&str> {
        self.attrs.iter().find(|a| a.0 == k).map(|a| a.1.as_str())
    }
    pub(crate) fn child(&self, k: &str) -> Option<&Node> {
        self.kids.iter().find(|n| n.name == k)
    }
    /// Depth first, `self` included.
    pub(crate) fn find(&self, k: &str) -> Option<&Node> {
        if self.name == k {
            return Some(self);
        }
        self.kids.iter().find_map(|n| n.find(k))
    }
}

fn unescape(s: &str) -> String {
    // Numeric references (`&#09;`, `&#x9;`) first.
    let mut out = String::with_capacity(s.len());
    let mut rest = s;
    while let Some(i) = rest.find("&#") {
        out.push_str(&rest[..i]);
        let r = &rest[i + 2..];
        let c = r.find(';').and_then(|e| {
            let n = match r[..e].strip_prefix(['x', 'X']) {
                Some(h) => u32::from_str_radix(h, 16).ok()?,
                None => r[..e].parse().ok()?,
            };
            Some((char::from_u32(n)?, e))
        });
        match c {
            Some((c, e)) => {
                out.push(c);
                rest = &r[e + 1..];
            }
            None => {
                out.push_str("&#");
                rest = r;
            }
        }
    }
    out.push_str(rest);
    out.replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&quot;", "\"")
        .replace("&apos;", "'")
        .replace("&amp;", "&")
}

/// Elements, attributes, text and CDATA; enough for a step's XML.
pub(crate) fn parse_xml(s: &str) -> Option<Node> {
    let mut stack = vec![Node::default()];
    let mut rest = s;
    while !rest.is_empty() {
        if let Some(r) = rest.strip_prefix("<![CDATA[") {
            let end = r.find("]]>")?;
            stack.last_mut()?.text.push_str(&r[..end]);
            rest = &r[end + 3..];
        } else if rest.starts_with("<?") || rest.starts_with("<!") {
            rest = &rest[rest.find('>')? + 1..];
        } else if let Some(r) = rest.strip_prefix("</") {
            let end = r.find('>')?;
            let n = stack.pop()?;
            if n.name != r[..end].trim() {
                return None;
            }
            stack.last_mut()?.kids.push(n);
            rest = &r[end + 1..];
        } else if let Some(r) = rest.strip_prefix('<') {
            let end = r.find('>')?;
            let (tag, empty) = match r[..end].strip_suffix('/') {
                Some(t) => (t, true),
                None => (&r[..end], false),
            };
            let (name, mut a) = tag.split_once(char::is_whitespace).unwrap_or((tag, ""));
            let mut node = Node {
                name: name.into(),
                ..Node::default()
            };
            while let Some((k, v)) = a.split_once('=') {
                let v = v.trim_start();
                let q = v.chars().next()?;
                let v = &v[q.len_utf8()..];
                let e = v.find(q)?;
                node.attrs.push((k.trim().into(), unescape(&v[..e])));
                a = &v[e + 1..];
            }
            if empty {
                stack.last_mut()?.kids.push(node);
            } else {
                stack.push(node);
            }
            rest = &r[end + 1..];
        } else {
            let end = rest.find('<').unwrap_or(rest.len());
            stack.last_mut()?.text.push_str(&unescape(&rest[..end]));
            rest = &rest[end..];
        }
    }
    let root = stack.pop()?;
    stack.is_empty().then_some(root)
}

// ------------------------------------------------------------ the document

/// The first object number after the catalog (1), `/Pages` (2) and
/// `/Info` (3).
const FIRST: u32 = 4;
const PAGES: u32 = 2;
/// Page attributes inherited from the page tree.
const INHERITED: [&str; 4] = ["Resources", "MediaBox", "CropBox", "Rotate"];

/// The PDF in memory (§2.3, §4).
#[derive(Debug, Clone, PartialEq)]
pub struct PdfDoc {
    /// `1.7`, or the opened file's.
    pub version: String,
    /// The opened file's catalog (its `/Pages` is written as `2 0 R`).
    pub catalog: Option<Dict>,
    /// The opened file's `/Info`.
    pub info: Option<Dict>,
    /// The opened file's first `/ID` value.
    pub id0: Option<Vec<u8>>,
    /// `/CreationDate` of a created PDF: `D:yyyymmddhhmmss`.
    pub date: String,
    /// Object `FIRST + i`; references are already in this numbering.
    pub objects: Vec<PdfObj>,
    /// The page objects, in order.
    pub pages: Vec<u32>,
}

/// `D:yyyymmddhhmmss` from the runtime's clock, no offset (§2.6).
pub fn pdf_date(now: &Now) -> String {
    let (y, m, d) = cal15::cal::ymd(now.today);
    let t: Vec<u32> = now
        .time
        .split(|c: char| !c.is_ascii_digit())
        .filter_map(|x| x.parse().ok())
        .collect();
    let g = |i: usize| t.get(i).copied().unwrap_or(0);
    format!("D:{y:04}{m:02}{d:02}{:02}{:02}{:02}", g(0), g(1), g(2))
}

/// The leaves under page tree node `n`, with the inherited attributes
/// merged in.
fn leaves(
    rd: &PdfReader,
    n: u32,
    inherited: &Dict,
    out: &mut Vec<(u32, Dict)>,
    depth: u8,
) -> Option<()> {
    let node = rd.object(n)?;
    let d = node.dict()?;
    let mut inh = inherited.clone();
    for k in INHERITED {
        if let Some(v) = lookup(d, k) {
            inh.retain(|(x, _)| x != k);
            inh.push((k.into(), v.clone()));
        }
    }
    match lookup(d, "Kids") {
        Some(kids) if lookup(d, "Type").and_then(PdfObj::name) != Some("Page") => {
            if depth > 64 {
                return None;
            }
            let PdfObj::Array(kids) = rd.resolve(kids)? else {
                return None;
            };
            for k in kids {
                leaves(rd, k.reference()?, &inh, out, depth + 1)?;
            }
        }
        _ => {
            let mut page: Dict = d.to_vec();
            for (k, v) in inh {
                if lookup(&page, &k).is_none() {
                    page.push((k, v));
                }
            }
            out.push((n, page));
        }
    }
    Some(())
}

/// Copying one source file's objects into a document.
struct Copy<'a, 'b> {
    rd: &'a PdfReader<'b>,
    objects: &'a mut Vec<PdfObj>,
    /// Source object → document object.
    map: BTreeMap<u32, u32>,
    /// An object the source has could not be read: the copy would lack it.
    lost: bool,
}

impl Copy<'_, '_> {
    fn alloc(&mut self) -> u32 {
        self.objects.push(PdfObj::Null);
        FIRST + u32::try_from(self.objects.len() - 1).unwrap_or(u32::MAX)
    }

    fn set(&mut self, n: u32, o: PdfObj) {
        if let Some(slot) = self.objects.get_mut((n - FIRST) as usize) {
            *slot = o;
        }
    }

    // ponytail: recursive copy; a very long /Next chain could exhaust the
    // stack, make it iterative if such files show up.
    fn value(&mut self, o: &PdfObj) -> PdfObj {
        match o {
            PdfObj::Ref(n, _) => {
                if let Some(&m) = self.map.get(n) {
                    return PdfObj::Ref(m, 0);
                }
                let Some(src) = self.rd.object(*n) else {
                    // (`/XRefStm`: a hybrid file's objects in streams.)
                    let known = self.rd.xref.contains_key(n);
                    self.lost |= known || self.rd.get("XRefStm").is_some();
                    return PdfObj::Null;
                };
                let m = self.alloc();
                self.map.insert(*n, m);
                let c = self.value(&src);
                self.set(m, c);
                PdfObj::Ref(m, 0)
            }
            PdfObj::Array(a) => PdfObj::Array(a.iter().map(|x| self.value(x)).collect()),
            PdfObj::Dict(d) => PdfObj::Dict(self.dict(d)),
            PdfObj::Stream(d, raw) => {
                let mut d: Dict = self.dict(
                    &d.iter()
                        .filter(|e| e.0 != "Length")
                        .cloned()
                        .collect::<Dict>(),
                );
                d.push(("Length".into(), PdfObj::Num(raw.len() as f64)));
                PdfObj::Stream(d, raw.clone())
            }
            x => x.clone(),
        }
    }

    fn dict(&mut self, d: &[(String, PdfObj)]) -> Dict {
        d.iter().map(|(k, v)| (k.clone(), self.value(v))).collect()
    }
}

impl PdfDoc {
    /// *Créer un PDF*: no page.
    pub fn new(date: String) -> Self {
        Self {
            version: "1.7".into(),
            catalog: None,
            info: None,
            id0: None,
            date,
            objects: vec![],
            pages: vec![],
        }
    }

    /// *Ouvrir un PDF*: its pages, version, catalog, `/Info` and first
    /// `/ID`; `None` when `data` is not a readable PDF, whole and not
    /// protected.
    pub fn open(data: &[u8], date: String) -> Option<Self> {
        let rd = PdfReader::parse(data)?;
        let version = std::str::from_utf8(data.strip_prefix(b"%PDF-")?.get(..3)?)
            .ok()?
            .to_string();
        let mut doc = Self::new(date);
        doc.version = version;
        let map = doc.copy_pages(&rd)?;
        let root = rd.get("Root")?.reference()?;
        let cat = rd.object(root)?;
        let mut c = Copy {
            rd: &rd,
            objects: &mut doc.objects,
            map,
            lost: false,
        };
        let catalog = c.dict(cat.dict()?);
        let info = match rd.get("Info").and_then(|i| rd.resolve(i)) {
            Some(PdfObj::Dict(d)) => Some(c.dict(&d)),
            _ => None,
        };
        if c.lost {
            return None;
        }
        doc.catalog = Some(catalog);
        doc.info = info;
        doc.id0 = match rd.get("ID") {
            Some(PdfObj::Array(a)) => match a.first() {
                Some(PdfObj::Str(s)) => Some(s.clone()),
                _ => None,
            },
            _ => None,
        };
        Some(doc)
    }

    /// *Ajouter au PDF*: all of `data`'s pages at the end; `None` (and
    /// the document unchanged) when `data` is not a readable PDF.
    pub fn append(&mut self, data: &[u8]) -> Option<()> {
        let rd = PdfReader::parse(data)?;
        let mut d = self.clone();
        d.copy_pages(&rd)?;
        *self = d;
        Some(())
    }

    /// Copies `rd`'s pages (numbered first) and what they use; the map
    /// of the objects copied.
    fn copy_pages(&mut self, rd: &PdfReader) -> Option<BTreeMap<u32, u32>> {
        rd.pages()?;
        let root = rd.get("Root")?.reference()?;
        let tree = rd.object(root)?.get("Pages")?.reference()?;
        let mut found = vec![];
        leaves(rd, tree, &Dict::new(), &mut found, 0)?;
        let mut c = Copy {
            rd,
            objects: &mut self.objects,
            map: BTreeMap::from([(tree, PAGES)]),
            lost: false,
        };
        let nums: Vec<u32> = found
            .iter()
            .map(|(n, _)| {
                let m = c.alloc();
                c.map.insert(*n, m);
                m
            })
            .collect();
        for ((_, page), &m) in found.iter().zip(&nums) {
            let mut d = c.dict(
                &page
                    .iter()
                    .filter(|e| e.0 != "Parent")
                    .cloned()
                    .collect::<Dict>(),
            );
            d.push(("Parent".into(), PdfObj::Ref(PAGES, 0)));
            c.set(m, PdfObj::Dict(d));
        }
        if c.lost {
            return None;
        }
        let map = c.map;
        self.pages.extend(nums);
        Some(map)
    }

    /// §2.6: the whole file, compact, direct lengths, CR LF.
    pub fn write(&self) -> Vec<u8> {
        let mut b = format!("%PDF-{}\r\n%", self.version).into_bytes();
        b.extend([0xA1, 0xB3, 0xC5, 0xD7]);
        b.extend(b"\r\n");
        let mut offsets = vec![];
        let name = |s: &str| PdfObj::Name(s.into());
        let text = |s: &str| PdfObj::Str(s.as_bytes().to_vec());
        let mut catalog = self
            .catalog
            .clone()
            .unwrap_or_else(|| vec![("Type".into(), name("Catalog"))]);
        catalog.retain(|e| e.0 != "Pages");
        catalog.push(("Pages".into(), PdfObj::Ref(PAGES, 0)));
        let pages = vec![
            ("Count".into(), PdfObj::Num(self.pages.len() as f64)),
            (
                "Kids".into(),
                PdfObj::Array(self.pages.iter().map(|&n| PdfObj::Ref(n, 0)).collect()),
            ),
            ("Type".into(), name("Pages")),
        ];
        let mut info = match &self.info {
            Some(i) => i.clone(),
            None => vec![
                ("CreationDate".into(), text(&self.date)),
                ("Creator".into(), text(CREATOR)),
            ],
        };
        if self.info.is_some() || !self.pages.is_empty() {
            info.retain(|e| e.0 != "Producer");
            info.push(("Producer".into(), text(CREATOR)));
        }
        let head = [
            PdfObj::Dict(catalog),
            PdfObj::Dict(pages),
            PdfObj::Dict(info),
        ];
        for (i, o) in head.iter().chain(&self.objects).enumerate() {
            offsets.push(b.len());
            b.extend(format!("{} 0 obj\r\n", i + 1).as_bytes());
            match o {
                PdfObj::Stream(d, raw) => {
                    b.extend(compact(&PdfObj::Dict(d.clone())).as_bytes());
                    b.extend(b"\r\nstream\r\n");
                    b.extend(raw);
                    b.extend(b"\r\nendstream");
                }
                o => b.extend(compact(o).as_bytes()),
            }
            b.extend(b"\r\nendobj\r\n");
        }
        let id1 = md5(&b);
        let id0 = self.id0.clone().unwrap_or_else(|| id1.to_vec());
        let at = b.len();
        let size = offsets.len() + 1;
        let mut x = format!("xref\r\n0 {size}\r\n0000000000 65535 f\r\n");
        for o in offsets {
            x += &format!("{o:010} 00000 n\r\n");
        }
        x += &format!(
            "trailer\r\n<<\r\n/Root 1 0 R\r\n/Info 3 0 R\r\n/Size {size}/ID[<{}><{}>]>>\r\nstartxref\r\n{at}\r\n%%EOF\r\n",
            hex(&id0),
            hex(&id1)
        );
        b.extend(x.as_bytes());
        b
    }
}

/// §2.6's compact form: `<</Pages 2 0 R /Type/Catalog>>`,
/// `<</Count 0/Kids[]/Type/Pages>>`: keys sorted, a space only before a
/// value that starts with a regular character and after a reference.
pub fn compact(o: &PdfObj) -> String {
    match o {
        PdfObj::Null => "null".into(),
        PdfObj::Bool(b) => b.to_string(),
        PdfObj::Num(v) => num(*v),
        PdfObj::Name(n) => format!("/{n}"),
        PdfObj::Str(s) if s.iter().all(|c| (0x20..0x7F).contains(c)) => {
            let mut o = String::from("(");
            for &c in s {
                if matches!(c, b'(' | b')' | b'\\') {
                    o.push('\\');
                }
                o.push(char::from(c));
            }
            o + ")"
        }
        PdfObj::Str(s) => format!("<{}>", hex(s)),
        PdfObj::Array(a) => format!("[{}]", a.iter().map(compact).collect::<Vec<_>>().join(" ")),
        PdfObj::Dict(d) | PdfObj::Stream(d, _) => {
            let mut d: Vec<&(String, PdfObj)> = d.iter().collect();
            d.sort_by(|a, b| a.0.cmp(&b.0));
            let mut s = String::from("<<");
            for (i, (k, v)) in d.iter().enumerate() {
                let v = compact(v);
                let regular = !v.starts_with(['/', '(', '<', '[']);
                s += &format!("/{k}{}{v}", if regular { " " } else { "" });
                if matches!(d[i].1, PdfObj::Ref(..)) && i + 1 < d.len() {
                    s.push(' ');
                }
            }
            s + ">>"
        }
        PdfObj::Ref(n, g) => format!("{n} {g} R"),
    }
}

// ------------------------------------------------------------ the session

/// The PDF in memory of the session (§2.3).
#[derive(Debug, Clone, Default)]
pub struct PdfSession {
    pub doc: Option<PdfDoc>,
}

/// A failed step: its code and its own alert (the runtime's step slot).
type Fail = (u16, Option<StepAlert>);

fn fail(code: u16, text: Option<String>) -> Fail {
    (code, text.map(StepAlert::Text))
}

fn file_name(p: &Path) -> String {
    p.file_name()
        .map_or(String::new(), |n| n.to_string_lossy().into_owned())
}

impl Runtime {
    /// One SCR-23 step; its error code (§2.5). `name` is *Fermer le
    /// PDF*'s *Nom de fichier*, evaluated by the caller.
    pub fn pdf_step(&mut self, step: &PdfStep, name: Option<&str>) -> u16 {
        self.step_alert = None;
        match self.pdf_run(step, name) {
            Ok(()) => 0,
            Err((code, alert)) => {
                self.step_alert = alert;
                code
            }
        }
    }

    fn pdf_run(&mut self, step: &PdfStep, name: Option<&str>) -> Result<(), Fail> {
        let busy = || fail(PDF_ALREADY_OPEN, Some(PDF_ALREADY_OPEN_TEXT.into()));
        let bad = || fail(NOT_A_PDF, Some(NOT_A_PDF_TEXT.into()));
        match &step.action {
            PdfAction::Create { .. } => {
                if self.pdf.doc.is_some() {
                    return Err(busy());
                }
                self.pdf.doc = Some(PdfDoc::new(pdf_date(&(self.clock)())));
            }
            PdfAction::Open { source, .. } => {
                if self.pdf.doc.is_some() {
                    return Err(busy());
                }
                let data = self.pdf_source(source)?;
                let doc = PdfDoc::open(&data, pdf_date(&(self.clock)())).ok_or_else(bad)?;
                self.pdf.doc = Some(doc);
            }
            PdfAction::Append { source, .. } => {
                if self.pdf.doc.is_none() {
                    return Err(fail(NO_PDF_OPEN, Some(NO_PDF_OPEN_TEXT.into())));
                }
                let data = self.pdf_source(source)?;
                let doc = self.pdf.doc.as_mut().ok_or((NO_PDF_OPEN, None))?;
                doc.append(&data).ok_or_else(bad)?;
            }
            PdfAction::Close {
                create_directories,
                paths,
                target,
                ..
            } => {
                let Some(doc) = &self.pdf.doc else {
                    return Err((COMMAND_INVALID, Some(StepAlert::Silent)));
                };
                let bytes = doc.write();
                match target {
                    Some(t) if t.field.starts_with('$') => {
                        let v = Value::Container {
                            name: name.unwrap_or_default().to_string(),
                            bytes,
                        };
                        self.set_variable(&t.field, 1, v);
                    }
                    Some(_) => return Err((COMMAND_INVALID, None)),
                    None => {
                        let lines = path_lines(paths);
                        let (cands, code) = self.candidates(&lines, false);
                        let path = cands.into_iter().next().ok_or((code, None))?;
                        if *create_directories && let Some(dir) = path.parent() {
                            self.fs.create_dir_all(dir);
                        }
                        if !self.fs.write(&path, &bytes) {
                            let text = cannot_create_text(&file_name(&path));
                            return Err(fail(CANNOT_CREATE, Some(text)));
                        }
                    }
                }
                self.pdf.doc = None;
            }
            PdfAction::Cancel => self.pdf.doc = None,
            PdfAction::Print { .. } => {}
        }
        Ok(())
    }

    /// The bytes of *De*: the first existing file of the path list
    /// (else 100, or 802 for an empty variable path), or a variable.
    fn pdf_source(&self, s: &PdfSource) -> Result<Vec<u8>, Fail> {
        match s {
            PdfSource::File(text) => {
                let lines = path_lines(text);
                let (cands, code) = self.candidates(&lines, false);
                if let Some(d) = cands.iter().find_map(|p| self.fs.read(p)) {
                    return Ok(d);
                }
                let shown = cands
                    .first()
                    .map(|p| file_name(p))
                    .or_else(|| lines.first().map(|l| l.name.clone()));
                Err(match code {
                    FILE_MISSING => fail(code, shown.map(|n| missing_text(&n))),
                    c => (c, None),
                })
            }
            PdfSource::Target { field, .. } if field.starts_with('$') => {
                match self.variable(field, 1) {
                    Value::Container { bytes, .. } if !bytes.is_empty() => Ok(bytes),
                    Value::Container { .. } => Err((EMPTY_SOURCE, None)),
                    v => {
                        let t = v.to_text(self.locale);
                        if t.is_empty() {
                            Err((EMPTY_SOURCE, None))
                        } else {
                            Ok(t.into_bytes())
                        }
                    }
                }
            }
            PdfSource::Target { .. } => Err((COMMAND_INVALID, None)),
        }
    }
}

fn path_lines(text: &str) -> Vec<SourcePath> {
    text.split(['\r', '\n'])
        .filter(|l| !l.trim().is_empty())
        .map(SourcePath::parse)
        .collect()
}
