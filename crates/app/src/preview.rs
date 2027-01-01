//! Preview mode: the found set laid out on pages, as FileMaker previews
//! and prints it (pagination from the `print` crate).

use eframe::egui::{self, Color32, Rect, Stroke, Vec2};
use fmp12::layouts::Layout;

use std::rc::Rc;
use std::sync::Arc;

use fmstore::pdf::{Shape, TextBlock};

use crate::{Doc, chrome, display, tr};

/// The page on show, drawn by `print` once, as it prints; painted at every
/// frame.
/// ponytail: what [`crate::memo`] does not track (the clock, Get functions)
/// follows when the page is turned or Preview entered again.
#[derive(Default)]
pub(crate) struct Sheet {
    /// The pages it is one of, which one, in French.
    of: Option<(Rc<Vec<print::Page>>, usize, bool)>,
    /// The last pass it was painted in.
    pass: u64,
    drawn: print::Out,
    fonts: Vec<Arc<display::Font>>,
}

/// Printed text named by its words over its glyphs' ink (VIS-34
/// measures the ink).
struct Said {
    /// The text box: the same for the lines of one text.
    of: (f64, f64, f64),
    ink: Rect,
    text: String,
    /// Its font and size.
    font: (usize, f64),
}

impl Said {
    fn node(&self, ui: &egui::Ui, fonts: &[print::FontFile]) {
        let (ink, s) = (self.ink, self.text.as_str());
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
        let family = fonts.get(self.font.0).map_or("Segoe UI", |f| &f.family);
        crate::fonts::note(ui.ctx(), r.id, family, self.font.1 as f32);
    }
}

fn block(s: &Shape) -> Option<&TextBlock> {
    match s {
        Shape::Block(b) => Some(b),
        Shape::Rotated { shapes, .. } => shapes.iter().find_map(block),
        Shape::Faded { shape, .. } => block(shape),
        _ => None,
    }
}

/// The page Preview lays out: the paper of File › Print Setup… (A4
/// portrait by default) with the default printer's non-printable bands
/// (VIS-34 v1.1: 11 pt left and top, 12 pt right; the bottom one, not
/// seen, leaves the printable height of [`pdf_paper`], 818 points on A4 and
/// 571 across it, PRN-01 v1.12 §2.8.1: the pages break alike), or the
/// layout's fixed margins when its print setup stores them. ponytail: the bands are the default printer's
/// as measured, kept on every paper and orientation; a real printer's
/// would come from its driver.
pub(crate) fn paper(setup: print::PageSetup, layout: &Layout) -> print::Paper {
    page_setup(setup, layout, [11.0, 12.0, 13.0, 11.0])
}

/// The page Save as PDF and Print lay out: the Print Setup paper with 12
/// points of margin on every side (PRN-01 §2.3–2.4, PRN-02 §2.3; landscape
/// too, §2.7), or the layout's fixed margins.
pub(crate) fn pdf_paper(setup: print::PageSetup, layout: &Layout) -> print::Paper {
    page_setup(setup, layout, [12.0; 4])
}

/// `setup`'s paper with its own margins, or `margins` (top, right, bottom,
/// left) when it has none, or the layout's fixed ones.
fn page_setup(setup: print::PageSetup, layout: &Layout, margins: [f64; 4]) -> print::Paper {
    setup.paper(if layout.options & fmstore::labels::F1_FIXED_MARGINS != 0 {
        // Stored as top, left, bottom, right.
        let [t, l, b, r] = layout.margins;
        [t, r, b, l]
    } else {
        setup.page_margins().unwrap_or(margins)
    })
}

/// Draws page `page` of the preview and returns the page count. `table`:
/// `layout` is Table view's, from [`crate::App::table_on_paper`].
pub fn draw(
    ui: &mut egui::Ui,
    doc: &Doc,
    layout: &Layout,
    table: bool,
    found: &[usize],
    sort: &[engine::SortedBy],
    page: usize,
) -> usize {
    let paper = paper(doc.page_setup, layout);
    let t = doc
        .db
        .table_of((layout.table_occurrence & 0xFFF) as u32)
        .map_or(0, |t| t.id);
    let shown = doc.shown(t, found, sort);
    let pages = shown.pages(&doc.db, layout, &paper);
    let at = page.min(pages.len().saturating_sub(1));
    let Some(p) = pages.get(at) else {
        ui.label("—");
        return 0;
    };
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
    let area = area.intersect(window);

    let of = Some((pages.clone(), at, crate::i18n::french()));
    let same = |a: &Option<(Rc<Vec<print::Page>>, usize, bool)>| match (a, &of) {
        (Some(a), Some(b)) => Rc::ptr_eq(&a.0, &b.0) && (a.1, a.2) == (b.1, b.2),
        _ => false,
    };
    let dots = ui.pixels_per_point() * crate::phone::zoom(&painter);
    let pass = ui.ctx().cumulative_pass_nr();
    let mut sheet = shown.sheet.borrow_mut();
    if !same(&sheet.of) || sheet.drawn.dots != dots || sheet.pass + 1 < pass {
        sheet.drawn.dots = dots;
        let print = print::PrintOptions {
            references: Some(&crate::container::references(doc)),
            tr,
            table: table.then_some(layout),
            ..Default::default()
        };
        print::preview(
            &mut sheet.drawn,
            &doc.db,
            layout,
            (found, sort),
            &shown.sums,
            p,
            &paper,
            &print,
        );
        sheet.fonts = display::printed(&sheet.drawn.fonts);
        sheet.of = of;
    }
    sheet.pass = pass;

    // VIS-34 v1.1: objects 1 px right of and below the printable
    // area's corner (the portal at 151, 277 for 12 + 138, 146 + 130).
    let origin = page_rect.min + Vec2::splat(1.0);
    for &(x, y, w, h) in &sheet.drawn.portals {
        let r = Rect::from_min_size(
            origin + Vec2::new(x as f32, y as f32),
            Vec2::new(w as f32, h as f32),
        );
        chrome::region(ui, r.intersect(window), tr("Portal"));
    }
    let mut said: Vec<Said> = Vec::new();
    for g in sheet.drawn.pages.iter().flat_map(|p| &p.groups) {
        // Painted from the group's corner, then moved to its place.
        let place = display::rect(&g.bounds).translate(origin.to_vec2());
        let by = place.min.to_vec2();
        let mut p = painter.clone();
        p.set_clip_rect(place.translate(-by));
        let from = display::mark(&p);
        for s in &g.shapes {
            let from = display::mark(&p);
            display::paint(&p, s.bounds(), s, &sheet.fonts);
            let Some(b) = block(s) else { continue };
            let of = (b.bounds.left, b.bounds.right, b.bounds.bottom);
            if said.last().is_none_or(|l| l.of != of) {
                said.push(Said {
                    of,
                    ink: Rect::NOTHING,
                    text: String::new(),
                    font: b.runs.first().map_or((0, 0.0), |r| (r.font, r.size)),
                });
            }
            let Some(all) = said.last_mut() else { continue };
            display::since(&p, from, |c| {
                let egui::Shape::Text(t) = &c.shape else {
                    return;
                };
                let ink = t.visual_bounding_rect().intersect(c.clip_rect);
                if ink.is_positive() {
                    all.ink = all.ink.union(ink.translate(by));
                }
                // A line broken between words ends with its space.
                if !all.text.is_empty() && !all.text.ends_with(' ') {
                    all.text.push('\n');
                }
                all.text.push_str(t.galley.text());
            });
        }
        display::since(&p, from, |c| {
            c.shape.translate(by);
            c.clip_rect = c.clip_rect.translate(by).intersect(area);
        });
    }
    for s in said {
        s.node(ui, &sheet.drawn.fonts);
    }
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
            super::draw(ui, d, &l, false, &[0], &[], 0);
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

    /// PRN-01 v1.12 §2.8.1 (V01, V02): Preview has the PDF's printable
    /// height, upright and across, so as many pages.
    #[test]
    fn preview_breaks_pages_as_the_pdf() {
        use fmp12::layouts::part;
        let app = crate::ui_tests::shop_app();
        let d = app.doc.as_ref().unwrap();
        let mut l = d.layouts[app.layout].clone();
        l.objects.clear();
        for (landscape, header, body) in [(false, 110.0, 354.0), (true, 100.0, 235.5)] {
            let one = |kind, top, height| fmp12::layouts::Part {
                kind,
                top,
                height,
                ..Default::default()
            };
            l.parts = vec![
                one(part::HEADER, 0.0, header),
                one(part::BODY, header, body),
            ];
            let setup = print::PageSetup {
                landscape,
                ..Default::default()
            };
            let pages = |paper: print::Paper| {
                let pages = print::paginate(&d.db, &l, &[0, 0, 0, 0], &[], &paper);
                (
                    paper.height - paper.margins[0] - paper.margins[2],
                    pages.len(),
                )
            };
            let preview = pages(super::paper(setup, &l));
            assert_eq!(preview, pages(super::pdf_paper(setup, &l)));
            assert_eq!(preview.1, 2, "two bodies of {body} on a page");
        }
    }

    /// Where FileMaker Pro 26.0.1 on a Mac ends its pages: 90 rows of 12
    /// points under a header of 30, on Letter, printed from files that
    /// store other margins than macOS's own, or none.
    #[test]
    fn pages_end_at_the_margins_of_the_file() {
        use fmp12::layouts::part;
        let app = crate::ui_tests::shop_app();
        let d = app.doc.as_ref().unwrap();
        let mut l = d.layouts[app.layout].clone();
        l.objects.clear();
        let one = |kind, top, height| fmp12::layouts::Part {
            kind,
            top,
            height,
            ..Default::default()
        };
        l.parts = vec![one(part::HEADER, 0.0, 30.0), one(part::BODY, 30.0, 12.0)];
        // The page's margins and the rows on the first one.
        let page = |setup: print::PageSetup| {
            let paper = super::pdf_paper(setup, &l);
            assert_eq!(super::paper(setup, &l).margins, paper.margins);
            let pages = print::paginate(&d.db, &l, &[0; 90], &[], &paper);
            let rows = pages[0].bands.iter().filter(|b| b.part == 1).count();
            (paper.margins, rows)
        };
        print::set_region(Some("US"));
        let usual = print::PageSetup::usual();
        let mac = cfg!(target_os = "macos");
        assert_eq!(usual.margins, mac.then_some([18.0, 18.0, 40.0, 18.0]));
        if mac {
            assert_eq!(page(usual), ([18.0, 18.0, 40.0, 18.0], 58));
        }
        let own = [50.0, 70.0, 90.0, 30.0];
        for (landscape, margins, rows) in [(false, own, 51), (true, [30.0, 110.0, 50.0, 50.0], 41)]
        {
            let comm = fmstore::scripts::PageComm::default();
            let comm = comm.with(612.0, 792.0, landscape).unwrap();
            let comm = comm.with_margins(own.map(|p| p as f32)).unwrap();
            let setup = print::PageSetup::stored(&comm, true);
            assert_eq!(setup.margins, mac.then_some(own));
            let setup = print::PageSetup {
                margins: Some(own),
                ..setup
            };
            assert_eq!(page(setup), (margins, rows));
            // The layout's fixed margins come first.
            let mut fixed = l.clone();
            fixed.options |= fmstore::labels::F1_FIXED_MARGINS;
            fixed.margins = [1.0, 2.0, 3.0, 4.0];
            let paper = super::pdf_paper(setup, &fixed);
            assert_eq!(paper.margins, [1.0, 4.0, 3.0, 2.0]);
            // A setup no Mac wrote has macOS's margins, and so has
            // another paper chosen in Print Setup.
            let other = print::PageSetup::stored(&comm, false);
            assert_eq!(other.margins, usual.margins);
            let a4 = mac.then_some([18.0, 18.0, 41.0, 18.0]);
            assert_eq!(setup.on(0).margins, a4);
        }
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
            super::draw(ui, d, &l, false, &[0], &[], 0);
        });
        let texts: Vec<String> = out
            .shapes
            .iter()
            .filter_map(|c| match &c.shape {
                egui::Shape::Text(t) => Some(t.galley.text().to_string()),
                _ => None,
            })
            .collect();
        // The disc's outline.
        let disc = |c: &&egui::epaint::ClippedShape| matches!(&c.shape, egui::Shape::Path(p) if p.points.len() > 8);
        let images = out.shapes.iter().filter(disc).count();
        out.textures_delta.clear();
        assert!(texts.iter().any(|t| t == "Label 901"), "{texts:?}");
        assert!(!texts.iter().any(|t| t == "Label 902"), "{texts:?}");
        assert_eq!(images, 2);
    }

    /// `n` people, one body of 100 points each: the name (red when it is
    /// « B1 »), a picture of the person's own, a concealed field; at the right
    /// a portal on the found people, two rows with the picture, a checkbox
    /// set of the city and the name again, with the same condition.
    fn people(n: usize) -> crate::App {
        use fmp12::layouts::{Bounds, Condition, LayoutObject, Part, kind, part};
        use fmp12::schema::DataType;
        use fmp12::theme;
        let bytes = fmp12::schema_edit::new_file("People").unwrap();
        let file = fmp12::File::from_bytes(bytes).unwrap();
        let mut ed = fmp12::schema_edit::Editor::open(&file).unwrap();
        let t = ed.table_id("People").unwrap();
        let to = ed.occurrence_id("People").unwrap();
        let mut add = |n: &str, ty| {
            let f = fmp12::schema_edit::FieldSpec::new(n, ty);
            ed.add_field(t, &f).unwrap()
        };
        let [name, city, secret] = ["Name", "City", "Secret"].map(|n| add(n, DataType::Text));
        let photo = add("Photo", DataType::Container);
        let cities = fmp12::valuelists::Source::Custom("Rome\rOslo".into());
        let cities = ed.add_value_list("Cities", &cities).unwrap();
        ed.new_layout(to, "Test").unwrap();
        let mut app = crate::App::default();
        app.open("People".into(), ed.finish().unwrap());
        app.layout = (app.doc.as_ref().unwrap().layouts.iter())
            .position(|l| l.name == "Test")
            .unwrap();
        let on = app.on(t);
        app.found.insert(on, (0..n).collect());
        app.current.insert(on, 0);
        let d = app.doc.as_mut().unwrap();
        for i in 0..n {
            let picture = image::RgbImage::from_fn(120, 90, |x, y| {
                image::Rgb([x as u8 * 2, y as u8 * 2, (i * 40) as u8])
            });
            let mut data = std::io::Cursor::new(Vec::new());
            let kind = image::ImageFormat::Png;
            picture.write_to(&mut data, kind).unwrap();
            let held = calc::value::Container {
                name: format!("p{i}.png"),
                data: data.into_inner(),
                ..Default::default()
            };
            let held = d.db.store_value(t, photo, &calc::Value::Container(held));
            let tb = d.db.tables.iter_mut().find(|x| x.id == t).unwrap();
            let r = tb.new_record();
            tb.records[r].values = [
                (name, format!("B{i}")),
                (city, "Oslo".into()),
                (secret, "hunter2".into()),
                (photo, held),
            ]
            .into();
        }
        let red = theme::Value::Color(theme::Rgba {
            r: 1.0,
            g: 0.0,
            b: 0.0,
            a: 1.0,
        });
        let fill = theme::prop::BACKGROUND_COLOR;
        let fill = theme::with_local_prop(&[], theme::SELF, theme::NORMAL, fill, Some(&red));
        let names = fmp12::calc::FileNames::load(&d.file).unwrap();
        let is_b1 = fmp12::calc::compile("Self = \"B1\"", to, &names).unwrap();
        let k = Condition {
            op: fmp12::layouts::op::FORMULA,
            calc: Some(is_b1.tokens),
            ..Default::default()
        };
        let red = Condition {
            format: k.with_style(&fill, 5),
            ..k
        };
        let o = |id, f: u32, [top, left, h, w]: [f64; 4], parent| LayoutObject {
            id,
            kind: kind::FIELD,
            field: Some((u64::from(to), f.into(), 1)),
            bounds: Bounds {
                top,
                left,
                bottom: top + h,
                right: left + w,
            },
            parent,
            ..Default::default()
        };
        let portal = LayoutObject {
            kind: kind::PORTAL,
            field: None,
            portal: Some((to.into(), 2, 1)),
            ..o(5, 0, [5.0, 230.0, 90.0, 300.0], None)
        };
        let mut objects = vec![
            o(1, name, [5.0, 5.0, 20.0, 100.0], None),
            o(2, photo, [5.0, 110.0, 80.0, 110.0], None),
            o(3, secret, [30.0, 5.0, 20.0, 100.0], None),
            portal,
            o(6, photo, [2.0, 2.0, 40.0, 60.0], Some(5)),
            o(7, city, [2.0, 70.0, 40.0, 80.0], Some(5)),
            o(8, name, [2.0, 160.0, 20.0, 80.0], Some(5)),
            o(9, secret, [24.0, 160.0, 20.0, 80.0], Some(5)),
        ];
        for i in [0, 6] {
            objects[i].conditions = vec![red.clone()];
        }
        for i in [2, 7] {
            objects[i].field_flags = fmp12::layouts::field_flags::CONCEALED;
        }
        (objects[5].display, objects[5].value_list) = (3, Some(cities));
        let l = &mut d.layouts[app.layout];
        l.objects = objects;
        l.width = 540.0;
        l.parts = vec![Part {
            kind: part::BODY,
            height: 100.0,
            ..Default::default()
        }];
        app
    }

    /// `n` people in Preview.
    fn preview(n: usize) -> egui_kittest::Harness<'static, crate::App> {
        let mut app = people(n);
        app.mode = Some(crate::Mode::Preview);
        let mut h = crate::ui_tests::harness_for(app);
        if std::env::var_os("BASECRAFT_SHOTS").is_some() {
            crate::fonts::install(&h.ctx);
        }
        h.run_steps(3);
        h
    }

    /// The shapes in sight.
    fn seen(h: &egui_kittest::Harness<'_, crate::App>) -> Vec<egui::Shape> {
        let shapes = h.output().shapes.iter().filter(|c| {
            let r = c.shape.visual_bounding_rect().intersect(c.clip_rect);
            r.is_positive()
        });
        shapes.map(|c| c.shape.clone()).collect()
    }

    fn texts(h: &egui_kittest::Harness<'_, crate::App>) -> Vec<String> {
        let text = |s| match s {
            egui::Shape::Text(t) => Some(t.galley.text().to_string()),
            _ => None,
        };
        seen(h).into_iter().filter_map(text).collect()
    }

    /// The pictures drawn `width` points wide.
    fn pictures(h: &egui_kittest::Harness<'_, crate::App>, width: f32) -> usize {
        let wide = |s: &&egui::Shape| match s {
            egui::Shape::Mesh(m) => {
                m.texture_id != egui::TextureId::default()
                    && (m.calc_bounds().width() - width).abs() < 0.5
            }
            _ => false,
        };
        seen(h).iter().filter(wide).count()
    }

    fn reds(h: &egui_kittest::Harness<'_, crate::App>) -> usize {
        let red =
            |s: &&egui::Shape| matches!(s, egui::Shape::Rect(r) if r.fill == egui::Color32::RED);
        seen(h).iter().filter(red).count()
    }

    /// A container field shows its picture, reduced to fit, not its name.
    #[test]
    fn container_picture() {
        let mut h = preview(2);
        crate::ui_tests::shot(&mut h, "prev_people");
        // 120 × 90 pixels in 110 × 80 points.
        assert_eq!(pictures(&h, 80.0 / 90.0 * 120.0), 2);
        let texts = texts(&h);
        assert!(!texts.iter().any(|t| t.contains(".png")), "{texts:?}");
    }

    /// A portal's rows have their pictures, checkbox sets and conditional
    /// fills.
    #[test]
    fn portal_row_objects() {
        let h = preview(2);
        // Two rows on each of the two records.
        assert_eq!(pictures(&h, 40.0 / 90.0 * 120.0), 4);
        let texts = texts(&h);
        let n = |s: &str| texts.iter().filter(|t| *t == s).count();
        assert_eq!((n("Rome"), n("Oslo")), (4, 4), "{texts:?}");
        assert_eq!(reds(&h), 3, "B1's own name, and its row twice");
    }

    /// Zoomed (a phone's, which scales the layout alone), the text is laid
    /// out at its size on the screen, not enlarged.
    #[test]
    fn text_sharp_when_zoomed() {
        let mut h = preview(2);
        h.set_size(egui::vec2(400.0, 900.0));
        let mut name = |zoom| {
            h.run_steps(1);
            h.state_mut().win.zoom = zoom;
            h.run_steps(3);
            let texts = seen(&h).into_iter().filter_map(|s| match s {
                egui::Shape::Text(t) if t.galley.text() == "B0" => Some((
                    t.galley.job.sections[0].format.font_id.size,
                    t.visual_bounding_rect().width(),
                )),
                _ => None,
            });
            texts.into_iter().next().unwrap()
        };
        let ((size, width), (twice, wide)) = (name(100), name(200));
        assert_eq!(twice, 2.0 * size);
        // (Each glyph is as wide as whole pixels.)
        assert!((wide - 2.0 * width).abs() < 3.0, "{width} {wide}");
    }

    #[test]
    fn concealed_in_body_and_rows() {
        let texts = texts(&preview(2));
        let n = |s: &str| texts.iter().filter(|t| *t == s).count();
        assert_eq!((n("\u{2022}".repeat(8).as_str()), n("hunter2")), (6, 0));
    }

    /// A hidden group's field, a hidden portal's rows and a hidden chart
    /// leave nothing, as if they were not on the layout.
    #[test]
    fn what_a_hidden_object_holds_does_not_show() {
        use fmp12::layouts::{Bounds, LayoutObject, kind};
        // The three hidden, shown, or taken off the layout.
        let page = |hidden: bool, kept: bool| {
            let mut app = people(2);
            let d = app.doc.as_mut().unwrap();
            let names = fmp12::calc::FileNames::load(&d.file).unwrap();
            let one = fmp12::calc::compile("1", 0, &names).unwrap().tokens;
            let objects = &mut d.layouts[app.layout].objects;
            let at = |left: f64| Bounds {
                top: 55.0,
                left,
                bottom: 95.0,
                right: left + 100.0,
            };
            let group = LayoutObject {
                id: 20,
                kind: fmstore::layouts::OBJ_GROUP,
                bounds: at(5.0),
                ..Default::default()
            };
            // The city, not a set of boxes.
            let mut inner = objects[0].clone();
            inner.field = objects[5].field;
            (inner.id, inner.parent) = (21, Some(20));
            let theme = fmstore::charts::ChartTheme::basecraft_default();
            let settings = fmstore::charts::Settings::default_block(&theme);
            let frame = fmstore::layouts::Bounds {
                left: 120.0,
                top: 55.0,
                right: 220.0,
                bottom: 95.0,
            };
            let chart = fmstore::charts::Chart::new(frame, settings).unwrap();
            let chart = LayoutObject {
                id: 22,
                bounds: at(120.0),
                chart: Some(Box::new(chart)),
                ..Default::default()
            };
            objects.extend([group, inner, chart]);
            if hidden {
                for o in objects.iter_mut() {
                    if o.kind == kind::PORTAL || [20, 22].contains(&o.id) {
                        o.hide = Some(one.clone());
                    }
                }
            }
            if !kept {
                objects.retain(|o| o.id < 5);
            }
            app.mode = Some(crate::Mode::Preview);
            let mut h = crate::ui_tests::harness_for(app);
            h.run_steps(3);
            h
        };
        let [shown, hidden, gone] =
            [(false, true), (true, true), (true, false)].map(|(hidden, kept)| page(hidden, kept));
        let shown_texts = texts(&shown);
        let cities = shown_texts.iter().filter(|t| *t == "Oslo").count();
        assert_eq!(cities, 2 + 4, "{shown_texts:?}");
        assert!(seen(&shown).len() > seen(&gone).len());
        assert_eq!(texts(&hidden), texts(&gone));
        assert_eq!(seen(&hidden).len(), seen(&gone).len());
    }

    /// A part's borders show in Form view, and around each body in List view,
    /// as they print.
    #[test]
    fn part_borders_in_browse() {
        use fmp12::theme::{self, prop};
        let mut app = people(2);
        let width = theme::Value::Length(theme::Length {
            value: 3.0,
            unit: theme::Unit::Pt,
        });
        let blue = theme::Value::Color(theme::Rgba {
            r: 0.0,
            g: 0.0,
            b: 1.0,
            a: 1.0,
        });
        let mut style = Vec::new();
        for (p, v) in [
            (prop::BORDER_WIDTH, &width),
            (prop::BORDER_COLOR, &blue),
            (prop::BORDER_STYLE, &theme::Value::Enum(5)),
        ] {
            style = theme::with_local_prop(&style, theme::SELF, theme::NORMAL, p, Some(v));
        }
        app.doc.as_mut().unwrap().layouts[app.layout].parts[0].style_raw = style;
        let mut h = crate::ui_tests::harness_for(app);
        // Its top border only.
        let lines = |h: &egui_kittest::Harness<'_, crate::App>| {
            let blue = format!("{:?}", egui::Color32::BLUE);
            let shapes = &h.output().shapes;
            let n = shapes.iter().map(|c| format!("{:?}", c.shape));
            n.filter(|s| s.contains(&blue)).count()
        };
        h.run_steps(3);
        assert_eq!(lines(&h), 1, "form");
        h.state_mut().view = crate::View::List;
        h.run_steps(3);
        assert_eq!(lines(&h), 2, "list");
    }

    /// The pages kept are drawn again after an edit, a new order, a found
    /// set emptied.
    #[test]
    fn no_page_left_behind() {
        let mut h = preview(2);
        let names = |h: &egui_kittest::Harness<'_, crate::App>| -> Vec<String> {
            let mut all = texts(h);
            all.retain(|t| ["B0", "B1", "Zed"].contains(&t.as_str()));
            all.dedup();
            all
        };
        assert_eq!(names(&h).first().map(String::as_str), Some("B0"));
        let a = h.state_mut();
        let t = a.table().unwrap();
        let on = a.on(t);
        let d = a.doc.as_mut().unwrap();
        let name = d.db.table(t).unwrap().field_by_name("Name").unwrap().id;
        d.db.set_values(t, 0, &[(name, "Zed".into())]);
        h.run_steps(3);
        assert_eq!(names(&h).first().map(String::as_str), Some("Zed"));
        h.state_mut().found.insert(on, vec![1, 0]);
        h.run_steps(3);
        assert_eq!(names(&h).first().map(String::as_str), Some("B1"));
        h.state_mut().found.insert(on, vec![]);
        h.run_steps(3);
        assert_eq!(pictures(&h, 80.0 / 90.0 * 120.0), 0, "{:?}", texts(&h));
    }

    /// Entering Preview and turning a page, on 2 000 people:
    /// `cargo test -p basecraft --release preview_timings -- --ignored --nocapture`
    #[test]
    #[ignore = "timing; run with --release --ignored --nocapture"]
    #[allow(clippy::print_stdout)]
    fn preview_timings() {
        let mut h = crate::ui_tests::harness_for(people(2000));
        h.run_steps(3);
        let mut time = |what: &str, n: u32, act: &dyn Fn(&mut crate::App)| {
            let t = std::time::Instant::now();
            for _ in 0..n {
                act(h.state_mut());
                h.run_steps(1);
            }
            let ms = t.elapsed().as_secs_f64() * 1000.0 / f64::from(n);
            println!("{what}: {ms:.2} ms");
        };
        time("enter Preview", 1, &|a| a.mode = Some(crate::Mode::Preview));
        time("a still frame", 20, &|_| {});
        time("turn a page", 20, &|a| a.page += 1);
    }
}
