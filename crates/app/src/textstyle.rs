//! APP-11: text formatting in Browse mode. The Format menu's Font, Size,
//! Style, Alignment, Line Spacing and Text Color commands act on the
//! selection in the field entered (alignment and line spacing on the
//! paragraphs it touches) and are stored as the value's style runs
//! (`fmstore::styled`, through `engine::Table::set_styled`); View ›
//! Formatting Bar shows the same commands as controls.
//!
//! ponytail: a character command with only an insertion point changes
//! nothing (APP-11 tests whole selections; FileMaker's typing style is
//! not specified). The commands APP-11 left untested (🔸: word and
//! double underline, condense, extend, small caps, lower and title case,
//! subscript, justify) and the three *Autre…* dialogs stay greyed.

use std::ops::Range;

use eframe::egui;
use engine::Styled;
use fmstore::styled::{CharStyle, ParaStyle, align, mask, para};

use crate::look::Look;
use crate::toolbar::{self, Focus};
use crate::{App, Mode};

/// A Format command on the text of the field entered.
#[derive(Debug, Clone, PartialEq)]
pub enum Fmt {
    /// *Texte brut*: every character attribute removed (T15).
    Plain,
    /// A face attribute (a [`mask`] bit): set, or cleared when the whole
    /// selection has it already.
    Face(u16),
    /// A size in points.
    Size(u16),
    /// *Agrandir la taille* (`true`, T19) / *Réduire la taille*.
    Grow(bool),
    Color([u8; 3]),
    /// A font family.
    Font(String),
    /// A paragraph alignment ([`align`]).
    Align(u8),
    /// Line spacing, in lines: *Simple* 1, *Double* 2.
    Spacing(u8),
}

/// Format › Size's sizes.
pub const SIZES: [u16; 13] = [6, 8, 9, 10, 11, 12, 13, 14, 18, 24, 36, 48, 72];

/// Format › Text Color's swatches. ponytail: FileMaker's grid colours were
/// not read (APP-11 🔸 T21); these hold the two the vectors used
/// (`002939`, `C0EDFE`) among greys and plain hues.
pub const SWATCHES: [[u8; 3]; 20] = [
    [0x00, 0x00, 0x00],
    [0x40, 0x40, 0x40],
    [0x80, 0x80, 0x80],
    [0xC0, 0xC0, 0xC0],
    [0xFF, 0xFF, 0xFF],
    [0x00, 0x29, 0x39],
    [0xC0, 0xED, 0xFE],
    [0xC0, 0x00, 0x00],
    [0xFF, 0x00, 0x00],
    [0xFF, 0xC0, 0x00],
    [0xFF, 0xFF, 0x00],
    [0x92, 0xD0, 0x50],
    [0x00, 0xB0, 0x50],
    [0x00, 0xB0, 0xF0],
    [0x00, 0x70, 0xC0],
    [0x00, 0x20, 0x60],
    [0x70, 0x30, 0xA0],
    [0xFF, 0x00, 0xFF],
    [0x99, 0x66, 0x33],
    [0xFF, 0x99, 0xCC],
];

/// APP-15 v1.1 §2.7.1: Format › Text Color's swatches, 120 in Browse
/// mode and 168 in Layout mode, the first black. ponytail: FileMaker's
/// grid colours were not read (APP-11 🔸 T21): [`SWATCHES`], then ten
/// hues at ten lightnesses; Layout mode adds the 48 basic colours of
/// « Couleurs » (🔸 what FileMaker's 48 extra ones are).
pub fn swatch_colors(layout: bool) -> Vec<[u8; 3]> {
    let mut v = SWATCHES.to_vec();
    for l in 0..10u16 {
        for h in 0..10u16 {
            v.push(crate::app15::hls_to_rgb([h * 24, 180, 30 + l * 20]));
        }
    }
    if layout {
        v.extend(crate::app15::basic_colors());
    }
    v
}

/// The field's own text style, the context the runs fill unset
/// attributes from (§2.3: « the field on the layout gave size 16 and
/// colour `282828` »).
#[derive(Debug, Clone, Default)]
pub struct FieldLook {
    pub size: f32,
    pub rgba: [u8; 4],
    /// The font family list (`"arial,sans-serif"`).
    pub family: Option<String>,
    /// [`Look::align`]: 0 left, 1 centre, 2 right.
    pub align: u8,
}

fn look_id(id: egui::Id) -> egui::Id {
    id.with("app11_look")
}

/// Remembers the look of field editor `id` (Browse mode, while entered).
pub fn remember(ctx: &egui::Context, id: egui::Id, lk: &Look) {
    let fl = FieldLook {
        size: lk.font_size,
        rgba: lk.color.to_array(),
        family: lk.family.clone(),
        align: lk.align,
    };
    ctx.data_mut(|d| d.insert_temp(look_id(id), fl));
}

impl FieldLook {
    fn of(ctx: &egui::Context, id: egui::Id) -> Self {
        ctx.data(|d| d.get_temp(look_id(id))).unwrap_or(FieldLook {
            size: 12.0,
            rgba: [0, 0, 0, 255],
            ..Default::default()
        })
    }
    fn char_base(&self) -> CharStyle {
        CharStyle::plain(self.size.round().clamp(1.0, 999.0) as u16, self.rgba)
    }
    fn para_base(&self) -> ParaStyle {
        ParaStyle::new(0, 1.0, self.align.min(2) + 1)
    }
    /// The installed family the field's font list names.
    fn family(&self) -> String {
        let list = self.family.as_deref().unwrap_or("sans-serif");
        print::fonts::find(list, false, false).map_or_else(
            || {
                list.split(',')
                    .next()
                    .unwrap_or_default()
                    .trim()
                    .to_string()
            },
            |f| f.family,
        )
    }
}

/// What the menu checks and the formatting bar show: the style at the
/// insertion point (the character before it) or at the selection's start.
#[derive(Debug, Clone)]
pub struct Current {
    pub chars: CharStyle,
    pub para: ParaStyle,
    pub family: String,
    pub size: u16,
    pub rgb: [u8; 3],
}

impl Current {
    /// Face attribute `m` on.
    pub fn has(&self, m: u16) -> bool {
        self.chars.has(m)
    }
    pub fn plain(&self) -> bool {
        self.chars.mask() == 0
    }
    pub fn align(&self) -> u8 {
        self.para.align()
    }
    pub fn spacing(&self) -> f32 {
        self.para.spacing()
    }
}

/// The selection of text edit `id`, in characters.
fn selection(ctx: &egui::Context, id: egui::Id) -> Range<usize> {
    egui::TextEdit::load_state(ctx, id)
        .and_then(|s| s.cursor.char_range())
        .map_or(0..0, |r| {
            let (a, b) = (r.primary.index.0, r.secondary.index.0);
            a.min(b)..a.max(b)
        })
}

/// The next size of [`SIZES`] above (`up`) or below `s`.
pub(crate) fn step(s: u16, up: bool) -> u16 {
    if up {
        SIZES.iter().copied().find(|&x| x > s).unwrap_or(s)
    } else {
        SIZES.iter().rev().copied().find(|&x| x < s).unwrap_or(s)
    }
}

impl App {
    /// The field the Format menu acts on: Browse mode, a record's field
    /// entered (kept while the menu is open).
    pub(crate) fn format_field(&self) -> Option<Focus> {
        (self.mode() == Mode::Browse)
            .then_some(self.menu_state.field)
            .flatten()
            .filter(|f| f.record.is_some())
    }

    /// APP-11 v1.1 §2.6: Layout mode with a text object selected: its
    /// style for the Format menu, and the font families it lists.
    pub(crate) fn layout_text_style(&self) -> Option<(Current, Vec<String>)> {
        if self.mode() != Mode::Layout {
            return None;
        }
        self.designer.as_ref()?.text_style(self.doc.as_ref()?)
    }

    /// The formatting bar's field: the one last entered, in Browse mode
    /// (a click on the bar takes the keyboard from it).
    pub(crate) fn bar_field(&self, ctx: &egui::Context) -> Option<Focus> {
        (self.mode() == Mode::Browse)
            .then(|| toolbar::last_focus(ctx))
            .flatten()
            .filter(|f| f.record.is_some())
    }

    /// The font table's family names (`19/05`), by id.
    fn font_names(&self) -> std::collections::BTreeMap<u16, String> {
        let Some(d) = self.doc.as_ref() else {
            return Default::default();
        };
        fmstore::themes::read_fonts(d.file.bytes())
            .map(|m| m.into_iter().map(|(k, f)| (k, f.name)).collect())
            .unwrap_or_default()
    }

    /// The font families Format › Font lists: the file's font table and
    /// the field's own, in alphabetical order. ponytail: not every font
    /// installed (no font listing without a new dependency).
    pub(crate) fn font_families(&self, ctx: &egui::Context, f: Focus) -> Vec<String> {
        let mut v: Vec<String> = self.font_names().into_values().collect();
        v.push(FieldLook::of(ctx, f.id).family());
        v.sort_by_key(|s| s.to_lowercase());
        v.dedup_by(|a, b| a.eq_ignore_ascii_case(b));
        v
    }

    /// The style shown for field `f` ([`Current`]).
    pub(crate) fn current_style(&self, ctx: &egui::Context, f: Focus) -> Option<Current> {
        let (t, rec, key) = f.record?;
        let tb = self.doc.as_ref()?.db.table(t)?;
        let text = tb.raw(rec, key).cloned().unwrap_or_default();
        let st = tb.styled(rec, key).unwrap_or_else(|| Styled::plain(&text));
        let fl = FieldLook::of(ctx, f.id);
        let (base, pbase) = (fl.char_base(), fl.para_base());
        let sel = selection(ctx, f.id);
        let at = if sel.is_empty() {
            sel.start.saturating_sub(1)
        } else {
            sel.start
        };
        let chars = st.per_char(base).get(at).copied().unwrap_or(base);
        let starts = st.para_starts();
        let p = starts.iter().rposition(|s| *s <= sel.start).unwrap_or(0);
        let mut para = st.per_para(pbase).get(p).copied().unwrap_or(pbase);
        if para.mask() & para::ALIGN == 0 {
            para.0[29] = pbase.align();
        }
        if para.mask() & para::SPACING == 0 {
            para.0[14..18].copy_from_slice(&1f32.to_be_bytes());
        }
        let family = match chars.has(mask::FONT) {
            true => self.font_names().get(&chars.font()).cloned(),
            false => None,
        }
        .unwrap_or_else(|| fl.family());
        let size = if chars.has(mask::SIZE) {
            chars.size()
        } else {
            base.size()
        };
        let c = if chars.has(mask::COLOR) {
            chars.rgba()
        } else {
            base.rgba()
        };
        Some(Current {
            chars,
            para,
            family,
            size,
            rgb: [c[0], c[1], c[2]],
        })
    }

    /// The id of `family`'s face in this weight and slant in the file's
    /// font table (added when missing, as FileMaker added `Arial-BoldMT`,
    /// §2.3), `None` when no such face is installed.
    fn font_id(&mut self, family: &str, bold: bool, italic: bool) -> Option<u16> {
        let (name, ps) = crate::fonts::postscript(family, bold, italic)?;
        let d = self.doc.as_mut()?;
        let mut bytes = d.file.bytes().to_vec();
        let id =
            fmstore::themes::ensure_font(&mut bytes, &name, Some(&ps), Default::default()).ok()?;
        if bytes != d.file.bytes() {
            d.file = d.file.replaced(bytes).ok()?;
            // The new face's family, for drawing the runs.
            if let Ok(th) = fmp12::theme::themes(&d.file) {
                d.db.themes = th;
            }
        }
        Some(id)
    }

    /// Applies `cmd` to the selection of field `f`, stores the runs and
    /// gives the field the keyboard back with its selection.
    pub(crate) fn format_text(&mut self, ctx: &egui::Context, f: Focus, cmd: &Fmt) {
        // A click on the menu bar took the keyboard from the field, which
        // then kept only its insertion point: the selection as it was
        // before the menu opened.
        if self.menu_state.field.is_some_and(|m| m.id == f.id)
            && let Some(sel) = self.menu_state.selection
        {
            let mut st = egui::TextEdit::load_state(ctx, f.id).unwrap_or_default();
            st.cursor.set_char_range(Some(sel));
            st.store(ctx, f.id);
        }
        self.format_value(ctx, f, cmd);
        if let Some(st) = egui::TextEdit::load_state(ctx, f.id) {
            self.menu_state.selection = st.cursor.char_range();
            st.store(ctx, f.id);
        }
        self.refocus(f);
    }

    fn format_value(&mut self, ctx: &egui::Context, f: Focus, cmd: &Fmt) -> Option<()> {
        let (t, rec, key) = f.record?;
        let fl = FieldLook::of(ctx, f.id);
        let (base, pbase) = (fl.char_base(), fl.para_base());
        let field_family = fl.family();
        let names = self.font_names();
        let db = &self.doc.as_ref()?.db;
        if !db.can_edit_field(t, rec, engine::split_rep_key(key).0) {
            return None;
        }
        let tb = db.table(t)?;
        let text = tb.raw(rec, key).cloned().unwrap_or_default();
        let mut st = tb.styled(rec, key).unwrap_or_else(|| Styled::plain(&text));
        let per = st.per_char(base);
        let sel = selection(ctx, f.id);
        let sel = sel.start.min(per.len())..sel.end.min(per.len());
        let chosen = &per[sel.clone()];
        let family_of = |c: &CharStyle| match c.has(mask::FONT) {
            true => names
                .get(&c.font())
                .cloned()
                .unwrap_or(field_family.clone()),
            false => field_family.clone(),
        };
        match cmd {
            Fmt::Align(a) => st.apply_paras(sel, pbase, |p| p.set_align(*a)),
            Fmt::Spacing(n) => st.apply_paras(sel, pbase, |p| p.set_spacing(f32::from(*n))),
            _ if sel.is_empty() => return None,
            Fmt::Plain => st.apply_chars(sel, base, |c| c.clear(base)),
            Fmt::Size(n) => st.apply_chars(sel, base, |c| {
                c.set_mask(c.mask() | mask::SIZE);
                c.set_size(*n);
            }),
            Fmt::Grow(up) => st.apply_chars(sel, base, |c| {
                let now = if c.has(mask::SIZE) {
                    c.size()
                } else {
                    base.size()
                };
                c.set_mask(c.mask() | mask::SIZE);
                c.set_size(step(now, *up));
            }),
            Fmt::Color([r, g, b]) => st.apply_chars(sel, base, |c| {
                c.set_mask(c.mask() | mask::COLOR);
                c.set_rgba([*r, *g, *b, 0xFF]);
            }),
            Fmt::Face(m) => {
                let on = !chosen.iter().all(|c| c.has(*m));
                let mut after: Vec<CharStyle> = chosen.to_vec();
                for c in &mut after {
                    c.set_face_attr(*m, on);
                }
                // §2.3: bold and italic also set the font, to the face of
                // the family in that weight and slant.
                let fonts = if matches!(*m, mask::BOLD | mask::ITALIC) {
                    let want: Vec<(String, bool, bool)> = after
                        .iter()
                        .map(|c| (family_of(c), c.has(mask::BOLD), c.has(mask::ITALIC)))
                        .collect();
                    Some(self.font_ids(&want, &field_family))
                } else {
                    None
                };
                let mut i = 0;
                st.apply_chars(sel, base, |c| {
                    *c = after[i];
                    if let Some(ids) = &fonts {
                        set_font(c, ids[i]);
                    }
                    i += 1;
                });
            }
            Fmt::Font(name) => {
                let want: Vec<(String, bool, bool)> = chosen
                    .iter()
                    .map(|c| (name.clone(), c.has(mask::BOLD), c.has(mask::ITALIC)))
                    .collect();
                // Not regular in the field's family: the font stays set.
                let ids = self.font_ids(&want, "");
                let mut i = 0;
                st.apply_chars(sel, base, |c| {
                    set_font(c, ids[i]);
                    i += 1;
                });
            }
        }
        let d = self.doc.as_mut()?;
        let tb = d.db.tables.iter_mut().find(|x| x.id == t)?;
        let global = tb.is_global(key);
        tb.set_styled(rec, key, Some(st));
        if !global {
            d.db.touch(t, rec);
        }
        self.dirty = true;
        Some(())
    }

    /// The font id of each (family, bold, italic): `Some(None)` for the
    /// regular face of `own` (the field's: no font set), `None` when the
    /// face is not installed (the font left as it is).
    fn font_ids(&mut self, want: &[(String, bool, bool)], own: &str) -> Vec<FontPick> {
        let mut known: Vec<(&(String, bool, bool), FontPick)> = Vec::new();
        want.iter()
            .map(|w| {
                if let Some(k) = known.iter().find(|k| k.0 == w) {
                    return k.1;
                }
                let id = if !w.1 && !w.2 && w.0.eq_ignore_ascii_case(own) {
                    Some(None)
                } else {
                    self.font_id(&w.0, w.1, w.2).map(Some)
                };
                known.push((w, id));
                id
            })
            .collect()
    }

    /// The field gets the keyboard back next frame, its selection kept
    /// (as after Edit › Copy, [`crate::menus`]).
    fn refocus(&mut self, f: Focus) {
        self.menu_state.refocus(f);
    }

    /// APP-11 §2.2: the formatting bar, a grey band under the layout bar:
    /// font, size, text colour (with its menu), highlight, B, I, U, the
    /// four alignments. Its controls show the style at the insertion
    /// point of the field last entered and act on it.
    pub(crate) fn formatting_bar(&mut self, ui: &mut egui::Ui) {
        let field = self.bar_field(ui.ctx());
        let cur = field.and_then(|f| self.current_style(ui.ctx(), f));
        let fonts = field
            .map(|f| self.font_families(ui.ctx(), f))
            .unwrap_or_default();
        let mut cmd = None;
        ui.add_enabled_ui(cur.is_some(), |ui| {
            ui.horizontal_centered(|ui| {
                let family = cur.as_ref().map_or("", |c| c.family.as_str());
                egui::ComboBox::from_id_salt("app11_font")
                    .selected_text(family)
                    .width(140.0)
                    .show_ui(ui, |ui| {
                        for f in &fonts {
                            if ui.selectable_label(f == family, f).clicked() {
                                cmd = Some(Fmt::Font(f.clone()));
                            }
                        }
                    });
                let size = cur.as_ref().map_or(0, |c| c.size);
                egui::ComboBox::from_id_salt("app11_size")
                    .selected_text(format!("{size} pt"))
                    .width(60.0)
                    .show_ui(ui, |ui| {
                        for s in SIZES {
                            if ui.selectable_label(s == size, s.to_string()).clicked() {
                                cmd = Some(Fmt::Size(s));
                            }
                        }
                    });
                let rgb = cur.as_ref().map_or([0; 3], |c| c.rgb);
                let [r, g, b] = rgb;
                let swatch = egui::Button::new("A")
                    .fill(egui::Color32::from_rgb(r, g, b))
                    .min_size(egui::vec2(22.0, 20.0));
                if ui.add(swatch).clicked() {
                    cmd = Some(Fmt::Color(rgb));
                }
                ui.menu_button("▾", |ui| {
                    if let Some(c) = swatches(ui, &swatch_colors(false)) {
                        cmd = Some(Fmt::Color(c));
                        ui.close();
                    }
                });
                let on = |m: u16| cur.as_ref().is_some_and(|c| c.has(m));
                let hl = egui::Button::new(egui::RichText::new("T").strong())
                    .fill(egui::Color32::YELLOW)
                    .selected(on(mask::HIGHLIGHT));
                if ui.add(hl).clicked() {
                    cmd = Some(Fmt::Face(mask::HIGHLIGHT));
                }
                for (t, m) in [
                    ("B", mask::BOLD),
                    ("I", mask::ITALIC),
                    ("U", mask::UNDERLINE),
                ] {
                    let mut txt = egui::RichText::new(t);
                    txt = match m {
                        mask::BOLD => txt.strong(),
                        mask::ITALIC => txt.italics(),
                        _ => txt.underline(),
                    };
                    if ui.add(egui::Button::new(txt).selected(on(m))).clicked() {
                        cmd = Some(Fmt::Face(m));
                    }
                }
                ui.separator();
                let now = cur.as_ref().map_or(0, Current::align);
                for (_, en, _, a) in ALIGNS {
                    // 🔸 APP-11: *Justifié* not observed.
                    let enabled = a != align::JUSTIFY;
                    let r = ui.add_enabled(enabled, AlignIcon(a, now == a));
                    if r.on_hover_text(crate::tr(en)).clicked() {
                        cmd = Some(Fmt::Align(a));
                    }
                }
            });
        });
        if let (Some(f), Some(c)) = (field, cmd) {
            let ctx = ui.ctx().clone();
            self.format_text(&ctx, f, &c);
        }
    }
}

/// The colour swatches `colors` in a grid of twelve; the one clicked.
pub fn swatches(ui: &mut egui::Ui, colors: &[[u8; 3]]) -> Option<[u8; 3]> {
    let mut picked = None;
    egui::Grid::new("app11_swatches")
        .spacing(egui::vec2(2.0, 2.0))
        .show(ui, |ui| {
            for (i, c) in colors.iter().enumerate() {
                let [r, g, b] = *c;
                let (rect, resp) =
                    ui.allocate_exact_size(egui::vec2(14.0, 14.0), egui::Sense::click());
                ui.painter()
                    .rect_filled(rect, 0.0, egui::Color32::from_rgb(r, g, b));
                ui.painter().rect_stroke(
                    rect,
                    0.0,
                    egui::Stroke::new(1.0, egui::Color32::GRAY),
                    egui::StrokeKind::Inside,
                );
                if resp.clicked() {
                    picked = Some(*c);
                }
                if i % 12 == 11 {
                    ui.end_row();
                }
            }
        });
    picked
}

/// An alignment button: four lines aligned left, centred, right or
/// justified.
struct AlignIcon(u8, bool);

impl egui::Widget for AlignIcon {
    fn ui(self, ui: &mut egui::Ui) -> egui::Response {
        let (rect, resp) = ui.allocate_exact_size(egui::vec2(22.0, 20.0), egui::Sense::click());
        let v = ui.style().interact_selectable(&resp, self.1);
        ui.painter().rect_filled(rect, 2.0, v.weak_bg_fill);
        let stroke = egui::Stroke::new(1.0, v.fg_stroke.color);
        for (i, w) in [12.0, 8.0, 12.0, 8.0].into_iter().enumerate() {
            let w = if self.0 == align::JUSTIFY { 12.0 } else { w };
            let y = rect.top() + 5.0 + 3.0 * i as f32;
            let x = match self.0 {
                align::CENTER => rect.center().x - w / 2.0,
                align::RIGHT => rect.right() - 5.0 - w,
                _ => rect.left() + 5.0,
            };
            ui.painter().hline(x..=x + w, y, stroke);
        }
        resp
    }
}

/// [`App::font_ids`]'s answer for one face.
type FontPick = Option<Option<u16>>;

/// Sets `c`'s font from [`App::font_ids`]'s answer.
fn set_font(c: &mut CharStyle, id: FontPick) {
    match id {
        Some(Some(n)) => {
            c.set_mask(c.mask() | mask::FONT);
            c.set_font(n);
        }
        Some(None) => {
            c.set_mask(c.mask() & !mask::FONT);
            c.set_font(0);
        }
        None => {}
    }
}

/// The alignment commands of the menu and the bar: (French, English,
/// shortcut, alignment).
pub const ALIGNS: [(&str, &str, &str, u8); 4] = [
    ("A gauche", "Align Left", "Ctrl+Shift+L", align::LEFT),
    ("Centré", "Center", "Ctrl+*", align::CENTER),
    ("A droite", "Align Right", "Ctrl+Shift+ù", align::RIGHT),
    ("Justifié", "Full Justify", "Ctrl+Shift+$", align::JUSTIFY),
];

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;
    use crate::menus::Node;

    #[test]
    fn sizes_step() {
        assert_eq!(step(16, true), 18);
        assert_eq!(step(16, false), 14);
        assert_eq!(step(72, true), 72);
    }

    /// Format menu path `path` of the bar: (enabled, checked).
    fn item(bar: &[crate::menus::Menu], path: &[&str]) -> (bool, bool) {
        let mut nodes = &bar.iter().find(|m| m.label == path[0]).unwrap().items;
        for p in &path[1..path.len() - 1] {
            nodes = nodes
                .iter()
                .find_map(|n| match n {
                    Node::Sub { label, items, .. } if label == p => Some(items),
                    _ => None,
                })
                .unwrap();
        }
        let last = path[path.len() - 1];
        nodes
            .iter()
            .find_map(|n| match n {
                Node::Item(i) if i.label == last => Some((i.on, i.checked)),
                _ => None,
            })
            .unwrap()
    }

    /// APP-11 T16 / T20 in the app: no field entered, the text items are
    /// greyed; `abcd` entered with `bc` selected, Bold makes `bc` bold,
    /// checked at the insertion point; the vertical alignments stay
    /// greyed; Plain Text makes the value plain again (T15).
    #[test]
    fn format_menu_on_the_field_entered() {
        let ctx = egui::Context::default();
        ctx.set_embed_viewports(false);
        let mut app = crate::ui_tests::shop_app();
        crate::i18n::set_french(Some(false));
        let t = app.table().unwrap();
        let d = app.doc.as_mut().unwrap();
        let name = d.db.table(t).unwrap().fields.iter().find(|f| {
            f.data_type == fmp12::schema::DataType::Text
                && f.kind == fmp12::schema::FieldKind::Normal
                && !f.def.global()
        });
        let name = name.unwrap().id;
        let rec = d.db.new_record(t).unwrap();
        d.db.set_values(t, rec, &[(name, "abcd".into())]);
        let bar = app.menu_bar_model(&ctx);
        assert_eq!(item(&bar, &["Format", "Style", "Bold"]), (false, false));

        let f = Focus {
            id: egui::Id::NULL.with("app11_test_field"),
            record: Some((t, rec, name)),
            find: None,
        };
        let select = |a: usize, b: usize| {
            use egui::text::{CCursor, CCursorRange};
            let mut st = egui::TextEdit::load_state(&ctx, f.id).unwrap_or_default();
            st.cursor
                .set_char_range(Some(CCursorRange::two(CCursor::new(a), CCursor::new(b))));
            st.store(&ctx, f.id);
        };
        select(1, 3);
        app.menu_state.field = Some(f);
        app.format_text(&ctx, f, &Fmt::Face(mask::BOLD));
        let db = &app.doc.as_ref().unwrap().db;
        let st = db.styled_rep(t, rec, name, 1).unwrap();
        let on: Vec<bool> = (0..4)
            .map(|i| st.per_char(CharStyle::plain(12, [0; 4]))[i].has(mask::BOLD))
            .collect();
        assert_eq!(on, [false, true, true, false]);
        assert_eq!(db.value(t, rec, name).to_text(), "abcd");

        select(2, 2);
        app.menu_state.field = Some(f);
        let bar = app.menu_bar_model(&ctx);
        assert_eq!(item(&bar, &["Format", "Style", "Bold"]), (true, true));
        assert_eq!(
            item(&bar, &["Format", "Style", "Plain Text"]),
            (true, false)
        );
        assert_eq!(item(&bar, &["Format", "Alignment", "Top"]), (false, false));
        assert_eq!(
            item(&bar, &["Format", "Alignment", "Align Left"]),
            (true, true)
        );

        // Centre: the paragraph of the insertion point.
        app.format_text(&ctx, f, &Fmt::Align(align::CENTER));
        app.menu_state.field = Some(f);
        let bar = app.menu_bar_model(&ctx);
        assert_eq!(item(&bar, &["Format", "Alignment", "Center"]), (true, true));

        select(0, 4);
        app.format_text(&ctx, f, &Fmt::Plain);
        app.format_text(&ctx, f, &Fmt::Align(align::LEFT));
        let db = &app.doc.as_ref().unwrap().db;
        let st = db.styled_rep(t, rec, name, 1);
        // Left set on purpose stays a paragraph style, not plain.
        assert!(
            st.as_ref()
                .is_some_and(|s| s.chars.is_empty() && !s.paras.is_empty())
        );
        crate::i18n::set_french(None);
    }
}
