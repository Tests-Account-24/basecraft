//! Layout mode's View › Show (APP-13 v1.5 §2.7): sample data, text and
//! field boundaries, Quick Find badges. Drawing only: the values are read
//! from the record each frame and go nowhere else.

use eframe::egui::{self, Color32, Rect, Stroke, StrokeKind, Vec2};
use fmp12::layouts::{Layout, LayoutObject, kind};
use fmp12::schema::{DataType, FieldKind};

use crate::look::Look;
use crate::{App, Doc, tr};

/// The switches of View › Show that do something ([`Show`]'s indexes).
pub const SAMPLE: usize = 0;
pub const TEXT: usize = 1;
pub const FIELDS: usize = 2;
pub const QUICK: usize = 3;

/// Their states, for the session: not kept in the preferences (I26).
/// 🔸 Per window, file or application: per open file here.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Show(pub [bool; 4]);

impl Default for Show {
    fn default() -> Self {
        Show([false, false, true, false])
    }
}

/// What the canvas shows besides the layout.
#[derive(Default)]
pub struct View {
    pub show: Show,
    /// The layout's occurrence, its current record in Browse mode (🔸
    /// taken to be the one sample data shows) and its found set. Read only
    /// while Sample Data is on.
    to: u32,
    record: Option<usize>,
    found: Vec<usize>,
    sort: Vec<u32>,
}

pub(crate) const OWN: Color32 = crate::chrome::rgb(0x2E9E4F);
pub(crate) const RELATED: Color32 = crate::chrome::rgb(0xE59A1C);
pub(crate) const TEXT_FRAME: Color32 = crate::chrome::rgb(0xA6A6A6);
pub(crate) const SKY: Color32 = crate::chrome::rgb(0xCFE3F1);

impl App {
    /// The state of View › Show for the canvas.
    pub(crate) fn layout_view(&mut self) -> View {
        let show = self.menu_state.show;
        if !show.0[SAMPLE] || self.designer.is_none() {
            return View {
                show,
                ..Default::default()
            };
        }
        let record = self.current_record();
        let occ = self.occ();
        let found = occ.map_or_else(Vec::new, |o| self.found(o).clone());
        let sort = self.current_sort().iter().map(|s| s.0).collect();
        if let Some(d) = self.doc.as_mut() {
            // « Records via this layout » is this layout's, not that of the
            // last one drawn in Browse mode.
            d.db.access.layout = d.layouts.get(self.layout).map(|l| l.id);
            d.related_cache.refresh(&d.db);
        }
        View {
            show,
            to: occ.map_or(0, |o| o.0),
            record,
            found,
            sort,
        }
    }
}

/// What a field shows with Sample Data on.
pub(super) enum Sample {
    /// Text and its colour; for a set, the values checked.
    Text(String, Option<Color32>),
    Container(calc::Value),
    /// BaseCraft's own drawing, in an empty container.
    Picture,
    NoAccess,
}

impl View {
    /// The current record's value of field object `o`, else one made up
    /// from the field's type; `None`: Sample Data is off, or no such field.
    pub(super) fn sample(&self, doc: &Doc, l: &Layout, o: &LayoutObject) -> Option<Sample> {
        if !self.show.0[SAMPLE] {
            return None;
        }
        let (to, f, rep) = o.field?;
        let (to, f, rep) = ((to & 0xFFF) as u32, f as u32, rep.max(1) as u32);
        let db = &doc.db;
        let table = db.table_of(to)?;
        let (t, def) = (table.id, table.field(f)?);
        let own = (l.table_occurrence & 0xFFF) as u32;
        // Layout Setup may have moved the layout to another occurrence.
        let layout_rec = self.record.filter(|_| own == self.to);
        // In a portal, the row drawn: its first.
        let portal = super::ancestors(l, o).into_iter().find_map(|id| {
            l.objects
                .iter()
                .find(|p| p.id == id && p.kind == kind::PORTAL)
        });
        let row = portal.and_then(|p| {
            let (pto, _, first) = p.portal?;
            let pto = (pto & 0xFFF) as u32;
            let rows = crate::portal_rows(doc, p, own, layout_rec?, pto, &self.found);
            Some((pto, *rows.get(first.saturating_sub(1) as usize)?))
        });
        let summary = def.kind == FieldKind::Summary;
        let rec = match (portal, row) {
            (Some(_), None) => None,
            (Some(_), Some(row)) => layout_rec.and_then(|r| db.row_field_record((own, r), row, to)),
            (None, _) => layout_rec.and_then(|r| db.row_record(own, r, to)),
        };
        let unseen = if summary {
            !db.can_see_summary(t, f)
        } else {
            db.field_access(t, f) == fmp12::security::NO_ACCESS
                || rec.is_some_and(|r| !db.can_see(t, r, f))
        };
        if unseen {
            return Some(Sample::NoAccess);
        }
        let value = rec.map(|r| {
            if summary && to != own {
                // As Browse mode: the records related to the layout's, or
                // to the row's for a field from beyond the portal.
                let (from, at) = match row.filter(|w| w.0 != to) {
                    Some(w) => w,
                    None => (own, layout_rec.unwrap_or(r)),
                };
                let set = doc.related(from, at, to);
                return engine::summarize(db, t, f, &set, &set);
            }
            let found = (to == own).then_some(engine::FoundSet {
                table: t,
                records: &self.found,
                sort: &self.sort,
            });
            let v = db.shown_value(t, r, f, rep, found);
            v.unwrap_or_else(calc::Value::empty)
        });
        let real = value.filter(|v| match v {
            calc::Value::Container(_) => !v.is_empty(),
            v => !v.to_text().is_empty(),
        });
        let stored = rec
            .filter(|_| real.is_some())
            .and_then(|r| db.stored_rep(t, r, f, rep));
        let v = match real {
            Some(v @ calc::Value::Container(_)) => return Some(Sample::Container(v)),
            Some(v) => v,
            None if def.data_type == DataType::Container => return Some(Sample::Picture),
            None => made_up(def.data_type, f),
        };
        let (s, color) = crate::objects::formatted(doc, o, &v, stored).unwrap_or_else(|| {
            let s = stored.map_or_else(|| engine::stored_text(&v, &db.locale), str::to_string);
            (s, None)
        });
        if crate::controls::concealed(o) {
            return Some(Sample::Text(crate::controls::bullets(&s).into(), color));
        }
        Some(Sample::Text(s, color))
    }
}

/// A value of type `dt`, always the same for field `f` (🔸 how FileMaker
/// picks its own is not known).
fn made_up(dt: DataType, f: u32) -> calc::Value {
    const WORDS: [&str; 5] = [
        "Lorem ipsum",
        "Dolor sit amet",
        "Vivamus nunc",
        "Integer velit",
        "Praesent odio",
    ];
    let n = i64::from(f);
    let day = calc::value::day_number(2027, 1, 1) + n * 37 % 365;
    let secs = 8 * 3600 + n * 1741 % 36_000;
    let num = calc::num::int;
    match dt {
        DataType::Number => calc::Value::int(1000 + n * 7919 % 9000),
        DataType::Date => calc::Value::Date(day),
        DataType::Time => calc::Value::Time(num(secs)),
        DataType::Timestamp => calc::Value::Timestamp(num((day - 1) * 86_400 + secs)),
        _ => calc::Value::text(WORDS[f as usize % WORDS.len()].to_string()),
    }
}

impl Sample {
    pub(super) fn paint(
        &self,
        painter: &egui::Painter,
        doc: &Doc,
        o: &LayoutObject,
        lk: &Look,
        r: Rect,
    ) {
        let mut lk = lk.clone();
        let s = match self {
            Sample::Text(s, color) => {
                lk.color = color.unwrap_or(lk.color);
                // Text breaks between its words; a word, a number or a date
                // that does not fit shows « ? » (🔸 seen on narrow fields,
                // the rule for a text of several words is BaseCraft's).
                let room = crate::display::text_box(&lk, o.kind, r).width();
                let is_text = o.field.is_none_or(|(to, f, _)| {
                    (doc.db.table_of((to & 0xFFF) as u32))
                        .and_then(|t| t.field(f as u32))
                        .is_none_or(|f| f.data_type == DataType::Text)
                });
                let wide = |s: &str| {
                    let g = painter.layout_no_wrap(s.to_string(), lk.font(), lk.color);
                    g.size().x > room
                };
                let cut = match is_text {
                    true => s.split_whitespace().any(wide),
                    false => wide(s),
                };
                if cut { "?" } else { s.as_str() }
            }
            Sample::NoAccess => tr(engine::NO_ACCESS_TEXT),
            Sample::Container(v) => {
                let folder = doc.path.as_deref().and_then(std::path::Path::parent);
                let clip = painter.with_clip_rect(painter.clip_rect().intersect(r));
                crate::container::content(&clip, &lk, r, v, folder);
                return;
            }
            Sample::Picture => return picture(painter, r),
        };
        crate::display::draw(painter, o, &lk, r, Some(s), false);
    }
}

/// The sample picture: a sun over two hills, 4 by 3, inside `r`.
fn picture(p: &egui::Painter, r: Rect) {
    let u = (r.width() / 4.0).min(r.height() / 3.0);
    let b = Rect::from_center_size(r.center(), Vec2::new(4.0, 3.0) * u);
    let at = |x: f32, y: f32| b.min + Vec2::new(x, y) * u;
    p.rect_filled(b, 0.0, SKY);
    p.circle_filled(at(3.1, 0.8), 0.35 * u, crate::chrome::rgb(0xF6C445));
    for (hill, c) in [
        ([at(1.4, 3.0), at(2.9, 1.5), at(4.0, 3.0)], 0x7FA98A),
        ([at(0.0, 3.0), at(1.3, 1.2), at(2.6, 3.0)], 0x4F8061),
    ] {
        let c = crate::chrome::rgb(c);
        p.add(egui::Shape::convex_polygon(hill.to_vec(), c, Stroke::NONE));
    }
}

/// What *Text Boundaries* and *Quick Find* add over object `o`, drawn at
/// `r`; `layout_to`: the layout's occurrence.
pub(super) fn marks(
    p: &egui::Painter,
    doc: &Doc,
    show: Show,
    layout_to: u32,
    o: &LayoutObject,
    r: Rect,
) {
    if show.0[TEXT] && o.kind == kind::TEXT {
        p.rect_stroke(r, 0.0, Stroke::new(1.0, TEXT_FRAME), StrokeKind::Inside);
    }
    let Some((to, f, _)) = o.field.filter(|_| {
        show.0[QUICK] && o.kind == kind::FIELD && crate::layout_setup::in_quick_find(o)
    }) else {
        return;
    };
    let to = (to & 0xFFF) as u32;
    let field = doc.db.table_of(to).and_then(|t| t.field(f as u32));
    if field.is_none_or(|f| f.data_type == DataType::Container) {
        return;
    }
    let side = Vec2::splat(12.0);
    let b = Rect::from_min_size(r.max - side, side);
    p.rect_filled(b, 2.0, if to == layout_to { OWN } else { RELATED });
    crate::chrome::glass(p, b.shrink(1.5), Color32::WHITE);
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

    use egui_kittest::Harness;
    use fmp12::layouts::{Bounds, field_flags};
    use fmp12::schema_edit::FieldSpec;

    use super::*;
    use crate::Mode;
    use crate::ui_tests::{harness_for, restrict, shop_app};

    fn texts(h: &Harness<'_, App>) -> Vec<String> {
        let shapes = h.output().shapes.iter();
        let text = |c: &egui::epaint::ClippedShape| match &c.shape {
            egui::Shape::Text(t) => Some(t.galley.text().to_string()),
            _ => None,
        };
        shapes.filter_map(text).collect()
    }

    fn shows(h: &Harness<'_, App>, s: &str) -> bool {
        texts(h).iter().any(|t| t == s)
    }

    /// The rectangles filled with `c`.
    fn filled(h: &Harness<'_, App>, c: Color32) -> Vec<Rect> {
        let shapes = h.output().shapes.iter();
        let hit = |s: &egui::epaint::ClippedShape| match &s.shape {
            egui::Shape::Rect(r) if r.fill == c => Some(r.rect),
            _ => None,
        };
        shapes.filter_map(hit).collect()
    }

    /// View › Show › `item`, through the menu.
    fn switch(h: &mut Harness<'_, App>, item: &'static str) {
        let ctx = h.ctx.clone();
        let (show, item) = match crate::i18n::french() {
            false => ("Show", item),
            true => (
                "Afficher",
                match item {
                    "Sample Data" => "Echantillons",
                    "Text Boundaries" => "Cadres de texte",
                    "Field Boundaries" => "Cadres de rubrique",
                    _ => "Recherche rapide",
                },
            ),
        };
        h.state_mut().run_item(&ctx, &[tr("View"), show, item]);
        h.run_steps(3);
    }

    /// Invoices of [`shop_app`] (one record: client 1, size M) with, by
    /// object: 100 ClientId, 101 Clients::Name, 102 Size, 103 an empty
    /// date, 104 an empty container, 105 a number too wide for its field,
    /// 106 a concealed « hidden », 107 a text, 108 a portal on Clients
    /// with 109 Clients::Name.
    fn app() -> App {
        let mut app = shop_app();
        let i = app.layout;
        let d = app.doc.as_mut().unwrap();
        let to = (d.layouts[i].table_occurrence & 0xFFF) as u32;
        let t = d.db.table_of(to).unwrap().id;
        let clients = d.db.occurrences.iter().find(|o| o.name == "Clients");
        let clients = clients.unwrap().id;
        let name = d.db.table_of(clients).unwrap().field_by_name("Name");
        let name = name.unwrap().id;
        let mut add = |n: &str, dt| {
            let spec = FieldSpec::new(n, dt);
            d.db.add_field(&mut d.file, t, &spec).unwrap()
        };
        let day = add("Day", DataType::Date);
        let pic = add("Pic", DataType::Container);
        let wide = add("Wide", DataType::Number);
        let pin = add("Pin", DataType::Text);
        let v = [(wide, "123456789012".into()), (pin, "hidden".into())];
        d.db.set_values(t, 0, &v);
        let l = &mut d.layouts[i];
        let base = l.objects.iter().find(|o| o.id == 100).unwrap().clone();
        l.objects.iter_mut().find(|o| o.id == 101).unwrap().field =
            Some((0x104000 | u64::from(clients), u64::from(name), 1));
        let top = base.bounds.top;
        for (n, f, w) in [
            (103, day, 120.0),
            (104, pic, 60.0),
            (105, wide, 30.0),
            (106, pin, 120.0),
        ] {
            let at = top + 40.0 * f64::from(n - 102);
            let mut o = base.clone();
            o.id = n as u64;
            o.field = Some((0x104000 | u64::from(to), u64::from(f), 1));
            o.bounds = Bounds {
                top: at,
                left: 10.0,
                bottom: at + 30.0,
                right: 10.0 + w,
            };
            if n == 106 {
                o.field_flags |= field_flags::CONCEALED;
            }
            l.objects.push(o);
        }
        l.objects.push(LayoutObject {
            id: 107,
            kind: kind::TEXT,
            text: Some("Note".into()),
            bounds: Bounds {
                top: top + 40.0,
                left: 200.0,
                bottom: top + 60.0,
                right: 330.0,
            },
            ..Default::default()
        });
        let at = |top, left, bottom, right| Bounds {
            top,
            left,
            bottom,
            right,
        };
        l.objects.push(LayoutObject {
            id: 108,
            kind: kind::PORTAL,
            portal: Some((u64::from(clients), 2, 1)),
            bounds: at(top + 80.0, 200.0, top + 140.0, 400.0),
            ..Default::default()
        });
        let mut o = l.objects.iter().find(|o| o.id == 101).unwrap().clone();
        (o.id, o.parent, o.bounds) = (109, Some(108), at(2.0, 2.0, 26.0, 120.0));
        l.objects.push(o);
        app
    }

    fn layout_mode(app: App) -> Harness<'static, App> {
        let mut h = harness_for(app);
        h.run_steps(3);
        h.state_mut().enter_layout();
        h.run_steps(3);
        // Its panes list the fields' names too.
        let ds = h.state_mut().designer.as_mut().unwrap();
        (ds.show_objects, ds.show_inspector) = (false, false);
        h.run_steps(2);
        h
    }

    /// APP-13 v1.5 §2.7, Sample Data: the current record's values, one made
    /// up by type in an empty field, « ? » for a number too wide, a picture
    /// in an empty container, bullets for a concealed field; the layout,
    /// the record and Preview know nothing of it.
    #[test]
    fn sample_data() {
        let mut h = layout_mode(app());
        assert!(shows(&h, "Size") && shows(&h, "Day") && !shows(&h, "M"));
        let record = |h: &Harness<'_, App>| {
            let app = h.state();
            let db = &app.doc.as_ref().unwrap().db;
            format!("{:?}", db.table(app.table().unwrap()).unwrap().records)
        };
        let (before, dirty) = (record(&h), h.state().dirty);
        switch(&mut h, "Sample Data");
        for s in [
            "1",
            "Ada",
            "M",
            "?",
            "\u{2022}\u{2022}\u{2022}\u{2022}\u{2022}\u{2022}\u{2022}\u{2022}",
        ] {
            assert!(shows(&h, s), "{s}: {:?}", texts(&h));
        }
        let ada = texts(&h).iter().filter(|t| *t == "Ada").count();
        assert_eq!(ada, 2, "on the layout and in the portal's row");
        for s in ["Size", "Day", "::Name", "hidden", "123456789012"] {
            assert!(!shows(&h, s), "{s}");
        }
        assert_eq!(filled(&h, SKY).len(), 1, "the sample picture");
        let made = {
            let d = h.state().doc.as_ref().unwrap();
            let t = h.state().table().unwrap();
            let f = d.db.table(t).unwrap().field_by_name("Day").unwrap().id;
            engine::stored_text(&made_up(DataType::Date, f), &d.db.locale)
        };
        assert!(shows(&h, &made), "{made}: {:?}", texts(&h));
        // Drawn only.
        assert!(!h.state().designer.as_ref().unwrap().changed());
        assert_eq!((record(&h), h.state().dirty), (before, dirty));
        let xlsx = h.state_mut().excel_bytes(false, Default::default());
        let rows = engine::import::read_rows(engine::export::Format::Xlsx, &xlsx.unwrap());
        assert!(!format!("{:?}", rows.unwrap()).contains(&made));
        h.state_mut().leave_layout(crate::design::Then::Preview);
        h.run_steps(3);
        assert_eq!(h.state().mode(), Mode::Preview);
        assert!(shows(&h, "M") && !shows(&h, &made));
        assert!(filled(&h, SKY).is_empty());
    }

    /// Sample Data shows neither a field without access, nor any record's
    /// value on a layout that gives no access to records, whatever layout
    /// was drawn last in Browse mode.
    #[test]
    fn sample_data_keeps_the_privileges() {
        use fmp12::security::{LAYOUTS, MODIFIABLE, NO_ACCESS};
        for by_layout in [false, true] {
            let mut app = app();
            let t = app.table().unwrap();
            let size = {
                let t = app.doc.as_ref().unwrap().db.table(t).unwrap();
                t.field_by_name("Size").unwrap().id
            };
            restrict(&mut app, |s| {
                let records = if by_layout { NO_ACCESS } else { MODIFIABLE };
                s.set_item(LAYOUTS, None, MODIFIABLE, records);
                if !by_layout {
                    let mut a = s.tables.get(&t).cloned().unwrap_or_default();
                    a.fields.insert(size, NO_ACCESS);
                    s.tables.insert(t, a);
                }
            });
            let mut h = layout_mode(app);
            h.state_mut().doc.as_mut().unwrap().db.access.layout = None;
            switch(&mut h, "Sample Data");
            assert!(shows(&h, tr(engine::NO_ACCESS_TEXT)), "{:?}", texts(&h));
            assert!(!shows(&h, "M"), "{:?}", texts(&h));
            if by_layout {
                assert!(!shows(&h, "1") && !shows(&h, "Ada"), "{:?}", texts(&h));
            }
        }
    }

    /// I24, I25: the badges and the text frames; Field Boundaries off
    /// removes the dotted line; I26: a new session has the defaults.
    #[test]
    fn boundaries_and_badges() {
        let mut h = layout_mode(app());
        let dots = |h: &Harness<'_, App>| {
            let ink = crate::chrome::rgb(0x282828);
            let dot = |c: &&egui::epaint::ClippedShape| matches!(&c.shape, egui::Shape::Circle(c) if c.fill == ink);
            h.output().shapes.iter().filter(dot).count()
        };
        let frames = |h: &Harness<'_, App>| -> Vec<Rect> {
            let shapes = h.output().shapes.iter();
            let hit = |c: &egui::epaint::ClippedShape| match &c.shape {
                egui::Shape::Rect(r) if r.stroke.color == TEXT_FRAME => Some(r.rect),
                _ => None,
            };
            shapes.filter_map(hit).collect()
        };
        assert!(dots(&h) > 0 && frames(&h).is_empty());
        assert!(filled(&h, OWN).is_empty() && filled(&h, RELATED).is_empty());
        switch(&mut h, "Field Boundaries");
        assert_eq!(dots(&h), 0);
        assert!(shows(&h, "Size"), "still its name");
        switch(&mut h, "Text Boundaries");
        let f = frames(&h);
        assert_eq!(f.len(), 1);
        assert_eq!((f[0].width(), f[0].height()), (130.0, 20.0));
        switch(&mut h, "Quick Find");
        // ClientId, Size, Day, Wide, Pin; Clients::Name twice; not Pic.
        assert_eq!((filled(&h, OWN).len(), filled(&h, RELATED).len()), (5, 2));
        let ds = h.state_mut().designer.as_mut().unwrap();
        let o = ds.layout.objects.iter_mut().find(|o| o.id == 102).unwrap();
        crate::layout_setup::set_quick_find(o, false);
        h.run_steps(2);
        assert_eq!(filled(&h, OWN).len(), 4, "excluded: no badge");
        // Not in the next session.
        assert_eq!(h.state().menu_state.show, Show([false, true, false, true]));
        assert_eq!(App::default().menu_state.show, Show::default());
    }

    /// §2.7: the dotted line goes with the field's name, at the top of a tall
    /// field (as its value in Browse mode), in the middle or at the bottom,
    /// from the start of the name to the field's right edge; the name is
    /// clipped to the text box.
    #[test]
    fn the_dotted_line_follows_the_name() {
        let r = Rect::from_min_size(egui::pos2(50.0, 40.0), egui::vec2(160.0, 90.0));
        let line = |valign, align| {
            let lk = Look {
                valign,
                align,
                font_size: 16.0,
                padding: [7.0, 6.0, 6.0, 9.0],
                ..Look::default()
            };
            let mut from = egui::Pos2::ZERO;
            let mut h = Harness::new_ui(|ui| {
                let clip = crate::display::text_box(&lk, 1, r);
                lk.paint_name(ui.painter(), r, clip, "Name");
                from = lk.name_line(ui.painter(), r, "Name");
            });
            h.run_steps(2);
            let shapes = &h.output().shapes;
            let name = shapes.iter().find_map(|c| match &c.shape {
                egui::Shape::Text(t) if t.galley.text() == "Name" => {
                    Some((c.clip_rect, t.visual_bounding_rect()))
                }
                _ => None,
            });
            let (clip, name) = name.unwrap();
            assert_eq!(clip, crate::display::text_box(&lk, 1, r));
            drop(h);
            assert!((from.x - name.left()).abs() < 3.0, "{from:?} {name:?}");
            assert!(
                (name.center().y..name.bottom() + 4.0).contains(&from.y),
                "{from:?} {name:?}"
            );
            from
        };
        let (top, middle, bottom) = (line(0, 0), line(1, 1), line(2, 2));
        assert!(top.y < 70.0 && top.y < middle.y && middle.y < bottom.y);
        assert!(top.x < middle.x && middle.x < bottom.x);
        // On the layout: a tall field whose text starts at the top.
        let mut app = app();
        let i = app.layout;
        let o = app.doc.as_mut().unwrap().layouts[i]
            .objects
            .iter_mut()
            .find(|o| o.id == 106)
            .unwrap();
        o.bounds.bottom = o.bounds.top + 90.0;
        let h = layout_mode(app);
        let ink = crate::chrome::rgb(0x282828);
        let shapes = &h.output().shapes;
        let name = shapes.iter().find_map(|c| match &c.shape {
            egui::Shape::Text(t) if t.galley.text() == "Pin" => Some(t.visual_bounding_rect()),
            _ => None,
        });
        let name = name.unwrap();
        let mut dots: Vec<egui::Pos2> = shapes
            .iter()
            .filter_map(|c| match &c.shape {
                egui::Shape::Circle(c)
                    if c.fill == ink && (c.center.y - name.center().y).abs() < 15.0 =>
                {
                    Some(c.center)
                }
                _ => None,
            })
            .collect();
        dots.sort_by(|a, b| a.x.total_cmp(&b.x));
        assert!(!dots.is_empty(), "a dotted line by the name {name:?}");
        assert!((dots[0].x - name.left()).abs() < 3.0);
        assert!(
            dots.iter().any(|p| p.x > name.left() + 100.0),
            "to the right edge"
        );
    }
}
