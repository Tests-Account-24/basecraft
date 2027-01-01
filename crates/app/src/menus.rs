//! The menu bar of a document window, as FileMaker's standard menus
//! (APP-01): one table per mode, built each frame from the app's state,
//! then drawn, and the command picked run.
//!
//! Browse and Preview: File, Edit, View, Insert, Format, Records,
//! Scripts, Tools, Window, Help. Find mode has Requests in place of
//! Records; Layout mode Layouts and Arrange. An item that does not apply
//! is greyed, never removed, and so is an item BaseCraft cannot do yet.

use eframe::egui;
use fmp12::security::Menus;
use fmstore::copies::CopyKind;

use crate::design::{Align, Then, Tool};
use crate::remote_ui::RemoteCommand;
use crate::spelling_ui::{self, Scope};
use crate::{
    App, DATA_VIEWER, Mode, View, container, custom_functions, debugger, editing,
    focus_tool_window, i18n, launch, prefs, security_ui, toolbar, workspace,
};

pub(crate) mod context;

/// State of the dialogs the menus open (`App::menus`).
#[derive(Default)]
pub struct State {
    /// File › Save a Copy As…: the type chosen and whether to open the
    /// copy, while the dialog is open.
    copy: Option<(CopyKind, bool)>,
    /// SCH-08: the file's custom menus and menu sets, read once by
    /// `fmstore::menus` (`None`: not read yet).
    pub(crate) custom: Option<CustomMenus>,
    /// Manage Custom Menus while open: the file with its changes.
    pub(crate) draft: Option<Vec<u8>>,
    /// The field being edited, kept while a menu is open (opening the
    /// menu takes the keyboard from it): Edit › Cut, Copy… act on it.
    pub(crate) field: Option<toolbar::Focus>,
    /// An Edit command for that field: the field gets the keyboard back
    /// at the start of the next frame (the click on the menu took it), and
    /// the command the frame after (`true`: the field has it back).
    edit: Option<(toolbar::Focus, Act, bool)>,
    /// Its selection when the menu opened (leaving the field clears it).
    pub(crate) selection: Option<egui::text::CCursorRange>,
    /// APP-11 §2.2: View › Formatting Bar shown.
    pub(crate) formatting_bar: bool,
    /// Layout mode's View › Show, for the session.
    pub(crate) show: crate::design::show::Show,
    /// SCH-08 v1.6 §2.10: the overriding shortcuts (key, modifiers) of
    /// the custom bar last built, with their commands.
    custom_keys: Vec<(u8, u8, Act)>,
    /// What the custom bar last built offers; `None`: the standard bar.
    offered: Option<Offered>,
    /// It has an item whose command is not known.
    unsure: bool,
}

/// The commands and shortcuts of a custom menu bar (SCH-08 §2.2).
struct Offered {
    acts: Vec<String>,
    keys: Vec<String>,
}

impl Offered {
    fn add(&mut self, nodes: &[Node]) {
        for n in nodes {
            match n {
                Node::Item(i) => {
                    self.acts.push(format!("{:?}", i.act));
                    self.keys.push(i.keys.clone());
                }
                Sep => {}
                Node::Sub { items, .. } | Node::Dyn(items) => self.add(items),
            }
        }
    }

    fn has(&self, act: &Act, keys: &str) -> bool {
        let act = format!("{act:?}");
        self.acts.contains(&act) || !keys.is_empty() && self.keys.iter().any(|k| k == keys)
    }
}

/// The item of `nodes` with one of the shortcuts `pressed`
/// ([`pressed_keys`]): the first enabled one, else the first.
fn with_keys<'a>(nodes: &'a [Node], pressed: &[String]) -> Option<&'a Item> {
    let mut first = None;
    for n in nodes {
        let found = match n {
            Node::Item(i) if pressed.contains(&in_order(i.shortcut)) => Some(i),
            Node::Item(_) | Sep => None,
            Node::Sub { items, .. } | Node::Dyn(items) => with_keys(items, pressed),
        };
        match found {
            Some(i) if i.on => return found,
            _ => first = first.or(found),
        }
    }
    first
}

/// An English shortcut with its modifiers in one order (the menus write
/// `Alt+Ctrl+Y` as FileMaker does).
fn in_order(k: &'static str) -> String {
    let (mods, key) = k.rsplit_once('+').unwrap_or(("", k));
    let on = ["Ctrl", "Alt", "Shift"].into_iter();
    let mut s: String = on
        .filter(|m| mods.split('+').any(|x| x == *m))
        .map(|m| format!("{m}+"))
        .collect();
    s.push_str(key);
    s
}

/// What [`pressed_keys`] has to know of the keyboard: whether it is a
/// Mac's, and whether something has the focus.
#[derive(Clone, Copy)]
struct Keyboard {
    mac: bool,
    typing: bool,
}

impl Keyboard {
    fn of(ctx: &egui::Context) -> Self {
        Self {
            mac: ctx.os().is_mac(),
            typing: ctx.memory(|m| m.focused().is_some()),
        }
    }
}

/// The English shortcuts (as [`in_order`] writes them) that the key press
/// `e` types, its modifiers exactly: Ctrl+Shift+L is not Ctrl+L. Empty for
/// a key that types text. egui gives a key it has no name for by its place
/// on a US keyboard, so FileMaker's `*`, `ù` and `$` are looked up there.
///
/// On a Mac Ctrl is Command, but for the record before or after: it is
/// Control and the arrow, as in Claris's list of Mac shortcuts. Command and
/// the arrow goes to an end of the text in a field, and to the record
/// before or after with no field entered (BaseCraft's own, FileMaker
/// scrolls the layout: macOS keeps Control and an arrow for Mission Control
/// unless told otherwise). Command and + or - zoom with no field entered: in
/// one, Command and - is today's date.
fn pressed_keys(e: &egui::Event, on: Keyboard) -> Vec<String> {
    use egui::Key;
    let egui::Event::Key {
        key,
        pressed: true,
        modifiers: m,
        ..
    } = e
    else {
        return Vec::new();
    };
    let name = match key {
        Key::ArrowUp => "Up",
        Key::ArrowDown => "Down",
        Key::ArrowLeft => "Left",
        Key::ArrowRight => "Right",
        Key::Equals => "=",
        Key::Plus if on.mac && on.typing => return Vec::new(),
        Key::Minus if on.mac && !on.typing => "Minus",
        Key::Minus => "-",
        Key::Semicolon => ";",
        Key::Quote => "'",
        Key::Period => ".",
        Key::Comma => ",",
        k => k.name(),
    };
    let function = name.len() > 1 && name.starts_with('F') && name[1..].parse::<u8>().is_ok();
    let step = matches!(key, Key::ArrowUp | Key::ArrowDown) && !m.alt && !m.shift;
    let ctrl = match on.mac {
        true if m.ctrl => step && !m.command,
        true if step => m.command && !on.typing,
        _ => m.command,
    };
    if !ctrl && (!function || m.command || m.ctrl) {
        return Vec::new();
    }
    // (The numeric keypad's + needs no Shift.)
    let shift = m.shift || on.mac && *key == Key::Plus;
    let on = [(ctrl, "Ctrl+"), (m.alt, "Alt+"), (shift, "Shift+")];
    let mods: String = on.iter().filter(|x| x.0).map(|x| x.1).collect();
    let mut v = vec![format!("{mods}{name}")];
    if ctrl && !m.alt {
        let also = match (i18n::french(), key, m.shift) {
            // A French keyboard's `$`, `*` and `ù` keys; `;` and `?` are
            // the shifted `.` and `,`.
            (true, Key::CloseBracket, false) => "Ctrl+-",
            (true, Key::CloseBracket, true) => "Ctrl+Shift+$",
            (true, Key::Backslash, false) => "Ctrl+*",
            (true, Key::Backslash, true) => "Ctrl+'",
            (true, Key::Quote, true) => "Ctrl+Shift+ù",
            (true, Key::Semicolon, true) => "Ctrl+Shift+.",
            (true, Key::Questionmark, true) => "Ctrl+Shift+,",
            // 🔸 The same characters, or places, on a US one.
            (false, Key::Num8, true) => "Ctrl+*",
            (false, Key::Quote, true) => "Ctrl+Shift+ù",
            (false, Key::Num4, true) => "Ctrl+Shift+$",
            _ => return v,
        };
        v.push(also.into());
    }
    v
}

/// The items of `nodes`, the sub-menus' included.
fn items(nodes: &[Node]) -> Vec<&Item> {
    let mut all = Vec::new();
    for n in nodes {
        match n {
            Node::Item(i) => all.push(i),
            Sep => {}
            Node::Sub { items: v, .. } | Node::Dyn(v) => all.extend(items(v)),
        }
    }
    all
}

impl State {
    /// Field `f` gets the keyboard back next frame, with
    /// [`Self::selection`] (after a Format command).
    pub(crate) fn refocus(&mut self, f: toolbar::Focus) {
        self.edit = Some((f, Act::None, false));
    }
}

/// One menu of the bar.
pub struct Menu {
    pub label: String,
    pub items: Vec<Node>,
}

pub enum Node {
    Item(Item),
    Sep,
    Sub {
        label: String,
        on: bool,
        items: Vec<Node>,
    },
    /// A list that depends on the file or the session (layouts, scripts,
    /// windows…), FileMaker's dynamic lists.
    Dyn(Vec<Node>),
}

pub struct Item {
    pub label: String,
    /// The shortcut, as shown after the label.
    pub keys: String,
    /// Its English form ([`with_keys`]); none for a custom menu's item.
    shortcut: &'static str,
    pub on: bool,
    pub checked: bool,
    pub(crate) act: Act,
}

/// What a menu item does.
#[derive(Clone, Debug)]
pub(crate) enum Act {
    /// Nothing (the item stays as it is, as a checked radio item).
    None,
    Launch(launch::Tab),
    AddFavorite,
    Remote(RemoteCommand),
    Open,
    Close,
    Save,
    /// File › Open Recent (desktop only).
    #[cfg_attr(target_arch = "wasm32", allow(dead_code))]
    OpenPath(String),
    #[cfg_attr(target_arch = "wasm32", allow(dead_code))]
    ClearRecent,
    ManageDatabase,
    /// File › Manage › Containers… (REC-08 v1.6 §2.7).
    Containers,
    /// File › Manage › Themes… (LAY-04 v1.3 §2.8).
    ManageThemes,
    ManageLayouts,
    PartSetup,
    TabSetup,
    SlideSetup,
    ButtonSetup,
    /// Format › Popover Button Setup (the Inspector's popover settings).
    PopoverSetup,
    /// Format › Show Popover (APP-09 v1.4 §2.10).
    ShowPopover,
    /// Format › Button Bar Setup (the Inspector's button bar settings).
    ButtonBarSetup,
    Security,
    ValueLists,
    CustomFunctions,
    /// SCH-08: *Gérer les menus personnalisés*.
    CustomMenus,
    /// SCH-08 v1.6 §2.11: *Outils › Menus personnalisés › <set>*.
    InstallMenuSet(u32),
    /// SCH-08 v1.8 §2.13: a custom menu item's action, one script step.
    ItemStep(Box<fmp12::scripts::Step>),
    DataSources,
    Print,
    PrintSetup,
    ImportFile,
    ImportFolder,
    ImportXml,
    ImportOdbc,
    Export,
    SaveAs {
        excel: bool,
    },
    SaveCopy,
    Recover,
    Exit,
    Undo,
    Redo,
    Cut,
    Copy,
    /// APP-10 §2.2: *Copier enregistrement*, the record's context menu.
    CopyRecord,
    /// APP-10 §2.3: *Copier requête*, the request's context menu.
    CopyRequest,
    Paste,
    Clear,
    Duplicate,
    SelectAll,
    FindReplace,
    FindAgain,
    ReplaceFindAgain,
    FindSelected,
    ExportField,
    /// Edit › Spelling (LOC-03).
    Spell(Scope),
    Dictionaries,
    UserDictionary,
    FileOptions,
    ChangePassword,
    Preferences,
    Mode(Mode),
    GoLayout(usize),
    SetView(View),
    Toolbar,
    /// View › Show: the switch at this index of [`crate::design::show::Show`].
    Show(usize),
    Customize,
    /// `None`: actual size; `Some(true)`: zoom in.
    Zoom(Option<bool>),
    FitWidth,
    Rulers,
    Grid,
    Snap,
    Inspector,
    NewInspector,
    AccessibilityInspector,
    /// View › Objects › Fields, Objects or Add-ons Tab (0, 1, 2).
    ObjectsTab(u8),
    InsertContainer,
    InsertNow(&'static str),
    FromIndex,
    LastVisited,
    Tool(Tool),
    /// APP-09 v1.1 §2.5: Insert › Popover Button / Button Bar, at once.
    InsertAtOnce(Tool),
    Part,
    /// LAY-09 v1.4, v1.8 (P10): Insert › a symbol (`SYM_*`), nothing
    /// selected.
    Symbol(u32),
    /// LAY-09 v1.8 (P10): Insert › Merge Variable, nothing selected.
    MergeVariable,
    /// LAY-13 §2.1: Insert › Field/Control › item (`design::CONTROLS`).
    InsertControl(usize),
    /// LAY-13 §2.2: Insert › Picture… in Layout mode.
    LayoutPicture,
    /// LAY-09 v1.10 §2.1.1: Insert › Merge Field… in Layout mode.
    MergeField,
    /// LAY-09 v1.8 (P10), v1.11 §2.1.2: Insert › Current Date / Time /
    /// User Name in Layout mode (the `Get` parameter): fixed text.
    LayoutNow(&'static str),
    /// LAY-09 v1.11 §2.1.3: Insert › Other Symbol… in Layout mode.
    OtherSymbol,
    /// LAY-09 v1.11 §2.1.4: Insert › Layout Calculation…
    LayoutCalc,
    /// LAY-14 v1.1 §2.7: Insert › Graphic Object › Text: the text tool
    /// with an insertion point at the last click.
    InsertText,
    /// APP-10 v1.1 §2.7: *Elément* on part `n` (a part label's menu).
    EditPart(usize),
    WebSetup,
    PortalSetup,
    ChartSetup,
    ChangeTheme,
    Conditional,
    /// SCR-04: Format › Set Script Triggers… for the object selected.
    SetTriggers,
    NewRecord,
    DuplicateRecord,
    Delete {
        all: bool,
    },
    Step {
        next: bool,
    },
    GoTo,
    ShowAll,
    ShowOmitted,
    Omit,
    OmitMultiple,
    ModifyLastFind,
    SaveFind,
    /// FND-08: a saved or recent find, by its entry id.
    RunFind(u32),
    EditSavedFinds,
    ClearRecentFinds,
    /// FND-08 §2.6: a text of the Quick Find history.
    QuickFind(String),
    ClearQuickFinds,
    Sort,
    Unsort,
    Replace,
    Relookup,
    Revert,
    NewRequest,
    /// APP-13 §2.2: the « Numéro » dialog for a layout or a request.
    GoNumber(crate::browse::GoTo),
    /// APP-13 §2.3: Requests › Revert Request…
    RevertRequest,
    DuplicateRequest,
    DeleteRequest,
    FindShowAll,
    PerformFind,
    Constrain,
    Extend,
    NewLayout,
    DuplicateLayout,
    DeleteLayout,
    LayoutStep {
        next: bool,
    },
    LayoutSetup,
    TabOrder,
    SaveLayout,
    RevertLayout,
    Group,
    Ungroup,
    /// LAY-14 §2.3.
    AddToGroup,
    RemoveFromGroup,
    /// LAY-14 §2.1: Insert › Graphic Object, a shape of this kind.
    InsertShape(u64),
    /// LAY-14 §2.4.
    CopyStyle,
    PasteStyle,
    RevertStyle,
    FormatPainter,
    /// APP-15 v1.1 §2.7.1: Format › Orientation (`true`: vertical).
    Orientation(bool),
    /// LAY-14 §2.5, §2.6; v1.2 §2.8: Snap to Guides, Dynamic Guides.
    ShowGuides,
    SnapGuides,
    DynamicGuides,
    PageBreaks,
    Lock(bool),
    /// Arrange › Rotate (LAY-06 v1.7).
    Rotate,
    Order {
        front: bool,
        all_the_way: bool,
    },
    Align(Align),
    Distribute {
        horizontal: bool,
    },
    ResizeTo(bool, bool, bool),
    Workspace,
    RunScript(u32),
    Debugger,
    /// Tools › Debugging Controls: go on from a breakpoint (`None`: halt).
    DebugGo(Option<script::Stepping>),
    /// The other Debugging Controls.
    Debug(debugger::DebugCmd),
    PauseOnError,
    DataViewer,
    SaveXml,
    DeveloperUtilities,
    CreateAddon,
    Addons,
    NewWindow,
    /// APP-13 §2.1: Window › Hide Window, Show Window › a hidden window.
    HideWindow,
    ShowWindow(String),
    Minimize,
    ArrangeWindows(u16),
    PickWindow(usize),
    /// APP-10: the field right-clicked sorted (`true`: descending), as
    /// Table view's column header does.
    SortBy(u32, bool),
    /// APP-10 §2.1: *Trier par liste de valeurs* › this list.
    SortByList(u32, u32),
    /// APP-10 §2.1: find, constrain or extend from the field's value.
    MatchField(fmp12::scripts::FieldRef, u16),
    /// APP-10: Find mode's Insert › Operators.
    Operator(&'static str),
    /// APP-10: a spelling suggestion replaces the selection's word;
    /// *Ignorer tout*, *Enregistrer* for that word.
    SpellPick(String),
    SpellIgnore(String),
    SpellLearn(String),
    /// APP-10: Specify Field for the field object selected.
    SpecifyField,
    /// APP-11: a Format command on the field entered.
    Fmt(crate::textstyle::Fmt),
    /// APP-11 §2.2: View › Formatting Bar.
    FormattingBar,
    /// APP-15 §2.6: View › Ruler (Browse and Find mode).
    Ruler,
    /// APP-15 §2.7: Format › Text Color › Other Color…
    OtherColor,
    /// Format › Size › Other…, or (`true`) Line Spacing › Other….
    OtherNumber(bool),
    /// Format › Use System Formats (LOC-01 §2.3 item 3).
    UseSystemFormats,
    /// APP-15 §2.2: a Help item's web page; Help › About.
    Help(&'static str),
    About,
    /// APP-15 §2.3, §2.4: Snapshot Link…, Send › Mail…
    Snapshot,
    Mail,
    /// APP-15 §2.1: Tools › Database Design Report…
    Ddr,
}

/// `fr` in French, `en` in English.
fn l(fr: &str, en: &str) -> String {
    if i18n::french() { fr } else { en }.to_string()
}

/// A shortcut as shown: `en` is the English form; in French Shift is Maj,
/// the arrows and Delete and Enter have their French names, and a few
/// keys are where a French keyboard has them (APP-01 annexes).
fn keys(en: &str) -> String {
    if !i18n::french() {
        return en.to_string();
    }
    let en = match en {
        "Ctrl+-" => "Ctrl+$",
        "Ctrl+'" => "Ctrl+Shift+*",
        "Ctrl+Shift+." => "Ctrl+Shift+;",
        k => k,
    };
    en.split('+')
        .map(|k| match k {
            "Shift" => "Maj",
            "Del" => "Suppr",
            "Enter" => "Entrée",
            "Up" => "Haut",
            "Down" => "Bas",
            "Left" => "Gauche",
            "Right" => "Droite",
            k => k,
        })
        .collect::<Vec<_>>()
        .join("+")
}

/// The shortcut `shown` as the system's own menus write it.
pub(crate) fn shown_keys(ctx: &egui::Context, shown: &str) -> String {
    match ctx.os().is_mac() {
        true => mac_keys(shown),
        false => shown.to_string(),
    }
}

/// The shortcut `shown` as a Mac writes it: in symbols, with Command, last,
/// where the others have Ctrl.
pub(crate) fn mac_keys(shown: &str) -> String {
    const SYMBOLS: [(&str, &str); 8] = [
        ("Up", "↑"),
        ("Down", "↓"),
        ("Left", "←"),
        ("Right", "→"),
        ("Del", "⌫"),
        ("Enter", "↩"),
        ("Plus", "+"),
        ("Minus", "-"),
    ];
    let mut held: Vec<&str> = shown.split('+').collect();
    let key = held.pop().unwrap_or_default();
    let symbol = SYMBOLS.iter().find(|s| key == keys(s.0));
    let key = symbol.map_or(key, |s| s.1);
    // [`pressed_keys`]: Control itself with these two.
    let ctrl = match key {
        "↑" | "↓" if held == ["Ctrl"] => "⌃",
        _ => "⌘",
    };
    let on = |k: &str, symbol: &'static str| match held.contains(&keys(k).as_str()) {
        true => symbol,
        false => "",
    };
    [on("Alt", "⌥"), on("Shift", "⇧"), on("Ctrl", ctrl), key].concat()
}

/// On a Mac, egui's own ⌘+ and ⌘- are off: they zoom the menus and the
/// dialogs too, not the layout alone ([`mac_items`]).
pub(crate) fn mac_zoom(ctx: &egui::Context) {
    if ctx.os().is_mac() {
        ctx.options_mut(|o| o.zoom_with_keyboard = false);
    }
}

/// On a Mac, the items of `nodes` that have another shortcut there, in
/// Claris's list, get it: written as the rest are, with Ctrl for Command.
/// (A custom item's own stays.)
fn mac_items(ctx: &egui::Context, nodes: &mut [Node]) {
    if !ctx.os().is_mac() {
        return;
    }
    for n in nodes {
        let i = match n {
            Node::Item(i) => i,
            Node::Sub { items, .. } | Node::Dyn(items) => {
                mac_items(ctx, items);
                continue;
            }
            Sep => continue,
        };
        let (elsewhere, mac) = match i.act {
            Act::Preferences => ("", "Ctrl+,"),
            Act::Minimize => ("", "Ctrl+M"),
            Act::MergeField => ("Ctrl+M", "Ctrl+Alt+M"),
            Act::Zoom(Some(true)) => ("F3", "Ctrl+Shift+Plus"),
            Act::Zoom(Some(false)) => ("Shift+F3", "Ctrl+Minus"),
            _ => continue,
        };
        if i.keys == keys(elsewhere) {
            (i.shortcut, i.keys) = (mac, keys(mac));
        }
    }
}

fn item(label: String, k: &'static str, on: bool, act: Act) -> Node {
    Node::Item(Item {
        label,
        keys: keys(k),
        shortcut: k,
        on,
        checked: false,
        act,
    })
}

/// An item in French and English.
fn it(fr: &str, en: &str, k: &'static str, on: bool, act: Act) -> Node {
    item(l(fr, en), k, on, act)
}

/// An item BaseCraft cannot do yet: greyed.
fn grey(fr: &str, en: &str, k: &'static str) -> Node {
    it(fr, en, k, false, Act::None)
}

fn checked(mut n: Node, c: bool) -> Node {
    if let Node::Item(i) = &mut n {
        i.checked = c;
    }
    n
}

fn sub(fr: &str, en: &str, items: Vec<Node>) -> Node {
    sub_on(fr, en, true, items)
}

fn sub_on(fr: &str, en: &str, on: bool, items: Vec<Node>) -> Node {
    Node::Sub {
        label: l(fr, en),
        on,
        items,
    }
}

/// The custom menus and the menu sets of a file, by id (SCH-08).
pub(crate) type CustomMenus = (
    std::collections::BTreeMap<u32, fmstore::menus::Menu>,
    std::collections::BTreeMap<u32, fmstore::menus::MenuSet>,
);

fn menu(fr: &str, en: &str, items: Vec<Node>) -> Menu {
    Menu {
        label: l(fr, en),
        items,
    }
}

use Node::Sep;

/// Draws `nodes` in a menu; the item clicked goes to `act`. Separators
/// next to each other, or first or last, are drawn once or not at all
/// (the model keeps them where FileMaker has them).
fn draw(ui: &mut egui::Ui, nodes: &[Node], act: &mut Option<Act>) {
    draw_in(ui, nodes, act, &mut false, &mut false);
}

fn draw_in(
    ui: &mut egui::Ui,
    nodes: &[Node],
    act: &mut Option<Act>,
    gap: &mut bool,
    any: &mut bool,
) {
    // APP-11: Format › Text Color's swatches (items without a label) as
    // a grid of colours, before the rest.
    let swatch = |n: &Node| match n {
        Node::Item(i) if i.label.is_empty() => match &i.act {
            Act::Fmt(crate::textstyle::Fmt::Color(c)) => Some((*c, i.on)),
            _ => None,
        },
        _ => None,
    };
    let colors: Vec<[u8; 3]> = nodes.iter().filter_map(swatch).map(|s| s.0).collect();
    if let Some((_, on)) = nodes.iter().find_map(swatch) {
        ui.add_enabled_ui(on, |ui| {
            if let Some(c) = crate::textstyle::swatches(ui, &colors) {
                *act = Some(Act::Fmt(crate::textstyle::Fmt::Color(c)));
                ui.close();
            }
        });
        *any = true;
    }
    for n in nodes.iter().filter(|n| swatch(n).is_none()) {
        match n {
            Sep => *gap = *any,
            Node::Dyn(v) => draw_in(ui, v, act, gap, any),
            Node::Item(i) => {
                if std::mem::take(gap) {
                    ui.separator();
                }
                *any = true;
                let mut b = egui::Button::new(i.label.as_str()).selected(i.checked);
                if !i.keys.is_empty() {
                    b = b.shortcut_text(shown_keys(ui.ctx(), &i.keys));
                }
                if ui.add_enabled(i.on, b).clicked() {
                    *act = Some(i.act.clone());
                    ui.close();
                }
            }
            Node::Sub { label, on, items } => {
                if std::mem::take(gap) {
                    ui.separator();
                }
                *any = true;
                ui.add_enabled_ui(*on, |ui| {
                    ui.menu_button(label.as_str(), |ui| draw(ui, items, act))
                });
            }
        }
    }
}

/// Whether « Available menu commands » (SEC-02 §2.2) keeps `a`. Claris help,
/// « Editing other privileges »: *Minimum* keeps opening, closing and
/// creating files, switching windows, running scripts, Help and Settings;
/// *Editing only* the basic editing commands too. MNU-D1 R18: moving from
/// record to record stays with both, reverting and inserting the date, the
/// time and the user's name with *Editing only*.
/// 🔸 The exact lists were not observed. Save (BaseCraft's own) and Exit
/// stay, or work would be lost.
fn kept(menus: Menus, a: &Act) -> bool {
    match a {
        _ if menus == Menus::All => true,
        Act::Undo
        | Act::Redo
        | Act::Cut
        | Act::Copy
        | Act::Paste
        | Act::Clear
        | Act::SelectAll
        | Act::Revert
        | Act::RevertRequest
        | Act::Remote(RemoteCommand::Refresh)
        | Act::InsertNow(_) => menus == Menus::EditingOnly,
        Act::None
        | Act::Step { .. }
        | Act::GoTo
        | Act::GoNumber(crate::browse::GoTo::Record | crate::browse::GoTo::Request)
        | Act::Launch(_)
        | Act::AddFavorite
        | Act::Remote(RemoteCommand::Open)
        | Act::Open
        | Act::OpenPath(_)
        | Act::ClearRecent
        | Act::Close
        | Act::Save
        | Act::Exit
        | Act::PickWindow(_)
        | Act::ShowWindow(_)
        | Act::RunScript(_)
        | Act::Help(_)
        | Act::About
        | Act::Preferences => true,
        // 🔸 A custom item that runs a script, as the Scripts menu's do;
        // another step is a command of its own.
        Act::ItemStep(s) => s.id == fmp12::scripts::id::PERFORM_SCRIPT,
        _ => false,
    }
}

/// Greys the items whose command `may` refuses ([`App::may_do`]).
fn limit(may: &dyn Fn(&Act) -> bool, nodes: &mut [Node]) {
    for n in nodes {
        match n {
            Node::Item(i) => i.on &= may(&i.act),
            Sep => {}
            Node::Sub { items, .. } | Node::Dyn(items) => limit(may, items),
        }
    }
}

/// The commands of the View, Layouts and Arrange menus that have a shortcut
/// of their own in Layout mode.
fn layout_shortcut(a: &Act) -> bool {
    matches!(
        a,
        Act::Rulers
            | Act::Grid
            | Act::Snap
            | Act::ShowGuides
            | Act::SnapGuides
            | Act::DynamicGuides
            | Act::Toolbar
            | Act::ObjectsTab(_)
            | Act::Inspector
            | Act::Zoom(_)
            | Act::NewLayout
            | Act::DeleteLayout
            | Act::LayoutStep { .. }
            | Act::SaveLayout
            | Act::Group
            | Act::Ungroup
            | Act::AddToGroup
            | Act::RemoveFromGroup
            | Act::Lock(_)
            | Act::Order { .. }
            | Act::Rotate
            | Act::Align(_)
    )
}

impl App {
    /// « Available menu commands » of the account logged in.
    fn menus_allowed(&self) -> Menus {
        self.doc.as_ref().map_or(Menus::All, |d| d.db.menus())
    }

    /// Whether every menu command is available: the toolbars' buttons for
    /// the others are greyed too.
    pub(crate) fn all_menus(&self) -> bool {
        self.menus_allowed() == Menus::All
    }

    /// Whether command `a` can be chosen: the account's menus keep it
    /// ([`kept`]) and a paused script leaves it to the user. Every way to a
    /// command asks here: the menus, a Mac's own, the shortcuts and the
    /// toolbar.
    pub(crate) fn may_do(&self, a: &Act) -> bool {
        kept(self.menus_allowed(), a) && self.pause_allows(a)
    }

    /// Whether the user has command `a` while a script is paused (MNU-D1
    /// R18, R19); no script paused, he does.
    // ponytail: saved finds, Quick Find and the sorts and finds of a
    // field's own menu are taken for finds and sorts; MNU-D1 does not name
    // them.
    pub(crate) fn pause_allows(&self, a: &Act) -> bool {
        if !self.paused() {
            return true;
        }
        match a {
            Act::NewRecord
            | Act::DuplicateRecord
            | Act::Delete { .. }
            | Act::ShowAll
            | Act::FindShowAll
            | Act::ShowOmitted
            | Act::Omit
            | Act::OmitMultiple
            | Act::RunFind(_)
            | Act::QuickFind(_)
            | Act::MatchField(..)
            | Act::Sort
            | Act::SortBy(..)
            | Act::SortByList(..)
            | Act::Unsort
            | Act::Replace
            | Act::Relookup
            | Act::PerformFind
            | Act::Constrain
            | Act::Extend
            | Act::SetView(_)
            | Act::Export
            | Act::ImportFile
            | Act::ImportFolder
            | Act::ImportXml
            | Act::ImportOdbc
            // LAY-D13 R15.
            | Act::SaveXml
            | Act::Ddr
            | Act::DeveloperUtilities => false,
            // The whole record or request; Preview's page stays.
            Act::Copy | Act::CopyRecord | Act::CopyRequest => {
                self.mode() == Mode::Preview || self.menu_state.field.is_some()
            }
            Act::Mode(_) => (self.engine.as_ref()).is_some_and(|e| e.session.user_abort),
            _ => true,
        }
    }

    /// The shortcuts of commands the account's menus leave out do nothing.
    /// What a text field does by itself with a key stays.
    pub(crate) fn drop_refused_keys(&self, ctx: &egui::Context) {
        use egui::Key;
        if self.all_menus() {
            return;
        }
        let edits = self.menus_allowed() == Menus::EditingOnly;
        ctx.input_mut(|i| {
            i.events.retain(|e| {
                let egui::Event::Key {
                    key,
                    pressed: true,
                    modifiers: m,
                    ..
                } = e
                else {
                    return true;
                };
                match key {
                    Key::F3 => false,
                    // Insert › Current Date…, From Last Visited Record;
                    // Records › Replace Field Contents.
                    Key::Minus | Key::Semicolon if edits => true,
                    Key::Minus | Key::Semicolon | Key::Equals | Key::Quote => !m.command,
                    Key::N | Key::R if edits && m.shift => true,
                    // Open, Favorites, Hosts, Open Quickly, Close, Exit.
                    Key::O | Key::K | Key::W | Key::Q => true,
                    // The field's own; Spelling has Ctrl+Shift+Y.
                    Key::A | Key::C | Key::V | Key::X | Key::Z => true,
                    Key::Y => !m.shift || !m.command,
                    k => !m.command || k.name().len() > 1,
                }
            });
        });
    }

    /// Whether the status toolbar's button `name` is on: its command can be
    /// chosen ([`Self::may_do`]), and the custom menu set shown, if any, has
    /// it (SCH-08 §2.2).
    pub(crate) fn offers(&self, name: &str) -> bool {
        let (act, keys) = match name {
            "Show All" => (Act::ShowAll, "Ctrl+J"),
            "New Record" => (Act::NewRecord, "Ctrl+N"),
            "Delete Record" => (Act::Delete { all: false }, "Ctrl+E"),
            "Find" => (Act::Mode(Mode::Find), "Ctrl+F"),
            "Sort" => (Act::Sort, "Ctrl+S"),
            "Preview" => (Act::Mode(Mode::Preview), "Ctrl+U"),
            "Edit Layout" => (Act::Mode(Mode::Layout), "Ctrl+L"),
            "Next" => (Act::Step { next: true }, "Ctrl+Down"),
            "Previous" => (Act::Step { next: false }, "Ctrl+Up"),
            // Sharing has no command here.
            _ => (Act::None, "-"),
        };
        let o = self.menu_state.offered.as_ref();
        (name == "Share" || self.may_do(&act))
            && o.is_none_or(|o| !matches!(act, Act::None) && o.has(&act, &self::keys(keys)))
    }

    /// The shortcuts of Print and of the View and Records (or Requests)
    /// menus' commands that the custom menu set leaves out do nothing. 🔸
    /// The file's and the edited field's own (Open, Close, Exit, Copy…) stay.
    pub(crate) fn drop_unoffered_keys(&mut self, ctx: &egui::Context) {
        let board = Keyboard::of(ctx);
        if self.menu_set_now() <= fmstore::menus::STANDARD_SET
            || !ctx.input(|i| i.events.iter().any(|e| !pressed_keys(e, board).is_empty()))
        {
            return;
        }
        // This window's, not the one last drawn.
        self.whole_menu_bar(ctx);
        let Some(o) = &self.menu_state.offered else {
            return;
        };
        let mut own = self.view_menu();
        own.extend(match self.mode() {
            Mode::Find => self.requests_menu(),
            _ => self.records_menu(),
        });
        let print = |n: &Node| matches!(n, Node::Item(i) if matches!(i.act, Act::Print));
        own.extend(self.file_menu().into_iter().filter(print));
        mac_items(ctx, &mut own);
        // The way back to Browse stays: no menu of the set may be there in
        // this mode, the standard ones included.
        let back = |a: &Act| matches!(a, Act::Mode(Mode::Browse));
        let off = |keys: &[String]| {
            with_keys(&own, keys).is_some_and(|i| !back(&i.act) && !o.has(&i.act, &i.keys))
        };
        ctx.input_mut(|i| i.events.retain(|e| !off(&pressed_keys(e, board))));
    }

    /// The shortcuts shown in the standard menus of the mode (APP-01): each
    /// runs its item, as a click does, and nothing where it is greyed. A
    /// custom set's own keys and what it leaves out came before this.
    /// `true` when it was Close: the window drawn may be another one now.
    pub(crate) fn menu_keys(&mut self, ctx: &egui::Context) -> bool {
        if self.designer.as_ref().is_some_and(|ds| ds.asking()) {
            return false;
        }
        let board = Keyboard::of(ctx);
        let hits: Vec<Vec<String>> = ctx.input(|i| {
            let mut v: Vec<_> = i.events.iter().map(|e| pressed_keys(e, board)).collect();
            v.retain(|k| !k.is_empty());
            v.dedup();
            v
        });
        for hit in hits {
            let bar = self.standard_bar(ctx);
            let menus: Vec<Node> = bar.into_iter().map(|m| Node::Dyn(m.items)).collect();
            let Some(i) = with_keys(&menus, &hit) else {
                continue;
            };
            // [`Self::layout_menu_keys`] left it: a text box's arrow.
            if self.mode() == Mode::Layout && layout_shortcut(&i.act) {
                continue;
            }
            // The edited text's, and the layout objects' (`Designer::keys`).
            if matches!(
                i.act,
                Act::Undo
                    | Act::Redo
                    | Act::Cut
                    | Act::Copy
                    | Act::Paste
                    | Act::Clear
                    | Act::SelectAll
                    | Act::Duplicate
            ) {
                continue;
            }
            // Greyed or not, the key is the command's.
            ctx.input_mut(|i| i.events.retain(|e| pressed_keys(e, board) != hit));
            // While a script waits, its window takes no command of its own;
            // a paused one's takes those its menus have.
            let waits = self.active.is_some()
                && !self.paused()
                && !matches!(
                    i.act,
                    Act::DebugGo(_)
                        | Act::Debug(_)
                        | Act::Open
                        | Act::Launch(_)
                        | Act::Remote(_)
                        | Act::Exit
                        | Act::Close
                        | Act::Workspace
                        | Act::ManageDatabase
                        | Act::ManageLayouts
                        | Act::Mode(Mode::Layout)
                );
            // At the first and the last record, the key still commits.
            let ends = matches!(i.act, Act::Step { .. })
                && self.mode() == Mode::Browse
                && self.current_record().is_some();
            if !(i.on || ends) || waits {
                continue;
            }
            match &i.act {
                // Back to Browse from Layout mode, by the same key.
                Act::Mode(Mode::Layout) if self.mode() == Mode::Layout => {
                    self.leave_layout(Then::Exit);
                }
                a => {
                    let close = matches!(a, Act::Close);
                    self.run_menu(ctx, a.clone());
                    if close {
                        return true;
                    }
                }
            }
        }
        false
    }

    /// APP-01 §2.3: a shortcut the menus show for a command of Layout mode
    /// ([`layout_shortcut`]) runs it; `true` when one was pressed. Of two
    /// items with the same shortcut, the first available takes it. A greyed
    /// one does nothing, or Bring Forward's would open Find/Replace.
    pub(crate) fn layout_menu_keys(&mut self, ctx: &egui::Context) -> bool {
        let ready = self.designer.as_ref().is_some_and(|ds| !ds.asking());
        if !ready || self.active.is_some() {
            return false;
        }
        // The arrows are a text box's while it has the keyboard.
        let board = Keyboard::of(ctx);
        let arrow = |k: &str| {
            ["Up", "Down", "Left", "Right"]
                .iter()
                .any(|a| k.ends_with(a))
        };
        let pressed: Vec<(egui::Event, String)> = ctx.input(|i| {
            let keys =
                |e: &egui::Event| Some((e.clone(), pressed_keys(e, board).into_iter().next()?));
            i.events.iter().filter_map(keys).collect()
        });
        if pressed.is_empty() {
            return false;
        }
        let bar = self.menu_bar_model(ctx);
        let all: Vec<&Item> = bar.iter().flat_map(|m| items(&m.items)).collect();
        let hit = pressed.iter().find_map(|(e, k)| {
            let k = (!board.typing || !arrow(k)).then_some(k)?;
            let same: Vec<&&Item> = (all.iter())
                .filter(|i| in_order(i.shortcut) == *k)
                .collect();
            let i = (same.iter().find(|i| i.on))
                .or_else(|| same.iter().find(|i| layout_shortcut(&i.act)))
                .filter(|i| layout_shortcut(&i.act))?;
            Some((e, i.on.then(|| i.act.clone())))
        });
        let Some((e, act)) = hit else {
            return false;
        };
        ctx.input_mut(|i| i.events.retain(|x| x != e));
        if let Some(a) = act {
            self.run_menu(ctx, a);
        }
        true
    }

    /// The menus, in the menu bar or in the ☰ button of phone mode.
    pub(crate) fn menus(&mut self, ui: &mut egui::Ui) {
        let ctx = ui.ctx().clone();
        let bar = self.menu_bar_model(&ctx);
        let mut act = None;
        for m in &bar {
            ui.menu_button(m.label.as_str(), |ui| draw(ui, &m.items, &mut act));
        }
        if let Some(a) = act {
            self.run_menu(&ctx, a);
        }
    }

    /// The menus in the Mac's menu bar, in place of the window's.
    #[cfg(target_os = "macos")]
    pub(crate) fn mac_menus(&mut self, ui: &egui::Ui) {
        fn off(nodes: &mut [Node]) {
            for n in nodes {
                match n {
                    Node::Item(i) => i.on = false,
                    Node::Sub { items, .. } | Node::Dyn(items) => off(items),
                    Sep => {}
                }
            }
        }
        let ctx = ui.ctx().clone();
        let mut bar = self.menu_bar_model(&ctx);
        // A dialog waits for its answer: the window's menus do not work.
        if !ui.is_enabled() || ctx.memory(|m| m.top_modal_layer().is_some()) {
            bar.iter_mut().for_each(|m| off(&mut m.items));
        }
        if let Some(a) = crate::mac::menus(&ctx, bar) {
            self.run_menu(&ctx, a);
        }
    }

    /// The menu bar of the current mode (APP-01 §2.1).
    pub(crate) fn menu_bar_model(&mut self, ctx: &egui::Context) -> Vec<Menu> {
        let mut bar = self.whole_menu_bar(ctx);
        for m in &mut bar {
            limit(&|a| self.may_do(a), &mut m.items);
        }
        bar
    }

    fn whole_menu_bar(&mut self, ctx: &egui::Context) -> Vec<Menu> {
        self.menu_state.custom_keys.clear();
        self.menu_state.unsure = false;
        self.menu_state.offered = None;
        if let Some(mut bar) = self.custom_bar(ctx) {
            bar.iter_mut().for_each(|m| mac_items(ctx, &mut m.items));
            // 🔸 An item not known may be any command: nothing is off then.
            if !self.menu_state.unsure {
                let mut o = Offered {
                    acts: Vec::new(),
                    keys: Vec::new(),
                };
                bar.iter().for_each(|m| o.add(&m.items));
                self.menu_state.offered = Some(o);
            }
            return bar;
        }
        self.standard_bar(ctx)
    }

    /// The standard menu set of the mode (APP-01 §2.1).
    fn standard_bar(&mut self, ctx: &egui::Context) -> Vec<Menu> {
        let mode = self.mode();
        let mut bar = vec![
            menu("Fichier", "File", self.file_menu()),
            menu("Edition", "Edit", self.edit_menu(ctx)),
            menu("Affichage", "View", self.view_menu()),
            menu("Insertion", "Insert", self.insert_menu(ctx)),
            menu("Format", "Format", self.format_menu(ctx)),
        ];
        match mode {
            Mode::Layout => {
                bar.push(menu("Modèles", "Layouts", self.layouts_menu()));
                bar.push(menu("Organiser", "Arrange", self.arrange_menu()));
            }
            Mode::Find => bar.push(menu("Requêtes", "Requests", self.requests_menu())),
            _ => bar.push(menu("Enregistrements", "Records", self.records_menu())),
        }
        bar.push(menu("Scripts", "Scripts", self.scripts_menu()));
        bar.push(menu("Outils", "Tools", self.tools_menu()));
        bar.push(menu("Fenêtre", "Window", self.window_menu(ctx)));
        bar.push(menu("Aide", "Help", help_menu()));
        bar.iter_mut().for_each(|m| mac_items(ctx, &mut m.items));
        bar
    }

    /// The bar of the current layout's custom menu set in Browse, Find
    /// and Preview modes (SCH-08 §2.2, `fmstore::menus::menu_bar`): its
    /// menus included in the mode (v1.4 §2.6), in order, *Outils* with
    /// full access, *Quitter* (Ctrl+Q) ending the first menu. Titles, item
    /// names and *Installer si* are evaluated on the current record. A
    /// standard menu of the set is the app's own menu of that title when
    /// it has one (Format, Scripts, Fenêtre), else empty; a command item
    /// does the app's command of that shortcut or name, or the step of its
    /// action (v1.8 §2.13), a standard sub-menu is the app's own (v1.4
    /// §2.5), others do nothing. `None`: the standard set. The set Install Menu Set gave
    /// wins (v1.4 §2.7); a layout on set 0 uses the file's default set
    /// (v1.1 §2.4).
    fn custom_bar(&mut self, ctx: &egui::Context) -> Option<Vec<Menu>> {
        use fmstore::menus::{STANDARD_SET, menu_bar, opt};
        let bit = match self.mode() {
            Mode::Browse => opt::BROWSE,
            Mode::Find => opt::FIND,
            Mode::Preview => opt::PREVIEW,
            _ => return None,
        };
        let set = self.menu_set_now();
        if set <= STANDARD_SET {
            return None;
        }
        let (t, rec) = (self.table(), self.current_record());
        let d = self.doc.as_ref()?;
        let to = (d.layouts.get(self.layout)?.table_occurrence & 0xFFF) as u32;
        let (menus, sets) = self.menu_state.custom.get_or_insert_with(|| {
            let b = d.file.bytes();
            (
                fmstore::menus::read_menus(b).unwrap_or_default(),
                fmstore::menus::read_menu_sets(b).unwrap_or_default(),
            )
        });
        let eval = |c: &fmstore::scripts::Calc| {
            fmstore::menus::constant_value(c)
                .or_else(|| Some(d.db.eval_tokens(&c.source, t?, to, rec).to_text()))
        };
        let bar = menu_bar(menus, sets.get(&set)?, bit, d.db.full_access(), &eval);
        Some(
            bar.into_iter()
                .map(|b| {
                    // A standard menu shows under its own title (§2.2).
                    let (label, items) = match b.id {
                        0 => (l("Outils", "Tools"), self.tools_menu()),
                        id => (b.title, self.menu_nodes(ctx, id, &b.items)),
                    };
                    Menu { label, items }
                })
                .collect(),
        )
    }

    /// The set the window shows now: the one chosen (Install Menu Set,
    /// *Outils › Menus personnalisés*), else the layout's, set 0 being the
    /// file's default (v1.1 §2.4); the standard set without a file.
    pub(crate) fn menu_set_now(&self) -> u32 {
        use fmstore::menus::{STANDARD_SET, layout_set};
        let layout = self.doc.as_ref().and_then(|d| d.layouts.get(self.layout));
        let own = || u32::try_from(layout?.menu_set).ok();
        let Some(set) = self.win.menu_set.or_else(own) else {
            return STANDARD_SET;
        };
        let default = self
            .engine
            .as_ref()
            .map_or(STANDARD_SET, |e| e.default_menu_set);
        layout_set(set, default)
    }

    /// The file's custom sets (id, name), as the engine read them.
    fn menu_sets(&self) -> Vec<(u32, String)> {
        self.engine.as_ref().map_or(Vec::new(), |e| {
            e.menu_sets.iter().map(|(k, v)| (*k, v.clone())).collect()
        })
    }

    /// The items of menu `id`: a standard menu is the app's own menu of
    /// that title when it has one (Format, Scripts, Fenêtre), else empty;
    /// a custom one its `items`.
    fn menu_nodes(
        &mut self,
        ctx: &egui::Context,
        id: u32,
        items: &[fmstore::menus::BarItem],
    ) -> Vec<Node> {
        match id {
            1 => self.format_menu(ctx),
            2 => self.scripts_menu(),
            3 => self.window_menu(ctx),
            4..fmstore::menus::FIRST_MENU => {
                self.menu_state.unsure = true;
                Vec::new()
            }
            _ => items.iter().map(|x| self.custom_item(ctx, x)).collect(),
        }
    }

    /// SCH-08 v1.6 §2.10: a key of the custom bar's overriding shortcuts
    /// runs its item (before the window's own keys); `true` when one did.
    pub(crate) fn custom_menu_keys(&mut self, ctx: &egui::Context) -> bool {
        use egui::Modifiers as M;
        use fmstore::menus::modifier;
        for (k, m, act) in self.menu_state.custom_keys.clone() {
            // Without Ctrl it would take what is typed.
            if m & modifier::CTRL == 0 {
                continue;
            }
            let Some(key) = egui::Key::from_name(&char::from(k).to_string()) else {
                continue;
            };
            let mut mods = M::NONE;
            for (bit, x) in [
                (modifier::CTRL, M::COMMAND),
                (modifier::ALT, M::ALT),
                (modifier::SHIFT, M::SHIFT),
            ] {
                if m & bit != 0 {
                    mods |= x;
                }
            }
            // These modifiers exactly: Ctrl+K is not Ctrl+Maj+K.
            let same = |e: &egui::Event| {
                matches!(e, egui::Event::Key { key: k, pressed: true, modifiers: x, .. }
                    if *k == key && x.command == mods.command && x.alt == mods.alt
                        && x.shift == mods.shift)
            };
            let hit = ctx.input_mut(|i| {
                let at = i.events.iter().position(same);
                at.map(|p| i.events.remove(p)).is_some()
            });
            if hit {
                self.run_menu(ctx, act);
                return true;
            }
        }
        false
    }

    /// One item of a custom menu: the app's command of its command id, the
    /// app's own sub-menu for a standard one (v1.4 §2.5).
    fn custom_item(&mut self, ctx: &egui::Context, x: &fmstore::menus::BarItem) -> Node {
        if x.separator {
            return Sep;
        }
        if x.submenu {
            let (fr, en) = match x.link {
                10 => ("Rechercher et remplacer", "Find/Replace"),
                18 => ("Orthographe", "Spelling"),
                _ => ("Activer le Modèle", "Go to Layout"),
            };
            let want = l(fr, en);
            let mut all = self.edit_menu(ctx);
            all.extend(self.view_menu());
            let found = all.into_iter().find_map(|n| match n {
                Node::Sub { label, on, items } if label == want => Some((on, items)),
                _ => None,
            });
            let (on, items) = found.unwrap_or((false, Vec::new()));
            return Node::Sub {
                label: x.name.clone(),
                on,
                items,
            };
        }
        // SCH-08 v1.6 §2.10: a sub-menu item shows its menu.
        if x.link != 0 {
            return Node::Sub {
                label: x.name.clone(),
                on: true,
                items: self.menu_nodes(ctx, x.link, &x.items),
            };
        }
        // SCH-08 v1.5 §2.8: by the item's command id.
        // v1.8 §2.13: an overridden action runs its step; one BaseCraft
        // cannot fully read is greyed.
        let step = x.action.as_ref().map(fmp12::scripts::menu_action);
        let on = !matches!(step, Some(None));
        let act = if let Some(step) = step {
            step.map_or(Act::None, |s| Act::ItemStep(Box::new(s)))
        } else {
            // (The *Quitter* added to the bar has no command id.)
            let quit = || (x.shortcut == Some("Ctrl+Q")).then_some(Act::Exit);
            command_act(x.command).or_else(quit).unwrap_or(Act::None)
        };
        let known = |id| fmstore::menus::command_info(id).is_some();
        if matches!(act, Act::None) && x.shortcut.is_none() && x.command != 0 && !known(x.command) {
            self.menu_state.unsure = true;
        }
        // The command's own shortcut runs the step too, not the command.
        // ponytail: Ctrl+X/C/V reach egui as Cut, Copy and Paste events and
        // stay the app's; take those events here if one is overridden.
        let own = || {
            let s = x.shortcut.filter(|_| x.action.is_some())?;
            let all = (1..8).flat_map(|m| (b'0'..=b'Z').map(move |k| (k, m)));
            all.into_iter()
                .find(|&(k, m)| fmstore::menus::shortcut_text(k, m).as_deref() == Some(s))
        };
        if let Some((k, m)) = x.keys.or_else(own) {
            self.menu_state.custom_keys.push((k, m, act.clone()));
        }
        // The app writes Shift as « Shift », FileMaker French as « Maj ».
        let keys = x
            .keys
            .and_then(|(k, m)| fmstore::menus::shortcut_text(k, m))
            .or(x.shortcut.map(String::from))
            .unwrap_or_default()
            .replace("Maj+", "Shift+")
            .replace("Suppr", "Del");
        let mut n = item(x.name.clone(), "", on, act);
        if let Node::Item(i) = &mut n {
            i.keys = self::keys(&keys);
        }
        n
    }

    fn file_menu(&self) -> Vec<Node> {
        let doc = self.doc.is_some();
        let desktop = cfg!(not(target_arch = "wasm32"));
        let browse = doc && self.mode() == Mode::Browse;
        // APP-15 §2.5: import, export and Save/Send Records As in every
        // mode but Find.
        let out = doc && self.mode() != Mode::Find;
        let into = out && !self.records_fixed();
        let full = self.doc.as_ref().is_some_and(|d| d.db.full_access());
        let path = self.doc.as_ref().is_some_and(|d| d.path.is_some());
        let mut hosts = vec![
            it(
                "Afficher les hôtes…",
                "Show Hosts…",
                "Ctrl+Shift+O",
                desktop,
                Act::Remote(RemoteCommand::Open),
            ),
            Sep,
        ];
        if self.hosted() {
            for (k, c) in [
                ("Perform Script on Server…", RemoteCommand::RunScript),
                ("Refresh from Server", RemoteCommand::Refresh),
            ] {
                hosts.push(item(
                    crate::remote_ui::t(k).into(),
                    "",
                    true,
                    Act::Remote(c),
                ));
            }
        }
        let mut v = vec![
            it(
                "Créer…",
                "Create New…",
                "",
                true,
                Act::Launch(launch::Tab::Create),
            ),
            Sep,
            // FileMaker's Claris ID sign-in: none (BaseCraft product name).
            sub(
                "Favoris",
                "Favorites",
                vec![
                    it(
                        "Afficher les favoris…",
                        "Show Favorites…",
                        "Ctrl+Alt+O",
                        true,
                        Act::Launch(launch::Tab::Favorites),
                    ),
                    Sep,
                    it(
                        "Ajouter le fichier actuel aux favoris",
                        "Add Current File to Favorites",
                        "",
                        path,
                        Act::AddFavorite,
                    ),
                ],
            ),
        ];
        // APP-01 v1.1: Récent after Favoris (no recent files on the web).
        #[cfg(not(target_arch = "wasm32"))]
        {
            let recent = prefs::recent();
            let files: Vec<Node> = recent
                .iter()
                .map(|r| {
                    let name = std::path::Path::new(r)
                        .file_name()
                        .map_or(r.clone(), |n| n.to_string_lossy().into_owned());
                    item(name, "", true, Act::OpenPath(r.clone()))
                })
                .collect();
            v.push(sub(
                "Récent",
                "Recent",
                vec![
                    it(
                        "Afficher Récent…",
                        "Show Recent…",
                        "",
                        true,
                        Act::Launch(launch::Tab::Recent),
                    ),
                    Sep,
                    Node::Dyn(files),
                    Sep,
                    it(
                        "Effacer les fichiers récents",
                        "Clear Recent Files",
                        "",
                        true,
                        Act::ClearRecent,
                    ),
                ],
            ));
        }
        v.extend([
            sub("Hôtes", "Hosts", hosts),
            it("Ouvrir…", "Open…", "Ctrl+O", true, Act::Open),
            it(
                "Ouvrir rapidement…",
                "Quick Open…",
                "Ctrl+K",
                true,
                Act::Launch(launch::Tab::Recent),
            ),
            it("Fermer", "Close", "Ctrl+W", doc, Act::Close),
            // BaseCraft writes the file when asked, FileMaker by itself.
            it("Enregistrer", "Save", "", doc, Act::Save),
            Sep,
        ]);
        v.push(Node::Sub {
            label: security_ui::t("Manage").into(),
            on: true,
            items: self.manage_items(full),
        });
        let can_print = self.doc.as_ref().is_some_and(|d| d.db.can_print());
        v.extend([
            Sep,
            sub(
                "Partage",
                "Sharing",
                vec![
                    grey("Upload vers hôte…", "Upload to Host…", ""),
                    Sep,
                    grey(
                        "Partager avec d'autres utilisateurs…",
                        "Share with Other Users…",
                        "",
                    ),
                    grey("Activer ODBC/JDBC…", "Enable ODBC/JDBC…", ""),
                    grey("Configurer pour le Web…", "Configure for the Web…", ""),
                ],
            ),
            Sep,
            it(
                "Options de fichier…",
                "File Options…",
                "",
                full,
                Act::FileOptions,
            ),
            it(
                "Modifier mot de passe…",
                "Change Password…",
                "",
                doc,
                Act::ChangePassword,
            ),
            Sep,
            it(
                "Configuration de l'impression…",
                "Print Setup…",
                "",
                doc,
                Act::PrintSetup,
            ),
            it(
                "Imprimer…",
                "Print…",
                "Ctrl+P",
                // PRN-01 v1.11 PR30: in every mode.
                doc && can_print,
                Act::Print,
            ),
            Sep,
            sub(
                "Importer des enregistrements",
                "Import Records",
                vec![
                    it("Fichier…", "File…", "", into, Act::ImportFile),
                    it(
                        "Dossier…",
                        "Folder…",
                        "",
                        into && desktop,
                        Act::ImportFolder,
                    ),
                    Sep,
                    it(
                        "Source de données XML…",
                        "XML Data Source…",
                        "",
                        into && desktop,
                        Act::ImportXml,
                    ),
                    it(
                        "Source de données ODBC…",
                        "ODBC Data Source…",
                        "",
                        into && engine::odbc::AVAILABLE,
                        Act::ImportOdbc,
                    ),
                ],
            ),
            it(
                "Exporter des enregistrements…",
                "Export Records…",
                "",
                out,
                Act::Export,
            ),
            sub(
                "Enregistrer /Envoyer en",
                "Save/Send Records As",
                vec![
                    it("Excel…", "Excel…", "", out, Act::SaveAs { excel: true }),
                    it("PDF…", "PDF…", "", out, Act::SaveAs { excel: false }),
                    it(
                        "Lien snapshot…",
                        "Snapshot Link…",
                        "",
                        out && desktop,
                        Act::Snapshot,
                    ),
                ],
            ),
            sub(
                "Envoyer",
                "Send",
                // APP-15 §2.4: Link… was not observed (🔸).
                vec![
                    it("Courrier…", "Mail…", "", browse && desktop, Act::Mail),
                    grey("Lien…", "Link…", ""),
                ],
            ),
            it(
                "Enregistrer une copie…",
                "Save a Copy As…",
                "",
                doc,
                Act::SaveCopy,
            ),
            it("Récupérer…", "Recover…", "", desktop, Act::Recover),
            Sep,
            it("Quitter", "Exit", "Ctrl+Q", desktop, Act::Exit),
        ]);
        v
    }

    fn edit_menu(&mut self, ctx: &egui::Context) -> Vec<Node> {
        // APP-04: the labels and states of the undo history.
        let undo = |[(ul, u), (rl, r)]: [(String, bool); 2]| {
            [
                item(ul, "Ctrl+Z", u, Act::Undo),
                item(rl, "Ctrl+Y", r, Act::Redo),
            ]
        };
        // APP-12 §2.1: the repeat commands once a search has run, Find
        // Selected with text selected in a field.
        let searched = self.find_searched();
        let find_replace = |on: bool, sel: bool| {
            let again = on && searched;
            sub(
                "Rechercher et remplacer",
                "Find/Replace",
                vec![
                    it(
                        "Rechercher et remplacer…",
                        "Find/Replace…",
                        "Ctrl+Shift+F",
                        on,
                        Act::FindReplace,
                    ),
                    Sep,
                    it(
                        "Rechercher de nouveau",
                        "Find Again",
                        "Ctrl+G",
                        again,
                        Act::FindAgain,
                    ),
                    it(
                        "Remplacer et poursuivre la recherche",
                        "Replace & Find Again",
                        "Ctrl+Alt+G",
                        again,
                        Act::ReplaceFindAgain,
                    ),
                    it(
                        "Rechercher sélection",
                        "Find Selected",
                        "Ctrl+Alt+H",
                        on && sel,
                        Act::FindSelected,
                    ),
                ],
            )
        };
        let prefs = it("Réglages…", "Preferences…", "", true, Act::Preferences);
        let dicts = |on: bool| {
            it(
                "Sélectionner des dictionnaires…",
                "Select Dictionaries…",
                "",
                on,
                Act::Dictionaries,
            )
        };
        let user_dict = |on: bool| {
            it(
                "Dictionnaire utilisateur…",
                "Edit User Dictionary…",
                "",
                on,
                Act::UserDictionary,
            )
        };
        if let Some(ds) = self.designer.as_mut() {
            let any = ds.has_selection();
            let mut v = Vec::from(undo(editing::undo_labels(ds.undo_steps())));
            v.extend([
                Sep,
                it("Couper", "Cut", "Ctrl+X", any, Act::Cut),
                it("Copier", "Copy", "Ctrl+C", any, Act::Copy),
                it("Coller", "Paste", "Ctrl+V", true, Act::Paste),
                it("Effacer", "Clear", "Del", any, Act::Clear),
                Sep,
                it(
                    "Copier le style de l'objet",
                    "Copy Object Style",
                    "Ctrl+Alt+C",
                    ds.can_copy_style(),
                    Act::CopyStyle,
                ),
                it(
                    "Coller le style de l'objet",
                    "Paste Object Style",
                    "Ctrl+Alt+V",
                    ds.can_paste_style(),
                    Act::PasteStyle,
                ),
                it(
                    "Restaurer modif. dans Style",
                    "Revert Style Changes",
                    "",
                    ds.can_revert_style(),
                    Act::RevertStyle,
                ),
                Sep,
                it("Dupliquer", "Duplicate", "Ctrl+D", any, Act::Duplicate),
                it(
                    "Tout sélectionner",
                    "Select All",
                    "Ctrl+A",
                    true,
                    Act::SelectAll,
                ),
                Sep,
                find_replace(true, false),
                sub(
                    "Orthographe",
                    "Spelling",
                    vec![
                        grey("Vérifier la sélection…", "Check Selection…", ""),
                        // LOC-03 v1.2 §2.1.1: the only check in
                        // Layout mode, enabled in every state.
                        it(
                            "Vérifier le modèle…",
                            "Check Layout…",
                            "",
                            true,
                            Act::Spell(Scope::Layout),
                        ),
                        grey("Orthographes proposées…", "Correct Word…", "Ctrl+Shift+Y"),
                        Sep,
                        dicts(true),
                        user_dict(true),
                    ],
                ),
                Sep,
                prefs,
            ]);
            return v;
        }
        let browse = self.doc.is_some() && self.mode() == Mode::Browse;
        // A field being edited (Browse or Find mode).
        let field =
            self.menu_state.field.is_some() && matches!(self.mode(), Mode::Browse | Mode::Find);
        // SCR-12 §2.5: with no field active, Copy copies the record.
        let record = self.copy_record_on();
        let mut v = Vec::from(undo(editing::undo_labels(self.edits.undo.next_actions())));
        v.extend([
            Sep,
            it("Couper", "Cut", "Ctrl+X", field, Act::Cut),
            it("Copier", "Copy", "Ctrl+C", field || record, Act::Copy),
            it("Coller", "Paste", "Ctrl+V", field, Act::Paste),
            it("Effacer", "Clear", "Del", field, Act::Clear),
            Sep,
            it(
                "Tout sélectionner",
                "Select All",
                "Ctrl+A",
                field,
                Act::SelectAll,
            ),
            Sep,
            // APP-15 §2.5: the dialog in Find mode too.
            find_replace(
                browse || self.mode() == Mode::Find,
                field && self.field_text(false).is_some(),
            ),
            sub(
                "Orthographe",
                "Spelling",
                vec![
                    it(
                        "Vérifier la sélection…",
                        "Check Selection…",
                        "",
                        browse && field && self.menu_state.selection.is_some_and(|s| !s.is_empty()),
                        Act::Spell(Scope::Selection),
                    ),
                    it(
                        "Vérifier l'enregistrement…",
                        "Check Record…",
                        "",
                        browse,
                        Act::Spell(Scope::Record),
                    ),
                    it(
                        "Tout vérifier…",
                        "Check All…",
                        "",
                        browse,
                        Act::Spell(Scope::FoundSet),
                    ),
                    // LOC-03 §2.1: a word in the active field.
                    it(
                        "Orthographes proposées…",
                        "Correct Word…",
                        "Ctrl+Shift+Y",
                        browse && field && self.field_text(true).is_some(),
                        Act::Spell(Scope::Word),
                    ),
                    Sep,
                    dicts(browse),
                    user_dict(browse),
                ],
            ),
            Sep,
            it(
                "Exporter le contenu de la rubrique…",
                "Export Field Contents…",
                "",
                // APP-15 §2.5: with an active field, in Find mode a
                // request's.
                (browse && container::active(ctx).is_some()) || self.export_data().is_some(),
                Act::ExportField,
            ),
            Sep,
            prefs,
        ]);
        v
    }

    fn view_menu(&self) -> Vec<Node> {
        let mode = self.mode();
        let doc = self.doc.is_some();
        let layout = mode == Mode::Layout;
        let modes = [
            (
                "Mode Utilisation",
                "Browse Mode",
                "Ctrl+B",
                Mode::Browse,
                doc,
            ),
            ("Mode Recherche", "Find Mode", "Ctrl+F", Mode::Find, doc),
            (
                "Mode Modèle",
                "Layout Mode",
                "Ctrl+L",
                Mode::Layout,
                doc && !self.phone && (layout || self.may_edit_layout(self.layout)),
            ),
            (
                "Mode Prévisualisation",
                "Preview Mode",
                "Ctrl+U",
                Mode::Preview,
                doc,
            ),
        ];
        let mut v: Vec<Node> = modes
            .into_iter()
            .map(|(fr, en, k, m, on)| checked(it(fr, en, k, on, Act::Mode(m)), doc && mode == m))
            .collect();
        v.push(Sep);
        let layouts: Vec<Node> = self
            .doc
            .iter()
            .flat_map(|d| d.layouts.iter().enumerate())
            .filter(|(i, l)| {
                // Layout mode lists them all.
                let shown = l.flags & fmp12::layouts::setup::HIDDEN == 0;
                *i == self.layout || layout || shown
            })
            .map(|(i, l)| {
                checked(
                    item(l.name.clone(), "", true, Act::GoLayout(i)),
                    i == self.layout,
                )
            })
            .collect();
        let mut go = Vec::new();
        if layout {
            let full = self.doc.as_ref().is_some_and(|d| d.db.full_access());
            go.extend([
                it(
                    "Gérer les modèles…",
                    "Manage Layouts…",
                    "",
                    full,
                    Act::ManageLayouts,
                ),
                Sep,
            ]);
        }
        go.push(Node::Dyn(layouts));
        v.push(sub("Activer le Modèle", "Go to Layout", go));
        v.push(Sep);
        let toolbar = [
            checked(
                it(
                    "Barre d'outils",
                    "Status Toolbar",
                    "Ctrl+Alt+S",
                    true,
                    Act::Toolbar,
                ),
                self.win.toolbar,
            ),
            it(
                "Personnaliser la barre d'outils…",
                "Customize Status Toolbar…",
                "",
                true,
                Act::Customize,
            ),
            // APP-11 §2.2: Browse and Layout mode; not after Allow
            // Formatting Bar [Off].
            checked(
                it(
                    "Barre de texte",
                    "Formatting Bar",
                    "",
                    self.formatting_bar_on(),
                    Act::FormattingBar,
                ),
                self.menu_state.formatting_bar && self.formatting_bar_on(),
            ),
        ];
        let zoom = self.win.zoom;
        let zoom = [
            it(
                "Taille réelle",
                "Actual Size",
                "",
                zoom != 0 && zoom != 100,
                Act::Zoom(None),
            ),
            it("Agrandir", "Zoom In", "F3", true, Act::Zoom(Some(true))),
            it(
                "Réduire",
                "Zoom Out",
                "Shift+F3",
                true,
                Act::Zoom(Some(false)),
            ),
        ];
        if let Some(ds) = self.designer.as_ref() {
            v.extend([
                grey("Marges", "Page Margins", ""),
                checked(
                    it("Sauts de page", "Page Breaks", "", true, Act::PageBreaks),
                    ds.show_page_breaks,
                ),
                checked(
                    it("Règles", "Rulers", "Ctrl+Alt+Shift+R", true, Act::Rulers),
                    ds.show_rulers,
                ),
                sub(
                    "Grille",
                    "Grid",
                    vec![
                        checked(
                            it(
                                "Afficher la grille",
                                "Show Grid",
                                "Alt+Ctrl+Y",
                                true,
                                Act::Grid,
                            ),
                            ds.show_grid,
                        ),
                        checked(
                            it(
                                "Aligner sur la grille",
                                "Snap to Grid",
                                "Shift+Alt+Ctrl+Y",
                                true,
                                Act::Snap,
                            ),
                            ds.snap_grid,
                        ),
                    ],
                ),
                sub(
                    "Guides",
                    "Guides",
                    vec![
                        checked(
                            it(
                                "Afficher les guides",
                                "Show Guides",
                                "Alt+Ctrl+X",
                                true,
                                Act::ShowGuides,
                            ),
                            ds.show_guides,
                        ),
                        checked(
                            it(
                                "Aligner sur les guides",
                                "Snap to Guides",
                                "Shift+Alt+Ctrl+X",
                                true,
                                Act::SnapGuides,
                            ),
                            ds.snap_guides,
                        ),
                    ],
                ),
                // LAY-14 v1.2 §2.8: on by default. ponytail: 🔸 what it
                // draws was not observed; only the setting is kept.
                checked(
                    it(
                        "Guides dynamiques",
                        "Dynamic Guides",
                        "Ctrl+Alt+B",
                        true,
                        Act::DynamicGuides,
                    ),
                    ds.dynamic_guides,
                ),
                Sep,
                self.show_menu(),
                Sep,
            ]);
            v.extend(toolbar);
            v.extend([
                Sep,
                sub(
                    "Objets",
                    "Objects",
                    [
                        ("Onglet Rubriques", "Fields Tab", "Ctrl+Alt+K"),
                        ("Onglet Objets", "Objects Tab", "Ctrl+Alt+T"),
                        ("Onglet Extensions", "Add-ons Tab", "Ctrl+Alt+N"),
                    ]
                    .into_iter()
                    .enumerate()
                    .map(|(i, (fr, en, k))| {
                        let on = ds.show_objects && ds.objects_tab == i as u8;
                        checked(it(fr, en, k, true, Act::ObjectsTab(i as u8)), on)
                    })
                    .collect(),
                ),
                sub(
                    "Inspecteurs",
                    "Inspectors",
                    vec![
                        checked(
                            it("Inspecteur", "Inspector", "Ctrl+I", true, Act::Inspector),
                            ds.show_inspector,
                        ),
                        // APP-13 v1.1 §2.4: never checked / checked while open.
                        it(
                            "Nouvel Inspecteur",
                            "New Inspector",
                            "",
                            true,
                            Act::NewInspector,
                        ),
                        checked(
                            it(
                                "Inspecteur d'accessibilité",
                                "Accessibility Inspector",
                                "",
                                true,
                                Act::AccessibilityInspector,
                            ),
                            prefs::get().flag(prefs::A11Y_INSPECTOR),
                        ),
                    ],
                ),
                Sep,
            ]);
            v.extend(zoom);
            return v;
        }
        let views = self.views_allowed();
        let preview = mode == Mode::Preview;
        for ((fr, en, view), ok) in [
            (
                "Afficher sous forme de formulaire",
                "View as Form",
                View::Form,
            ),
            ("Afficher sous forme de liste", "View as List", View::List),
            (
                "Afficher sous forme de tableau",
                "View as Table",
                View::Table,
            ),
        ]
        .into_iter()
        .zip(views)
        {
            let on = doc && ok && !preview;
            v.push(checked(
                it(fr, en, "", on, Act::SetView(view)),
                self.view == view,
            ));
        }
        v.push(Sep);
        v.extend(toolbar);
        // APP-15 §2.6: Browse and Find mode; one setting for every window.
        let ruler = it("Règle", "Ruler", "", doc && !preview, Act::Ruler);
        v.extend([Sep, checked(ruler, self.app15.ruler && !preview), Sep]);
        v.extend(zoom);
        if self.phone {
            v.push(checked(
                item(
                    crate::browse::t("Fit Width").into(),
                    "",
                    true,
                    Act::FitWidth,
                ),
                self.fit_width,
            ));
        }
        v
    }

    fn insert_menu(&mut self, ctx: &egui::Context) -> Vec<Node> {
        if self.designer.is_some() {
            let tool = |fr, en, t| it(fr, en, "", true, Act::Tool(t));
            // LAY-14 §2.1: made at once, no tool armed.
            let shape = |fr, en, k| it(fr, en, "", true, Act::InsertShape(k));
            // LAY-09 v1.4, §2.1: Merge Variable goes where a text is being
            // typed, else makes a text object with nothing selected.
            let ds = self.designer.as_ref();
            let merge = ds.is_some_and(|d| d.typing() || !d.has_selection());
            use fmstore::merge::{SYM_DATE, SYM_PAGE, SYM_RECORD, SYM_TIME, SYM_USER};
            // LAY-09 v1.11 §2.1.2: enabled in every state (a new text
            // object unless a text is being edited).
            let sym = |fr, en, n| it(fr, en, "", true, Act::Symbol(n));
            let now = |fr, en, k, what| it(fr, en, k, true, Act::LayoutNow(what));
            return vec![
                tool("Rubrique…", "Field…", Tool::Field),
                it("Elément…", "Part…", "", true, Act::Part),
                Sep,
                sub(
                    "Objet graphique",
                    "Graphic Object",
                    vec![
                        // LAY-14 v1.1 §2.7: Text arms the tool with an
                        // insertion point; Line is made at once.
                        it("Texte", "Text", "", true, Act::InsertText),
                        shape("Ligne", "Line", 4),
                        shape("Rectangle", "Rectangle", 5),
                        shape("Rectangle arrondi", "Rounded Rectangle", 6),
                        shape("Ellipse", "Oval", 7),
                    ],
                ),
                sub(
                    "Rubrique/Contrôle",
                    "Field/Control",
                    [
                        ("Zone d'édition", "Edit Box"),
                        ("Liste déroulante", "Drop-down List"),
                        ("Menu local", "Pop-up Menu"),
                        ("Jeu de cases à cocher", "Checkbox Set"),
                        ("Jeu de cercles d'option", "Radio Button Set"),
                        ("Calendrier déroulant", "Drop-down Calendar"),
                        ("Zone d'édition masquée", "Concealed Edit Box"),
                    ]
                    .into_iter()
                    .enumerate()
                    .map(|(i, (fr, en))| it(fr, en, "", true, Act::InsertControl(i)))
                    .collect(),
                ),
                tool("Table externe…", "Portal…", Tool::Portal),
                tool("Panneau à onglets…", "Tab Control…", Tool::TabControl),
                // VIS-77: made at once, its setup panel open.
                it(
                    "Panneau à volets",
                    "Slide Control",
                    "",
                    true,
                    Act::InsertAtOnce(Tool::SlideControl),
                ),
                tool("Web Viewer…", "Web Viewer…", Tool::WebViewer),
                tool("Graphique…", "Chart…", Tool::Chart),
                tool("Bouton", "Button", Tool::Button),
                // APP-09 v1.1 §2.5: made at once, no drag.
                it(
                    "Bouton popover",
                    "Popover Button",
                    "",
                    true,
                    Act::InsertAtOnce(Tool::PopoverButton),
                ),
                it(
                    "Barre de boutons",
                    "Button Bar",
                    "",
                    true,
                    Act::InsertAtOnce(Tool::ButtonBar),
                ),
                Sep,
                it("Image…", "Picture…", "", true, Act::LayoutPicture),
                Sep,
                now("Date du jour", "Current Date", "Ctrl+-", "CurrentDate"),
                now("Heure actuelle", "Current Time", "Ctrl+;", "CurrentTime"),
                now(
                    "Nom de l'utilisateur actuel",
                    "Current User Name",
                    "Ctrl+Shift+N",
                    "UserName",
                ),
                Sep,
                sym("Symbole de la date", "Date Symbol", SYM_DATE),
                sym("Symbole de l'heure", "Time Symbol", SYM_TIME),
                sym("Symbole du nom", "User Name Symbol", SYM_USER),
                sym("Symbole du numéro de page", "Page Number Symbol", SYM_PAGE),
                sym(
                    "Symbole du numéro d'enregistrement",
                    "Record Number Symbol",
                    SYM_RECORD,
                ),
                it(
                    "Autre symbole…",
                    "Other Symbol…",
                    "",
                    true,
                    Act::OtherSymbol,
                ),
                Sep,
                it(
                    "Rubrique de fusion…",
                    "Merge Field…",
                    "Ctrl+M",
                    true,
                    Act::MergeField,
                ),
                it(
                    "Variable de fusion",
                    "Merge Variable",
                    "",
                    merge,
                    Act::MergeVariable,
                ),
                Sep,
                it(
                    "Calcul du modèle…",
                    "Layout Calculation…",
                    "",
                    true,
                    Act::LayoutCalc,
                ),
            ];
        }
        // The container field last clicked, the field last edited.
        let browse = self.mode() == Mode::Browse;
        // SCH-03 v1.4 §2.8: greyed on a field not modifiable, but Index….
        let target = browse
            && container::active(ctx).is_some_and(|(t, _, f, _)| {
                let d = self.doc.as_ref();
                d.is_some_and(|d| !d.db.entry_refused(t, f))
            });
        let field = self.insert_writable(ctx).is_some();
        // FND-01 §2.9: in Find mode, while a request field is active.
        let find =
            self.mode() == Mode::Find && self.menu_state.field.is_some_and(|f| f.find.is_some());
        let index_of = match find {
            true => self.menu_state.field,
            false => self.insert_target(ctx),
        };
        let indexed = index_of.and_then(|f| self.index_field(f)).is_some();
        let last = field
            && self
                .edits
                .last
                .is_some_and(|(t, _)| Some(t) == self.table());
        let pick = |fr, en| it(fr, en, "", target, Act::InsertContainer);
        let now = |fr, en, k, what| it(fr, en, k, field || find, Act::InsertNow(what));
        vec![
            pick("Image…", "Picture…"),
            pick("Audio/vidéo…", "Audio/Video…"),
            pick("PDF…", "PDF…"),
            pick("Fichier…", "File…"),
            Sep,
            now("Date du jour", "Current Date", "Ctrl+-", "Current Date"),
            now("Heure actuelle", "Current Time", "Ctrl+;", "Current Time"),
            now(
                "Nom de l'utilisateur actuel",
                "Current User Name",
                "Ctrl+Shift+N",
                "Current User Name",
            ),
            Sep,
            // REC-02 v1.2 J10: greyed in a global field (no index).
            it("Index…", "From Index…", "Ctrl+I", indexed, Act::FromIndex),
            it(
                "Du dernier enregistrement consulté",
                "From Last Visited Record",
                "Ctrl+'",
                last,
                Act::LastVisited,
            ),
        ]
    }

    fn format_menu(&self, ctx: &egui::Context) -> Vec<Node> {
        use crate::textstyle::{ALIGNS, Fmt, SIZES, swatch_colors};
        use fmstore::styled::attr;
        // APP-11 §2.1: the text commands act on the field entered in
        // Browse mode, greyed otherwise; the style there is checked.
        // v1.1 §2.6: in Layout mode, on the objects selected that show
        // text, or the text selected inside one.
        let field = self.format_field();
        let layout = self.layout_text_style();
        let cur = field
            .and_then(|f| self.current_style(ctx, f))
            .or_else(|| layout.as_ref().map(|l| l.0.clone()));
        let on = cur.is_some();
        let cmd = |fr: &str, en: &str, k: &'static str, c: bool, f: Fmt| {
            checked(it(fr, en, k, on, Act::Fmt(f)), c)
        };
        let is = |p: &dyn Fn(&crate::textstyle::Current) -> bool| cur.as_ref().is_some_and(p);
        // Police: the current font, checked, then the fonts.
        let mut fonts = Vec::new();
        let families = match (field, &layout) {
            (Some(f), _) => Some(self.font_families(ctx, f)),
            (None, Some(l)) => Some(l.1.clone()),
            _ => None,
        };
        if let (Some(names), Some(c)) = (families, &cur) {
            fonts.push(checked(item(c.family.clone(), "", on, Act::None), true));
            fonts.push(Sep);
            for name in names {
                let pick = Act::Fmt(Fmt::Font(name.clone()));
                fonts.push(item(name, "", on, pick));
            }
        }
        let mut size: Vec<Node> = SIZES
            .iter()
            .map(|s| {
                let c = is(&|c| c.size == *s);
                checked(item(s.to_string(), "", on, Act::Fmt(Fmt::Size(*s))), c)
            })
            .collect();
        size.extend([
            Sep,
            cmd(
                "Agrandir la taille",
                "Increase Size",
                "Ctrl+Shift+.",
                false,
                Fmt::Grow(true),
            ),
            cmd(
                "Réduire la taille",
                "Decrease Size",
                "Ctrl+Shift+,",
                false,
                Fmt::Grow(false),
            ),
            Sep,
            it("Autre…", "Other…", "", on, Act::OtherNumber(false)),
        ]);
        // The size at the insertion point, as an extra checked line.
        if let Some(c) = &cur {
            size.push(checked(
                item(format!("{} pt", c.size), "", on, Act::None),
                true,
            ));
        }
        // APP-11 v1.1 §2.6, LAY-04 v1.8 §2.12.1: every Style command acts
        // in Browse and Layout mode, checked afterwards.
        let face = |fr: &str, en: &str, k: &'static str, a| {
            let c = is(&|c| c.has(a));
            checked(it(fr, en, k, on, Act::Fmt(Fmt::Face(a))), c)
        };
        let style = vec![
            cmd(
                "Texte brut",
                "Plain Text",
                "Ctrl+Shift+P",
                is(&|c| c.plain()),
                Fmt::Plain,
            ),
            face("Gras", "Bold", "Ctrl+Shift+B", attr::BOLD),
            face("Italique", "Italic", "Ctrl+Shift+I", attr::ITALIC),
            face("Souligné", "Underline", "Ctrl+Shift+U", attr::UNDERLINE),
            face("Mots soulignés", "Word Underline", "", attr::WORD_UNDERLINE),
            face(
                "Double souligné",
                "Double Underline",
                "",
                attr::DOUBLE_UNDERLINE,
            ),
            face("Condensé", "Condense", "", attr::CONDENSE),
            face("Etendu", "Extend", "", attr::EXTEND),
            face("Barré", "Strikethrough", "", attr::STRIKE),
            face("Petites Majuscules", "Small Caps", "", attr::SMALL_CAPS),
            Sep,
            face("Mettre en surbrillance", "Highlight", "", attr::HIGHLIGHT),
            Sep,
            face("MAJUSCULES", "UPPERCASE", "", attr::UPPER),
            face("minuscules", "lowercase", "", attr::LOWER),
            face("Nom propre", "Title Case", "", attr::TITLE),
            Sep,
            face("Exposant", "Superscript", "", attr::SUPER),
            face("Indice", "Subscript", "", attr::SUB),
        ];
        let mut aligns: Vec<Node> = ALIGNS
            .iter()
            .map(|(fr, en, k, a)| {
                let c = is(&|c| c.align() == *a);
                checked(it(fr, en, k, on, Act::Fmt(Fmt::Align(*a))), c)
            })
            .collect();
        // Greyed in Browse mode whatever the field (§2.1).
        let valign = |fr, en, a| {
            let v_on = is(&|c| c.valign.is_some());
            let c = is(&|c| c.valign == Some(a));
            checked(it(fr, en, "", v_on, Act::Fmt(Fmt::VAlign(a))), c)
        };
        aligns.extend([
            Sep,
            valign("En haut", "Top", 0),
            valign("Centré", "Center", 1),
            valign("En bas", "Bottom", 2),
        ]);
        // ponytail: a text object's own line spacing only, not that of
        // paragraphs selected inside it.
        let para_on = is(&|c| !c.part);
        let pcmd =
            |fr: &str, en: &str, c: bool, f: Fmt| checked(it(fr, en, "", para_on, Act::Fmt(f)), c);
        let spacing = vec![
            pcmd(
                "Simple",
                "Single",
                is(&|c| c.spacing() == 1.0),
                Fmt::Spacing(1.0),
            ),
            pcmd(
                "Double",
                "Double",
                is(&|c| c.spacing() == 2.0),
                Fmt::Spacing(2.0),
            ),
            Sep,
            checked(
                it("Autre…", "Other…", "", para_on, Act::OtherNumber(true)),
                is(&|c| ![1.0, 2.0].contains(&c.spacing())),
            ),
        ];
        let mut v = vec![
            sub("Police", "Font", vec![Node::Dyn(fonts)]),
            sub("Taille", "Size", size),
            sub("Style", "Style", style),
            sub("Alignement", "Alignment", aligns),
            sub("Interligne", "Line Spacing", spacing),
        ];
        // The swatches (items without a label, drawn as colours), then
        // *Autre couleur…*.
        // APP-15 v1.1 §2.7.1: 120 swatches in Browse mode, 168 in Layout.
        let swatches = swatch_colors(self.mode() == Mode::Layout);
        let mut colors: Vec<Node> = swatches
            .iter()
            .map(|c| {
                checked(
                    item(String::new(), "", on, Act::Fmt(Fmt::Color(*c))),
                    is(&|x| x.rgb == *c),
                )
            })
            .collect();
        // APP-15 §2.7: checked when the colour is none of the swatches.
        let other = cur.as_ref().is_some_and(|c| !swatches.contains(&c.rgb));
        colors.push(checked(
            it("Autre couleur…", "Other Color…", "", on, Act::OtherColor),
            other,
        ));
        let color = sub("Couleur de texte", "Text Color", colors);
        let Some(ds) = self.designer.as_ref() else {
            v.push(color);
            // LOC-01 v1.4 §2.10: only when the file's formats differ from
            // the system's. 🔸 Its place in the menu was not seen: last.
            if self.doc.as_ref().is_some_and(|d| d.db.formats_differ()) {
                v.push(Sep);
                v.push(checked(
                    it(
                        "Formats du système",
                        "Use System Formats",
                        "",
                        true,
                        Act::UseSystemFormats,
                    ),
                    calc::functions::use_system_formats().0,
                ));
            }
            return v;
        };
        v.extend([
            sub(
                "Orientation",
                "Orientation",
                orientation_items(Some(ds), self.app15.orientation),
            ),
            color,
            Sep,
            it(
                "Table externe…",
                "Portal Setup…",
                "",
                ds.can_portal_setup(),
                Act::PortalSetup,
            ),
            it(
                "Configuration du panneau à onglets…",
                "Tab Control Setup…",
                "",
                ds.can_tab_setup(),
                Act::TabSetup,
            ),
            it(
                "Configuration du panneau à volets",
                "Slide Control Setup",
                "",
                ds.can_slide_setup(),
                Act::SlideSetup,
            ),
            it(
                "Configuration de Web Viewer…",
                "Web Viewer Setup…",
                "",
                ds.can_web_setup(),
                Act::WebSetup,
            ),
            it(
                "Configuration du graphique…",
                "Chart Setup…",
                "",
                ds.can_chart_setup(),
                Act::ChartSetup,
            ),
            it(
                "Configuration du bouton",
                "Button Setup",
                "",
                ds.can_button_setup(),
                Act::ButtonSetup,
            ),
            it(
                "Configuration du bouton popover",
                "Popover Button Setup",
                "",
                ds.can_popover_setup(),
                Act::PopoverSetup,
            ),
            // APP-09 v1.1 §2.5, v1.2 §2.6: enabled with a popover button
            // selected, never checked; v1.4 §2.10: shows its popover again.
            it(
                "Afficher popover",
                "Show Popover",
                "",
                ds.can_popover_setup(),
                Act::ShowPopover,
            ),
            it(
                "Configuration de la barre de boutons",
                "Button Bar Setup",
                "",
                ds.can_button_bar_setup(),
                Act::ButtonBarSetup,
            ),
            Sep,
            checked(
                it(
                    "Reproduire la mise en forme",
                    "Format Painter",
                    "",
                    true,
                    Act::FormatPainter,
                ),
                ds.painter_armed(),
            ),
            Sep,
            // FileMaker's own spelling.
            it(
                "Mise en forme conditionelle…",
                "Conditional Formatting…",
                "",
                ds.can_conditional(),
                Act::Conditional,
            ),
            it(
                "Définir les déclencheurs de script…",
                "Set Script Triggers…",
                "",
                ds.can_set_triggers(),
                Act::SetTriggers,
            ),
        ]);
        v
    }

    /// Records › Saved Finds (also the Find button's ▾ and Find mode's
    /// Saved Finds button), FND-08 §2.1: the saved finds by name, then up
    /// to 10 recent finds, most recent first, by their labels.
    fn saved_finds(&self, on: bool) -> Vec<Node> {
        let m = self.finds_menu();
        let saved = if m.saved.is_empty() {
            vec![grey("<Aucun>", "<None>", "")]
        } else {
            let v = m.saved.into_iter();
            vec![Node::Dyn(
                v.map(|(id, n)| item(n, "", on, Act::RunFind(id))).collect(),
            )]
        };
        let any = !matches!(saved.first(), Some(Node::Item(_)));
        let recent: Vec<Node> = m
            .recent
            .into_iter()
            .map(|(id, label)| item(label, "", on, Act::RunFind(id)))
            .collect();
        vec![
            it(
                "Enregistrer la recherche active…",
                "Save Current Find…",
                "",
                // FND-08 §2.3: in Browse mode with no find yet too.
                on && (self.mode() == Mode::Browse || self.can_save_find()),
                Act::SaveFind,
            ),
            it(
                "Modifier les recherches enregistrées…",
                "Edit Saved Finds…",
                "",
                on,
                Act::EditSavedFinds,
            ),
            Sep,
            sub_on("Recherches enregistrées", "Saved Finds", any, saved),
            sub_on(
                "Recherches récentes",
                "Recent Finds",
                !recent.is_empty(),
                vec![Node::Dyn(recent)],
            ),
            Sep,
            it(
                "Effacer toutes les recherches récentes",
                "Clear Recent Finds",
                "",
                m.can_clear,
                Act::ClearRecentFinds,
            ),
        ]
    }

    /// The Find button's ▾ and Find mode's Saved Finds button.
    pub(crate) fn saved_finds_menu(&mut self, ui: &mut egui::Ui) {
        let mut nodes = self.saved_finds(self.doc.is_some());
        limit(&|a| self.may_do(a), &mut nodes);
        let mut act = None;
        draw(ui, &nodes, &mut act);
        if let Some(a) = act {
            self.run_menu(&ui.ctx().clone(), a);
        }
    }

    /// The Quick Find magnifier's menu (FND-08 §2.6): the history, most
    /// recent first, under a greyed heading.
    pub(crate) fn quick_history_menu(&mut self, ui: &mut egui::Ui) {
        let mut nodes = vec![grey("Recherches récentes", "Recent Finds", "")];
        nodes.extend(
            self.bar
                .quick_history
                .iter()
                .map(|q| item(q.clone(), "", true, Act::QuickFind(q.clone()))),
        );
        nodes.push(Sep);
        nodes.push(it(
            "Effacer les recherches récentes",
            "Clear Recent Searches",
            "",
            true,
            Act::ClearQuickFinds,
        ));
        limit(&|a| self.may_do(a), &mut nodes);
        let mut act = None;
        draw(ui, &nodes, &mut act);
        if let Some(a) = act {
            self.run_menu(&ui.ctx().clone(), a);
        }
    }

    /// File › Manage, in FileMaker's order; what BaseCraft has no dialog
    /// for is greyed (APP-01 known.tsv).
    fn manage_items(&self, full: bool) -> Vec<Node> {
        vec![
            it(
                "Base de données…",
                "Database…",
                "Ctrl+Shift+D",
                full,
                Act::ManageDatabase,
            ),
            item(security_ui::t("Security…").into(), "", full, Act::Security),
            item(
                crate::value_lists_ui::t("Value Lists…").into(),
                "",
                full,
                Act::ValueLists,
            ),
            it(
                "Modèles…",
                "Layouts…",
                "Ctrl+Alt+T",
                full,
                Act::ManageLayouts,
            ),
            it(
                "Scripts…",
                "Scripts…",
                "Ctrl+Shift+S",
                self.may_edit_scripts(),
                Act::Workspace,
            ),
            it(
                "Sources de données externes…",
                "External Data Sources…",
                "",
                full,
                Act::DataSources,
            ),
            it("Conteneurs…", "Containers…", "", full, Act::Containers),
            item(
                custom_functions::t("Custom Functions…").into(),
                "",
                full,
                Act::CustomFunctions,
            ),
            it(
                "Menus personnalisés…",
                "Custom Menus…",
                "",
                full,
                Act::CustomMenus,
            ),
            it("Thèmes…", "Themes…", "", full, Act::ManageThemes),
        ]
    }

    /// File › Manage's items under the layout toolbar's Manage button.
    pub(crate) fn manage_menu(&mut self, button: &egui::Response) {
        let full = self.doc.as_ref().is_some_and(|d| d.db.full_access());
        let nodes = self.manage_items(full);
        let mut act = None;
        egui::Popup::menu(button).show(|ui| draw(ui, &nodes, &mut act));
        if let Some(a) = act {
            self.run_menu(&button.ctx.clone(), a);
        }
    }

    /// A whole-record copy is possible: no field active, Browse or Preview
    /// mode, a current record (SCR-12 §2.5).
    pub(crate) fn copy_record_on(&self) -> bool {
        self.doc.is_some()
            && self.may_do(&Act::Copy)
            && self.menu_state.field.is_none()
            && matches!(self.mode(), Mode::Browse | Mode::Preview)
            && self.occ().is_some_and(|o| self.found_or_all(o).0 > 0)
    }

    fn records_menu(&self) -> Vec<Node> {
        let doc = self.doc.is_some();
        let mode = self.mode();
        let browse = doc && mode == Mode::Browse;
        let both = doc && matches!(mode, Mode::Browse | Mode::Preview);
        let o = self.occ();
        let (found, total) = o.map_or((0, 0), |o| self.found_or_all(o));
        let (pos, count) = match mode {
            Mode::Preview => (self.page, self.pages.max(1)),
            _ => (
                o.and_then(|o| self.current.get(&o).copied()).unwrap_or(0),
                found,
            ),
        };
        let any = browse && found > 0;
        let sorted = o.is_some_and(|o| self.sorted.get(&o) == Some(&true));
        // APP-07 §2.2: a portal row selected greys New and Duplicate; a
        // field entered in the row doesn't.
        let row = (self.m8.portal_row).is_some_and(|r| r.2 != 0 && self.m8.entered_row != Some(r));
        let fixed = self.records_fixed();
        vec![
            it(
                "Nouvel enregistrement",
                "New Record",
                "Ctrl+N",
                browse && !row && !fixed && !self.no_access() && !self.file_missing(),
                Act::NewRecord,
            ),
            it(
                "Dupliquer l'enregistrement",
                "Duplicate Record",
                "Ctrl+D",
                any && !row && !fixed,
                Act::DuplicateRecord,
            ),
            it(
                "Supprimer l'enregistrement…",
                "Delete Record…",
                "Ctrl+E",
                any && !fixed,
                Act::Delete { all: false },
            ),
            Sep,
            it(
                "Supprimer tous les enregistrements…",
                "Delete All Records…",
                "",
                any && !fixed,
                Act::Delete { all: true },
            ),
            Sep,
            sub(
                "Activer l'enregistrement",
                "Go to Record",
                vec![
                    it(
                        "Suivant",
                        "Next",
                        "Ctrl+Down",
                        both && pos + 1 < count,
                        Act::Step { next: true },
                    ),
                    it(
                        "Précédent",
                        "Previous",
                        "Ctrl+Up",
                        both && pos > 0,
                        Act::Step { next: false },
                    ),
                    it("Activer…", "Go to…", "", both && found > 0, Act::GoTo),
                ],
            ),
            it(
                "Rafraîchir fenêtre",
                "Refresh Window",
                "Ctrl+Shift+R",
                self.hosted(),
                Act::Remote(RemoteCommand::Refresh),
            ),
            Sep,
            it(
                "Afficher tous les enregistrements",
                "Show All Records",
                "Ctrl+J",
                both && (found < total || self.file_missing()),
                Act::ShowAll,
            ),
            it(
                "Afficher enreg. ignorés uniq.",
                "Show Omitted Only",
                "",
                both,
                Act::ShowOmitted,
            ),
            it(
                "Ignorer l'enregistrement",
                "Omit Record",
                "Ctrl+T",
                any,
                Act::Omit,
            ),
            it(
                "Ignorer les enregistrements…",
                "Omit Multiple…",
                "Ctrl+Shift+T",
                any,
                Act::OmitMultiple,
            ),
            Sep,
            it(
                "Modifier la recherche",
                "Modify Last Find",
                "Ctrl+R",
                browse,
                Act::ModifyLastFind,
            ),
            sub(
                "Recherches enregistrées",
                "Saved Finds",
                self.saved_finds(browse),
            ),
            Sep,
            it(
                "Trier les enregistrements…",
                "Sort Records…",
                "Ctrl+S",
                both && !self.file_missing(),
                Act::Sort,
            ),
            it("Annuler tri", "Unsort", "", both && sorted, Act::Unsort),
            Sep,
            it(
                "Remplacer…",
                "Replace Field Contents…",
                "Ctrl+=",
                browse && !fixed && self.menu_state.field.is_some_and(|f| f.record.is_some()),
                Act::Replace,
            ),
            it(
                "Mettre à jour contenu rubrique",
                "Relookup Field Contents",
                "",
                // FileMaker greys it with no field active (APP-01 annex).
                browse && self.focused_field().is_some(),
                Act::Relookup,
            ),
            Sep,
            it(
                "Rétablir l'enregistrement…",
                "Revert Record…",
                "",
                browse
                    && (self.editing.is_some() || self.created.is_some() || self.foreign_pending()),
                Act::Revert,
            ),
        ]
    }

    /// Found count of occurrence `o` and record count of its table.
    pub(crate) fn found_or_all(&self, o: crate::Occ) -> (usize, usize) {
        let total = self
            .doc
            .as_ref()
            .and_then(|d| d.db.table_of(o.0))
            .map_or(0, |x| x.records.len());
        (self.found.get(&o).map_or(total, Vec::len), total)
    }

    fn requests_menu(&self) -> Vec<Node> {
        let n = self.requests.len().max(self.req + 1);
        vec![
            it(
                "Nouvelle requête",
                "Add New Request",
                "Ctrl+N",
                true,
                Act::NewRequest,
            ),
            it(
                "Dupliquer la requête",
                "Duplicate Request",
                "Ctrl+D",
                true,
                Act::DuplicateRequest,
            ),
            it(
                "Supprimer la requête",
                "Delete Request",
                "Ctrl+E",
                n > 1,
                Act::DeleteRequest,
            ),
            Sep,
            sub(
                "Activer la requête",
                "Go to Request",
                vec![
                    it(
                        "Suivante",
                        "Next",
                        "Ctrl+Down",
                        self.req + 1 < n,
                        Act::Step { next: true },
                    ),
                    it(
                        "Précédente",
                        "Previous",
                        "Ctrl+Up",
                        self.req > 0,
                        Act::Step { next: false },
                    ),
                    // APP-13 §2.2: greyed with one request (R01).
                    it(
                        "Activer…",
                        "Go to…",
                        "",
                        n > 1,
                        Act::GoNumber(crate::browse::GoTo::Request),
                    ),
                ],
            ),
            Sep,
            it(
                "Afficher tous les enregistrements",
                "Show All Records",
                "Ctrl+J",
                true,
                Act::FindShowAll,
            ),
            Sep,
            it(
                "Exécuter la recherche",
                "Perform Find",
                "Enter",
                true,
                Act::PerformFind,
            ),
            it(
                "Restreindre l'ensemble trouvé",
                "Constrain Found Set",
                "",
                true,
                Act::Constrain,
            ),
            it(
                "Développer l'ensemble trouvé",
                "Extend Found Set",
                "",
                true,
                Act::Extend,
            ),
            Sep,
            it(
                "Rétablir la requête…",
                "Revert Request…",
                "",
                self.request_changed(),
                Act::RevertRequest,
            ),
        ]
    }

    fn layouts_menu(&self) -> Vec<Node> {
        let n = self.doc.as_ref().map_or(0, |d| d.layouts.len());
        let changed = self.designer.as_ref().is_some_and(|ds| ds.changed());
        vec![
            it(
                "Nouveau modèle/rapport…",
                "New Layout/Report…",
                "Ctrl+N",
                true,
                Act::NewLayout,
            ),
            it(
                "Dupliquer le modèle",
                "Duplicate Layout",
                "",
                true,
                Act::DuplicateLayout,
            ),
            it(
                "Supprimer le modèle…",
                "Delete Layout…",
                "Ctrl+E",
                n > 1,
                Act::DeleteLayout,
            ),
            Sep,
            sub(
                "Activer le Modèle",
                "Go to Layout",
                vec![
                    it(
                        "Suivant",
                        "Next",
                        "Ctrl+Down",
                        self.layout + 1 < n,
                        Act::LayoutStep { next: true },
                    ),
                    it(
                        "Précédent",
                        "Previous",
                        "Ctrl+Up",
                        self.layout > 0,
                        Act::LayoutStep { next: false },
                    ),
                    it(
                        "Activer…",
                        "Go to…",
                        "",
                        n > 0,
                        Act::GoNumber(crate::browse::GoTo::Layout),
                    ),
                ],
            ),
            Sep,
            it(
                "Modifier le thème…",
                "Change Theme…",
                "",
                self.designer.is_some(),
                Act::ChangeTheme,
            ),
            it(
                "Format de modèle…",
                "Layout Setup…",
                "",
                true,
                Act::LayoutSetup,
            ),
            it("Eléments…", "Part Setup…", "", true, Act::PartSetup),
            Sep,
            it(
                "Ordre de tabulation…",
                "Set Tab Order…",
                "",
                true,
                Act::TabOrder,
            ),
            Sep,
            it(
                "Enregistrer modèle",
                "Save Layout",
                "Ctrl+S",
                changed,
                Act::SaveLayout,
            ),
            it(
                "Rétablir modèle…",
                "Revert Layout…",
                "",
                changed,
                Act::RevertLayout,
            ),
        ]
    }

    fn arrange_menu(&self) -> Vec<Node> {
        let Some(ds) = self.designer.as_ref() else {
            return Vec::new();
        };
        let n = ds.movable_count();
        let any = ds.has_selection();
        let order =
            |fr, en, k, front, all_the_way| it(fr, en, k, n > 0, Act::Order { front, all_the_way });
        let align = |fr, en, k, a| it(fr, en, k, n > 1, Act::Align(a));
        let resize = |fr, en, largest, w, h| it(fr, en, "", n > 1, Act::ResizeTo(largest, w, h));
        vec![
            it("Associer", "Group", "Ctrl+R", n > 1, Act::Group),
            it(
                "Dissocier",
                "Ungroup",
                "Ctrl+Shift+R",
                ds.group_selected(),
                Act::Ungroup,
            ),
            it(
                "Ajouter au groupe",
                "Add to Group",
                "Ctrl+G",
                ds.can_add_to_group(),
                Act::AddToGroup,
            ),
            it(
                "Supprimer du groupe",
                "Remove from Group",
                "Ctrl+Shift+G",
                ds.can_remove_from_group(),
                Act::RemoveFromGroup,
            ),
            it("Verrouiller", "Lock", "Ctrl+Alt+L", any, Act::Lock(true)),
            it(
                "Déverrouiller",
                "Unlock",
                "Ctrl+Alt+Shift+L",
                any,
                Act::Lock(false),
            ),
            Sep,
            order("Premier plan", "Bring to Front", "Ctrl+Alt+F", true, true),
            order(
                "Rapprocher",
                "Bring Forward",
                "Ctrl+Alt+Shift+F",
                true,
                false,
            ),
            order("Arrière-plan", "Send to Back", "Ctrl+Alt+J", false, true),
            order(
                "Eloigner",
                "Send Backward",
                "Ctrl+Alt+Shift+J",
                false,
                false,
            ),
            Sep,
            it(
                "Rotation",
                "Rotate",
                "Ctrl+Alt+R",
                ds.can_rotate(),
                Act::Rotate,
            ),
            Sep,
            sub(
                "Aligner",
                "Align",
                vec![
                    align("Bords gauches", "Left Edges", "Ctrl+Alt+Left", Align::Left),
                    align("Centré", "Centers", "", Align::HCenter),
                    align(
                        "Bords droits",
                        "Right Edges",
                        "Ctrl+Alt+Right",
                        Align::Right,
                    ),
                    Sep,
                    align("Bords supérieurs", "Top Edges", "Ctrl+Alt+Up", Align::Top),
                    align("Milieu", "Middles", "", Align::VCenter),
                    align(
                        "Bords inférieurs",
                        "Bottom Edges",
                        "Ctrl+Alt+Down",
                        Align::Bottom,
                    ),
                ],
            ),
            sub(
                "Distribuer",
                "Distribute",
                vec![
                    it(
                        "Horizontalement",
                        "Horizontally",
                        "",
                        n > 2,
                        Act::Distribute { horizontal: true },
                    ),
                    it(
                        "Verticalement",
                        "Vertically",
                        "",
                        n > 2,
                        Act::Distribute { horizontal: false },
                    ),
                ],
            ),
            sub(
                "Redimensionner sur",
                "Resize To",
                vec![
                    resize("Largeur minimale", "Smallest Width", false, true, false),
                    resize("Hauteur minimale", "Smallest Height", false, false, true),
                    resize(
                        "Largeur et hauteur minimales",
                        "Smallest Width and Height",
                        false,
                        true,
                        true,
                    ),
                    Sep,
                    resize("Largeur maximale", "Largest Width", true, true, false),
                    resize("Hauteur maximale", "Largest Height", true, false, true),
                    resize(
                        "Largeur et hauteur maximales",
                        "Largest Width and Height",
                        true,
                        true,
                        true,
                    ),
                ],
            ),
        ]
    }

    fn scripts_menu(&self) -> Vec<Node> {
        let list: Vec<Node> = self
            .engine
            .iter()
            .flat_map(|e| e.scripts.iter())
            .filter(|s| !s.is_folder() && !s.steps.is_empty() && s.in_menu())
            .filter(|s| {
                self.doc
                    .as_ref()
                    .is_none_or(|d| d.db.script_access(s.id) != fmp12::security::NO_ACCESS)
            })
            .map(|s| item(s.name.clone(), "", true, Act::RunScript(s.id)))
            .collect();
        vec![
            it(
                "Espace de travail de script…",
                "Script Workspace…",
                "Ctrl+Shift+S",
                self.may_edit_scripts(),
                Act::Workspace,
            ),
            Sep,
            Node::Dyn(list),
        ]
    }

    /// Layout mode's View › Show (APP-13 v1.5 §2.7). The items whose effect
    /// was not observed are greyed, in FileMaker's default state.
    fn show_menu(&self) -> Node {
        use crate::design::show;
        let on = self.menu_state.show.0;
        let switch = |fr, en, i: usize| checked(it(fr, en, "", true, Act::Show(i)), on[i]);
        let off = |fr, en, c| checked(grey(fr, en, ""), c);
        sub(
            "Afficher",
            "Show",
            vec![
                off("Boutons", "Buttons", false),
                switch("Echantillons", "Sample Data", show::SAMPLE),
                switch("Cadres de texte", "Text Boundaries", show::TEXT),
                switch("Cadres de rubrique", "Field Boundaries", show::FIELDS),
                off("Objets recadrés", "Sliding Objects", false),
                off("Objets non imprimés", "Non-Printing Objects", false),
                off("Boutons popover", "Popover Buttons", false),
                Sep,
                off("Texte de l'espace réservé", "Placeholder Text", true),
                off("Masquer condition", "Hide Condition", true),
                off(
                    "Mise en forme conditionnelle",
                    "Conditional Formatting",
                    true,
                ),
                off("Déclencheurs de script", "Script Triggers", true),
                switch("Recherche rapide", "Quick Find", show::QUICK),
                off("Infobulles", "Tooltips", true),
            ],
        )
    }

    /// Tools › Debugging Controls (APP-01 v1.2): the debugger's commands
    /// while a script is stopped in it.
    fn debug_commands(&self) -> Node {
        use crate::debugger::DebugCmd;
        use script::Stepping;
        let on = self.at_break();
        let go = |fr: &str, en: &str, k: &'static str, how| it(fr, en, k, on, Act::DebugGo(how));
        sub(
            "Commandes de débogage",
            "Debugging Controls",
            vec![
                go(
                    "Pas à pas principal",
                    "Step Over",
                    "F5",
                    Some(Stepping::Over),
                ),
                go(
                    "Commencer la procédure",
                    "Step Into",
                    "F6",
                    Some(Stepping::Into),
                ),
                go(
                    "Terminer la procédure",
                    "Step Out",
                    "F7",
                    Some(Stepping::Out),
                ),
                Sep,
                go("Continuer", "Continue", "Alt+F8", Some(Stepping::Run)),
                go("Interrompre script", "Halt Script", "Ctrl+F8", None),
                Sep,
                it(
                    "Définir l'action suivante",
                    "Set Next Step",
                    "Ctrl+Shift+F5",
                    on && self.debugger.selected.is_some(),
                    Act::Debug(DebugCmd::NextStep),
                ),
                it(
                    "Définir le point d'arrêt",
                    "Set Breakpoint",
                    "Ctrl+F9",
                    on && self.may_edit_scripts(),
                    Act::Debug(DebugCmd::Breakpoint),
                ),
                it(
                    "Supprimer les points d'arrêt",
                    "Remove Breakpoints",
                    "Ctrl+Shift+F9",
                    self.paused_breakpoints() && self.may_edit_scripts(),
                    Act::Debug(DebugCmd::ClearBreakpoints),
                ),
                Sep,
                it(
                    "Modifier le script…",
                    "Edit Script…",
                    "Ctrl+F10",
                    on && self.may_edit_scripts(),
                    Act::Debug(DebugCmd::EditScript),
                ),
                // No check mark, on or off (SCR-02 v1.3 §2.6.2); enabled
                // (APP-01), without effect, while the debugger is closed.
                it(
                    "Désactiver les déclencheurs de script",
                    "Disable Script Triggers",
                    "",
                    self.may_edit_scripts(),
                    Act::Debug(DebugCmd::Triggers),
                ),
                Sep,
                checked(
                    it(
                        "Suspendre en cas d'erreur",
                        "Pause on Error",
                        "",
                        true,
                        Act::PauseOnError,
                    ),
                    self.debugger.pause_on_error,
                ),
            ],
        )
    }

    fn tools_menu(&self) -> Vec<Node> {
        let full = self.doc.as_ref().is_some_and(|d| d.db.full_access());
        let desktop = cfg!(not(target_arch = "wasm32"));
        vec![
            checked(
                it(
                    "Script Debugger",
                    "Script Debugger",
                    "",
                    self.may_debug(),
                    Act::Debugger,
                ),
                self.debugger.open,
            ),
            self.debug_commands(),
            it(
                "Visualiseur de données",
                "Data Viewer",
                "",
                self.may_debug(),
                Act::DataViewer,
            ),
            Sep,
            sub(
                "Menus personnalisés",
                "Custom Menus",
                // SCH-08 v1.6 §2.11: the sets, a check on the current one;
                // choosing one changes this window's bar, nothing is saved.
                std::iter::once(checked(
                    it(
                        "[Menus standard]",
                        "[Standard Menus]",
                        "",
                        self.mode() != Mode::Layout,
                        Act::InstallMenuSet(fmstore::menus::STANDARD_SET),
                    ),
                    !self.menu_sets().iter().any(|s| s.0 == self.menu_set_now()),
                ))
                .chain(self.menu_sets().into_iter().map(|(id, name)| {
                    checked(
                        item(
                            name,
                            "",
                            self.mode() != Mode::Layout,
                            Act::InstallMenuSet(id),
                        ),
                        id == self.menu_set_now(),
                    )
                }))
                .chain([
                    Sep,
                    it(
                        "Gérer les menus personnalisés…",
                        "Manage Custom Menus…",
                        "",
                        full,
                        Act::CustomMenus,
                    ),
                ])
                .collect(),
            ),
            Sep,
            it(
                "Enregistrer une copie au format XML…",
                "Save a Copy as XML…",
                "",
                full,
                Act::SaveXml,
            ),
            // APP-15 §2.1: full-access files only.
            it(
                "Rapport sur la structure des bases de données…",
                "Database Design Report…",
                "",
                full && desktop,
                Act::Ddr,
            ),
            // Encryption at rest: an encrypted copy, or a decrypted one.
            it(
                "Utilitaires Developer…",
                "Developer Utilities…",
                "",
                full,
                Act::DeveloperUtilities,
            ),
            it(
                "Créer une extension…",
                "Create Add-on…",
                "",
                full && desktop,
                Act::CreateAddon,
            ),
            // BaseCraft's install dialog (FileMaker's: Objects › Add-ons tab).
            it(
                "Extensions…",
                "Add-ons…",
                "",
                full && desktop && self.designer.is_none(),
                Act::Addons,
            ),
        ]
    }

    /// APP-13 §2.1: New Window and Hide Window greyed in a hidden
    /// window's menus; Show Window greyed until a window is hidden, then
    /// listing them; Bring All to Front enabled, doing nothing (🔸).
    fn window_menu(&self, ctx: &egui::Context) -> Vec<Node> {
        let shown = self.doc.is_some() && !self.is_hidden_front();
        let new = shown && self.engine.is_some();
        let hidden: Vec<Node> = self
            .hidden_windows()
            .into_iter()
            .chain(self.hidden_files())
            .enumerate()
            .map(|(k, n)| item(format!("{} {n}", k + 1), "", true, Act::ShowWindow(n)))
            .collect();
        let show = if hidden.is_empty() {
            grey("Afficher la fenêtre", "Show Window", "")
        } else {
            sub("Afficher la fenêtre", "Show Window", hidden)
        };
        let tile = !ctx.embed_viewports();
        let list = self
            .window_entries(ctx)
            .into_iter()
            .enumerate()
            .map(|(k, (name, front))| checked(item(name, "", true, Act::PickWindow(k)), front))
            .collect();
        vec![
            it("Nouvelle fenêtre", "New Window", "", new, Act::NewWindow),
            show,
            it(
                "Masquer la fenêtre",
                "Hide Window",
                "",
                shown,
                Act::HideWindow,
            ),
            it(
                "Réduire la fenêtre",
                "Minimize Window",
                "",
                true,
                Act::Minimize,
            ),
            Sep,
            it(
                "Juxtaposition horizontale",
                "Tile Horizontally",
                "Shift+F4",
                tile,
                Act::ArrangeWindows(fmstore::scripts::ARRANGE_TILE_H),
            ),
            it(
                "Juxtaposition verticale",
                "Tile Vertically",
                "",
                tile,
                Act::ArrangeWindows(fmstore::scripts::ARRANGE_TILE_V),
            ),
            it(
                "Superposer",
                "Cascade",
                "Shift+F5",
                tile,
                Act::ArrangeWindows(fmstore::scripts::ARRANGE_CASCADE),
            ),
            it("Premier plan", "Bring All to Front", "", true, Act::None),
            Sep,
            Node::Dyn(list),
        ]
    }

    /// Layout bar and View › Go to Layout: layout `i` (Browse, Find and
    /// Preview modes).
    /// OnLayoutExit runs first, on the layout being left; a False result
    /// keeps it (SCR-04 §2.3, §2.4).
    pub(crate) fn go_to_layout(&mut self, i: usize) {
        if i != self.layout && self.commit_then(move |a| a.go_to_layout(i)) {
            let t = self.layout_trigger(fmp12::triggers::event::LAYOUT_EXIT);
            let ok = self.run_pre(t, None, Default::default());
            if !self.or_later(ok, move |a| a.go_to_layout(i)) {
                return;
            }
            self.show_layout(i);
            self.fire(fmp12::triggers::event::LAYOUT_ENTER);
            self.fire(fmp12::triggers::event::RECORD_LOAD);
        }
    }

    pub(crate) fn run_menu(&mut self, ctx: &egui::Context, a: Act) {
        // What the menus grey, no key or button does.
        if !self.may_do(&a) {
            return;
        }
        if !self.run_layout_command(&a) {
            self.run_app(ctx, a);
        }
    }

    /// Runs the menu bar's enabled item at `path` (labels), as a click.
    #[cfg(test)]
    pub(crate) fn run_item(&mut self, ctx: &egui::Context, path: &[&str]) {
        fn find(nodes: &[Node], path: &[&str]) -> Option<(bool, Act)> {
            nodes.iter().find_map(|n| match n {
                Node::Item(i) if path.len() == 1 && i.label == path[0] => {
                    Some((i.on, i.act.clone()))
                }
                Node::Sub { label, items, .. } if label == path[0] => find(items, &path[1..]),
                Node::Dyn(v) => find(v, path),
                _ => None,
            })
        }
        let bar = self.menu_bar_model(ctx);
        let m = bar.iter().find(|m| m.label == path[0]).expect(path[0]);
        let (on, act) = find(&m.items, &path[1..]).unwrap_or_else(|| panic!("no {path:?}"));
        assert!(on, "{path:?} is greyed");
        self.run_menu(ctx, act);
    }

    /// Layout mode commands, on the layout being edited. False when `a`
    /// is not one, or no layout is being edited.
    fn run_layout_command(&mut self, a: &Act) -> bool {
        let (Some(ds), Some(d)) = (self.designer.as_mut(), self.doc.as_mut()) else {
            return false;
        };
        match a {
            Act::Undo => ds.undo(),
            Act::Redo => ds.redo(),
            // APP-08 v1.1 §2.3: Cut and Clear leave a selected part alone
            // (greyed); the Delete key deletes it.
            Act::Cut if !ds.has_selection() => {}
            Act::Clear if !ds.has_selection() => {}
            Act::Cut => {
                if let Err(e) = crate::fmclip::copy_layout(ds, d, None) {
                    self.error = Some(e);
                }
                ds.copy();
                ds.delete_selection();
            }
            Act::Copy => {
                if let Err(e) = crate::fmclip::copy_layout(ds, d, None) {
                    self.error = Some(e);
                }
                ds.copy();
            }
            Act::Paste => {
                if !crate::fmclip::paste_foreign(ds, d, None, &mut self.error) {
                    ds.paste();
                }
            }
            Act::Clear => ds.delete_selection(),
            Act::Duplicate => ds.duplicate(),
            Act::SelectAll => ds.select_all(),
            Act::Rulers => ds.show_rulers = !ds.show_rulers,
            Act::Grid => ds.show_grid = !ds.show_grid,
            Act::Snap => ds.snap_grid = !ds.snap_grid,
            Act::Inspector => ds.show_inspector = !ds.show_inspector,
            Act::NewInspector => {
                ds.extra_tab = crate::design::Tab::Position;
                prefs::set_flag(prefs::NEW_INSPECTOR, true);
            }
            Act::AccessibilityInspector => {
                let on = prefs::get().flag(prefs::A11Y_INSPECTOR);
                prefs::set_flag(prefs::A11Y_INSPECTOR, !on);
            }
            Act::ObjectsTab(t) => {
                ds.show_objects = !(ds.show_objects && ds.objects_tab == *t);
                ds.objects_tab = *t;
            }
            Act::Tool(t) => ds.set_tool(*t),
            Act::InsertAtOnce(t) => ds.insert_now(*t),
            Act::Part => ds.open_part_setup(),
            Act::Symbol(n) => ds.insert_symbol(d, *n),
            Act::OtherSymbol => ds.open_other_symbol(),
            Act::LayoutCalc => ds.open_layout_calc(),
            Act::InsertText => ds.insert_text_point(),
            Act::InsertControl(i) => ds.open_insert_control(*i),
            Act::MergeField => ds.open_merge_field(),
            Act::LayoutPicture => {
                if let Some((name, data)) = crate::container::pick_layout_picture() {
                    ds.insert_picture(d, &name, data);
                }
            }
            Act::MergeVariable => ds.insert_merge_variable(d),
            Act::LayoutNow(what) => {
                // P10, P19–P21: fixed text, 7.1 = 0.
                if let Some(v) = calc::functions::builtin_get(what) {
                    let t = engine::stored_text(&v, &d.db.locale);
                    ds.insert_layout_text(d, &t, t.clone(), 0, None);
                }
            }
            Act::EditPart(n) => ds.open_part_edit(*n),
            Act::SpecifyField => ds.specify_selected_field(),
            Act::PartSetup => ds.open_parts(),
            Act::TabSetup => ds.open_tab_setup_selected(),
            Act::SlideSetup => ds.open_slide_setup(),
            Act::ButtonSetup => ds.open_button_setup_selected(),
            Act::PopoverSetup => ds.open_popover_setup(),
            Act::ShowPopover => ds.show_popover(),
            Act::ButtonBarSetup => ds.open_button_bar_setup(),
            Act::WebSetup => ds.open_web_setup_selected(d),
            Act::PortalSetup => ds.open_portal_setup_selected(d),
            Act::ChartSetup => ds.open_chart_setup_selected(d),
            Act::ChangeTheme => ds.open_change_theme(d),
            Act::Conditional => ds.open_conditional(d),
            Act::SetTriggers => ds.open_triggers(),
            Act::NewLayout => ds.open_new_layout(d),
            Act::DuplicateLayout => ds.ask_duplicate(),
            Act::DeleteLayout => ds.open_delete_layout(),
            Act::LayoutSetup => ds.open_setup(),
            Act::TabOrder => ds.open_tab_order(),
            Act::SaveLayout => {
                ds.apply(d);
                self.dirty = true;
            }
            Act::RevertLayout => ds.ask = Some(Then::Revert),
            Act::Group => ds.group(),
            Act::Ungroup => ds.ungroup(),
            Act::AddToGroup => ds.add_to_group(),
            Act::RemoveFromGroup => ds.remove_from_group(),
            Act::InsertShape(k) => ds.insert_shape(*k),
            Act::CopyStyle => ds.copy_style(),
            Act::PasteStyle => ds.paste_style(),
            Act::RevertStyle => ds.revert_style(),
            Act::FormatPainter => ds.toggle_painter(),
            Act::ShowGuides => ds.show_guides = !ds.show_guides,
            Act::SnapGuides => ds.snap_guides ^= true,
            Act::DynamicGuides => ds.dynamic_guides ^= true,
            Act::PageBreaks => ds.show_page_breaks = !ds.show_page_breaks,
            Act::Lock(on) => ds.set_locked(*on),
            Act::Rotate => ds.rotate(),
            Act::Order { front, all_the_way } => ds.arrange_z(*front, *all_the_way),
            Act::Align(x) => ds.align(*x),
            Act::Distribute { horizontal } => ds.distribute(*horizontal),
            Act::ResizeTo(l, w, h) => ds.resize_to(*l, *w, *h),
            _ => return false,
        }
        true
    }

    /// Allow Formatting Bar (SCR-21 §2.4): a script may turn it off.
    pub(crate) fn formatting_bar_allowed(&self) -> bool {
        self.engine.as_ref().is_none_or(|e| e.allow_formatting_bar)
    }

    /// Whether the formatting bar can be shown now.
    pub(crate) fn formatting_bar_on(&self) -> bool {
        matches!(self.mode(), Mode::Browse | Mode::Layout) && self.formatting_bar_allowed()
    }

    fn run_app(&mut self, ctx: &egui::Context, a: Act) {
        let mode = self.mode();
        match a {
            Act::None => {}
            Act::Launch(tab) => {
                self.launch.tab = Some(tab);
                self.launch.open = self.doc.is_some();
            }
            Act::AddFavorite => {
                if let Some(p) = self.doc.as_ref().and_then(|d| d.path.as_ref()) {
                    let mut pr = prefs::get();
                    let s = p.to_string_lossy().into_owned();
                    if !pr.favorites.contains(&s) {
                        pr.favorites.push(s);
                        prefs::set(pr);
                    }
                }
            }
            Act::Remote(c) => self.remote_command(c),
            Act::Open => self.open_dialog(ctx),
            Act::Close => self.close_window(),
            Act::Save => self.save(ctx),
            Act::OpenPath(p) => {
                #[cfg(not(target_arch = "wasm32"))]
                self.open_path(std::path::Path::new(&p));
                #[cfg(target_arch = "wasm32")]
                let _ = p;
            }
            Act::ClearRecent => {
                let mut pr = prefs::get();
                pr.recent.clear();
                prefs::set(pr);
            }
            Act::ManageDatabase => self.open_manage_database(),
            Act::Containers => self.open_containers(),
            Act::ManageThemes => self.open_manage_themes(),
            Act::ManageLayouts => self.open_manage_layouts(ctx),
            Act::Security => self.open_security(),
            Act::ValueLists => self.open_value_lists(ctx),
            Act::CustomFunctions => self.open_custom_functions(ctx),
            Act::CustomMenus => self.open_custom_menus(ctx),
            Act::InstallMenuSet(set) => {
                self.win.menu_set = Some(set);
            }
            Act::DataSources => self.open_data_sources(ctx),
            Act::Print => self.steps_ui.print_dialog = Some(Default::default()),
            Act::PrintSetup => self.open_page_setup(),
            Act::ImportFile => self.pick_import_file(ctx),
            Act::ImportFolder => self.ask_import_folder(),
            Act::ImportXml => self.open_xml_import(None),
            Act::ImportOdbc => self.open_odbc_import(None),
            Act::Export => self.open_export(),
            Act::SaveAs { excel } => self.save_records_as(ctx, excel),
            Act::SaveCopy => self.menu_state.copy = Some((CopyKind::Copy, false)),
            Act::Recover => {
                #[cfg(not(target_arch = "wasm32"))]
                self.open_recover();
            }
            // Of the application, whichever window it is picked in.
            Act::Exit => {
                crate::windows::ask_quit(ctx);
            }
            Act::Undo => self.undo_redo(ctx, false),
            Act::Redo => self.undo_redo(ctx, true),
            Act::Copy if self.copy_record_on() => self.copy_record(),
            Act::CopyRecord => self.copy_record(),
            Act::CopyRequest => self.copy_request(),
            Act::Cut | Act::Copy | Act::Paste | Act::Clear | Act::SelectAll => {
                self.edit_field(&a);
            }
            Act::FindReplace => self.open_find_replace(),
            Act::FindAgain => self.find_again(ctx, false),
            Act::ReplaceFindAgain => self.find_again(ctx, true),
            Act::FindSelected => self.find_selected(),
            // (Never the container last clicked while a field is active.)
            Act::ExportField if self.menu_state.field.is_some() => self.export_active_field(),
            Act::ExportField | Act::InsertContainer => {
                let what = if matches!(a, Act::ExportField) {
                    container::Action::Export
                } else {
                    container::Action::Insert
                };
                if let (Some(tg), Some(d)) = (container::active(ctx), self.doc.as_mut())
                    && let folder = d.path.as_deref().and_then(std::path::Path::parent)
                    && container::perform(ctx, &mut d.db, what, tg, folder)
                {
                    crate::typed(ctx, tg.0, &mut self.dirty);
                }
            }
            Act::Preferences => self.prefs = Some(prefs::get()),
            Act::Spell(scope) => self.open_spelling(scope),
            Act::Dictionaries => self.open_dictionaries(),
            Act::UserDictionary => self.open_user_dictionary(),
            Act::FileOptions => self.open_file_options(),
            Act::ChangePassword => self.open_change_password(),
            Act::Mode(m) => match m {
                Mode::Browse => self.browse_mode(),
                // APP-01 §2.3: from Layout mode, after the save question.
                Mode::Find if mode == Mode::Layout => self.leave_layout(Then::Find),
                Mode::Preview if mode == Mode::Layout => self.leave_layout(Then::Preview),
                Mode::Find if mode != Mode::Find => self.enter_find(),
                Mode::Layout => self.enter_layout(),
                Mode::Preview if mode != Mode::Preview => self.toggle_preview(),
                _ => {}
            },
            Act::GoLayout(i) if mode == Mode::Layout => self.leave_layout(Then::Switch(i)),
            Act::GoLayout(i) => self.go_to_layout(i),
            Act::SetView(v) => self.set_view(v),
            Act::Toolbar => self.win.toolbar = !self.win.toolbar,
            Act::FormattingBar => self.menu_state.formatting_bar ^= true,
            Act::Show(i) => self.menu_state.show.0[i] ^= true,
            Act::Ruler => {
                self.app15.ruler ^= true;
                prefs::set_flag(prefs::BROWSE_RULER, self.app15.ruler);
            }
            Act::Orientation(v) => self.app15.orientation = Some(v),
            Act::OtherColor => self.open_other_color(ctx),
            Act::OtherNumber(spacing) => self.open_other_number(ctx, spacing),
            Act::UseSystemFormats => {
                let mut st = calc::functions::use_system_formats();
                st.toggle();
                calc::functions::set_use_system_formats(st.0);
            }
            Act::Help(url) => {
                crate::script_ui::open_url(url);
            }
            Act::About => self.app15.about = true,
            Act::Snapshot => self.save_snapshot(),
            Act::Mail => self.open_mail(),
            Act::Ddr => self.open_ddr(),
            Act::Fmt(f) => self.format_any(ctx, &f),
            Act::Customize => self.bar.customize = true,
            Act::Zoom(z) => {
                self.win.zoom = z.map_or(100, |up| crate::browse::zoom_step(self.win.zoom, up));
                self.fit_width = false;
            }
            Act::FitWidth => self.fit_width = !self.fit_width,
            Act::InsertNow(what) => self.insert_now(ctx, what),
            Act::FromIndex => self.open_index(ctx),
            Act::LastVisited => self.insert_last_visited(ctx),
            Act::NewRecord => self.new_record(),
            Act::DuplicateRecord => self.duplicate_record(),
            Act::Delete { all } => self.ask_delete(all),
            Act::Step { next } => self.step_record(next),
            Act::GoTo => self.ask_go_to(),
            Act::ShowAll => self.show_all(),
            Act::FindShowAll => {
                self.show_all();
                self.cancel_find();
            }
            Act::ShowOmitted => self.show_omitted(),
            Act::Omit => self.omit_record(),
            Act::OmitMultiple => self.ask_omit_multiple(),
            Act::ModifyLastFind => self.modify_last_find(),
            Act::SaveFind => self.ask_save_find(),
            Act::RunFind(id) => self.run_find(id),
            Act::EditSavedFinds => self.open_finds_manager(),
            Act::ClearRecentFinds => self.clear_recent_finds(),
            // ponytail: choosing an entry is 🔸 in FND-08 §2.6; it runs
            // that quick find again, as the spec expects.
            Act::QuickFind(q) => {
                self.bar.quick = q.clone();
                self.quick_find(&q);
            }
            Act::ClearQuickFinds => self.bar.quick_history.clear(),
            Act::Sort => self.open_sort(false),
            Act::Unsort => self.unsort(),
            Act::Replace => self.open_replace_contents(),
            Act::Relookup => self.ask_relookup(),
            Act::Revert => self.ask_revert(),
            Act::NewRequest => {
                let n = self.requests.len().max(self.req + 1);
                self.switch_request(n);
            }
            Act::DuplicateRequest => self.duplicate_request(),
            Act::GoNumber(to) => self.ask_go(to),
            Act::RevertRequest => self.m5.revert_request = true,
            Act::DeleteRequest => self.delete_request(),
            Act::PerformFind => self.perform_find(),
            Act::Constrain => {
                self.find_combined(Some(false));
            }
            Act::Extend => {
                self.find_combined(Some(true));
            }
            Act::LayoutStep { next } => {
                let n = self.doc.as_ref().map_or(0, |d| d.layouts.len());
                let i = if next {
                    self.layout + 1
                } else {
                    self.layout.wrapping_sub(1)
                };
                if i < n {
                    self.leave_layout(Then::Switch(i));
                }
            }
            Act::Workspace => {
                self.open_workspace();
                focus_tool_window(ctx, workspace::KEY);
            }
            Act::RunScript(id) => self.pending_script = Some(id),
            // As a button's step.
            Act::ItemStep(s) => self.pending_step = Some(*s),
            Act::Debugger => {
                self.debugger.open = !self.debugger.open;
                focus_tool_window(ctx, debugger::KEY);
            }
            Act::Debug(c) => self.debug_command(c),
            Act::DebugGo(how) => self.debug_go(how, ctx.input(|i| i.time)),
            Act::PauseOnError => {
                let on = !self.debugger.pause_on_error;
                self.debugger.pause_on_error = on;
                if let Some(a) = self.active.as_mut() {
                    a.run.pause_on_error = on;
                }
            }
            Act::DataViewer => {
                self.data_viewer = true;
                focus_tool_window(ctx, DATA_VIEWER);
            }
            Act::SaveXml => self.save_xml(),
            #[cfg(not(target_arch = "wasm32"))]
            Act::CreateAddon => self.create_addon(),
            Act::Addons => self.open_addons(),
            Act::DeveloperUtilities => {
                if self.doc.as_ref().is_some_and(|d| d.file.is_encrypted()) {
                    self.save_copy_encrypted(ctx, None, true, None);
                } else {
                    self.open_encrypt_copy();
                }
            }
            Act::SortBy(f, desc) => {
                let o = if desc {
                    engine::Order::Descending
                } else {
                    engine::Order::Ascending
                };
                self.sort_by(f, o);
            }
            Act::SortByList(f, list) => self.sort_by_list(f, list),
            Act::MatchField(f, how) => self.find_matching(f, how),
            Act::Operator(op) => self.insert_operator(ctx, op),
            Act::SpellPick(w) => self.spell_pick(ctx, &w),
            Act::SpellIgnore(w) => spelling_ui::ignore_word(&w),
            Act::SpellLearn(w) => self.error = spelling_ui::learn_word(&w).err(),
            Act::NewWindow => self.new_window(),
            Act::HideWindow => self.hide_window(),
            Act::ShowWindow(n) => self.show_window(&n),
            Act::Minimize => ctx.send_viewport_cmd(egui::ViewportCommand::Minimized(true)),
            Act::ArrangeWindows(how) => self.arrange_windows(ctx, how),
            Act::PickWindow(k) => self.pick_window(ctx, k),
            // Layout mode commands with no layout being edited.
            _ => {}
        }
    }

    /// Each frame before the menus: the field being edited, kept while a
    /// menu or pop-up is open.
    pub(crate) fn track_active_field(&mut self, ctx: &egui::Context) {
        if let Some((f, a, back)) = self.menu_state.edit.take() {
            self.menu_state.field = Some(f);
            if back {
                if let Some(mut st) = egui::TextEdit::load_state(ctx, f.id) {
                    st.cursor.set_char_range(self.menu_state.selection);
                    st.store(ctx, f.id);
                }
                // APP-11 §2.5: the copied selection as RTF too.
                if (matches!(a, Act::Copy) || matches!(a, Act::Cut) && !self.prohibited(f))
                    && let Some(r) = self.selection_rtf(ctx, f)
                {
                    crate::fmclip::add_rtf_later(ctx, r);
                }
                return send_to_field(ctx, f, &a);
            }
            ctx.memory_mut(|m| m.request_focus(f.id));
            self.menu_state.edit = Some((f, a, true));
            return;
        }
        if egui::Popup::is_any_open(ctx) {
            return;
        }
        let focused = ctx.memory(|m| m.focused());
        self.menu_state.field = toolbar::last_focus(ctx).filter(|f| Some(f.id) == focused);
        self.menu_state.selection = self.menu_state.field.and_then(|f| {
            egui::TextEdit::load_state(ctx, f.id).and_then(|st| st.cursor.char_range())
        });
    }

    /// Edit › Cut, Copy, Paste, Clear, Select All on the field being
    /// edited, next frame ([`Self::send_to_field`]).
    fn edit_field(&mut self, a: &Act) {
        self.menu_state.edit = self.menu_state.field.map(|f| (f, a.clone(), false));
    }

    /// File › Save a Copy As…: FileMaker's additions to the system's save
    /// dialog (VIS-63), in BaseCraft's own dialog before it: « Enregistrer
    /// sous : » (the copy's type) and « Après l'enregistrement : » (open the
    /// copy; e-mail it, greyed). Their places as in VIS-63's bottom band.
    pub(crate) fn copy_dialog(&mut self, ctx: &egui::Context) {
        use crate::wpf::{self, INK, at};
        let Some((mut chosen, mut open)) = self.menu_state.copy else {
            return;
        };
        let mut done = None;
        let title = l("Enregistrer une copie", "Save a Copy As");
        let shut = wpf::dialog(ctx, "save_copy_as", &title, [470.0, 120.0], |ui| {
            let o = wpf::origin(ui);
            let name = |k| {
                let s = crate::tr(match k {
                    CopyKind::Compacted => "compacted copy (smaller)",
                    CopyKind::Clone => "clone (no records)",
                    CopyKind::SelfContained => "self-contained copy (single file)",
                    _ => "copy of current file",
                });
                let mut c = s.chars();
                c.next()
                    .map_or(String::new(), |f| f.to_uppercase().chain(c).collect())
            };
            let kinds = [
                CopyKind::Copy,
                CopyKind::Compacted,
                CopyKind::Clone,
                CopyKind::SelfContained,
            ];
            let names = kinds.map(name);
            let items: Vec<_> = kinds
                .iter()
                .zip(&names)
                .map(|(&k, n)| (k, n.as_str(), k == chosen))
                .collect();
            wpf::text(ui, o, 12.0, 45.0, &l("Enregistrer sous :", "Save a:"), INK);
            let r = at(o, [105.0, 42.0, 246.0, 21.0]);
            if let Some(k) = wpf::combo(ui, r, "save_copy_kind", &name(chosen), true, &items) {
                chosen = k;
            }
            let after = l("Après l'enregistrement :", "After saving:");
            wpf::text(ui, o, 12.0, 71.0, &after, INK);
            let auto = l(
                "Ouverture automatique du fichier",
                "Automatically open file",
            );
            wpf::check(ui, o, 138.0, 71.0, &auto, &mut open, true);
            // ponytail: no e-mail client is driven; greyed.
            let mail = l(
                "Créer un courrier élec. avec le fichier joint",
                "Create email with file as attachment",
            );
            wpf::check(ui, o, 138.0, 91.0, &mail, &mut false, false);
            if wpf::button(ui, at(o, [306.0, 118.0, 75.0, 23.0]), "OK", true, true).clicked() {
                done = Some(true);
            }
            let r = at(o, [387.0, 118.0, 75.0, 23.0]);
            if wpf::button(ui, r, &l("Annuler", "Cancel"), true, false).clicked() {
                done = Some(false);
            }
        });
        self.menu_state.copy = Some((chosen, open));
        if shut {
            done = Some(false);
        }
        if let Some(save) = done {
            self.menu_state.copy = None;
            if !save {
                return;
            }
            // The system's save dialog next, then the copy opened if asked.
            #[cfg(not(target_arch = "wasm32"))]
            if let Some(d) = self.doc.as_ref() {
                let name = format!("{} {}.fmp12", d.name, l("copie", "Copy"));
                let Some(t) = crate::launch::save_file(
                    rfd::FileDialog::new()
                        .set_title(l("Nom de la copie :", "Name of the copy:"))
                        .add_filter("FileMaker", &["fmp12"])
                        .set_file_name(&name),
                ) else {
                    return;
                };
                self.save_copy_to(ctx, t, chosen, open);
                return;
            }
            self.save_to(ctx, true, None, chosen, true);
        }
    }

    /// The copy written at `t`, then opened if asked (`open`): all of it
    /// once the open record is committed.
    #[cfg(not(target_arch = "wasm32"))]
    fn save_copy_to(
        &mut self,
        ctx: &egui::Context,
        t: std::path::PathBuf,
        kind: CopyKind,
        open: bool,
    ) {
        let (c, to) = (ctx.clone(), t.clone());
        let ok = self.commit_record();
        if !self.or_later(ok, move |a| a.save_copy_to(&c, to, kind, open)) {
            return;
        }
        self.steps_ui.saved = None;
        self.save_to(ctx, true, Some(t.clone()), kind, true);
        if open && self.steps_ui.saved == Some(0) {
            self.open_path(&t);
        }
    }
}

/// The field being edited receives what its keys send (Paste asks the
/// system for the clipboard, as Ctrl+V does).
fn send_to_field(ctx: &egui::Context, f: toolbar::Focus, a: &Act) {
    ctx.memory_mut(|m| m.request_focus(f.id));
    let key = |key, modifiers| egui::Event::Key {
        key,
        physical_key: None,
        pressed: true,
        repeat: false,
        modifiers,
    };
    let event = match a {
        // A Format command: the keyboard back, nothing sent.
        Act::None => return,
        Act::Cut => egui::Event::Cut,
        Act::Copy => egui::Event::Copy,
        Act::Clear => key(egui::Key::Delete, egui::Modifiers::NONE),
        Act::SelectAll => key(egui::Key::A, egui::Modifiers::COMMAND),
        _ => return ctx.send_viewport_cmd(egui::ViewportCommand::RequestPaste),
    };
    ctx.input_mut(|i| i.events.push(event));
}

/// Format › Orientation (Layout mode), APP-15 §2.7: enabled with a text
/// object selected, *Horizontalement* checked. *Transversalement* stays
/// greyed: what it does and how it is stored are 🔸.
/// APP-15 v1.1 §2.7.1: enabled with a text object selected, and from
/// then on with nothing selected too, `last` (the last choice, `true`
/// *Transversalement*) checked. ponytail: 🔸 its effect on Latin text is
/// not known, so it only keeps the choice.
pub(crate) fn orientation_items(
    ds: Option<&crate::design::Designer>,
    last: Option<bool>,
) -> Vec<Node> {
    let text = ds.is_some_and(crate::design::Designer::text_selected);
    let on = text || last.is_some();
    let vertical = last == Some(true);
    vec![
        checked(
            it(
                "Horizontalement",
                "Horizontal",
                "",
                on,
                Act::Orientation(false),
            ),
            on && !vertical,
        ),
        checked(
            it(
                "Transversalement (texte asiatique uniquement)",
                "Vertical (Asian text only)",
                "",
                on,
                Act::Orientation(true),
            ),
            vertical,
        ),
    ]
}

/// Help (APP-15 §2.2), the same in every mode. FileMaker's Claris items
/// (registration, community, consultants, support, licence) are left
/// out and the rest named for BaseCraft; the web items open BaseCraft's
/// own repository pages, those it has no page for stay greyed.
fn help_menu() -> Vec<Node> {
    use crate::app15::{DOCS, ISSUES, REPO};
    vec![
        it(
            "Aide BaseCraft",
            "BaseCraft Help",
            "F1",
            true,
            Act::Help(REPO),
        ),
        grey("Raccourcis clavier", "Keyboard Shortcuts", ""),
        Sep,
        grey("Ressources d'apprentissage", "Learning Resources", ""),
        it(
            "Documentation produit",
            "Product Documentation",
            "",
            true,
            Act::Help(DOCS),
        ),
        Sep,
        it(
            "Envoyer des commentaires",
            "Send Feedback",
            "",
            true,
            Act::Help(ISSUES),
        ),
        grey("Rechercher les mises à jour…", "Check for Updates…", ""),
        Sep,
        it(
            "À propos de BaseCraft…",
            "About BaseCraft…",
            "",
            true,
            Act::About,
        ),
    ]
}

/// The menu bar of each mode against APP-01's annexes A–D (the menus as
/// FileMaker 26 shows them, file `a1`: a record shown, no field active,
/// all records, unsorted, a form-only layout). Every difference must be
/// listed in `tests/app01/known.tsv` with its reason, and every listed
/// difference must still occur.
/// The app's command for a standard command id (SCH-08 v1.5 §2.8);
/// `None` for an id it does not know.
fn command_act(id: u32) -> Option<Act> {
    use fmstore::menus::cmd::*;
    Some(match id {
        UNDO => Act::Undo,
        REDO => Act::Redo,
        CUT => Act::Cut,
        COPY => Act::Copy,
        PASTE => Act::Paste,
        CLEAR => Act::Clear,
        SELECT_ALL => Act::SelectAll,
        EXPORT_FIELD => Act::ExportField,
        PREFERENCES => Act::Preferences,
        BROWSE_MODE => Act::Mode(Mode::Browse),
        FIND_MODE => Act::Mode(Mode::Find),
        LAYOUT_MODE => Act::Mode(Mode::Layout),
        PREVIEW_MODE => Act::Mode(Mode::Preview),
        VIEW_FORM => Act::SetView(View::Form),
        VIEW_LIST => Act::SetView(View::List),
        VIEW_TABLE => Act::SetView(View::Table),
        TOOLBAR => Act::Toolbar,
        CUSTOMIZE_TOOLBAR => Act::Customize,
        ACTUAL_SIZE => Act::Zoom(None),
        ZOOM_IN => Act::Zoom(Some(true)),
        ZOOM_OUT => Act::Zoom(Some(false)),
        FIND_REPLACE => Act::FindReplace,
        FIND_AGAIN => Act::FindAgain,
        REPLACE_FIND_AGAIN => Act::ReplaceFindAgain,
        FIND_SELECTED => Act::FindSelected,
        DICTIONARIES => Act::Dictionaries,
        USER_DICTIONARY => Act::UserDictionary,
        DUPLICATE => Act::Duplicate,
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::expect_used)]

    use super::*;

    /// One menu line: its path (separators numbered among their
    /// siblings), shortcut, greyed, checked.
    #[derive(Debug, Clone)]
    struct Row {
        path: String,
        keys: String,
        grey: bool,
        checked: bool,
    }

    fn label(s: &str) -> String {
        let s = s.replace('’', "'").replace('…', "...");
        if s.starts_with("<liste dynamique") {
            return "<liste dynamique>".into();
        }
        s.split_whitespace().collect::<Vec<_>>().join(" ")
    }

    /// Shift as Maj, modifiers in one order (the annexes mix them).
    fn shortcut(s: &str) -> String {
        if s.is_empty() {
            return String::new();
        }
        let mut parts: Vec<&str> = s
            .split('+')
            .map(|p| if p == "Shift" { "Maj" } else { p })
            .collect();
        let key = parts.pop().unwrap();
        parts.sort_unstable();
        parts.push(key);
        parts.join("+")
    }

    /// Paths of a tree, built level by level. A label met again among its
    /// siblings (Format › Alignment's two « Centré ») gets ` #2`.
    #[derive(Default)]
    struct Paths {
        names: Vec<String>,
        seps: Vec<usize>,
        seen: Vec<Vec<String>>,
    }

    impl Paths {
        /// The path of `label` at `depth` (0 = a menu).
        fn at(&mut self, depth: usize, label: &str) -> String {
            self.names.truncate(depth);
            self.seps.resize(depth + 1, 0);
            self.seen.resize(depth + 1, Vec::new());
            let name = if label == "----" {
                self.seps[depth] += 1;
                format!("----#{}", self.seps[depth])
            } else {
                let n = self.seen[depth].iter().filter(|s| *s == label).count();
                self.seen[depth].push(label.to_string());
                if n == 0 {
                    label.to_string()
                } else {
                    format!("{label} #{}", n + 1)
                }
            };
            self.names.push(name);
            self.seps.push(0);
            self.seen.push(Vec::new());
            self.names.join(" > ")
        }
    }

    /// An annex as rows. Colour swatches (no label) and the current size
    /// item of Format › Size ("16 pt", a dynamic item) are left out.
    fn annex(text: &str) -> Vec<Row> {
        let mut out = Vec::new();
        let mut paths = Paths::default();
        for line in text.lines() {
            if let Some(m) = line.strip_prefix("== ") {
                paths.at(0, m.trim());
                continue;
            }
            let indent = line.len() - line.trim_start().len();
            let depth = match indent {
                0..=2 => 1,
                3..=6 => 2,
                _ => 3,
            };
            let mut s = line.trim().to_string();
            let (mut grey, mut checked) = (false, false);
            loop {
                if let Some(x) = s.strip_suffix("(gris)") {
                    grey = true;
                    s = x.trim_end().to_string();
                } else if let Some(x) = s.strip_suffix("(coché)") {
                    checked = true;
                    s = x.trim_end().to_string();
                } else {
                    break;
                }
            }
            let mut keys = String::new();
            if s.ends_with(']')
                && let Some(i) = s.rfind("   [")
            {
                keys = s[i + 4..s.len() - 1].to_string();
                s.truncate(i);
            }
            let l = label(&s);
            if l.is_empty()
                || l.strip_suffix(" pt")
                    .is_some_and(|n| n.parse::<u32>().is_ok())
            {
                continue;
            }
            out.push(Row {
                path: paths.at(depth, &l),
                keys: shortcut(&keys),
                grey,
                checked,
            });
        }
        out
    }

    fn rows(bar: &[Menu]) -> Vec<Row> {
        fn walk(nodes: &[Node], depth: usize, paths: &mut Paths, out: &mut Vec<Row>) {
            for n in nodes {
                let (l, keys, grey, checked, kids) = match n {
                    Sep => ("----".to_string(), String::new(), false, false, None),
                    Node::Dyn(_) => (
                        "<liste dynamique>".into(),
                        String::new(),
                        false,
                        false,
                        None,
                    ),
                    // Colour swatches (no label), left out as in `annex`.
                    Node::Item(i) if i.label.is_empty() => continue,
                    Node::Item(i) => (label(&i.label), i.keys.clone(), !i.on, i.checked, None),
                    Node::Sub {
                        label: s,
                        on,
                        items,
                    } => (label(s), String::new(), !on, false, Some(items)),
                };
                out.push(Row {
                    path: paths.at(depth, &l),
                    keys: shortcut(&keys),
                    grey,
                    checked,
                });
                if let Some(items) = kids {
                    walk(items, depth + 1, paths, out);
                }
            }
        }
        let mut out = Vec::new();
        let mut paths = Paths::default();
        for m in bar {
            paths.at(0, &m.label);
            walk(&m.items, 1, &mut paths, &mut out);
        }
        out
    }

    /// Differences, as `path \t kind` ("grey": BaseCraft greys an item
    /// FileMaker enables; "enabled", "checked", "unchecked", "keys …",
    /// "missing", "extra", "order").
    fn diff(want: &[Row], got: &[Row]) -> Vec<String> {
        let mut out = Vec::new();
        let find = |rows: &[Row], p: &str| rows.iter().position(|r| r.path == p);
        for w in want {
            let Some(g) = find(got, &w.path).map(|i| &got[i]) else {
                // Missing: the topmost only (a missing submenu's items are
                // not listed one by one).
                let parent = w.path.rsplit_once(" > ").map_or("", |p| p.0);
                if !parent.contains(" > ") || find(got, parent).is_some() {
                    out.push(format!("{}\tmissing", w.path));
                }
                continue;
            };
            if g.keys != w.keys {
                out.push(format!("{}\tkeys {}", w.path, g.keys));
            }
            match (w.grey, g.grey) {
                (false, true) => out.push(format!("{}\tgrey", w.path)),
                (true, false) => out.push(format!("{}\tenabled", w.path)),
                _ => {}
            }
            match (w.checked, g.checked) {
                (false, true) => out.push(format!("{}\tchecked", w.path)),
                (true, false) => out.push(format!("{}\tunchecked", w.path)),
                _ => {}
            }
        }
        // Items of BaseCraft's own: the topmost only.
        for g in got {
            let parent = g.path.rsplit_once(" > ").map_or("", |p| p.0);
            let known_parent = !parent.contains(" > ") || find(want, parent).is_some();
            if find(want, &g.path).is_none() && known_parent {
                out.push(format!("{}\textra", g.path));
            }
        }
        let common: Vec<&str> = got
            .iter()
            .filter(|g| find(want, &g.path).is_some())
            .map(|g| g.path.as_str())
            .collect();
        let order: Vec<&str> = want
            .iter()
            .filter(|w| find(got, &w.path).is_some())
            .map(|w| w.path.as_str())
            .collect();
        if let Some(i) = (0..common.len()).find(|i| common[*i] != order[*i]) {
            out.push(format!("{}\torder", common[i]));
        }
        out
    }

    /// A file like the annexes' `a1`: one table, 77 records, a form-only
    /// layout, the file saved on disk.
    fn a1() -> App {
        let bytes = fmp12::schema_edit::new_file("a1").unwrap();
        let mut app = App::default();
        app.open("a1".into(), bytes);
        let d = app.doc.as_mut().unwrap();
        d.path = Some("a1.fmp12".into());
        d.layouts[0].options |= fmp12::layouts::setup::NO_LIST | fmp12::layouts::setup::NO_TABLE;
        let t = app.table().unwrap();
        let d = app.doc.as_mut().unwrap();
        for _ in 0..77 {
            d.db.new_record(t).unwrap();
        }
        app
    }

    /// APP-13 v1.1 §2.4 (I01–I06): View › Inspectors › New Inspector
    /// opens a floating « Inspector »; the Accessibility Inspector is
    /// checked while open, its controls greyed with nothing selected.
    /// Browse mode hides both, Layout mode shows them again; the file is
    /// not changed; the preferences keep them, open or closed.
    #[test]
    fn extra_inspectors() {
        use crate::prefs::{A11Y_INSPECTOR, NEW_INSPECTOR, set_flag};
        use egui_kittest::kittest::{NodeT, Queryable};
        set_flag(NEW_INSPECTOR, false);
        set_flag(A11Y_INSPECTOR, false);
        let mut h = crate::ui_tests::harness_for(crate::ui_tests::shop_app());
        h.run_steps(3);
        h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::L);
        h.run_steps(3);
        let ctx = h.ctx.clone();
        let before = h.state().doc.as_ref().unwrap().file.bytes().to_vec();
        let id = h.state().designer.as_ref().unwrap().layout.objects[0].id;
        h.state_mut().designer.as_mut().unwrap().select([id]);
        let a11y_item = |app: &mut App| {
            let v = app.view_menu();
            fn find(nodes: &[Node]) -> Option<bool> {
                nodes.iter().find_map(|n| match n {
                    Node::Item(i) if matches!(i.act, Act::AccessibilityInspector) => {
                        Some(i.checked)
                    }
                    Node::Sub { items, .. } | Node::Dyn(items) => find(items),
                    _ => None,
                })
            }
            find(&v).unwrap()
        };
        assert!(!a11y_item(h.state_mut()));
        h.state_mut().run_menu(&ctx, Act::NewInspector);
        h.state_mut().run_menu(&ctx, Act::AccessibilityInspector);
        h.run_steps(3);
        assert!(a11y_item(h.state_mut()), "I04 checked");
        let shown = |h: &egui_kittest::Harness<'_, App>, title: &str| {
            h.query_all_by_role(egui::accesskit::Role::Window)
                .any(|w| w.accesskit_node().label().as_deref() == Some(title))
        };
        let a11y = crate::design::panes::t("Accessibility Inspector");
        let plus = crate::design::panes::t("Click to select...");
        assert!(shown(&h, "Inspector") && shown(&h, a11y), "I01, I04");
        assert!(
            !h.get_by_label(plus).accesskit_node().is_disabled(),
            "I04 selected"
        );
        h.state_mut().designer.as_mut().unwrap().select([]);
        h.run_steps(2);
        assert!(
            h.get_by_label(plus).accesskit_node().is_disabled(),
            "I04 nothing selected"
        );
        h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::B);
        h.run_steps(3);
        assert!(!shown(&h, "Inspector") && !shown(&h, a11y), "I05");
        h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::L);
        h.run_steps(3);
        assert!(shown(&h, "Inspector") && shown(&h, a11y), "I05 back");
        let p = prefs::get();
        assert!(p.flag(NEW_INSPECTOR) && p.flag(A11Y_INSPECTOR), "I06");
        assert_eq!(h.state().doc.as_ref().unwrap().file.bytes(), &before[..]);
        h.state_mut().run_menu(&ctx, Act::AccessibilityInspector);
        h.run_steps(3);
        assert!(!shown(&h, a11y) && !prefs::get().flag(A11Y_INSPECTOR));
        set_flag(NEW_INSPECTOR, false);
    }

    /// FND-01 §2.9 (J15–J19): in Find mode, Insert › Current Date, Time
    /// and User Name type the text itself into the active request field
    /// (never `//`); greyed with no field active.
    #[test]
    fn find_mode_insert_now() {
        let ctx = egui::Context::default();
        let mut app = a1();
        app.enter_find();
        let on = |app: &mut App, ctx: &egui::Context| {
            app.insert_menu(ctx).iter().any(|n| {
                matches!(n, Node::Item(i) if matches!(i.act, Act::InsertNow("Current Date")) && i.on)
            })
        };
        assert!(!on(&mut app, &ctx));
        let f = crate::toolbar::Focus {
            id: egui::Id::NULL.with("find_field"),
            record: None,
            find: Some(1),
        };
        app.menu_state.field = Some(f);
        assert!(on(&mut app, &ctx));
        crate::toolbar::set_focus(&ctx, f);
        app.insert_now(&ctx, "Current Date");
        let d = &app.doc.as_ref().unwrap().db;
        let t = app.table().unwrap();
        let today =
            engine::stored_text(&d.eval_source("Get ( CurrentDate )", t, 0, None), &d.locale);
        assert_eq!(app.request[&1], today);
        assert!(!today.is_empty() && today != "//");
        // J18: date, a space, time.
        crate::toolbar::insert_at_cursor(&ctx, f.id, app.request.get_mut(&1).unwrap(), " ");
        app.insert_now(&ctx, "Current Time");
        let v = &app.request[&1];
        assert!(
            v.starts_with(&format!("{today} ")) && v.len() > today.len() + 1,
            "{v}"
        );
    }

    /// FND-01 v1.5 §2.9.1: in a number request field, Current Date and
    /// Current Time insert the text in the file's formats (`15/12/2026`,
    /// `20:16:41` in a French file), whatever the field's type.
    #[test]
    fn find_mode_insert_now_in_a_number_field() {
        let ctx = egui::Context::default();
        let mut app = a1();
        let t = app.table().unwrap();
        let d = app.doc.as_mut().unwrap();
        d.db.locale.elements = Some(calc::value::preset(24));
        let number =
            d.db.table(t)
                .unwrap()
                .fields
                .iter()
                .find(|f| f.data_type == fmp12::schema::DataType::Number);
        let key = number.map_or(1, |f| f.id);
        app.enter_find();
        let f = crate::toolbar::Focus {
            id: egui::Id::NULL.with("find_number"),
            record: None,
            find: Some(key),
        };
        app.menu_state.field = Some(f);
        crate::toolbar::set_focus(&ctx, f);
        app.insert_now(&ctx, "Current Date");
        let date = app.request[&key].clone();
        let b = date.as_bytes();
        assert!(
            date.len() == 10 && b[2] == b'/' && b[5] == b'/',
            "dd/mm/yyyy: {date}"
        );
        app.request.insert(key, String::new());
        crate::toolbar::set_focus(&ctx, f);
        app.insert_now(&ctx, "Current Time");
        let time = &app.request[&key];
        let b = time.as_bytes();
        assert!(
            time.len() == 8 && b[2] == b':' && b[5] == b':',
            "hh:mm:ss: {time}"
        );
    }

    /// LAY-07 v1.2 §2.7: list and table views not allowed by Layout Setup
    /// are greyed in the View menu; Form view is checked.
    #[test]
    fn views_not_allowed_are_greyed() {
        let ctx = egui::Context::default();
        ctx.set_embed_viewports(false);
        i18n::set_french(Some(false));
        let mut app = a1();
        app.enforce_view();
        for (path, want) in [
            ("View > View as Form", (false, true)),
            ("View > View as List", (true, false)),
            ("View > View as Table", (true, false)),
        ] {
            assert_eq!(row(&mut app, &ctx, path), Some(want), "{path}");
        }
        i18n::set_french(None);
    }

    /// LOC-01 v1.4 §2.10: Format › Use System Formats only when the file's
    /// formats differ from the system's; it toggles the state, checked.
    #[test]
    fn use_system_formats_item() {
        let ctx = egui::Context::default();
        ctx.set_embed_viewports(false);
        i18n::set_french(Some(false));
        let mut app = a1();
        let path = "Format > Use System Formats";
        let differ = app.doc.as_ref().unwrap().db.formats_differ();
        assert_eq!(row(&mut app, &ctx, path).is_some(), differ);
        let d = app.doc.as_mut().unwrap();
        let mut other = d.db.file_locale().clone();
        other.currency_symbol.push('x');
        d.db.locale.elements = Some(Box::leak(Box::new(other)));
        calc::functions::set_use_system_formats(true);
        assert_eq!(row(&mut app, &ctx, path), Some((false, true)));
        app.run_menu(&ctx, Act::UseSystemFormats);
        assert!(!calc::functions::use_system_formats().0);
        assert_eq!(row(&mut app, &ctx, path), Some((false, false)));
        calc::functions::set_use_system_formats(true);
        i18n::set_french(None);
    }

    /// A row of the bar, by path: (greyed, checked).
    fn row(app: &mut App, ctx: &egui::Context, path: &str) -> Option<(bool, bool)> {
        rows(&app.menu_bar_model(ctx))
            .into_iter()
            .find(|r| r.path == path)
            .map(|r| (r.grey, r.checked))
    }

    /// APP-15 §2.2 (D04, D05): Help is the same in every mode, named for
    /// BaseCraft; About opens the box.
    #[test]
    fn app15_help_menu() {
        let ctx = egui::Context::default();
        ctx.set_embed_viewports(false);
        prefs::get();
        i18n::set_french(Some(false));
        let help = |app: &mut App| -> Vec<(String, bool)> {
            rows(&app.menu_bar_model(&ctx))
                .into_iter()
                .filter(|r| r.path.starts_with("Help > "))
                .map(|r| (r.path, r.grey))
                .collect()
        };
        let mut app = a1();
        let browse = help(&mut app);
        app.enter_find();
        assert_eq!(help(&mut app), browse);
        let mut app = a1();
        app.enter_layout();
        assert_eq!(help(&mut app), browse);
        let mut app = a1();
        app.toggle_preview();
        assert_eq!(help(&mut app), browse);
        i18n::set_french(None);
        assert!(
            browse
                .iter()
                .all(|(p, _)| !p.contains("Claris") && !p.contains("FileMaker"))
        );
        for on in [
            "Help > BaseCraft Help",
            "Help > Product Documentation",
            "Help > Send Feedback",
            "Help > About BaseCraft...",
        ] {
            assert!(browse.iter().any(|(p, g)| p == on && !g), "{on}");
        }
        for url in [crate::app15::REPO, crate::app15::DOCS, crate::app15::ISSUES] {
            assert!(url.starts_with("https://github.com/ripleyXLR8/basecraft"));
        }
        app.run_menu(&ctx, Act::About);
        assert!(app.app15.about);
    }

    /// APP-15 §2.6 (R01–R03): View › Ruler in Browse and Find mode, kept
    /// across modes and in a new window; Layout mode has Rulers instead;
    /// greyed in Preview mode.
    #[test]
    fn app15_ruler() {
        let ctx = egui::Context::default();
        ctx.set_embed_viewports(false);
        prefs::get();
        i18n::set_french(Some(false));
        let mut app = a1();
        let before = app.doc.as_ref().unwrap().file.bytes().to_vec();
        let r = "View > Ruler";
        assert_eq!(row(&mut app, &ctx, r), Some((false, false)));
        app.run_menu(&ctx, Act::Ruler);
        assert_eq!(row(&mut app, &ctx, r), Some((false, true)), "R01");
        app.enter_find();
        assert_eq!(row(&mut app, &ctx, r), Some((false, true)), "R02 Find");
        app.enter_layout();
        assert_eq!(row(&mut app, &ctx, r), None, "R02 Layout");
        assert!(row(&mut app, &ctx, "View > Rulers").is_some());
        app.browse_mode();
        assert_eq!(row(&mut app, &ctx, r), Some((false, true)), "R02 back");
        app.new_window();
        assert_eq!(app.window_names().len(), 2);
        assert_eq!(row(&mut app, &ctx, r), Some((false, true)), "R03");
        app.toggle_preview();
        assert_eq!(row(&mut app, &ctx, r), Some((true, false)));
        i18n::set_french(None);
        // The window chrome only: the file is not changed.
        assert_eq!(app.doc.as_ref().unwrap().file.bytes(), &before[..]);
    }

    /// APP-15 §2.7 (C01): Format › Orientation, Layout mode, enabled and
    /// *Horizontalement* checked with a text object selected.
    #[test]
    fn app15_orientation() {
        use fmp12::layouts::{Bounds, LayoutObject, kind};
        let ctx = egui::Context::default();
        ctx.set_embed_viewports(false);
        let mut app = crate::ui_tests::shop_app();
        app.enter_layout();
        prefs::get();
        i18n::set_french(Some(false));
        let h = "Format > Orientation > Horizontal";
        let v = "Format > Orientation > Vertical (Asian text only)";
        assert_eq!(row(&mut app, &ctx, h), Some((true, false)));
        let ds = app.designer.as_mut().unwrap();
        ds.layout.objects.push(LayoutObject {
            id: 300,
            kind: kind::TEXT,
            text: Some("kU0".into()),
            bounds: Bounds {
                top: 10.0,
                left: 10.0,
                bottom: 30.0,
                right: 80.0,
            },
            ..Default::default()
        });
        ds.select([300]);
        assert_eq!(row(&mut app, &ctx, h), Some((false, true)));
        // v1.1 §2.7.1: *Transversalement* enabled too.
        assert_eq!(row(&mut app, &ctx, v), Some((false, false)));
        i18n::set_french(None);
    }

    /// APP-15 §2.7 (C02, C03): Other Color… is enabled with text selected
    /// in a field, checked when the colour is none of the swatches; the
    /// dialog opens on the selection's colour, and OK colours the text as
    /// a swatch does.
    #[test]
    fn app15_other_color() {
        use crate::textstyle::Fmt;
        let ctx = egui::Context::default();
        ctx.set_embed_viewports(false);
        let mut app = crate::ui_tests::shop_app();
        prefs::get();
        i18n::set_french(Some(false));
        let t = app.table().unwrap();
        let d = app.doc.as_mut().unwrap();
        let name =
            d.db.table(t)
                .unwrap()
                .fields
                .iter()
                .find(|f| {
                    f.data_type == fmp12::schema::DataType::Text
                        && f.kind == fmp12::schema::FieldKind::Normal
                        && !f.def.global()
                })
                .unwrap()
                .id;
        let rec = d.db.new_record(t).unwrap();
        d.db.set_values(t, rec, &[(name, "abcd".into())]);
        let o = "Format > Text Color > Other Color...";
        assert_eq!(row(&mut app, &ctx, o), Some((true, false)));
        let f = crate::toolbar::Focus {
            id: egui::Id::NULL.with("app15_test_field"),
            record: Some((t, rec, name)),
            find: None,
        };
        let mut st = egui::TextEdit::load_state(&ctx, f.id).unwrap_or_default();
        st.cursor.set_char_range(Some(egui::text::CCursorRange::two(
            egui::text::CCursor::new(0),
            egui::text::CCursor::new(4),
        )));
        st.store(&ctx, f.id);
        app.menu_state.field = Some(f);
        app.format_text(&ctx, f, &Fmt::Color([40, 40, 40]));
        app.menu_state.field = Some(f);
        assert_eq!(row(&mut app, &ctx, o), Some((false, true)), "C02");
        app.run_menu(&ctx, Act::OtherColor);
        let dlg = app.app15.color.take().unwrap();
        assert_eq!(dlg.rgb, [40, 40, 40], "C03");
        app.format_text(&ctx, dlg.field.unwrap(), &Fmt::Color([1, 2, 3]));
        let st = app
            .doc
            .as_ref()
            .unwrap()
            .db
            .styled_rep(t, rec, name, 1)
            .unwrap();
        let base = fmstore::styled::CharStyle::plain(12, [0; 4]);
        assert!(st.per_char(base).iter().all(|c| c.rgba()[..3] == [1, 2, 3]));
        i18n::set_french(None);
    }

    #[test]
    fn menu_bars_match_annexes() {
        let ctx = egui::Context::default();
        // A Mac's menus show some other keys.
        ctx.set_os(egui::os::OperatingSystem::Windows);
        ctx.set_embed_viewports(false);
        let mut found = Vec::new();
        for (mode, text) in [
            ("browse", include_str!("../tests/app01/browse.txt")),
            ("find", include_str!("../tests/app01/find.txt")),
            ("layout", include_str!("../tests/app01/layout.txt")),
            ("preview", include_str!("../tests/app01/preview.txt")),
        ] {
            let mut app = a1();
            let t = app.table().unwrap();
            match mode {
                // Not on the first record: Previous is enabled.
                "browse" => {
                    app.current.insert(app.on(t), 1);
                }
                // Annex B has a find field active.
                "find" => {
                    app.enter_find();
                    app.menu_state.field = Some(crate::toolbar::Focus {
                        id: egui::Id::NULL.with("find_field"),
                        record: None,
                        find: Some(1),
                    });
                }
                "layout" => app.enter_layout(),
                _ => {
                    app.toggle_preview();
                    app.pages = 77;
                }
            }
            // After the preferences are read: they set the language.
            prefs::get();
            i18n::set_french(Some(true));
            let bar = app.menu_bar_model(&ctx);
            for d in diff(&annex(text), &rows(&bar)) {
                // Greyed where the machine has no ODBC driver (CI on Linux).
                if !cfg!(windows) && mode != "find" && d.contains("Source de données ODBC") {
                    continue;
                }
                found.push(format!("{mode}\t{d}"));
            }
        }
        i18n::set_french(None);
        let known: Vec<(String, String)> = include_str!("../tests/app01/known.tsv")
            .lines()
            .filter(|l| !l.starts_with('#') && !l.trim().is_empty())
            .map(|l| {
                let f: Vec<&str> = l.split('\t').collect();
                (f[0].to_string(), format!("{}\t{}", f[1], f[2]))
            })
            .collect();
        let hit = |m: &str, k: &str, d: &str| {
            d.split_once('\t')
                .is_some_and(|(dm, r)| (m == dm || m == "*") && r == k)
        };
        let new: Vec<&str> = found
            .iter()
            .filter(|d| !known.iter().any(|(m, k)| hit(m, k, d)))
            .map(String::as_str)
            .collect();
        let stale: Vec<String> = known
            .iter()
            .filter(|(m, k)| !found.iter().any(|d| hit(m, k, d)))
            .map(|(m, k)| format!("{m}\t{k}"))
            .collect();
        assert!(
            new.is_empty() && stale.is_empty(),
            "differences not in known.tsv:\n{}\n\nknown.tsv entries that no longer occur:\n{}",
            new.join("\n"),
            stale.join("\n")
        );
    }

    /// Layout mode with a field, a portal or a button selected: every item
    /// still greyed is listed in `greyed_with_selection.tsv` with its
    /// reason. An item greyed anew (or no longer greyed) fails the test.
    #[test]
    fn greyed_with_selection() {
        use fmp12::layouts::{Bounds, LayoutObject, kind};
        let ctx = egui::Context::default();
        ctx.set_embed_viewports(false);
        let mut app = crate::ui_tests::shop_app();
        app.enter_layout();
        let ds = app.designer.as_mut().unwrap();
        let at = |top: f64| Bounds {
            top,
            left: 10.0,
            bottom: top + 40.0,
            right: 200.0,
        };
        for (id, k, top) in [(200, kind::PORTAL, 200.0), (201, kind::BUTTON, 260.0)] {
            ds.layout.objects.push(LayoutObject {
                id,
                kind: k,
                bounds: at(top),
                ..Default::default()
            });
        }
        prefs::get();
        i18n::set_french(Some(false));
        // Path → the selections it is greyed with.
        let mut greyed: Vec<(String, Vec<&str>)> = Vec::new();
        for (what, id) in [("field", 100), ("portal", 200), ("button", 201)] {
            app.designer.as_mut().unwrap().select([id]);
            for r in rows(&app.menu_bar_model(&ctx)) {
                // Greyed where the machine has no ODBC driver (CI on Linux).
                let odbc = !cfg!(windows) && r.path.contains("ODBC Data Source");
                if r.grey && !r.path.contains("----") && !odbc {
                    match greyed.iter_mut().find(|g| g.0 == r.path) {
                        Some(g) => g.1.push(what),
                        None => greyed.push((r.path, vec![what])),
                    }
                }
            }
        }
        i18n::set_french(None);
        // `*`: greyed whichever object is selected.
        let found: Vec<String> = greyed
            .iter()
            .map(|(p, w)| {
                let w = if w.len() == 3 {
                    "*".into()
                } else {
                    w.join(",")
                };
                format!("{w}\t{p}")
            })
            .collect();
        let known: Vec<String> = include_str!("../tests/app01/greyed_with_selection.tsv")
            .lines()
            .filter(|l| !l.starts_with('#') && !l.trim().is_empty())
            .map(|l| {
                let f: Vec<&str> = l.split('\t').collect();
                assert!(
                    f.len() == 3 && !f[2].trim().is_empty(),
                    "needs a reason: {l}"
                );
                format!("{}\t{}", f[0], f[1])
            })
            .collect();
        let new: Vec<&str> = found
            .iter()
            .filter(|f| !known.contains(f))
            .map(String::as_str)
            .collect();
        let stale: Vec<&str> = known
            .iter()
            .filter(|k| !found.contains(k))
            .map(String::as_str)
            .collect();
        assert!(
            new.is_empty() && stale.is_empty(),
            "greyed with a selection, not in greyed_with_selection.tsv:\n{}\n\nlisted there, no longer greyed:\n{}",
            new.join("\n"),
            stale.join("\n")
        );
    }

    /// SCH-08 §2.2 through BaseCraft: menu `MM` (title « Mon menu »,
    /// items `It1`, a separator, *Copier*) and set `MS1` = `MM` +
    /// `[Fenêtre]` written by `fmstore::menus`, `MS1` on layout Invoices;
    /// the file reopened. M01, M02 in the menu bar of Browse mode, M03 by
    /// `Get ( CustomMenuSetName )`, M04 / M05 as read back; another
    /// layout keeps the standard bar.
    #[test]
    fn custom_menu_set_vectors() {
        use fmstore::menus::{COPY, NewItem, NewMenu, OPTIONS_OBSERVED};
        use fmstore::scripts::Calc;
        let text = |t: &str| {
            let c = fmstore::containers::text_constant(t).unwrap();
            Calc {
                source: c.clone(),
                exec: c,
            }
        };
        let shop = crate::ui_tests::shop_app();
        let d = shop.doc.as_ref().unwrap();
        let inv = d.layouts.iter().find(|l| l.name == "Invoices").unwrap().id;
        let mut b = d.file.bytes().to_vec();
        let (who, st) = (fmp12::save::AUTHOR, fmstore::update::Layout::default());
        let mm = NewMenu {
            name: "MM",
            comment: "c1",
            title: Some(text("Mon menu")),
            options: OPTIONS_OBSERVED,
        };
        let mm = fmstore::menus::create_menu(&mut b, &mm, who, st).unwrap();
        assert_eq!(mm, 25, "M04");
        for it in [
            NewItem::Command {
                command: 0,
                name: Some(text("It1")),
            },
            NewItem::Separator,
            NewItem::Command {
                command: COPY,
                name: None,
            },
        ] {
            fmstore::menus::add_menu_item(&mut b, mm, &it, None, who, st).unwrap();
        }
        let ms1 = fmstore::menus::create_menu_set(&mut b, "MS1", "k1", &[mm, 3], who, st).unwrap();
        fmstore::layouts::set_layout_menu_set(&mut b, inv, ms1, who, st).unwrap();
        let sets = fmstore::menus::read_menu_sets(&b).unwrap();
        assert_eq!(sets[&ms1].menus, [25, 3], "M05");
        let mut app = App::default();
        app.open("Shop".into(), b);
        let ctx = egui::Context::default();
        let show = |app: &mut App| {
            let bar = app.menu_bar_model(&ctx);
            let labels: Vec<String> = bar.iter().map(|m| m.label.clone()).collect();
            let items: Vec<String> = bar.first().map_or(Vec::new(), |m| {
                m.items
                    .iter()
                    .map(|n| match n {
                        Node::Item(i) if i.keys.is_empty() => i.label.clone(),
                        Node::Item(i) => format!("{} {}", i.label, i.keys),
                        _ => "-".into(),
                    })
                    .collect()
            });
            (labels, items)
        };
        let (labels, _) = show(&mut app);
        assert!(labels.len() > 3, "the standard bar elsewhere: {labels:?}");
        let d = app.doc.as_ref().unwrap();
        app.layout = d.layouts.iter().position(|l| l.id == inv).unwrap();
        let (labels, items) = show(&mut app);
        let window = l("Fenêtre", "Window");
        assert_eq!(
            labels,
            ["Mon menu".to_string(), l("Outils", "Tools"), window],
            "M01"
        );
        assert_eq!(
            items,
            [
                "It1",
                "-",
                &format!("{} {}", l("Copier", "Copy"), keys("Ctrl+C")),
                &format!("{} {}", l("Quitter", "Exit"), keys("Ctrl+Q"))
            ],
            "M02"
        );
        let d = app.doc.as_ref().unwrap();
        let e = app.engine.as_ref().unwrap();
        let c = script::text::Names {
            db: &d.db,
            scripts: &e.scripts,
        }
        .compile("Get ( CustomMenuSetName )")
        .unwrap();
        let v = app.with_host(|e, h| e.evaluate(h, &c)).unwrap().unwrap();
        assert_eq!(v.to_text(), "MS1", "M03");

        // SCH-08 v1.1 §2.4: a layout on set 0 uses the file's default set.
        let d = app.doc.as_ref().unwrap();
        let mut b = d.file.bytes().to_vec();
        let other = d
            .layouts
            .iter()
            .find(|l| l.id != inv && l.is_layout())
            .unwrap()
            .id;
        fmstore::layouts::set_layout_menu_set(&mut b, other, 0, who, st).unwrap();
        // v1.2 M11: there `Get ( CustomMenuSetName )` is the default
        // set's name, empty for the standard set.
        let on_other = |b: Vec<u8>| {
            let mut app = App::default();
            app.open("Shop".into(), b);
            let d = app.doc.as_ref().unwrap();
            app.layout = d.layouts.iter().position(|l| l.id == other).unwrap();
            let e = app.engine.as_ref().unwrap();
            let c = script::text::Names {
                db: &d.db,
                scripts: &e.scripts,
            }
            .compile("Get ( CustomMenuSetName )")
            .unwrap();
            let v = app.with_host(|e, h| e.evaluate(h, &c)).unwrap().unwrap();
            (show(&mut app).0, v.to_text())
        };
        let (labels, name) = on_other(b.clone());
        assert!(labels.len() > 3, "the standard default: {labels:?}");
        assert_eq!(name, "", "M11 standard default");
        fmstore::menus::write_default_set(&mut b, ms1, st).unwrap();
        let (labels, name) = on_other(b);
        assert_eq!(name, "MS1", "M11 custom default");
        assert_eq!(
            labels,
            [
                "Mon menu".to_string(),
                l("Outils", "Tools"),
                l("Fenêtre", "Window")
            ],
            "§2.4 default set"
        );
    }

    /// SCH-08 v1.4 §2.7, CM13 / CM14 through the app: set `MSx` = [`mS`,
    /// started from *Affichage*]; *Installer jeu de menus* [`MSx`] turns
    /// the window's bar into *Affichage* | *Outils* (drawn: kittest) and
    /// `Get ( CustomMenuSetName )` into `MSx`; with `UseAsFileDefault`
    /// the file's default set (`40/01` key `18`) is untouched. §2.6: a
    /// menu without *Recherche* leaves Find mode's bar.
    #[test]
    fn install_menu_set_vectors() {
        use egui_kittest::kittest::Queryable;
        use fmstore::menus::InstallMenuSet;
        use fmstore::scripts::{ScriptDef, create_script};
        let mut b = fmp12::schema_edit::new_file("cm").unwrap();
        let (who, st) = (fmp12::save::AUTHOR, fmstore::update::Layout::default());
        let ms = fmstore::menus::create_menu_from_standard(&mut b, 4, who, st).unwrap();
        let msx = fmstore::menus::create_menu_set(&mut b, "MSx", "", &[ms], who, st).unwrap();
        let mut script = |file_default: bool| {
            let step = InstallMenuSet {
                set: msx,
                name: "MSx".into(),
                file_default,
                ..Default::default()
            };
            let def = ScriptDef {
                name: format!("s{file_default}"),
                steps: vec![step.to_step()],
                ..Default::default()
            };
            create_script(&mut b, &def, None, who, st).unwrap()
        };
        let (plain, default) = (script(false), script(true));
        let get = |app: &mut App| {
            let d = app.doc.as_ref().unwrap();
            let e = app.engine.as_ref().unwrap();
            let c = script::text::Names {
                db: &d.db,
                scripts: &e.scripts,
            }
            .compile("Get ( CustomMenuSetName )")
            .unwrap();
            app.with_host(|e, h| e.evaluate(h, &c))
                .unwrap()
                .unwrap()
                .to_text()
        };
        let labels = |app: &mut App| {
            let ctx = egui::Context::default();
            let bar = app.menu_bar_model(&ctx);
            bar.iter().map(|m| m.label.clone()).collect::<Vec<_>>()
        };
        for (s, case) in [(plain, "CM13"), (default, "CM14")] {
            let mut app = App::default();
            app.open("cm".into(), b.clone());
            assert_eq!(get(&mut app), "", "{case}: the standard set first");
            assert!(labels(&mut app).len() > 3);
            let r = app.with_host(|e, h| e.perform(h, s, None)).unwrap();
            assert_eq!(r.last_error, 0, "{case}");
            assert_eq!(get(&mut app), "MSx", "{case} Get ( CustomMenuSetName )");
            assert_eq!(
                labels(&mut app),
                [l("Affichage", "View"), l("Outils", "Tools")],
                "{case} bar"
            );
            let f = app.doc.as_ref().unwrap().file.bytes();
            assert_eq!(
                fmstore::menus::read_default_set(f).unwrap(),
                1,
                "{case} key 18"
            );
            if case == "CM14" {
                // The bar as drawn.
                let mut h = crate::ui_tests::harness_for(app);
                h.run_steps(2);
                h.get_by_label(&l("Affichage", "View"));
                assert!(h.query_by_label(&l("Edition", "Edit")).is_none());
                return;
            }
            // §2.6: mS without *Recherche* is not in Find mode's bar.
            let mut b2 = app.doc.as_ref().unwrap().file.bytes().to_vec();
            let m = fmstore::menus::read_menus(&b2)
                .unwrap()
                .remove(&ms)
                .unwrap();
            let new = fmstore::menus::NewMenu {
                name: &m.name,
                comment: "",
                title: None,
                options: fmstore::menus::encode_options(
                    4,
                    fmstore::menus::opt::BROWSE | fmstore::menus::opt::PREVIEW,
                ),
            };
            fmstore::menus::update_menu(&mut b2, ms, &new, who, st).unwrap();
            let mut app2 = App::default();
            app2.open("cm".into(), b2);
            app2.with_host(|e, h| e.perform(h, s, None)).unwrap();
            app2.enter_find();
            assert_eq!(labels(&mut app2), [l("Outils", "Tools")], "§2.6 Find");
            app2.browse_mode();
            assert_eq!(labels(&mut app2)[0], l("Affichage", "View"), "§2.6 Browse");
        }
    }

    /// MNU-D1 R3: a set installed is its window's, until that window goes
    /// to another layout; as the file's default, it is that of every window
    /// whose layout has no set of its own. Finding 641.
    #[test]
    fn a_menu_set_is_its_windows() {
        use fmstore::menus as mn;
        let (who, st) = (fmp12::save::AUTHOR, fmstore::update::Layout::default());
        let b = fmp12::schema_edit::new_file("cm").unwrap();
        let mut f = fmp12::File::from_bytes(b).unwrap();
        let mut db = engine::Database::load(&f).unwrap();
        db.edit_schema(&mut f, |ed| {
            let occ = ed.occurrence_id("cm").unwrap();
            ed.new_layout(occ, "Second")
        })
        .unwrap();
        let mut b = f.bytes().to_vec();
        let s = mn::create_menu_set(&mut b, "S", "", &[1], who, st).unwrap();
        let mut app = App::default();
        app.open("cm".into(), b);
        assert_eq!(app.doc.as_ref().unwrap().layouts.len(), 2);
        let ctx = egui::Context::default();
        let first = app.win.id;
        app.run_menu(&ctx, Act::InstallMenuSet(s));
        app.new_window();
        assert_ne!(app.win.id, first);
        assert_eq!(app.menu_set_now(), mn::STANDARD_SET, "the new window");
        app.select_id(first);
        assert_eq!(app.menu_set_now(), s, "the first window keeps it");
        let here = app.layout;
        app.show_layout(here);
        assert_eq!(app.menu_set_now(), s, "the same layout");
        app.show_layout(here + 1);
        assert_eq!(app.menu_set_now(), mn::STANDARD_SET, "another layout");
        app.show_layout(here);
        assert_eq!(app.menu_set_now(), mn::STANDARD_SET, "back");
        // By a script too.
        app.run_menu(&ctx, Act::InstallMenuSet(s));
        let second = app.doc.as_ref().unwrap().layouts[here + 1].id;
        let go = fmp12::scripts::targeted_step(fmp12::scripts::id::GO_TO_LAYOUT, second);
        app.start_run(move |e, h| e.start_step(h, &go));
        assert_eq!(
            (app.layout, app.menu_set_now()),
            (here + 1, mn::STANDARD_SET)
        );
        app.show_layout(here);

        let mut step = fmp12::scripts::Step::new(fmp12::scripts::id::INSTALL_MENU_SET);
        step.raw[8] = s as u8;
        step.options |= u32::from(fmstore::scripts::USE_AS_FILE_DEFAULT);
        app.start_run(move |e, h| e.start_step(h, &step));
        app.show_layout(here + 1);
        assert_eq!(app.menu_set_now(), s, "the default, on another layout");
        app.new_window();
        assert_eq!(app.menu_set_now(), s, "and in a new window");
        let file = app.doc.as_ref().unwrap().file.bytes();
        assert_eq!(mn::read_default_set(file).unwrap(), 1, "not written");
        // The same made in Layout mode.
        app.enter_layout();
        app.run_menu(&ctx, Act::InstallMenuSet(s));
        app.new_window();
        assert!(app.designer.is_some() && app.win.menu_set.is_none());
    }

    /// SCH-08 v1.3 M12: Create › Blank's file has `40/01` keys `00` =
    /// `01 01`, `04` = `00000001`, `18` = `01 01`, `20` = `01`.
    #[test]
    fn blank_file_menu_set_header() {
        let b = crate::launch::blank_file("Sans titre").unwrap();
        let items = fmstore::tree::scan_items(&b).unwrap();
        let key = |k: u8| {
            let k = fmstore::tree::ItemKey::value(vec![vec![0x40], vec![0x01], vec![k]]);
            let v = items.iter().find(|(i, _)| *i == k).map(|(_, v)| v.clone());
            v.map(|v| v.iter().map(|x| format!("{x:02X}")).collect::<String>())
        };
        let got: Vec<_> = [0x00, 0x04, 0x18, 0x20].map(key).into();
        let want = ["0101", "00000001", "0101", "01"].map(|s| Some(s.to_string()));
        assert_eq!(got, want, "M12");
        assert_eq!(
            fmstore::menus::read_default_set(&b).unwrap(),
            1,
            "M12 read back"
        );
    }

    /// The standard menus and commands of a custom set are in the
    /// interface's language (LOC-02 §2.5), whatever the file's; what the
    /// file names itself stays as it is stored.
    #[test]
    fn standard_menus_of_a_custom_set_in_english() {
        use fmstore::menus::{self as mn, NewItem, NewMenu, OPTIONS_OBSERVED, cmd};
        let shop = crate::ui_tests::shop_app();
        let mut b = shop.doc.as_ref().unwrap().file.bytes().to_vec();
        let (who, st) = (fmp12::save::AUTHOR, fmstore::update::Layout::default());
        let new = NewMenu {
            name: "Réglages",
            comment: "",
            title: None,
            options: OPTIONS_OBSERVED,
        };
        let own = mn::create_menu(&mut b, &new, who, st).unwrap();
        for id in 4..mn::FIRST_MENU {
            mn::add_menu_item(&mut b, own, &NewItem::Submenu(id), None, who, st).unwrap();
        }
        let copy = NewItem::Command {
            command: cmd::COPY,
            name: None,
        };
        mn::add_menu_item(&mut b, own, &copy, None, who, st).unwrap();
        let edit = mn::create_menu_from_standard(&mut b, 3, who, st).unwrap();
        let view = mn::create_menu_from_standard(&mut b, 4, who, st).unwrap();
        let all = [own, edit, view, 1, 3];
        let set = mn::create_menu_set(&mut b, "S", "", &all, who, st).unwrap();
        let mut app = App::default();
        app.open("Shop".into(), b);
        let ctx = egui::Context::default();
        app.run_menu(&ctx, Act::InstallMenuSet(set));
        fn names(nodes: &[Node], out: &mut Vec<String>) {
            for n in nodes {
                match n {
                    Node::Item(i) => out.push(i.label.clone()),
                    Node::Sub { label, items, .. } => {
                        out.push(label.clone());
                        names(items, out);
                    }
                    _ => {}
                }
            }
        }
        for french in [false, true] {
            i18n::set_french(Some(french));
            let bar = app.menu_bar_model(&ctx);
            let titles: Vec<&str> = bar.iter().map(|m| m.label.as_str()).collect();
            let want = match french {
                false => ["Réglages", "Edit", "View", "Format", "Tools", "Window"],
                true => [
                    "Réglages",
                    "Edition",
                    "Affichage",
                    "Format",
                    "Outils",
                    "Fenêtre",
                ],
            };
            assert_eq!(titles, want);
            let mut all = Vec::new();
            for m in &bar[..3] {
                names(&m.items, &mut all);
            }
            for (fr, en) in [
                ("Ouvrir fichiers récents", "Open Recent"),
                ("Rechercher et remplacer", "Find/Replace"),
                ("Copier", "Copy"),
                ("Taille réelle", "Actual Size"),
                ("Quitter", "Exit"),
            ] {
                let has = |s: &str| all.iter().any(|x| x == s);
                assert!(has(&l(fr, en)) && !has(&l(en, fr)), "{fr}: {all:?}");
            }
            // *Edition*'s standard sub-menu has the app's own items.
            let find = bar[1].items.iter().find_map(|n| match n {
                Node::Sub { label, items, .. } if *label == l("Orthographe", "Spelling") => {
                    Some(items.len())
                }
                _ => None,
            });
            assert!(find > Some(0));
        }
        i18n::set_french(None);
    }

    /// SCH-08 v1.6 §2.10 / §2.11 (CM25–CM27) through BaseCraft: *Outils ›
    /// Menus personnalisés* lists the sets; choosing `SB` changes the bar
    /// at once, nothing is written, a reopened file has its default
    /// (standard) bar. In the set's menu: an item with its own shortcut
    /// (Ctrl+Maj+K, run by the key), a sub-menu item showing its menu, an
    /// item whose action is ticked with no step chosen (*Exécuter script*
    /// with no script, not its command); a menu whose *Installer si*
    /// is false is not shown.
    #[test]
    fn custom_menus_v16_run_time() {
        use fmstore::menus::{self as mn, NewItem, NewMenu, OPTIONS_OBSERVED, cmd};
        let shop = crate::ui_tests::shop_app();
        let mut b = shop.doc.as_ref().unwrap().file.bytes().to_vec();
        let (who, st) = (fmp12::save::AUTHOR, fmstore::update::Layout::default());
        let new = |name| NewMenu {
            name,
            comment: "",
            title: None,
            options: OPTIONS_OBSERVED,
        };
        let ms = mn::create_menu(&mut b, &new("MS"), who, st).unwrap();
        let mm = mn::create_menu(&mut b, &new("MM"), who, st).unwrap();
        let hidden = mn::create_menu(&mut b, &new("MH"), who, st).unwrap();
        let list = NewItem::Command {
            command: cmd::VIEW_LIST,
            name: None,
        };
        mn::add_menu_item(&mut b, ms, &list, None, who, st).unwrap();
        mn::add_menu_item(&mut b, mm, &list, None, who, st).unwrap();
        mn::set_item_overrides(&mut b, mm, 0, Some((0x4B, 5)), false, who, st).unwrap();
        mn::add_menu_item(&mut b, mm, &NewItem::Submenu(ms), None, who, st).unwrap();
        mn::add_menu_item(&mut b, mm, &list, None, who, st).unwrap();
        mn::set_item_overrides(&mut b, mm, 2, None, true, who, st).unwrap();
        let zero = fmstore::containers::text_constant("0").unwrap();
        let zero = fmstore::scripts::Calc {
            source: zero.clone(),
            exec: zero,
        };
        mn::set_menu_install(&mut b, hidden, Some(&zero), who, st).unwrap();
        let sb = mn::create_menu_set(&mut b, "SB", "", &[mm, hidden, 1], who, st).unwrap();
        let saved = b.clone();
        let mut app = App::default();
        app.open("Shop".into(), b);
        let ctx = egui::Context::default();
        let tools = |app: &mut App| -> Vec<(String, bool)> {
            let nodes = app.tools_menu();
            let Some(Node::Sub { items, .. }) = nodes.into_iter().find(
                |n| matches!(n, Node::Sub { label, .. } if *label == l("Menus personnalisés", "Custom Menus")),
            ) else {
                panic!("no Custom Menus")
            };
            items
                .into_iter()
                .filter_map(|n| match n {
                    Node::Item(i) => Some((i.label, i.checked)),
                    _ => None,
                })
                .collect()
        };
        let listed = tools(&mut app);
        assert_eq!(
            listed[..2],
            [
                (l("[Menus standard]", "[Standard Menus]"), true),
                ("SB".to_string(), false)
            ],
            "§2.11 the sets, a check on the current one"
        );
        app.run_menu(&ctx, Act::InstallMenuSet(sb));
        let bar = app.menu_bar_model(&ctx);
        let labels: Vec<&str> = bar.iter().map(|m| m.label.as_str()).collect();
        assert_eq!(
            labels,
            ["MM", "Format", &l("Outils", "Tools")],
            "CM27 (MH's Installer si is 0)"
        );
        assert!(tools(&mut app)[1].1, "SB checked");
        let items: Vec<String> = bar[0]
            .items
            .iter()
            .map(|n| match n {
                Node::Item(i) => format!("{} {}", i.label, i.keys),
                Node::Sub { label, items, .. } => format!("{label} > {}", items.len()),
                _ => "-".into(),
            })
            .collect();
        let list = l("Afficher sous forme de liste", "View as List");
        assert_eq!(
            items[..3],
            [
                format!("{list} Ctrl+Shift+K"),
                "MS > 1".to_string(),
                format!("{list} "),
            ]
        );
        // The action item's step; the shortcut runs its command.
        use fmp12::scripts::StepParams as P;
        assert!(matches!(
            &bar[0].items[2],
            Node::Item(i) if matches!(&i.act, Act::ItemStep(s)
                if matches!(s.params, P::PerformScript { script: None, .. }))
        ));
        assert_ne!(app.view, View::List);
        ctx.begin_pass(egui::RawInput {
            events: vec![egui::Event::Key {
                key: egui::Key::K,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers: egui::Modifiers::COMMAND | egui::Modifiers::SHIFT,
            }],
            ..Default::default()
        });
        assert!(app.custom_menu_keys(&ctx), "Ctrl+Maj+K");
        ctx.end_pass().textures_delta.clear();
        assert_eq!(app.view, View::List);
        // Nothing written; reopened, the file default (standard) bar.
        assert_eq!(app.doc.as_ref().unwrap().file.bytes(), &saved[..]);
        let mut again = App::default();
        again.open("Shop".into(), saved);
        assert!(
            again.menu_bar_model(&ctx).len() > 3,
            "standard after reopening"
        );
        app.run_menu(&ctx, Act::InstallMenuSet(mn::STANDARD_SET));
        assert!(
            app.menu_bar_model(&ctx).len() > 3,
            "back to the standard set"
        );
    }
}

/// SEC-02 §2.2, « Available menu commands ».
#[cfg(test)]
mod available_commands_tests {
    #![allow(clippy::unwrap_used)]
    use super::*;
    use crate::ui_tests::{harness_for, restrict, shop_app};
    use egui_kittest::kittest::{NodeT, Queryable};

    /// The items of `nodes` that can be picked, the lists' included.
    fn on(nodes: &[Node], out: &mut Vec<String>) {
        for n in nodes {
            match n {
                Node::Item(i) if i.on => out.push(format!("{:?}", i.act)),
                Node::Sub { items, .. } | Node::Dyn(items) => on(items, out),
                _ => {}
            }
        }
    }

    /// In a file that is read-only on disk, FileMaker greys what makes or
    /// deletes a record, in the menu and in the toolbar. The row that makes
    /// one at the end of a table is not there.
    #[test]
    fn a_read_only_file_keeps_its_records() {
        let mut h = harness_for(shop_app());
        let rows = |h: &egui_kittest::Harness<'_, App>| {
            let a = h.state();
            let d = a.doc.as_ref().unwrap();
            d.db.table(a.table().unwrap()).unwrap().records.len()
        };
        for fixed in [false, true] {
            h.state_mut().doc.as_mut().unwrap().db.access.read_only = fixed;
            h.state_mut().set_view(crate::View::Form);
            h.run_steps(3);
            let mut acts = Vec::new();
            on(&h.state().records_menu(), &mut acts);
            for a in [
                "NewRecord",
                "DuplicateRecord",
                "Delete { all: false }",
                "Delete { all: true }",
            ] {
                assert_eq!(acts.iter().any(|x| x == a), !fixed, "{fixed} {a}");
            }
            assert!(acts.iter().any(|x| x == "Sort"), "{fixed}");
            // SCH-05 §2.12: no import nor Script Workspace, exports stay.
            on(&h.state().file_menu(), &mut acts);
            on(&h.state().scripts_menu(), &mut acts);
            for a in ["ImportFile", "Workspace"] {
                assert_eq!(acts.iter().any(|x| x == a), !fixed, "{fixed} {a}");
            }
            assert!(acts.iter().any(|x| x == "Export"), "{fixed}");
            for b in ["New Record", "Delete Record"] {
                let b = h.get_by_label(toolbar::tx(b));
                assert_eq!(b.accesskit_node().is_disabled(), fixed, "{fixed} toolbar");
            }
            h.state_mut().set_view(crate::View::Table);
            h.run_steps(3);
            let both: Vec<_> = (h.get_all_by_label(toolbar::tx("New Record"))).collect();
            let rows_there = if fixed { 1 } else { 2 };
            assert_eq!(
                both.len(),
                rows_there,
                "the toolbar's button and the table's row"
            );
            for b in &both {
                assert_eq!(b.accesskit_node().is_disabled(), fixed, "{fixed} table");
            }
            let had = rows(&h);
            both.iter().for_each(|b| b.click());
            h.run_steps(3);
            h.state_mut().commit_record();
            h.run_steps(2);
            assert_eq!(rows(&h) > had, !fixed, "{fixed} clicked");
        }
    }

    /// Claris help: *Minimum* keeps opening, closing and creating files,
    /// windows, scripts, Help and Settings; *Editing only* adds the basic
    /// editing commands. The menus, their shortcuts and the toolbar's
    /// buttons agree.
    #[test]
    fn menus_shortcuts_and_toolbar_follow_the_set() {
        for menus in [Menus::All, Menus::EditingOnly, Menus::Minimum] {
            let mut app = shop_app();
            restrict(&mut app, |s| {
                s.records = Some(fmp12::security::RecordAccess::ALL);
                s.set_menus(menus);
            });
            let mut h = harness_for(app);
            h.run_steps(3);
            let ctx = h.ctx.clone();
            let mut acts = Vec::new();
            for m in h.state_mut().menu_bar_model(&ctx) {
                on(&m.items, &mut acts);
            }
            let has = |a: &str| acts.iter().any(|x| x == a);
            let all = menus == Menus::All;
            for a in ["Open", "Close", "Exit", "Preferences", "About"] {
                assert!(has(a), "{menus:?} {a}");
            }
            assert!(acts.iter().any(|a| a.starts_with("PickWindow")));
            for a in ["NewRecord", "Sort", "ImportFile", "Export", "NewWindow"] {
                assert_eq!(has(a), all, "{menus:?} {a}");
            }
            assert_eq!(kept(menus, &Act::Paste), menus != Menus::Minimum);

            let rows = |h: &egui_kittest::Harness<'_, App>| {
                let a = h.state();
                let d = a.doc.as_ref().unwrap();
                d.db.table(a.table().unwrap()).unwrap().records.len()
            };
            let had = rows(&h);
            h.state_mut().run_menu(&ctx, Act::NewRecord);
            assert_eq!(rows(&h), had + usize::from(all), "{menus:?} menu");
            h.state_mut().commit_record();
            h.run_steps(2);
            h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::N);
            h.run_steps(3);
            assert_eq!(rows(&h), had + 2 * usize::from(all), "{menus:?} Ctrl+N");
            let b = h.get_by_label(toolbar::tx("New Record"));
            assert_eq!(b.accesskit_node().is_disabled(), !all, "{menus:?}");
            // Opening a file keeps its shortcut (Open Quickly's here).
            h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::K);
            h.run_steps(2);
            assert!(h.state().launch.open, "{menus:?} Ctrl+K");
        }
    }
    /// SCH-08 §2.2: with a custom menu set, the toolbar buttons of the
    /// commands the set leaves out are greyed (New Record among them);
    /// the shortcut of such a command does nothing either.
    #[test]
    fn a_custom_set_without_new_record_turns_it_off() {
        use fmstore::menus::{self as mn, NewItem, NewMenu, OPTIONS_OBSERVED, cmd};
        let shop = shop_app();
        let mut b = shop.doc.as_ref().unwrap().file.bytes().to_vec();
        let (who, st) = (fmp12::save::AUTHOR, fmstore::update::Layout::default());
        let new = NewMenu {
            name: "MM",
            comment: "",
            title: None,
            options: OPTIONS_OBSERVED,
        };
        let mm = mn::create_menu(&mut b, &new, who, st).unwrap();
        let list = NewItem::Command {
            command: cmd::VIEW_LIST,
            name: None,
        };
        mn::add_menu_item(&mut b, mm, &list, None, who, st).unwrap();
        let sb = mn::create_menu_set(&mut b, "SB", "", &[mm, 1], who, st).unwrap();
        let mut app = App::default();
        app.open("Shop".into(), b);
        let mut h = harness_for(app);
        h.run_steps(3);
        let ctx = h.ctx.clone();
        h.state_mut().run_menu(&ctx, Act::InstallMenuSet(sb));
        h.run_steps(3);
        let bar = h.state_mut().menu_bar_model(&ctx);
        let labels: Vec<&str> = bar.iter().map(|m| m.label.as_str()).collect();
        assert_eq!(labels.len(), 3, "the custom bar: {labels:?}");
        let mut acts = Vec::new();
        for m in &bar {
            on(&m.items, &mut acts);
        }
        assert!(!acts.iter().any(|a| a == "NewRecord"), "not in the bar");
        let rows = |h: &egui_kittest::Harness<'_, App>| {
            let a = h.state();
            let d = a.doc.as_ref().unwrap();
            d.db.table(a.table().unwrap()).unwrap().records.len()
        };
        let had = rows(&h);
        h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::N);
        h.run_steps(3);
        let made = rows(&h) - had;
        let b = h.get_by_label(toolbar::tx("New Record"));
        let greyed = b.accesskit_node().is_disabled();
        use egui::Key;
        for k in [Key::E, Key::F, Key::L, Key::P, Key::S] {
            h.key_press_modifiers(egui::Modifiers::COMMAND, k);
            h.run_steps(3);
            let a = h.state();
            assert!(a.mode() == Mode::Browse, "{k:?}");
            assert!(a.steps_ui.print_dialog.is_none(), "{k:?}");
            let asked = h.query_all_by_label_contains("Permanently").next();
            assert!(asked.is_none(), "{k:?}");
        }
        for b in ["Find", "Sort", "Share", "Next record", "Delete Record"] {
            let b = h.get_by_label(toolbar::tx(b));
            assert!(b.accesskit_node().is_disabled());
        }
        // Preview has no menu of this set's, but a way out.
        h.state_mut().run_menu(&ctx, Act::Mode(Mode::Preview));
        h.run_steps(3);
        assert!(h.state().mode() == Mode::Preview);
        h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::B);
        h.run_steps(3);
        assert!(h.state().mode() == Mode::Browse, "Ctrl+B leaves Preview");
        assert_eq!(
            (made, greyed),
            (0, true),
            "(records made by Ctrl+N, the toolbar's New Record greyed)"
        );
    }

    /// On a Mac the menu bar at the top of the screen has the menus, and the
    /// window has none: a custom set's too, each item on or off as in the
    /// window, and all off while a question waits. A picked item runs.
    #[cfg(target_os = "macos")]
    #[test]
    fn the_macs_menu_bar_has_the_menus() {
        use fmstore::menus::{self as mn, NewItem, NewMenu, OPTIONS_OBSERVED, cmd};
        fn on_off(nodes: &[Node], out: &mut Vec<(String, bool)>) {
            for n in nodes {
                match n {
                    Node::Item(i) => out.push((i.label.clone(), i.on)),
                    Node::Sub { items, .. } | Node::Dyn(items) => on_off(items, out),
                    Sep => {}
                }
            }
        }
        let list = |bar: &[Menu]| {
            let mut out = Vec::new();
            for m in bar {
                out.push((m.label.clone(), true));
                on_off(&m.items, &mut out);
            }
            out
        };
        let shop = shop_app();
        let mut b = shop.doc.as_ref().unwrap().file.bytes().to_vec();
        let (who, st) = (fmp12::save::AUTHOR, fmstore::update::Layout::default());
        let new = NewMenu {
            name: "MM",
            comment: "",
            title: None,
            options: OPTIONS_OBSERVED,
        };
        let mm = mn::create_menu(&mut b, &new, who, st).unwrap();
        let as_list = NewItem::Command {
            command: cmd::VIEW_LIST,
            name: None,
        };
        mn::add_menu_item(&mut b, mm, &as_list, None, who, st).unwrap();
        let set = mn::create_menu_set(&mut b, "Few", "", &[mm, 1], who, st).unwrap();
        let mut app = App::default();
        app.open("Shop".into(), b);
        let mut h = harness_for(app);
        h.run_steps(3);
        assert!(h.query_by_label("Records").is_some(), "as elsewhere");
        crate::mac::started(&h.ctx);
        h.run_steps(3);
        assert!(h.query_by_label("Records").is_none(), "none in the window");

        let ctx = h.ctx.clone();
        let above = || crate::mac::see_menus(list);
        let standard = list(&h.state_mut().menu_bar_model(&ctx));
        assert_eq!(above(), standard);
        for on in [true, false] {
            assert!(standard.iter().any(|x| x.1 == on), "some are {on}");
        }
        let rows = |h: &egui_kittest::Harness<'_, App>| {
            let a = h.state();
            let d = a.doc.as_ref().unwrap();
            d.db.table(a.table().unwrap()).unwrap().records.len()
        };
        let had = rows(&h);
        crate::mac::pick(Act::NewRecord);
        h.run_steps(3);
        assert_eq!(rows(&h), had + 1);

        crate::mac::pick(Act::InstallMenuSet(set));
        h.run_steps(3);
        let custom = list(&h.state_mut().menu_bar_model(&ctx));
        assert!(custom.len() < standard.len(), "{custom:?}");
        assert_eq!(above(), custom);

        h.state_mut().ask_delete(false);
        h.run_steps(3);
        let asked = above();
        assert_eq!(asked.len(), custom.len());
        assert!(asked.iter().all(|x| !x.1 || custom.contains(x)));
        let titles = crate::mac::see_menus(<[Menu]>::len);
        assert_eq!(asked.iter().filter(|x| x.1).count(), titles, "{asked:?}");
    }

    /// View > Zoom In zooms the layout, not the menus, the toolbars and
    /// the dialogs (as phone mode already does, `phone_mode_at_narrow_width`).
    #[test]
    fn zoom_scales_the_layout_only() {
        let mut h = harness_for(shop_app());
        h.run_steps(3);
        let ctx = h.ctx.clone();
        let before = (h.ctx.zoom_factor(), h.ctx.content_rect().width());
        for _ in 0..3 {
            h.state_mut().run_menu(&ctx, Act::Zoom(Some(true)));
        }
        h.run_steps(3);
        let zoom = h.state().win.zoom;
        assert!(zoom > 100, "zoomed in: {zoom}");
        assert_eq!(
            (h.ctx.zoom_factor(), h.ctx.content_rect().width()),
            before,
            "(scale of the whole interface, window width in points) at {zoom} %"
        );
    }
}

/// LAY-14 v1.3 §2.9 and APP-15 v1.2 §2.6.1: Layout mode's Page Breaks,
/// Rulers and Grid, and Browse mode's Ruler, are kept in the preferences:
/// a file opened again (as after a restart) has them on.
#[cfg(test)]
mod view_persistence_tests {
    use super::*;

    #[test]
    fn layout_view_and_browse_ruler_kept() {
        let mut h = crate::ui_tests::harness_for(crate::ui_tests::shop_app());
        h.run_steps(3);
        let ctx = h.ctx.clone();
        h.state_mut().run_menu(&ctx, Act::Ruler);
        assert!(prefs::get().flag(prefs::BROWSE_RULER));
        h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::L);
        h.run_steps(3);
        for a in [Act::PageBreaks, Act::Rulers, Act::Grid] {
            h.state_mut().run_menu(&ctx, a);
        }
        h.run_steps(2);
        let p = prefs::get();
        assert!(prefs::LAYOUT_VIEW.iter().all(|k| p.flag(k)));
        // The file again, as after closing it and restarting.
        let mut h = crate::ui_tests::harness_for(crate::ui_tests::shop_app());
        h.run_steps(3);
        assert!(h.state().app15.ruler);
        h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::L);
        h.run_steps(3);
        let ds = h.state().designer.as_ref().unwrap();
        assert!(ds.show_page_breaks && ds.show_rulers && ds.show_grid);
    }
}
