//! Calculation functions a running script answers for the window
//! ([`calc::Context::host_function`]): GetLayoutObjectAttribute,
//! GetPersistentData and ListPersistentDataIDs (Claris help).

use crate::Window;
use calc::Value;
use engine::Database;
use fmp12::layouts::{Layout, LayoutObject, kind};
use fmstore::runtime::callstack::Vars;

/// What the functions see: the window, its record and the persistent data
/// of Configure Persistent Data (name, instance id, value; oldest first).
pub(crate) struct Seen<'a> {
    pub db: &'a Database,
    pub window: &'a Window,
    pub table: u32,
    pub to: u32,
    pub record: Option<usize>,
    pub persistent: &'a [(String, String, Value)],
}

impl Seen<'_> {
    /// `globals`: the `$$` variables, for the merge variables of a text.
    pub fn call(&self, name: &str, a: &[Value], globals: &Vars<Value>) -> Option<Value> {
        let text = |i: usize| a.get(i).map(Value::to_text).unwrap_or_default();
        match name {
            // No entry with that name and instance id: "?".
            "GetPersistentData" => Some(
                self.persistent
                    .iter()
                    .find(|(n, id, _)| *n == text(0) && *id == text(1))
                    .map_or_else(|| Value::text("?"), |e| e.2.clone()),
            ),
            "ListPersistentDataIDs" => Some(Value::Text(
                self.persistent
                    .iter()
                    .filter(|(n, ..)| *n == text(0))
                    .map(|(_, id, _)| id.as_str())
                    .collect::<Vec<_>>()
                    .join("\r"),
            )),
            "GetLayoutObjectAttribute" => {
                let n = |i: usize| {
                    a.get(i)
                        .and_then(Value::to_num)
                        .map_or(0, |n| n.to_f64().max(0.0) as usize)
                };
                Some(self.attribute(&text(0), &text(1), n(2), n(3), globals))
            }
            _ => None,
        }
    }

    fn layout(&self) -> Option<&Layout> {
        crate::seen_layout(self.db, self.window.layout)
    }

    /// GetLayoutObjectAttribute ( objectName ; attributeName ;
    /// repetition ; portalRow ); empty for an unknown object or attribute
    /// (FileMaker 26 for an unknown object).
    // LAY-06 v1.7 (V25): rotation in degrees from style entry 613, the
    // fifth value of `bounds` too. ponytail: the window's chrome is taken
    // to sit above the content; a graphic's source and a chart's content
    // are empty, a web viewer's content is empty until its page has
    // loaded in the desktop app (`web_pages`); the front tab panel is the stored
    // one (the window's tab choice is not tracked).
    fn attribute(
        &self,
        name: &str,
        attr: &str,
        rep: usize,
        row: usize,
        globals: &Vars<Value>,
    ) -> Value {
        let Some(l) = self.layout() else {
            return Value::empty();
        };
        let Some(o) = l
            .objects
            .iter()
            .find(|o| !o.name.is_empty() && o.name == name)
        else {
            return Value::empty();
        };
        let w = self.window;
        // LAY-06: Browse and Find mode place the objects by their anchors,
        // in the content less Windows' 17 pt scroll bars (the horizontal
        // one when the layout is too wide). v1.11 §2.6: in List view across
        // only, right of Browse mode's 3 pt margin.
        let live = matches!(w.mode, crate::Mode::Browse | crate::Mode::Find);
        let list = w.view == crate::View::List;
        let margin = if list && matches!(w.mode, crate::Mode::Browse) && w.host.content.is_some() {
            3.0
        } else {
            0.0
        };
        let b = match w
            .host
            .content
            .filter(|_| live && w.view != crate::View::Table)
        {
            Some((cw, ch)) => {
                let below = if l.width + 17.0 > cw { 17.0 } else { 0.0 };
                let high = if list { 0.0 } else { ch - below };
                l.absolute_in(o, (cw - 17.0 - margin, high))
            }
            None => l.absolute(o),
        };
        let (dx, dy) = match w.host.content {
            Some((_, ch)) => (w.left + margin, w.top + (w.height - ch).max(0.0)),
            None => (w.left, w.top),
        };
        let pt = |x: f64| {
            calc::num::from_f64(x)
                .map(|n| n.round(2))
                .map_or_else(String::new, |n| calc::num::format(&n))
        };
        let (left, top, right, bottom) = (b.left + dx, b.top + dy, b.right + dx, b.bottom + dy);
        let bool = |b: bool| Value::int(b as i64);
        let deg = fmstore::themes::style_rotation(&o.style_raw) / 10;
        Value::Text(match attr.to_ascii_lowercase().as_str() {
            "objecttype" => kind_name(o).into(),
            "bounds" => format!(
                "{} {} {} {} {deg}",
                pt(left),
                pt(top),
                pt(right),
                pt(bottom)
            ),
            "left" => pt(left),
            "top" => pt(top),
            "right" => pt(right),
            "bottom" => pt(bottom),
            "width" => pt(b.right - b.left),
            "height" => pt(b.bottom - b.top),
            "rotation" => deg.to_string(),
            "startpoint" => format!("{} {}", pt(left), pt(top)),
            "endpoint" => format!("{} {}", pt(right), pt(bottom)),
            "hasfocus" => return bool(self.focus(o)),
            "containsfocus" => return bool(self.descendants(l, o).any(|x| self.focus(x))),
            "isfrontpanel" | "isfronttabpanel" => return bool(front(l, o)),
            "isactive" if matches!(o.kind, 12 | 17) => return bool(front(l, o)),
            "isactive" => return bool(self.focus(o)),
            "isobjecthidden" => return bool(self.hidden(l, o)),
            "source" => self.source(l, o),
            "content" => return self.content(l, o, rep, row, globals),
            "enclosingobject" => enclosing(l, o).map(|e| e.name.clone()).unwrap_or_default(),
            "containedobjects" => {
                let mut out = Vec::new();
                contained(l, o, 0, &mut out);
                out.join("\r")
            }
            _ => String::new(),
        })
    }

    /// The object is the active field (or the Go to Object target).
    fn focus(&self, o: &LayoutObject) -> bool {
        let w = self.window;
        if !w.object.is_empty() {
            return w.object == o.name;
        }
        match (w.field, o.field) {
            (Some(f), Some((t, x, _))) => (t & 0xFFF) as u32 == f.to && x as u32 == f.field,
            _ => false,
        }
    }

    /// `o` and every object inside it.
    fn descendants<'l>(
        &self,
        l: &'l Layout,
        o: &'l LayoutObject,
    ) -> impl Iterator<Item = &'l LayoutObject> {
        let id = o.id;
        l.objects.iter().filter(move |x| {
            let mut p = Some(x.id);
            while let Some(pid) = p {
                if pid == id {
                    return true;
                }
                p = l
                    .objects
                    .iter()
                    .find(|y| y.id == pid)
                    .and_then(|y| y.parent);
            }
            false
        })
    }

    /// Beyond the layout's right edge, or "Hide object when" is true.
    fn hidden(&self, l: &Layout, o: &LayoutObject) -> bool {
        if l.width > 0.0 && l.absolute(o).left >= l.width && o.kind != 15 {
            return true;
        }
        let c = print::objects::Context {
            table: self.table,
            to: self.to,
            record: self.record,
            found: self.found(),
        };
        print::objects::hidden(self.db, o, c)
    }

    /// The window's found set; none in the window as last drawn, which
    /// comes without it.
    fn found(&self) -> Option<engine::FoundSet<'_>> {
        (!self.window.found.is_empty()).then(|| engine::FoundSet {
            table: self.table,
            records: &self.window.found,
            sort: &self.window.sort,
        })
    }

    fn source(&self, l: &Layout, o: &LayoutObject) -> String {
        let to_name = |to: u64| {
            self.db
                .occurrences
                .iter()
                .find(|x| x.id == (to & 0xFFF) as u32)
                .map(|x| x.name.clone())
                .unwrap_or_default()
        };
        if let Some((to, f, _)) = o.field {
            let field = self
                .db
                .table_of((to & 0xFFF) as u32)
                .and_then(|t| t.field(f as u32))
                .map(|f| f.name.clone())
                .unwrap_or_default();
            return format!("{}::{field}", to_name(to));
        }
        if let Some((to, ..)) = o.portal {
            return to_name(to);
        }
        if let Some(u) = &o.url {
            if let Some((url, _)) = self.window.host.web_pages.get(&o.name) {
                return url.clone();
            }
            return self.eval(u).to_text();
        }
        match (&o.text, o.kind) {
            (Some(t), 2) => self.db.merge_names(t, (l.table_occurrence & 0xFFF) as u32),
            _ => String::new(),
        }
    }

    fn eval(&self, tokens: &[u8]) -> Value {
        self.db
            .eval_tokens(tokens, self.table, self.to, self.record)
    }

    /// A field's value (repetition, portal row); a text object's or a
    /// button's text with its merge fields filled in.
    fn content(
        &self,
        l: &Layout,
        o: &LayoutObject,
        rep: usize,
        row: usize,
        globals: &Vars<Value>,
    ) -> Value {
        // LAY-03 §2.1: the text shown, in the object's data format.
        let shown = |v: Value, stored: Option<&str>| {
            let f = o.format.as_ref();
            let t = f.and_then(|f| {
                let dt = self.db.shown_type(o.field);
                engine::format::apply_stored(f, v.plain_ref(), dt, stored, &self.db.locale)
            });
            Value::Text(t.map_or_else(|| v.to_text(), |t| t.0))
        };
        if let Some((to, f, _)) = o.field {
            // In a portal: seen from the row's record.
            let up = |x: &&LayoutObject| l.objects.iter().find(|p| Some(p.id) == x.parent);
            let portal = std::iter::successors(Some(o), up)
                .find(|x| x.portal.is_some())
                .map(|p| crate::Engine::rows_of(self.db, self.window, self.to, self.record, p))
                .filter(|p| p.to != self.to);
            if let (Some(p), Some(outer)) = (portal, self.record) {
                let (to, pto) = ((to & 0xFFF) as u32, p.to);
                // As the portal lists them: its filter, its sort.
                let of = p.rows.get(row.max(1) - 1);
                let at = of.map(|&r| (pto, r));
                if let Some(v) = at.and_then(|at| self.total(outer, Some(at), to, f as u32)) {
                    return shown(v, None);
                }
                let at = of.and_then(|&r| self.db.row_field_record((self.to, outer), (pto, r), to));
                let v = self.db.table_of(to).zip(at).map(|(t, r)| {
                    let rep = rep.max(1) as u32;
                    let v = self.db.shown_value(t.id, r, f as u32, rep, None);
                    // Not seen, its stored text neither.
                    v.map_or(Value::Text(String::new()), |v| {
                        shown(v, self.db.stored_rep(t.id, r, f as u32, rep))
                    })
                });
                return v.unwrap_or_else(Value::empty);
            }
            return self
                .value(to, f, rep.max(1), row)
                .map_or_else(Value::empty, |(v, stored)| shown(v, stored));
        }
        if let Some(label) = &o.label {
            return Value::Text(self.eval(label).to_text());
        }
        if o.url.is_some() {
            let page = self.window.host.web_pages.get(&o.name);
            return page.map_or_else(Value::empty, |p| Value::Text(p.1.clone()));
        }
        if matches!(o.kind, 2 | 10 | 14) {
            let src = if o.text.is_some() {
                Some(o)
            } else {
                self.descendants(l, o).find(|x| x.kind == 2)
            };
            let t = src.and_then(|x| x.text.clone()).unwrap_or_default();
            // LAY-09 v1.5 §2.5: without the placeholder bit, as stored.
            if src.is_some_and(|x| !x.live_text()) {
                return Value::Text(t);
            }
            return Value::Text(self.merged(&t, l, src.unwrap_or(o), globals));
        }
        Value::empty()
    }

    /// Field `f` of occurrence `to` for the window's record: the record's
    /// own, or related record `row` (1 when 0); with the text stored for it.
    fn value(&self, to: u64, f: u64, rep: usize, row: usize) -> Option<(Value, Option<&str>)> {
        let (to, f) = ((to & 0xFFF) as u32, f as u32);
        let r = self.record?;
        let t = self.db.table_of(to)?;
        if let Some(v) = self.total(r, None, to, f) {
            return Some((v, None));
        }
        let at = if to == self.to || t.id == self.table && to == 0 {
            r
        } else {
            *self.db.related(self.to, r, to).get(row.max(1) - 1)?
        };
        let rep = rep as u32;
        let v = self.db.shown_value(t.id, at, f, rep, None)?;
        Some((v, self.db.stored_rep(t.id, at, f, rep)))
    }

    /// What summary field `f` of occurrence `to` shows on the layout's
    /// `record`, or in its portal row on `row`.
    fn total(&self, record: usize, row: Option<(u32, usize)>, to: u32, f: u32) -> Option<Value> {
        let found = engine::FoundSet {
            table: self.table,
            records: &self.window.found,
            sort: &self.window.sort,
        };
        (self.db).summary_shown((self.to, record), row, (to, f), found)
    }

    /// Text object `o`'s text as Browse mode shows it (LAY-09 §2.2): layout
    /// calculations and symbols (the page number is `?` outside Preview),
    /// merge variables, then merge fields, by name only where they are drawn.
    fn merged(&self, text: &str, l: &Layout, o: &LayoutObject, globals: &Vars<Value>) -> String {
        let layout_to = (l.table_occurrence & 0xFFF) as u32;
        let page = match self.window.mode {
            crate::Mode::Preview => (self.window.page + 1).to_string(),
            _ => "?".into(),
        };
        let text = text.replace("{{1015}}", &page);
        let rank = std::cell::Cell::new(0);
        let (to, r) = (self.to, self.record);
        let text = print::placeholders(self.db, o, (&text, &rank), to, r, self.found());
        fmstore::merge::scan(&text, |open, inner| {
            if open != '<' {
                return None;
            }
            if inner.starts_with("$$") {
                let v = fmstore::runtime::callstack::variable(globals, None, inner, 1);
                return Some(v.map(Value::to_text).unwrap_or_default());
            }
            if !o.merges_names() {
                fmp12::layouts::merge_ref(inner)?;
            }
            let (to, f) = self.db.merge_field(inner, layout_to)?;
            let v = self.value(to as u64, f as u64, 1, 1);
            let text = |v: (Value, _)| engine::stored_text(&v.0, &self.db.locale);
            Some(v.map(text).unwrap_or_default())
        })
    }
}

/// The object type, as FileMaker names it in English.
fn kind_name(o: &LayoutObject) -> &'static str {
    match o.kind {
        1 => "field",
        2 => "text",
        3 => "graphic",
        4 => "line",
        5 => "rectangle",
        6 => "rounded rectangle",
        7 => "oval",
        8 => "group",
        9 => "portal",
        10 => "button",
        11 => "tab control",
        12 => "tab panel",
        13 if o.chart.is_some() => "chart",
        13 => "web viewer",
        14 => "popover button",
        15 => "popover",
        16 => "slide control",
        17 => "slide panel",
        18 => "button bar",
        _ => "unknown",
    }
}

/// A tab or slide panel in front of its control.
fn front(l: &Layout, o: &LayoutObject) -> bool {
    let parent = o.parent.and_then(|p| l.objects.iter().find(|x| x.id == p));
    matches!(o.kind, 12 | 17) && parent.is_some_and(|p| p.active_child == Some(o.id))
}

/// What holds `o`: its parent, or a popover's button (LAY-02 §2.9).
fn holder<'l>(l: &'l Layout, o: &LayoutObject) -> Option<&'l LayoutObject> {
    let button = (o.kind == kind::POPOVER)
        .then(|| l.objects.iter().find(|x| x.popover == Some(o.id)))
        .flatten();
    button.or_else(|| {
        l.objects
            .iter()
            .find(|x| Some(x.id) == o.parent && x.id != o.id)
    })
}

/// Deeper than any layout, against a damaged file's loop.
const DEPTH: usize = 32;

/// The nearest named object around `o`.
fn enclosing<'l>(l: &'l Layout, o: &LayoutObject) -> Option<&'l LayoutObject> {
    std::iter::successors(holder(l, o), |x| holder(l, x))
        .take(DEPTH)
        .find(|x| !x.name.is_empty())
}

/// LAY-02 §2.9: the named objects inside `o`, back to front, what a
/// container holds between `<` and `>` after it, as in LayoutObjectNames;
/// an unnamed object gives its own in its place.
fn contained<'l>(l: &'l Layout, o: &LayoutObject, depth: usize, out: &mut Vec<&'l str>) {
    if depth > DEPTH {
        return;
    }
    let inside = |x: &&LayoutObject| holder(l, x).is_some_and(|h| h.id == o.id);
    for x in l.objects.iter().rev().filter(inside) {
        let frame = !x.name.is_empty() && x.kind != kind::BUTTON && holds(x.kind);
        if !x.name.is_empty() {
            out.push(&x.name);
        }
        if frame {
            out.push("<");
        }
        contained(l, x, depth + 1, out);
        if frame {
            out.push(">");
        }
    }
}

/// The kinds of object that hold others.
fn holds(k: u64) -> bool {
    matches!(
        k,
        8 | kind::PORTAL
            | kind::TAB_CONTROL
            | kind::TAB_PANEL
            | kind::POPOVER_BUTTON
            | kind::POPOVER
            | kind::SLIDE_CONTROL
            | kind::SLIDE_PANEL
            | kind::BUTTON_BAR
    )
}

/// CAL-21, CAL-32, CAL-34: the window as last drawn answers the
/// calculations no script runs (layout calculations, calculation fields):
/// [`engine::Windows::front`]. Persistent data is a script's only.
pub struct FrontWindow(pub Window);

impl FrontWindow {
    fn seen<'a>(
        &'a self,
        db: &'a Database,
        (table, to, record): (u32, u32, Option<usize>),
    ) -> Seen<'a> {
        let w = &self.0;
        // A calculation of the layout's own table: the layout's occurrence.
        let to = match to {
            0 => db
                .layouts
                .iter()
                .find(|l| l.id == w.layout)
                .map_or(0, |l| (l.table_occurrence & 0xFFF) as u32),
            to => to,
        };
        Seen {
            db,
            window: w,
            table,
            to,
            record,
            persistent: &[],
        }
    }
}

impl engine::FrontWindow for FrontWindow {
    fn function(
        &self,
        db: &Database,
        at: (u32, u32, Option<usize>),
        name: &str,
        args: &[Value],
    ) -> Option<Value> {
        (name == "GetLayoutObjectAttribute")
            .then(|| self.seen(db, at).call(name, args, &db.windows.globals))
            .flatten()
    }

    fn get(&self, db: &Database, at: (u32, u32, Option<usize>), flag: &str) -> Option<Value> {
        if flag.eq_ignore_ascii_case("SortState") {
            return Some(Value::int(self.0.sort_state() as i64));
        }
        let mut seen = self.seen(db, at);
        crate::host_gets::get(&mut seen, flag)
            .or_else(|| crate::host_gets::window_flag(&seen, flag))
    }
}
