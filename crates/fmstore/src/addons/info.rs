//! What the Add-ons window shows of a package (ADD-01 §2.5): the texts of
//! `info_<lang>.json` and `info.json`, and the names in `template.xml`.

use super::{Files, LANGS, xml_text};
use crate::xmlimport::parse;

/// The longest text shown.
const MAX: usize = 2000;

/// A package as the Add-ons window shows it.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Info {
    pub title: String,
    pub description: String,
    pub category: String,
    pub attribution: String,
    pub url: String,
    pub tables: Vec<String>,
    pub layouts: Vec<String>,
    pub scripts: Vec<String>,
    /// Made by BaseCraft: its formulas are in English, whatever computer
    /// made it.
    pub basecraft: bool,
}

/// The string member `key` of the flat JSON object `text`.
// ponytail: the first member of that name, whatever object it is in; the
// two files have no nested object.
fn member(text: &str, key: &str) -> Option<String> {
    let after = text.split_once(&format!("\"{key}\""))?.1;
    let value = after.trim_start().strip_prefix(':')?.trim_start();
    let mut chars = value.strip_prefix('"')?.chars();
    let mut units: Vec<u16> = vec![];
    while units.len() < MAX {
        let c = match chars.next()? {
            '"' => break,
            '\\' => match chars.next()? {
                'n' => '\n',
                'r' => '\r',
                't' => '\t',
                'b' | 'f' => ' ',
                'u' => {
                    let hex: String = chars.by_ref().take(4).collect();
                    units.push(u16::from_str_radix(&hex, 16).ok()?);
                    continue;
                }
                c => c,
            },
            c => c,
        };
        units.extend(c.encode_utf16(&mut [0; 2]).iter());
    }
    Some(String::from_utf16_lossy(&units))
}

/// The texts of `files` in the interface's language `ui` (else English,
/// R10), its names in `lang`, the language they are installed in.
pub fn info(files: &Files, ui: &str, lang: &str) -> Info {
    let json = |name: &str| {
        let text = files.get(name).and_then(|b| xml_text(b));
        text.unwrap_or_default()
    };
    let own = [ui, "en"]
        .iter()
        .chain(&LANGS)
        .map(|l| json(&format!("info_{l}.json")))
        .find(|t| !t.is_empty())
        .unwrap_or_default();
    let common = json("info.json");
    let get = |text: &str, key: &str| member(text, key).unwrap_or_default();
    let mut out = Info {
        title: get(&own, "Title"),
        description: get(&own, "Description"),
        category: get(&own, "Category"),
        attribution: get(&common, "Attribution"),
        url: get(&common, "URL"),
        ..Info::default()
    };
    let Some(root) = files
        .get("template.xml")
        .and_then(|t| xml_text(t))
        .and_then(|t| parse(&t).ok())
    else {
        return out;
    };
    out.basecraft = (root.attr("Source")).is_some_and(|s| s.starts_with("BaseCraft"));
    let strings = super::install::strings(files, lang).unwrap_or_default();
    let structure = (root.all("Structure").next()).and_then(|s| s.all("AddAction").next());
    let names = |catalog: &str, tag: &str| -> Vec<String> {
        let c = structure.and_then(|s| s.all(catalog).next());
        c.into_iter()
            .flat_map(|c| c.all(tag))
            .filter_map(|e| e.attr("name"))
            .map(|n| strings.get(n).map_or(n, |s| &s.1).to_string())
            .collect()
    };
    out.tables = names("BaseTableCatalog", "BaseTable");
    out.layouts = names("LayoutCatalog", "Layout");
    out.scripts = names("ScriptCatalog", "Script");
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn members() {
        let t = r#"{ "D" : "says \"Title\" : \"no\"", "Title" : "\u00e9t\u00E9 \\ 1" }"#;
        assert_eq!(member(t, "Title").as_deref(), Some("été \\ 1"));
        assert_eq!(member(t, "URL"), None);
        assert_eq!(member("\"Title\" : \"cut", "Title"), None);
    }
}
