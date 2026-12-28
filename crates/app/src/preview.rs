//! Preview mode: the found set laid out on pages, as FileMaker previews
//! and prints it (pagination from the `print` crate).

use eframe::egui::{self, Color32, Rect, Stroke, Vec2};
use fmp12::layouts::Layout;

use crate::look::{self, Look};
use crate::{Doc, chrome, merge_fields, tr};

/// Printed text named by its words over its glyphs' ink (VIS-34
/// measures the ink), in the look's font.
fn ink_node(ui: &egui::Ui, ink: Rect, s: &str, lk: &Look) {
    if !ink.is_positive() {
        return;
    }
    let id = ui
        .scope_id()
        .with(("bc_print_ink", s, ink.min.x as i32, ink.min.y as i32));
    let r = ui.interact(ink, id, egui::Sense::hover());
    r.widget_info(|| {
        let mut info = egui::WidgetInfo::labeled(egui::Role::GenericContainer, true, s);
        info.label = None;
        info.current_text_value = Some(s.to_owned());
        info
    });
    let family = lk.family.as_deref().and_then(|f| f.split(',').next());
    crate::fonts::note(ui.ctx(), r.id, family.unwrap_or("Segoe UI"), lk.font_size);
}

/// The page Preview lays out: the paper of File › Print Setup… (A4
/// portrait by default) with the default printer's non-printable bands
/// (VIS-34 v1.1: 11 pt left and top, 12 pt right; 🔸 the bottom one not
/// seen, taken as the top's), or the layout's fixed margins when its
/// print setup stores them. ponytail: the bands are the default printer's
/// as measured, kept on every paper and orientation; a real printer's
/// would come from its driver.
pub(crate) fn paper(setup: print::PageSetup, layout: &Layout) -> print::Paper {
    page_setup(setup, layout, [11.0, 12.0, 11.0, 11.0])
}

/// The page Save as PDF and Print lay out: the Print Setup paper with 12
/// points of margin on every side (PRN-01 §2.3–2.4, PRN-02 §2.3; landscape
/// too, §2.7), or the layout's fixed margins.
pub(crate) fn pdf_paper(setup: print::PageSetup, layout: &Layout) -> print::Paper {
    page_setup(setup, layout, [12.0; 4])
}

/// `setup`'s paper with `margins` (top, right, bottom, left), or the
/// layout's fixed ones.
fn page_setup(setup: print::PageSetup, layout: &Layout, margins: [f64; 4]) -> print::Paper {
    setup.paper(if layout.options & fmstore::labels::F1_FIXED_MARGINS != 0 {
        // Stored as top, left, bottom, right.
        let [t, l, b, r] = layout.margins;
        [t, r, b, l]
    } else {
        margins
    })
}

/// Draws page `page` of the preview and returns the page count.
pub fn draw(
    ui: &mut egui::Ui,
    doc: &Doc,
    layout: &Layout,
    found: &[usize],
    sort: &[(u32, engine::Order)],
    page: usize,
) -> usize {
    let paper = paper(doc.page_setup, layout);
    let table = doc
        .db
        .table_of((layout.table_occurrence & 0xFFF) as u32)
        .map_or(0, |t| t.id);
    let shown = doc.shown(table, found, sort);
    let pages = shown.pages(&doc.db, layout, &paper);
    let Some(p) = pages.get(page.min(pages.len().saturating_sub(1))) else {
        ui.label("—");
        return 0;
    };
    let layout_to = (layout.table_occurrence & 0xFFF) as u32;
    // The page's printed number (PRN-01 v1.3: restarted by « N° de page
    // initial… ») for `{{NuméroPage}}`; PageCount only while printing.
    calc::functions::set_page(p.number, None);
    let sort_fields: Vec<u32> = sort.iter().map(|(f, _)| *f).collect();
    let found_set = engine::FoundSet {
        table,
        records: found,
        sort: &sort_fields,
    };
    let theme = fmp12::theme::of_layout(&doc.db.themes, layout);
    let theme = theme.as_deref();
    let looks: Vec<Look> = layout
        .objects
        .iter()
        .map(|o| look::resolve(theme, &fmp12::theme::ObjectStyle::parse(&o.style_raw)))
        .collect();
    // VIS-34 v1.1: the page from the content area's corner at 100 %, its
    // non-printable bands #F0F0F0, the printable area white inside a
    // dotted #787878 line; a black line after the page, #C0C0C0 beyond.
    let page_size = Vec2::new(paper.width.ceil() as f32, paper.height.ceil() as f32);
    let (resp, painter) =
        ui.allocate_painter(page_size + Vec2::new(1.0, 0.0), egui::Sense::hover());
    let window = ui.clip_rect();
    let page_rect = Rect::from_min_size(resp.rect.min, page_size);
    let bg = ui.painter();
    bg.rect_filled(
        Rect::from_x_y_ranges(page_rect.right()..=window.right(), window.y_range()),
        0.0,
        chrome::rgb(0xC0C0C0),
    );
    bg.rect_filled(
        Rect::from_x_y_ranges(page_rect.x_range(), window.y_range()),
        0.0,
        chrome::rgb(0xF0F0F0),
    );
    bg.vline(
        page_rect.right() + 0.5,
        window.y_range(),
        Stroke::new(1.0, Color32::BLACK),
    );
    let [mt, mr, mb, ml] = paper.margins;
    let area = Rect::from_min_max(
        (page_rect.min + Vec2::new(ml as f32, mt as f32)).round(),
        (page_rect.max - Vec2::new(mr as f32, mb as f32)).round(),
    );
    chrome::region(
        ui,
        Rect::from_min_max(
            page_rect.min,
            egui::pos2(page_rect.right(), area.top() - 1.0),
        ),
        tr("Grey band above the page"),
    );
    painter.rect_filled(area, 0.0, Color32::WHITE);
    // The printable area's edge, dotted, 1 px outside it.
    let edge = Rect::from_min_max(area.min - Vec2::splat(0.5), area.max + Vec2::splat(0.5));
    for (a, b) in [
        (edge.left_top(), edge.right_top()),
        (edge.right_top(), edge.right_bottom()),
        (edge.left_bottom(), edge.right_bottom()),
        (edge.left_top(), edge.left_bottom()),
    ] {
        painter.extend(egui::Shape::dotted_line(
            &[a, b],
            chrome::rgb(0x787878),
            2.0,
            0.5,
        ));
    }
    chrome::region(
        ui,
        Rect::from_min_max(area.min - Vec2::splat(1.0), area.max).intersect(window),
        tr("Page"),
    );
    // Objects past the printable area are cut, as on paper.
    // ponytail: pages across are not specified (nor printed in the PDF).
    let painter = painter.with_clip_rect(area);
    // Front panel of each tab control: field 6, else its first panel.
    let front = |tc: u64| {
        let t = layout.objects.iter().find(|o| o.id == tc)?;
        t.active_child.or_else(|| {
            layout
                .objects
                .iter()
                .filter(|x| x.parent == Some(tc) && matches!(x.kind, 12 | 17))
                .map(|x| x.id)
                .min()
        })
    };
    let visible = |o: &fmp12::layouts::LayoutObject| {
        let mut p = o.parent;
        while let Some(id) = p {
            let Some(a) = layout.objects.iter().find(|x| x.id == id) else {
                break;
            };
            // A portal draws its own rows. Popovers do not print; tab and
            // slide panels only the front one.
            if matches!(a.kind, 9 | 15)
                || (matches!(a.kind, 12 | 17) && a.parent.and_then(front) != Some(a.id))
            {
                return false;
            }
            p = a.parent;
        }
        !matches!(o.kind, 12 | 15 | 17)
    };
    for band in &p.bands {
        let part = &layout.parts[band.part];
        let dy = mt + band.y - part.top - band.from;
        // PRN-01 v1.6 §2.7 (PR13): a cut band draws the whole part moved up
        // by `from`, clipped to the piece (objects 1 px in, as below); v1.7
        // (PR14) down to the page's limit when the cut was raised to a
        // line's top (line positions are the PDF writer's, `print`).
        // ponytail: egui paints a text object whole, so the lower part of a
        // line above a raised cut also shows at the next page's top.
        let painter = if band.cut(part) {
            let top = page_rect.min.y + (mt + band.y) as f32 + 1.0;
            let clip = Rect::from_x_y_ranges(page_rect.x_range(), top..=top + band.clip as f32);
            painter.with_clip_rect(clip.intersect(painter.clip_rect()))
        } else {
            painter.clone()
        };
        // The part's fill, as printed.
        let style = fmp12::theme::ObjectStyle::parse(&part.style_raw);
        let pl = look::resolve(theme, &style);
        let r = Rect::from_min_size(
            egui::pos2(area.left(), page_rect.min.y + (part.top + dy) as f32),
            Vec2::new(layout.width as f32, part.height as f32),
        );
        if let Some(bg) = pl.background {
            painter.rect_filled(r, 0.0, bg);
        }
        pl.paint_under(&painter, r, false);
        // As printed: not those that would cover all of it.
        let [t, _, b, _] = pl.insets();
        if t + b < r.height() {
            pl.paint_borders(&painter, r);
        }
        // PRN-01 §2.5: hide when printing, slide left.
        let at = print::printed(
            layout,
            layout.objects.iter().filter(|o| {
                let b = layout.absolute(o);
                band.meets(part, b.top, b.bottom) && visible(o)
            }),
            |o| {
                o.field
                    .map(|f| print::field_text(&doc.db, layout, found, sort, band, f, &shown.sums))
            },
            |o, s| {
                let lk = layout
                    .objects
                    .iter()
                    .position(|x| x.id == o.id)
                    .map(|i| &looks[i]);
                lk.map_or(0.0, |lk| {
                    f64::from(print::chart::text_width(s, lk.font_size, lk.bold))
                })
            },
        );
        for (o, lk) in layout.objects.iter().zip(&looks).rev() {
            let Some(b) = at.get(&o.id).cloned() else {
                continue;
            };
            // VIS-34 v1.1: objects 1 px right of and below the printable
            // area's corner (the portal at 151, 277 for 12 + 138, 146 + 130).
            let r = Rect::from_min_max(
                page_rect.min + Vec2::new((b.left + ml) as f32, (b.top + dy) as f32),
                page_rect.min + Vec2::new((b.right + ml) as f32, (b.bottom + dy) as f32),
            )
            .translate(Vec2::splat(1.0));
            // LAY-06 v1.7: a rotated object is drawn turned, text included.
            let (r, _turn) = crate::display::Turn::start(&painter, o, r);
            if crate::chart::draw(ui.ctx(), &painter, doc, layout, o, r, found, band.record) {
                continue;
            }
            let oc = crate::objects::context(table, layout_to, band.record, Some(found_set));
            if print::objects::hidden(&doc.db, o, oc) {
                continue;
            }
            let at = o.field.and_then(|(to, field, _)| {
                let to = (to & 0xFFF) as u32;
                let tbl = doc.db.table_of(to)?.id;
                // Summaries are computed over the band's records below.
                let kind = doc.db.table(tbl)?.field(field as u32)?.kind;
                if kind == fmp12::schema::FieldKind::Summary {
                    return None;
                }
                let rec = doc.db.row_record(layout_to, band.record?, to)?;
                Some((tbl, rec, field as u32))
            });
            // Calculations see the found set (GetSummary).
            let own = (o.field).filter(|f| (f.0 & 0xFFF) as u32 == layout_to);
            let own = own.map(|_| found_set);
            // As Browse mode: <No Access> for what the account cannot see.
            let unseen = match (at, o.field) {
                (Some((t, r, f)), _) => !doc.db.can_see(t, r, f),
                (None, Some(f)) => print::no_access(&doc.db, layout_to, f, band.record),
                _ => false,
            };
            let value = at.map(|(t, r, f)| doc.db.value_in(t, r, f, 1, own));
            let cond_look;
            let lk = if o.conditions.is_empty() || unseen {
                lk
            } else {
                let v = value
                    .clone()
                    .unwrap_or_else(|| calc::Value::text(o.text.clone().unwrap_or_default()));
                cond_look =
                    crate::objects::conditional_look(doc, theme, o, &v, oc, fmp12::theme::NORMAL);
                &cond_look
            };
            // A line or an oval, not their box.
            if matches!(o.kind, 4 | 7) {
                crate::display::draw(&painter, o, lk, r, None, true);
                continue;
            }
            lk.paint_box(&painter, r);
            if let Some((_, rows, first)) = o.portal {
                let [t, ri, b, le] = lk.insets();
                let inner = Rect::from_min_max(r.min + Vec2::new(le, t), r.max - Vec2::new(ri, b));
                let style = fmp12::theme::ObjectStyle::parse(&o.style_raw);
                let h = inner.height() / rows.max(1) as f32;
                let skip = first.saturating_sub(1) as usize;
                for n in 0..rows.max(1) as usize {
                    if let Some(row) = look::portal_row(theme, &style, skip + n, false) {
                        let top = inner.top() + n as f32 * h;
                        row.paint_box(
                            &painter,
                            Rect::from_x_y_ranges(inner.x_range(), top..=top + h),
                        );
                    }
                }
            }
            if o.kind == fmp12::layouts::kind::PORTAL {
                chrome::region(ui, r.intersect(ui.clip_rect()), tr("Portal"));
                let (Some((pto, ..)), Some(rec)) = (o.portal, band.record) else {
                    continue;
                };
                let related =
                    crate::portal_rows(doc, o, layout_to, rec, (pto & 0xFFF) as u32, found);
                for cell in
                    print::portal_cells(&doc.db, layout, o, lk.insets(), rec, &related, found_set)
                {
                    let row = (cell.to, Some(cell.record));
                    doc.db.windows.drawn.set((layout_to, Some(rec)), row);
                    let (c, lk) = (&layout.objects[cell.object], &looks[cell.object]);
                    let (x, y, w, h) = cell.rect;
                    let cr = Rect::from_min_size(
                        r.min + Vec2::new(x as f32, y as f32),
                        Vec2::new(w as f32, h as f32),
                    );
                    lk.paint_box(&painter, cr);
                    if let Some(s) = cell.text.as_deref() {
                        let unseen = s == engine::NO_ACCESS_TEXT;
                        let s = if unseen {
                            tr(engine::NO_ACCESS_TEXT)
                        } else {
                            s
                        };
                        let ink = lk.paint_text_ink(&painter, cr, s);
                        ink_node(ui, ink, s, lk);
                    } else if let Some(s) = &c.text {
                        let (to, rec, names) = (cell.to, Some(cell.record), c.merges_names());
                        let shown = |s: &str| {
                            if !c.live_text() {
                                return s.to_string();
                            }
                            let s = print::placeholders(&doc.db, c, s, to, rec, None);
                            let vars = Default::default();
                            merge_fields(doc, &vars, &s, names, to, rec, found_set, None)
                        };
                        let ink = lk.paint_styled_ink(&painter, cr, c, shown);
                        ink_node(ui, ink, &shown(s), lk);
                    }
                }
                doc.db.windows.drawn.clear();
                continue;
            }
            if let Some(p) = o.picture.and_then(|id| doc.db.pictures.get(&id)) {
                crate::container::picture(ui.ctx(), &painter, r, p.data());
            }
            let missing = o
                .field
                .is_some_and(|f| doc.db.file_missing((f.0 & 0xFFF) as u32));
            if unseen || missing {
                let s = tr(if missing {
                    "<File Missing>"
                } else {
                    engine::NO_ACCESS_TEXT
                });
                let ink = lk.paint_text_ink(&painter, r, s);
                ink_node(ui, ink, s, lk);
                continue;
            }
            if let Some(f) = o.field.filter(|_| print::objects::concealed(o)) {
                let s = print::field_text(&doc.db, layout, found, sort, band, f, &shown.sums);
                let s = print::objects::bullets(&s);
                let ink = lk.paint_text_ink(&painter, r, &s);
                ink_node(ui, ink, &s, lk);
                continue;
            }
            // LAY-08 v1.2 §2.7: a checkbox or radio set draws its items.
            if let (3 | 4, Some(vl), Some(v)) = (o.display, o.value_list, value.as_ref()) {
                let values = doc.list_items(vl, band.record.map(|r| (layout_to, r)));
                crate::controls::paint_set(&painter, lk, r, o.display, &values.0, &v.to_text());
                continue;
            }
            if let Some(u) = o.url.as_ref() {
                let url = doc
                    .db
                    .eval_tokens(u, table, layout_to, band.record)
                    .to_text();
                lk.paint_text(&painter, r, &url);
                continue;
            }
            // APP-11: a styled value is drawn with its runs (formatted, in
            // its first run's style).
            let styled = at.and_then(|(t, r, f)| doc.db.styled_rep(t, r, f, 1));
            if let Some((s, color)) = value.as_ref().and_then(|v| {
                let stored = at.and_then(|(t, r, f)| doc.db.stored_rep(t, r, f, 1));
                crate::objects::formatted(doc, o, v, stored)
            }) {
                let mut l2 = lk.clone();
                l2.color = color.unwrap_or(lk.color);
                if let Some(st) = styled.as_ref().filter(|_| color.is_none()) {
                    l2.paint_value(&painter, r, &st.whole(&s));
                    continue;
                }
                let ink = l2.paint_text_ink(&painter, r, &s);
                ink_node(ui, ink, &s, lk);
                continue;
            }
            if let Some(st) = &styled {
                lk.paint_value(&painter, r, st);
                continue;
            }
            // Buttons and popover buttons with an icon: the icon in the
            // icon colour, the label beside it (as printed, `print::svg`).
            if matches!(o.kind, 10 | 14)
                && crate::svg::button_icon(o, &[&doc.db.pictures]).is_some()
            {
                let label = match &o.label {
                    Some(l) => doc
                        .db
                        .eval_tokens(l, table, layout_to, band.record)
                        .to_text(),
                    None => o.text.clone().unwrap_or_default(),
                };
                let ctx = ui.ctx().clone();
                crate::svg::paint_button(
                    &ctx,
                    &painter,
                    lk,
                    o,
                    &[&doc.db.pictures],
                    r,
                    1.0,
                    &label,
                );
                continue;
            }
            let text = if let Some((to, field, _)) = o.field {
                let to = (to & 0xFFF) as u32;
                let rec = band.record;
                let tbl = doc.db.table_of(to).map(|x| x.id);
                let r = rec.and_then(|r| doc.db.row_record(layout_to, r, to));
                let summary = tbl
                    .and_then(|t| doc.db.table(t)?.field(field as u32))
                    .is_some_and(|f| f.kind == fmp12::schema::FieldKind::Summary);
                match (tbl, r) {
                    _ if summary => print::field_text(
                        &doc.db,
                        layout,
                        found,
                        sort,
                        band,
                        o.field.unwrap_or_default(),
                        &shown.sums,
                    ),
                    (Some(tid), Some(r)) => doc.db.value_in(tid, r, field as u32, 1, own).to_text(),
                    _ => String::new(),
                }
            } else if let Some(l) = o.label.as_ref().filter(|_| matches!(o.kind, 10 | 14 | 18)) {
                doc.db
                    .eval_tokens(l, table, layout_to, band.record)
                    .to_text()
            } else if o.text.is_some() {
                // LAY-09 v1.5 §2.5: without the placeholder bit, drawn
                // as stored.
                let live = o.live_text();
                let shown_sums = &shown.sums;
                let shown = |s: &str| {
                    if !live {
                        return s.to_string();
                    }
                    let s =
                        print::placeholders(&doc.db, o, s, layout_to, band.record, Some(found_set));
                    merge_fields(
                        doc,
                        &Default::default(),
                        &s,
                        o.merges_names(),
                        layout_to,
                        band.record,
                        found_set,
                        Some(&|f| {
                            if print::no_access(&doc.db, layout_to, f, band.record) {
                                return tr(engine::NO_ACCESS_TEXT).into();
                            }
                            print::field_text(&doc.db, layout, found, sort, band, f, shown_sums)
                        }),
                    )
                };
                let ink = lk.paint_styled_ink(&painter, r, o, shown);
                // Named by what it prints (`Page 2`, not `Page {{1015}}`).
                ink_node(ui, ink, &shown(o.text.as_deref().unwrap_or("")), lk);
                continue;
            } else {
                String::new()
            };
            if !text.is_empty() {
                // FileMaker's line breaks (`\r`) break lines, as in Browse.
                let ink = lk.paint_text_ink(&painter, r, &text);
                ink_node(ui, ink, &text, lk);
            }
        }
    }
    calc::functions::set_page(0, None);
    pages.len()
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use eframe::egui;

    /// Preview shows `{{PageNumber}}` (and `Get ( PageNumber )`) for the
    /// page drawn; PageCount only while printing; both reset after.
    #[test]
    fn page_number_symbol_in_preview() {
        let app = crate::ui_tests::shop_app();
        let d = app.doc.as_ref().unwrap();
        let mut l = d.layouts[app.layout].clone();
        let top = l.parts.iter().find(|p| p.kind == 4).unwrap().top + 40.0;
        l.objects.push(fmp12::layouts::LayoutObject {
            id: 900,
            kind: 2,
            bounds: fmp12::layouts::Bounds {
                top,
                left: 10.0,
                bottom: top + 20.0,
                right: 200.0,
            },
            text: Some("Pg {{PageNumber}}/{{PageCount}}.".into()),
            ..Default::default()
        });
        let ctx = egui::Context::default();
        let mut out = ctx.run_ui(egui::RawInput::default(), |ui| {
            super::draw(ui, d, &l, &[0], &[], 0);
        });
        let texts: Vec<String> = out
            .shapes
            .iter()
            .filter_map(|c| match &c.shape {
                egui::Shape::Text(t) => Some(t.galley.text().to_string()),
                _ => None,
            })
            .collect();
        out.textures_delta.clear();
        assert!(texts.iter().any(|t| t == "Pg 1/."), "{texts:?}");
        let flag = d.db.eval_source("Get ( PageNumber )", 0, 0, None);
        assert_eq!(flag.to_text(), "0");
    }

    /// A button and a popover button with icons: Preview draws both icons
    /// (textures) and the button's label beside its icon.
    #[test]
    fn button_icons_in_preview() {
        use fmp12::layouts::{Bounds, Icon, LayoutObject, icon_position};
        let mut app = crate::ui_tests::shop_app();
        let i = app.layout;
        let d = app.doc.as_mut().unwrap();
        let svg = fmstore::icons::PLACEHOLDER_SVG.as_bytes().to_vec();
        d.db.pictures
            .insert(77, fmp12::containers::Stored::new_icon("plus.svg", &svg));
        let mut l = d.layouts[i].clone();
        let top = l.parts.iter().find(|p| p.kind == 4).unwrap().top + 40.0;
        for (id, kind, left, position) in [
            (901, 10, 10.0, icon_position::LEFT),
            (902, 14, 220.0, icon_position::ICON_ONLY),
        ] {
            l.objects.push(LayoutObject {
                id,
                kind,
                bounds: Bounds {
                    top,
                    left,
                    bottom: top + 30.0,
                    right: left + 120.0,
                },
                text: Some(format!("Label {id}")),
                icon: Some(Icon {
                    picture: 77,
                    size: 16,
                    position,
                }),
                ..Default::default()
            });
        }
        let d = app.doc.as_ref().unwrap();
        let ctx = egui::Context::default();
        let mut out = ctx.run_ui(egui::RawInput::default(), |ui| {
            super::draw(ui, d, &l, &[0], &[], 0);
        });
        let texts: Vec<String> = out
            .shapes
            .iter()
            .filter_map(|c| match &c.shape {
                egui::Shape::Text(t) => Some(t.galley.text().to_string()),
                _ => None,
            })
            .collect();
        let images = out
            .shapes
            .iter()
            .filter(|c| matches!(&c.shape, egui::Shape::Mesh(m) if m.texture_id != egui::TextureId::default()))
            .count();
        out.textures_delta.clear();
        assert!(texts.iter().any(|t| t == "Label 901"), "{texts:?}");
        assert!(!texts.iter().any(|t| t == "Label 902"), "{texts:?}");
        assert_eq!(images, 2);
    }
}
