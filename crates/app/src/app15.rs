//! APP-15: the rarer application items. Help's pages and About box,
//! View › Ruler in Browse and Find mode, Format › Text Color › Other
//! Color… (BaseCraft's own colour dialog), File › Save/Send Records As ›
//! Snapshot Link… (the `.fmpsl` file, written and opened), File › Send ›
//! Mail…, and Export Field Contents in Find mode. The Database Design
//! Report is `ddr.rs`.

// The browser build has no file system: the files are not written there.
#![cfg_attr(target_arch = "wasm32", allow(dead_code, unused_imports))]

use eframe::egui;

use crate::textstyle::Fmt;
use crate::toolbar::Focus;
use crate::{App, Mode, View, i18n};

/// BaseCraft's own pages, which Help opens in place of FileMaker's.
pub const REPO: &str = "https://github.com/ripleyXLR8/basecraft#readme";
pub const DOCS: &str = "https://github.com/ripleyXLR8/basecraft/tree/main/docs";
pub const ISSUES: &str = "https://github.com/ripleyXLR8/basecraft/issues";
const LICENSE_URL: &str = "https://github.com/ripleyXLR8/basecraft/blob/main/LICENSE";
const THANKS_URL: &str = "https://github.com/ripleyXLR8/basecraft/blob/main/ATTRIBUTION.md";

fn l(fr: &'static str, en: &'static str) -> &'static str {
    if i18n::french() { fr } else { en }
}

/// The state of APP-15's dialogs (`App::app15`).
#[derive(Default)]
pub struct State {
    /// View › Ruler: one setting for every window of the file (§2.6).
    pub ruler: bool,
    pub about: bool,
    pub color: Option<ColorDialog>,
    /// The colour dialog's *Couleurs personnalisées*, kept for the session.
    pub custom: [Option<[u8; 3]>; 16],
    pub mail: Option<Mail>,
    pub ddr: Option<crate::ddr::Dialog>,
}

// ------------------------------------------------------------ the ruler

/// §2.6: a horizontal strip graduated in points from 0, a label every
/// 100, smaller ticks every 10 (longer every 50).
pub fn ruler(ui: &mut egui::Ui) {
    let r = ui.max_rect();
    let p = ui.painter();
    p.rect_filled(r, 0.0, egui::Color32::from_gray(245));
    let ink = egui::Color32::from_gray(90);
    let font = egui::FontId::proportional(9.0);
    let mut x = 0;
    while r.left() + x as f32 <= r.right() {
        let at = r.left() + x as f32;
        let h = match x % 100 {
            0 => r.height(),
            50 => r.height() * 0.5,
            _ => r.height() * 0.25,
        };
        p.vline(at, r.bottom() - h..=r.bottom(), egui::Stroke::new(1.0, ink));
        if x % 100 == 0 {
            let pos = egui::pos2(at + 2.0, r.top());
            p.text(
                pos,
                egui::Align2::LEFT_TOP,
                x.to_string(),
                font.clone(),
                ink,
            );
        }
        x += 10;
    }
}

// ------------------------------------------------------ the colour dialog

/// Windows' HLS scale (the « Couleurs » dialog's *Teinte*, *Satur.*,
/// *Lum.*): 0–240.
const HLS: i32 = 240;

/// `[r, g, b]` as `[hue, saturation, luminosity]`, 0–240 each (a grey
/// has hue 160).
pub fn rgb_to_hls([r, g, b]: [u8; 3]) -> [u16; 3] {
    let (r, g, b) = (i32::from(r), i32::from(g), i32::from(b));
    let (max, min) = (r.max(g).max(b), r.min(g).min(b));
    let lum = ((max + min) * HLS + 255) / 510;
    if max == min {
        return [(HLS * 2 / 3) as u16, 0, lum as u16];
    }
    let (sum, d) = (max + min, max - min);
    let sat = if lum <= HLS / 2 {
        (d * HLS + sum / 2) / sum
    } else {
        (d * HLS + (510 - sum) / 2) / (510 - sum)
    };
    let delta = |c: i32| ((max - c) * (HLS / 6) + d / 2) / d;
    let (dr, dg, db) = (delta(r), delta(g), delta(b));
    let mut hue = if r == max {
        db - dg
    } else if g == max {
        HLS / 3 + dr - db
    } else {
        2 * HLS / 3 + dg - dr
    };
    hue = hue.rem_euclid(HLS);
    [hue as u16, sat as u16, lum as u16]
}

/// The inverse of [`rgb_to_hls`].
pub fn hls_to_rgb([h, s, l]: [u16; 3]) -> [u8; 3] {
    let (h, s, l) = (i32::from(h), i32::from(s), i32::from(l));
    let to = |v: i32| ((v * 255 + HLS / 2) / HLS).clamp(0, 255) as u8;
    if s == 0 {
        let v = to(l);
        return [v, v, v];
    }
    let m2 = if l <= HLS / 2 {
        (l * (HLS + s) + HLS / 2) / HLS
    } else {
        l + s - (l * s + HLS / 2) / HLS
    };
    let m1 = 2 * l - m2;
    let hue = |h: i32| {
        let h = h.rem_euclid(HLS);
        if h < HLS / 6 {
            m1 + ((m2 - m1) * h + HLS / 12) / (HLS / 6)
        } else if h < HLS / 2 {
            m2
        } else if h < HLS * 2 / 3 {
            m1 + ((m2 - m1) * (HLS * 2 / 3 - h) + HLS / 12) / (HLS / 6)
        } else {
            m1
        }
    };
    [to(hue(h + HLS / 3)), to(hue(h)), to(hue(h - HLS / 3))]
}

/// *Couleurs de base*: 48 swatches, 6 rows of 8 (BaseCraft's own: hues
/// by lightness, a row of greys last).
pub fn basic_colors() -> Vec<[u8; 3]> {
    let hues = [0, 20, 40, 80, 120, 140, 160, 200];
    let mut v = Vec::with_capacity(48);
    for (lum, sat) in [(180, 240), (150, 240), (120, 240), (90, 240), (60, 240)] {
        v.extend(hues.iter().map(|h| hls_to_rgb([*h, sat, lum])));
    }
    v.extend((0..8u16).map(|i| hls_to_rgb([0, 0, i * 240 / 7])));
    v
}

/// The « Couleurs » dialog (§2.7): the field it colours and the colour.
pub struct ColorDialog {
    pub field: Focus,
    pub rgb: [u8; 3],
    hls: [u16; 3],
}

impl ColorDialog {
    pub fn new(field: Focus, rgb: [u8; 3]) -> Self {
        Self {
            field,
            rgb,
            hls: rgb_to_hls(rgb),
        }
    }
}

/// A clickable square of colour `c` (`None`: an empty custom box).
fn swatch(ui: &mut egui::Ui, c: Option<[u8; 3]>, on: bool) -> bool {
    let (rect, resp) = ui.allocate_exact_size(egui::vec2(20.0, 16.0), egui::Sense::click());
    let fill = c.map_or(egui::Color32::WHITE, |[r, g, b]| {
        egui::Color32::from_rgb(r, g, b)
    });
    ui.painter().rect_filled(rect, 0.0, fill);
    let w = if on { 2.0 } else { 1.0 };
    let stroke = egui::Stroke::new(w, egui::Color32::from_gray(if on { 0 } else { 150 }));
    ui.painter()
        .rect_stroke(rect, 0.0, stroke, egui::StrokeKind::Inside);
    resp.clicked()
}

// ----------------------------------------------------------- snapshots

/// One sort field of a snapshot (`SortList/Sort`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SortField {
    /// The occurrence as in XML (`0x104000 | id`).
    pub table_id: u64,
    pub table: String,
    pub id: u32,
    pub name: String,
    pub descending: bool,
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
    pub view: String,
    pub selected: u32,
    pub toolbar: bool,
    /// Empty: unsorted, no `SortList` (🔸).
    pub sort: Vec<SortField>,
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

/// The inverse of [`runs`].
pub fn unruns(s: &str) -> Vec<u32> {
    let mut v = Vec::new();
    for line in s.lines().map(str::trim).filter(|l| !l.is_empty()) {
        match line.split_once('-') {
            Some((a, b)) => {
                if let (Ok(a), Ok(b)) = (a.parse::<u32>(), b.parse::<u32>())
                    && a <= b
                {
                    v.extend(a..=b);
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
        s += &format!("<View type=\"{}\"></View>", self.view);
        s += &format!(
            "<SelectedRow type=\"nativeID\" id=\"{}\"></SelectedRow>",
            self.selected
        );
        s += &format!(
            "<StatusToolbar visible=\"{}\"></StatusToolbar>",
            tf(self.toolbar)
        );
        s += "<Mode value=\"browseMode\"></Mode>";
        if !self.sort.is_empty() {
            s += "<SortList BlanksLast=\"False\" Maintain=\"True\" value=\"True\">";
            for f in &self.sort {
                let ty = if f.descending {
                    "Descending"
                } else {
                    "Ascending"
                };
                s += &format!(
                    "<Sort type=\"{ty}\"><PrimaryField><Field tableId=\"{}\" table=\"{}\" id=\"{}\" name=\"{}\"></Field></PrimaryField></Sort>",
                    f.table_id,
                    esc(&f.table),
                    f.id,
                    esc(&f.name)
                );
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
            let el = rest.split("</Sort>").next().unwrap_or_default();
            let f = |n: &str| attr(el, "Field", n).unwrap_or_default();
            sort.push(SortField {
                table_id: f("tableId").parse().unwrap_or(0),
                table: f("table"),
                id: f("id").parse().unwrap_or(0),
                name: f("name"),
                descending: attr(&format!("<{el}"), "Sort", "type").as_deref()
                    == Some("Descending"),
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
        })
    }

    /// The local file of the first `filewin:` / `filemac:` path.
    pub fn local_path(&self) -> Option<std::path::PathBuf> {
        self.paths.iter().find_map(|p| {
            let rest = p
                .strip_prefix("filewin:/")
                .or_else(|| p.strip_prefix("filemac:"))?;
            Some(std::path::PathBuf::from(rest))
        })
    }
}

// ------------------------------------------------------------- mail

/// One address or text of the mail dialog: typed, or a field's value
/// (*Spécifier*), with « collect the addresses in every record found ».
#[derive(Default, Clone)]
pub struct Part {
    pub text: String,
    pub field: Option<u32>,
    pub collect: bool,
}

/// File › Send › Mail… (§2.4): To, Cc, Bcc, Subject, Message.
#[derive(Default)]
pub struct Mail {
    pub multiple: bool,
    pub parts: [Part; 5],
}

/// Percent-encodes a `mailto:` part.
fn url_escape(s: &str) -> String {
    s.bytes()
        .map(|b| match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' | b'@' => {
                (b as char).to_string()
            }
            _ => format!("%{b:02X}"),
        })
        .collect()
}

/// A `mailto:` URL of `[to, cc, bcc, subject, body]`.
pub fn mailto(p: &[String; 5]) -> String {
    let q: Vec<String> = [("cc", 1), ("bcc", 2), ("subject", 3), ("body", 4)]
        .into_iter()
        .filter(|(_, i)| !p[*i].is_empty())
        .map(|(k, i)| format!("{k}={}", url_escape(&p[i])))
        .collect();
    let mut url = format!("mailto:{}", url_escape(&p[0]));
    if !q.is_empty() {
        url = format!("{url}?{}", q.join("&"));
    }
    url
}

impl Mail {
    /// The URLs Send hands to the OS: one for the current record, or one
    /// per record found. `value(field, record)` reads a field.
    pub fn urls(
        &self,
        found: &[usize],
        current: Option<usize>,
        value: &dyn Fn(u32, usize) -> String,
    ) -> Vec<String> {
        let records: Vec<usize> = if self.multiple {
            found.to_vec()
        } else {
            current.into_iter().collect()
        };
        let text = |p: &Part, r: Option<usize>| match p.field {
            Some(f) if p.collect => found
                .iter()
                .map(|x| value(f, *x))
                .filter(|v| !v.is_empty())
                .collect::<Vec<_>>()
                .join(","),
            Some(f) => r.map(|r| value(f, r)).unwrap_or_default(),
            None => p.text.clone(),
        };
        let one = |r: Option<usize>| mailto(&self.parts.clone().map(|p| text(&p, r)));
        if records.is_empty() {
            return vec![one(None)];
        }
        records.into_iter().map(|r| one(Some(r))).collect()
    }
}

// ------------------------------------------------------------ the App

impl App {
    /// Find mode's active request field (§2.5: Export Field Contents).
    pub(crate) fn request_field(&self) -> Option<u32> {
        (self.mode() == Mode::Find)
            .then_some(self.menu_state.field)
            .flatten()
            .and_then(|f| f.find)
    }

    /// Edit › Export Field Contents… in Find mode (§2.5, G03): the save
    /// dialog « Exporter des rubriques », the request field's text.
    /// ponytail: its two check boxes (open the file, mail it) are not
    /// drawn: the system dialog has no room for them.
    pub(crate) fn export_request_field(&mut self) {
        let Some(f) = self.request_field() else {
            return;
        };
        let text = self.request.get(&f).cloned().unwrap_or_default();
        #[cfg(not(target_arch = "wasm32"))]
        if let Some(p) = rfd::FileDialog::new()
            .set_title(l("Exporter des rubriques", "Export Field Contents"))
            .add_filter(l("Tout format", "All formats"), &["*"])
            .set_file_name(l("Sans titre.txt", "Untitled.txt"))
            .save_file()
            && let Err(e) = std::fs::write(p, text)
        {
            self.error = Some(e.to_string());
        }
        #[cfg(target_arch = "wasm32")]
        let _ = text;
    }

    /// Format › Text Color › Other Color… (§2.7): the dialog opens on the
    /// colour of the selection.
    pub(crate) fn open_other_color(&mut self, ctx: &egui::Context) {
        let Some(f) = self.format_field() else {
            return;
        };
        let rgb = self.current_style(ctx, f).map_or([0; 3], |c| c.rgb);
        self.app15.color = Some(ColorDialog::new(f, rgb));
    }

    /// The snapshot of the window (§2.3.2), `None` without a file.
    pub(crate) fn snapshot(&mut self, addresses: &[String]) -> Option<Snapshot> {
        let t = self.table()?;
        let found = self.found(t).clone();
        let pos = self.current.get(&t).copied().unwrap_or(0);
        let d = self.doc.as_ref()?;
        let tb = d.db.table(t)?;
        let l = d.layouts.get(self.layout)?;
        let id = |r: usize| tb.records.get(r).map_or(0, |x| x.id);
        let mut paths = Vec::new();
        if let Some(p) = d.path.as_ref() {
            let abs = std::path::absolute(p).unwrap_or_else(|_| p.clone());
            let s = abs.to_string_lossy().replace('\\', "/");
            paths.push(if cfg!(windows) {
                format!("filewin:/{}", s.trim_start_matches('/'))
            } else {
                format!("filemac:{s}")
            });
            let name = p
                .file_name()
                .map_or(String::new(), |n| n.to_string_lossy().into_owned());
            paths.extend(addresses.iter().map(|a| format!("fmnet:/{a}/{name}")));
        }
        let to = (l.table_occurrence & 0xFFF) as u32;
        let sort = if self.sorted.get(&t).copied().unwrap_or(false) {
            self.last_sort
                .iter()
                .filter_map(|(f, o)| {
                    let occ = if f >> 16 == 0 { to } else { f >> 16 };
                    let field = f & 0xFFFF;
                    let name = d.db.table_of(occ)?.field(field)?.name.clone();
                    let table = d.db.occurrences.iter().find(|o| o.id == occ)?.name.clone();
                    Some(SortField {
                        table_id: 0x104000 | u64::from(occ),
                        table,
                        id: field,
                        name,
                        descending: *o == engine::Order::Descending,
                    })
                })
                .collect()
        } else {
            Vec::new()
        };
        Some(Snapshot {
            paths,
            base_table: t,
            rows: found.iter().map(|r| id(*r)).collect(),
            layout: l.id,
            view: match self.view {
                View::Form => "form",
                View::List => "list",
                View::Table => "table",
            }
            .into(),
            selected: found.get(pos).map_or(0, |r| id(*r)),
            toolbar: self.win.toolbar,
            sort,
        })
    }

    /// File › Save/Send Records As › Snapshot Link… (§2.3.1): the save
    /// dialog « Enregistrer en lien snapshot », `<file>.fmpsl`.
    /// ponytail: its « Enregistrer » list (the current record only) and
    /// « Créer un courrier » box are not drawn (no room in the system
    /// dialog); the found set is saved.
    pub(crate) fn save_snapshot(&mut self) {
        if !self.commit() {
            return;
        }
        let addresses = self.addresses();
        let Some(s) = self.snapshot(&addresses) else {
            return;
        };
        let name = self.doc.as_ref().map_or(String::new(), |d| d.name.clone());
        #[cfg(not(target_arch = "wasm32"))]
        if let Some(p) = rfd::FileDialog::new()
            .set_title(l("Enregistrer en lien snapshot", "Save as Snapshot Link"))
            .add_filter(
                l("Fichiers de lien snapshot", "Snapshot link files"),
                &["fmpsl"],
            )
            .set_file_name(format!("{name}.fmpsl"))
            .save_file()
            && let Err(e) = std::fs::write(p, s.write())
        {
            self.error = Some(e.to_string());
        }
        #[cfg(target_arch = "wasm32")]
        let _ = (s, name);
    }

    /// The machine's addresses for the `fmnet:` paths (none in tests: no
    /// process is started there).
    fn addresses(&self) -> Vec<String> {
        if cfg!(test) {
            return Vec::new();
        }
        let (Some(d), Some(t)) = (self.doc.as_ref(), self.table()) else {
            return Vec::new();
        };
        let v = d.db.eval_source("Get ( SystemIPAddress )", t, 0, None);
        engine::stored_text(&v, &d.db.locale)
            .lines()
            .map(str::to_string)
            .filter(|s| !s.is_empty())
            .collect()
    }

    /// Opens a `.fmpsl` (§2.3.3): the file in a new window named as the
    /// snapshot (its own window when it was not open yet), showing the
    /// snapshot's layout, found set (deleted records left out), current
    /// record, view, sort and toolbar, in Browse mode.
    #[cfg(not(target_arch = "wasm32"))]
    pub(crate) fn open_snapshot(&mut self, p: &std::path::Path) {
        let snap = std::fs::read_to_string(p)
            .ok()
            .and_then(|s| Snapshot::parse(&s));
        let (Some(s), Some(file)) = (snap.clone(), snap.and_then(|s| s.local_path())) else {
            self.error = Some(l("Lien snapshot illisible.", "Unreadable snapshot link.").into());
            return;
        };
        let stem = p
            .file_stem()
            .map_or(String::new(), |n| n.to_string_lossy().into_owned());
        if self.is_file(&file) {
            return self.apply_snapshot(&s, Some(stem));
        }
        if let Some(a) = self.others.iter_mut().find(|a| a.is_file(&file)) {
            return a.apply_snapshot(&s, Some(stem));
        }
        self.open_path(&file);
        if self.is_file(&file) {
            self.apply_snapshot(&s, None);
        } else if let Some(a) = self.others.iter_mut().find(|a| a.is_file(&file)) {
            a.apply_snapshot(&s, None);
        }
    }

    /// Shows snapshot `s`, in a new window named `window` if given.
    pub(crate) fn apply_snapshot(&mut self, s: &Snapshot, window: Option<String>) {
        if let Some(name) = window {
            self.new_window();
            self.win.name = name;
        }
        if self.mode() != Mode::Browse {
            self.browse_mode();
        }
        let Some(d) = self.doc.as_ref() else { return };
        if let Some(i) = d.layouts.iter().position(|l| l.id == s.layout) {
            self.go_to_layout(i);
        }
        let Some(d) = self.doc.as_ref() else { return };
        let Some(tb) = d.db.table(s.base_table) else {
            return;
        };
        let at: std::collections::BTreeMap<u32, usize> = tb
            .records
            .iter()
            .enumerate()
            .map(|(i, r)| (r.id, i))
            .collect();
        let found: Vec<usize> = s.rows.iter().filter_map(|id| at.get(id).copied()).collect();
        let pos = at
            .get(&s.selected)
            .and_then(|r| found.iter().position(|x| x == r))
            .unwrap_or(0);
        let t = s.base_table;
        self.found.insert(t, found);
        self.current.insert(t, pos);
        self.sorted.insert(t, !s.sort.is_empty());
        self.last_sort = s
            .sort
            .iter()
            .map(|f| {
                let o = if f.descending {
                    engine::Order::Descending
                } else {
                    engine::Order::Ascending
                };
                (f.id, o)
            })
            .collect();
        self.set_view(match s.view.as_str() {
            "list" => View::List,
            "table" => View::Table,
            _ => View::Form,
        });
        self.win.toolbar = s.toolbar;
    }

    /// File › Send › Mail… (§2.4).
    pub(crate) fn open_mail(&mut self) {
        self.app15.mail = Some(Mail::default());
    }

    /// The dialogs of APP-15, each frame.
    pub(crate) fn app15_ui(&mut self, ctx: &egui::Context) {
        self.about_ui(ctx);
        self.color_ui(ctx);
        self.mail_ui(ctx);
        self.ddr_ui(ctx);
    }

    /// Help › About BaseCraft… (§2.2): a box with no title, BaseCraft's
    /// name, version, system and licence; *Notes de publication* stays
    /// greyed (no release yet).
    fn about_ui(&mut self, ctx: &egui::Context) {
        if !self.app15.about {
            return;
        }
        let r = egui::Modal::new(egui::Id::NULL.with("app15_about")).show(ctx, |ui| {
            ui.set_width(420.0);
            ui.heading("BaseCraft");
            ui.label(format!("Version {}", env!("CARGO_PKG_VERSION")));
            let os = match std::env::consts::OS {
                "windows" => "Windows",
                "macos" => "macOS",
                "linux" => "Linux",
                o => o,
            };
            ui.label(format!(
                "{} {os} {}",
                l("Système", "System"),
                std::env::consts::ARCH
            ));
            ui.label(l("Licence : MIT", "License: MIT"));
            egui::ScrollArea::vertical()
                .max_height(160.0)
                .show(ui, |ui| ui.small(include_str!("../../../LICENSE")));
            ui.horizontal(|ui| {
                ui.add_enabled(
                    false,
                    egui::Button::new(l("Notes de publication", "Release Notes")),
                );
                if ui.button(l("Remerciements", "Acknowledgments")).clicked() {
                    crate::script_ui::open_url(THANKS_URL);
                }
                if ui
                    .button(l("Contrat de licence", "License Agreement"))
                    .clicked()
                {
                    crate::script_ui::open_url(LICENSE_URL);
                }
            });
        });
        if r.should_close() {
            self.app15.about = false;
        }
    }

    /// The « Couleurs » dialog (§2.7), laid out as Windows': the basic
    /// and custom colours on the left; the colour field, the HLS and RGB
    /// values and *Ajouter aux couleurs personnalisées* on the right.
    fn color_ui(&mut self, ctx: &egui::Context) {
        let Some(mut d) = self.app15.color.take() else {
            return;
        };
        let mut done = None;
        let mut custom = self.app15.custom;
        egui::Window::new(l("Couleurs", "Color"))
            .id(egui::Id::NULL.with("app15_color"))
            .collapsible(false)
            .resizable(false)
            .show(ctx, |ui| {
                ui.horizontal_top(|ui| {
                    ui.vertical(|ui| {
                        ui.label(l("Couleurs de base :", "Basic colors:"));
                        egui::Grid::new("app15_basic")
                            .spacing(egui::vec2(4.0, 4.0))
                            .show(ui, |ui| {
                                for (i, c) in basic_colors().into_iter().enumerate() {
                                    if swatch(ui, Some(c), c == d.rgb) {
                                        d.rgb = c;
                                        d.hls = rgb_to_hls(c);
                                    }
                                    if i % 8 == 7 {
                                        ui.end_row();
                                    }
                                }
                            });
                        ui.label(l("Couleurs personnalisées :", "Custom colors:"));
                        egui::Grid::new("app15_custom")
                            .spacing(egui::vec2(4.0, 4.0))
                            .show(ui, |ui| {
                                for (i, c) in custom.iter().enumerate() {
                                    if swatch(ui, *c, *c == Some(d.rgb))
                                        && let Some(c) = *c
                                    {
                                        d.rgb = c;
                                        d.hls = rgb_to_hls(c);
                                    }
                                    if i % 8 == 7 {
                                        ui.end_row();
                                    }
                                }
                            });
                    });
                    ui.separator();
                    ui.vertical(|ui| {
                        let [r, g, b] = d.rgb;
                        let mut c = egui::Color32::from_rgb(r, g, b);
                        if egui::color_picker::color_picker_color32(
                            ui,
                            &mut c,
                            egui::color_picker::Alpha::Opaque,
                        ) {
                            d.rgb = [c.r(), c.g(), c.b()];
                            d.hls = rgb_to_hls(d.rgb);
                        }
                        let mut hls = d.hls.map(i32::from);
                        let mut rgb = d.rgb.map(i32::from);
                        let (mut hls_moved, mut rgb_moved) = (false, false);
                        egui::Grid::new("app15_values").show(ui, |ui| {
                            let rows = [
                                (l("Teinte :", "Hue:"), l("Rouge :", "Red:")),
                                (l("Satur. :", "Sat:"), l("Vert :", "Green:")),
                                (l("Lum. :", "Lum:"), l("Bleu :", "Blue:")),
                            ];
                            for (i, (a, b)) in rows.into_iter().enumerate() {
                                ui.label(a);
                                let max = if i == 0 { 239 } else { 240 };
                                hls_moved |= ui
                                    .add(egui::DragValue::new(&mut hls[i]).range(0..=max))
                                    .changed();
                                ui.label(b);
                                rgb_moved |= ui
                                    .add(egui::DragValue::new(&mut rgb[i]).range(0..=255))
                                    .changed();
                                ui.end_row();
                            }
                        });
                        if hls_moved {
                            d.hls = hls.map(|v| v as u16);
                            d.rgb = hls_to_rgb(d.hls);
                        } else if rgb_moved {
                            d.rgb = rgb.map(|v| v as u8);
                            d.hls = rgb_to_hls(d.rgb);
                        }
                        if ui
                            .button(l(
                                "Ajouter aux couleurs personnalisées",
                                "Add to Custom Colors",
                            ))
                            .clicked()
                        {
                            let i = custom.iter().position(Option::is_none).unwrap_or(0);
                            custom[i] = Some(d.rgb);
                        }
                    });
                });
                ui.horizontal(|ui| {
                    if ui.button("OK").clicked() {
                        done = Some(true);
                    }
                    if ui.button(l("Annuler", "Cancel")).clicked() {
                        done = Some(false);
                    }
                });
            });
        self.app15.custom = custom;
        match done {
            // 🔸 how FileMaker stores the colour: as the swatches' colours.
            Some(true) => self.format_text(ctx, d.field, &Fmt::Color(d.rgb)),
            Some(false) => {}
            None => self.app15.color = Some(d),
        }
    }

    /// « Envoyer le courrier » (§2.4). *Envoyer* builds `mailto:` URLs
    /// for the mail client; SMTP, OAuth and attachments are greyed (a
    /// `mailto:` URL carries none).
    fn mail_ui(&mut self, ctx: &egui::Context) {
        let Some(mut m) = self.app15.mail.take() else {
            return;
        };
        let fields: Vec<(u32, String)> = self
            .table()
            .and_then(|t| self.doc.as_ref()?.db.table(t))
            .map(|t| t.fields.iter().map(|f| (f.id, f.name.clone())).collect())
            .unwrap_or_default();
        let mut done = None;
        egui::Window::new(l("Envoyer le courrier", "Send Mail"))
            .id(egui::Id::NULL.with("app15_mail"))
            .collapsible(false)
            .resizable(false)
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    ui.label(l("Envoyer via :", "Send via:"));
                    egui::ComboBox::from_id_salt("app15_via")
                        .selected_text(l("Client de messagerie", "E-mail Client"))
                        .show_ui(ui, |ui| {
                            let _ = ui.selectable_label(true, l("Client de messagerie", "E-mail Client"));
                        });
                    ui.add_enabled(false, egui::Button::new(l("Définir…", "Specify…")));
                });
                ui.label(l("Créer :", "Create:"));
                ui.radio_value(
                    &mut m.multiple,
                    false,
                    l(
                        "Un courrier électronique utilisant des données de l'enregistrement actuel",
                        "One email using data from the current record",
                    ),
                );
                ui.radio_value(
                    &mut m.multiple,
                    true,
                    l(
                        "Courriers électroniques multiples (un pour chaque enregistrement du jeu trouvé)",
                        "Multiple emails (one for each record in found set)",
                    ),
                );
                let labels = [
                    l("À :", "To:"),
                    l("Cc :", "CC:"),
                    l("Cci :", "BCC:"),
                    l("Objet :", "Subject:"),
                    l("Message :", "Message:"),
                ];
                egui::Grid::new("app15_mail_parts").show(ui, |ui| {
                    for (i, (label, p)) in labels.iter().zip(m.parts.iter_mut()).enumerate() {
                        ui.label(*label);
                        match p.field {
                            Some(f) => {
                                let name = fields
                                    .iter()
                                    .find(|x| x.0 == f)
                                    .map_or("?", |x| x.1.as_str());
                                ui.label(format!("<{name}>"));
                            }
                            None if i == 4 => {
                                ui.text_edit_multiline(&mut p.text);
                            }
                            None => {
                                ui.text_edit_singleline(&mut p.text);
                            }
                        }
                        ui.menu_button("…", |ui| {
                            if ui.button(l("Texte", "Text")).clicked() {
                                p.field = None;
                                ui.close();
                            }
                            for (id, name) in &fields {
                                if ui.button(name).clicked() {
                                    p.field = Some(*id);
                                    ui.close();
                                }
                            }
                        });
                        if i < 3 {
                            ui.add_enabled(
                                p.field.is_some(),
                                egui::Checkbox::new(
                                    &mut p.collect,
                                    l(
                                        "Collecter les adresses dans tous les enregistrements trouvés",
                                        "Collect addresses across found set",
                                    ),
                                ),
                            );
                        }
                        ui.end_row();
                    }
                });
                ui.label(format!(
                    "{} {}",
                    l("Taille du message :", "Message size:"),
                    l("Non disponible", "Not available")
                ));
                ui.horizontal(|ui| {
                    ui.label(l("Joindre des fichiers", "Attach Files"));
                    ui.add_enabled(false, egui::Button::new(l("Spécifier…", "Specify…")));
                });
                ui.horizontal(|ui| {
                    if ui.button(l("Envoyer", "Send")).clicked() {
                        done = Some(true);
                    }
                    if ui.button(l("Annuler", "Cancel")).clicked() {
                        done = Some(false);
                    }
                });
            });
        match done {
            Some(true) => {
                for u in self.mail_urls(&m) {
                    crate::script_ui::open_url(&u);
                }
            }
            Some(false) => {}
            None => self.app15.mail = Some(m),
        }
    }

    /// The `mailto:` URLs of dialog `m` on this window's records.
    pub(crate) fn mail_urls(&mut self, m: &Mail) -> Vec<String> {
        let Some(t) = self.table() else {
            return Vec::new();
        };
        let found = self.found(t).clone();
        let current = self.current_record();
        let Some(d) = self.doc.as_ref() else {
            return Vec::new();
        };
        m.urls(&found, current, &|f, r| d.db.value(t, r, f).to_text())
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::expect_used)]
    use super::*;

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
            }],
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

    /// C03: the dialog opens on 40 / 40 / 40, a grey (hue 160, sat 0).
    #[test]
    fn colour_values() {
        assert_eq!(rgb_to_hls([40, 40, 40]), [160, 0, 38]);
        assert_eq!(hls_to_rgb([160, 0, 38]), [40, 40, 40]);
        for c in [[255, 0, 0], [0, 128, 255], [12, 200, 99], [255, 255, 255]] {
            let back = hls_to_rgb(rgb_to_hls(c));
            for i in 0..3 {
                assert!(
                    (i32::from(back[i]) - i32::from(c[i])).abs() <= 3,
                    "{c:?} {back:?}"
                );
            }
        }
        assert_eq!(basic_colors().len(), 48);
    }

    /// S01–S03 through the app: the found set in its order with its
    /// current record; the same file from Layout mode; opening the file
    /// on the open file gives a new window named after it, with that
    /// found set; the file itself is not changed.
    #[test]
    fn snapshot_in_the_app() {
        let mut app = crate::ui_tests::shop_app();
        let t = app.table().unwrap();
        let d = app.doc.as_mut().unwrap();
        while d.db.table(t).unwrap().records.len() < 5 {
            d.db.new_record(t).unwrap();
        }
        let dir = std::env::temp_dir().join(format!("bc_fmpsl_{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("shop.fmp12");
        app.doc.as_mut().unwrap().path = Some(file.clone());
        let before = app.doc.as_ref().unwrap().file.bytes().to_vec();
        app.found.insert(t, vec![4, 0, 1, 2]);
        app.current.insert(t, 1);
        let ids: Vec<u32> = {
            let tb = app.doc.as_ref().unwrap().db.table(t).unwrap();
            [4, 0, 1, 2].iter().map(|r| tb.records[*r].id).collect()
        };
        let s = app.snapshot(&[]).unwrap();
        assert_eq!(s.rows, ids);
        assert_eq!(s.selected, ids[1]);
        assert_eq!(s.base_table, t);
        assert!(s.paths[0].starts_with(if cfg!(windows) {
            "filewin:/"
        } else {
            "filemac:/"
        }));
        let text = s.write();
        assert!(text.contains("<Mode value=\"browseMode\"></Mode>"));
        assert!(text.contains(&format!("{}-{}", ids[1], ids[3])), "{text}");
        app.enter_layout();
        assert_eq!(app.snapshot(&[]).unwrap().write(), text, "S02");
        app.browse_mode();
        let link = dir.join("S1.fmpsl");
        std::fs::write(&link, &text).unwrap();
        app.found.remove(&t);
        app.current.insert(t, 0);
        app.open_snapshot(&link);
        assert_eq!(app.front_name(), "S1", "S03");
        assert_eq!(app.window_names().len(), 2);
        assert_eq!(app.found[&t], [4, 0, 1, 2]);
        assert_eq!(app.current[&t], 1);
        assert_eq!(app.mode(), Mode::Browse);
        assert_eq!(app.doc.as_ref().unwrap().file.bytes(), &before[..]);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    /// The About box and the ruler, drawn.
    #[test]
    fn about_and_ruler_drawn() {
        use egui_kittest::kittest::Queryable;
        let mut h = crate::ui_tests::harness_for(crate::ui_tests::shop_app());
        h.run_steps(2);
        h.state_mut().app15.about = true;
        h.state_mut().app15.ruler = true;
        h.run_steps(3);
        let v = format!("Version {}", env!("CARGO_PKG_VERSION"));
        assert!(h.query_by_label(&v).is_some());
        assert!(h.query_by_label("BaseCraft").is_some());
    }

    #[test]
    fn mail_urls() {
        let mut m = Mail::default();
        m.parts[0].text = "a@b.c".into();
        m.parts[3].text = "Hi there".into();
        let none = |_: u32, _: usize| String::new();
        assert_eq!(
            m.urls(&[0, 1], Some(0), &none),
            ["mailto:a@b.c?subject=Hi%20there"]
        );
        m.multiple = true;
        m.parts[0] = Part {
            field: Some(7),
            ..Default::default()
        };
        let v = |f: u32, r: usize| format!("u{r}@x.y{f}");
        assert_eq!(
            m.urls(&[0, 1], Some(0), &v),
            [
                "mailto:u0@x.y7?subject=Hi%20there",
                "mailto:u1@x.y7?subject=Hi%20there"
            ]
        );
        m.parts[0].collect = true;
        m.multiple = false;
        assert_eq!(
            m.urls(&[0, 1], Some(1), &v),
            ["mailto:u0@x.y7%2Cu1@x.y7?subject=Hi%20there"]
        );
    }
}
