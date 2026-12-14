//! Save Records as Snapshot Link (SCR-24 §2.7): the `.fmpsl` file of
//! APP-15 §2.3.2, a UTF-8 XML file on one line after its declaration.
//!
//! Left out where the spec gives no rule (🔸): `View` for list and table
//! views, `SelectedRow`, and `SortList` (the window keeps the sort fields,
//! not their order or the occurrence ids the element names).

use crate::{View, Window};

/// The record ids `ids` in their order, a run of consecutive increasing
/// ids written `a-b`, one per line.
fn rows(ids: &[u32]) -> String {
    let mut out: Vec<String> = Vec::new();
    let mut i = 0;
    while i < ids.len() {
        let mut j = i;
        while j + 1 < ids.len() && ids[j + 1] == ids[j] + 1 {
            j += 1;
        }
        out.push(if j > i {
            format!("{}-{}", ids[i], ids[j])
        } else {
            ids[i].to_string()
        });
        i = j + 1;
    }
    out.join("\n")
}

fn escape(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
        .replace('\n', "&#10;")
}

/// The file's text: the window's file, layout, toolbar state and the
/// records `ids` of base table `table`.
pub fn fmpsl(w: &Window, table: u32, ids: &[u32]) -> String {
    // The local path, then one `fmnet:` path per address of the machine.
    let local = w.host.file_path.replacen("file:/", "filewin:/", 1);
    let file = local.rsplit('/').next().unwrap_or_default().to_string();
    let mut paths = vec![local];
    for ip in calc::functions::ip_addresses().lines().map(str::trim) {
        if !ip.is_empty() && !ip.starts_with("127.") && !file.is_empty() {
            paths.push(format!("fmnet:/{ip}/{file}"));
        }
    }
    let view = match w.view {
        View::Form => r#"<View type="form"></View>"#,
        _ => "",
    };
    let toolbar = if w.toolbar { "True" } else { "False" };
    format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<FPSL><UIState><UniversalPathList>{}</UniversalPathList>\
         <Rows type=\"nativeIDList\" rowCount=\"{}\" baseTableId=\"{table}\"><![CDATA[{}]]></Rows>\
         <Layout id=\"{}\"></Layout>{view}<StatusToolbar visible=\"{toolbar}\"></StatusToolbar>\
         <Mode value=\"browseMode\"></Mode></UIState></FPSL>",
        escape(&paths.join("\n")),
        ids.len(),
        rows(ids),
        w.layout,
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    /// APP-15 §2.3.2: runs of consecutive ids in found-set order only.
    #[test]
    fn rows_collapse_runs() {
        assert_eq!(
            rows(&[74, 76, 72, 73, 85, 86, 87, 88, 89, 3]),
            "74\n76\n72-73\n85-89\n3"
        );
        assert_eq!(rows(&[5, 4]), "5\n4");
        assert_eq!(rows(&[]), "");
    }
}
