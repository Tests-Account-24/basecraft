//! `basecraft-cli save-xml` (IO-07): a blank file and, when installed,
//! FileMaker's Contacts template, exported through the CLI and checked
//! against the spec's form rules (§2.2: LF, one TAB per level, no BOM, no
//! self-closing element, texts in CDATA) and its 17 structure catalogues
//! in order.
#![allow(clippy::unwrap_used)]

use std::path::{Path, PathBuf};
use std::process::Command;

const CATALOGS: [&str; 17] = [
    "BaseDirectoryCatalog",
    "FileAccessCatalog",
    "ExternalDataSourceCatalog",
    "BaseTableCatalog",
    "TableOccurrenceCatalog",
    "ValueListCatalog",
    "FieldsForTables",
    "RelationshipCatalog",
    "CustomMenuCatalog",
    "PasteIndexList",
    "ScriptCatalog",
    "ThemeCatalog",
    "LayoutCatalog",
    "PrivilegeSetsCatalog",
    "ExtendedPrivilegesCatalog",
    "AccountsCatalog",
    "StepsForScripts",
];

fn folder(name: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("basecraft-xml-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}

/// Exports `file` with the CLI; the XML.
fn save_xml(file: &Path, out: &Path) -> String {
    let o = Command::new(env!("CARGO_BIN_EXE_basecraft-cli"))
        .args([
            "save-xml",
            file.to_str().unwrap(),
            "-o",
            out.to_str().unwrap(),
        ])
        .output()
        .unwrap();
    assert!(o.status.success(), "{}", String::from_utf8_lossy(&o.stdout));
    std::fs::read_to_string(out).unwrap()
}

/// `xml` without its CDATA sections (their content may hold anything).
fn without_cdata(xml: &str) -> String {
    let mut out = String::new();
    let mut rest = xml;
    while let Some(i) = rest.find("<![CDATA[") {
        out.push_str(&rest[..i]);
        let j = rest[i..].find("]]>").unwrap();
        rest = &rest[i + j + 3..];
    }
    out + rest
}

/// The form rules and the catalogues.
fn check(xml: &str, file_name: &str) {
    assert!(xml.starts_with("<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n"));
    assert!(!xml.contains('\r'), "CR in the document");
    assert!(xml.ends_with("</FMSaveAsXML>\n"));
    let root = xml.lines().nth(1).unwrap();
    assert!(
        root.starts_with("<FMSaveAsXML version=\"2.3.0.0\" Source=\"BaseCraft "),
        "{root}"
    );
    assert!(root.contains(&format!(" File=\"{file_name}\" ")), "{root}");
    // Texts are CDATA (a layout object's `Text` holds elements).
    for (i, _) in xml.match_indices("<Text>") {
        let after = &xml[i + 6..];
        assert!(
            after.starts_with("<![CDATA[")
                || after.starts_with("</Text>")
                || after.starts_with('\n'),
            "{}",
            &after[..after.len().min(60)]
        );
    }
    let bare = without_cdata(xml);
    assert!(!bare.contains("/>"), "self-closing element");
    // One element per line, one TAB per level, every element closed.
    let mut stack: Vec<String> = Vec::new();
    let mut cats = Vec::new();
    for line in bare.lines().skip(1) {
        let tag = line.trim_start_matches('\t');
        let depth = line.len() - tag.len();
        assert!(!tag.starts_with(' '), "space indent: {line:?}");
        let name = |s: &str| s.split([' ', '>']).next().unwrap().to_string();
        if let Some(closing) = tag.strip_prefix("</") {
            assert_eq!(depth + 1, stack.len(), "{line:?}");
            assert_eq!(stack.pop().unwrap(), name(closing), "{line:?}");
            continue;
        }
        assert_eq!(depth, stack.len(), "{line:?}");
        let n = name(&tag[1..]);
        if stack.len() == 3 && stack[1] == "Structure" {
            cats.push(n.clone());
        }
        if !tag.ends_with(&format!("</{n}>")) {
            stack.push(n);
        }
    }
    assert!(stack.is_empty(), "unclosed {stack:?}");
    // The optional catalogues aside, the 17 in order.
    cats.retain(|c| c != "CustomFunctionsCatalog" && c != "CustomMenuSetCatalog");
    assert_eq!(cats, CATALOGS);
}

#[test]
fn blank_file() {
    let dir = folder("blank");
    let file = dir.join("Blank Test.fmp12");
    std::fs::write(&file, fmp12::schema_edit::new_file("People").unwrap()).unwrap();
    let xml = save_xml(&file, &dir.join("out.xml"));
    check(&xml, "Blank Test.fmp12");
    assert!(xml.contains("name=\"People\""));
}

/// Skipped when FileMaker's templates are not installed (CI).
#[test]
fn contacts_template() {
    let src = Path::new(r"C:\Program Files\FileMaker\FileMaker Pro\DynamicTemplates")
        .join("Contacts")
        .join("en.fmp12");
    if !src.is_file() {
        eprintln!("no Contacts template, skipping");
        return;
    }
    let dir = folder("contacts");
    let file = dir.join("Contacts.fmp12");
    std::fs::copy(&src, &file).unwrap();
    let xml = save_xml(&file, &dir.join("out.xml"));
    check(&xml, "Contacts.fmp12");
    // Calculation texts come from the calc formatter (`calc_text`), CR as LF,
    // a field of its own table as it was typed: without `Contacts::`.
    assert!(xml.contains("<![CDATA[Get ( UUID )]]>"));
    assert!(xml.contains("<![CDATA[Case\t\t( \n\t\tnot IsEmpty ( Last Name ) ;"));
    // The source is never written.
    assert_eq!(std::fs::read(&file).unwrap(), std::fs::read(&src).unwrap());
}
