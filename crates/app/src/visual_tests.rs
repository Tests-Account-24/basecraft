//! Visual verification snapshots (`docs/VISUAL.md`): each window of
//! `docs/visual/windows.tsv` opened in its reference state on the `vis`
//! fixture, rendered to `crates/app/tests/visual/bc/VIS-xx.png` (ours,
//! committed) with its labelled widgets' rectangles in
//! `target/visual/bc/VIS-xx.json` for `tools/visual/compare.py`.
//!
//! Needs a wgpu adapter, so ignored by default:
//! `cargo test -p basecraft --bin basecraft visual -- --ignored`
//! (`BASECRAFT_VIS=VIS-03` for one window).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::fmt::Write as _;
use std::path::{Path, PathBuf};

use egui_kittest::Harness;
use egui_kittest::kittest::{NodeT, Queryable};
use fmp12::schema::{DataType, SummaryOp};
use fmp12::schema_edit::{FieldSpec, RelationshipSpec};
use fmp12::scripts::{Script, Step, id};

use super::*;

/// The analyst's `vis.fmp12`, built through the engine: Clients (Nom, Id,
/// NomMaj = Upper ( Nom )), Factures (ClientId, Montant, Total = Total of
/// Montant), Clients::Id = Factures::ClientId, value list « Liste », a
/// Clients layout with the three fields and a Factures portal, script « S »
/// (3 steps), 2 client records with an invoice each.
pub(crate) fn vis_file() -> Vec<u8> {
    let mut file =
        fmp12::File::from_bytes(fmp12::schema_edit::new_file("Clients").unwrap()).unwrap();
    let mut db = Database::load(&file).unwrap();
    let clients = db.tables[0].id;
    let nom = db
        .add_field(&mut file, clients, &FieldSpec::new("Nom", DataType::Text))
        .unwrap();
    let cid = db
        .add_field(&mut file, clients, &FieldSpec::new("Id", DataType::Number))
        .unwrap();
    let maj = FieldSpec::calculated("NomMaj", DataType::Text, "Upper ( Nom )");
    let nom_maj = db.add_field(&mut file, clients, &maj).unwrap();
    let factures = db.add_table(&mut file, "Factures").unwrap();
    let fk = FieldSpec::new("ClientId", DataType::Number);
    let fk = db.add_field(&mut file, factures, &fk).unwrap();
    let montant = FieldSpec::new("Montant", DataType::Number);
    let montant = db.add_field(&mut file, factures, &montant).unwrap();
    let total = FieldSpec::summary("Total", SummaryOp::Total, montant);
    db.add_field(&mut file, factures, &total).unwrap();
    let (cto, fto) = db
        .edit_schema(&mut file, |ed| {
            let c = ed.occurrence_id("Clients").unwrap();
            let f = ed.occurrence_id("Factures").unwrap();
            ed.add_relationship(&RelationshipSpec::equal(c, cid, f, fk))?;
            Ok((c, f))
        })
        .unwrap();
    let liste = fmp12::valuelists::Source::Custom("Un\rDeux\rTrois".into());
    db.add_value_list(&mut file, "Liste", &liste).unwrap();
    for (i, n) in ["Dupont", "Martin"].into_iter().enumerate() {
        let r = db.new_record(clients).unwrap();
        db.set_values(clients, r, &[(nom, n.into()), (cid, (i + 1).to_string())]);
        let r = db.new_record(factures).unwrap();
        let amount = (100 * (i + 1)).to_string();
        db.set_values(factures, r, &[(fk, (i + 1).to_string()), (montant, amount)]);
    }
    let mut d = Doc {
        name: "vis".into(),
        layouts: db.layouts.clone(),
        db,
        file,
        path: None,
        triggers: Default::default(),
        related_cache: Default::default(),
    };
    let mut ds = design::Designer::new(&d, 0);
    let top = ds
        .layout
        .parts
        .iter()
        .find(|p| p.kind == fmp12::layouts::part::BODY)
        .map_or(0.0, |p| p.top);
    let b = |t: f64, l: f64, h: f64, w: f64| fmp12::layouts::Bounds {
        top: top + t,
        left: l,
        bottom: top + t + h,
        right: l + w,
    };
    for (i, f) in [nom, cid, nom_maj].into_iter().enumerate() {
        ds.insert_field(
            &d,
            b(20.0 + 34.0 * i as f64, 130.0, 24.0, 240.0),
            cto,
            f,
            true,
        );
    }
    ds.insert_portal(&d, b(130.0, 20.0, 96.0, 350.0), fto, 3, &[fk, montant]);
    ds.apply(&mut d);
    let steps = vec![
        Step::new(id::SHOW_ALL),
        Step::new(id::NEW_RECORD),
        Step::new(id::COMMIT),
    ];
    let s = Script {
        id: 1,
        name: "S".into(),
        options: 8,
        steps,
    };
    saved_bytes(&d, Some(&[s])).unwrap()
}

/// Where a window is in the render: the whole frame, or an egui area.
#[derive(Clone, Copy)]
enum Crop {
    Frame,
    Area(fn() -> egui::Id),
}

/// One row of `docs/visual/windows.tsv` with a snapshot.
struct Vis {
    id: &'static str,
    crop: Crop,
    open: fn(&mut Harness<'static, App>),
}

fn modal(key: &'static str) -> egui::Id {
    egui::Id::NULL.with(key)
}

const WINDOWS: &[Vis] = &[
    Vis {
        id: "VIS-01",
        crop: Crop::Frame,
        open: |_| {},
    },
    Vis {
        id: "VIS-02",
        crop: Crop::Frame,
        open: |h| {
            h.state_mut().enter_layout();
            h.run_steps(2);
            let ds = h.state_mut().designer.as_mut().unwrap();
            let f = ds
                .layout
                .objects
                .iter()
                .filter(|o| o.kind == fmp12::layouts::kind::FIELD)
                .min_by(|a, b| {
                    ds.layout
                        .absolute(a)
                        .top
                        .total_cmp(&ds.layout.absolute(b).top)
                })
                .map(|o| o.id);
            ds.select(f);
            ds.show_inspector = true;
        },
    },
    Vis {
        id: "VIS-03",
        crop: Crop::Area(|| modal("manage_database")),
        open: |h| h.state_mut().open_manage_database(),
    },
    Vis {
        id: "VIS-04",
        crop: Crop::Area(|| modal("md_options")),
        open: |h| {
            h.state_mut().open_manage_database();
            h.run_steps(4);
            h.get_all_by_label("Nom").last().unwrap().click();
            h.run_steps(4);
            // Opens on its first tab, Entrée auto.
            h.get_by_label("Options…").click();
        },
    },
    Vis {
        id: "VIS-05",
        crop: Crop::Area(value_lists_ui::dialog_id),
        open: |h| {
            let ctx = h.ctx.clone();
            h.state_mut().open_value_lists(&ctx);
        },
    },
    Vis {
        id: "VIS-06",
        crop: Crop::Area(manage_layouts::state_id),
        open: |h| {
            let ctx = h.ctx.clone();
            h.state_mut().open_manage_layouts(&ctx);
        },
    },
    Vis {
        id: "VIS-07",
        crop: Crop::Area(|| egui::Id::NULL.with(workspace::KEY)),
        open: |h| {
            h.state_mut().open_workspace();
            h.run_steps(4);
            h.get_all_by_label("S").last().unwrap().click();
        },
    },
    Vis {
        id: "VIS-08",
        crop: Crop::Area(|| modal("sort_records")),
        open: |h| h.state_mut().open_sort(false),
    },
    Vis {
        id: "VIS-09",
        crop: Crop::Frame,
        open: |h| h.state_mut().enter_find(),
    },
    Vis {
        id: "VIS-10",
        crop: Crop::Area(|| modal("preferences")),
        open: |h| h.state_mut().prefs = Some(prefs::Prefs::default()),
    },
];

/// The analyst's folder: `$BASECRAFT_ANALYSE`, else `basecraft-cleanroom/
/// analyse` beside one of this checkout's parent folders.
fn analyse_dir() -> Option<PathBuf> {
    if let Some(p) = std::env::var_os("BASECRAFT_ANALYSE") {
        return Some(p.into());
    }
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .ancestors()
        .map(|a| a.join("basecraft-cleanroom").join("analyse"))
        .find(|p| p.is_dir())
}

/// From a measurement sheet: the window's size in pixels and the display
/// scale (`Window: 800 x 600`, `Scale: 1.25` or `150 %`; French too).
fn sheet_size(text: &str) -> (Option<[f32; 2]>, Option<f32>) {
    let nums = |l: &str| -> Vec<f32> {
        l.split(|c: char| !(c.is_ascii_digit() || c == '.' || c == ','))
            .filter_map(|n| n.replace(',', ".").trim_matches('.').parse().ok())
            .collect()
    };
    let (mut size, mut scale) = (None, None);
    for line in text.lines() {
        let low = line.to_lowercase();
        let Some((key, value)) = low
            .trim_start_matches(['|', '-', '*', ' '])
            .split_once([':', '|'])
        else {
            continue;
        };
        if size.is_none()
            && ["window", "fenêtre", "taille"]
                .iter()
                .any(|k| key.contains(k))
            && let [w, h, ..] = nums(value)[..]
        {
            size = Some([w, h]);
        }
        if scale.is_none()
            && ["scale", "échelle", "facteur", "pixels_per_point"]
                .iter()
                .any(|k| key.contains(k))
            && let Some(&s) = nums(value).first()
        {
            scale = Some(if s > 4.0 { s / 100.0 } else { s });
        }
    }
    (size, scale)
}

fn json_str(s: &str) -> String {
    let mut o = String::from("\"");
    for c in s.chars() {
        match c {
            '"' => o.push_str("\\\""),
            '\\' => o.push_str("\\\\"),
            c if (c as u32) < 0x20 => write!(o, "\\u{:04x}", c as u32).unwrap(),
            c => o.push(c),
        }
    }
    o.push('"');
    o
}

/// The labelled widgets inside `crop` (physical pixels), relative to it.
fn widgets_json(h: &Harness<'_, App>, vis: &str, ppp: f32, crop: [u32; 4]) -> String {
    let ([x0, y0, w, hgt], body) = (crop, egui::TextStyle::Body.resolve(&h.ctx.global_style()));
    let mut out = String::new();
    // ponytail: one font for the whole window (egui's body style); per
    // widget fonts need egui to report them in the accesskit tree.
    write!(
        out,
        "{{\"id\":{},\"ppp\":{ppp},\"size\":[{w},{hgt}],\"font\":{{\"family\":{},\"size_px\":{}}},\"widgets\":[",
        json_str(vis),
        json_str(fonts::ui_font_name()),
        body.size * ppp
    )
    .unwrap();
    let mut first = true;
    let (fx, fy, fw, fh) = (f64::from(x0), f64::from(y0), f64::from(w), f64::from(hgt));
    // The window's own node when there is one (not the widgets it covers).
    let root = h.root();
    let win = root.children_recursive().find(|n| {
        n.accesskit_node().bounding_box().is_some_and(|r| {
            (r.x0 - fx).abs() <= 1.0
                && (r.y0 - fy).abs() <= 1.0
                && (r.width() - fw).abs() <= 1.0
                && (r.height() - fh).abs() <= 1.0
        })
    });
    for n in win.unwrap_or(root).children_recursive() {
        let a = n.accesskit_node();
        let label = a.label().unwrap_or_default();
        let value = a.value().unwrap_or_default();
        // A label's text run repeats it.
        let skip =
            (label.is_empty() && value.is_empty()) || a.role() == egui::accesskit::Role::TextRun;
        let (Some(r), false) = (a.bounding_box(), skip) else {
            continue;
        };
        let (x, y) = (r.x0 - fx, r.y0 - fy);
        if x < -1.0 || y < -1.0 || x + r.width() > fw + 1.0 || y + r.height() > fh + 1.0 {
            continue;
        }
        if !first {
            out.push(',');
        }
        first = false;
        write!(
            out,
            "\n{{\"role\":{},\"label\":{},\"value\":{},\"rect\":[{:.0},{:.0},{:.0},{:.0}]}}",
            json_str(&format!("{:?}", a.role())),
            json_str(&label),
            json_str(&value),
            x,
            y,
            r.width(),
            r.height()
        )
        .unwrap();
    }
    out.push_str("\n]}\n");
    out
}

/// Renders every window of [`WINDOWS`] (or `$BASECRAFT_VIS`'s).
#[test]
#[ignore = "needs a GPU; cargo test -p basecraft --bin basecraft visual -- --ignored"]
fn visual_snapshots() {
    let manifest = Path::new(env!("CARGO_MANIFEST_DIR"));
    let png_dir = manifest.join("tests").join("visual").join("bc");
    let json_dir = manifest.join("../../target/visual/bc");
    std::fs::create_dir_all(&png_dir).unwrap();
    std::fs::create_dir_all(&json_dir).unwrap();
    let only = std::env::var("BASECRAFT_VIS").ok();
    let sheets = analyse_dir().map(|a| a.join("spec").join("visual"));
    // After the preferences' own language (read on first use).
    let _ = prefs::get();
    i18n::set_french(Some(true));
    let bytes = vis_file();
    for vis in WINDOWS {
        if only.as_deref().is_some_and(|o| o != vis.id) {
            continue;
        }
        let sheet = sheets
            .as_ref()
            .and_then(|d| std::fs::read_to_string(d.join(format!("{}.md", vis.id))).ok())
            .unwrap_or_default();
        let (size, scale) = sheet_size(&sheet);
        let ppp = scale.unwrap_or(1.0);
        // The sheet's size is the main window's for whole-frame windows;
        // dialogs keep egui's own size inside the default frame.
        let logical = match (vis.crop, size) {
            (Crop::Frame, Some([w, h])) => [w / ppp, h / ppp],
            _ => [1060.0, 900.0],
        };
        let mut app = App::default();
        app.open("vis".into(), bytes.clone());
        let mut h = Harness::builder()
            .with_size(logical)
            .with_pixels_per_point(ppp)
            .with_step_dt(0.25)
            .with_accessibility_check(false)
            .with_context_setup(|ctx| {
                fonts::install_ui_font(ctx);
                ctx.add_font_provider(std::sync::Arc::new(
                    egui_system_font_provider::SystemFontProvider::new(),
                ));
            })
            .build_eframe(move |cc| {
                cc.egui_ctx.set_visuals(egui::Visuals::light());
                app
            });
        h.run_steps(3);
        (vis.open)(&mut h);
        // No mouse pointer in the picture.
        h.event(egui::Event::PointerGone);
        h.run_steps(6);
        let img = h.render().expect("render");
        let (iw, ih) = img.dimensions();
        let [x, y, w, hh] = match vis.crop {
            Crop::Frame => [0, 0, iw, ih],
            Crop::Area(id) => {
                let r = h
                    .ctx
                    .memory(|m| m.area_rect(id()))
                    .unwrap_or_else(|| panic!("{}: window not open", vis.id));
                let x = ((r.min.x * ppp).round().max(0.0) as u32).min(iw - 1);
                let y = ((r.min.y * ppp).round().max(0.0) as u32).min(ih - 1);
                let w = ((r.width() * ppp).round() as u32).min(iw - x);
                let hh = ((r.height() * ppp).round() as u32).min(ih - y);
                [x, y, w, hh]
            }
        };
        image::imageops::crop_imm(&img, x, y, w, hh)
            .to_image()
            .save(png_dir.join(format!("{}.png", vis.id)))
            .unwrap();
        std::fs::write(
            json_dir.join(format!("{}.json", vis.id)),
            widgets_json(&h, vis.id, ppp, [x, y, w, hh]),
        )
        .unwrap();
    }
}

#[test]
fn sheet_sizes() {
    let s = "# VIS-03\n- Fenêtre : 812 × 590 px\n- Échelle : 125 %\n";
    assert_eq!(sheet_size(s), (Some([812.0, 590.0]), Some(1.25)));
    let s = "| Window | 800x600 |\nScale: 1.5\n";
    assert_eq!(sheet_size(s), (Some([800.0, 600.0]), Some(1.5)));
    assert_eq!(sheet_size(""), (None, None));
}

/// The fixture opens on Clients with its 2 records, the layout has the
/// three fields and the portal, and script S has 3 steps.
#[test]
fn vis_fixture() {
    let mut app = App::default();
    app.open("vis".into(), vis_file());
    let d = app.doc.as_ref().unwrap();
    assert_eq!(d.layouts[0].name, "Clients");
    assert_eq!(d.db.tables[0].records.len(), 2);
    let kinds: Vec<u64> = d.layouts[0].objects.iter().map(|o| o.kind).collect();
    assert!(kinds.contains(&fmp12::layouts::kind::PORTAL));
    let scripts = fmp12::scripts::scripts(&d.file).unwrap();
    let s = scripts.iter().find(|s| s.name == "S").unwrap();
    assert_eq!(s.steps.len(), 3);
}

/// Every snapshot is a row of the window inventory.
#[test]
fn windows_listed() {
    let tsv = include_str!("../../../docs/visual/windows.tsv");
    for v in WINDOWS {
        assert!(tsv.contains(&format!("\n{}\t", v.id)), "{}", v.id);
    }
}
