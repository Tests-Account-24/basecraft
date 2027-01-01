//! The options of copied and pasted steps that are not calculations.
//!
//! - FileMaker's own elements where the specs give them: the account steps
//!   (SCR-18 §2.2, [`AccountStep`]), Install Menu Set (SCH-08 §2.7),
//!   Open / Close File (SCH-05), the file steps (SCR-17 §2.2), Save a Copy
//!   as (STO-07), Insert from URL (NET-03 §2.1), Undo/Redo (APP-04),
//!   Convert File (SCR-24), the PDF steps (SCR-23), Import Records (IO-01,
//!   IO-03, IO-06);
//! - everything else a step stores goes in `<BaseCraft>`, an element of
//!   ours which FileMaker ignores (CLP-D1 R13): names, not numbers, so that
//!   it can be pasted into another file. What it cannot hold is said by its
//!   `<Lost>`, listed when it is pasted;
//! - an element no reader knows is listed in [`super::Pasted::skipped`].

use super::*;
use crate::accountsteps::{self, AccountAction, AccountStep};
use crate::copies::CopyKind;
use crate::editing::{UNDO_REDO, UndoAction};
use crate::occurrences::{DataSource, SourcePath, read_sources};
use crate::odbcimport as odbc;
use crate::pdfsteps::{APPEND_TO_PDF, CLOSE_PDF, OPEN_PDF, PRINT_PDF};
use crate::scripts::{SortEntry, StoredRequest};
use crate::textio::{self, FolderOptions, Format, Grammar};
use crate::tree::ItemKind;
use crate::xmlimport::Node;

const TRUNCATE_TABLE: u16 = 182;
/// The steps whose object is a script: Perform Script, Install OnTimer,
/// Perform Script on Server, with and without callback.
pub(super) const SCRIPT_STEPS: [u16; 4] =
    [scripts::PERFORM_SCRIPT, scripts::INSTALL_ONTIMER, 164, 210];
/// The steps whose object is a layout.
pub(super) const LAYOUT_STEPS: [u16; 3] = [
    scripts::GO_TO_LAYOUT,
    scripts::GO_TO_RELATED_RECORD,
    scripts::NEW_WINDOW,
];
/// The steps whose `<UniversalPathList>` is part `0000` key `82`.
const PATH_STEPS: [u16; 20] = [
    scripts::SAVE_A_COPY_AS_XML,
    scripts::IMPORT_RECORDS,
    scripts::SAVE_A_COPY_AS,
    scr24::INSERT_PICTURE,
    scr24::RECOVER,
    scr24::EXPORT_FIELD,
    scripts::CONVERT_FILE,
    scripts::SAVE_RECORDS_AS_EXCEL,
    scripts::SAVE_RECORDS_AS_PDF,
    scr24::SAVE_AS_SNAPSHOT,
    scripts::GET_FILE_EXISTS,
    scripts::GET_FILE_SIZE,
    scripts::CREATE_DATA_FILE,
    scripts::OPEN_DATA_FILE,
    scripts::DELETE_FILE,
    scripts::RENAME_FILE,
    scr24::SAVE_AS_JSONL,
    APPEND_TO_PDF,
    CLOSE_PDF,
    OPEN_PDF,
];
/// The steps whose variable target is written `<Field>$name</Field>`.
const TARGET_STEPS: [u16; 9] = [
    scripts::INSERT_FROM_URL,
    scripts::GET_FILE_EXISTS,
    scripts::GET_FILE_SIZE,
    scripts::OPEN_DATA_FILE,
    scripts::READ_FROM_DATA_FILE,
    scripts::GET_DATA_FILE_POSITION,
    APPEND_TO_PDF,
    CLOSE_PDF,
    OPEN_PDF,
];
/// The steps whose `<NoInteract>` is flag `0080` ([`scripts::NO_DIALOG`]);
/// 104 Delete Portal Row, 128 Perform Find/Replace.
const DIALOG_STEPS: [u16; 15] = [
    scripts::DELETE_RECORD,
    scripts::GO_TO_RECORD,
    scripts::OMIT_MULTIPLE,
    scripts::IMPORT_RECORDS,
    scripts::EXPORT_RECORDS,
    scripts::SORT_RECORDS,
    scripts::PRINT,
    scripts::COMMIT_RECORDS,
    scripts::GO_TO_PORTAL_ROW,
    104,
    128,
    scripts::CONVERT_FILE,
    scripts::SAVE_RECORDS_AS_PDF,
    scripts::INSERT_FROM_URL,
    PRINT_PDF,
];
/// Root key 139 of a PDF step: from a file (0) or a target (1).
const PDF_FROM_KEY: [u8; 2] = [0x00, 0x0B];
/// Insert from URL's bits (flags, then `param2`), and its cURL options.
const DONT_ENCODE: u16 = crate::urlfetch::DONT_ENCODE_URL as u16;
const SELECT_ALL: u16 = crate::urlfetch::SELECT_ALL as u16;
const VERIFY_SSL: u16 = (crate::urlfetch::VERIFY_SSL >> 16) as u16;
const CURL_PART: u16 = 1;
/// The catalog of the privilege sets.
const PRIVILEGE_SETS: [u8; 2] = [0x17, 0x02];

fn hex(b: &[u8]) -> String {
    b.iter().map(|x| format!("{x:02X}")).collect()
}

pub(super) fn unhex(t: &str) -> Option<Vec<u8>> {
    let t = t.trim().as_bytes();
    if !t.len().is_multiple_of(2) {
        return None;
    }
    t.chunks(2)
        .map(|c| u8::from_str_radix(std::str::from_utf8(c).ok()?, 16).ok())
        .collect()
}

fn path_lines(p: &[SourcePath]) -> String {
    let l: Vec<String> = p.iter().map(SourcePath::display).collect();
    l.join("\n")
}

pub(super) fn paths_of(text: &str) -> Vec<SourcePath> {
    text.split(['\r', '\n'])
        .filter(|x| !x.trim().is_empty())
        .map(SourcePath::parse)
        .collect()
}

fn state(w: &mut W, tag: &str, on: bool) {
    w.empty(tag, at!["state" => tf(on)]);
}

/// A data source by its name and its paths, to find it in another file.
fn source_key(s: &DataSource) -> String {
    format!("{}\n{}", s.name, path_lines(&s.paths))
}

/// Key `F0`: its first byte, then (field, entry options switch).
fn read_f0(v: &[u8]) -> Option<(u8, Vec<(u32, u8)>)> {
    let (&lead, r) = v.split_first()?;
    let mut r = r.get(2..)?;
    let mut out = vec![];
    while !r.is_empty() {
        let f = odbc::take_id(&mut r)?;
        let (&b, rest) = r.split_first()?;
        r = rest;
        out.push((f, b));
    }
    Some((lead, out))
}

fn write_f0(lead: u8, list: &[(u32, u8)]) -> Option<Vec<u8>> {
    let mut v = vec![lead];
    v.extend(u16::try_from(list.len()).ok()?.to_be_bytes());
    for &(f, b) in list {
        v.extend(scripts::length_prefixed(f)?);
        v.push(b);
    }
    Some(v)
}

/// The data source of the file a step's object is in, when not this one.
fn elsewhere(s: &Step) -> Option<u32> {
    s.source.filter(|&n| n != 0)
}

impl Src<'_> {
    pub(super) fn source_key(&self, id: u32) -> String {
        let all = read_sources(self.file).unwrap_or_default();
        all.get(&id).map(source_key).unwrap_or_default()
    }

    /// The file the layout of Go to Related Record is in, when it is not
    /// this one.
    fn layouts_file(&self, s: &Step) -> Option<String> {
        if s.code != scripts::GO_TO_RELATED_RECORD || s.flags & scripts::EXTERNAL_LAYOUTS == 0 {
            return None;
        }
        let occ = s.parts.get(&0)?.table?;
        let d = OccDef::parse(self.occs.entries.get(&occ)?.link.as_deref()?)?;
        (d.source != 0).then(|| self.source_key(d.source))
    }

    /// Whether `<Script>`, `<Layout>` or the step's own element names its
    /// object.
    pub(super) fn object_named(&self, s: &Step) -> bool {
        match s.code {
            scripts::INSTALL_MENU_SET => true,
            c if SCRIPT_STEPS.contains(&c) => elsewhere(s).is_none(),
            c if LAYOUT_STEPS.contains(&c) => {
                elsewhere(s).is_none() && self.layouts_file(s).is_none()
            }
            _ => false,
        }
    }

    /// SCR-18 §2.2: an account step, whole; never a password.
    pub(super) fn account(&self, s: &Step) -> Option<String> {
        let a = AccountStep::<Calc>::from_step(s)?;
        let name = a.name.as_ref().map(|c| self.calc(&c.source));
        let a = AccountStep::<String> {
            enabled: a.enabled,
            collapsed: a.collapsed,
            action: a.action,
            // (It goes in a CDATA section.)
            name: name.map(|n| n.replace("]]>", "]]]]><![CDATA[>")),
            password: None,
            no_dialog: a.no_dialog,
            option_given: a.option_given,
        };
        let x = a.to_xml();
        let AccountAction::Add { set, .. } = a.action else {
            return Some(x);
        };
        if set == 0 || !accountsteps::privilege_set_name(set).is_empty() {
            return Some(x);
        }
        // A set made in this file.
        let sets = tables::read_catalog(self.file, &PRIVILEGE_SETS).ok();
        let name = sets.and_then(|c| Some(c.entries.get(&set)?.name.clone()));
        let old = format!("<PrivilegeSet id=\"{set}\" name=\"\">");
        let new = format!(
            "<PrivilegeSet id=\"{set}\" name=\"{}\">",
            escape_text(&name.unwrap_or_default())
        );
        Some(x.replacen(&old, &new, 1))
    }

    /// The elements FileMaker writes for the steps of the module notes.
    pub(super) fn more(&self, w: &mut W, s: &Step) {
        let flag = |b: u16| s.flags & b != 0;
        let p2 = |b: u16| s.param2 & b != 0;
        let paths = |w: &mut W| {
            let p = s.parts.get(&0).and_then(|p| p.paths.as_deref());
            w.text("UniversalPathList", &[], &path_lines(p.unwrap_or_default()));
        };
        let calc = |w: &mut W, tag: &str, n: u16| {
            if let Some(c) = s.parts.get(&n).and_then(|p| p.calc.as_ref()) {
                w.el(tag, &[], |w| {
                    w.cdata("Calculation", &[], &self.calc(&c.source))
                });
            }
        };
        match s.code {
            scripts::OPEN_FILE | scripts::CLOSE_FILE => {
                if s.code == scripts::OPEN_FILE {
                    state(w, "Option", flag(scripts::OPEN_HIDDEN));
                }
                let all = read_sources(self.file).unwrap_or_default();
                if let Some(d) = elsewhere(s).and_then(|n| all.get(&n)) {
                    w.el("FileReference", at!["id" => d.id, "name" => d.name], |w| {
                        w.text("UniversalPathList", &[], &path_lines(&d.paths));
                    });
                }
            }
            scripts::SAVE_A_COPY_AS => {
                state(w, "CreateDirectories", flag(scr24::CREATE_FOLDERS));
                state(w, "AutoOpen", p2(scr24::AUTO_OPEN));
                state(w, "CreateEmail", p2(scr24::CREATE_EMAIL));
                paths(w);
                // (The name of a compacted copy was not observed.)
                if let Some(t) = CopyKind::from_param(s.param).and_then(CopyKind::save_as_type) {
                    w.empty("SaveAsType", at!["value" => t]);
                }
            }
            scripts::CONVERT_FILE => {
                state(w, "NoInteract", flag(scripts::NO_DIALOG));
                if s.param == 1 {
                    w.empty("DataSourceType", at!["value" => "File"]);
                }
                paths(w);
            }
            UNDO_REDO => {
                let v = match UndoAction::of(s.param) {
                    UndoAction::Undo => "Undo",
                    UndoAction::Redo => "Redo",
                    UndoAction::Toggle => "Toggle",
                };
                w.empty("UndoRedo", at!["value" => v]);
            }
            scripts::INSTALL_MENU_SET => {
                state(w, "UseAsFileDefault", flag(scripts::USE_AS_FILE_DEFAULT));
                let id = match s.reference {
                    Some(ObjRef::Object(n)) => n,
                    _ => 0,
                };
                let all = crate::menus::read_menu_sets(self.file).unwrap_or_default();
                let name = all.get(&id).map(|m| m.name.clone()).unwrap_or_default();
                w.empty("CustomMenuSet", at!["id" => id, "name" => name]);
            }
            scripts::INSERT_FROM_URL => {
                state(w, "NoInteract", flag(scripts::NO_DIALOG));
                state(w, "DontEncodeURL", flag(DONT_ENCODE));
                state(w, "SelectAll", flag(SELECT_ALL));
                state(w, "VerifySSLCertificates", p2(VERIFY_SSL));
                calc(w, "CURLOptions", CURL_PART);
            }
            APPEND_TO_PDF | OPEN_PDF | CLOSE_PDF => {
                if s.code == CLOSE_PDF {
                    state(w, "CreateDirectories", flag(scr24::CREATE_FOLDERS));
                }
                paths(w);
                let target = (s.kept)
                    .get(&ItemKey::value(vec![PDF_FROM_KEY.to_vec()]))
                    .is_some_and(|v| v.last().is_some_and(|b| *b != 0));
                w.el(pdf_tag(s.code), &[], |w| {
                    w.text("PDFSaveType", &[], if target { "Target" } else { "File" });
                    if s.code == CLOSE_PDF {
                        calc(w, "PDFName", 1);
                    }
                });
            }
            scripts::CREATE_DATA_FILE => {
                state(w, "CreateDirectories", flag(scr24::CREATE_FOLDERS));
                paths(w);
            }
            scripts::GET_FILE_EXISTS
            | scripts::GET_FILE_SIZE
            | scripts::OPEN_DATA_FILE
            | scripts::DELETE_FILE
            | scripts::RENAME_FILE => paths(w),
            scripts::IMPORT_RECORDS => self.import(w, s),
            _ => {}
        }
        if TARGET_STEPS.contains(&s.code)
            && let Some(v) = s.parts.get(&TARGET_PART).and_then(|p| p.name.as_ref())
        {
            w.text("Field", &[], v);
        }
    }

    /// The names of the fields of occurrence `occ`; none for a table of
    /// another file.
    fn fields_of(&self, occ: u32) -> BTreeMap<u32, String> {
        (self.occs.entries.get(&occ))
            .and_then(|e| OccDef::parse(e.link.as_deref()?))
            .filter(|d| d.source == 0)
            .and_then(|d| read_fields(self.file, d.table).ok())
            .map(|fc| fc.fields.into_iter().map(|(n, f)| (n, f.name)).collect())
            .unwrap_or_default()
    }

    /// Import Records from a text or XML file, or a folder: FileMaker's
    /// tree (IO-03 §2.4, IO-06 §2.5).
    fn import(&self, w: &mut W, s: &Step) {
        state(w, "NoInteract", s.flags & scripts::NO_DIALOG != 0);
        let order = s.raw.get(&0x84).and_then(|k| odbc::read_84(k));
        state(w, "Restore", order.is_some());
        let paths = s.parts.get(&0).and_then(|p| p.paths.as_deref());
        let paths = paths.unwrap_or_default();
        let k86 = s.raw.get(&0x86).map(Vec::as_slice).unwrap_or_default();
        let (source, own, kind, child) = match textio::format_of(k86) {
            Some(Format::Tab) => ("File", String::new(), "TABS", None),
            Some(Format::Csv) => ("File", String::new(), "COMS", None),
            Some(Format::Xml(_)) if k86.starts_with(b"XML ") => {
                let name = textio::xml_source_of(k86).unwrap_or_default();
                let own = "XSLType=\"NoXSL\" XMLType=\"XMLFile\" ".to_string();
                ("XMLSource", own, "XML ", Some(("XMLFile", name)))
            }
            Some(Format::Folder(o)) => {
                let own = format!(
                    "ImportByReference=\"{}\" PictureAndMovieImport=\"{}\" IncludeEnclosedFolders=\"{}\" ",
                    tf(o.by_reference),
                    tf(o.pictures),
                    tf(o.subfolders)
                );
                let dir = paths.first().map(SourcePath::display).unwrap_or_default();
                let dir = dir.trim_end_matches('/').rsplit(['/', ':']).next();
                let dir = dir.unwrap_or_default().to_string();
                ("Folder", own, "BTCH", Some(("FolderName", dir)))
            }
            // The form of the others was not observed.
            _ => return,
        };
        w.empty("DataSourceType", at!["value" => source]);
        w.0.push_str(&format!(
            "<Profile {own}FieldDelimiter=\"&#09;\" IsPredefined=\"-1\" FieldNameRow=\"-1\" DataType=\"{kind}\">"
        ));
        if let Some((tag, t)) = child {
            w.text(tag, &[], &t);
        }
        w.0.push_str("</Profile>");
        w.text("UniversalPathList", &[], &path_lines(paths));
        let Some((occ, method, bits, charset, map)) = order else {
            return;
        };
        let word =
            |t: &[(&'static str, u8)], b: u8| t.iter().find(|e| e.1 == b).map_or("", |e| e.0);
        let bit = |b: u8| tf(bits & b != 0);
        w.empty(
            "ImportOptions",
            at![
                "CharacterSet" => word(&odbc::CHARSETS, charset),
                "KeepOriginalData" => bit(odbc::KEEP_ORIGINAL),
                "PreserveContainer" => bit(odbc::KEEP_CONTAINERS),
                "MatchFieldNames" => bit(textio::BY_NAME),
                "AutoEnter" => bit(textio::AUTO_ENTER),
                "SplitRepetitions" => bit(odbc::SPLIT),
                "AddRemainingRecords" => bit(textio::ADD_REMAINING),
                "method" => word(&odbc::METHODS, method),
            ],
        );
        w.empty("Table", at!["id" => occ, "name" => self.occ_name(occ)]);
        let names = self.fields_of(occ);
        let f0 = s.raw.get(&0xF0).and_then(|v| read_f0(v));
        let f0: BTreeMap<u32, u8> = f0.map(|f| f.1.into_iter().collect()).unwrap_or_default();
        w.el("TargetFields", &[], |w| {
            for (f, m) in map {
                let m = ["Import", "DoNotImport", "Match"].get(usize::from(m));
                w.empty(
                    "Field",
                    at![
                        "FieldOptions" => f0.get(&f).copied().unwrap_or(0),
                        "map" => m.unwrap_or(&"DoNotImport"),
                        "id" => f,
                        "name" => names.get(&f).cloned().unwrap_or_default(),
                    ],
                );
            }
        });
    }

    /// `<BaseCraft>`: what `s` stores and no other element says.
    pub(super) fn extra(&self, w: &mut W, s: &Step) {
        let mut x = W::default();
        let mut lost = false;
        match s.reference {
            Some(ObjRef::Variable) => x.empty("Variable", &[]),
            Some(ObjRef::Object(id)) if id != 0 && !self.object_named(s) => {
                let file = self
                    .layouts_file(s)
                    .or_else(|| elsewhere(s).map(|n| self.source_key(n)));
                if s.code == TRUNCATE_TABLE {
                    let n = self.tables.entries.get(&id).map(|t| t.name.as_str());
                    x.empty("Object", at!["table" => n.unwrap_or_default()]);
                } else if let Some(file) = file {
                    x.empty("Object", at!["id" => id, "file" => file]);
                } else {
                    lost = true;
                }
            }
            _ => {}
        }
        match s.source {
            None => {}
            Some(0) => x.empty("Source", &[]),
            // In `<FileReference>`.
            Some(_) if matches!(s.code, scripts::OPEN_FILE | scripts::CLOSE_FILE) => {}
            Some(n) => x.empty("Source", at!["file" => self.source_key(n)]),
        }
        if let Some(order) = &s.sort {
            x.el("Sort", at!["options" => s.sort_options], |x| {
                for e in order {
                    self.sort_key(x, e);
                }
            });
        }
        if let Some(list) = &s.requests {
            x.el("Requests", &[], |x| {
                for r in list {
                    x.el("Request", at!["omit" => tf(r.omit)], |x| {
                        for (f, text) in &r.criteria {
                            x.el("Find", &[], |x| {
                                self.field_ref(x, f.occurrence, f.field);
                                x.text("Text", &[], text);
                            });
                        }
                    });
                }
            });
        }
        // These have all their parts in their own elements.
        let own = matches!(
            s.code,
            scripts::SHOW_CUSTOM_DIALOG | scripts::SAVE_RECORDS_AS_EXCEL
        );
        for (n, p) in s.parts.iter().filter(|_| !own) {
            lost |= p.k10.is_some();
            let mut a = vec![];
            a.extend(p.k03.as_ref().map(|v| ("value", hex(v))));
            a.extend(p.table.map(|t| ("table", self.occ_name(t))));
            let paths = (p.paths.as_ref()).filter(|_| *n != 0 || !PATH_STEPS.contains(&s.code));
            a.extend(paths.map(|l| ("paths", path_lines(l))));
            if !a.is_empty() {
                a.insert(0, ("n", n.to_string()));
                x.empty("Part", &a);
            }
        }
        for (k, v) in &s.raw {
            match k {
                0x84 => lost |= self.import_order(&mut x, s, v).is_none(),
                0x85 => lost |= self.export_order(&mut x, v).is_none(),
                // Written with the import order.
                0xF0 if s.raw.contains_key(&0x84) => {}
                // An ODBC source that does not read holds a password.
                0x86 if v.starts_with(b"ODBC") => lost = true,
                0xF0 | 0x0A => lost = true,
                _ => x.text("Raw", at!["key" => k], &hex(v)),
            }
        }
        for (k, v) in s.kept.iter().filter(|(k, _)| k.kind == ItemKind::Value) {
            match k.full.as_slice() {
                // A number (a PDF step's source, Loop's flush…).
                [n] if n.len() == 2 && v.len() <= 8 => {
                    x.text("Item", at!["key" => hex(n)], &hex(v));
                }
                // The identifier of the step it was copied from.
                [n] if *n == [0xD9] => {}
                _ => lost = true,
            }
        }
        if lost {
            x.empty("Lost", &[]);
        }
        if !x.0.is_empty() {
            w.el("BaseCraft", &[], |w| w.0.push_str(&x.0));
        }
    }

    fn sort_key(&self, x: &mut W, e: &SortEntry) {
        let mut a = vec![
            ("direction", e.direction.to_string()),
            ("language", e.language.to_string()),
            ("repetition", hex(&e.rep)),
            ("flag", hex(&e.flag)),
        ];
        if let Some(n) = e.value_list {
            let all = read_value_lists(self.file).unwrap_or_default();
            let name = all.get(&n).map(|l| l.name.clone());
            a.push(("valueList", name.unwrap_or_default()));
        }
        x.el("Key", &a, |x| {
            self.field_ref(x, e.occ, e.field);
            if let Some((o, f)) = e.summary {
                x.el("Summary", &[], |x| self.field_ref(x, o, f));
            }
        });
    }

    /// Keys `84` and `F0` by names.
    fn import_order(&self, x: &mut W, s: &Step, k84: &[u8]) -> Option<()> {
        let (occ, method, options, charset, map) = odbc::read_84(k84)?;
        let f0 = match s.raw.get(&0xF0) {
            Some(v) => Some(read_f0(v)?),
            None => None,
        };
        let names = self.fields_of(occ);
        let name = |f: u32| names.get(&f).cloned().unwrap_or_default();
        let head = hex(&[method, options, charset]);
        let a = at!["table" => self.occ_name(occ), "options" => head];
        x.el("ImportOrder", a, |x| {
            for (f, m) in map {
                x.empty("Field", at!["name" => name(f), "map" => m]);
            }
        });
        if let Some((lead, list)) = f0 {
            x.el("EntryOptions", at!["lead" => lead], |x| {
                for (f, v) in list {
                    x.empty("Field", at!["name" => name(f), "value" => v]);
                }
            });
        }
        Some(())
    }

    /// Key `85` by names.
    fn export_order(&self, x: &mut W, k85: &[u8]) -> Option<()> {
        let (order, tail) = textio::take_order(k85)?;
        x.el("ExportOrder", at!["options" => hex(tail)], |x| {
            for (occ, f) in order {
                self.field_ref(x, occ, f);
            }
        });
        Some(())
    }
}

/// The element of a PDF step's file or target.
fn pdf_tag(code: u16) -> &'static str {
    match code {
        APPEND_TO_PDF => "AppendPDFFile",
        OPEN_PDF => "OpenPDFFile",
        _ => "ClosePDFFile",
    }
}

/// An element that changes nothing: every state `False`, no text.
fn is_off(e: &Element) -> bool {
    let none = |v: &str| v.is_empty() || v == "False" || v.ends_with("None");
    e.attrs.iter().all(|(_, v)| none(v))
        && e.children.iter().all(|c| match c {
            Node::El(c) => is_off(c),
            Node::Text(t) => t.trim().is_empty(),
        })
}

/// The elements read for step `code`, beside those of many steps
/// ([`Paster::unread_options`]).
fn known(code: u16) -> &'static [&'static str] {
    use scr24::*;
    match code {
        scripts::SAVE_A_COPY_AS_XML => &["SpecifyJSONOptions", "JSONOptions"],
        scripts::SAVE_A_COPY_AS => &["CreateDirectories", "AutoOpen", "CreateEmail", "SaveAsType"],
        scripts::OPEN_FILE => &["Option", "FileReference"],
        scripts::CLOSE_FILE => &["FileReference"],
        scripts::IMPORT_RECORDS => &[
            "Restore",
            "DataSourceType",
            "Profile",
            "ImportOptions",
            "Table",
            "TargetFields",
        ],
        scripts::PRINT => &["Restore", "PrintSettings"],
        UNDO_REDO => &["UndoRedo"],
        EXPORT_FIELD => &["CreateDirectories", "AutoOpen", "CreateEmail"],
        scripts::GO_TO_RELATED_RECORD => &["ShowInNewWindow", "NewWndStyles"],
        scripts::NEW_WINDOW => &["NewWndStyles"],
        scripts::SHOW_CUSTOM_DIALOG => &["Title", "Message", "Buttons", "InputFields"],
        scripts::RELOOKUP | scripts::REVERT_RECORD | scripts::REPLACE_FIELD_CONTENTS | RECOVER => {
            &["NoInteract"]
        }
        scripts::ARRANGE_ALL_WINDOWS => &["WindowArrangement"],
        scripts::SCROLL_WINDOW => &["ScrollOperation"],
        scripts::CONVERT_FILE => &["DataSourceType"],
        scripts::INSTALL_MENU_SET => &["UseAsFileDefault", "CustomMenuSet"],
        scripts::SAVE_RECORDS_AS_EXCEL => &[
            "NoInteract",
            "CreateDirectories",
            "Restore",
            "AutoOpen",
            "CreateEmail",
            "Profile",
            "WorkSheet",
            "Title",
            "Subject",
            "Author",
            "SaveType",
            "UseFieldNames",
        ],
        scripts::SAVE_RECORDS_AS_PDF => &[
            "Restore",
            "CreateDirectories",
            "AutoOpen",
            "CreateEmail",
            "PDFOptions",
        ],
        SAVE_AS_SNAPSHOT => &["CreateDirectories", "CreateEmail", "SaveType"],
        scripts::INSERT_FROM_URL => &[
            "DontEncodeURL",
            "SelectAll",
            "VerifySSLCertificates",
            "CURLOptions",
        ],
        scripts::PERFORM_JAVASCRIPT => &["ObjectName", "FunctionName", "Parameters"],
        scripts::CREATE_DATA_FILE => &["CreateDirectories"],
        scripts::EXECUTE_DATA_API => &["SelectAll"],
        SAVE_AS_JSONL => &[
            "CreateDirectories",
            "AutoOpen",
            "CreateEmail",
            "FineTuneFormat",
            "SaveAsJSONL",
        ],
        APPEND_TO_PDF => &["AppendPDFFile"],
        OPEN_PDF => &["OpenPDFFile"],
        CLOSE_PDF => &["CreateDirectories", "ClosePDFFile"],
        _ => &[],
    }
}

/// The name of a [`source_key`].
fn key_name(key: Option<&str>) -> &str {
    key.and_then(|k| k.split('|').next()).unwrap_or_default()
}

/// (Name, number in attribute `a`) of each `<Field>` of `l`.
fn named_bytes<'a>(l: &'a Element, a: &str) -> Vec<(&'a str, u8)> {
    l.all("Field")
        .map(|f| (f.attr("name").unwrap_or_default(), num(f, a).unwrap_or(0)))
        .collect()
}

impl Paster<'_> {
    fn skip(&mut self, what: &str, why: &str) {
        self.out.skipped.push(format!("{what}: {why}"));
    }

    /// The data source a [`source_key`] names.
    pub(super) fn source_named(&self, key: &str) -> Result<Option<u32>, ClipError> {
        let all = read_sources(self.file).map_err(file_err)?;
        Ok(all.values().find(|d| source_key(d) == key).map(|d| d.id))
    }

    fn occurrence(&self, name: &str) -> Result<Option<(u32, Option<OccDef>)>, ClipError> {
        let all = self.occurrences()?;
        let o = all.entries.values().find(|o| o.name == name);
        Ok(o.map(|o| (o.id, o.link.as_deref().and_then(OccDef::parse))))
    }

    /// A step to refuse (CLP-D1 R11): of a kind nothing can run.
    pub(super) fn unknown_step(&mut self, e: &Element) -> bool {
        let known = num::<u16>(e, "id").is_some_and(|c| step_name(c).is_some());
        if !known {
            let n = e.attr("name").filter(|n| !n.is_empty());
            let what = format!("step {}", n.or(e.attr("id")).unwrap_or_default());
            self.skip(&what, "unknown step");
        }
        !known
    }

    /// SCR-18: an account step. Its password is never in the XML; an
    /// option that does not read turns the step off, so that it cannot
    /// allow more than the one copied.
    pub(super) fn account_step(&mut self, e: &Element, what: &str) -> Option<Step> {
        let a = AccountStep::<String>::from_element(e)?;
        let mut action = a.action;
        let mut off = false;
        // BaseCraft's form up to 0.1.6, without FileMaker's elements.
        if kid(e, "Options").is_some() {
            let why = "options of an older BaseCraft; the step is disabled";
            self.skip(what, why);
            off = true;
        }
        if let AccountAction::Add { set, .. } = &mut action
            && *set == 0
            && let Some(p) = kid(e, "PrivilegeSet")
        {
            let name = p.attr("name").unwrap_or_default();
            if !name.is_empty() || num::<u32>(p, "id") != Some(0) {
                let sets = tables::read_catalog(self.file, &PRIVILEGE_SETS).ok();
                let found = sets.and_then(|c| c.entries.into_values().find(|s| s.name == name));
                match found.filter(|_| !name.is_empty()) {
                    Some(s) => *set = s.id,
                    None => self.skip(what, &format!("unknown privilege set {name}")),
                }
            }
        }
        if let AccountAction::Enable { .. } = action {
            let op = kid(e, "AccountOperation").and_then(|o| o.attr("value"));
            if !off && !matches!(op, Some("Activate" | "Deactivate")) {
                self.skip(what, "unknown operation; the step is disabled");
                off = true;
            }
        }
        let kind = kid(e, "AddAccount").and_then(|k| kid(k, "AccountType"));
        if let Some(k) = kind.map(Element::text).filter(|k| k != "FileMaker") {
            self.skip(what, &format!("account type {k}; the step is disabled"));
            off = true;
        }
        let password = (a.password.as_ref())
            .and_then(|p| self.compile(&p.0, CalcSite::Step, what))
            .map(accountsteps::Secret);
        let asks = !matches!(
            a.code(),
            accountsteps::DELETE_ACCOUNT | accountsteps::ENABLE_ACCOUNT
        );
        if asks && password.is_none() {
            self.skip(what, "the password must be entered again");
        }
        let name = (a.name.as_ref()).and_then(|n| self.compile(n, CalcSite::Step, what));
        self.unread(
            e,
            what,
            &[
                "Options",
                "NoInteract",
                "ChgPwdOnNextLogin",
                "AccountName",
                "PrivilegeSet",
                "AddAccount",
                "AccountOperation",
                "Password",
            ],
        );
        let made = AccountStep {
            enabled: a.enabled && !off,
            collapsed: a.collapsed,
            action,
            name,
            password,
            no_dialog: a.no_dialog,
            option_given: a.option_given,
        };
        Some(made.to_step())
    }

    /// Lists the children of `e` that say something and are not `read`.
    pub(super) fn unread(&mut self, e: &Element, what: &str, read: &[&str]) {
        let mut names: Vec<&str> = vec![];
        for c in &e.children {
            if let Node::El(c) = c
                && c.name != "DisableStepCollapsed"
                && !read.contains(&c.name.as_str())
                && !names.contains(&c.name.as_str())
                // (A hostile snippet: thousands of names.)
                && names.len() < 50
                && !is_off(c)
            {
                names.push(&c.name);
            }
        }
        if !names.is_empty() {
            self.skip(what, &format!("options not pasted: {}", names.join(", ")));
        }
    }

    /// FileMaker's XML (without `<Options>`) of step `s`: lists what was
    /// not read.
    pub(super) fn unread_options(&mut self, e: &Element, s: &Step, what: &str) {
        let mut read = vec!["Field", "Repetition", "Name", "Calculation", "BaseCraft"];
        read.extend(known(s.code));
        for (codes, tag) in [
            (&SCRIPT_STEPS[..], "Script"),
            (&LAYOUT_STEPS[..], "Layout"),
            (&PATH_STEPS[..], "UniversalPathList"),
            (&DIALOG_STEPS[..], "NoInteract"),
        ] {
            if codes.contains(&s.code) {
                read.push(tag);
            }
        }
        self.unread(e, what, &read);
    }

    /// The elements of [`Src::more`] into `s`; `bare`: FileMaker's XML,
    /// without the `<Options>` that gives the flags and parameters.
    pub(super) fn pasted_more(
        &mut self,
        e: &Element,
        s: &mut Step,
        what: &str,
        bare: bool,
    ) -> Result<(), ClipError> {
        let bit = |tag: &str, b: u16| {
            if is_true(kid(e, tag), "state") { b } else { 0 }
        };
        let code = s.code;
        let (mut flags, mut p2, mut param) = (0u16, 0u16, None);
        let variable = s.parts.get(&TARGET_PART).is_some_and(|p| p.name.is_some());
        let target = s.reference.is_some() || variable;
        if matches!(
            code,
            scripts::SAVE_A_COPY_AS
                | scripts::CONVERT_FILE
                | scripts::IMPORT_RECORDS
                | scripts::GET_FILE_EXISTS
                ..=scripts::RENAME_FILE | APPEND_TO_PDF | OPEN_PDF | CLOSE_PDF
        ) && let Some(l) = kid(e, "UniversalPathList")
        {
            let paths = paths_of(&l.text());
            if !paths.is_empty() {
                flags |= scr24::PATH_LIST;
                s.parts.entry(0).or_default().paths = Some(paths);
            }
        }
        // (Print's and Save Records as PDF's: with their other flags.)
        if DIALOG_STEPS.contains(&code)
            && !matches!(code, scripts::PRINT | scripts::SAVE_RECORDS_AS_PDF)
        {
            flags |= bit("NoInteract", scripts::NO_DIALOG);
        }
        match code {
            scripts::SAVE_A_COPY_AS => {
                flags |= crate::copies::COPY_FLAGS & 0x0002
                    | bit("CreateDirectories", scr24::CREATE_FOLDERS);
                p2 |= bit("AutoOpen", scr24::AUTO_OPEN) | bit("CreateEmail", scr24::CREATE_EMAIL);
                let t = kid(e, "SaveAsType").and_then(|t| t.attr("value"));
                param = Some(CopyKind::from_save_as_type(t.unwrap_or("Copy")) as u16);
            }
            scripts::CONVERT_FILE => match kid(e, "DataSourceType").and_then(|t| t.attr("value")) {
                None => {}
                Some("File") => param = Some(1),
                Some(t) => self.skip(what, &format!("source {t}")),
            },
            UNDO_REDO => {
                let action = match kid(e, "UndoRedo").and_then(|t| t.attr("value")) {
                    Some("Redo") => UndoAction::Redo,
                    Some("Toggle") => UndoAction::Toggle,
                    _ => UndoAction::Undo,
                };
                let made = crate::editing::undo_redo(action);
                (flags, param) = (made.flags, Some(made.param));
            }
            scripts::INSTALL_MENU_SET => {
                flags |= scripts::install_menu_set().flags
                    | bit("UseAsFileDefault", scripts::USE_AS_FILE_DEFAULT);
                let set = kid(e, "CustomMenuSet");
                let name = set.and_then(|m| m.attr("name")).unwrap_or_default();
                let id = set.and_then(|m| num::<u32>(m, "id")).unwrap_or(0);
                let all = crate::menus::read_menu_sets(self.file).map_err(file_err)?;
                // CLP-D1 R14: 1 is the standard set; the others by name.
                let found = match id {
                    crate::menus::STANDARD_SET => Some(id),
                    0 if name.is_empty() => Some(0),
                    _ => all.values().find(|m| m.name == name).map(|m| m.id),
                };
                s.reference = Some(ObjRef::Object(found.unwrap_or(0)));
                if found.is_none() {
                    self.skip(what, &format!("unknown menu set {name}"));
                }
            }
            scripts::INSERT_FROM_URL => {
                flags |= bit("DontEncodeURL", DONT_ENCODE) | bit("SelectAll", SELECT_ALL);
                p2 |= bit("VerifySSLCertificates", VERIFY_SSL);
                let c = kid(e, "CURLOptions").and_then(|x| kid(x, "Calculation"));
                if let Some(c) = c.map(Element::text).filter(|c| !c.is_empty())
                    && let Some(c) = self.compile(&c, CalcSite::Step, what)
                {
                    s.parts.entry(CURL_PART).or_default().calc = Some(c);
                }
                flags |= if target { scr24::FIELD } else { 0 };
            }
            APPEND_TO_PDF | OPEN_PDF | CLOSE_PDF => {
                let own = kid(e, pdf_tag(code));
                let kind = own.and_then(|x| kid(x, "PDFSaveType")).map(Element::text);
                if bare {
                    let to = u32::from(kind.is_some_and(|t| t.trim() == "Target"));
                    let key = ItemKey::value(vec![PDF_FROM_KEY.to_vec()]);
                    s.kept.insert(key, to.to_be_bytes().to_vec());
                }
                if code == CLOSE_PDF {
                    flags |= bit("CreateDirectories", scr24::CREATE_FOLDERS);
                    let c = own.and_then(|x| kid(x, "PDFName"));
                    let c = c.and_then(|x| kid(x, "Calculation")).map(Element::text);
                    if let Some(c) = c.and_then(|c| self.compile(&c, CalcSite::Step, what)) {
                        s.parts.entry(1).or_default().calc = Some(c);
                    }
                }
                flags |= if target { scr24::FIELD } else { 0 };
            }
            scripts::CREATE_DATA_FILE => flags |= bit("CreateDirectories", scr24::CREATE_FOLDERS),
            // SCR-17 §2.2.
            scripts::GET_FILE_EXISTS | scripts::GET_FILE_SIZE | scripts::OPEN_DATA_FILE => {
                flags |= 0x0005;
            }
            scripts::OPEN_FILE | scripts::CLOSE_FILE => {
                if let Some(r) = kid(e, "FileReference") {
                    flags |= scripts::FILE_FLAG;
                    let name = r.attr("name").unwrap_or_default();
                    let all = read_sources(self.file).map_err(file_err)?;
                    s.source = all.values().find(|d| d.name == name).map(|d| d.id);
                    if s.source.is_none() {
                        // Without its file, Close File would close this one.
                        s.enabled = false;
                        let why = format!("unknown data source {name}; the step is disabled");
                        self.skip(what, &why);
                    }
                }
                flags |= bit("Option", scripts::OPEN_HIDDEN);
            }
            scripts::IMPORT_RECORDS if bare => self.pasted_import(e, s, what)?,
            _ => {}
        }
        if variable && TARGET_STEPS.contains(&code) {
            s.reference = Some(ObjRef::Variable);
            s.repetition = s.repetition.max(1);
        }
        if bare {
            if s.parts.values().any(|p| p.calc.is_some()) {
                flags |= scripts::HAS_CALC;
            }
            s.flags |= flags;
            s.param2 |= p2;
            s.param = param.unwrap_or(s.param);
        }
        Ok(())
    }

    /// Import Records' elements ([`Src::import`]) into `s`.
    fn pasted_import(&mut self, e: &Element, s: &mut Step, what: &str) -> Result<(), ClipError> {
        let Some(p) = kid(e, "Profile") else {
            return Ok(());
        };
        let on = |a: &str| is_true(Some(p), a);
        let (format, param) = match p.attr("DataType").unwrap_or_default() {
            "TABS" => (Format::Tab, 1),
            "COMS" => (Format::Csv, 1),
            "XML " if p.attr("XMLType") == Some("XMLFile") => (Format::Xml(Grammar::Result), 4),
            "BTCH" => (
                Format::Folder(FolderOptions {
                    subfolders: on("IncludeEnclosedFolders"),
                    pictures: on("PictureAndMovieImport"),
                    by_reference: on("ImportByReference"),
                }),
                2,
            ),
            k => {
                self.skip(what, &format!("import source {}", k.trim()));
                return Ok(());
            }
        };
        if p.attr("XSLType").is_some_and(|x| x != "NoXSL") {
            self.skip(what, "the XSL style sheet");
        }
        let none = textio::ImportOptions {
            format,
            charset: textio::Charset::Windows,
            occurrence: 0,
            method: textio::Method::Add,
            options: 0,
            mapping: vec![],
            auto_enter: vec![],
            source: None,
            xlsx: None,
            xml_file: kid(p, "XMLFile").map(Element::text),
        };
        let Some(made) = textio::import_records_step(vec![], &none) else {
            self.skip(what, "file name too long");
            return Ok(());
        };
        let keys = made
            .raw
            .into_iter()
            .filter(|(k, _)| matches!(k, 0x86 | 0x87));
        s.raw.extend(keys);
        (s.param, s.param2) = (param, made.param2);
        // The bits every step of the specs has.
        s.flags |= made.flags & !scripts::NO_DIALOG;
        let Some(t) = kid(e, "TargetFields") else {
            return Ok(());
        };
        let o = kid(e, "ImportOptions");
        let word = |a: &str, t: &[(&str, u8)]| {
            let v = o.and_then(|o| o.attr(a));
            t.iter().find(|x| Some(x.0) == v).map_or(0, |x| x.1)
        };
        let bits = [
            ("KeepOriginalData", odbc::KEEP_ORIGINAL),
            ("PreserveContainer", odbc::KEEP_CONTAINERS),
            ("MatchFieldNames", textio::BY_NAME),
            ("AutoEnter", textio::AUTO_ENTER),
            ("SplitRepetitions", odbc::SPLIT),
            ("AddRemainingRecords", textio::ADD_REMAINING),
        ];
        let bits = bits.iter().filter(|(a, _)| is_true(o, a));
        let bits = bits.fold(0, |b, (_, n)| b | n);
        let head = [
            word("method", &odbc::METHODS),
            bits,
            word("CharacterSet", &odbc::CHARSETS),
        ];
        let map = |f: &Element| match f.attr("map") {
            Some("Import") => 0,
            Some("Match") => 2,
            _ => 1,
        };
        let list: Vec<(&str, u8)> = kids(t, "Field")
            .map(|f| (f.attr("name").unwrap_or_default(), map(f)))
            .collect();
        let table = kid(e, "Table").and_then(|t| t.attr("name"));
        let auto = Some((0, named_bytes(t, "FieldOptions")));
        self.import_map(s, what, table.unwrap_or_default(), head, &list, auto)
    }

    /// Keys `84` and `F0`. Source column *k* goes to target *k*, so an
    /// order with an unknown field before the last one imported is dropped
    /// whole: the others would take the wrong columns.
    fn import_map(
        &mut self,
        s: &mut Step,
        what: &str,
        table: &str,
        head: [u8; 3],
        list: &[(&str, u8)],
        auto: Option<(u8, Vec<(&str, u8)>)>,
    ) -> Result<(), ClipError> {
        let occ = self.occurrence(table)?;
        let Some((occ, d)) = occ.and_then(|(n, d)| Some((n, d.filter(|d| d.source == 0)?))) else {
            self.skip(what, &format!("import order, unknown table {table}"));
            return Ok(());
        };
        let fc = read_fields(self.file, d.table).map_err(file_err)?;
        let names: BTreeMap<String, u32> =
            fc.fields.into_values().map(|f| (f.name, f.id)).collect();
        let used = list.iter().rposition(|f| f.1 != 1).map_or(0, |n| n + 1);
        if let Some((n, _)) = (list[..used].iter()).find(|(n, _)| !names.contains_key(*n)) {
            self.skip(what, &format!("import order, unknown field {n}"));
            return Ok(());
        }
        let ids = |l: &[(&str, u8)]| -> Vec<(u32, u8)> {
            l.iter()
                .filter_map(|(n, v)| Some((*names.get(*n)?, *v)))
                .collect()
        };
        let k84 = odbc::write_84(&(occ, head[0], head[1], head[2], ids(list)));
        let f0 = match auto {
            Some((lead, l)) => write_f0(lead, &ids(&l)).map(Some),
            None => Some(None),
        };
        let (Some(k84), Some(f0)) = (k84, f0) else {
            self.skip(what, "import order too long");
            return Ok(());
        };
        s.raw.insert(0x84, k84);
        s.raw.extend(f0.map(|v| (0xF0, v)));
        Ok(())
    }

    /// `<BaseCraft>` ([`Src::extra`]) into `s`.
    pub(super) fn pasted_extra(
        &mut self,
        e: &Element,
        s: &mut Step,
        what: &str,
    ) -> Result<(), ClipError> {
        let Some(x) = kid(e, "BaseCraft") else {
            return Ok(());
        };
        if kid(x, "Lost").is_some() {
            self.skip(what, "some options could not be copied");
        }
        if kid(x, "Variable").is_some() {
            s.reference = Some(ObjRef::Variable);
        }
        for p in kids(x, "Part") {
            let Some(n) = num::<u16>(p, "n") else {
                continue;
            };
            if let Some(t) = p.attr("table") {
                match self.occurrence(t)? {
                    Some((o, _)) => s.parts.entry(n).or_default().table = Some(o),
                    None => self.skip(what, &format!("unknown table {t}")),
                }
            }
            if let Some(v) = p.attr("value").and_then(unhex) {
                s.parts.entry(n).or_default().k03 = Some(v);
            }
            if let Some(l) = p.attr("paths") {
                s.parts.entry(n).or_default().paths = Some(paths_of(l));
            }
        }
        if let Some(src) = kid(x, "Source") {
            let key = src.attr("file");
            s.source = match key {
                None => Some(0),
                Some(key) => self.source_named(key)?,
            };
            if s.source.is_none() {
                s.enabled = false;
                let name = key_name(key);
                let why = format!("unknown data source {name}; the step is disabled");
                self.skip(what, &why);
            }
        }
        if let Some(o) = kid(x, "Object") {
            self.pasted_object(o, s, what)?;
        }
        if let Some(l) = kid(x, "Sort") {
            s.sort_options = num(l, "options").unwrap_or(0);
            let mut order = vec![];
            for k in kids(l, "Key") {
                order.extend(self.pasted_key(k, what)?);
            }
            // With none of its fields left, the step has no order.
            s.sort = (!order.is_empty() || kid(l, "Key").is_none()).then_some(order);
        }
        if let Some(l) = kid(x, "Requests") {
            s.requests = self.pasted_requests(l)?;
            if s.requests.is_none() && s.code == scripts::ENTER_FIND_MODE {
                // Off, the steps after it would write in the record itself.
                self.skip(what, "find requests with an unknown field");
            } else if s.requests.is_none() {
                // One criterion less would find more records.
                s.enabled = false;
                let why = "find requests with an unknown field; the step is disabled";
                self.skip(what, why);
            }
        }
        for r in kids(x, "Raw") {
            if let (Some(k), Some(v)) = (num::<u8>(r, "key"), unhex(&r.text()))
                && scripts::RAW_KEYS.contains(&k)
            {
                s.raw.insert(k, v);
            }
        }
        for i in kids(x, "Item") {
            let k = i.attr("key").and_then(unhex).filter(|k| k.len() == 2);
            let v = unhex(&i.text()).filter(|v| v.len() <= 8);
            if let (Some(k), Some(v)) = (k, v) {
                s.kept.insert(ItemKey::value(vec![k]), v);
            }
        }
        if let Some(l) = kid(x, "ImportOrder") {
            let head = l.attr("options").and_then(unhex).unwrap_or_default();
            let head = <[u8; 3]>::try_from(head).unwrap_or_default();
            let auto = kid(x, "EntryOptions");
            let auto = auto.map(|a| (num(a, "lead").unwrap_or(0), named_bytes(a, "value")));
            let table = l.attr("table").unwrap_or_default();
            self.import_map(s, what, table, head, &named_bytes(l, "map"), auto)?;
        }
        if let Some(l) = kid(x, "ExportOrder") {
            let mut order = vec![];
            for f in kids(l, "Field") {
                match self.field_ref(f)? {
                    Some(r) => order.push((r.occurrence, r.field)),
                    None => {
                        let n = f.attr("name").unwrap_or_default();
                        self.skip(what, &format!("export order, unknown field {n}"));
                    }
                }
            }
            let tail = l.attr("options").and_then(unhex).unwrap_or_default();
            s.raw.insert(0x85, [vec![0, 0], tail].concat());
            if textio::set_export_order(s, &order).is_none() {
                s.raw.remove(&0x85);
                self.skip(what, "export order too long");
            }
        }
        Ok(())
    }

    fn pasted_object(&mut self, o: &Element, s: &mut Step, what: &str) -> Result<(), ClipError> {
        if let Some(name) = o.attr("table") {
            let all = tables::read_catalog(self.file, &tables::TABLES).map_err(file_err)?;
            let id = (all.entries.values())
                .find(|t| t.name == name)
                .map(|t| t.id);
            s.reference = id.map(ObjRef::Object);
            if id.is_none() {
                s.param = 0;
                self.skip(what, &format!("unknown table {name}"));
            }
            return Ok(());
        }
        // An object of another file, which the step's source, or that of
        // its table, must be here too.
        let source = match elsewhere(s) {
            Some(n) => n,
            None => {
                let occ = s.parts.get(&0).and_then(|p| p.table);
                let all = self.occurrences()?;
                occ.and_then(|n| OccDef::parse(all.entries.get(&n)?.link.as_deref()?))
                    .map_or(0, |d| d.source)
            }
        };
        let key = o.attr("file");
        let same = source != 0 && self.source_named(key.unwrap_or_default())? == Some(source);
        match num::<u32>(o, "id").filter(|_| same) {
            Some(id) => s.reference = Some(ObjRef::Object(id)),
            None => self.skip(what, &format!("script or layout of {}", key_name(key))),
        }
        Ok(())
    }

    fn pasted_key(&mut self, k: &Element, what: &str) -> Result<Option<SortEntry>, ClipError> {
        let field = |me: &mut Self, f: Option<&Element>| -> Result<Option<FieldRef>, ClipError> {
            let Some(f) = f else {
                return Ok(None);
            };
            let r = me.field_ref(f)?;
            if r.is_none() {
                let n = f.attr("name").unwrap_or_default();
                me.skip(what, &format!("sort order, unknown field {n}"));
            }
            Ok(r)
        };
        let Some(r) = field(self, kid(k, "Field"))? else {
            return Ok(None);
        };
        let two = |a| k.attr(a).and_then(unhex).and_then(|v| v.try_into().ok());
        let mut e = SortEntry::new(r.occurrence, r.field, false);
        e.direction = num(k, "direction").unwrap_or(0);
        e.language = num(k, "language").unwrap_or(0);
        e.rep = two("repetition").unwrap_or(e.rep);
        e.flag = two("flag").unwrap_or(e.flag);
        let by = kid(k, "Summary").and_then(|s| kid(s, "Field"));
        e.summary = field(self, by)?.map(|r| (r.occurrence, r.field));
        if let Some(n) = k.attr("valueList") {
            let all = read_value_lists(self.file).map_err(file_err)?;
            e.value_list = all.values().find(|l| l.name == n).map(|l| l.id);
            if e.value_list.is_none() {
                e.direction = 0;
                self.skip(what, &format!("sort order, unknown value list {n}"));
            }
        }
        Ok(Some(e))
    }

    /// `None`: a criterion's field is not in this file.
    fn pasted_requests(&self, l: &Element) -> Result<Option<Vec<StoredRequest>>, ClipError> {
        let mut out = vec![];
        for r in kids(l, "Request") {
            let mut q = StoredRequest {
                omit: r.attr("omit") == Some("True"),
                criteria: vec![],
            };
            for c in kids(r, "Find") {
                let f = match kid(c, "Field") {
                    Some(f) => self.field_ref(f)?,
                    None => None,
                };
                let Some(f) = f else {
                    return Ok(None);
                };
                let text = kid(c, "Text").map(Element::text).unwrap_or_default();
                q.criteria.push((f, text));
            }
            out.push(q);
        }
        Ok(Some(out))
    }
}
