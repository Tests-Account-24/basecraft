//! ADD-01 v1.0: add-on packages (« extensions »): creating one from a
//! file (step 96, *Enregistrer une copie en tant que module d'extension*),
//! the package format, installing it into a file and uninstalling it.
//!
//! - [`build_package`] makes the package's files: `info.json`, 11
//!   `info_<lang>.json`, 11 string tables `<lang>.xml` ([`string_id`]),
//!   `template.xml` and 11 `records_<lang>.xml`
//!   ([`crate::xmlcopy::save_as_addon`], IO-07's writers), 3 empty icons;
//! - [`create_package`] writes them to `<dir>/<name>/` and the archive
//!   `<dir>/<name>.fmaddon` ([`crate::xar`]); [`default_dir`] is
//!   FileMaker's `%LOCALAPPDATA%\FileMaker\Extensions\AddonModules`;
//! - [`install`] reads `template.xml`, resolves the string IDs through a
//!   string table and creates the base tables, occurrences,
//!   relationships, fields, layouts and scripts with this crate's writers;
//!   records are never imported (§2.4);
//! - [`uninstall`] removes what [`install`] added, from its [`Manifest`].
//!
//! Choices, each 🔸 or silent in the spec:
//! - `Creation_BuildID` is BaseCraft's own ([`build_id`]), never
//!   FileMaker's; the JSON files are LF, without a BOM (the observed sizes,
//!   227 / 198 bytes, are not reproduced);
//! - the string table is the bare sequence of `DynamicTemplateString`
//!   entries after the BOM (no XML declaration, no root), each StringID
//!   once, in the order the template meets them; every field reference
//!   uses the base-table field ID (`com.fmi.tableoccurrence.field.` and
//!   `com.fmi.basedirectory.` are not produced: no base directory is
//!   modelled);
//! - `template.xml` nests each table's fields and each script's steps
//!   (see [`crate::xmlcopy::save_as_addon`]); `records_<lang>.xml` has one
//!   `Records` per base table;
//! - step 96's `LinkAvail` is not read (its meaning is unknown); the step
//!   writes to [`default_dir`] and the root `timestamp` is UTC
//!   `YYYY-MM-DDTHH:MM:SS`;
//! - a data source is found when one of its `file:` paths (relative to the
//!   source file's folder, also tried with `.fmp12`) or absolute
//!   `filewin:` / `filemac:` paths is a file; a variable path counts as
//!   found; the alert names the first path's file;
//! - installing: a conflicting name of a base table, occurrence, layout or
//!   script gets « 2 », then « 3 »… (case ignored); the occurrence named
//!   like its base table (else its first one) becomes the table's own
//!   occurrence; the target's default fields that the template also has
//!   (same name and type) are kept, with their options, the others
//!   deleted; the other fields are created plain (type, repetitions,
//!   comment): auto-enter, validation and storage options are not carried,
//!   calculation and summary fields are skipped (their formulas are text
//!   in the template, which this crate does not compile); occurrences keep
//!   the default frame and colour; layouts get their parts, width and
//!   their top-level text and field objects (others skipped); steps keep
//!   code, state, options and their field / script / layout reference,
//!   calculations are dropped. Everything skipped is listed in
//!   [`Manifest::skipped`]. A failed install leaves the file unchanged;
//! - FileMaker's record of an installed add-on is unknown: [`Manifest`] is
//!   in memory, the items the install changed with their values before and
//!   after. [`uninstall`] (box checked) puts back each item still as the
//!   install left it and removes the installed tables' whole subtrees (so
//!   records entered since go with them); items changed since are left and
//!   counted. Unchecked, *Renommer extension* and placing an add-on on a
//!   layout are not implemented.

use std::collections::BTreeMap;
use std::fmt::Debug;
use std::path::{Path, PathBuf};

use crate::fields::{DataType, NewField, create_field, delete_field, read_fields};
use crate::layouts::{
    self, Bounds, NewKind, NewObject, Part, Place, add_object, create_layout, field_record,
    set_layout_width, set_object_name, set_parts, text_record,
};
use crate::occurrences::{DataSource, OccDef, create_occurrence, rename_occurrence};
use crate::relations::{
    CREATE_1, CREATE_2, Criterion, DELETE_1, DELETE_2, Op, RelDef, create_relationship,
};
use crate::runtime::{COMMAND_INVALID, FILE_MISSING, FileSystem};
use crate::scripts::{self, FieldRef, ObjRef, ScriptDef, Step, create_script, replace_steps};
use crate::tables::{self, Author, create_table, key_number};
use crate::tree::ItemKey;
use crate::update::Layout;
use crate::xmlcopy::{AddonName, Options, save_as_addon};
use crate::xmlimport::{Element, Node, parse};

/// The 11 languages of a package (§2.2).
pub const LANGS: [&str; 11] = [
    "de", "en", "es", "fr", "it", "ja", "ko", "nl", "pt", "sv", "zh",
];
/// The empty icon placeholders.
pub const ICONS: [&str; 3] = ["icon.png", "icon@2x.png", "preview.png"];
/// `info.json` defaults.
pub const ATTRIBUTION: &str = "Claris";
pub const URL: &str = "https://claris.com";
pub const ICON_COLOR: &str = "#7F7F7F";
pub const VERSION: &str = "1.0";
/// `info_<lang>.json` placeholders.
pub const DESCRIPTION: &str = "*** DESCRIPTION MISSING *** - DNL";
pub const CATEGORY: &str = "___...___";

/// The alert of a missing external file (§2.1).
pub fn not_found_alert(name: &str) -> String {
    format!("Le fichier “{name}” n'a pas pu être ouvert. (Introuvable)")
}

/// FileMaker's package folder, `%LOCALAPPDATA%\FileMaker\Extensions\AddonModules`.
pub fn default_dir() -> Option<PathBuf> {
    let base = std::env::var_os("LOCALAPPDATA")?;
    Some(
        PathBuf::from(base)
            .join("FileMaker")
            .join("Extensions")
            .join("AddonModules"),
    )
}

/// 🔸 `Creation_BuildID`: BaseCraft's own version in FileMaker's layout
/// (26.0.1 build 51 → `260010051`: major, minor, 2-digit patch, 4-digit
/// build; BaseCraft has no build number, 0).
pub fn build_id() -> String {
    let n = |s: &str| s.parse::<u64>().unwrap_or(0);
    let v = n(env!("CARGO_PKG_VERSION_MAJOR")) * 10_000_000
        + n(env!("CARGO_PKG_VERSION_MINOR")) * 1_000_000
        + n(env!("CARGO_PKG_VERSION_PATCH")) * 10_000;
    v.to_string()
}

/// §2.3: `prefix` + the upper-case hex MD5 of `text` in UTF-16 BE.
pub fn string_id(prefix: &str, text: &str) -> String {
    let be: Vec<u8> = text.encode_utf16().flat_map(u16::to_be_bytes).collect();
    let h: String = crate::containers::md5(&be)
        .iter()
        .map(|b| format!("{b:02X}"))
        .collect();
    format!("{prefix}{h}")
}

/// The kind prefix of a name (§2.3).
pub fn prefix(n: AddonName<'_>) -> String {
    match n {
        AddonName::Table(_) => "com.fmi.basetable.".into(),
        AddonName::Field { table, .. } => format!("com.fmi.basetable.field.{table}::"),
        AddonName::FieldComment { table, .. } => format!("com.fmi.basetable.field.{table}::text."),
        AddonName::Occurrence(_) => "com.fmi.tableoccurrence.".into(),
        AddonName::Layout(_) => "com.fmi.layout.".into(),
        AddonName::LayoutObject(_) => "com.fmi.layoutobject.".into(),
        AddonName::LayoutText(_) => "com.fmi.layoutobject.text.".into(),
        AddonName::Script(_) => "com.fmi.script.".into(),
    }
}

fn readable(n: AddonName<'_>) -> &str {
    match n {
        AddonName::Table(s)
        | AddonName::Occurrence(s)
        | AddonName::Layout(s)
        | AddonName::LayoutObject(s)
        | AddonName::LayoutText(s)
        | AddonName::Script(s)
        | AddonName::Field { name: s, .. }
        | AddonName::FieldComment { text: s, .. } => s,
    }
}

/// One `DynamicTemplateString` (`TargetText` = `SourceText` as created).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StringEntry {
    pub id: String,
    pub source: String,
    pub target: String,
    pub comment: String,
}

fn esc(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
}

/// A string table `<lang>.xml`: BOM, then the entries.
pub fn write_strings(entries: &[StringEntry]) -> Vec<u8> {
    let mut s = String::from("\u{FEFF}");
    for e in entries {
        s.push_str(&format!(
            "<DynamicTemplateString>\n\t<StringID>{}</StringID>\n\t<SourceText>{}</SourceText>\n\t<TargetText>{}</TargetText>\n\t<Comment>{}</Comment>\n</DynamicTemplateString>\n",
            esc(&e.id),
            esc(&e.source),
            esc(&e.target),
            esc(&e.comment)
        ));
    }
    s.into_bytes()
}

/// The entries of a string table.
pub fn read_strings(bytes: &[u8]) -> Result<Vec<StringEntry>, AddonError> {
    let text = xml_text(bytes).ok_or(AddonError::Package("string table"))?;
    let text = text.trim_start_matches('\u{FEFF}');
    let text = match text.find("?>") {
        Some(i) if text.trim_start().starts_with("<?xml") => &text[i + 2..],
        _ => text,
    };
    let root = parse(&format!("<r>{text}</r>")).map_err(|_| AddonError::Package("string table"))?;
    let t = |e: &Element, n: &str| e.all(n).next().map(Element::text).unwrap_or_default();
    Ok(root
        .all("DynamicTemplateString")
        .map(|e| StringEntry {
            id: t(e, "StringID"),
            source: t(e, "SourceText"),
            target: t(e, "TargetText"),
            comment: t(e, "Comment"),
        })
        .collect())
}

/// ADD-01 v1.1 §2.4.1: a package's XML file as text, UTF-8 (BaseCraft's
/// and FileMaker's own writer) or UTF-16 LE / BE after its BOM (the
/// supplied add-ons).
pub fn xml_text(bytes: &[u8]) -> Option<String> {
    let utf16 = |be: bool| {
        let units: Vec<u16> = (bytes[2..].as_chunks::<2>().0.iter())
            .map(|&c| {
                if be {
                    u16::from_be_bytes(c)
                } else {
                    u16::from_le_bytes(c)
                }
            })
            .collect();
        String::from_utf16(&units).ok()
    };
    match bytes {
        [0xFF, 0xFE, ..] => utf16(false),
        [0xFE, 0xFF, ..] => utf16(true),
        _ => String::from_utf8(bytes.to_vec()).ok(),
    }
}

/// Why an add-on operation failed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AddonError {
    /// An external data source's file is missing: the alert (§2.1).
    NotFound(String),
    /// The file's schema could not be read or written.
    Schema(String),
    /// A package file is missing or malformed.
    Package(&'static str),
    /// Writing the package failed at this path.
    Write(PathBuf),
}

fn schema<E: Debug>(e: E) -> AddonError {
    AddonError::Schema(format!("{e:?}"))
}

/// A package's files by name inside its folder.
pub type Files = BTreeMap<String, Vec<u8>>;

fn json_list(items: &[&str]) -> String {
    if items.is_empty() {
        return "[ ]".into();
    }
    let q: Vec<String> = items.iter().map(|s| format!("\"{s}\"")).collect();
    format!("[ {} ]", q.join(", "))
}

fn json_str(s: &str) -> String {
    let mut o = String::from("\"");
    for c in s.chars() {
        match c {
            '"' => o.push_str("\\\""),
            '\\' => o.push_str("\\\\"),
            c if u32::from(c) < 0x20 => o.push_str(&format!("\\u{:04x}", u32::from(c))),
            c => o.push(c),
        }
    }
    o.push('"');
    o
}

/// The package files of `file` named `name` (§2.2), without the data
/// source check ([`create_package`] does it).
pub fn build_package(file: &[u8], name: &str, timestamp: &str) -> Result<Files, AddonError> {
    let mut entries: Vec<StringEntry> = vec![];
    let mut id = |n: AddonName<'_>| {
        let p = prefix(n);
        let text = readable(n);
        let sid = string_id(&p, text);
        if !entries.iter().any(|e| e.id == sid) {
            entries.push(StringEntry {
                id: sid.clone(),
                source: text.into(),
                target: text.into(),
                comment: format!("{p}{text}"),
            });
        }
        sid
    };
    let file_name = format!("{name}.fmp12");
    let o = Options {
        file_name: &file_name,
        ..Options::default()
    };
    let (template, records, uuid) = save_as_addon(file, &o, timestamp, &mut id).map_err(schema)?;
    let mut out = Files::new();
    out.insert(
        "info.json".into(),
        format!(
            "{{\n\t\"GUID\" : {},\n\t\"Clients\" : {},\n\t\"Attribution\" : {},\n\t\"URL\" : {},\n\t\"Icon_Color\" : {},\n\t\"Version\" : {},\n\t\"Creation_BuildID\" : {}\n}}",
            json_str(&uuid),
            json_list(&["Pro"]),
            json_str(ATTRIBUTION),
            json_str(URL),
            json_str(ICON_COLOR),
            json_str(VERSION),
            json_str(&build_id()),
        )
        .into_bytes(),
    );
    let info = format!(
        "{{\n\t\"Title\" : {},\n\t\"Description\" : {},\n\t\"Category\" : {},\n\t\"Features\" : {},\n\t\"Optimized\" : {}\n}}",
        json_str(name),
        json_str(DESCRIPTION),
        json_str(CATEGORY),
        json_list(&[]),
        json_list(&["Desktop", "Tablet", "Mobile"]),
    );
    let strings = write_strings(&entries);
    for l in LANGS {
        out.insert(format!("info_{l}.json"), info.clone().into_bytes());
        out.insert(format!("{l}.xml"), strings.clone());
        out.insert(format!("records_{l}.xml"), records.clone().into_bytes());
    }
    out.insert("template.xml".into(), template.into_bytes());
    for i in ICONS {
        out.insert(i.into(), vec![]);
    }
    Ok(out)
}

/// Whether data source `s` of a file in `folder` is found (module notes).
fn source_found(s: &DataSource, folder: &Path, fs: &dyn FileSystem) -> bool {
    s.paths.iter().any(|p| {
        if p.is_variable() {
            return true;
        }
        let f = p.folder();
        let base = if p.scheme == "file" {
            folder.join(format!("{f}{}", p.name))
        } else {
            PathBuf::from(format!("{}{}", f.trim_start_matches('/'), p.name))
        };
        let mut with_ext = base.clone().into_os_string();
        with_ext.push(".fmp12");
        fs.is_file(&base) || fs.is_file(Path::new(&with_ext))
    })
}

/// Step 96 / *Créer une extension*: writes the package of `file` (at
/// `path`) into `dir`: the folder `<name>/` and `<name>.fmaddon`. A missing
/// external file leaves the folder empty and fails with
/// [`AddonError::NotFound`]. Returns the folder.
pub fn create_package(
    file: &[u8],
    path: &Path,
    dir: &Path,
    timestamp: &str,
    fs: &mut dyn FileSystem,
) -> Result<PathBuf, AddonError> {
    let name = path
        .file_stem()
        .and_then(|n| n.to_str())
        .unwrap_or_default()
        .to_string();
    let folder = dir.join(&name);
    if !fs.create_dir_all(&folder) {
        return Err(AddonError::Write(folder));
    }
    let base = path.parent().unwrap_or(Path::new(""));
    let sources = crate::occurrences::read_sources(file).map_err(schema)?;
    if let Some(s) = sources.values().find(|s| !source_found(s, base, fs)) {
        let shown = s.paths.first().map_or(s.name.as_str(), |p| p.name.as_str());
        return Err(AddonError::NotFound(not_found_alert(shown)));
    }
    let files = build_package(file, &name, timestamp)?;
    let mut members: Vec<crate::xar::Member> = vec![(name.clone(), None)];
    for (f, data) in &files {
        let p = folder.join(f);
        if !fs.write(&p, data) {
            return Err(AddonError::Write(p));
        }
        members.push((format!("{name}/{f}"), Some(data.clone())));
    }
    let archive = dir.join(format!("{name}.fmaddon"));
    if !fs.write(&archive, &crate::xar::write(&members)) {
        return Err(AddonError::Write(archive));
    }
    Ok(folder)
}

/// The files of a `.fmaddon` archive (its single top folder dropped).
pub fn read_archive(bytes: &[u8]) -> Result<Files, AddonError> {
    let members = crate::xar::read(bytes).map_err(|_| AddonError::Package("archive"))?;
    Ok(members
        .into_iter()
        .filter_map(|(p, d)| Some((p.split_once('/')?.1.to_string(), d?)))
        .collect())
}

/// The files of a package folder `dir`; `None` when it cannot be read.
pub fn read_folder(dir: &Path, fs: &dyn FileSystem) -> Option<Files> {
    fs.list_dir(dir)?
        .into_iter()
        .filter(|(_, is_dir)| !is_dir)
        .map(|(n, _)| Some((n.clone(), fs.read(&dir.join(&n))?)))
        .collect()
}

/// UTC `YYYY-MM-DDTHH:MM:SS` of `secs` since 1970.
pub fn utc_timestamp(secs: u64) -> String {
    let days = (secs / 86_400) as i64;
    let rem = secs % 86_400;
    // Days to civil date (proleptic Gregorian).
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = yoe + era * 400 + i64::from(m <= 2);
    format!(
        "{y:04}-{m:02}-{d:02}T{:02}:{:02}:{:02}",
        rem / 3600,
        rem / 60 % 60,
        rem % 60
    )
}

/// The step *Enregistrer une copie en tant que module d'extension* (code
/// 96) for the file at `path`, into `dir` (the runtime gives
/// [`default_dir`]). 0, [`FILE_MISSING`] when a data source is missing or
/// there is no folder, else [`COMMAND_INVALID`].
pub fn run_step(file: &[u8], path: &Path, dir: Option<&Path>, fs: &mut dyn FileSystem) -> u16 {
    let Some(dir) = dir else {
        return FILE_MISSING;
    };
    let now = fmlocale::unix_now().as_secs();
    match create_package(file, path, dir, &utc_timestamp(now), fs) {
        Ok(_) => 0,
        Err(AddonError::NotFound(_) | AddonError::Write(_)) => FILE_MISSING,
        Err(_) => COMMAND_INVALID,
    }
}

// ---------------------------------------------------------------- install

/// An item an install changed: key, value before, value after.
pub type Change = (ItemKey, Option<Vec<u8>>, Option<Vec<u8>>);

/// What [`install`] added (module notes).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Manifest {
    /// The package's title.
    pub title: String,
    /// (id, name) of what was created.
    pub tables: Vec<(u32, String)>,
    pub occurrences: Vec<(u32, String)>,
    pub layouts: Vec<(u32, String)>,
    pub scripts: Vec<(u32, String)>,
    /// What the template had that was not installed.
    pub skipped: Vec<String>,
    /// Each item the install changed: key, value before, value after.
    pub changes: Vec<Change>,
}

fn kids<'a>(e: &'a Element, name: &'a str) -> impl Iterator<Item = &'a Element> + 'a {
    e.all(name)
}

fn kid<'a>(e: &'a Element, name: &'a str) -> Option<&'a Element> {
    e.all(name).next()
}

/// The first descendant named `name`.
fn find<'a>(e: &'a Element, name: &str) -> Option<&'a Element> {
    e.children.iter().find_map(|c| match c {
        Node::El(c) if c.name == name => Some(c),
        Node::El(c) => find(c, name),
        Node::Text(_) => None,
    })
}

/// ADD-01 v1.1 §2.4.1: a text object's `<Text><Options>`, its 7.1 in
/// decimal (0 when absent). Found by `kind`, not the localised `type`.
pub fn text_options(o: &Element) -> u64 {
    kid(o, "Text")
        .and_then(|t| kid(t, "Options"))
        .and_then(|e| e.text().trim().parse().ok())
        .unwrap_or(0)
}

fn num<T: std::str::FromStr>(e: &Element, attr: &str) -> Option<T> {
    e.attr(attr)?.trim().parse().ok()
}

fn id_of(e: Option<&Element>) -> u32 {
    e.and_then(|e| num(e, "id")).unwrap_or(0)
}

/// `name`, or `name 2`, `name 3`… not in `taken` (case ignored); taken.
pub(crate) fn unique(name: &str, taken: &mut Vec<String>) -> String {
    let free = |n: &str| !taken.iter().any(|t| t.to_lowercase() == n.to_lowercase());
    let n = (1..)
        .map(|i| match i {
            1 => name.to_string(),
            _ => format!("{name} {i}"),
        })
        .find(|n| free(n))
        .unwrap_or_default();
    taken.push(n.clone());
    n
}

fn data_type(word: &str) -> Option<DataType> {
    match word {
        "Binary" => Some(DataType::Container),
        w => DataType::ALL.into_iter().find(|t| t.word() == w),
    }
}

/// `None`: an operator not in IO-07's list.
fn op(name: &str) -> Option<Op> {
    Some(match name {
        "Equal" => Op::Eq,
        "NotEqual" => Op::Ne,
        "Less" => Op::Lt,
        "LessOrEqual" => Op::Le,
        "Greater" => Op::Gt,
        "GreaterOrEqual" => Op::Ge,
        "CartesianProduct" => Op::All,
        _ => return None,
    })
}

/// Template ids → target ids.
#[derive(Default)]
struct Map {
    tables: BTreeMap<u32, u32>,
    /// Template occurrence → (target occurrence, template table).
    occs: BTreeMap<u32, (u32, u32)>,
    /// (template table, template field) → target field.
    fields: BTreeMap<(u32, u32), u32>,
    layouts: BTreeMap<u32, u32>,
    scripts: BTreeMap<u32, u32>,
}

impl Map {
    /// A `FieldReference` (with its `TableOccurrenceReference`).
    fn field(&self, e: &Element) -> Option<FieldRef> {
        let (occ, table) = *self.occs.get(&id_of(kid(e, "TableOccurrenceReference")))?;
        let field = *self.fields.get(&(table, id_of(Some(e))))?;
        Some(FieldRef {
            occurrence: occ,
            field,
        })
    }
}

struct Installer<'a> {
    file: &'a mut Vec<u8>,
    strings: BTreeMap<String, String>,
    who: Author<'a>,
    storage: Layout,
    map: Map,
    man: Manifest,
}

impl Installer<'_> {
    /// A name attribute, its string ID resolved (`TargetText`).
    fn name(&self, e: &Element, attr: &str) -> String {
        let v = e.attr(attr).unwrap_or_default();
        self.strings
            .get(v)
            .cloned()
            .unwrap_or_else(|| v.to_string())
    }

    fn tables(&mut self, s: &Element, occs: &[&Element]) -> Result<(), AddonError> {
        let Some(cat) = kid(s, "BaseTableCatalog") else {
            return Ok(());
        };
        let mut taken: Vec<String> = tables::read_catalog(self.file, &tables::TABLES)
            .map_err(schema)?
            .entries
            .into_values()
            .map(|e| e.name)
            .collect();
        let mut occ_taken: Vec<String> = tables::read_catalog(self.file, &tables::OCCURRENCES)
            .map_err(schema)?
            .entries
            .into_values()
            .map(|e| e.name)
            .collect();
        // Plan every occurrence name before anything is created.
        let mut planned: Vec<(u32, u32, String, String)> = vec![];
        for o in occs {
            let table = id_of(find(o, "BaseTableReference"));
            let name = self.name(o, "name");
            // IO-07: its table number is the other file's, not the
            // number of a table of the package.
            if o.attr("type") == Some("External") {
                self.man
                    .skipped
                    .push(format!("occurrence {name}: table of another file"));
                continue;
            }
            let new = unique(&name, &mut occ_taken);
            planned.push((id_of(Some(o)), table, name, new));
        }
        for t in kids(cat, "BaseTable") {
            let tid = id_of(Some(t));
            let readable = self.name(t, "name");
            let name = unique(&readable, &mut taken);
            let c = create_table(self.file, &name, self.who, self.storage).map_err(schema)?;
            self.map.tables.insert(tid, c.id);
            self.man.tables.push((c.id, name));
            self.fields(t, tid, c.id)?;
            // The table's own occurrence: the one named like it, else its first.
            let own = planned
                .iter()
                .find(|p| p.1 == tid && p.2 == readable)
                .or_else(|| planned.iter().find(|p| p.1 == tid));
            if let Some((oid, _, _, new)) = own {
                rename_occurrence(self.file, c.occurrence, new, self.who, self.storage)
                    .map_err(schema)?;
                self.map.occs.insert(*oid, (c.occurrence, tid));
                self.man.occurrences.push((c.occurrence, new.clone()));
            }
        }
        for (oid, table, _, new) in planned {
            if self.map.occs.contains_key(&oid) {
                continue;
            }
            let Some(&t) = self.map.tables.get(&table) else {
                self.man
                    .skipped
                    .push(format!("occurrence {new}: no base table"));
                continue;
            };
            let id = create_occurrence(self.file, &new, &OccDef::new(0, t), self.who, self.storage)
                .map_err(schema)?;
            self.map.occs.insert(oid, (id, table));
            self.man.occurrences.push((id, new));
        }
        Ok(())
    }

    fn fields(&mut self, t: &Element, tid: u32, new: u32) -> Result<(), AddonError> {
        let defaults = read_fields(self.file, new).map_err(schema)?;
        let mut kept = vec![];
        let list = find(t, "FieldCatalog").and_then(|c| kid(c, "ObjectList"));
        for f in list.into_iter().flat_map(|l| kids(l, "Field")) {
            let name = self.name(f, "name");
            let ty = data_type(f.attr("datatype").unwrap_or_default());
            let kind = f.attr("fieldtype").unwrap_or_default();
            let (Some(ty), "Normal") = (ty, kind) else {
                self.man.skipped.push(format!("field {name}: {kind}"));
                continue;
            };
            let fid = id_of(Some(f));
            let default = defaults
                .fields
                .values()
                .find(|d| d.name == name && d.definition.and_then(|d| d.data_type()) == Some(ty));
            if let Some(d) = default {
                kept.push(d.id);
                self.map.fields.insert((tid, fid), d.id);
                continue;
            }
            let comment = self.name(f, "comment");
            let spec = NewField {
                repetitions: kid(f, "Storage")
                    .and_then(|s| num(s, "maxRepetitions"))
                    .unwrap_or(1),
                comment: (!comment.is_empty()).then_some(comment),
                ..NewField::standard(ty)
            };
            let (id, _) = create_field(self.file, new, &name, &spec, self.who, self.storage)
                .map_err(schema)?;
            self.map.fields.insert((tid, fid), id);
        }
        for d in defaults.fields.keys().filter(|d| !kept.contains(d)) {
            delete_field(self.file, new, *d, self.who, self.storage).map_err(schema)?;
        }
        Ok(())
    }

    /// The two occurrences of relationship `r`, by their names in the
    /// package.
    fn sides(&self, r: &Element) -> String {
        ["LeftTable", "RightTable"]
            .map(|side| {
                let o = kid(r, side).and_then(|e| kid(e, "TableOccurrenceReference"));
                o.map(|o| self.name(o, "name")).unwrap_or_default()
            })
            .join(" - ")
    }

    fn relationships(&mut self, s: &Element) -> Result<(), AddonError> {
        let Some(cat) = kid(s, "RelationshipCatalog") else {
            return Ok(());
        };
        for r in kids(cat, "Relationship") {
            let side = |tag: &str| -> Option<(u32, u32, bool, bool)> {
                let e = kid(r, tag)?;
                let (occ, table) = *self
                    .map
                    .occs
                    .get(&id_of(kid(e, "TableOccurrenceReference")))?;
                let on = |a: &str| e.attr(a) == Some("True");
                Some((occ, table, on("cascadeCreate"), on("cascadeDelete")))
            };
            let (Some(l), Some(rt)) = (side("LeftTable"), side("RightTable")) else {
                self.man.skipped.push(format!(
                    "relationship {}: unknown occurrence",
                    self.sides(r)
                ));
                continue;
            };
            // With fewer criteria it would relate, and delete, more records
            // than the package's: all of them, or no relationship.
            let preds = kid(r, "JoinPredicateList");
            let criteria: Option<Vec<Criterion>> = preds
                .into_iter()
                .flat_map(|l| kids(l, "JoinPredicate"))
                .map(|p| {
                    let f = |tag: &str, table: u32| {
                        let fr = kid(p, tag).and_then(|e| kid(e, "FieldReference"));
                        self.map.fields.get(&(table, id_of(fr))).copied()
                    };
                    Some(Criterion {
                        op: op(p.attr("type").unwrap_or_default())?,
                        field1: f("LeftField", l.1)?,
                        field2: f("RightField", rt.1)?,
                    })
                })
                .collect();
            let Some(criteria) = criteria.filter(|c| !c.is_empty()) else {
                self.man.skipped.push(format!(
                    "relationship {}: a criterion that cannot be installed",
                    self.sides(r)
                ));
                continue;
            };
            let mut def = RelDef::new(l.0, rt.0, criteria);
            for (on, bit) in [
                (l.2, CREATE_1),
                (l.3, DELETE_1),
                (rt.2, CREATE_2),
                (rt.3, DELETE_2),
            ] {
                if on {
                    def.flags |= bit;
                }
            }
            create_relationship(self.file, &def, self.who, self.storage).map_err(schema)?;
        }
        Ok(())
    }

    fn layouts(&mut self, s: &Element) -> Result<(), AddonError> {
        let Some(cat) = kid(s, "LayoutCatalog") else {
            return Ok(());
        };
        let mut taken: Vec<String> = layouts::read_layouts(self.file)
            .map_err(schema)?
            .into_values()
            .map(|l| l.name)
            .collect();
        for l in kids(cat, "Layout") {
            let name = unique(&self.name(l, "name"), &mut taken);
            let Some(&(occ, _)) = self
                .map
                .occs
                .get(&id_of(kid(l, "TableOccurrenceReference")))
            else {
                self.man
                    .skipped
                    .push(format!("layout {name}: unknown occurrence"));
                continue;
            };
            let hidden = kid(l, "Options").and_then(|o| o.attr("hidden")) == Some("True");
            let id = create_layout(
                self.file,
                &name,
                occ,
                NewKind::Form,
                !hidden,
                None,
                self.who,
                self.storage,
            )
            .map_err(schema)?;
            self.map.layouts.insert(id_of(Some(l)), id);
            self.man.layouts.push((id, name.clone()));
            if let Some(w) = num::<f64>(l, "width") {
                set_layout_width(self.file, id, w, self.who, self.storage).map_err(schema)?;
            }
            let parts: Vec<&Element> = kid(l, "PartsList")
                .into_iter()
                .flat_map(|p| kids(p, "Part"))
                .collect();
            let defs: Vec<Part> = parts
                .iter()
                .filter_map(|p| {
                    let d = kid(p, "Definition")?;
                    Some(
                        Part::new(num(d, "kind")?, num(d, "absolute")?, num(d, "size")?)
                            .with_options(num(d, "Options").unwrap_or(0)),
                    )
                })
                .collect();
            if !defs.is_empty() {
                set_parts(self.file, id, &defs, self.who, self.storage).map_err(schema)?;
            }
            for (n, p) in (1u32..).zip(&parts) {
                let objs = kid(p, "ObjectList");
                for o in objs.into_iter().flat_map(|l| kids(l, "LayoutObject")) {
                    self.object(id, occ, n, o, &name)?;
                }
            }
        }
        Ok(())
    }

    fn object(
        &mut self,
        layout: u32,
        occ: u32,
        part: u32,
        o: &Element,
        lname: &str,
    ) -> Result<(), AddonError> {
        let zero = Bounds {
            top: 0.0,
            left: 0.0,
            bottom: 0.0,
            right: 0.0,
        };
        let b = kid(o, "Bounds").map_or(zero, |b| Bounds {
            top: num(b, "top").unwrap_or(0.0),
            left: num(b, "left").unwrap_or(0.0),
            bottom: num(b, "bottom").unwrap_or(0.0),
            right: num(b, "right").unwrap_or(0.0),
        });
        let kind: u64 = num(o, "kind").unwrap_or(0);
        let obj: NewObject = match kind {
            layouts::OBJ_TEXT => {
                let text = find(o, "StyledText")
                    .and_then(|s| kid(s, "Data"))
                    .map(Element::text)
                    .unwrap_or_default();
                let text = self.strings.get(&text).cloned().unwrap_or(text);
                let mut record = text_record(b);
                // ADD-01 v1.3 §2.4.1 (T03–T05, T07): `<Text><Options>` is 7.1,
                // kept as read; with bit 08 the text is converted as pasted
                // with `flags="8"`, by name in the target as it is now (after
                // `tables`: a free name binds to the installed occurrence)
                // (`<<field>>`: the layout's own occurrence); a name that
                // does not resolve stays literal.
                let flags = text_options(o);
                layouts::set_text_flags(&mut record, flags);
                NewObject {
                    text: Some(crate::merge::pasted(self.file, Some(occ), flags, &text)),
                    ..record.into()
                }
            }
            layouts::OBJ_FIELD => {
                let fe = kid(o, "Field");
                let Some(f) = fe
                    .and_then(|f| kid(f, "FieldReference"))
                    .and_then(|f| self.map.field(f))
                else {
                    self.man
                        .skipped
                        .push(format!("layout {lname}: field object, unknown field"));
                    return Ok(());
                };
                let display = fe
                    .and_then(|f| kid(f, "Display"))
                    .and_then(|d| num(d, "Style"))
                    .unwrap_or(0);
                field_record(b, f, display, None).into()
            }
            k => {
                let t = o.attr("type").unwrap_or_default();
                self.man
                    .skipped
                    .push(format!("layout {lname}: object {t} ({k})"));
                return Ok(());
            }
        };
        let id = add_object(
            self.file,
            layout,
            obj,
            Place::Part(part),
            self.who,
            self.storage,
        )
        .map_err(schema)?;
        let name = self.name(o, "name");
        if !name.is_empty() {
            set_object_name(self.file, layout, id, Some(&name), self.who, self.storage)
                .map_err(schema)?;
        }
        Ok(())
    }

    fn scripts(&mut self, s: &Element) -> Result<(), AddonError> {
        let Some(cat) = kid(s, "ScriptCatalog") else {
            return Ok(());
        };
        let mut taken: Vec<String> = scripts::read_scripts(self.file)
            .map_err(schema)?
            .into_values()
            .map(|s| s.name)
            .collect();
        let list: Vec<&Element> = kids(cat, "Script").collect();
        // Created empty first, so steps can name any of them.
        for sc in &list {
            let name = unique(&self.name(sc, "name"), &mut taken);
            let o = kid(sc, "Options");
            let def = ScriptDef {
                name: name.clone(),
                in_menu: o.and_then(|o| o.attr("hidden")) != Some("True"),
                full_access: o.and_then(|o| o.attr("runwithfullaccess")) == Some("True"),
                steps: vec![],
            };
            let id =
                create_script(self.file, &def, None, self.who, self.storage).map_err(schema)?;
            self.map.scripts.insert(id_of(Some(sc)), id);
            self.man.scripts.push((id, name));
        }
        for sc in &list {
            let id = self.map.scripts[&id_of(Some(sc))];
            let steps: Vec<Step> = kid(sc, "ObjectList")
                .into_iter()
                .flat_map(|l| kids(l, "Step"))
                .map(|st| self.step(st))
                .collect();
            if !steps.is_empty() {
                replace_steps(self.file, id, &steps, self.who, self.storage).map_err(schema)?;
            }
        }
        Ok(())
    }

    fn step(&mut self, st: &Element) -> Step {
        let code: u16 = num(st, "id").unwrap_or(0);
        // Bytes 24 to 27.
        let options: u32 =
            (kid(st, "Options").and_then(|o| o.text().trim().parse().ok())).unwrap_or(0);
        let mut s = Step {
            code,
            enabled: st.attr("enable") != Some("False"),
            param2: (options >> 16) as u16,
            flags: options as u16,
            ..Step::default()
        };
        // Formulas are not installed.
        let mut formula = false;
        let params = kid(st, "ParameterValues");
        for p in params.into_iter().flat_map(|l| kids(l, "Parameter")) {
            match p.attr("type").unwrap_or_default() {
                "FieldReference" | "Target" if kid(p, "FieldReference").is_some() => {
                    let f = kid(p, "FieldReference");
                    s.reference = f.and_then(|f| self.map.field(f)).map(ObjRef::Field);
                    let rep = f.and_then(|f| find(find(f, "repetition")?, "Text"));
                    let number = rep.map_or(Some(1), |t| t.text().trim().parse().ok());
                    formula |= number.is_none();
                    s.repetition = number.unwrap_or(1);
                    if f.is_some() && s.reference.is_none() {
                        let n = st.attr("name").unwrap_or_default();
                        self.man.skipped.push(format!("step {n}: unknown field"));
                    }
                }
                "ScriptReference" | "List" if find(p, "ScriptReference").is_some() => {
                    let t = id_of(find(p, "ScriptReference"));
                    s.reference = self.map.scripts.get(&t).map(|&i| ObjRef::Object(i));
                    formula |= find(p, "Calculation").is_some();
                }
                "List" | "Records" | "Portal" if code != crate::scripts::LOOP => {
                    s.param = kid(p, "List").and_then(|l| num(l, "value")).unwrap_or(0);
                    formula |= find(p, "Calculation").is_some();
                }
                kind @ ("Comment" | "Text") => {
                    let text = kid(p, kind).and_then(|t| t.attr("value"));
                    s.parts.entry(0).or_default().name = text.map(str::to_string);
                }
                "LayoutReferenceContainer" => {
                    let c = kid(p, "LayoutReferenceContainer");
                    s.param = c.and_then(|c| num(c, "value")).unwrap_or(0);
                    let t = id_of(c.and_then(|c| kid(c, "LayoutReference")));
                    s.reference = self.map.layouts.get(&t).map(|&i| ObjRef::Object(i));
                    formula |= find(p, "Calculation").is_some();
                }
                _ => {
                    let variable = p.attr("type") == Some("Variable");
                    formula |= variable || find(p, "Calculation").is_some();
                }
            }
        }
        // The flag alone: a formula the package does not have.
        if formula || s.flags & crate::scripts::HAS_CALC != 0 {
            let n = st.attr("name").unwrap_or_default();
            self.man.skipped.push(format!("step {n}: calculation"));
        }
        s
    }
}

/// Installs the package `files` into `file` (§2.5): the string table
/// `<lang>.xml` (else `en.xml`) resolves the names. Records are not
/// imported. On failure `file` is unchanged.
pub fn install(
    file: &mut Vec<u8>,
    files: &Files,
    lang: &str,
    who: Author<'_>,
    storage: Layout,
) -> Result<Manifest, AddonError> {
    let template = files
        .get("template.xml")
        .and_then(|t| xml_text(t))
        .ok_or(AddonError::Package("template.xml"))?;
    let root = parse(&template).map_err(|_| AddonError::Package("template.xml"))?;
    let structure = kid(&root, "Structure")
        .and_then(|s| kid(s, "AddAction"))
        .ok_or(AddonError::Package("template.xml"))?;
    let strings = files
        .get(&format!("{lang}.xml"))
        .or_else(|| files.get("en.xml"))
        .map(|b| read_strings(b))
        .transpose()?
        .unwrap_or_default()
        .into_iter()
        .map(|e| (e.id, e.target))
        .collect();
    let title = root
        .attr("File")
        .unwrap_or_default()
        .trim_end_matches(".fmp12")
        .to_string();
    let original = file.clone();
    let before = tables::items(file).map_err(schema)?;
    let mut ins = Installer {
        file,
        strings,
        who,
        storage,
        map: Map::default(),
        man: Manifest {
            title,
            ..Manifest::default()
        },
    };
    let occs: Vec<&Element> = kid(structure, "TableOccurrenceCatalog")
        .into_iter()
        .flat_map(|c| kids(c, "TableOccurrence"))
        .collect();
    let done = ins
        .tables(structure, &occs)
        .and_then(|()| ins.relationships(structure))
        .and_then(|()| ins.layouts(structure))
        .and_then(|()| ins.scripts(structure));
    let mut man = ins.man;
    if let Err(e) = done {
        *file = original;
        return Err(e);
    }
    let after = tables::items(file).map_err(schema)?;
    for k in before.keys().chain(after.keys()) {
        let (b, a) = (before.get(k), after.get(k));
        if b != a && !man.changes.iter().any(|c| &c.0 == k) {
            man.changes.push((k.clone(), b.cloned(), a.cloned()));
        }
    }
    Ok(man)
}

/// *Désinstaller extension* with « Supprimer définitivement… » checked
/// (§2.6): removes what `m`'s install added. Returns how many items were
/// left because they changed after the install.
pub fn uninstall(file: &mut Vec<u8>, m: &Manifest, storage: Layout) -> Result<usize, AddonError> {
    let now = tables::items(file).map_err(schema)?;
    let mut next = now.clone();
    let mut left = 0;
    for (k, before, after) in &m.changes {
        if next.get(k) != after.as_ref() {
            left += 1;
            continue;
        }
        match before {
            Some(v) => next.insert(k.clone(), v.clone()),
            None => next.remove(k),
        };
    }
    for (t, _) in &m.tables {
        if let Some(k) = key_number(*t) {
            tables::remove_under(&mut next, &[k]);
        }
    }
    tables::commit(file, &now, &next, storage).map_err(schema)?;
    Ok(left)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn string_ids() {
        assert_eq!(
            string_id("com.fmi.basetable.field.fnd::", "uS"),
            "com.fmi.basetable.field.fnd::071B626E14BBE9A4CB644CA81B4CD0A0"
        );
    }

    #[test]
    fn names_and_time() {
        let mut taken = vec!["fnd".to_string(), "FND 2".to_string()];
        assert_eq!(unique("fnd", &mut taken), "fnd 3");
        assert_eq!(unique("C", &mut taken), "C");
        assert_eq!(utc_timestamp(0), "1970-01-01T00:00:00");
        assert_eq!(utc_timestamp(1_796_212_800), "2026-12-02T12:00:00");
    }
}
