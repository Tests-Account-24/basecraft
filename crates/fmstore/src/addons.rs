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
//!   relationships, fields, scripts and layouts with this crate's writers
//!   and the readers of a paste ([`crate::clipboard`]); records are never
//!   imported (§2.4). Its [`Manifest`] has the ids of what it made, which
//!   the application deletes to uninstall the add-on;
//! - [`info`] is what the Add-ons window shows of a package.
//!
//! Choices, each 🔸 or silent in the spec:
//! - `Creation_BuildID` is BaseCraft's own ([`build_id`]), never
//!   FileMaker's; the JSON files are LF, without a BOM (the observed sizes,
//!   227 / 198 bytes, are not reproduced);
//! - the string table is the bare sequence of `DynamicTemplateString`
//!   entries after the BOM (no XML declaration, no root), each StringID
//!   once, in the order the template's names are made; a field reference
//!   through an occurrence uses `com.fmi.tableoccurrence.field.`;
//! - `template.xml` nests each table's fields and each script's steps
//!   (see [`crate::xmlcopy::save_as_addon`]); `records_<lang>.xml` has one
//!   `Records` per base table;
//! - step 96's `LinkAvail` is not read (its meaning is unknown); the root
//!   `timestamp` is UTC `YYYY-MM-DDTHH:MM:SS`;
//! - a data source is found when one of its local paths is a file; a
//!   variable path or a host's counts as found; the alert names the first
//!   path's file;
//! - what the package has no form for is listed (`lost`);
//! - installing: see `install`.

use std::collections::BTreeMap;
use std::fmt::Debug;
use std::path::{Path, PathBuf};

use crate::occurrences::DataSource;
use crate::runtime::{COMMAND_INVALID, FILE_MISSING, FileSystem, source_candidates};
use crate::xmlcopy::{AddonName, Options, save_as_addon};
use crate::xmlimport::{Element, parse};

mod convert;
mod info;
mod install;
mod lost;
mod steps;

pub use info::{Info, info};
pub(crate) use install::unique;
pub use install::{Manifest, install, text_options};

/// A formula's stored source form as text ([`Options::calc_text`]).
pub type CalcText<'a> = &'a dyn Fn(&[u8]) -> String;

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
        AddonName::Directory(_) => "com.fmi.basedirectory.".into(),
        AddonName::Table(_) => "com.fmi.basetable.".into(),
        AddonName::Field { table, .. } => format!("com.fmi.basetable.field.{table}::"),
        AddonName::FieldComment { table, .. } => format!("com.fmi.basetable.field.{table}::text."),
        AddonName::Occurrence(_) => "com.fmi.tableoccurrence.".into(),
        AddonName::OccurrenceField { occurrence, .. } => {
            format!("com.fmi.tableoccurrence.field.{occurrence}:")
        }
        AddonName::Layout(_) => "com.fmi.layout.".into(),
        AddonName::LayoutObject(_) => "com.fmi.layoutobject.".into(),
        AddonName::LayoutText(_) => "com.fmi.layoutobject.text.".into(),
        AddonName::Script(_) => "com.fmi.script.".into(),
    }
}

fn readable(n: AddonName<'_>) -> &str {
    match n {
        AddonName::Table(s)
        | AddonName::Directory(s)
        | AddonName::OccurrenceField { name: s, .. }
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
/// source check ([`create_package`] does it), and what of the file is not
/// in them. Without `calc_text` every formula is empty.
pub fn build_package(
    file: &[u8],
    name: &str,
    timestamp: &str,
    calc_text: Option<CalcText<'_>>,
) -> Result<(Files, Vec<String>), AddonError> {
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
        calc_text,
        ..Options::default()
    };
    let (template, records, uuid, steps) =
        save_as_addon(file, &o, timestamp, &mut id).map_err(schema)?;
    let mut left = lost::left_out(file)?;
    left.extend(steps.iter().map(|line| {
        let (script, step) = line.split_once(", ").unwrap_or((line, ""));
        let entry = entries.iter().find(|e| e.id == script);
        let script = entry.map_or(script, |e| e.source.as_str());
        format!("script {script}, {step}")
    }));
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
    Ok((out, left))
}

/// Whether data source `s` of a file in `folder` is found: one that cannot
/// be looked for here (a variable, a host, no path) is not missing.
fn source_found(s: &DataSource, folder: &Path, fs: &dyn FileSystem) -> bool {
    let local = |scheme: &str| ["file", "filewin", "filemac"].contains(&scheme);
    let elsewhere = |p: &crate::occurrences::SourcePath| {
        p.is_variable() || !local(&p.scheme.to_ascii_lowercase())
    };
    let (paths, _) = source_candidates(folder, &s.paths, true, &|_| String::new());
    s.paths.is_empty() || s.paths.iter().any(elsewhere) || paths.iter().any(|p| fs.is_file(p))
}

/// Step 96 / *Créer une extension*: writes the package of `file` (at
/// `path`) into `dir`: the folder `<name>/` and `<name>.fmaddon`. A missing
/// external file leaves the folder empty and fails with
/// [`AddonError::NotFound`]. Returns the folder, and what of the file is
/// not in the package.
pub fn create_package(
    file: &[u8],
    path: &Path,
    dir: &Path,
    timestamp: &str,
    calc_text: Option<CalcText<'_>>,
    fs: &mut dyn FileSystem,
) -> Result<(PathBuf, Vec<String>), AddonError> {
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
    let (files, left) = build_package(file, &name, timestamp, calc_text)?;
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
    Ok((folder, left))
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
/// [`default_dir`]). The error is [`FILE_MISSING`] when a data source is
/// missing, with its alert (§2.1), or there is no folder, else
/// [`COMMAND_INVALID`].
pub fn run_step(
    file: &[u8],
    path: &Path,
    dir: Option<&Path>,
    calc_text: Option<CalcText<'_>>,
    fs: &mut dyn FileSystem,
) -> Result<(), (u16, Option<String>)> {
    let Some(dir) = dir else {
        return Err((FILE_MISSING, None));
    };
    let now = fmlocale::unix_now().as_secs();
    match create_package(file, path, dir, &utc_timestamp(now), calc_text, fs) {
        Ok(_) => Ok(()),
        Err(AddonError::NotFound(alert)) => Err((FILE_MISSING, Some(alert))),
        Err(AddonError::Write(_)) => Err((FILE_MISSING, None)),
        Err(_) => Err((COMMAND_INVALID, None)),
    }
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
