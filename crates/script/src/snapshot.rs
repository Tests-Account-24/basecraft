//! The Snapshot Link (`.fmpsl`) of APP-15 §2.3.2, a UTF-8 XML file on one
//! line after its declaration: written by File › Save/Send Records As ›
//! Snapshot Link… and by Save Records as Snapshot Link (SCR-24 §2.7), read
//! by File › Open.
//!
//! The step leaves out where the spec gives no rule (🔸): `View` for list
//! and table views, `SelectedRow`, and `SortList` (the window keeps the
//! sort fields, not their order or the occurrence ids the element names).

use std::path::PathBuf;

use crate::{View, Window};

/// One sort field of a snapshot (`SortList/Sort`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SortField {
    /// The occurrence as in XML (`0x104000 | id`).
    pub table_id: u64,
    pub table: String,
    pub id: u32,
    pub name: String,
    pub descending: bool,
    /// « Tri selon liste de valeurs »: its id and name.
    pub list: Option<(u32, String)>,
}

/// A Snapshot Link (§2.3.2).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Snapshot {
    /// `filewin:/…` first, then `fmnet:/<address>/<file>`.
    pub paths: Vec<String>,
    pub base_table: u32,
    /// Record ids of the found set, in found-set order.
    pub rows: Vec<u32>,
    pub layout: u32,
    /// `form`; `list` and `table` are BaseCraft's (🔸 FileMaker's).
    /// Empty: no `View` (the step's list and table views).
    pub view: String,
    /// Record ids start at 1. 0: no `SelectedRow` (the step, an empty
    /// found set).
    pub selected: u32,
    pub toolbar: bool,
    /// Empty: unsorted, no `SortList` (🔸).
    pub sort: Vec<SortField>,
    /// `BlanksLast`: the empty records last in ascending order.
    pub blank_last: bool,
    /// `Maintain`: the records are kept sorted.
    pub keep: bool,
}

/// Ids, consecutive increasing runs as `a-b`, one per line (§2.3.2).
pub fn runs(ids: &[u32]) -> String {
    let mut out: Vec<String> = Vec::new();
    let mut i = 0;
    while i < ids.len() {
        let mut j = i;
        while j + 1 < ids.len() && ids[j + 1] == ids[j].wrapping_add(1) {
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

/// The most ids [`unruns`] gives: `1-4294967295` is a few bytes of a file.
const MAX_IDS: usize = 1 << 26;

/// The inverse of [`runs`], down to [`MAX_IDS`].
pub fn unruns(s: &str) -> Vec<u32> {
    let mut v = Vec::new();
    for line in s.lines().map(str::trim).filter(|l| !l.is_empty()) {
        match line.split_once('-') {
            Some((a, b)) => {
                if let (Ok(a), Ok(b)) = (a.parse::<u32>(), b.parse::<u32>())
                    && a <= b
                {
                    v.extend((a..=b).take(MAX_IDS - v.len().min(MAX_IDS)));
                }
            }
            None => v.extend(line.parse::<u32>().ok()),
        }
    }
    v
}

fn esc(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}

fn unesc(s: &str) -> String {
    s.replace("&#10;", "\n")
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&quot;", "\"")
        .replace("&apos;", "'")
        .replace("&amp;", "&")
}

fn tf(b: bool) -> &'static str {
    if b { "True" } else { "False" }
}

/// The text between `open` and `close` after `from`.
fn between<'a>(s: &'a str, open: &str, close: &str) -> Option<&'a str> {
    let a = s.find(open)? + open.len();
    let b = s[a..].find(close)? + a;
    Some(&s[a..b])
}

/// Attribute `name` of the first element `<tag `.
fn attr(s: &str, tag: &str, name: &str) -> Option<String> {
    let el = between(s, &format!("<{tag} "), ">")?;
    between(el, &format!("{name}=\""), "\"").map(unesc)
}

impl Snapshot {
    /// The file: a declaration line, then one line without indentation.
    /// `Mode` is always `browseMode` (S02: also from Layout mode).
    pub fn write(&self) -> String {
        let paths: Vec<String> = self.paths.iter().map(|p| esc(p)).collect();
        let mut s = String::from("<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<FPSL><UIState>");
        s += &format!(
            "<UniversalPathList>{}</UniversalPathList>",
            paths.join("&#10;")
        );
        s += &format!(
            "<Rows type=\"nativeIDList\" rowCount=\"{}\" baseTableId=\"{}\"><![CDATA[{}]]></Rows>",
            self.rows.len(),
            self.base_table,
            runs(&self.rows)
        );
        s += &format!("<Layout id=\"{}\"></Layout>", self.layout);
        if !self.view.is_empty() {
            s += &format!("<View type=\"{}\"></View>", self.view);
        }
        if self.selected != 0 {
            s += &format!(
                "<SelectedRow type=\"nativeID\" id=\"{}\"></SelectedRow>",
                self.selected
            );
        }
        s += &format!(
            "<StatusToolbar visible=\"{}\"></StatusToolbar>",
            tf(self.toolbar)
        );
        s += "<Mode value=\"browseMode\"></Mode>";
        if !self.sort.is_empty() {
            s += &format!(
                "<SortList BlanksLast=\"{}\" Maintain=\"{}\" value=\"True\">",
                tf(self.blank_last),
                tf(self.keep)
            );
            for f in &self.sort {
                // SCR-D9 R14: a value list's order, whatever the direction.
                let ty = match (&f.list, f.descending) {
                    (Some(_), _) => "Custom",
                    (None, true) => "Descending",
                    (None, false) => "Ascending",
                };
                s += &format!(
                    "<Sort type=\"{ty}\"><PrimaryField><Field tableId=\"{}\" table=\"{}\" id=\"{}\" name=\"{}\"></Field></PrimaryField>",
                    f.table_id,
                    esc(&f.table),
                    f.id,
                    esc(&f.name)
                );
                if let Some((id, name)) = &f.list {
                    let name = esc(name);
                    s += &format!("<ValueList id=\"{id}\" name=\"{name}\"></ValueList>");
                }
                s += "</Sort>";
            }
            s += "</SortList>";
        }
        s += "</UIState></FPSL>";
        s
    }

    pub fn parse(s: &str) -> Option<Self> {
        let paths = between(s, "<UniversalPathList>", "</UniversalPathList>")?;
        let paths = unesc(paths)
            .lines()
            .map(str::to_string)
            .filter(|p| !p.is_empty())
            .collect();
        let num = |tag: &str, name: &str| attr(s, tag, name).and_then(|v| v.parse::<u32>().ok());
        let rows = between(s, "<![CDATA[", "]]>")
            .map(unruns)
            .unwrap_or_default();
        let mut sort = Vec::new();
        let mut rest = s;
        while let Some(i) = rest.find("<Sort ") {
            rest = &rest[i + 1..];
            // Up to its end, or the next one when it has none.
            let el = rest.split("<Sort ").next().unwrap_or_default();
            let el = el.split("</Sort>").next().unwrap_or_default();
            let f = |n: &str| attr(el, "Field", n).unwrap_or_default();
            let ty = attr(&format!("<{el}"), "Sort", "type").unwrap_or_default();
            let list = |n: &str| attr(el, "ValueList", n).unwrap_or_default();
            sort.push(SortField {
                table_id: f("tableId").parse().unwrap_or(0),
                table: f("table"),
                id: f("id").parse().unwrap_or(0),
                name: f("name"),
                descending: ty == "Descending",
                list: (ty == "Custom").then(|| (list("id").parse().unwrap_or(0), list("name"))),
            });
        }
        Some(Self {
            paths,
            base_table: num("Rows", "baseTableId")?,
            rows,
            layout: num("Layout", "id").unwrap_or(0),
            view: attr(s, "View", "type").unwrap_or_else(|| "form".into()),
            selected: num("SelectedRow", "id").unwrap_or(0),
            toolbar: attr(s, "StatusToolbar", "visible").as_deref() != Some("False"),
            sort,
            blank_last: attr(s, "SortList", "BlanksLast").as_deref() == Some("True"),
            // (Absent, it is true: SCR-D9 R14.)
            keep: attr(s, "SortList", "Maintain").as_deref() != Some("False"),
        })
    }

    /// The local file of the first `filewin:` / `filemac:` path
    /// ([`local`]). BaseCraft 0.1.6 or earlier left out a share's second
    /// slash (`filewin:/server/share/…`) and a Mac's disk, and wrote
    /// `filewin:` on every system.
    pub fn local_path(&self) -> Option<PathBuf> {
        self.paths.iter().find_map(|p| {
            let rest = match p.strip_prefix("filemac:") {
                Some(_) if cfg!(windows) => return None,
                Some(rest) => rest,
                None => p.strip_prefix("filewin:")?,
            };
            let bare = rest.trim_start_matches('/');
            if bare.get(1..2) == Some(":") {
                Some(bare.into())
            } else if cfg!(windows) {
                // Else a name would be searched on the network.
                let share = bare.contains('/');
                share.then(|| format!("\\\\{}", bare.replace('/', "\\")).into())
            } else {
                let p = PathBuf::from(format!("/{bare}"));
                (!bare.is_empty()).then(|| fmstore::runtime::on_disk(p))
            }
        })
    }
}

/// The local path of a snapshot (§2.3.2) of the file at `path`, as
/// [`calc::functions::fm_path`] gives it: `filewin:/C:/x/R4.fmp12`, and
/// `filewin://server/share/R4.fmp12` (IO-06 §2.1). `None` when the file has
/// no path, or one that cannot be written as text on a line.
pub fn local(path: &str) -> Option<String> {
    let lost = |c| matches!(c, '\n' | '\r' | '\u{fffd}');
    let usable = path.starts_with('/') && !path.contains(lost);
    let windows = cfg!(windows) || path.get(2..3) == Some(":");
    let scheme = if windows { "filewin" } else { "filemac" };
    usable.then(|| format!("{scheme}:{path}"))
}

/// The step's file: the window's file, layout, toolbar state and the
/// records `ids` of base table `table`. `None`: [`local`].
pub fn fmpsl(w: &Window, table: u32, ids: &[u32]) -> Option<String> {
    // The local path, then one `fmnet:` path per address of the machine.
    let local = local(w.host.file_path.strip_prefix("file:")?)?;
    let file = local.rsplit('/').next().unwrap_or_default().to_string();
    let mut paths = vec![local];
    for ip in calc::functions::ip_addresses().lines().map(str::trim) {
        if !ip.is_empty() && !ip.starts_with("127.") && !file.is_empty() {
            paths.push(format!("fmnet:/{ip}/{file}"));
        }
    }
    let s = Snapshot {
        paths,
        base_table: table,
        rows: ids.to_vec(),
        layout: w.layout,
        view: match w.view {
            View::Form => "form".into(),
            _ => String::new(),
        },
        selected: 0,
        toolbar: w.toolbar,
        sort: Vec::new(),
        blank_last: false,
        keep: true,
    };
    Some(s.write())
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::expect_used)]
    use super::*;

    /// A few bytes of a file ask for four billion ids.
    #[test]
    fn endless_runs_are_cut() {
        assert_eq!(
            unruns(
                "7
1-4294967295
1-4294967295"
            )
            .len(),
            MAX_IDS
        );
        assert_eq!(
            unruns(
                "3-1
1-3"
            ),
            [1, 2, 3]
        );
        let t = std::time::Instant::now();
        let s = format!(
            "<UniversalPathList></UniversalPathList><Rows baseTableId=\"1\">{}",
            "<Sort a>".repeat(100_000)
        );
        assert_eq!(Snapshot::parse(&s).unwrap().sort.len(), 100_000);
        assert!(t.elapsed().as_secs() < 20, "{:?}", t.elapsed());
    }

    /// APP-15 §2.3.2: runs of consecutive ids in found-set order only.
    #[test]
    fn rows_collapse_runs() {
        assert_eq!(
            runs(&[74, 76, 72, 73, 85, 86, 87, 88, 89, 3]),
            "74\n76\n72-73\n85-89\n3"
        );
        assert_eq!(runs(&[5, 4]), "5\n4");
        assert_eq!(runs(&[]), "");
    }

    /// §2.3.2 (S01): runs of consecutive increasing ids in found-set
    /// order, single ids alone (`72-73`, `85-89`).
    #[test]
    fn snapshot_runs() {
        let ids = [74, 76, 72, 73, 85, 86, 87, 88, 89, 3, 2, 1];
        let s = runs(&ids);
        assert_eq!(s, "74\n76\n72-73\n85-89\n3\n2\n1");
        assert_eq!(unruns(&s), ids);
    }

    /// §2.3.2: the file's form, one line after the declaration; read back.
    #[test]
    fn snapshot_file() {
        let s = Snapshot {
            paths: vec![
                "filewin:/C:/x/R4.fmp12".into(),
                "fmnet:/192.0.2.7/R4.fmp12".into(),
            ],
            base_table: 129,
            rows: vec![74, 76, 72, 73],
            layout: 3,
            view: "form".into(),
            selected: 1,
            toolbar: true,
            sort: vec![SortField {
                table_id: 1065089,
                table: "fnd".into(),
                id: 173,
                name: "kU0".into(),
                descending: false,
                list: None,
            }],
            blank_last: false,
            keep: true,
        };
        let text = s.write();
        assert_eq!(
            text,
            "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<FPSL><UIState><UniversalPathList>filewin:/C:/x/R4.fmp12&#10;fmnet:/192.0.2.7/R4.fmp12</UniversalPathList><Rows type=\"nativeIDList\" rowCount=\"4\" baseTableId=\"129\"><![CDATA[74\n76\n72-73]]></Rows><Layout id=\"3\"></Layout><View type=\"form\"></View><SelectedRow type=\"nativeID\" id=\"1\"></SelectedRow><StatusToolbar visible=\"True\"></StatusToolbar><Mode value=\"browseMode\"></Mode><SortList BlanksLast=\"False\" Maintain=\"True\" value=\"True\"><Sort type=\"Ascending\"><PrimaryField><Field tableId=\"1065089\" table=\"fnd\" id=\"173\" name=\"kU0\"></Field></PrimaryField></Sort></SortList></UIState></FPSL>"
        );
        assert_eq!(Snapshot::parse(&text).unwrap(), s);
        assert_eq!(
            s.local_path().unwrap(),
            std::path::PathBuf::from("C:/x/R4.fmp12")
        );
    }

    /// A path and back: a drive, a share, a Mac's disk, and the links
    /// BaseCraft wrote before; no path, no link.
    #[test]
    fn paths_round_trip() {
        let back = |p: String| {
            let text = Snapshot {
                paths: vec![p],
                base_table: 129,
                rows: vec![1],
                layout: 1,
                view: "form".into(),
                selected: 1,
                toolbar: true,
                sort: Vec::new(),
                blank_last: false,
                keep: true,
            }
            .write();
            let p = Snapshot::parse(&text).unwrap().local_path();
            p.map(|p| p.to_string_lossy().replace('\\', "/"))
        };
        let drive = local("/C:/x & y/R4.fmp12").unwrap();
        assert_eq!(drive, "filewin:/C:/x & y/R4.fmp12");
        assert_eq!(back(drive).unwrap(), "C:/x & y/R4.fmp12");
        if cfg!(windows) {
            let share = local("//server/share/R4.fmp12").unwrap();
            assert_eq!(share, "filewin://server/share/R4.fmp12");
            for p in [share, "filewin:/server/share/R4.fmp12".into()] {
                assert_eq!(back(p).unwrap(), "//server/share/R4.fmp12");
            }
            assert_eq!(back("filewin:/R4.fmp12".into()), None);
        } else {
            let p = local("/home/x/R4.fmp12").unwrap();
            assert_eq!(p, "filemac:/home/x/R4.fmp12");
            for p in [p, "filewin:/home/x/R4.fmp12".into()] {
                assert_eq!(back(p).unwrap(), "/home/x/R4.fmp12");
            }
        }
        for lost in ["", "R4.fmp12", "/x/a\nb.fmp12", "/x/\u{fffd}.fmp12"] {
            assert_eq!(local(lost), None, "{lost:?}");
        }
    }
}
