//! IO-07 v1.2: *Save a Copy as XML* (structure), and the step *Save a
//! Copy as XML* (code 3).
//!
//! [`save_as_xml`] writes the document of §2.2: UTF-8 without a BOM, LF,
//! one element per line, one TAB per level, end tags always, texts in
//! CDATA, booleans `True` / `False`, English names. Two blocks:
//! `Structure` (the 17 catalogues of §2.2 in order, plus
//! `CustomFunctionsCatalog` / `CustomMenuSetCatalog` when the file has
//! some, at their place in the step's `catalogs_included` list) and
//! `Metadata` (the 9 members). Every object's `UUID` comes from its node:
//! `D8` (8-4-4-4-12 hex), `FC` (modifications), `FC01` (userName), `FC02`
//! (accountName), `FC03` (timestamp, [`fc03_timestamp`], §2.5.1); layout
//! objects and steps get the short `<UUID>`. The root `UUID` is key `10`
//! of node `17/04/01` (§2.5.2; `17/04/05`, the accounts, is never read).
//! v1.2 adds the §2.5.3 enumerations, the §2.5.4 parameter forms, the
//! §2.5.5 menus, the §2.5.6 `LocalCSS` and the §2.5.7 naming rule
//! ([`report_xml_paths`]).
//!
//! Choices, each 🔸 or silent in the spec:
//! - a file without key `10` of `17/04/01` gets [`Options::file_uuid`]
//!   (empty by default); `Source` is [`SOURCE`];
//! - unobserved enumeration values (§2.5.3 🔸) are written empty: the
//!   auto-enter modification time / name, a serial generated on commit,
//!   a strict *numeric only*, a `LeftTable` / `RightTable` on an external
//!   occurrence; `Less` is written for `<` (not observed);
//! - parameter forms (§2.5.4) are written only for the steps the spec saw
//!   them on (Go to Field, Loop, Close Window, Import / Export Records,
//!   Perform Find, Save Records as Excel), plus *With dialog* on the steps
//!   whose stored flags have the `0080` bit (SCR-01): Delete / Revert
//!   Record, Go to Record, Go to Portal Row, Omit Multiple, Sort Records,
//!   Relookup, Replace Field Contents, Commit Records, Perform
//!   Find/Replace. Their order inside a step (except step 143's) is ours.
//!   Not produced, the storage being unread: Install Menu Set's
//!   `CustomMenuSet` (its set reference), a named window's
//!   `WindowReference`, Export Records to Excel's `Excel` element, Save
//!   Records as Excel's title / subject / author parameters, the window
//!   steps' `Style` / `Bounds` / `Options`;
//! - `Export` › `Options name` is empty for the Windows character set,
//!   `ImportField`'s `isPredefined` / `delimiter` / `fieldNameRow`,
//!   `DataSourceReference`'s `isPredefined` / `delimiter` / `value` and a
//!   `Map`'s `Options` are the observed constants; a *match* `Map` has
//!   kind 2 and an empty name; an omit request's `action` is empty;
//! - menu items: `UUID` empty (storage unknown), `isSubMenuItem` `False`,
//!   `Shortcut` only for a command with a known shortcut (*Copier*,
//!   Ctrl = 4), `Override action` / `Shortcut` `False`; the menu's
//!   `Conditions` (storage unknown) hold an empty calculation; the mode
//!   bits are read only for the observed `…1F` (all but preview) and an
//!   absent key (all modes), else empty; `Base` only on standard menus;
//!   the menu set keeps its `UUID` / `TagList`, its `CustomMenuReference`
//!   has `name` / `id` as the example; the file's default set is not
//!   written (SCH-08 🔸);
//! - `LocalCSS` is written for an object with a local property other
//!   than 613; only 64 (font), the text styles of [`CSS_TEXT`], 69 and 72
//!   (size, line height), the colours of [`CSS_COLORS`] and 122
//!   and 618 (the shadows, LAY-08 v1.3.1 §2.8.1) are mapped, the others are left out;
//!   a font without a
//!   face gives `-fm-font-family(<family>)`; LAY-04 v1.2 §2.6: one rule
//!   `self:<state> .<part>` per override block, (1, 1) first, colours as
//!   `rgba(r%,g%,b%,a)` ([`parse_local_css`] reads them back);
//! - `hash` (LayoutObject, Step) is [`element_hash`]: our own MD5 of the
//!   element's text without the attribute. It will not match FileMaker's;
//!   compare files without it;
//! - calculation texts come from [`Options::calc_text`] (CAL-42a's
//!   source form is rendered by the calc crate); without it they are
//!   empty;
//! - security (accounts, privileges, `Authentication`, `Encryption`,
//!   `Login`, `SavePassword`) and theme content are written as empty
//!   elements with empty attributes and `membercount="0"`;
//! - not modelled in this crate, so written as empty shells or left out:
//!   `BaseDirectory`'s `relativeTo`, `FileAccessCatalog`'s authorizations, `PageSetup`'s
//!   children, sharing / sign-in flags (`False`), `Minimum`,
//!   `ExtendedAttributes`, `TableView`, `GridStyle`,
//!   `ClientType`;
//! - English names the spec does not give: part and object types are the
//!   LAY-01 / LAY-02 English wording in title case; step names come from
//!   the SCR / IO specs' tables, then docs/reference/script_steps.txt; an
//!   unknown code is `<unknown> [n]` (XML-D1 R23);
//! - attribute values the spec does not explain are empty (`Usage`,
//!   `Base`);
//! - multi-line texts (custom values, path lists) use LF;
//! - step parameters: XML-D1 R21 to R29's forms, for the steps of
//!   `Ctx::params`; what a step holds in no form known here is left out
//!   and the step listed by [`save_as_xml_listing`] (R30);
//! - a portal's rows are the in-portal objects whose id is at or after
//!   its first object and before the next portal's;
//! - scripts and layouts are listed in display order, folders and
//!   separators left out.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use crate::customfunctions::{CfHeader, CustomFunction};
use crate::fields::{DataType, Field, FieldCatalog, Kind as FieldKind};
use crate::layouts::{self, LayoutEntry, LayoutHeader, LayoutObjects, Object};
use crate::menus::{Menu, MenuSet, opt};
use crate::occurrences::{DataSource, OccDef};
use crate::options::IndexLang;
use crate::relations::{CREATE_1, CREATE_2, DELETE_1, DELETE_2, Op, RelCatalog};
use crate::runtime::{COMMAND_INVALID, FILE_MISSING, FileSystem};
use crate::scripts::{self, Calc, ObjRef, ScriptEntry, ScriptError, ScriptHeader, Step};
use crate::stream::Key;
use crate::tables::{self, Catalog, Items, Meta, key_number};
use crate::valuelists::{self, ValueList, VlHeader};

/// `Source`: BaseCraft's own version.
pub const SOURCE: &str = concat!("BaseCraft ", env!("CARGO_PKG_VERSION"));
/// The root's `version` attribute.
pub const VERSION: &str = "2.3.0.0";

/// Renders a CAL-42a source form as text.
pub type CalcText<'a> = &'a dyn Fn(&[u8]) -> String;

/// What the dialog or the step asks for.
#[derive(Default, Clone, Copy)]
pub struct Options<'a> {
    /// `File`: the file name with its extension.
    pub file_name: &'a str,
    /// The root `UUID` when the file has no key `10` in `17/04/01`.
    pub file_uuid: &'a str,
    /// *Inclure les détails pour les outils d'analyse* (`Has_DDR_INFO`;
    /// 🔸 the details themselves are not written).
    pub include_details: bool,
    /// The binary-data option (`binary_under_lo`; 🔸 nothing more).
    pub binary_under_lo: bool,
    /// One file per catalogue (`split_catalogs`; 🔸 one file is written).
    pub split_catalogs: bool,
    /// The catalogues left out (§2.1 *Catalogues à inclure*), by the
    /// names of [`CATALOGS`]; `FieldCatalog` is `FieldsForTables`, and
    /// `ScriptCatalog` the steps too (🔸).
    pub without: &'a [&'a str],
    /// Renders a CAL-42a source form as text.
    pub calc_text: Option<CalcText<'a>>,
}

/// §2.1: the step's `catalogs_included`, in its order.
/// `PersistentStoreCatalog` and `LibraryCatalog` are never written (🔸
/// their contents).
pub const CATALOGS: [&str; 20] = [
    "PersistentStoreCatalog",
    "BaseDirectoryCatalog",
    "FileAccessCatalog",
    "ExternalDataSourceCatalog",
    "BaseTableCatalog",
    "TableOccurrenceCatalog",
    "CustomFunctionsCatalog",
    "ValueListCatalog",
    "FieldCatalog",
    "RelationshipCatalog",
    "CustomMenuCatalog",
    "CustomMenuSetCatalog",
    "ScriptCatalog",
    "ThemeCatalog",
    "LayoutCatalog",
    "LibraryCatalog",
    "PrivilegeSetsCatalog",
    "ExtendedPrivilegesCatalog",
    "AccountsCatalog",
    "Metadata",
];

/// 🔸 The `hash` of a LayoutObject or Step: FileMaker's computation is
/// unknown (IO-07 §5); ours is the upper-case MD5 of the element's text
/// (its lines, tabs included) without the `hash` attribute.
pub fn element_hash(text: &str) -> String {
    crate::containers::md5(text.as_bytes())
        .iter()
        .map(|b| format!("{b:02X}"))
        .collect()
}

/// `D8` as text: 16 bytes, upper-case hex, 8-4-4-4-12; empty otherwise.
pub fn uuid_text(d8: Option<&[u8]>) -> String {
    let Some(b) = d8.filter(|b| b.len() == 16) else {
        return String::new();
    };
    let h: String = b.iter().map(|x| format!("{x:02X}")).collect();
    format!(
        "{}-{}-{}-{}-{}",
        &h[..8],
        &h[8..12],
        &h[12..16],
        &h[16..20],
        &h[20..]
    )
}

/// `FC03` as the XML `timestamp` (§2.5.1): a length byte, then a REC-04
/// §2.3 timestamp key (3 date bytes, the number key of the seconds since
/// midnight), local time with no zone: `2026-11-30T02:05:14`. Fractions
/// of a second are dropped (🔸 not observed). `None` when it does not
/// decode.
pub fn fc03_timestamp(v: &[u8]) -> Option<String> {
    let (&len, rest) = v.split_first()?;
    let key = rest.get(..usize::from(len))?;
    let (date, num) = key.split_at_checked(3)?;
    let d = u32::from_be_bytes([0, date[0], date[1], date[2]]).checked_sub(0x80_0000)?;
    let (year, month, day) = (d >> 10, (d >> 6) & 0xF, d & 0x1F);
    let (&0x80, num) = num.split_first()? else {
        return None;
    };
    let (&e, digits) = num.split_first()?;
    let mut secs: u32 = 0;
    let nibbles = digits.iter().flat_map(|b| [b >> 4, b & 0xF]);
    let mut n = nibbles.take_while(|&x| x != 0);
    for _ in 0..e {
        let digit = n.next().map_or(0, |x| u32::from(x) - 1);
        secs = secs.checked_mul(10)?.checked_add(digit)?;
    }
    if !(1..=12).contains(&month) || !(1..=31).contains(&day) || secs >= 86_400 {
        return None;
    }
    Some(format!(
        "{year:04}-{month:02}-{day:02}T{:02}:{:02}:{:02}",
        secs / 3600,
        secs / 60 % 60,
        secs % 60
    ))
}

/// §2.5.7: the XML paths of several open files, each `<file>.xml` beside
/// it; a name that `exists` (or is already given here) becomes `<file>
/// Copie.xml`, then `<file> Copie 1.xml`, `<file> Copie 2.xml`… The
/// summary (`FMPReport`) is written after them to the chosen path, so it
/// overwrites a file's XML of the same name.
pub fn report_xml_paths(files: &[PathBuf], exists: &dyn Fn(&Path) -> bool) -> Vec<PathBuf> {
    let mut out: Vec<PathBuf> = vec![];
    for f in files {
        let stem = f.file_stem().and_then(|s| s.to_str()).unwrap_or_default();
        let taken = |p: &Path| exists(p) || out.iter().any(|o| o == p);
        let p = (0..)
            .map(|i| {
                let name = match i {
                    0 => format!("{stem}.xml"),
                    1 => format!("{stem} Copie.xml"),
                    n => format!("{stem} Copie {}.xml", n - 1),
                };
                f.with_file_name(name)
            })
            .find(|p| !taken(p))
            .unwrap_or_default();
        out.push(p);
    }
    out
}

/// LAY-02 v1.14 §2.5: `<CurrentScript value>` of a Perform Script
/// button, for 16.3.2 = 1 … 4.
pub const CURRENT_SCRIPT: [&str; 4] = ["Halt", "Exit", "Resume", "Pause"];

/// The English name of step `code` (IO-07 §2.2: whatever the locale).
pub fn step_name(code: u16) -> Option<&'static str> {
    STEP_NAMES
        .iter()
        .find(|(c, _)| *c == code)
        .map(|(_, n)| *n)
        .or_else(|| {
            // The others: docs/reference/script_steps.txt, `id<TAB>name`.
            include_str!("../../../docs/reference/script_steps.txt")
                .lines()
                .filter_map(|l| l.split_once('\t'))
                .find(|(c, _)| c.parse() == Ok(code))
                .map(|(_, n)| n.trim_end())
        })
}

/// Step codes and English names, as the SCR / IO / REC specs list them.
const STEP_NAMES: &[(u16, &str)] = &[
    (1, "Perform Script"),
    (3, "Save a Copy as XML"),
    (6, "Go to Layout"),
    (7, "New Record/Request"),
    (8, "Duplicate Record/Request"),
    (9, "Delete Record/Request"),
    (11, "Insert From Index"),
    (13, "Insert Current Date"),
    (14, "Insert Current Time"),
    (16, "Go to Record/Request/Page"),
    (17, "Go to Field"),
    (18, "Check Selection"),
    (19, "Check Record"),
    (20, "Check Found Set"),
    (21, "Unsort Records"),
    (22, "Enter Find Mode"),
    (23, "Show All Records"),
    (24, "Modify Last Find"),
    (25, "Omit Record"),
    (26, "Omit Multiple Records"),
    (27, "Show Omitted Only"),
    (28, "Perform Find"),
    (29, "Show/Hide Toolbars"),
    (30, "View As"),
    (31, "Adjust Window"),
    (32, "Open Help"),
    (33, "Open File"),
    (34, "Close File"),
    (35, "Import Records"),
    (36, "Export Records"),
    (37, "Save a Copy as"),
    (38, "Open Manage Database"),
    (39, "Sort Records"),
    (40, "Relookup Field Contents"),
    (41, "Enter Preview Mode"),
    (42, "Print Setup"),
    (43, "Print"),
    (44, "Exit Application"),
    (45, "Undo/Redo"),
    (46, "Cut"),
    (47, "Copy"),
    (48, "Paste"),
    (49, "Clear"),
    (50, "Select All"),
    (51, "Revert Record/Request"),
    (55, "Enter Browse Mode"),
    (57, "Send Event"),
    (60, "Insert Current User Name"),
    (61, "Insert Text"),
    (62, "Pause/Resume Script"),
    (63, "Send Mail"),
    (64, "Send DDE Execute (Windows)"),
    (65, "Dial Phone"),
    (66, "Speak (macOS)"),
    (67, "Perform AppleScript (macOS)"),
    (68, "If"),
    (69, "Else"),
    (70, "End If"),
    (71, "Loop"),
    (72, "Exit Loop If"),
    (73, "End Loop"),
    (74, "Go to Related Record"),
    (75, "Commit Records/Requests"),
    (76, "Set Field"),
    (77, "Insert Calculated Result"),
    (79, "Freeze Window"),
    (80, "Refresh Window"),
    (81, "Scroll Window"),
    (82, "New File"),
    (84, "Set Multi-User"),
    (85, "Allow User Abort"),
    (86, "Set Error Capture"),
    (87, "Show Custom Dialog"),
    (88, "Open Script Workspace"),
    (89, "# (Comment)"),
    (90, "Halt Script"),
    (91, "Replace Field Contents"),
    (92, "Show/Hide Text Ruler"),
    (93, "Beep"),
    (94, "Set Use System Formats"),
    (95, "Recover File"),
    (96, "Save a Copy as Add-on Package"),
    (97, "Set Zoom Level"),
    (99, "Go to Portal Row"),
    (102, "Flush Cache to Disk"),
    (103, "Exit Script"),
    (105, "Open Settings"),
    (106, "Correct Word"),
    (107, "Spelling Options"),
    (108, "Select Dictionaries"),
    (109, "Edit User Dictionary"),
    (111, "Open URL"),
    (112, "Open Manage Value Lists"),
    (113, "Open Sharing"),
    (114, "Open File Options"),
    (115, "Allow Formatting Bar"),
    (116, "Set Next Serial Value"),
    (117, "Execute SQL"),
    (118, "Open Hosts"),
    (119, "Move/Resize Window"),
    (120, "Arrange All Windows"),
    (121, "Close Window"),
    (122, "New Window"),
    (123, "Select Window"),
    (124, "Set Window Title"),
    (125, "Else If"),
    (126, "Constrain Found Set"),
    (127, "Extend Found Set"),
    (128, "Perform Find/Replace"),
    (129, "Open Find/Replace"),
    (130, "Set Selection"),
    (133, "Open Record/Request"),
    (139, "Convert File"),
    (140, "Open Manage Data Sources"),
    (141, "Set Variable"),
    (142, "Install Menu Set"),
    (143, "Save Records as Excel"),
    (145, "Go to Object"),
    (146, "Set Web Viewer"),
    (147, "Set Field By Name"),
    (148, "Install OnTimer Script"),
    (149, "Open Edit Saved Finds"),
    (151, "Open Manage Layouts"),
    (156, "Open Manage Containers"),
    (157, "Install Plug-In File"),
    (165, "Open Manage Themes"),
    (166, "Show/Hide Menubar"),
    (167, "Refresh Object"),
    (172, "Open Upload To Host"),
    (174, "Enable Touch Keyboard"),
    (175, "Perform JavaScript in Web Viewer"),
    (177, "AVPlayer Play"),
    (178, "AVPlayer Set Playback State"),
    (179, "AVPlayer Set Options"),
    (180, "Refresh Portal"),
    (181, "Get Folder Path"),
    (183, "Open Favorites"),
    (188, "Get File Exists"),
    (189, "Get File Size"),
    (190, "Create Data File"),
    (191, "Open Data File"),
    (192, "Write to Data File"),
    (193, "Read from Data File"),
    (194, "Get Data File Position"),
    (195, "Set Data File Position"),
    (196, "Close Data File"),
    (197, "Delete File"),
    (199, "Rename File"),
    (203, "Execute FileMaker Data API"),
    (205, "Open Transaction"),
    (206, "Commit Transaction"),
    (207, "Revert Transaction"),
    (208, "Set Session Identifier"),
    (209, "Set Dictionary"),
    (223, "Set Revert Transaction on Error"),
];

/// A part type's English name (LAY-01 §2.3).
pub fn part_name(kind: u64) -> String {
    match kind {
        layouts::PART_TITLE_HEADER => "Title Header",
        layouts::PART_HEADER => "Header",
        layouts::PART_LEADING_SUMMARY => "Leading Grand Summary",
        layouts::PART_BODY => "Body",
        layouts::PART_SUB_SUMMARY_BELOW => "Sub-Summary",
        layouts::PART_FOOTER => "Footer",
        layouts::PART_TITLE_FOOTER => "Title Footer",
        layouts::PART_TOP_NAVIGATION => "Top Navigation",
        layouts::PART_BOTTOM_NAVIGATION => "Bottom Navigation",
        k => return k.to_string(),
    }
    .into()
}

/// A layout object's English type (LAY-02): a field by its control style.
pub fn object_type(o: &Object) -> String {
    match o.kind {
        layouts::OBJ_FIELD => match o.field.as_ref().and_then(|f| f.display) {
            Some(layouts::DISPLAY_DROPDOWN) => "Drop-down List",
            Some(layouts::DISPLAY_POPUP) => "Pop-up Menu",
            Some(layouts::DISPLAY_CHECKBOX) => "Checkbox Set",
            Some(layouts::DISPLAY_RADIO) => "Radio Button Set",
            Some(layouts::DISPLAY_CALENDAR) => "Drop-down Calendar",
            _ => "Edit Box",
        },
        layouts::OBJ_TEXT => "Text",
        layouts::OBJ_LINE => "Line",
        layouts::OBJ_RECTANGLE => "Rectangle",
        layouts::OBJ_GROUP => "Group",
        layouts::OBJ_PORTAL => "Portal",
        layouts::OBJ_BUTTON => "Button",
        layouts::OBJ_TAB_CONTROL => "Tab Control",
        layouts::OBJ_TAB_PANEL => "Tab Panel",
        layouts::OBJ_WEB_VIEWER
            if o.record.block(11).and_then(|b| b.int(1)) == Some(crate::charts::CHRT) =>
        {
            "Chart"
        }
        layouts::OBJ_WEB_VIEWER => "Web Viewer",
        layouts::OBJ_POPOVER_BUTTON => "Popover Button",
        layouts::OBJ_POPOVER => "Popover",
        layouts::OBJ_SLIDE_CONTROL => "Slide Control",
        layouts::OBJ_SLIDE_PANEL => "Slide Panel",
        layouts::OBJ_BUTTON_BAR => "Button Bar",
        k => return k.to_string(),
    }
    .into()
}

// ---------------------------------------------------------------- writer

fn tf(b: bool) -> &'static str {
    if b { "True" } else { "False" }
}

fn escape(v: &str) -> String {
    let mut out = String::with_capacity(v.len());
    for c in v.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\n' => out.push_str("&#10;"),
            '\r' => out.push_str("&#13;"),
            '\t' => out.push_str("&#9;"),
            c => out.push(c),
        }
    }
    out
}

type Attrs<'a> = &'a [(&'a str, String)];

/// Attribute lists: `at!["id" => 1, "name" => n]`.
macro_rules! at {
    ($($k:literal => $v:expr),* $(,)?) => { &[$(($k, ($v).to_string())),*] };
}

struct X {
    s: String,
    depth: usize,
}

impl X {
    fn start(&mut self, tag: &str, attrs: Attrs<'_>) {
        for _ in 0..self.depth {
            self.s.push('\t');
        }
        self.s.push('<');
        self.s.push_str(tag);
        for (k, v) in attrs {
            self.s.push_str(&format!(" {k}=\"{}\"", escape(v)));
        }
        self.s.push('>');
    }

    /// An element with children; one line `<a></a>` when `f` writes none.
    fn el(&mut self, tag: &str, attrs: Attrs<'_>, f: impl FnOnce(&mut Self)) {
        self.start(tag, attrs);
        self.s.push('\n');
        let mark = self.s.len();
        self.depth += 1;
        f(self);
        self.depth -= 1;
        if self.s.len() == mark {
            self.s.pop();
        } else {
            for _ in 0..self.depth {
                self.s.push('\t');
            }
        }
        self.s.push_str(&format!("</{tag}>\n"));
    }

    fn empty(&mut self, tag: &str, attrs: Attrs<'_>) {
        self.el(tag, attrs, |_| {});
    }

    /// Plain text (numbers, UUIDs).
    fn text(&mut self, tag: &str, attrs: Attrs<'_>, t: &str) {
        self.start(tag, attrs);
        self.s.push_str(&escape(t));
        self.s.push_str(&format!("</{tag}>\n"));
    }

    /// Text in CDATA.
    fn cdata(&mut self, tag: &str, attrs: Attrs<'_>, t: &str) {
        self.start(tag, attrs);
        self.s.push_str("<![CDATA[");
        self.s.push_str(&t.replace("]]>", "]]]]><![CDATA[>"));
        self.s.push_str("]]>");
        self.s.push_str(&format!("</{tag}>\n"));
    }

    /// An element whose first attribute is `hash` ([`element_hash`] of
    /// the element written by `f` without it).
    fn hashed(&mut self, tag: &str, f: impl FnOnce(&mut Self)) {
        let mut sub = X {
            s: String::new(),
            depth: self.depth,
        };
        f(&mut sub);
        let h = element_hash(&sub.s);
        self.s.push_str(
            &sub.s
                .replacen(&format!("<{tag} "), &format!("<{tag} hash=\"{h}\" "), 1),
        );
    }

    /// The full `UUID` of an object node (§2.3).
    fn uuid(&mut self, d8: Option<&[u8]>, meta: &Meta) {
        self.text(
            "UUID",
            at![
                "modifications" => meta.count.unwrap_or(0),
                "userName" => meta.user.as_deref().unwrap_or_default(),
                "accountName" => meta.account.as_deref().unwrap_or_default(),
                "timestamp" => meta.fc03.as_deref().and_then(fc03_timestamp).unwrap_or_default(),
            ],
            &uuid_text(d8),
        );
    }

    fn tags(&mut self) {
        self.empty("TagList", &[]);
    }

    fn order_list(&mut self, ids: &[u32]) {
        self.text("SortOrder", &[], "1");
        self.el("CustomOrderList", &[], |x| {
            for id in ids {
                x.text("key", &[], &id.to_string());
            }
        });
    }
}

/// Display order: `order`'s ids that exist, then the others by id.
fn ordered(order: &BTreeMap<u32, u32>, ids: impl Iterator<Item = u32>) -> Vec<u32> {
    let all: Vec<u32> = ids.collect();
    let mut out: Vec<u32> = order
        .values()
        .copied()
        .filter(|i| all.contains(i))
        .collect();
    out.extend(all.into_iter().filter(|i| !order.values().any(|o| o == i)));
    out
}

// ---------------------------------------------------------------- the file

struct Ctx<'a> {
    o: &'a Options<'a>,
    m: Items,
    tables: Catalog,
    occs: Catalog,
    fields: BTreeMap<u32, FieldCatalog>,
    sources: Catalog,
    source_paths: BTreeMap<u32, DataSource>,
    rels: RelCatalog,
    vlh: VlHeader,
    vls: BTreeMap<u32, ValueList>,
    cfh: CfHeader,
    cfs: BTreeMap<u32, CustomFunction>,
    sh: ScriptHeader,
    scripts: BTreeMap<u32, ScriptEntry>,
    lh: LayoutHeader,
    layouts: BTreeMap<u32, LayoutEntry>,
    objects: BTreeMap<u32, LayoutObjects>,
    menus: BTreeMap<u32, Menu>,
    sets: BTreeMap<u32, MenuSet>,
    /// `40/01` key `18`.
    default_set: u32,
    fonts: BTreeMap<u16, crate::themes::Font>,
    /// The clipboard's grammar (IO-08, [`layout_objects`]), else IO-07's.
    clipboard: bool,
    /// The steps written without all they hold, as `script, line: step`.
    incomplete: std::cell::RefCell<Vec<String>>,
    /// An add-on's names of base directories and of fields through an
    /// occurrence ([`AddonName`]); empty elsewhere.
    directory_ids: BTreeMap<u32, String>,
    occ_fields: BTreeMap<(u32, u32), String>,
    /// The clipboard `Object`s written, each once: a damaged file's popover
    /// holding its own button would go on for ever.
    written: std::cell::RefCell<std::collections::BTreeSet<u32>>,
    /// The objects of the layout being written whose contents are, each
    /// once: a damaged file's object may list itself.
    opened: std::cell::RefCell<std::collections::BTreeSet<u32>>,
}

/// The deepest an element holding objects goes: a damaged file's objects,
/// each in the one before, must not exhaust the stack. More than the 100
/// levels of objects its layout is opened with.
const MAX_DEPTH: usize = 250;

/// `(name, UUID)` of a referenced object.
type Named = (String, String);

impl Ctx<'_> {
    fn calc(&self, source: &[u8]) -> String {
        self.o.calc_text.map(|f| f(source)).unwrap_or_default()
    }

    /// `D8` and metadata of the node at `path`.
    fn node(&self, path: &[Key]) -> (Option<Vec<u8>>, Meta) {
        let mut p = path.to_vec();
        p.push(vec![0xD8]);
        (
            tables::get(&self.m, p).cloned(),
            tables::read_meta(&self.m, path),
        )
    }

    fn occ_def(&self, id: u32) -> Option<OccDef> {
        OccDef::parse(self.occs.entries.get(&id)?.link.as_deref()?)
    }

    fn occ(&self, id: u32) -> Named {
        self.occs.entries.get(&id).map_or_else(Named::default, |e| {
            (e.name.clone(), uuid_text(e.uid.as_deref()))
        })
    }

    fn table(&self, id: u32) -> Named {
        self.tables
            .entries
            .get(&id)
            .map_or_else(Named::default, |e| {
                (e.name.clone(), uuid_text(e.uid.as_deref()))
            })
    }

    fn field(&self, occ: u32, id: u32) -> Named {
        self.occ_def(occ)
            .filter(|d| d.source == 0)
            .and_then(|d| self.fields.get(&d.table)?.fields.get(&id))
            .map_or_else(Named::default, |f| {
                let name = self.occ_fields.get(&(occ, id)).unwrap_or(&f.name);
                (name.clone(), uuid_text(f.uid.as_deref()))
            })
    }

    fn tor(&self, x: &mut X, occ: u32) {
        let (name, uuid) = self.occ(occ);
        x.empty(
            "TableOccurrenceReference",
            at!["id" => occ, "name" => name, "UUID" => uuid],
        );
    }

    fn field_ref(&self, x: &mut X, occ: u32, field: u32, rep: Option<u64>) {
        let (name, uuid) = self.field(occ, field);
        // §2.5.4 (FindRequest): id, name, repetition, UUID.
        let mut a: Vec<(&str, String)> = vec![("id", field.to_string()), ("name", name)];
        if let Some(r) = rep {
            a.push(("repetition", r.to_string()));
        }
        a.push(("UUID", uuid));
        x.el("FieldReference", &a, |x| self.tor(x, occ));
    }

    fn calculation(&self, x: &mut X, source: &[u8]) {
        x.el("Calculation", &[], |x| {
            x.cdata("Text", &[], &self.calc(source))
        });
    }

    fn script(&self, id: u32) -> Named {
        self.scripts.get(&id).map_or_else(Named::default, |s| {
            (s.name.clone(), uuid_text(s.uid.as_deref()))
        })
    }

    fn layout_named(&self, id: u32) -> Named {
        self.layouts.get(&id).map_or_else(Named::default, |l| {
            (l.name.clone(), uuid_text(l.uid.as_deref()))
        })
    }

    fn menu_ids(&self) -> Vec<u32> {
        self.menus.keys().copied().collect()
    }

    // ---------------------------------------------------------- Structure

    fn structure(&self, x: &mut X) {
        type Cat<'c> = (&'static str, fn(&Ctx<'c>, &mut X));
        let mut cats: Vec<Cat<'_>> = vec![
            ("BaseDirectoryCatalog", Self::base_directories),
            ("FileAccessCatalog", Self::file_access),
            ("ExternalDataSourceCatalog", Self::data_sources),
            ("BaseTableCatalog", Self::base_tables),
            ("TableOccurrenceCatalog", Self::occurrences),
            ("CustomFunctionsCatalog", Self::custom_functions),
            ("ValueListCatalog", Self::value_lists),
            ("FieldCatalog", Self::fields_for_tables),
            ("RelationshipCatalog", Self::relationships),
            ("CustomMenuCatalog", Self::custom_menus),
            ("CustomMenuSetCatalog", Self::menu_sets),
            ("PasteIndexList", Self::paste_index),
            ("ScriptCatalog", Self::scripts),
            ("ThemeCatalog", Self::themes),
            ("LayoutCatalog", Self::layouts),
            ("PrivilegeSetsCatalog", Self::privilege_sets),
            ("ExtendedPrivilegesCatalog", Self::extended_privileges),
            ("AccountsCatalog", Self::accounts),
            ("ScriptCatalog", Self::steps_for_scripts),
        ];
        let sets = self.sets.keys().any(|&id| id != crate::menus::STANDARD_SET);
        cats.retain(|(name, _)| match *name {
            "CustomFunctionsCatalog" if self.cfs.is_empty() => false,
            "CustomMenuSetCatalog" if !sets => false,
            n => !self.o.without.contains(&n),
        });
        x.el("Structure", at!["membercount" => 1], |x| {
            x.el("AddAction", at!["membercount" => cats.len()], |x| {
                for (_, c) in cats {
                    c(self, x);
                }
            });
        });
    }

    fn base_directories(&self, x: &mut X) {
        // 🔸 `relativeTo` and the two switches are not known.
        let all = crate::containers::base_folders_of(&self.m);
        x.el(
            "BaseDirectoryCatalog",
            at!["generate" => tf(false), "temporary" => tf(false), "membercount" => all.len()],
            |x| {
                for (id, name) in &all {
                    let name = self.directory_ids.get(id).unwrap_or(name);
                    let a = at!["name" => name, "id" => id, "relativeTo" => ""];
                    x.empty("BaseDirectory", a);
                }
            },
        );
    }

    fn file_access(&self, x: &mut X) {
        // 🔸 Authorizations not modelled; Authentication excluded.
        x.el(
            "FileAccessCatalog",
            at!["sameHost" => tf(false), "required" => tf(false)],
            |x| x.empty("ObjectList", at!["membercount" => 0]),
        );
    }

    fn data_sources(&self, x: &mut X) {
        let c = &self.sources;
        let ids = ordered(&c.order, c.entries.keys().copied());
        x.el(
            "ExternalDataSourceCatalog",
            at!["membercount" => ids.len()],
            |x| {
                x.order_list(&ids);
                x.uuid(c.uid.as_deref(), &c.meta);
                x.tags();
                for e in ids.iter().filter_map(|id| c.entries.get(id)) {
                    x.el(
                        "ExternalDataSource",
                        at!["name" => e.name, "type" => "FileMaker", "id" => e.id],
                        |x| {
                            x.el("File", &[], |x| {
                                x.cdata("UniversalPathList", &[], &self.paths_of(e.id))
                            });
                            x.uuid(e.uid.as_deref(), &e.meta);
                            x.tags();
                        },
                    );
                }
            },
        );
    }

    fn paths_of(&self, source: u32) -> String {
        self.source_paths
            .get(&source)
            .map_or_else(String::new, |s| {
                s.paths
                    .iter()
                    .map(|p| p.display())
                    .collect::<Vec<_>>()
                    .join("\n")
            })
    }

    fn base_tables(&self, x: &mut X) {
        let c = &self.tables;
        let ids = ordered(&c.order, c.entries.keys().copied());
        x.el("BaseTableCatalog", at!["membercount" => ids.len()], |x| {
            x.order_list(&ids);
            x.uuid(c.uid.as_deref(), &c.meta);
            for e in ids.iter().filter_map(|id| c.entries.get(id)) {
                x.el(
                    "BaseTable",
                    at!["id" => e.id, "comment" => "", "name" => e.name],
                    |x| {
                        x.uuid(e.uid.as_deref(), &e.meta);
                        x.tags();
                    },
                );
            }
        });
    }

    fn occurrences(&self, x: &mut X) {
        let c = &self.occs;
        let ids = ordered(&c.order, c.entries.keys().copied());
        x.el(
            "TableOccurrenceCatalog",
            at!["membercount" => ids.len()],
            |x| {
                x.el("CustomOrderList", &[], |x| {
                    for id in &ids {
                        x.text("key", &[], &id.to_string());
                    }
                });
                x.uuid(c.uid.as_deref(), &c.meta);
                x.tags();
                for e in ids.iter().filter_map(|id| c.entries.get(id)) {
                    let def = self.occ_def(e.id);
                    let local = def.is_none_or(|d| d.source == 0);
                    x.el(
                        "TableOccurrence",
                        at![
                            "View" => "Full",
                            "height" => 0,
                            "id" => e.id,
                            "name" => e.name,
                            "type" => if local { "Local" } else { "External" },
                        ],
                        |x| {
                            x.uuid(e.uid.as_deref(), &e.meta);
                            let table = def.map_or(0, |d| d.table);
                            let (name, uuid) = if local {
                                self.table(table)
                            } else {
                                Named::default()
                            };
                            x.el(
                                "BaseTableSourceReference",
                                at!["type" => "BaseTableReference"],
                                |x| {
                                    x.empty(
                                        "BaseTableReference",
                                        at!["id" => table, "name" => name, "UUID" => uuid],
                                    )
                                },
                            );
                            let [l, t, w, h] = def.map_or([0.0; 4], |d| d.frame);
                            x.empty(
                                "CoordRect",
                                at!["top" => t, "left" => l, "bottom" => t + h, "right" => l + w],
                            );
                            let [r, g, b, a] = def.map_or([0; 4], |d| d.color);
                            x.empty(
                                "Color",
                                at!["red" => r, "green" => g, "blue" => b, "alpha" => a],
                            );
                            x.tags();
                        },
                    );
                }
            },
        );
    }

    fn custom_functions(&self, x: &mut X) {
        let h = &self.cfh;
        x.el(
            "CustomFunctionsCatalog",
            at!["membercount" => self.cfs.len()],
            |x| {
                x.uuid(h.uid.as_deref(), &h.meta);
                x.tags();
                for f in self.cfs.values() {
                    x.el(
                        "CustomFunction",
                        at![
                            "id" => f.id,
                            "name" => f.def.name,
                            "parameters" => f.def.params.join(";"),
                        ],
                        |x| {
                            x.uuid(f.uid.as_deref(), &f.meta);
                            x.tags();
                            self.calculation(x, &f.def.source);
                        },
                    );
                }
            },
        );
    }

    fn value_lists(&self, x: &mut X) {
        let h = &self.vlh;
        let ids = ordered(&h.by_id, self.vls.keys().copied());
        x.el("ValueListCatalog", at!["membercount" => ids.len()], |x| {
            x.order_list(&ids);
            x.uuid(h.uid.as_deref(), &h.meta);
            x.tags();
            for l in ids.iter().filter_map(|id| self.vls.get(id)) {
                x.el("ValueList", at!["id" => l.id, "name" => l.name], |x| {
                    self.value_list_source(x, l);
                    x.uuid(l.uid.as_deref(), &l.meta);
                    x.tags();
                });
            }
        });
    }

    fn value_list_source(&self, x: &mut X, l: &ValueList) {
        let kind = l.def.as_ref().map_or(valuelists::CUSTOM, |d| d.kind);
        match (kind, &l.def) {
            (valuelists::FIELD, Some(d)) => {
                x.empty("Source", at!["value" => "FromField"]);
                x.el("Field", &[], |x| {
                    let second = !d.second.is_none();
                    x.el(
                        "PrimaryField",
                        at![
                            "show" => tf(d.second_options & valuelists::SECOND_ONLY == 0),
                            "sort" => tf(d.second_options & valuelists::BY_SECOND == 0),
                        ],
                        |x| self.field_ref(x, d.first.occurrence, d.first.field, None),
                    );
                    if second {
                        x.el(
                            "SecondaryField",
                            at!["show" => tf(true), "sort" => tf(d.by_second())],
                            |x| self.field_ref(x, d.second.occurrence, d.second.field, None),
                        );
                    }
                    let related = d.second_options & valuelists::RELATED != 0;
                    x.el("ShowRelated", at!["value" => tf(related)], |x| {
                        if related {
                            self.tor(x, d.related_from);
                        }
                    });
                });
            }
            (valuelists::EXTERNAL, Some(d)) => {
                x.empty("Source", at!["value" => "External"]);
                x.el("External", &[], |x| {
                    let s = self.sources.entries.get(&d.data_source);
                    x.el(
                        "DataSourceReference",
                        at![
                            "id" => d.data_source,
                            "name" => s.map(|s| s.name.as_str()).unwrap_or_default(),
                            "UUID" => uuid_text(s.and_then(|s| s.uid.as_deref())),
                        ],
                        |x| x.cdata("UniversalPathList", &[], &self.paths_of(d.data_source)),
                    );
                    x.empty(
                        "ValueListReference",
                        at!["id" => d.external_list, "name" => "", "UUID" => ""],
                    );
                });
            }
            _ => {
                x.empty("Source", at!["value" => "Custom"]);
                x.el("CustomValues", &[], |x| {
                    x.cdata("Text", &[], &l.values.join("\n"))
                });
            }
        }
    }

    fn fields_for_tables(&self, x: &mut X) {
        let tables = ordered(&self.tables.order, self.tables.entries.keys().copied());
        x.el("FieldsForTables", at!["membercount" => tables.len()], |x| {
            for t in tables {
                let Some(fc) = self.fields.get(&t) else {
                    continue;
                };
                let ids = ordered(&fc.order, fc.fields.keys().copied());
                x.el("FieldCatalog", &[], |x| {
                    x.order_list(&ids);
                    x.uuid(fc.uid.as_deref(), &fc.meta);
                    x.tags();
                    let (name, uuid) = self.table(t);
                    x.empty(
                        "BaseTableReference",
                        at!["id" => t, "name" => name, "UUID" => uuid],
                    );
                    x.el("ObjectList", at!["membercount" => ids.len()], |x| {
                        for f in ids.iter().filter_map(|id| fc.fields.get(id)) {
                            self.field_def(x, f);
                        }
                    });
                });
            }
        });
    }

    /// The occurrence a field's formula is evaluated from (key `04`).
    fn formula(&self, f: &Field) -> Option<(u32, Vec<u8>)> {
        let get = |k: u8| {
            f.formula
                .iter()
                .find(|(i, _)| i.full == [vec![k]])
                .map(|(_, v)| v.clone())
        };
        let source = get(0x05)?;
        let occ = get(0x04)
            .and_then(|v| tables::parse_id_value(&v))
            .unwrap_or(0);
        Some((occ, source))
    }

    fn field_def(&self, x: &mut X, f: &Field) {
        let def = f.definition;
        let kind = def.and_then(|d| d.kind());
        let o = f.options();
        let fieldtype = match kind {
            Some(FieldKind::Calculation) => "Calculated",
            Some(FieldKind::Summary) => "Summary",
            _ => "Normal",
        };
        let datatype = match def.and_then(|d| d.data_type()) {
            Some(DataType::Container) => "Binary",
            Some(t) => t.word(),
            None => "",
        };
        let formula = self.formula(f);
        let calc_el = |x: &mut X| {
            if let Some((occ, src)) = &formula {
                x.el("Calculation", &[], |x| {
                    self.tor(x, *occ);
                    x.cdata("Text", &[], &self.calc(src));
                });
            }
        };
        x.el(
            "Field",
            at![
                "id" => f.id,
                "name" => f.name,
                "fieldtype" => fieldtype,
                "datatype" => datatype,
                "comment" => f.comment.as_deref().unwrap_or_default(),
            ],
            |x| {
                x.uuid(f.uid.as_deref(), &f.meta);
                let serial = o.serial_on_create() || o.serial_on_commit();
                let auto = if o.auto_calc() {
                    "Calculated"
                } else if serial {
                    "SerialNumber"
                } else if o.auto_data() {
                    "ConstantData"
                } else if o.last_visited() {
                    "LastVisited"
                } else {
                    o.auto_value().map_or("", auto_value_name)
                };
                let standard = kind == Some(FieldKind::Standard);
                x.el(
                    "AutoEnter",
                    at![
                        "type" => auto,
                        "prohibitModification" => tf(o.prohibit_modification()),
                        "overwriteExisting" => tf(o.calc_replaces()),
                        "alwaysEvaluate" => tf(false),
                    ],
                    |x| {
                        if serial {
                            // 🔸 OnCommit not observed: empty.
                            let generate = if o.serial_on_create() { "OnCreation" } else { "" };
                            x.empty(
                                "SerialNumber",
                                at![
                                    "increment" => o.serial_increment(),
                                    "nextvalue" => f.side.next_serial.as_deref().unwrap_or_default(),
                                    "generate" => generate,
                                ],
                            );
                        }
                        if o.auto_data() {
                            x.text("ConstantData", &[], f.side.data.as_deref().unwrap_or_default());
                        }
                        if standard && o.auto_calc() {
                            x.el("Calculated", at!["enable" => tf(true)], calc_el);
                        }
                    },
                );
                if standard {
                    x.el(
                        "Validation",
                        at![
                            "alwaysValidate" => tf(o.validate_always()),
                            "type" => if o.validate_always() { "Always" } else { "OnlyDuringDataEntry" },
                            "allowOverride" => tf(!o.no_override()),
                            "notEmpty" => tf(o.not_empty()),
                            "unique" => tf(o.unique()),
                            "existing" => tf(o.existing()),
                        ],
                        |x| {
                            // 🔸 numeric only: its word was not observed.
                            if o.four_digit_year() {
                                x.text("Strict", &[], "FourDigitYear");
                            }
                            if o.in_range() {
                                let s = &f.side;
                                x.empty(
                                    "Range",
                                    at![
                                        "to" => s.range_high.as_deref().unwrap_or_default(),
                                        "from" => s.range_low.as_deref().unwrap_or_default(),
                                    ],
                                );
                            }
                            if o.max_chars() {
                                x.text("MaximumSize", &[], &o.max_length().to_string());
                            }
                        },
                    );
                }
                let index = if o.word_index() {
                    "All"
                } else if o.value_index() {
                    "Minimal"
                } else {
                    "None"
                };
                let lang = o.index_lang();
                // §2.5.3: each attribute only when it applies.
                let mut st: Vec<(&str, String)> = vec![];
                if !o.global() {
                    st.push(("autoIndex", tf(!o.auto_index_off()).into()));
                    st.push(("index", index.into()));
                }
                st.push(("global", tf(o.global()).into()));
                st.push((
                    "maxRepetitions",
                    def.map_or(1, |d| d.repetitions()).to_string(),
                ));
                if kind == Some(FieldKind::Calculation) {
                    st.push(("storeCalculationResults", tf(!o.unstored()).into()));
                }
                x.el(
                    "Storage",
                    &st,
                    |x| {
                        x.empty(
                            "LanguageReference",
                            at!["name" => lang_name(lang), "id" => lang.code()],
                        )
                    },
                );
                x.text("TagList", at!["primary" => tf(false)], "");
                x.empty("Annotation", &[]);
                x.empty("DisplayNames", at!["enable" => tf(false)]);
                if kind == Some(FieldKind::Calculation) {
                    calc_el(x);
                }
            },
        );
    }

    fn relationships(&self, x: &mut X) {
        let c = &self.rels;
        x.el(
            "RelationshipCatalog",
            at!["membercount" => c.rels.len()],
            |x| {
                x.uuid(c.uid.as_deref(), &c.meta);
                for r in c.rels.values() {
                    let d = &r.def;
                    let flag = |m: u32| tf(d.flags & m != 0);
                    x.el("Relationship", at!["id" => r.id], |x| {
                        x.uuid(r.uid.as_deref(), &r.meta);
                        for (tag, occ, create, delete) in [
                            ("LeftTable", d.occ1, CREATE_1, DELETE_1),
                            ("RightTable", d.occ2, CREATE_2, DELETE_2),
                        ] {
                            // 🔸 An external occurrence: not observed.
                            let local = self.occ_def(occ).is_none_or(|d| d.source == 0);
                            x.el(
                                tag,
                                at![
                                    "cascadeCreate" => flag(create),
                                    "cascadeDelete" => flag(delete),
                                    "type" => if local { "Local" } else { "" },
                                ],
                                |x| self.tor(x, occ),
                            );
                        }
                        x.el(
                            "JoinPredicateList",
                            at!["membercount" => d.criteria.len()],
                            |x| {
                                for c in &d.criteria {
                                    x.el("JoinPredicate", at!["type" => op_name(c.op)], |x| {
                                        x.el("LeftField", &[], |x| {
                                            self.field_ref(x, d.occ1, c.field1, None)
                                        });
                                        x.el("RightField", &[], |x| {
                                            self.field_ref(x, d.occ2, c.field2, None)
                                        });
                                    });
                                }
                            },
                        );
                        x.tags();
                    });
                }
            },
        );
    }

    fn custom_menus(&self, x: &mut X) {
        let ids = self.menu_ids();
        let (uid, meta) = self.node(&[vec![crate::menus::MENUS], vec![1]]);
        x.el("CustomMenuCatalog", at!["membercount" => ids.len()], |x| {
            paste_list(x, &ids);
            x.order_list(&ids);
            x.uuid(uid.as_deref(), &meta);
            x.tags();
            for m in self.menus.values() {
                x.el("CustomMenu", at!["name" => self.menu_name(m.id), "id" => m.id], |x| {
                    if m.standard {
                        let (uid, meta) = self.node(&[
                            vec![crate::menus::MENUS],
                            vec![0x05],
                            key_number(m.id).unwrap_or_default(),
                        ]);
                        x.uuid(uid.as_deref(), &meta);
                    } else {
                        x.uuid(m.uid.as_deref(), &m.meta);
                    }
                    x.tags();
                    x.el("MenuItemList", at!["membercount" => m.items.len()], |x| {
                        for (i, it) in m.items.iter().enumerate() {
                            self.menu_item(x, i, it);
                        }
                    });
                    x.el("Conditions", &[], |x| {
                        let c = m.install.as_ref().map_or(&[][..], |c| &c.source);
                        x.el("Install", &[], |x| self.calculation(x, c))
                    });
                    x.text("Comment", &[], &m.comment);
                    if m.standard {
                        x.empty("Base", at!["name" => "", "value" => ""]);
                    }
                    // SCH-08 v1.4 §2.6.
                    let modes = [opt::BROWSE, opt::FIND, opt::PREVIEW].map(|b| tf(m.in_mode(b)));
                    x.el(
                        "Options",
                        at!["browseMode" => modes[0], "findMode" => modes[1], "previewMode" => modes[2]],
                        |x| {
                            if let Some(t) = &m.title {
                                x.el("Override", &[], |x| {
                                    x.el("Title", &[], |x| self.calculation(x, &t.source))
                                });
                            }
                        },
                    );
                });
            }
        });
    }

    /// A menu's name: a standard one in brackets (§2.5.5).
    fn menu_name(&self, id: u32) -> String {
        match id
            .checked_sub(1)
            .and_then(|i| STANDARD_MENUS.get(i as usize))
        {
            Some(n) => format!("[{n}]"),
            None => self
                .menus
                .get(&id)
                .map(|m| m.name.clone())
                .unwrap_or_default(),
        }
    }

    /// A set's name: the standard set in English (§2.5.5).
    fn set_name(&self, id: u32) -> String {
        match self.sets.get(&id) {
            Some(s) if s.standard => STANDARD_SET_NAME.into(),
            Some(s) => s.name.clone(),
            None => String::new(),
        }
    }

    fn menu_item(&self, x: &mut X, index: usize, it: &crate::menus::Item) {
        let sep = it.separator();
        x.hashed("CustomMenuItem", |x| {
            x.el(
                "CustomMenuItem",
                at![
                    "index" => index,
                    "isSubMenuItem" => tf(it.submenu().is_some()),
                    "isSeparatorItem" => tf(sep),
                ],
                |x| {
                    x.text("UUID", &[], "");
                    x.el("Conditions", &[], |x| {
                        x.el("Install", &[], |x| {
                            self.calculation(
                                x,
                                it.install
                                    .as_ref()
                                    .map(|c| c.source.as_slice())
                                    .unwrap_or_default(),
                            )
                        })
                    });
                    if !sep {
                        if let Some(n) = it.name.as_ref().filter(|_| it.overridden()) {
                            x.el("Name", &[], |x| self.calculation(x, &n.source));
                        }
                        let info = crate::menus::command_info(it.command());
                        let own = it.shortcut().map(|(k, m)| (k.into(), m.into()));
                        if let Some((key, modifier)) =
                            own.or_else(|| info.and_then(|(_, s)| shortcut(s)))
                        {
                            x.empty("Shortcut", at!["key" => key, "modifier" => modifier]);
                        }
                        match info {
                            Some((name, _)) => x.empty(
                                "Command",
                                at!["name" => name.replace('&', ""), "id" => it.command()],
                            ),
                            None => x.empty("Command", at!["id" => it.command()]),
                        }
                    }
                    x.empty(
                        "Override",
                        at![
                            "name" => tf(it.overridden()),
                            // 🔸 The forms of the action's step and of
                            // a sub-menu's link are not known.
                            "action" => tf(it.action()),
                            "Shortcut" => tf(it.shortcut().is_some()),
                        ],
                    );
                },
            );
        });
    }

    fn menu_sets(&self, x: &mut X) {
        let (uid, meta) = self.node(&[vec![crate::menus::MENU_SETS], vec![1]]);
        let sets: Vec<&MenuSet> = self
            .sets
            .values()
            .filter(|s| s.id != crate::menus::STANDARD_SET)
            .collect();
        x.el(
            "CustomMenuSetCatalog",
            at!["membercount" => sets.len()],
            |x| {
                x.uuid(uid.as_deref(), &meta);
                x.tags();
                // §2.5.5: the file's default set (🔸 its place here).
                let id = self.default_set;
                let uuid = self.sets.get(&id).and_then(|s| s.uid.as_deref());
                x.empty(
                    "CustomMenuSetReference",
                    at!["id" => id, "name" => self.set_name(id), "UUID" => uuid_text(uuid)],
                );
                for s in sets {
                    x.el(
                        "CustomMenuSet",
                        at!["name" => s.name, "id" => s.id, "comment" => s.comment],
                        |x| {
                            x.uuid(s.uid.as_deref(), &s.meta);
                            x.tags();
                            x.el("CustomMenuList", at!["membercount" => s.menus.len()], |x| {
                                for &id in &s.menus {
                                    x.empty(
                                        "CustomMenuReference",
                                        at!["name" => self.menu_name(id), "id" => id],
                                    );
                                }
                            });
                        },
                    );
                }
            },
        );
    }

    fn paste_index(&self, x: &mut X) {
        x.empty("PasteIndexList", at!["membercount" => 0]);
    }

    fn script_ids(&self) -> Vec<u32> {
        ordered(&self.sh.order, self.scripts.keys().copied())
            .into_iter()
            .filter(|id| {
                self.scripts
                    .get(id)
                    .is_some_and(|s| s.kind() == scripts::Kind::Script)
            })
            .collect()
    }

    fn scripts(&self, x: &mut X) {
        let ids = self.script_ids();
        x.el("ScriptCatalog", at!["membercount" => ids.len()], |x| {
            x.uuid(self.sh.uid.as_deref(), &self.sh.meta);
            x.tags();
            for s in ids.iter().filter_map(|id| self.scripts.get(id)) {
                x.el("Script", at!["id" => s.id, "name" => s.name], |x| {
                    x.uuid(s.uid.as_deref(), &s.meta);
                    // §2.5.3: an unchecked script is hidden, text `8`.
                    let hidden = !s.in_menu();
                    x.text(
                        "Options",
                        at![
                            "hidden" => tf(hidden),
                            "access" => "ReadWrite",
                            "SiriShortcutVisible" => tf(false),
                            "runwithfullaccess" => tf(s.full_access()),
                            "compatibility" => 0,
                        ],
                        if hidden { "8" } else { "0" },
                    );
                    x.tags();
                });
            }
        });
    }

    fn themes(&self, x: &mut X) {
        x.empty("ThemeCatalog", at!["membercount" => 0]);
    }

    fn layout_ids(&self) -> Vec<u32> {
        ordered(&self.lh.order, self.layouts.keys().copied())
            .into_iter()
            .filter(|id| {
                self.layouts
                    .get(id)
                    .is_some_and(|l| l.kind() == layouts::Kind::Layout)
            })
            .collect()
    }

    fn layouts(&self, x: &mut X) {
        let ids = self.layout_ids();
        x.el("LayoutCatalog", at!["membercount" => ids.len()], |x| {
            x.uuid(self.lh.uid.as_deref(), &self.lh.meta);
            x.tags();
            for l in ids.iter().filter_map(|id| self.layouts.get(id)) {
                self.layout(x, l);
            }
        });
    }

    fn layout(&self, x: &mut X, l: &LayoutEntry) {
        self.opened.borrow_mut().clear();
        let objs = self.objects.get(&l.id);
        x.el(
            "Layout",
            at![
                "id" => l.id,
                "name" => l.name,
                "width" => l.width().unwrap_or(layouts::DEFAULT_WIDTH),
            ],
            |x| {
                self.tor(x, l.occurrence().unwrap_or(0));
                let theme = l.theme.unwrap_or(0);
                let (uid, _) = self.node(&[
                    vec![layouts::THEMES],
                    vec![0x05],
                    key_number(theme).unwrap_or_default(),
                ]);
                // LAY-04: name and Base are internal theme identifiers.
                x.empty(
                    "LayoutThemeReference",
                    at!["id" => theme, "name" => "", "UUID" => uuid_text(uid.as_deref()), "Base" => ""],
                );
                let parts = l.parts.as_deref().unwrap_or_default();
                x.el("PartsList", at!["membercount" => parts.len()], |x| {
                    for p in parts {
                        let kind = p.kind().unwrap_or(0);
                        let name = part_name(kind);
                        x.el("Part", at!["type" => name, "kind" => kind], |x| {
                            x.empty(
                                "Definition",
                                at![
                                    "type" => name,
                                    "kind" => kind,
                                    "size" => p.height().unwrap_or(0.0),
                                    "absolute" => p.top().unwrap_or(0.0),
                                    "Options" => p.options(),
                                ],
                            );
                            if let Some(objs) = objs.filter(|_| !p.objects.is_empty()) {
                                self.object_list(x, l.id, objs, &p.objects);
                            }
                        });
                    }
                });
                x.uuid(l.uid.as_deref(), &l.meta);
                x.tags();
                x.text("Options", at!["hidden" => tf(!l.in_menu())], &l.f0.to_string());
                x.el("MenuSet", &[], |x| {
                    let id = l.menu_set();
                    let s = self.sets.get(&id);
                    x.empty(
                        "CustomMenuSetReference",
                        at![
                            "id" => id,
                            "name" => self.set_name(id),
                            "UUID" => uuid_text(s.and_then(|s| s.uid.as_deref())),
                        ],
                    );
                });
            },
        );
    }

    fn object_list(&self, x: &mut X, layout: u32, objs: &LayoutObjects, ids: &[u32]) {
        if x.depth > MAX_DEPTH {
            return;
        }
        x.el("ObjectList", at!["membercount" => ids.len()], |x| {
            for o in ids.iter().filter_map(|id| objs.get(*id)) {
                self.object(x, layout, objs, o);
            }
        });
    }

    /// The rows of portal `p` (see the module notes).
    fn portal_rows(objs: &LayoutObjects, p: &Object) -> Vec<u32> {
        let Some(first) = p.portal.as_ref().and_then(|q| q.first_object) else {
            return vec![];
        };
        let next = objs
            .objects
            .iter()
            .filter_map(|o| o.portal.as_ref()?.first_object)
            .filter(|&f| f > first)
            .min()
            .unwrap_or(u32::MAX);
        objs.objects
            .iter()
            .filter(|o| o.in_portal() && o.id >= first && o.id < next)
            .map(|o| o.id)
            .collect()
    }

    fn object(&self, x: &mut X, layout: u32, objs: &LayoutObjects, o: &Object) {
        x.hashed("LayoutObject", |x| {
            x.el(
                "LayoutObject",
                at![
                    "id" => o.id,
                    "type" => object_type(o),
                    "name" => o.name.as_deref().unwrap_or_default(),
                    "kind" => o.kind,
                ],
                |x| self.object_content(x, layout, objs, o),
            );
        });
    }

    /// The children of a `LayoutObject` (IO-07) or clipboard `Object`.
    fn object_content(&self, x: &mut X, layout: u32, objs: &LayoutObjects, o: &Object) {
        if self.clipboard && o.kind == layouts::OBJ_POPOVER {
            return self.popover(x, layout, objs, o);
        }
        let path = [
            vec![layouts::LAYOUTS],
            vec![0x05],
            key_number(layout).unwrap_or_default(),
            vec![0x05],
            key_number(o.id).unwrap_or_default(),
        ];
        let (uid, _) = self.node(&path);
        x.text("UUID", &[], &uuid_text(uid.as_deref()));
        bounds(x, o);
        if self.clipboard {
            self.accessibility(x, o);
        }
        x.text("Options", &[], &o.flags.to_string());
        self.object_kind(x, layout, objs, o);
        let css = crate::themes::object_style(o)
            .filter(|s| s.has_local())
            .map(|s| local_css(&s, &self.fonts));
        if let Some(css) = css {
            x.cdata(
                "LocalCSS",
                at!["type" => "ObjectCustomStyle", "name" => "", "displayName" => ""],
                &css,
            );
        }
        if !self.clipboard {
            self.exported_accessibility(x, o);
        }
    }

    /// APP-13 v1.4 §2.6.2: the export's `Accessibility`, only with a value;
    /// `Label` is the id stored, a deleted text's too. 🔸 The order of a
    /// label with a title or a help.
    fn exported_accessibility(&self, x: &mut X, o: &Object) {
        let label = o.label_key().filter(|k| *k != 0);
        let calcs = [("Title", &o.acc_title), ("Description", &o.acc_help)];
        if label.is_none() && calcs.iter().all(|c| c.1.is_none()) {
            return;
        }
        x.el("Accessibility", &[], |x| {
            for (name, c) in calcs {
                if let Some(c) = c {
                    x.el(name, &[], |x| x.cdata("Text", &[], &self.calc(&c.source)));
                }
            }
            if let Some(k) = label {
                x.text("Label", &[], &k.to_string());
            }
        });
    }

    /// APP-09 v1.4 §2.9, clipboard only: a popover's children: `Bounds`
    /// (layout coordinates), `Styles`, `TitleCalc`, then `PopoverObj`, its
    /// attributes 18.1, 18.3 (v1.3 §2.7) and its button's key, around its
    /// objects (bounds relative to it).
    fn popover(&self, x: &mut X, layout: u32, objs: &LayoutObjects, o: &Object) {
        bounds(x, o);
        self.accessibility(x, o);
        self.styles(x, o);
        if let Some(c) = &o.label {
            x.el("TitleCalc", &[], |x| {
                x.cdata("Calculation", &[], &self.calc(&c.source))
            });
        }
        let n = |k| o.record.block(18).and_then(|b| b.int(k)).unwrap_or(0);
        let button = objs.button_of(o.id).map_or(n(4), u64::from);
        x.el(
            "PopoverObj",
            at!["flags" => n(1), "position" => n(3), "key" => button],
            |x| self.clip_children(x, layout, objs, o),
        );
    }

    /// The objects of container `o`, one clipboard `Object` each.
    fn clip_children(&self, x: &mut X, layout: u32, objs: &LayoutObjects, o: &Object) {
        for c in o.children.iter().filter_map(|id| objs.get(*id)) {
            clip_object(self, x, layout, objs, c);
        }
    }

    /// A clipboard object's `Styles`: `LocalCSS` when it has overrides.
    fn styles(&self, x: &mut X, o: &Object) {
        let css = crate::themes::object_style(o)
            .filter(|s| s.has_local())
            .map(|s| local_css(&s, &self.fonts));
        x.el("Styles", &[], |x| {
            if let Some(css) = &css {
                x.cdata(
                    "LocalCSS",
                    at!["type" => "ObjectCustomStyle", "name" => "", "displayName" => ""],
                    css,
                );
            }
            x.cdata("FullCSS", &[], "");
            x.text("ThemeName", &[], "");
        });
    }

    /// APP-13 v1.3 §2.6: `AccTitle` and `AccHelp`, right after `Bounds`,
    /// each only with a value.
    fn accessibility(&self, x: &mut X, o: &Object) {
        for (name, c) in [("AccTitle", &o.acc_title), ("AccHelp", &o.acc_help)] {
            if let Some(c) = c {
                x.el(name, &[], |x| {
                    x.cdata("Calculation", &[], &self.calc(&c.source))
                });
            }
        }
    }

    /// LAY-02 v1.15 §2.11.1, clipboard only: a field object's children,
    /// `Bounds`, `FieldObj`, then `CanEntryCalc` with *Défini par calcul*
    /// (v1.19). `FieldObj` has its seven attributes; `Name`,
    /// `ExtendedAttributes`, `Styles`, `PlaceholderText` when there is one,
    /// `DDRInfo` › `Field`); v1.17 §2.11.2: with a value list, `ValueList`
    /// (its name) after `ExtendedAttributes` and `ValueList name id` in
    /// `DDRInfo`. Not given by the spec, so written empty or 0:
    /// `ExtendedAttributes`, `FullCSS`, `ThemeName`, `pictFormat`. LAY-04
    /// v1.2 §2.6: a field with overrides has its `LocalCSS` first in
    /// `Styles` (v1.15's list was seen without overrides).
    fn field_object(&self, x: &mut X, o: &Object) {
        let Some(f) = &o.field else { return };
        bounds(x, o);
        self.accessibility(x, o);
        let flags = f.flags.unwrap_or(layouts::FO_DEFAULT);
        let (occ, id) = (f.field.occurrence, f.field.field);
        let (name, _) = self.field(occ, id);
        let (table, _) = self.occ(occ);
        let vl = f.value_list.map(|v| {
            (
                v,
                self.vls.get(&v).map(|l| l.name.clone()).unwrap_or_default(),
            )
        });
        let max = self
            .occ_def(occ)
            .filter(|d| d.source == 0)
            .and_then(|d| {
                self.fields
                    .get(&d.table)?
                    .fields
                    .get(&id)?
                    .definition
                    .as_ref()
            })
            .map_or(1, |d| d.repetitions());
        x.el(
            "FieldObj",
            at![
                "numOfReps" => layouts::shown_repetitions(f.repetitions.unwrap_or(1)).0,
                "flags" => flags,
                "inputMode" => f.input_method.unwrap_or(0),
                "keyboardType" => f.keyboard.unwrap_or(1),
                "displayType" => f.display.unwrap_or(0),
                "quickFind" => u8::from(flags & layouts::FO_NO_QUICK_FIND == 0),
                "pictFormat" => 0,
            ],
            |x| {
                x.text("Name", &[], &format!("{table}::{name}"));
                x.empty("ExtendedAttributes", &[]);
                if let Some((_, n)) = &vl {
                    x.text("ValueList", &[], n);
                }
                self.styles(x, o);
                if let Some(c) = &o.placeholder {
                    let find = flags & layouts::FO_PLACEHOLDER_NO_FIND == 0;
                    x.el(
                        "PlaceholderText",
                        at!["findMode" => if find { "True" } else { "False" }],
                        |x| x.cdata("Calculation", &[], &self.calc(&c.source)),
                    );
                }
                x.el("DDRInfo", &[], |x| {
                    x.empty(
                        "Field",
                        at![
                            "name" => name,
                            "id" => id,
                            "repetition" => f.repetition,
                            "maxRepetition" => max,
                            "table" => table,
                        ],
                    );
                    if let Some((v, n)) = &vl {
                        x.empty("ValueList", at!["name" => n, "id" => v]);
                    }
                });
            },
        );
        // v1.19 §2.11.1: *Défini par calcul*'s calculation, a child of
        // `Object` after `FieldObj`.
        if let Some(c) = &o.entry_calc {
            x.el("CanEntryCalc", &[], |x| {
                x.cdata("Calculation", &[], &self.calc(&c.source))
            });
        }
    }

    /// LAY-04 v1.7 §2.12, clipboard only: in `TextObj`, the object's own
    /// `CharacterStyle`, then the text's runs, one `Style` each, and its
    /// paragraphs as one run that sets nothing.
    // ponytail: the paragraph runs are not written (their XML 🔸).
    fn text_styles(&self, x: &mut X, o: &Object) {
        use crate::styled::{CharStyle, face, mask};
        let text = o.text.as_deref().unwrap_or_default();
        let local = crate::themes::object_style(o).unwrap_or_default().local;
        let int = |n| match local.get(&n) {
            Some(layouts::Prop::Int(v)) => *v,
            _ => 0,
        };
        let own = CSS_TEXT.iter().filter(|c| int(c.0) == c.1);
        let mut own = own.fold(0, |f, c| f | c.4);
        // Strike-through's CSS value is not known (🔸), its bit is.
        if int(layouts::PROP_STRIKE) != 0 {
            own |= face::STRIKE;
        }
        if matches!(local.get(&PROP_HIGHLIGHT), Some(layouts::Prop::Color(c)) if c[3] > 0.0) {
            own |= face::HIGHLIGHT;
        }
        let size = local.get(&PROP_SIZE).and_then(length_of).map(|l| l.0);
        let color = match local.get(&layouts::PROP_TEXT_COLOR) {
            Some(layouts::Prop::Color(c)) => c.map(|v| (v * 255.0).round() as u8),
            _ => [0, 0, 0, 255],
        };
        // Without a size or colour of its own: the placeholders seen.
        let size = size.map_or(12, |s| s.round().clamp(1.0, 500.0) as u16);
        let font = u16::try_from(int(crate::themes::PROP_FONT)).unwrap_or(0);
        let own = CharStyle::new(0, font, own, size, color);
        let write = |x: &mut X, c: &CharStyle| {
            x.el("CharacterStyle", at!["mask" => c.mask()], |x| {
                if let Some(f) = self.fonts.get(&c.font()).filter(|_| c.font() != 0) {
                    x.text("font-family", &[], f.face.as_ref().unwrap_or(&f.name));
                }
                x.text("Font-size", &[], &c.size().to_string());
                x.text("Face", &[], &c.face().to_string());
                let [r, g, b, _] = c.rgba();
                x.text("Color", &[], &format!("#{r:02X}{g:02X}{b:02X}"));
            });
        };
        x.el("ExtendedAttributes", &[], |x| write(x, &own));
        x.el("CharacterStyleVector", &[], |x| {
            let runs = o.styled.as_ref().map(|s| s.to_styled().chars);
            let mut runs = runs.unwrap_or_default();
            if runs.first().is_none_or(|r| r.0 > 0) {
                runs.insert(0, (0, own));
            }
            let chars: Vec<char> = text.chars().collect();
            for (i, (from, c)) in runs.iter().enumerate() {
                let to = runs.get(i + 1).map_or(chars.len(), |r| r.0 as usize);
                let to = to.min(chars.len());
                let t: String = chars[(*from as usize).min(to)..to].iter().collect();
                x.el("Style", &[], |x| {
                    x.cdata("Data", &[], &self.shown(o, &t));
                    // A run alone that sets nothing, but a font, has the
                    // object's face.
                    let mut one = own;
                    if c.has(mask::FONT) {
                        one.set_mask(mask::FONT);
                        one.set_font(c.font());
                    }
                    let alone = runs.len() == 1 && c.mask() & !mask::FONT == 0;
                    write(x, if alone { &one } else { c });
                });
            }
        });
        x.el("ParagraphStyleVector", &[], |x| {
            x.el("Style", &[], |x| {
                x.cdata("Data", &[], &self.shown_text(o));
                x.empty("ParagraphStyle", at!["mask" => 0]);
            });
        });
    }

    /// A text object's text as written to XML ([`Self::shown`]).
    fn shown_text(&self, o: &Object) -> String {
        self.shown(o, o.text.as_deref().unwrap_or_default())
    }

    /// `stored`, a part of text object `o`'s text, as written to XML: with
    /// bit 08 of 7.1, its placeholders by name (LAY-09 v1.5 §2.5, ADD-01
    /// v1.1 §2.4.1).
    fn shown(&self, o: &Object, stored: &str) -> String {
        if layouts::text_flags(o).unwrap_or(0) & layouts::TEXT_PLACEHOLDERS == 0 {
            return stored.to_string();
        }
        crate::merge::to_display_with(stored, |r| {
            let f = self.field(r.occurrence, r.field).0;
            (!f.is_empty()).then(|| (self.occ(r.occurrence).0, f))
        })
    }

    fn object_kind(&self, x: &mut X, layout: u32, objs: &LayoutObjects, o: &Object) {
        if o.kind == layouts::OBJ_TEXT {
            // LAY-09 v1.5 §2.5 (P05): 7.1 as `<TextObj flags>`; with bit
            // 08 the placeholders are written as shown (symbols under
            // their names, merge fields by name).
            let flags = layouts::text_flags(o).unwrap_or(0);
            let text = self.shown_text(o);
            // ADD-01 v1.1 §2.4.1 (T01): in the IO-07 grammar (template.xml)
            // `<Text><Options>` is 7.1 in decimal and there is no
            // `<TextObj>`, which is the clipboard's.
            let options = if self.clipboard { 0 } else { flags };
            x.el("Text", &[], |x| {
                x.text("Options", &[], &options.to_string());
                x.el("StyledText", &[], |x| x.cdata("Data", &[], &text));
            });
            if self.clipboard {
                x.el("TextObj", at!["flags" => flags], |x| self.text_styles(x, o));
            }
        }
        if self.clipboard {
            // APP-09 v1.4 §2.9: a popover button's label is in `TextObj`
            // (🔸 its children, written as a text object's `Text`; a bar's
            // segment likewise).
            let segment = || {
                let bar = objs.parent(o.id).and_then(|p| objs.get(p));
                o.kind == layouts::OBJ_BUTTON
                    && bar.is_some_and(|p| p.kind == layouts::OBJ_BUTTON_BAR)
            };
            if let Some(t) = &o.text
                && (o.kind == layouts::OBJ_POPOVER_BUTTON || segment())
            {
                x.el("TextObj", at!["flags" => 0], |x| {
                    x.el("StyledText", &[], |x| x.cdata("Data", &[], t));
                });
            }
            // §2.9: then its popover, in `PopoverButtonObj` (17.1, 17.5
            // and 17.6; 🔸 the numbers as LAY-02 §2.8 lists them).
            if let Some(p) = objs.popover_of(o.id).and_then(|p| objs.get(p)) {
                let f = o.record.block(17);
                let n = |k, or| f.as_ref().and_then(|b| b.int(k)).unwrap_or(or);
                x.el(
                    "PopoverButtonObj",
                    at![
                        "buttonFlags" => n(1, 0),
                        "key" => p.id,
                        "iconSize" => n(5, 16),
                        "displayType" => n(6, 0),
                    ],
                    |x| clip_object(self, x, layout, objs, p),
                );
            }
            // LAY-10 §2.4: a button's icon, with its streams of the library.
            if let Some(i) = o.button_icon() {
                let flags = o.record.block(16).and_then(|b| b.int(1)).unwrap_or(0);
                let a =
                    at!["buttonFlags" => flags, "iconSize" => i.size, "displayType" => i.display];
                x.el("ButtonObj", a, |x| {
                    let all = i.icon.map(|n| crate::icons::streams_of(&self.m, n));
                    for (kind, bytes) in all.unwrap_or_default() {
                        x.el("Stream", at!["size" => bytes.len()], |x| {
                            x.text("Type", &[], &String::from_utf8_lossy(&kind));
                            let hex: String = bytes.iter().map(|b| format!("{b:02X}")).collect();
                            x.text("HexData", &[], &hex);
                        });
                    }
                });
            }
            // §2.8: a button bar's orientation, 21.1 (🔸 the segments
            // inside it, as a popover's objects are in `PopoverObj`).
            if o.kind == layouts::OBJ_BUTTON_BAR {
                let flags = o.record.block(21).and_then(|b| b.int(1));
                let flags = at!["flags" => flags.unwrap_or(0)];
                x.el("ButtonBarObj", flags, |x| {
                    self.clip_children(x, layout, objs, o)
                });
                return;
            }
        }
        if let Some(f) = &o.field {
            x.el("Field", &[], |x| {
                self.field_ref(x, f.field.occurrence, f.field.field, Some(f.repetition));
                x.text("Options", &[], &f.flags.unwrap_or(0).to_string());
                x.empty(
                    "Display",
                    at![
                        "Style" => f.display.unwrap_or(0),
                        "show" => layouts::shown_repetitions(f.repetitions.unwrap_or(1)).0,
                    ],
                );
                x.empty("Usage", at!["inputMode" => "", "type" => ""]);
                if let Some(v) = f.value_list {
                    let l = self.vls.get(&v);
                    x.empty(
                        "ValueListReference",
                        at![
                            "id" => v,
                            "name" => l.map(|l| l.name.as_str()).unwrap_or_default(),
                            "UUID" => uuid_text(l.and_then(|l| l.uid.as_deref())),
                        ],
                    );
                }
            });
        }
        if o.kind == layouts::OBJ_BUTTON && (o.step.is_some() || o.step_calc.is_some()) {
            x.el("Button", &[], |x| {
                x.el("action", &[], |x| {
                    if let Some(s) = o
                        .step
                        .as_ref()
                        .filter(|s| s.code == scripts::PERFORM_SCRIPT)
                        && let Some(ObjRef::Object(id)) = s.reference
                    {
                        let (name, uuid) = self.script(id);
                        x.empty(
                            "ScriptReference",
                            at!["id" => id, "name" => name, "UUID" => uuid],
                        );
                    }
                    if let Some(c) = &o.step_calc {
                        self.calculation(x, &c.source);
                    }
                });
            });
        }
        let first = self.opened.borrow_mut().insert(o.id);
        if let Some(p) = &o.portal {
            x.el("Portal", &[], |x| {
                self.tor(x, p.occurrence);
                x.text(
                    "Options",
                    at![
                        "index" => p.first_row.unwrap_or(1),
                        "show" => p.rows.unwrap_or(0.0),
                    ],
                    &p.flags.to_string(),
                );
                if let Some(sort) = &o.sort {
                    x.el(
                        "SortSpecification",
                        at!["blanksLast" => tf(false), "maintain" => tf(true), "value" => tf(true)],
                        |x| {
                            x.el("SortList", at!["membercount" => sort.len()], |x| {
                                for s in sort {
                                    x.el("Sort", at!["type" => sort_name(s.direction)], |x| {
                                        x.el("PrimaryField", &[], |x| {
                                            self.field_ref(x, s.occ, s.field, None)
                                        });
                                    });
                                }
                            });
                        },
                    );
                }
                if let Some(c) = &o.filter {
                    self.calculation(x, &c.source);
                }
                if first {
                    let rows = Self::portal_rows(objs, o);
                    self.object_list(x, layout, objs, &rows);
                }
            });
        }
        if first && !o.children.is_empty() {
            self.object_list(x, layout, objs, &o.children);
        }
    }

    fn privilege_sets(&self, x: &mut X) {
        x.empty("PrivilegeSetsCatalog", at!["membercount" => 0]);
    }

    fn extended_privileges(&self, x: &mut X) {
        x.empty("ExtendedPrivilegesCatalog", at!["membercount" => 0]);
    }

    fn accounts(&self, x: &mut X) {
        x.empty("AccountsCatalog", at!["membercount" => 0]);
    }

    fn steps_for_scripts(&self, x: &mut X) {
        let ids = self.script_ids();
        x.el("StepsForScripts", at!["membercount" => ids.len()], |x| {
            for s in ids.iter().filter_map(|id| self.scripts.get(id)) {
                x.el("Script", &[], |x| {
                    x.empty(
                        "ScriptReference",
                        at!["id" => s.id, "name" => s.name, "UUID" => uuid_text(s.uid.as_deref())],
                    );
                    x.el("ObjectList", at!["membercount" => s.steps.len()], |x| {
                        for (i, st) in s.steps.iter().enumerate() {
                            self.step(x, &s.name, i, st);
                        }
                    });
                });
            }
        });
    }

    fn step(&self, x: &mut X, script: &str, index: usize, s: &Step) {
        let name =
            step_name(s.code).map_or_else(|| format!("<unknown> [{}]", s.code), str::to_string);
        let (params, complete) = self.params(s);
        if !complete {
            let line = format!("{script}, {}: {name}", index + 1);
            self.incomplete.borrow_mut().push(line);
        }
        x.hashed("Step", |x| {
            x.el(
                "Step",
                at![
                    "index" => index,
                    "id" => s.code,
                    "name" => name,
                    "enable" => tf(s.enabled),
                ],
                |x| {
                    x.text("UUID", &[], &uuid_text(s.uid.as_deref()));
                    x.empty("OwnerID", &[]);
                    x.text("Options", &[], &options_of(s).to_string());
                    if !params.is_empty() {
                        x.el("ParameterValues", at!["membercount" => params.len()], |x| {
                            for p in params {
                                self.param(x, s, p);
                            }
                        });
                    }
                },
            );
        });
    }

    /// The parameters of a step (XML-D1 R21, R23), and whether they hold
    /// all it stores: `false` for a step, or a content, without a form
    /// here (R30).
    fn params<'s>(&self, s: &'s Step) -> (Vec<Param<'s>>, bool) {
        use crate::textio::{Transfer, transfer_of};
        use Param::{Bool, Calc as C, Field, List, Target};
        let mut complete = true;
        let dialog = Bool("With dialog", 0x80);
        let select = Bool("Select", 0x1000);
        let collapsed = Bool("Collapsed", 0x0200_0000);
        let folders = Bool("Create folders", 0x200);
        let pause = Bool("Pause", 0x0100_0000);
        let find = Param::Find(s.requests.as_deref().unwrap_or_default());
        let mut out = match s.code {
            1 => vec![Param::PerformScript, Param::ScriptParameter],
            6 => vec![Param::Layout, Param::Animation],
            9 | 10 | 51 | 104 => vec![dialog],
            11 | 12 | 18 | 46 | 47 | 49 => vec![select, Field],
            13 | 14 | 60 => vec![select, Target],
            16 => vec![Param::Records],
            17 => vec![Bool("Select/perform", 0x1000), Field],
            22 => vec![pause, find],
            26 | 65 => vec![dialog, C("Calculation", 0, 1)],
            28 | 127 => vec![find],
            30 => vec![List(&[
                "View as Form",
                "View as List",
                "View as Table",
                "Cycle",
            ])],
            31 => vec![List(&[
                "Resize to Fit",
                "Maximize",
                "Minimize",
                "Restore",
                "Hide",
            ])],
            33 => vec![Bool("Open hidden", 0x100), Param::File("<unknown>")],
            34 => vec![Param::File("Current File")],
            35 => {
                // R30: the form of the source is not known.
                complete = false;
                match transfer_of(s) {
                    Some(Transfer::Import(o)) => vec![dialog, Param::Import(o)],
                    _ => vec![dialog],
                }
            }
            36 => match transfer_of(s) {
                Some(Transfer::Export(o)) => {
                    let ft = (s.raw.get(&0x86).and_then(|v| v.get(..4)))
                        .map(|c| String::from_utf8_lossy(c).into_owned())
                        .unwrap_or_default();
                    vec![
                        dialog,
                        folders,
                        Param::Paths(Some(ft.clone())),
                        Param::DataSource(ft, o.format),
                        Param::Export(o),
                    ]
                }
                _ => {
                    complete = false;
                    vec![dialog, folders]
                }
            },
            39 => vec![dialog, Param::Restore, Param::Sort],
            40 => vec![dialog, Field],
            41 | 55 => vec![pause],
            48 => vec![select, Bool("No style", 0x200), Field],
            61 => vec![select, Target, Param::Text("Text")],
            62 => vec![Param::Pause],
            68 | 125 => vec![collapsed, C("Calculation", 0, 7)],
            69 => vec![Bool("Collapsed", 0x0200_0000), collapsed],
            // SCR-10: `0100` = *Always*; 🔸 the other refresh options.
            71 if s.flags & 0x0100 != 0 => vec![collapsed, Param::Item("Always", 1)],
            71 => {
                complete = false;
                vec![collapsed]
            }
            72 => vec![C("Calculation", 0, 7)],
            74 => vec![Param::Related],
            75 => vec![
                Bool("Skip data entry validation", 0x100),
                dialog,
                Bool("Force Commit", 0x200),
            ],
            76 | 116 => vec![Field, C("Calculation", 0, 1)],
            77 => vec![select, Target, C("Calculation", 0, 1)],
            80 => vec![
                Bool("Flush cached join results", 0x100),
                Bool("Flush cached external data", 0x200),
            ],
            81 => vec![List(&[
                "Home",
                "End",
                "Page Up",
                "Page Down",
                "To Selection",
            ])],
            85 | 86 | 94 | 115 | 168 | 223 => vec![Bool("", 0x0002_0000)],
            87 => vec![
                C("Title", 0, 1),
                C("Message", 1, 1),
                C("height", 8, 1),
                C("width", 9, 1),
                C("top", 11, 1),
                C("left", 12, 1),
                Param::Button(0),
                Param::Button(1),
                Param::Button(2),
                Param::Input(0),
                Param::Input(1),
                Param::Input(2),
            ],
            89 => vec![Param::Text("Comment")],
            92 => vec![List(SHOW_HIDE)],
            97 => vec![
                Bool("Lock", 0x0008_0000),
                List(&[
                    "25%",
                    "50%",
                    "75%",
                    "100%",
                    "150%",
                    "200%",
                    "300%",
                    "400%",
                    "Zoom In",
                    "Zoom Out",
                    "Custom...",
                ]),
            ],
            99 => vec![select, Param::Records],
            103 | 150 | 208 => vec![C("Calculation", 0, 1)],
            111 => vec![Bool("In external browser", 0x100), dialog, Param::Url],
            119 | 121 | 123 | 124 => vec![Param::Window],
            120 => vec![List(&[
                "Tile Horizontally",
                "Tile Vertically",
                "Cascade Window",
                "Bring All To Front",
            ])],
            122 => vec![Param::NewWindow],
            126 => vec![find, Bool("Find without indexes", 0x100)],
            141 => vec![Param::Variable],
            142 => vec![Param::MenuSet],
            143 => vec![
                Param::Restore,
                dialog,
                Param::Paths(None),
                Param::Excel,
                folders,
            ],
            145 | 167 | 180 => vec![Param::Object],
            147 => vec![
                Bool("Specify target field", 0x0800_0000),
                C("Calculation", 1, 1),
                C("Calculation", 0, 1),
            ],
            148 => vec![Param::Script, C("Calculation", 1, 2)],
            157 => vec![Field],
            160 => vec![
                Bool("Verify SSL Certificates", 0x1000_0000),
                select,
                dialog,
                Target,
                Param::Url,
                C("Calculation", 1, 1),
            ],
            164 => vec![
                Param::PerformScript,
                Param::ScriptParameter,
                Bool("Wait for completion", 0x100),
            ],
            166 => vec![List(SHOW_HIDE), Bool("Lock", 0x0008_0000)],
            195 => vec![C("id", 0, 2), C("position", 1, 2)],
            196 => vec![C("id", 0, 2)],
            200 => vec![Bool("enabled", 0x100), C("CustomDebugInfo", 0, 1)],
            205 => vec![
                collapsed,
                Bool("Skip auto-enter options", 0x1000),
                Bool("Skip data entry validation", 0x100),
                Bool("Override ESS locking conflicts", 0x200),
            ],
            207 => vec![
                Bool("Condition", 0x100),
                C("Condition", 0, 7),
                Bool("Error Code", 0x200),
                C("ErrorCode", 1, 2),
                C("ErrorMessage", 2, 1),
            ],
            code => {
                complete = NO_PARAMETERS.contains(&code)
                    || step_name(code).is_none()
                    || *s
                        == Step {
                            number: s.number,
                            code,
                            enabled: s.enabled,
                            breakpoint: s.breakpoint,
                            leftovers: s.leftovers,
                            uid: s.uid.clone(),
                            ..Step::default()
                        };
                vec![]
            }
        };
        // R21: how many steps a collapsed one stands for is not known here.
        let o = options_of(s);
        if o & 0x0080_0000 != 0 || s.code == scripts::COMMENT && o & 0x0200_0000 != 0 {
            complete = false;
        }
        out.retain(|p| {
            // R21: a parameter with nothing to say is left out; R30: one
            // that cannot be written too, its step listed.
            let (written, lost) = match p {
                // Another file's script or layout: its name is not in this one.
                Param::PerformScript | Param::Script
                    if s.reference.is_some() && s.source.is_some_and(|f| f != 0) =>
                {
                    (false, true)
                }
                Param::Related if s.flags & scripts::EXTERNAL_LAYOUTS != 0 => (false, true),
                Param::Script => (matches!(s.reference, Some(ObjRef::Object(_))), false),
                C(_, n, _) => (part_calc(s, *n).is_some(), false),
                Param::Url => (part_calc(s, 0).is_some(), false),
                Field | Target => match s.reference {
                    Some(ObjRef::Field(_)) => (true, false),
                    Some(ObjRef::Variable) if matches!(p, Target) => (true, false),
                    r => (false, r.is_some()),
                },
                Param::Find(r) => (!r.is_empty(), false),
                Param::Sort => {
                    let keys = s.sort.as_deref().unwrap_or_default();
                    let on = s.flags & scripts::RESTORE != 0;
                    (on && !keys.is_empty(), false)
                }
                Param::Input(n) => {
                    let d = scripts::custom_dialog_of(s);
                    (d.inputs[usize::from(*n)].is_some(), false)
                }
                List(names) => {
                    let known = (1..=names.len()).contains(&usize::from(s.param));
                    (known, !known && s.param != 0)
                }
                Param::MenuSet => {
                    let known = matches!(s.reference, Some(ObjRef::Object(id)) if self.sets.contains_key(&id));
                    (known, !known)
                }
                _ => (true, false),
            };
            complete &= !lost;
            written
        });
        (out, complete)
    }

    fn calc_param(&self, x: &mut X, position: u16, datatype: u8, c: Option<&Calc>) {
        if let Some(c) = c {
            let a = at!["datatype" => datatype, "position" => position];
            x.el("Calculation", a, |x| self.calculation(x, &c.source));
        }
    }

    /// The element `tag` holding calculation `n` of `s`: it stays, empty,
    /// without one (XML-D1 R22).
    fn calc_in(&self, x: &mut X, tag: &str, s: &Step, n: u16) {
        x.el(tag, &[], |x| self.calc_param(x, n, 1, part_calc(s, n)));
    }

    /// The field or variable `r` of a step with its repetition: the formula
    /// of part `at`, which names the variable too, else `rep` (R22, R24).
    fn target(&self, x: &mut X, s: &Step, r: Option<ObjRef>, at: u16, rep: u16) {
        let repetition = |x: &mut X, rep: u16| {
            x.el("repetition", &[], |x| {
                if let c @ Some(_) = part_calc(s, at) {
                    return self.calc_param(x, at, 1, c);
                }
                x.el("Calculation", at!["datatype" => 1, "position" => at], |x| {
                    x.el("Calculation", &[], |x| {
                        x.cdata("Text", &[], &rep.to_string())
                    })
                });
            })
        };
        match r {
            Some(ObjRef::Field(f)) => {
                let (name, uuid) = self.field(f.occurrence, f.field);
                let a = at!["id" => f.field, "name" => name, "UUID" => uuid];
                x.el("FieldReference", a, |x| {
                    repetition(x, rep);
                    self.tor(x, f.occurrence);
                });
            }
            Some(ObjRef::Variable) => {
                let name = s.parts.get(&at).and_then(|p| p.name.as_deref());
                let a = at!["value" => name.unwrap_or_default()];
                x.el("Variable", a, |x| repetition(x, rep.max(1)));
            }
            _ => {}
        }
    }

    fn script_ref(&self, x: &mut X, id: u32, f: impl FnOnce(&mut X)) {
        let (name, uuid) = self.script(id);
        let a = at!["id" => id, "name" => name, "UUID" => uuid];
        x.el("ScriptReference", a, f);
    }

    /// `LayoutReferenceContainer` (R22).
    fn layout_container(&self, x: &mut X, s: &Step) {
        let go = s.code == scripts::GO_TO_LAYOUT;
        // BaseCraft kept Go to Layout's calculation in part 0 before
        // 2026-12, and a new step's original layout as 0.
        let calc = part_calc(s, 5).or_else(|| part_calc(s, 0).filter(|_| go));
        let value = match s.param {
            0 if go && s.flags & 0xA != 0xA => 1,
            v => v,
        };
        x.el(
            "LayoutReferenceContainer",
            at!["value" => value],
            |x| match (value, s.reference) {
                (1, _) => x.text("Label", &[], "original layout"),
                (3 | 4, _) => self.calc_param(x, 5, 1, calc),
                (5, Some(ObjRef::Object(id))) => {
                    let (name, uuid) = self.layout_named(id);
                    let a = at!["id" => id, "name" => name, "UUID" => uuid];
                    x.empty("LayoutReference", a);
                }
                _ => {}
            },
        );
    }

    fn animation(&self, x: &mut X, s: &Step) {
        let v = s
            .raw
            .get(&0x86)
            .map_or(0, |v| v.iter().fold(0u32, |n, b| n << 8 | u32::from(*b)));
        let name = match v {
            0 => "None",
            1 => "Slide in from Left",
            2 => "Slide in from Right",
            4 => "Slide in from Bottom",
            5 => "Slide out to Left",
            6 => "Slide out to Right",
            8 => "Slide out to Bottom",
            13 => "Flip from Left",
            14 => "Flip from Right",
            17 => "Zoom In",
            18 => "Zoom Out",
            19 => "Cross Dissolve",
            _ => "",
        };
        x.empty("Animation", at!["name" => name, "value" => v]);
    }

    fn bounds(&self, x: &mut X, s: &Step) {
        x.el("Bounds", &[], |x| {
            for (n, tag) in (1..).zip(["height", "width", "top", "left"]) {
                self.calc_in(x, tag, s, n);
            }
        });
    }

    /// The `WindowReference` of a step that opens a window (R22).
    fn new_window(&self, x: &mut X, s: &Step) {
        use crate::windows::bits;
        let stored = s.parts.get(&0).and_then(|p| p.k03.as_deref());
        let v = stored.and_then(|b| <[u8; 4]>::try_from(b).ok());
        let v = v.map_or(crate::windows::UNSET, u32::from_be_bytes);
        let style = [
            (bits::DOCUMENT, "Document"),
            (bits::FLOATING, "Floating Document"),
            (bits::DIALOG, "Dialog"),
            (bits::CARD, "Card"),
        ];
        let style = style.iter().find(|(bit, _)| v & bit != 0);
        let style = style.map_or("Document", |(_, name)| name);
        x.el("WindowReference", &[], |x| {
            x.empty("Style", at!["name" => style, "value" => v]);
            self.calc_in(x, "Name", s, 0);
            self.layout_container(x, s);
            self.bounds(x, s);
            x.el("Options", at!["value" => v], |x| {
                for (tag, bit) in [
                    ("Close", bits::CLOSE),
                    ("Minimize", bits::MINIMIZE),
                    ("Maximize", bits::MAXIMIZE),
                    ("Resize", bits::RESIZE),
                    ("MenuBar", bits::MENU_BAR),
                    ("Toolbar", bits::TOOLBARS),
                    ("DimParentWindow", bits::DIM),
                ] {
                    x.text(tag, &[], tf(v & bit != 0));
                }
            });
        });
    }

    fn param(&self, x: &mut X, s: &Step, p: Param<'_>) {
        let object = match s.reference {
            Some(ObjRef::Object(id)) => id,
            _ => 0,
        };
        match p {
            Param::Field => x.el("Parameter", at!["type" => "FieldReference"], |x| {
                self.target(x, s, s.reference, 10, s.repetition)
            }),
            Param::Target => x.el("Parameter", at!["type" => "Target"], |x| {
                self.target(x, s, s.reference, scripts::TARGET_PART, s.repetition)
            }),
            Param::Script => x.el("Parameter", at!["type" => "ScriptReference"], |x| {
                self.script_ref(x, object, |x| self.calc_in(x, "repetition", s, 0))
            }),
            Param::PerformScript => x.el("Parameter", at!["type" => "List"], |x| {
                if let name @ Some(_) = part_calc(s, 2) {
                    x.el("List", at!["name" => "By name", "value" => 2], |x| {
                        self.calc_param(x, 2, 1, name)
                    });
                } else {
                    x.el("List", at!["name" => "From list", "value" => 1], |x| {
                        if object != 0 {
                            self.script_ref(x, object, |_| {});
                        }
                    });
                }
            }),
            Param::ScriptParameter => x.el("Parameter", at!["type" => "Parameter"], |x| {
                self.calc_in(x, "Parameter", s, 0)
            }),
            Param::Layout => x.el(
                "Parameter",
                at!["type" => "LayoutReferenceContainer"],
                |x| self.layout_container(x, s),
            ),
            Param::Animation => x.el("Parameter", at!["type" => "Animation"], |x| {
                self.animation(x, s)
            }),
            Param::Records => {
                let portal = s.code == scripts::GO_TO_PORTAL_ROW;
                let kind = if portal { "Portal" } else { "Records" };
                x.el("Parameter", at!["type" => kind], |x| {
                    let (name, v) = match s.param {
                        1 => ("First", 1),
                        2 => ("Last", 2),
                        3 => ("Previous", 3),
                        5 => ("By Calculation…", 5),
                        _ => ("Next", 4),
                    };
                    let on = |bit: u16| s.flags & bit != 0;
                    let option = |x: &mut X, label: &str, position: u16, on: bool| {
                        x.empty(
                            "Boolean",
                            at!["type" => label, "position" => position, "value" => tf(on)],
                        )
                    };
                    x.el("List", at!["name" => name, "value" => v], |x| match v {
                        5 => {
                            option(x, "With dialog", 159, !on(scripts::NO_DIALOG));
                            self.calc_param(x, 0, 1, part_calc(s, 0));
                        }
                        3 | 4 => {
                            option(x, "Exit after last", 187, on(scripts::EXIT_AFTER_LAST));
                        }
                        _ => {}
                    });
                });
            }
            Param::Related => x.el("Parameter", at!["type" => "Related"], |x| {
                let r = scripts::related_of(s);
                if r.table != 0 {
                    self.tor(x, r.table);
                }
                self.layout_container(x, s);
                if r.new_window {
                    self.new_window(x, s);
                } else {
                    self.animation(x, s);
                }
                let mut a: Vec<(&str, String)> = vec![];
                if r.show_only {
                    a.push(("ShowRelated", tf(true).into()));
                    if r.match_all {
                        a.push(("matchFoundSet", tf(true).into()));
                    }
                }
                x.empty("Options", &a);
            }),
            Param::Variable => x.el("Parameter", at!["type" => "Variable"], |x| {
                let name = s.parts.get(&0).and_then(|p| p.name.as_deref());
                self.calc_in(x, "value", s, 1);
                x.empty("Name", at!["value" => name.unwrap_or_default()]);
                self.calc_in(x, "repetition", s, 2);
            }),
            Param::Text(tag) => x.el("Parameter", at!["type" => tag], |x| {
                let text = s.parts.get(&0).and_then(|p| p.name.clone());
                match text.filter(|t| !t.is_empty()) {
                    Some(t) => x.empty(tag, at!["value" => t]),
                    None => x.empty(tag, &[]),
                }
            }),
            Param::Calc(kind, n, datatype) => x.el("Parameter", at!["type" => kind], |x| {
                self.calc_param(x, n, datatype, part_calc(s, n))
            }),
            Param::Bool(label, bit) => x.el("Parameter", at!["type" => "Boolean"], |x| {
                // R22: these two say the reverse of their flag.
                let not = bit == 0x80 || bit == 0x100 && s.code == 164;
                let on = (options_of(s) & bit != 0) != not;
                let mut a = vec![("id", bit.to_string()), ("value", tf(on).to_string())];
                if !label.is_empty() {
                    a.insert(0, ("type", label.to_string()));
                }
                x.empty("Boolean", &a);
            }),
            Param::List(names) => {
                let name = names[usize::from(s.param) - 1];
                self.param(x, s, Param::Item(name, s.param));
            }
            Param::Item(name, value) => x.el("Parameter", at!["type" => "List"], |x| {
                x.empty("List", at!["name" => name, "value" => value])
            }),
            Param::Pause => x.el("Parameter", at!["type" => "Options"], |x| {
                if s.param == 1 {
                    x.el("Options", at!["type" => "Duration (seconds): "], |x| {
                        self.calc_param(x, 0, 1, part_calc(s, 0))
                    });
                } else {
                    x.empty("Options", at!["type" => "Indefinitely"]);
                }
            }),
            Param::Url => x.el("Parameter", at!["type" => "URL"], |x| {
                let auto = tf(s.flags & 0x100 == 0);
                x.el("URL", at!["autoEncode" => auto], |x| {
                    self.calc_param(x, 0, 1, part_calc(s, 0))
                });
            }),
            Param::Object => x.el("Parameter", at!["type" => "Object"], |x| {
                self.calc_in(x, "Name", s, 0);
                if s.code != 180 {
                    self.calc_in(x, "repetition", s, 1);
                }
            }),
            Param::File(none) => x.el("Parameter", at!["type" => "DataSourceReference"], |x| {
                let id = s.source.unwrap_or(0);
                if let Some(d) = self.sources.entries.get(&id) {
                    let uuid = uuid_text(d.uid.as_deref());
                    let a = at!["id" => id, "name" => d.name, "UUID" => uuid];
                    x.empty("DataSourceReference", a);
                } else {
                    let name = if id == 0 { none } else { "<unknown>" };
                    x.empty("DataSourceReference", at!["id" => id, "name" => name]);
                }
            }),
            Param::MenuSet => x.el("Parameter", at!["type" => "CustomMenuSet"], |x| {
                let uid = self.sets.get(&object).and_then(|m| m.uid.as_deref());
                let name = self.set_name(object);
                let a = at!["id" => object, "name" => name, "UUID" => uuid_text(uid)];
                x.el("CustomMenuSetReference", a, |x| {
                    let bit = scripts::USE_AS_FILE_DEFAULT;
                    let on = tf(s.flags & bit != 0);
                    x.empty(
                        "Boolean",
                        at!["type" => "Use as file default", "id" => bit, "value" => on],
                    );
                });
            }),
            Param::Button(n) => {
                let b = scripts::custom_dialog_of(s).buttons[usize::from(n)].take();
                let b = b.unwrap_or_default();
                let mut a = vec![("type", format!("Button{}", n + 1))];
                if b.label.is_none() {
                    a.push(("value", b.text));
                }
                x.el("Parameter", &a, |x| {
                    self.calc_param(x, n + 5, 1, b.label.as_ref());
                    x.empty("Boolean", at!["type" => "Commit", "value" => tf(b.commit)]);
                });
            }
            Param::Input(n) => {
                let Some(i) = scripts::custom_dialog_of(s).inputs[usize::from(n)].take() else {
                    return;
                };
                let r = match i.target {
                    scripts::InputTarget::Field(f) => ObjRef::Field(f),
                    scripts::InputTarget::Variable(_) => ObjRef::Variable,
                };
                // Inputs 2 and 3: the reference, 2 bytes, the repetition.
                let k10 = s.parts.get(&n).and_then(|p| p.k10.as_deref());
                let rep = match k10.and_then(|b| b.get(12..14)) {
                    _ if n == 0 => s.repetition,
                    Some(b) => u16::from_be_bytes([b[0], b[1]]),
                    None => 1,
                };
                x.el("Parameter", at!["type" => format!("Field{}", n + 1)], |x| {
                    x.el("Parameter", at!["type" => "Target"], |x| {
                        self.target(x, s, Some(r), scripts::TARGET_PART + n, rep)
                    });
                    let hidden = tf(i.password);
                    x.empty("Boolean", at!["type" => "Password", "value" => hidden]);
                    if i.label.is_some() {
                        x.el("Parameter", at!["type" => "Label"], |x| {
                            self.calc_param(x, n + 2, 1, i.label.as_ref())
                        });
                    }
                });
            }
            Param::Sort => x.el("Parameter", at!["type" => "SortSpecification"], |x| {
                let keys = s.sort.as_deref().unwrap_or_default();
                x.el(
                    "SortSpecification",
                    at![
                        "value" => tf(true),
                        "blanksLast" => tf(s.sort_options & 2 != 0),
                        "maintain" => tf(s.sort_options & 1 == 0),
                    ],
                    |x| {
                        x.el("SortList", at!["membercount" => keys.len()], |x| {
                            for k in keys {
                                self.sort_key(x, k);
                            }
                        })
                    },
                );
            }),
            Param::Window => x.el("Parameter", at!["type" => "WindowReference"], |x| {
                x.el("WindowReference", &[], |x| {
                    if s.param == 1 {
                        let mine = tf(s.param2 & scripts::THIS_FILE != 0);
                        x.el("Select", at!["kind" => 1, "type" => "Calculated"], |x| {
                            x.el("Name", at!["current" => mine], |x| {
                                self.calc_param(x, 0, 1, part_calc(s, 0))
                            })
                        });
                    } else {
                        x.empty("Select", at!["kind" => 0, "type" => "current"]);
                    }
                    match s.code {
                        119 => self.bounds(x, s),
                        124 => self.calc_in(x, "Rename", s, 1),
                        _ => {}
                    }
                })
            }),
            Param::NewWindow => x.el("Parameter", at!["type" => "WindowReference"], |x| {
                self.new_window(x, s)
            }),
            Param::Paths(file_type) => x.el("Parameter", at!["type" => "UniversalPathList"], |x| {
                let paths = s
                    .parts
                    .get(&0)
                    .and_then(|p| p.paths.as_deref())
                    .unwrap_or_default();
                let mut a: Vec<(&str, String)> = vec![];
                if let Some(t) = file_type {
                    a.push(("fileType", t));
                }
                a.push(("membercount", paths.len().to_string()));
                x.el("UniversalPathList", &a, |x| {
                    x.el("ObjectList", &[], |x| {
                        for p in paths {
                            x.cdata("Location", &[], &p.display());
                        }
                    })
                });
            }),
            Param::DataSource(file_type, format) => {
                x.el("Parameter", at!["type" => "DataSourceReference"], |x| {
                    x.el(
                        "DataSourceReference",
                        at![
                            "fileType" => file_type,
                            "isPredefined" => tf(false),
                            "delimiter" => 0,
                            "value" => 0,
                        ],
                        |x| {
                            use crate::textio::{Format, Grammar};
                            let grammar = match format {
                                Format::Xml(Grammar::Result) => "FMPXMLRESULT",
                                Format::Xml(Grammar::Dso) => "FMPDSORESULT",
                                _ => return,
                            };
                            x.empty("XSL", at!["index" => 0, "grammar" => grammar]);
                        },
                    )
                })
            }
            Param::Export(o) => x.el("Parameter", at!["type" => "Export"], |x| {
                x.el("Export", &[], |x| {
                    // 🔸 The Windows set's English name was not observed.
                    let (name, value) = match o.charset {
                        crate::textio::Charset::Utf8 => ("Unicode (UTF-8)", 4),
                        crate::textio::Charset::Windows => ("", 0),
                    };
                    x.empty(
                        "Options",
                        at![
                            "name" => name,
                            "value" => value,
                            "Formatting" => tf(o.layout_formats),
                        ],
                    );
                    x.empty("Order", at!["type" => "Group"]);
                    x.el("Order", at!["type" => "Field"], |x| {
                        for (i, &f) in o.fields.iter().enumerate() {
                            x.el("Field", at!["value" => i + 1], |x| {
                                self.field_ref(x, o.occurrence, f, None)
                            });
                        }
                    });
                })
            }),
            Param::Import(o) => x.el("Parameter", at!["type" => "ImportField"], |x| {
                use crate::textio::{ADD_REMAINING, AUTO_ENTER, BY_NAME, Map};
                x.el(
                    "ImportField",
                    at![
                        "addasnew" => tf(o.options & ADD_REMAINING != 0),
                        "isPredefined" => tf(false),
                        "delimiter" => -1,
                        "fieldNameRow" => -1,
                    ],
                    |x| {
                        x.empty(
                            "Options",
                            at![
                                "keepOriginalData" => tf(false),
                                "copyContainersAsIs" => tf(false),
                                "matchFieldNames" => tf(o.options & BY_NAME != 0),
                                "doAutoEntry" => tf(o.options & AUTO_ENTER != 0),
                                "splitRepetitions" => tf(false),
                            ],
                        );
                        x.el("Target", &[], |x| self.tor(x, o.occurrence));
                        x.el("Field", at!["membercount" => o.mapping.len()], |x| {
                            for (i, &(f, m)) in o.mapping.iter().enumerate() {
                                let n = i + 1;
                                let name = match m {
                                    Map::Import => format!("Source field {n} import to "),
                                    Map::Skip => format!("Source field {n} not import to "),
                                    // 🔸 Not observed.
                                    Map::Match => String::new(),
                                };
                                x.el(
                                    "Map",
                                    at![
                                        "New" => tf(false),
                                        "name" => name,
                                        "index" => n,
                                        "id" => f,
                                        "kind" => m as u8,
                                        "Options" => 0,
                                    ],
                                    |x| self.field_ref(x, o.occurrence, f, None),
                                );
                            }
                        });
                    },
                )
            }),
            Param::Find(requests) => x.el("Parameter", at!["type" => "FindRequest"], |x| {
                x.el(
                    "FindRequestSet",
                    at!["membercount" => requests.len()],
                    |x| {
                        for (i, r) in requests.iter().enumerate() {
                            x.el(
                                "FindRequest",
                                at![
                                    "membercount" => r.criteria.len(),
                                    // 🔸 An omit request: not observed.
                                    "action" => if r.omit { "" } else { "find" },
                                    "index" => i + 1,
                                ],
                                |x| {
                                    for (f, c) in &r.criteria {
                                        x.el("find", at!["criteria" => c], |x| {
                                            self.field_ref(x, f.occurrence, f.field, Some(1))
                                        });
                                    }
                                },
                            );
                        }
                    },
                )
            }),
            Param::Restore => x.el("Parameter", at!["type" => "Restore"], |x| {
                let on = s.flags & scripts::RESTORE != 0;
                x.empty("Restore", at!["value" => tf(on)])
            }),
            Param::Excel => x.el("Parameter", at!["type" => "Options"], |x| {
                let (current, o) = crate::textio::save_excel_of(s);
                let save_set = s.parts.get(&1).is_some_and(|p| p.k03.is_some());
                x.el("Options", &[], |x| {
                    if save_set {
                        let (t, v) = if current {
                            ("Current record", 2)
                        } else {
                            ("Records being browsed", 1)
                        };
                        x.empty(
                            "Save",
                            at!["type" => t, "value" => v, "useFieldNames" => tf(o.names_row)],
                        );
                    }
                    // 🔸 Title, subject, author: their types were not seen.
                    if let Some(c) = &o.sheet {
                        x.el("Parameter", at!["type" => "Worksheet"], |x| {
                            self.calc_param(x, 0, 1, Some(c))
                        });
                    }
                });
            }),
        }
    }

    /// One `Sort` of a stored sort order (R22).
    fn sort_key(&self, x: &mut X, k: &scripts::SortEntry) {
        let kind = sort_name(k.direction);
        x.el("Sort", at!["type" => kind], |x| {
            x.el("PrimaryField", &[], |x| {
                self.field_ref(x, k.occ, k.field, None)
            });
            if let Some((occ, field)) = k.summary {
                x.el("SummaryField", &[], |x| self.field_ref(x, occ, field, None));
            }
            if kind == "Custom" {
                let id = k.value_list.unwrap_or(0);
                let (id, name, uuid) = match self.vls.get(&id) {
                    Some(l) => (i64::from(id), &*l.name, uuid_text(l.uid.as_deref())),
                    None => (-1, "", String::new()),
                };
                let a = at!["id" => id, "name" => name, "UUID" => uuid];
                x.empty("ValueListReference", a);
            }
            if k.language != 0 {
                let lang = u16::try_from(k.language).map(IndexLang::from_code);
                let name = lang.map(lang_name).unwrap_or_default();
                x.empty("LanguageReference", at!["name" => name, "id" => k.language]);
            }
        });
    }

    // ---------------------------------------------------------- Metadata

    fn metadata(&self, x: &mut X) {
        x.el("Metadata", at!["membercount" => 1], |x| {
            x.el("AddAction", at!["membercount" => 9], |x| {
                x.empty("PageSetup", &[]);
                x.empty("HideWebDirectSharing", at!["enable" => tf(false)]);
                x.empty("HideClientSharing", at!["enable" => tf(false)]);
                // Excluded (security): empty.
                x.empty("Encryption", at!["type" => ""]);
                x.empty("Minimum", at!["value" => "", "version" => ""]);
                x.empty("Login", at!["type" => ""]);
                x.empty("SavePassword", at!["keychain" => "", "requireMobile" => ""]);
                x.empty("ShowSignInFields", at!["enable" => tf(false)]);
                x.empty("UseDefaultFields", at!["enable" => tf(false)]);
            });
        });
    }
}

/// A parameter of a step (XML-D1 R22 to R27); its content is the step's.
enum Param<'s> {
    Field,
    Target,
    Script,
    /// The script of Perform Script, by list or by name.
    PerformScript,
    ScriptParameter,
    Layout,
    Animation,
    /// Go to Record's and Go to Portal Row's.
    Records,
    Related,
    Variable,
    /// The text of part `0000`, by the element's name.
    Text(&'static str),
    /// Type, part, datatype.
    Calc(&'static str, u16, u8),
    /// English label (empty: none), flag bit.
    Bool(&'static str, u32),
    /// The names of [`Step::param`]'s values, from 1.
    List(&'static [&'static str]),
    Item(&'static str, u16),
    Pause,
    Url,
    Object,
    /// Open File's or Close File's; the name it has without a file.
    File(&'static str),
    MenuSet,
    /// Show Custom Dialog's, from 0.
    Button(u16),
    Input(u16),
    Sort,
    Window,
    NewWindow,
    /// The paths of part `0000`, with a `fileType` or none (step 143).
    Paths(Option<String>),
    DataSource(String, crate::textio::Format),
    Export(crate::textio::ExportOptions),
    Import(crate::textio::ImportOptions),
    Find(&'s [scripts::StoredRequest]),
    Restore,
    /// Save Records as Excel's `Options`.
    Excel,
}

const SHOW_HIDE: &[&str] = &["Show", "Hide", "Toggle"];

/// R23: the steps without any parameter.
pub(crate) const NO_PARAMETERS: [u16; 51] = [
    4, 5, 7, 8, 19, 20, 21, 23, 24, 25, 27, 32, 38, 44, 50, 59, 70, 73, 78, 79, 82, 88, 90, 93, 98,
    101, 102, 105, 106, 107, 108, 109, 112, 113, 114, 118, 129, 133, 140, 149, 151, 156, 165, 169,
    172, 176, 183, 184, 206, 237, 247,
];

/// A step's options, bytes 24 to 27: the sum of its flags.
fn options_of(s: &Step) -> u32 {
    u32::from(s.param2) << 16 | u32::from(s.flags)
}

fn part_calc(s: &Step, n: u16) -> Option<&Calc> {
    let c = s.parts.get(&n)?.calc.as_ref();
    c.filter(|c| !c.source.is_empty())
}

fn lang_name(lang: IndexLang) -> String {
    match lang {
        IndexLang::Known(_) if lang.code() == 2 => "Unicode".to_string(),
        IndexLang::Known(l) => l.name().to_string(),
        IndexLang::Other(_) => String::new(),
    }
}

fn auto_value_name(v: crate::options::AutoValue) -> &'static str {
    use crate::options::AutoValue::*;
    match v {
        CreationDate => "CreationDate",
        CreationTime => "CreationTime",
        CreationTimestamp => "CreationTimestamp",
        CreationName => "CreationName",
        CreationAccount => "CreationAccountName",
        ModificationDate => "ModificationDate",
        ModificationTimestamp => "ModificationTimestamp",
        // 🔸 Not observed (§2.5.3).
        ModificationTime | ModificationName => "",
        ModificationAccount => "ModificationAccountName",
    }
}

/// The standard menus 1–24 in `CustomMenuCatalog`, in the file's
/// language (§2.5.5; *Français*, the only one observed).
const STANDARD_MENUS: [&str; 24] = [
    "Format",
    "Scripts",
    "Fenêtre",
    "Ouvrir fichiers récents",
    "Importer des enregistrements",
    "Enregistrer/Envoyer en",
    "Activer le Modèle",
    "Alignement",
    "Gérer",
    "Rechercher et remplacer",
    "Police",
    "Interligne",
    "Partage",
    "Activer la requête",
    "Activer l'enregistrement",
    "Afficher la fenêtre",
    "Corps",
    "Orthographe",
    "Style",
    "Couleur",
    "Recherches enregistrées",
    "Envoyer",
    "Favoris",
    "Hôtes",
];

/// The standard menu set, in English (§2.5.5).
pub const STANDARD_SET_NAME: &str = "[Standard FileMaker Menus]";

/// A shortcut `Ctrl+<letter>` as `(key, modifier)`: the character code
/// and 4 for Ctrl (§2.5.5; other modifiers 🔸).
fn shortcut(s: &str) -> Option<(u32, u32)> {
    let k = s.strip_prefix("Ctrl+")?;
    let mut c = k.chars();
    match (c.next(), c.next()) {
        (Some(ch), None) => Some((u32::from(ch.to_ascii_uppercase()), 4)),
        _ => None,
    }
}

/// LAY-04 v1.2 §2.6: the colour properties `LocalCSS` maps (LAY-05
/// numbering).
pub const CSS_COLORS: [(u64, &str); 7] = [
    (layouts::PROP_FILL, "background-color"),
    (20, "border-top-color"),
    (21, "border-right-color"),
    (22, "border-bottom-color"),
    (23, "border-left-color"),
    (layouts::PROP_TEXT_COLOR, "color"),
    (PROP_HIGHLIGHT, "-fm-highlight-color"),
];

/// LAY-04 v1.8 §2.12.1: *Mettre en surbrillance*, a colour.
const PROP_HIGHLIGHT: u64 = 609;

const PROP_SIZE: u64 = 69;
/// The lengths `LocalCSS` maps.
pub const CSS_LENGTHS: [(u64, &str); 2] = [(PROP_SIZE, "font-size"), (72, "line-height")];

/// LAY-04 v1.8 §2.12, §2.12.1: the keywords `LocalCSS` maps, text styles
/// first, then alignment, border styles and a portal's alternate rows: the
/// property's number and value, the CSS and the `Face` bits. The CSS of 66,
/// 67 and 505 is docs/FORMAT.md §12's, as the known values that take off a
/// style of the theme.
pub const CSS_TEXT: [(u64, u64, &str, &str, u16); 46] = {
    use crate::styled::face;
    const UL: u64 = layouts::PROP_UNDERLINE;
    [
        (layouts::PROP_BOLD, 1, "font-weight", "normal", 0),
        (layouts::PROP_BOLD, 2, "font-weight", "bold", face::BOLD),
        (66, 2, "font-stretch", "wider", face::EXTEND),
        (66, 3, "font-stretch", "narrower", face::CONDENSE),
        (layouts::PROP_ITALIC, 1, "font-style", "normal", 0),
        (
            layouts::PROP_ITALIC,
            2,
            "font-style",
            "italic",
            face::ITALIC,
        ),
        (68, 2, "font-variant", "small-caps", face::SMALL_CAPS),
        (75, 2, "text-transform", "capitalize", face::TITLE),
        (75, 3, "text-transform", "uppercase", face::UPPER),
        (75, 4, "text-transform", "lowercase", face::LOWER),
        (UL, 0, "-fm-underline", "none", 0),
        (UL, 1, "-fm-underline", "underline", face::UNDERLINE),
        (
            UL,
            2,
            "-fm-underline",
            "word-underline",
            face::WORD_UNDERLINE,
        ),
        (
            UL,
            3,
            "-fm-underline",
            "double-underline",
            face::DOUBLE_UNDERLINE,
        ),
        (506, 2, "-fm-glyph-variant", "superscript", face::SUPER),
        (506, 3, "-fm-glyph-variant", "subscript", face::SUB),
        (74, 1, "text-align", "left", 0),
        (74, 2, "text-align", "center", 0),
        (74, 3, "text-align", "right", 0),
        (74, 4, "text-align", "justify", 0),
        (24, 1, "border-top-style", "none", 0),
        (24, 2, "border-top-style", "hidden", 0),
        (24, 3, "border-top-style", "dotted", 0),
        (24, 4, "border-top-style", "dashed", 0),
        (24, 5, "border-top-style", "solid", 0),
        (24, 6, "border-top-style", "double", 0),
        (25, 1, "border-right-style", "none", 0),
        (25, 2, "border-right-style", "hidden", 0),
        (25, 3, "border-right-style", "dotted", 0),
        (25, 4, "border-right-style", "dashed", 0),
        (25, 5, "border-right-style", "solid", 0),
        (25, 6, "border-right-style", "double", 0),
        (26, 1, "border-bottom-style", "none", 0),
        (26, 2, "border-bottom-style", "hidden", 0),
        (26, 3, "border-bottom-style", "dotted", 0),
        (26, 4, "border-bottom-style", "dashed", 0),
        (26, 5, "border-bottom-style", "solid", 0),
        (26, 6, "border-bottom-style", "double", 0),
        (27, 1, "border-left-style", "none", 0),
        (27, 2, "border-left-style", "hidden", 0),
        (27, 3, "border-left-style", "dotted", 0),
        (27, 4, "border-left-style", "dashed", 0),
        (27, 5, "border-left-style", "solid", 0),
        (27, 6, "border-left-style", "double", 0),
        (610, 0, "-fm-portal-alt-background", "false", 0),
        (610, 1, "-fm-portal-alt-background", "true", 0),
    ]
};

/// A stored length property: its value and unit (6 points, 9 lines).
fn length_of(p: &layouts::Prop) -> Option<(f64, u64)> {
    let layouts::Prop::Other(b) = p else {
        return None;
    };
    let l = layouts::Block::decode(b)?.block(6)?;
    let v = l.0.iter().find(|x| x.0 == 1).map(|x| &x.1)?;
    match v {
        layouts::Value::Float(v) => Some((*v, l.int(2)?)),
        _ => None,
    }
}

/// `20pt` or `1.5line` as property `n`.
pub fn css_length(n: u64, v: &str) -> Option<layouts::Prop> {
    let (v, unit) = match v.strip_suffix("line") {
        Some(v) => (v, 9),
        None => (v.strip_suffix("pt")?, 6),
    };
    let v: f64 = v
        .trim()
        .parse()
        .ok()
        .filter(|v: &f64| *v > 0.0 && v.is_finite())?;
    let int = layouts::Value::Int;
    let l = layouts::Block(vec![
        (1, layouts::Value::Float(v)),
        (2, int(unit)),
        (3, int(0)),
    ]);
    let b = layouts::Block(vec![(1, int(n)), (6, layouts::Value::Bytes(l.encode()))]);
    Some(layouts::Prop::Other(b.encode()))
}

/// `x` with at most 4 decimals, trailing zeros dropped.
fn short(x: f64) -> String {
    let s = format!("{x:.4}");
    let s = s.trim_end_matches('0').trim_end_matches('.');
    if s == "-0" { "0".into() } else { s.into() }
}

/// A colour as `LocalCSS` writes it: `rgba(100%,0%,0%,1)`.
pub fn css_color([r, g, b, a]: [f64; 4]) -> String {
    let p = |x: f64| format!("{}%", short(x * 100.0));
    format!("rgba({},{},{},{})", p(r), p(g), p(b), short(a))
}

/// A CSS colour: `rgba(…)` / `rgb(…)` (percentages or 0–255), `#rrggbb`,
/// or a basic name (black, white, red, green, blue).
pub fn parse_css_color(v: &str) -> Option<[f64; 4]> {
    let v = v.trim().to_ascii_lowercase();
    let named = match v.as_str() {
        "black" => Some([0.0, 0.0, 0.0]),
        "white" => Some([1.0, 1.0, 1.0]),
        "red" => Some([1.0, 0.0, 0.0]),
        "green" => Some([0.0, 128.0 / 255.0, 0.0]),
        "blue" => Some([0.0, 0.0, 1.0]),
        _ => None,
    };
    if let Some([r, g, b]) = named {
        return Some([r, g, b, 1.0]);
    }
    if let Some(h) = v.strip_prefix('#').filter(|h| h.len() == 6) {
        let c = |i: usize| Some(f64::from(u8::from_str_radix(h.get(i..i + 2)?, 16).ok()?) / 255.0);
        return Some([c(0)?, c(2)?, c(4)?, 1.0]);
    }
    let inner = v
        .strip_prefix("rgba(")
        .or_else(|| v.strip_prefix("rgb("))?
        .strip_suffix(')')?;
    let parts: Vec<&str> = inner.split(',').map(str::trim).collect();
    let chan = |s: &str| match s.strip_suffix('%') {
        Some(p) => p.parse::<f64>().ok().map(|x| x / 100.0),
        None => s.parse::<f64>().ok().map(|x| x / 255.0),
    };
    let alpha = match parts.get(3) {
        Some(a) => a.parse::<f64>().ok()?,
        None => 1.0,
    };
    (parts.len() >= 3).then_some(())?;
    Some([chan(parts[0])?, chan(parts[1])?, chan(parts[2])?, alpha])
}

/// `box-shadow`'s property number; its value is field 19: `{1: 0}` none,
/// else `{1: 1, 2: inset, 3: colour, 4: x, 5: y, 6: blur, 7: spread}`.
pub const PROP_BOX_SHADOW: u64 = 122;
/// LAY-08 v1.3.1 §2.8.1: the shadow properties `LocalCSS` maps, the same
/// value in each; 618 holds what an unticked shadow keeps.
pub const CSS_SHADOWS: [(u64, &str); 2] = [
    (PROP_BOX_SHADOW, "box-shadow"),
    (618, "-fm-box-shadow-persist"),
];

/// LAY-08 v1.3 §2.8: a stored shadow property (its whole block) as
/// `LocalCSS` writes it: `none` or `[inset ]<x> <y> <blur> <spread>
/// rgba(…)`; `None` in a unit not written.
fn css_shadow(prop: &[u8]) -> Option<String> {
    let s = layouts::Block::decode(prop)?.block(19)?;
    if s.int(1) == Some(0) {
        return Some("none".into());
    }
    let mut out = String::from(if s.int(2) == Some(1) { "inset " } else { "" });
    for n in 4..=7 {
        let l = s.block(n).unwrap_or_default();
        let unit = match l.int(2).unwrap_or(0) {
            0 | 6 => "pt",
            7 => "em",
            _ => return None,
        };
        out += &format!("{}{unit} ", short(l.float(1).unwrap_or(0.0)));
    }
    let c = s.block(3).unwrap_or_default();
    Some(out + &css_color([1, 2, 3, 4].map(|n| c.float(n).unwrap_or(0.0))))
}

/// The shadow `v` as property `n` of [`CSS_SHADOWS`]; `None` for a form
/// [`css_shadow`] does not write (several shadows, other units).
pub fn parse_css_shadow(n: u64, v: &str) -> Option<layouts::Prop> {
    use layouts::{Block, Value};
    let nested = |f: Vec<(u8, Value)>| Value::Bytes(Block(f).encode());
    let shadow = if v == "none" {
        vec![(1, Value::Int(0))]
    } else {
        let (inset, v) = match v.strip_prefix("inset ") {
            Some(v) => (1, v),
            None => (0, v),
        };
        let (lengths, color) = v.split_at(v.find(['r', '#'])?);
        let color = parse_css_color(color).filter(|c| c.iter().all(|x| x.is_finite()))?;
        let color = (1..).zip(color).map(|(n, x)| (n, Value::F32(x as f32)));
        let mut fields = vec![
            (1, Value::Int(1)),
            (2, Value::Int(inset)),
            (3, nested(color.collect())),
        ];
        let lengths: Vec<&str> = lengths.split_whitespace().collect();
        if lengths.len() != 4 {
            return None;
        }
        for (at, l) in (4..).zip(lengths) {
            let (x, unit) = match (l.strip_suffix("pt"), l.strip_suffix("em")) {
                (Some(x), _) => (x, 6),
                (_, Some(x)) => (x, 7),
                _ => return None,
            };
            let x = x.parse::<f64>().ok().filter(|x| x.is_finite())?;
            let l = [Value::Float(x), Value::Int(unit), Value::Int(0)];
            fields.push((at, nested((1..).zip(l).collect())));
        }
        fields
    };
    let prop = vec![(1, Value::Int(n)), (19, nested(shadow))];
    Some(layouts::Prop::Other(Block(prop).encode()))
}

/// `LocalCSS` text (§2.5.6) of an object's local properties: 64 (the
/// font, by catalogue `19`), the [`CSS_TEXT`], 69, 72, the [`CSS_COLORS`]
/// and the [`CSS_SHADOWS`]; others left out (🔸). LAY-04 v1.2 §2.6: one rule per
/// override block, (1, 1) first, then by part and state; a block with
/// nothing mapped is left out, except (1, 1) with local properties.
pub fn local_css(
    style: &crate::themes::ObjectStyle,
    fonts: &BTreeMap<u16, crate::themes::Font>,
) -> String {
    use crate::themes::{PARTS, PROP_ROTATION, STATES};
    let name = |list: &[(u64, &'static str)], n: u64| list.iter().find(|x| x.0 == n).map(|x| x.1);
    let mut s = String::new();
    let blocks =
        std::iter::once(((1, 1), &style.local)).chain(style.states.iter().map(|(k, v)| (*k, v)));
    for ((part, state), local) in blocks {
        let (Some(p), Some(st)) = (name(&PARTS, part), name(&STATES, state)) else {
            continue;
        };
        let int = |n| match local.get(&n) {
            Some(layouts::Prop::Int(v)) => Some(*v),
            _ => None,
        };
        let mut body = String::new();
        let font = int(crate::themes::PROP_FONT).and_then(|id| fonts.get(&u16::try_from(id).ok()?));
        if let Some(f) = font {
            let family = match &f.face {
                Some(face) => format!("{},{face}", f.name),
                None => f.name.clone(),
            };
            body.push_str(&format!(
                "	font-family: -fm-font-family({family});
"
            ));
        }
        for (n, v, css, value, _) in CSS_TEXT {
            if int(n) == Some(v) {
                body.push_str(&format!("	{css}: {value};\n"));
            }
        }
        for (n, css) in CSS_LENGTHS {
            if let Some((v, u @ (6 | 9))) = local.get(&n).and_then(length_of) {
                let unit = if u == 6 { "pt" } else { "line" };
                body.push_str(&format!("	{css}: {}{unit};\n", short(v)));
            }
        }
        for (n, css) in CSS_COLORS {
            if let Some(layouts::Prop::Color(c)) = local.get(&n) {
                body.push_str(&format!(
                    "	{css}: {};
",
                    css_color(*c)
                ));
            }
        }
        for (n, css) in CSS_SHADOWS {
            if let Some(layouts::Prop::Other(p)) = local.get(&n)
                && let Some(v) = css_shadow(p)
            {
                body.push_str(&format!("\t{css}: {v};\n"));
            }
        }
        let own = (part, state) == (1, 1) && local.keys().any(|&n| n != PROP_ROTATION);
        if body.is_empty() && !own {
            continue;
        }
        s.push_str(&format!(
            "self:{st} .{p}
{{
{body}}}
"
        ));
    }
    s
}

/// One `LocalCSS` rule: its (part, state) and declarations (name, value).
pub type CssRule = ((u64, u64), Vec<(String, String)>);

/// LAY-04 v1.2 §2.6: the rules of a `LocalCSS` text, each as its (part,
/// state) and its declarations (name, value); a selector of an unknown
/// part or state is left out.
pub fn parse_local_css(css: &str) -> Vec<CssRule> {
    use crate::themes::{PARTS, STATES};
    let num = |list: &[(u64, &str)], n: &str| list.iter().find(|x| x.1 == n).map(|x| x.0);
    css.split('}')
        .filter_map(|rule| {
            let (sel, body) = rule.split_once('{')?;
            let (state, part) = sel
                .trim()
                .strip_prefix("self:")?
                .split_once(char::is_whitespace)?;
            let at = (
                num(&PARTS, part.trim().strip_prefix('.')?)?,
                num(&STATES, state)?,
            );
            let decls = body
                .split(';')
                .filter_map(|d| d.split_once(':'))
                .map(|(k, v)| (k.trim().to_string(), v.trim().to_string()))
                .collect();
            Some((at, decls))
        })
        .collect()
}

fn op_name(op: Op) -> String {
    match op {
        Op::Eq => "Equal",
        Op::Ne => "NotEqual",
        // 🔸 Not observed (§2.5.3).
        Op::Lt => "Less",
        Op::Le => "LessOrEqual",
        Op::Gt => "Greater",
        Op::Ge => "GreaterOrEqual",
        Op::All => "CartesianProduct",
        Op::Other(c) => return c.to_string(),
    }
    .into()
}

fn sort_name(direction: u8) -> &'static str {
    use fmfind::sort::stored::{DESCENDING, VALUE_LIST};
    match direction {
        DESCENDING => "Descending",
        VALUE_LIST => "Custom",
        _ => "Ascending",
    }
}

/// `PasteIndexList` (§2.3): the ids as `Object`, in text order.
fn paste_list(x: &mut X, ids: &[u32]) {
    let mut s: Vec<String> = ids.iter().map(u32::to_string).collect();
    s.sort();
    x.el("PasteIndexList", at!["membercount" => s.len()], |x| {
        for id in s {
            x.empty("Object", at!["id" => id]);
        }
    });
}

/// IO-07: the XML structure of `file`.
pub fn save_as_xml(file: &[u8], o: &Options<'_>) -> Result<String, ScriptError> {
    save_as_xml_listing(file, o).map(|r| r.0)
}

/// [`save_as_xml`], with the steps whose parameters are not all in it
/// (XML-D1 R30), as `script, line: step`.
pub fn save_as_xml_listing(
    file: &[u8],
    o: &Options<'_>,
) -> Result<(String, Vec<String>), ScriptError> {
    let m = tables::items(file)?;
    let tables_cat = tables::read_cat(&m, &tables::base(&tables::TABLES));
    let fields = tables_cat
        .entries
        .keys()
        .map(|&t| {
            let key = key_number(t).unwrap_or_default();
            (t, crate::fields::read_fc(&m, &key))
        })
        .collect();
    let layouts = layouts::read_layouts(file)?;
    let objects = layouts
        .keys()
        .map(|&id| Ok((id, layouts::read_objects(file, id)?)))
        .collect::<Result<_, ScriptError>>()?;
    let ctx = Ctx {
        o,
        occs: tables::read_cat(&m, &tables::base(&tables::OCCURRENCES)),
        tables: tables_cat,
        fields,
        sources: crate::occurrences::read_source_catalog(file)?,
        source_paths: crate::occurrences::read_sources(file)?,
        rels: crate::relations::read_relationships(file)?,
        vlh: valuelists::read_value_list_header(file)?,
        vls: valuelists::read_value_lists(file)?,
        cfh: crate::customfunctions::read_custom_function_header(file)?,
        cfs: crate::customfunctions::read_custom_functions(file)?,
        sh: scripts::read_script_header(file)?,
        scripts: scripts::read_scripts(file)?,
        lh: layouts::read_layout_header(file)?,
        layouts,
        objects,
        menus: crate::menus::read_menus(file)?,
        sets: crate::menus::read_menu_sets(file)?,
        default_set: crate::menus::read_default_set(file)?,
        fonts: crate::themes::read_fonts(file)?,
        clipboard: false,
        incomplete: Default::default(),
        directory_ids: Default::default(),
        occ_fields: Default::default(),
        written: Default::default(),
        opened: Default::default(),
        m,
    };
    // §2.5.2: key `10` of `17/04/01` (never `17/04/05`, the accounts).
    let file_uuid = tables::get(&ctx.m, vec![vec![0x17], vec![0x04], vec![0x01], vec![0x10]])
        .map(|v| uuid_text(Some(v)))
        .filter(|u| !u.is_empty())
        .unwrap_or_else(|| o.file_uuid.to_string());
    let mut x = X {
        s: String::from("<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n"),
        depth: 0,
    };
    x.el(
        "FMSaveAsXML",
        at![
            "version" => VERSION,
            "Source" => SOURCE,
            "File" => o.file_name,
            "UUID" => file_uuid,
            "locale" => "English",
            "Has_DDR_INFO" => tf(o.include_details),
            "binary_under_lo" => tf(o.binary_under_lo),
            "split_catalogs" => tf(o.split_catalogs),
        ],
        |x| {
            ctx.structure(x);
            if !o.without.contains(&"Metadata") {
                ctx.metadata(x);
            }
        },
    );
    Ok((x.s, ctx.incomplete.take()))
}

// ---------------------------------------------------------------- ADD-01

/// A user-visible name of an add-on template (ADD-01 §2.3), with what its
/// string ID's kind prefix needs.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AddonName<'a> {
    Table(&'a str),
    /// A field of base table `table` (its readable name).
    Field {
        table: &'a str,
        name: &'a str,
    },
    /// A field's comment.
    FieldComment {
        table: &'a str,
        text: &'a str,
    },
    /// A base directory's folder.
    Directory(&'a str),
    Occurrence(&'a str),
    /// A field where it is named through occurrence `occurrence`.
    OccurrenceField {
        occurrence: &'a str,
        name: &'a str,
    },
    Layout(&'a str),
    /// A layout object's name.
    LayoutObject(&'a str),
    /// A text object's text.
    LayoutText(&'a str),
    Script(&'a str),
}

/// The root attributes of an add-on's XML files (ADD-01 §2.4).
fn addon_root<'a>(o: &'a Options<'a>, uuid: String, timestamp: &str) -> Vec<(&'a str, String)> {
    vec![
        ("version", VERSION.to_string()),
        ("Source", SOURCE.to_string()),
        ("File", o.file_name.to_string()),
        ("UUID", uuid),
        // 🔸 The observed value (French application).
        ("locale", "French".to_string()),
        ("Has_DDR_INFO", tf(o.include_details).to_string()),
        ("binary_under_lo", tf(o.binary_under_lo).to_string()),
        ("split_catalogs", tf(o.split_catalogs).to_string()),
        ("timestamp", timestamp.to_string()),
    ]
}

/// The catalogues of `file` (as [`save_as_xml`] reads them), with every
/// user-visible name replaced through `id`.
fn addon_ctx<'a>(
    file: &[u8],
    o: &'a Options<'a>,
    id: &mut dyn FnMut(AddonName<'_>) -> String,
) -> Result<Ctx<'a>, ScriptError> {
    let m = tables::items(file)?;
    let tables_cat = tables::read_cat(&m, &tables::base(&tables::TABLES));
    let fields = tables_cat
        .entries
        .keys()
        .map(|&t| {
            let key = key_number(t).unwrap_or_default();
            (t, crate::fields::read_fc(&m, &key))
        })
        .collect();
    let layouts = layouts::read_layouts(file)?;
    let objects = layouts
        .keys()
        .map(|&id| Ok((id, layouts::read_objects(file, id)?)))
        .collect::<Result<_, ScriptError>>()?;
    let mut ctx = Ctx {
        o,
        occs: tables::read_cat(&m, &tables::base(&tables::OCCURRENCES)),
        tables: tables_cat,
        fields,
        sources: crate::occurrences::read_source_catalog(file)?,
        source_paths: crate::occurrences::read_sources(file)?,
        rels: crate::relations::read_relationships(file)?,
        vlh: valuelists::read_value_list_header(file)?,
        vls: valuelists::read_value_lists(file)?,
        cfh: crate::customfunctions::read_custom_function_header(file)?,
        cfs: crate::customfunctions::read_custom_functions(file)?,
        sh: scripts::read_script_header(file)?,
        scripts: scripts::read_scripts(file)?,
        lh: layouts::read_layout_header(file)?,
        layouts,
        objects,
        menus: crate::menus::read_menus(file)?,
        sets: crate::menus::read_menu_sets(file)?,
        default_set: crate::menus::read_default_set(file)?,
        fonts: crate::themes::read_fonts(file)?,
        clipboard: false,
        incomplete: Default::default(),
        directory_ids: Default::default(),
        occ_fields: Default::default(),
        written: Default::default(),
        opened: Default::default(),
        m,
    };
    // ADD-01 v1.1 §2.4.1: a text goes to the string table in name form,
    // spelled before the names become string IDs.
    let shown: Vec<Vec<String>> = (ctx.objects.values())
        .map(|objs| objs.objects.iter().map(|ob| ctx.shown_text(ob)).collect())
        .collect();
    for (objs, shown) in ctx.objects.values_mut().zip(shown) {
        for (ob, t) in objs.objects.iter_mut().zip(shown) {
            if ob.kind == layouts::OBJ_TEXT && ob.text.is_some() {
                ob.text = Some(t);
            }
        }
    }
    for (n, name) in crate::containers::base_folders_of(&ctx.m) {
        ctx.directory_ids.insert(n, id(AddonName::Directory(&name)));
    }
    for (&o, e) in &ctx.occs.entries {
        let def = e.link.as_deref().and_then(OccDef::parse);
        let fields = def
            .filter(|d| d.source == 0)
            .and_then(|d| ctx.fields.get(&d.table));
        for f in fields.into_iter().flat_map(|c| c.fields.values()) {
            let name = AddonName::OccurrenceField {
                occurrence: &e.name,
                name: &f.name,
            };
            ctx.occ_fields.insert((o, f.id), id(name));
        }
    }
    for (t, fc) in &mut ctx.fields {
        let table = ctx
            .tables
            .entries
            .get(t)
            .map(|e| e.name.clone())
            .unwrap_or_default();
        for f in fc.fields.values_mut() {
            f.name = id(AddonName::Field {
                table: &table,
                name: &f.name,
            });
            if let Some(c) = f.comment.as_mut().filter(|c| !c.is_empty()) {
                *c = id(AddonName::FieldComment {
                    table: &table,
                    text: c,
                });
            }
        }
    }
    for e in ctx.tables.entries.values_mut() {
        e.name = id(AddonName::Table(&e.name));
    }
    for e in ctx.occs.entries.values_mut() {
        e.name = id(AddonName::Occurrence(&e.name));
    }
    for l in ctx.layouts.values_mut() {
        if l.kind() == layouts::Kind::Layout {
            l.name = id(AddonName::Layout(&l.name));
        }
    }
    for objs in ctx.objects.values_mut() {
        for ob in &mut objs.objects {
            if let Some(n) = ob.name.as_mut().filter(|n| !n.is_empty()) {
                *n = id(AddonName::LayoutObject(n));
            }
            if ob.kind == layouts::OBJ_TEXT
                && let Some(t) = ob.text.as_mut().filter(|t| !t.is_empty())
            {
                *t = id(AddonName::LayoutText(t));
            }
        }
    }
    for s in ctx.scripts.values_mut() {
        if s.kind() == scripts::Kind::Script {
            s.name = id(AddonName::Script(&s.name));
        }
    }
    Ok(ctx)
}

impl Ctx<'_> {
    /// ADD-01 §2.4: the 8 catalogues. 🔸 Each base table holds its
    /// `FieldCatalog` and each script its steps (`ObjectList`), the
    /// observed list having neither `FieldsForTables` nor `StepsForScripts`.
    fn addon_structure(&self, x: &mut X) {
        x.el("Structure", at!["membercount" => 1], |x| {
            x.el("AddAction", at!["membercount" => 8], |x| {
                self.base_directories(x);
                self.addon_base_tables(x);
                self.occurrences(x);
                self.relationships(x);
                x.empty("CustomMenuCatalog", at!["membercount" => 0]);
                self.addon_scripts(x);
                self.themes(x);
                self.layouts(x);
            });
        });
    }

    fn addon_base_tables(&self, x: &mut X) {
        let c = &self.tables;
        let ids = ordered(&c.order, c.entries.keys().copied());
        x.el("BaseTableCatalog", at!["membercount" => ids.len()], |x| {
            x.order_list(&ids);
            x.uuid(c.uid.as_deref(), &c.meta);
            for e in ids.iter().filter_map(|id| c.entries.get(id)) {
                x.el(
                    "BaseTable",
                    at!["id" => e.id, "comment" => "", "name" => e.name],
                    |x| {
                        x.uuid(e.uid.as_deref(), &e.meta);
                        x.tags();
                        let Some(fc) = self.fields.get(&e.id) else {
                            return;
                        };
                        let ids = ordered(&fc.order, fc.fields.keys().copied());
                        x.el("FieldCatalog", &[], |x| {
                            x.order_list(&ids);
                            x.uuid(fc.uid.as_deref(), &fc.meta);
                            x.tags();
                            x.el("ObjectList", at!["membercount" => ids.len()], |x| {
                                for f in ids.iter().filter_map(|id| fc.fields.get(id)) {
                                    self.field_def(x, f);
                                }
                            });
                        });
                    },
                );
            }
        });
    }

    fn addon_scripts(&self, x: &mut X) {
        let ids = self.script_ids();
        x.el("ScriptCatalog", at!["membercount" => ids.len()], |x| {
            x.uuid(self.sh.uid.as_deref(), &self.sh.meta);
            x.tags();
            for s in ids.iter().filter_map(|id| self.scripts.get(id)) {
                x.el("Script", at!["id" => s.id, "name" => s.name], |x| {
                    x.uuid(s.uid.as_deref(), &s.meta);
                    let hidden = !s.in_menu();
                    x.text(
                        "Options",
                        at![
                            "hidden" => tf(hidden),
                            "access" => "ReadWrite",
                            "SiriShortcutVisible" => tf(false),
                            "runwithfullaccess" => tf(s.full_access()),
                            "compatibility" => 0,
                        ],
                        if hidden { "8" } else { "0" },
                    );
                    x.tags();
                    x.el("ObjectList", at!["membercount" => s.steps.len()], |x| {
                        for (i, st) in s.steps.iter().enumerate() {
                            self.step(x, &s.name, i, st);
                        }
                    });
                });
            }
        });
    }

    /// ADD-01 §2.4: the base tables' records. 🔸 One `Records` per base
    /// table; a cell per stored repetition; values as stored.
    fn addon_records(&self, x: &mut X, file: &[u8]) -> Result<(), ScriptError> {
        let ids = ordered(&self.tables.order, self.tables.entries.keys().copied());
        let mut data = vec![];
        for t in ids {
            let d = crate::relations::table_data(file, t)
                .map_err(|_| ScriptError::Malformed("records"))?;
            data.push((t, d));
        }
        x.el("Data", at!["membercount" => 1], |x| {
            x.el("AddAction", at!["membercount" => data.len()], |x| {
                for (t, d) in &data {
                    let (tname, tuuid) = self.table(*t);
                    let tref = |x: &mut X| {
                        x.empty(
                            "BaseTableReference",
                            at!["id" => t, "name" => tname, "UUID" => tuuid],
                        )
                    };
                    let fc = self.fields.get(t);
                    x.el("Records", &[], |x| {
                        tref(x);
                        x.el("RowList", at!["membercount" => d.records.len()], |x| {
                            for (rid, rec) in &d.records {
                                x.el("Row", at!["id" => rid], |x| {
                                    for (fid, reps) in &rec.fields {
                                        let f = fc.and_then(|c| c.fields.get(&u32::from(*fid)));
                                        let def = f.and_then(|f| f.definition);
                                        let fieldtype = match def.and_then(|d| d.kind()) {
                                            Some(FieldKind::Calculation) => "Calculated",
                                            Some(FieldKind::Summary) => "Summary",
                                            _ => "Normal",
                                        };
                                        let datatype = match def.and_then(|d| d.data_type()) {
                                            Some(DataType::Container) => "Binary",
                                            Some(t) => t.word(),
                                            None => "",
                                        };
                                        for (rep, v) in reps {
                                            x.el("Cell", &[], |x| {
                                                x.el(
                                                    "FieldReference",
                                                    at![
                                                        "type" => fieldtype,
                                                        "datatype" => datatype,
                                                        "id" => fid,
                                                        "name" => f.map(|f| f.name.as_str()).unwrap_or_default(),
                                                        "repetition" => rep,
                                                        "UUID" => uuid_text(f.and_then(|f| f.uid.as_deref())),
                                                    ],
                                                    tref,
                                                );
                                                x.el("StyledText", &[], |x| x.cdata("Data", &[], v));
                                            });
                                        }
                                    }
                                });
                            }
                        });
                    });
                }
            });
        });
        Ok(())
    }
}

/// ADD-01 §2.4: an add-on's `template.xml` and `records_<lang>.xml` (the
/// same for every language) for `file`, every user-visible name replaced by
/// `id`'s string ID. `timestamp` is the root's `timestamp`. Returns
/// (template, records, the file's UUID) and the steps whose options are not
/// all in it, as [`save_as_xml_listing`] (the script by its string ID).
pub fn save_as_addon(
    file: &[u8],
    o: &Options<'_>,
    timestamp: &str,
    id: &mut dyn FnMut(AddonName<'_>) -> String,
) -> Result<(String, String, String, Vec<String>), ScriptError> {
    let ctx = addon_ctx(file, o, id)?;
    let uuid = tables::get(&ctx.m, vec![vec![0x17], vec![0x04], vec![0x01], vec![0x10]])
        .map(|v| uuid_text(Some(v)))
        .filter(|u| !u.is_empty())
        .unwrap_or_else(|| o.file_uuid.to_string());
    let root = addon_root(o, uuid.clone(), timestamp);
    let head = "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n";
    let mut t = X {
        s: head.into(),
        depth: 0,
    };
    t.el("FMAdd_on", &root, |x| ctx.addon_structure(x));
    let mut r = X {
        s: head.into(),
        depth: 0,
    };
    let mut res = Ok(());
    r.el("FMAdd_on", &root, |x| res = ctx.addon_records(x, file));
    res?;
    Ok((t.s, r.s, uuid, ctx.incomplete.take()))
}

/// The step *Save a Copy as XML* (code 3) to `dest` (🔸 its window and
/// destination storage are unknown: only a path, read as Save a Copy
/// As's); `code` is the error when there is no destination.
pub fn run_step(
    file: &[u8],
    path: &Path,
    dest: Option<&PathBuf>,
    code: u16,
    fs: &mut dyn FileSystem,
) -> u16 {
    let Some(dest) = dest else {
        return code;
    };
    let name = path
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or_default();
    let options = Options {
        file_name: name,
        ..Options::default()
    };
    match save_as_xml(file, &options) {
        Ok(xml) if fs.write(dest, xml.as_bytes()) => 0,
        Ok(_) => FILE_MISSING,
        Err(_) => COMMAND_INVALID,
    }
}

// ---------------------------------------------------------------- IO-08

/// IO-08: XML escaping as this module writes texts and attributes.
pub fn escape_text(v: &str) -> String {
    escape(v)
}

/// IO-08 §2.2: objects `ids` of `layout` (unknown ids left out) in IO-07's
/// `LayoutObject` children, in an `Object` element with IO-08 v1.1's
/// attributes (🔸 the clipboard's children of `Object` are not
/// specified, except a field object's: LAY-02 v1.15 §2.11.1), one element
/// per line,
/// indented by `depth` tabs.
pub fn layout_objects(
    file: &[u8],
    layout: u32,
    ids: &[u32],
    o: &Options<'_>,
    depth: usize,
) -> Result<String, ScriptError> {
    let mut ctx = addon_ctx(file, o, &mut |n| {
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
        .to_string()
    })?;
    ctx.clipboard = true;
    let Some(objs) = ctx.objects.get(&layout) else {
        return Ok(String::new());
    };
    let mut x = X {
        s: String::new(),
        depth,
    };
    // LAY-14 v1.2 §2.8: a container's members are written inside it
    // (a group's with bounds relative to it), not again at the top.
    // A popover is written inside its button (APP-09 v1.4 §2.9).
    let inner = |id: &u32| {
        let holder = objs.parent(*id).or_else(|| objs.button_of(*id));
        holder.is_some_and(|p| ids.contains(&p))
    };
    for o in ids
        .iter()
        .filter(|id| !inner(id))
        .filter_map(|id| objs.get(*id))
    {
        clip_object(&ctx, &mut x, layout, objs, o);
    }
    Ok(x.s)
}

/// One clipboard `Object`.
fn clip_object(ctx: &Ctx<'_>, x: &mut X, layout: u32, objs: &LayoutObjects, o: &Object) {
    if x.depth > MAX_DEPTH || !ctx.written.borrow_mut().insert(o.id) {
        return;
    }
    // LAY-06 v1.5 §2.5 (V20): `type`, `key` (the stored id),
    // `LabelKey`, `name` (named objects only), `flags` (signed 32-bit,
    // the XML form), `rotation` (tenths of a degree). v1.6: `LabelKey`
    // is field 51 (0 without), `rotation` the style's entry 613.
    let ty = match o.kind {
        layouts::OBJ_FIELD => "Field".to_string(),
        // LAY-14 v1.2 §2.8: a group on the clipboard.
        layouts::OBJ_GROUP => "GroupButton".to_string(),
        // APP-09 v1.4 §2.9 (🔸 the bar's, written alike).
        layouts::OBJ_POPOVER_BUTTON => "PopoverButton".to_string(),
        layouts::OBJ_BUTTON_BAR => "ButtonBar".to_string(),
        _ => object_type(o),
    };
    let flags = layouts::flags_from_xml(o.flags) as u32 as i32;
    // APP-13 v1.4 §2.6.2: a deleted label is none.
    let label = o.label_key().filter(|k| objs.get(*k).is_some());
    let mut attrs = vec![
        ("type", ty),
        ("key", o.id.to_string()),
        ("LabelKey", label.unwrap_or(0).to_string()),
    ];
    if let Some(n) = o.name.as_deref().filter(|n| !n.is_empty()) {
        attrs.push(("name", n.to_string()));
    }
    attrs.push(("flags", flags.to_string()));
    attrs.push(("rotation", o.rotation().to_string()));
    x.el("Object", &attrs, |x| {
        if o.field.is_some() {
            ctx.field_object(x, o);
        } else {
            ctx.object_content(x, layout, objs, o);
        }
        current_script(x, o);
    });
}

fn bounds(x: &mut X, o: &Object) {
    let b = o
        .bounds
        .map_or([0.0; 4], |b| [b.top, b.left, b.bottom, b.right]);
    x.empty(
        "Bounds",
        at!["top" => b[0], "left" => b[1], "bottom" => b[2], "right" => b[3]],
    );
}

/// Clipboard only: a Perform Script button's `<CurrentScript>` (LAY-02
/// v1.14 §2.5, X31), after the object's other children (🔸 its place).
fn current_script(x: &mut X, o: &Object) {
    let v = o
        .step
        .as_ref()
        .filter(|s| s.code == scripts::PERFORM_SCRIPT)
        .and_then(|s| CURRENT_SCRIPT.get(usize::from(s.param).checked_sub(1)?));
    if let Some(v) = v {
        x.empty("CurrentScript", at!["value" => v]);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn writer_form() {
        let mut x = X {
            s: String::new(),
            depth: 0,
        };
        x.el("A", at!["b" => "x\"<"], |x| {
            x.empty("TagList", &[]);
            x.cdata("Text", &[], "a]]>b");
        });
        assert_eq!(
            x.s,
            "<A b=\"x&quot;&lt;\">\n\t<TagList></TagList>\n\t<Text><![CDATA[a]]]]><![CDATA[>b]]></Text>\n</A>\n"
        );
    }

    #[test]
    fn uuid_and_hash() {
        let d8 = [
            0xCB, 0x1E, 0x1D, 0xA2, 0x3C, 0x9B, 0xD9, 0x4F, 0xAF, 0xA3, 0xE4, 0xB9, 0x14, 0x0A,
            0x87, 0x52,
        ];
        assert_eq!(uuid_text(Some(&d8)), "CB1E1DA2-3C9B-D94F-AFA3-E4B9140A8752");
        assert_eq!(uuid_text(Some(&d8[1..])), "");
        assert_eq!(element_hash(""), "D41D8CD98F00B204E9800998ECF8427E");
    }
}
