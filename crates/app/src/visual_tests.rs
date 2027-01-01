//! Visual verification snapshots (`docs/VISUAL.md`): each window of
//! `docs/visual/windows.tsv` opened in its reference state on the `vis`
//! fixture, rendered to `crates/app/tests/visual/bc/VIS-xx.png` (ours,
//! committed) with its labelled widgets' rectangles in
//! `target/visual/bc/VIS-xx.json` for `tools/visual/compare.py`.
//!
//! Needs a wgpu adapter, so ignored by default:
//! `cargo test -p basecraft --bin basecraft visual -- --ignored`
//! (`BASECRAFT_VIS=VIS-03` for one window, `VIS-03,VIS-04` for several).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::fmt::Write as _;
use std::path::{Path, PathBuf};

use egui_kittest::Harness;
use egui_kittest::kittest::{NodeT, Queryable};
use fmp12::schema::{DataType, SummaryOp};
use fmp12::schema_edit::{FieldSpec, RelationshipSpec};
use fmp12::scripts::{Script, Step, id};
use fmp12::theme::{self, INNER_BORDER, Length, NORMAL, Rgba, SELF, Unit, Value, prop};

use super::*;

/// The analyst's `vis.fmp12` (VIS-00 §2): Clients (Nom, Id, NomMaj =
/// Upper ( Nom )), Factures (ClientId, Montant, Total = Total of Montant),
/// Clients::Id = Factures::ClientId, value list « Liste » (Un, Deux,
/// Trois), the Clients layout (top navigation 110 pt and body, 1024 pt
/// wide) with the three fields, their labels and a 3-row Factures portal
/// at the sheet's coordinates, script « S » (3 steps), clients Dupont and
/// Martin and invoices 120 and 80 of client 1.
pub(crate) fn vis_file() -> Vec<u8> {
    vis_file_with(("Liste", "Un\rDeux\rTrois"))
}

/// [`vis_file`] with value list `list` (name, custom values) in place of
/// « Liste » (VIS-104m: the analyst's « vl », b, c, a).
fn vis_file_with(list: (&str, &str)) -> Vec<u8> {
    use fmp12::layouts::{Bounds, kind, part};
    let mut file =
        fmp12::File::from_bytes(fmp12::schema_edit::new_file("Clients").unwrap()).unwrap();
    let mut db = Database::load(&file).unwrap();
    let clients = db.tables[0].id;
    let nom = db
        .add_field(&mut file, clients, &FieldSpec::new("Nom", DataType::Text))
        .unwrap();
    // Id: an auto-enter serial (VIS-04: next value 3 after the 2 records).
    let mut id_spec = FieldSpec::new("Id", DataType::Number);
    id_spec.auto_enter.serial = Some("1".into());
    let cid = db.add_field(&mut file, clients, &id_spec).unwrap();
    let mut maj = FieldSpec::calculated("NomMaj", DataType::Text, "Upper ( Nom )");
    // Made in FileMaker's dialog: « Pas de calcul si… » checked (VIS-13).
    if let fmp12::schema_edit::FieldType::Calculated { skip_empty, .. } = &mut maj.field_type {
        *skip_empty = true;
    }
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
    // VIS-23: Factures' box where the analyst's file has it (3 px right
    // and 2 px lower than BaseCraft places a new occurrence).
    let fo = db.occurrences.iter().find(|o| o.id == fto).unwrap();
    let (frame, state) = ([fo.left + 3.0, fo.top + 2.0, fo.width, fo.height], fo.state);
    db.edit_schema(&mut file, |ed| ed.set_occurrence_box(fto, frame, state))
        .unwrap();
    let liste = fmp12::valuelists::Source::Custom(list.1.into());
    db.add_value_list(&mut file, list.0, &liste).unwrap();
    for (i, n) in ["Dupont", "Martin"].into_iter().enumerate() {
        let r = db.new_record(clients).unwrap();
        db.set_values(clients, r, &[(nom, n.into()), (cid, (i + 1).to_string())]);
    }
    for amount in ["120", "80"] {
        let r = db.new_record(factures).unwrap();
        db.set_values(factures, r, &[(fk, "1".into()), (montant, amount.into())]);
    }
    let mut d = Doc {
        name: "vis".into(),
        layouts: db.layouts.clone(),
        db,
        file,
        path: None,
        triggers: Default::default(),
        related_cache: Default::default(),
        page_setup: Default::default(),
    };
    let mut ds = design::Designer::new(&d, 0);
    ds.layout.width = 1024.0;
    // VIS-25: « Afficher indicateur enreg. actif dans la vue Liste » on.
    ds.layout.options &= !fmp12::layouts::setup::NO_RECORD_INDICATOR;
    ds.add_part(part::TOP_NAVIGATION, None);
    for p in &mut ds.layout.parts {
        (p.top, p.height) = match p.kind {
            part::TOP_NAVIGATION => (0.0, 110.0),
            // The body runs past the window: VIS-02 sees it cut at 530 pt,
            // VIS-32 shows one 547 pt list row.
            _ => (110.0, 600.0),
        };
    }
    // Left, top, right, bottom in layout points (VIS-00 §2.4).
    let b = |l: f64, t: f64, r: f64, bt: f64| Bounds {
        top: t,
        left: l,
        bottom: bt,
        right: r,
    };
    let fields = [
        (
            nom,
            b(89.0, 120.0, 127.0, 142.0),
            b(138.0, 114.0, 391.0, 146.0),
        ),
        (
            cid,
            b(110.0, 156.0, 127.0, 178.0),
            b(138.0, 150.0, 239.0, 182.0),
        ),
        (
            nom_maj,
            b(64.0, 192.0, 127.0, 214.0),
            b(138.0, 186.0, 391.0, 218.0),
        ),
    ];
    for (f, label, field) in fields {
        ds.insert_field(&d, field.clone(), cto, f, true);
        for o in &mut ds.layout.objects {
            if o.kind == kind::TEXT && o.bounds.top == field.top {
                o.bounds = label.clone();
            }
        }
    }
    ds.insert_portal(&d, b(138.0, 240.0, 520.0, 348.0), fto, 3, &[fk, montant]);
    // The row fields, relative to the portal; the portal's options as
    // VIS-15 shows them: no deletion, scroll bar on, not reset.
    for o in &mut ds.layout.objects {
        if o.kind == fmp12::layouts::kind::PORTAL {
            use fmp12::layouts::portal_flags as pf;
            o.portal_flags = pf::SCROLL_BAR | pf::NO_RESET;
        }
        match o.field.map(|f| f.1 as u32) {
            Some(f) if o.parent.is_some() && f == fk => o.bounds = b(1.0, 1.0, 161.0, 33.0),
            Some(f) if o.parent.is_some() && f == montant => {
                o.bounds = b(165.0, 1.0, 361.0, 33.0);
            }
            _ => {}
        }
    }
    // The theme's look as measured (VIS-01 §5), as local styles: BaseCraft
    // has its own theme, not Claris's.
    let field_look = [
        (prop::BACKGROUND_COLOR, rgb(0xF9F9F9)),
        (prop::FONT_SIZE, pt(16.0)),
        (prop::COLOR, rgb(0x282828)),
        // The catalog's first font, HelveticaNeue.
        (prop::FONT_FAMILY, Value::Enum(0)),
    ]
    .into_iter()
    .chain((0..4).flat_map(|i| {
        let r = Length {
            value: 4.0,
            unit: Unit::Pt,
        };
        [
            (prop::BORDER_COLOR + i, rgb(0xE6E6E6)),
            (prop::BORDER_STYLE + i, Value::Enum(5)),
            (prop::BORDER_WIDTH + i, pt(1.0)),
            (prop::BORDER_RADIUS + i, Value::Pair(r, r)),
        ]
    }))
    .collect::<Vec<_>>();
    let label_look = [
        (prop::FONT_SIZE, pt(16.0)),
        (prop::COLOR, rgb(0x282828)),
        (prop::TEXT_ALIGN, Value::Enum(3)),
        (prop::FONT_FAMILY, Value::Enum(0)),
    ];
    let portal_look = (0..4)
        .flat_map(|i| {
            [
                (prop::BORDER_COLOR + i, rgb(0xE6E6E6)),
                (prop::BORDER_STYLE + i, Value::Enum(5)),
                (prop::BORDER_WIDTH + i, pt(1.0)),
            ]
        })
        .collect::<Vec<_>>();
    for o in &mut ds.layout.objects {
        let props: &[(u32, Value)] = match o.kind {
            kind::FIELD => &field_look,
            kind::TEXT => &label_look,
            kind::PORTAL => &portal_look,
            _ => &[],
        };
        o.style_raw = styled(&o.style_raw, props);
        // The labels' and fields' padding (on `.inner_border`).
        let padding = match o.kind {
            kind::TEXT => Some([0.0, 1.0, 0.0, 1.0]),
            kind::FIELD => Some([3.0, 6.0, 2.0, 8.0]),
            _ => None,
        };
        if let Some(padding) = padding {
            for (i, v) in padding.into_iter().enumerate() {
                let id = prop::PADDING + i as u32;
                o.style_raw =
                    theme::with_local_prop(&o.style_raw, INNER_BORDER, NORMAL, id, Some(&pt(v)));
            }
        }
    }
    for p in &mut ds.layout.parts {
        if p.kind == part::TOP_NAVIGATION {
            p.style_raw = styled(&p.style_raw, &[(prop::BACKGROUND_COLOR, rgb(0xA7D2E8))]);
        }
    }
    ds.apply(&mut d);
    // Show All Records; Go to Record [First]; Commit Records [No dialog].
    let mut first = Step::new(id::GO_TO_RECORD);
    first.arg = 1;
    let mut commit = Step::new(id::COMMIT);
    commit.options |= fmp12::scripts::opt::NO_DIALOG;
    let steps = vec![Step::new(id::SHOW_ALL), first, commit];
    let s = Script {
        id: 1,
        name: "S".into(),
        options: 0,
        steps,
    };
    vis_theme(saved_bytes(&d, Some(&[s])).unwrap())
}

/// The layout's theme as FileMaker names it in `vis.fmp12` (VIS-27):
/// « Bleu sommet », with its named styles for an edit box (names only,
/// no rules: BaseCraft's theme keeps its own look).
fn vis_theme(mut bytes: Vec<u8>) -> Vec<u8> {
    use fmp12::pb::{Field, MsgBuf};
    let file = fmp12::File::from_bytes(bytes.clone()).unwrap();
    let l = &fmp12::layouts::layouts(&file).unwrap()[0];
    let ty = l
        .objects
        .iter()
        .find(|o| o.kind == fmp12::layouts::kind::FIELD)
        .map(|o| theme::ObjectStyle::parse(&o.style_raw).object_type)
        .unwrap();
    let cat = fmstore::themes::read_theme_catalogue(&bytes).unwrap();
    let mut t = cat[&l.theme].clone();
    t.name = "Bleu sommet".into();
    let mut m = MsgBuf::parse(&t.style).unwrap_or_default();
    for name in [
        "Aligné à droite",
        "Bas moyen droit",
        "Bas moyen gauche",
        "Centré",
        "Ligne supérieure uniquement",
        "Moyen élevé",
        "Petit haut gauche",
        "Rubrique Épurer",
        "Transparent",
        "Transparent avec bordure",
        "Transparent centré",
        "Transparent droit",
    ] {
        let named = MsgBuf(vec![
            (1, Field::Bytes(name.as_bytes().to_vec())),
            (2, Field::Bytes(Vec::new())),
            (3, Field::Varint(u64::from(ty))),
        ]);
        m.0.push((2, Field::Bytes(named.encode())));
    }
    t.style = m.encode();
    fmstore::themes::write_theme(
        &mut bytes,
        &t,
        fmp12::save::AUTHOR,
        fmstore::update::Layout::default(),
    )
    .unwrap();
    bytes
}

fn rgb(hex: u32) -> Value {
    let c = |s: u32| ((hex >> s) & 0xFF) as f32 / 255.0;
    Value::Color(Rgba {
        r: c(16),
        g: c(8),
        b: c(0),
        a: 1.0,
    })
}

fn pt(value: f64) -> Value {
    Value::Length(Length {
        value,
        unit: Unit::Pt,
    })
}

/// `style` with local `.self` properties set.
fn styled(style: &[u8], props: &[(u32, Value)]) -> Vec<u8> {
    props.iter().fold(style.to_vec(), |s, (id, v)| {
        theme::with_local_prop(&s, SELF, NORMAL, *id, Some(v))
    })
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
        open: |h| inspector(h, design::Tab::Position),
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
            h.get_all_by_label("Id").last().unwrap().click();
            h.run_steps(4);
            // Opens on its first tab, Entrée automatique.
            h.get_by_label("Options...").click();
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
        // VIS-10: the interface language chosen, French.
        open: |h| {
            h.state_mut().prefs = Some(prefs::Prefs {
                french: Some(true),
                // (Else the box shows this computer's account.)
                user: "user".into(),
                ..Default::default()
            })
        },
    },
    Vis {
        id: "VIS-11",
        crop: Crop::Area(|| modal("md_options")),
        open: |h| field_options(h, "Id", Some("Validation")),
    },
    Vis {
        id: "VIS-12",
        crop: Crop::Area(|| modal("md_options")),
        open: |h| field_options(h, "Id", Some("Autres options")),
    },
    Vis {
        id: "VIS-13",
        crop: Crop::Area(|| modal("md_options")),
        open: |h| field_options(h, "NomMaj", None),
    },
    Vis {
        id: "VIS-14",
        crop: Crop::Area(|| modal("edit_value_list")),
        open: |h| {
            let ctx = h.ctx.clone();
            h.state_mut().open_value_lists(&ctx);
            h.run_steps(4);
            h.get_all_by_label("Liste").last().unwrap().click();
            h.run_steps(2);
            h.get_by_label("Modifier...").click();
        },
    },
    Vis {
        id: "VIS-15",
        crop: Crop::Area(|| modal("portal_edit")),
        open: |h| {
            h.state_mut().enter_layout();
            h.run_steps(2);
            let app = h.state_mut();
            let (ds, d) = (app.designer.as_mut().unwrap(), app.doc.as_ref().unwrap());
            let portal = ds
                .layout
                .objects
                .iter()
                .find(|o| o.kind == fmp12::layouts::kind::PORTAL)
                .unwrap()
                .id;
            ds.open_portal_setup(portal, d);
        },
    },
    Vis {
        id: "VIS-17",
        crop: Crop::Area(|| modal("parts_list")),
        open: |h| {
            h.state_mut().enter_layout();
            h.run_steps(2);
            h.state_mut().designer.as_mut().unwrap().open_parts();
        },
    },
    Vis {
        id: "VIS-16",
        crop: Crop::Area(|| modal("button_popover")),
        // A new button in the body, below the portal (not saved).
        open: |h| {
            h.state_mut().enter_layout();
            h.run_steps(2);
            h.state_mut().designer.as_mut().unwrap().vis_new_button();
        },
    },
    Vis {
        id: "VIS-21",
        crop: Crop::Area(|| modal("md_rel_edit")),
        open: |h| {
            h.state_mut().open_manage_database();
            h.run_steps(2);
            h.state_mut()
                .manage_db
                .as_mut()
                .unwrap()
                .open_first_relationship();
        },
    },
    Vis {
        id: "VIS-18",
        crop: Crop::Area(|| modal("m8_find")),
        open: |h| h.state_mut().open_find_replace(),
    },
    Vis {
        id: "VIS-19",
        crop: Crop::Area(|| modal("m8_import")),
        // VIS-19 §2: import.csv, UTF-8, three lines.
        open: |h| {
            let csv = b"Nom,Id\r\nDurand,3\r\nPetit,4\r\n".to_vec();
            h.state_mut().start_import("import.csv".into(), csv);
        },
    },
    Vis {
        id: "VIS-20",
        crop: Crop::Area(|| modal("m8_export")),
        open: |h| h.state_mut().open_export(),
    },
    Vis {
        id: "VIS-22",
        crop: Crop::Area(|| modal("manage_database")),
        open: |h| {
            h.state_mut().open_manage_database();
            h.run_steps(4);
            h.get_by_role_and_label(egui::accesskit::Role::Tab, "Tables")
                .click();
        },
    },
    Vis {
        id: "VIS-23",
        crop: Crop::Area(|| modal("manage_database")),
        open: |h| {
            h.state_mut().open_manage_database();
            h.run_steps(2);
            h.get_by_role_and_label(egui::accesskit::Role::Tab, "Liens")
                .click();
        },
    },
    Vis {
        id: "VIS-24",
        crop: Crop::Area(|| modal("specify_field")),
        open: |h| {
            h.state_mut().enter_layout();
            h.run_steps(2);
            let ds = h.state_mut().designer.as_mut().unwrap();
            ds.open_specify_field(egui::pos2(20.0, 130.0));
        },
    },
    Vis {
        id: "VIS-25",
        crop: Crop::Area(|| modal("layout_setup")),
        open: |h| {
            h.state_mut().enter_layout();
            h.run_steps(2);
            h.state_mut().designer.as_mut().unwrap().open_setup();
        },
    },
    Vis {
        id: "VIS-26",
        crop: Crop::Area(|| modal("conditional_formatting")),
        // The field Nom (the topmost), no condition.
        open: |h| {
            h.state_mut().enter_layout();
            h.run_steps(2);
            let app = h.state_mut();
            let (ds, d) = (app.designer.as_mut().unwrap(), app.doc.as_ref().unwrap());
            let nom = ds
                .layout
                .objects
                .iter()
                .filter(|o| o.kind == fmp12::layouts::kind::FIELD)
                .min_by(|a, b| a.bounds.top.total_cmp(&b.bounds.top))
                .map(|o| o.id);
            ds.select(nom);
            ds.open_conditional(d);
        },
    },
    Vis {
        id: "VIS-27",
        crop: Crop::Frame,
        open: |h| inspector(h, design::Tab::Styles),
    },
    Vis {
        id: "VIS-28",
        crop: Crop::Frame,
        open: |h| inspector(h, design::Tab::Appearance),
    },
    Vis {
        id: "VIS-29",
        crop: Crop::Frame,
        open: |h| inspector(h, design::Tab::Data),
    },
    Vis {
        id: "VIS-30",
        crop: Crop::Area(|| modal("specify_script")),
        open: |h| {
            h.state_mut().enter_layout();
            h.run_steps(2);
            let ds = h.state_mut().designer.as_mut().unwrap();
            ds.vis_specify_script();
        },
    },
    Vis {
        id: "VIS-36",
        crop: Crop::Area(|| modal("manage_security")),
        open: |h| h.state_mut().open_security(),
    },
    Vis {
        id: "VIS-37",
        crop: Crop::Area(|| modal("manage_custom_functions")),
        open: |h| {
            let ctx = h.ctx.clone();
            h.state_mut().open_custom_functions(&ctx);
        },
    },
    Vis {
        id: "VIS-38",
        crop: Crop::Area(|| modal("file_options")),
        open: |h| h.state_mut().open_file_options(),
    },
    Vis {
        id: "VIS-39",
        crop: Crop::Area(|| modal("launch_center")),
        // Ten recent files with neutral names (FileMaker's are masked).
        open: |h| {
            let dir = std::env::temp_dir();
            let mut p = prefs::get();
            p.french = Some(true);
            p.recent = (1..=10)
                .map(|i| {
                    dir.join(format!("vis{i}.fmp12"))
                        .to_string_lossy()
                        .into_owned()
                })
                .collect();
            prefs::set(p);
            h.state_mut().launch.tab = Some(launch::Tab::Recent);
            h.state_mut().launch.open = true;
        },
    },
    Vis {
        id: "VIS-40",
        crop: Crop::Area(|| modal("launch_center")),
        open: |h| {
            let l = &mut h.state_mut().launch;
            (l.tab, l.template, l.convert) = (Some(launch::Tab::Create), None, false);
            l.open = true;
        },
    },
    Vis {
        id: "VIS-31",
        crop: Crop::Area(|| modal("scd_options")),
        // From script S in the Script Workspace (FileMaker: Bouton Action).
        open: |h| {
            h.state_mut().open_workspace();
            h.run_steps(4);
            h.get_all_by_label("S").last().unwrap().click();
            h.run_steps(4);
            h.state_mut().workspace.vis_custom_dialog(0);
        },
    },
    Vis {
        id: "VIS-31b",
        crop: Crop::Area(|| modal("scd_options")),
        open: |h| {
            h.state_mut().open_workspace();
            h.run_steps(4);
            h.get_all_by_label("S").last().unwrap().click();
            h.run_steps(4);
            h.state_mut().workspace.vis_custom_dialog(1);
        },
    },
    Vis {
        id: "VIS-49",
        crop: Crop::Area(|| modal("go_to_record")),
        open: |h| h.state_mut().ask_go_to(),
    },
    Vis {
        id: "VIS-50",
        crop: Crop::Area(|| modal("m8_omit")),
        open: |h| h.state_mut().ask_omit_multiple(),
    },
    Vis {
        id: "VIS-51",
        crop: Crop::Area(|| modal("m8_replace")),
        open: |h| {
            focus_nom(h);
            h.state_mut().open_replace_contents();
        },
    },
    Vis {
        id: "VIS-52",
        crop: Crop::Area(|| modal("bc_insert_index")),
        open: |h| {
            focus_nom(h);
            let ctx = h.ctx.clone();
            h.state_mut().open_index(&ctx);
        },
    },
    Vis {
        id: "VIS-53",
        crop: Crop::Area(|| modal("save_find")),
        open: |h| h.state_mut().ask_save_find(),
    },
    Vis {
        id: "VIS-54",
        crop: Crop::Area(|| modal("saved_finds_manager")),
        open: |h| h.state_mut().open_finds_manager(),
    },
    Vis {
        id: "VIS-32",
        crop: Crop::Frame,
        open: |h| h.state_mut().set_view(View::List),
    },
    Vis {
        id: "VIS-33",
        crop: Crop::Frame,
        open: |h| h.state_mut().set_view(View::Table),
    },
    Vis {
        id: "VIS-34",
        crop: Crop::Frame,
        open: |h| h.state_mut().toggle_preview(),
    },
    Vis {
        id: "VIS-41",
        crop: Crop::Area(|| modal("md_options")),
        open: |h| {
            h.state_mut().open_manage_database();
            h.run_steps(2);
            h.state_mut()
                .manage_db
                .as_mut()
                .unwrap()
                .show_table("Factures");
            h.run_steps(4);
            h.get_all_by_label("Total").last().unwrap().click();
            h.run_steps(4);
            h.get_by_label("Options...").click();
        },
    },
    Vis {
        id: "VIS-42",
        crop: Crop::Area(|| modal("vl_fields")),
        open: |h| {
            let ctx = h.ctx.clone();
            h.state_mut().open_value_lists(&ctx);
            h.run_steps(4);
            h.get_all_by_label("Liste").last().unwrap().click();
            h.run_steps(2);
            h.get_by_label("Modifier...").click();
            h.run_steps(4);
            h.get_by_label("Utiliser les valeurs de :").click();
        },
    },
    Vis {
        id: "VIS-44",
        crop: Crop::Area(|| modal("portal_fields")),
        open: |h| {
            h.state_mut().enter_layout();
            h.run_steps(2);
            let app = h.state_mut();
            let to = app.doc.as_ref().unwrap().db.occurrences[1].id;
            app.designer.as_mut().unwrap().vis_portal_fields(to);
        },
    },
    Vis {
        id: "VIS-45",
        crop: Crop::Area(|| modal("new_layout")),
        open: |h| {
            h.state_mut().enter_layout();
            h.run_steps(2);
            let app = h.state_mut();
            let (ds, d) = (app.designer.as_mut().unwrap(), app.doc.as_ref().unwrap());
            ds.open_new_layout(d);
        },
    },
    Vis {
        id: "VIS-46",
        crop: Crop::Area(|| modal("part_definition")),
        // Part Setup › Créer...: En-tête initial proposed.
        open: |h| {
            h.state_mut().enter_layout();
            h.run_steps(2);
            h.state_mut().designer.as_mut().unwrap().open_parts();
            h.run_steps(4);
            h.get_by_label("Créer...").click();
        },
    },
    Vis {
        id: "VIS-47",
        crop: Crop::Area(|| modal("tab_setup")),
        open: |h| {
            h.state_mut().enter_layout();
            h.run_steps(2);
            h.state_mut().designer.as_mut().unwrap().vis_new_tabs();
        },
    },
    Vis {
        id: "VIS-48",
        crop: Crop::Area(|| modal("chart_setup")),
        open: |h| {
            h.state_mut().enter_layout();
            h.run_steps(2);
            h.state_mut().designer.as_mut().unwrap().vis_new_chart();
        },
    },
    Vis {
        id: "VIS-43",
        crop: Crop::Area(|| modal("md_rel_sort")),
        // The Factures side's « Trier les enregistrements ».
        open: |h| {
            h.state_mut().open_manage_database();
            h.run_steps(2);
            h.state_mut()
                .manage_db
                .as_mut()
                .unwrap()
                .open_first_relationship();
            h.run_steps(4);
            h.get_all_by_label("Trier les enregistrements")
                .last()
                .unwrap()
                .click();
        },
    },
    Vis {
        id: "VIS-55",
        crop: Crop::Area(|| modal("m8_confirm")),
        open: |h| h.state_mut().confirm_delete(),
    },
    Vis {
        id: "VIS-56",
        crop: Crop::Area(|| modal("revert_record")),
        open: |h| h.state_mut().ask_revert(),
    },
    Vis {
        id: "VIS-57",
        crop: Crop::Area(|| modal("validation")),
        // Nom left empty, « Non vide » with override allowed (as the
        // commit builds it).
        open: |h| {
            let msg = format!(
                "\u{201C}Nom\u{201D} {} {}",
                tr("must not be empty."),
                tr("Do you want to leave this field empty?")
            );
            h.state_mut().alert = Some((msg, true));
        },
    },
    Vis {
        id: "VIS-58",
        crop: Crop::Area(|| modal("save_layout")),
        open: |h| {
            h.state_mut().enter_layout();
            h.run_steps(2);
            h.state_mut().designer.as_mut().unwrap().ask = Some(design::Then::Exit);
        },
    },
    Vis {
        id: "VIS-59",
        crop: Crop::Area(|| modal("delete_layout")),
        open: |h| {
            h.state_mut().enter_layout();
            h.run_steps(2);
            h.state_mut()
                .designer
                .as_mut()
                .unwrap()
                .open_delete_layout();
        },
    },
    Vis {
        id: "VIS-60",
        crop: Crop::Area(|| egui::Id::NULL.with(DATA_VIEWER)),
        // Neutral expressions as wide as the analyst's (their content is
        // not part of the reference).
        open: |h| {
            let app = h.state_mut();
            app.watches = [
                "1,2",
                "Left ( \"Martin\" ; 4 )",
                "1,2",
                "\"Clients Dupont et Martin, total.\"",
                "1,2",
                "1,2",
            ]
            .map(String::from)
            .to_vec();
            app.debugger.current_tab = false;
            app.data_viewer = true;
        },
    },
    Vis {
        id: "VIS-61",
        crop: Crop::Area(|| egui::Id::NULL.with(debugger::KEY)),
        // Script S run with the debugger open: paused at its first step.
        open: |h| {
            let app = h.state_mut();
            let s = app.engine.as_ref().unwrap().scripts.iter();
            let id = s.clone().find(|s| s.name == "S").unwrap().id;
            app.debugger.open = true;
            app.pending_script = Some(id);
        },
    },
    Vis {
        id: "VIS-62",
        crop: Crop::Area(|| modal("bc_customize_toolbar")),
        open: |h| h.state_mut().bar.customize = true,
    },
    Vis {
        id: "VIS-65",
        crop: Crop::Area(|| modal("m8_folder")),
        open: |h| h.state_mut().ask_import_folder(),
    },
    Vis {
        id: "VIS-66",
        crop: Crop::Area(|| modal("spelling")),
        // « Zorblax » typed after « Dupont »; a small word list in place of
        // FileMaker's French dictionary (BaseCraft ships none).
        open: |h| {
            let words = "dupant\ndupent\ndupons\nmartin\n";
            crate::spelling_ui::set_main(Some(fmstore::spelling::WordList::parse(words)));
            let app = h.state_mut();
            let d = app.doc.as_mut().unwrap();
            let t = &d.db.tables[0];
            let nom = t.fields.iter().find(|f| f.name == "Nom").unwrap().id;
            let t = t.id;
            d.db.set_values(t, 0, &[(nom, "Dupont Zorblax".into())]);
            app.open_spelling(crate::spelling_ui::Scope::Record);
        },
    },
    Vis {
        id: "VIS-67",
        crop: Crop::Area(|| modal("spell_dicts")),
        // A word list named « Français » as the main dictionary.
        open: |h| {
            let mut p = prefs::get();
            p.french = Some(true);
            p.dictionary = std::env::temp_dir()
                .join("Français.txt")
                .to_string_lossy()
                .into_owned();
            prefs::set(p);
            h.state_mut().open_dictionaries();
        },
    },
    Vis {
        id: "VIS-68",
        crop: Crop::Area(|| modal("spell_user")),
        open: |h| h.state_mut().open_user_dictionary(),
    },
    Vis {
        id: "VIS-69",
        crop: Crop::Area(|| modal("addons")),
        // From VIS-02's Objects pane, its +: no add-on installed (an
        // empty folder), at a normal size (FileMaker's was 3824 px wide).
        open: |h| {
            inspector(h, design::Tab::Position);
            h.run_steps(2);
            h.get_by_label(design::panes::t("Install add-on")).click();
            h.run_steps(2);
            let none = std::env::temp_dir().join("bc_vis_no_addons");
            h.state_mut().open_addons_in(none);
        },
    },
    // VIS-84 to VIS-104: no FileMaker reference yet (docs/VISUAL.md).
    Vis {
        id: "VIS-84",
        crop: Crop::Area(|| modal("bc_manage_themes")),
        open: |h| h.state_mut().open_manage_themes(),
    },
    Vis {
        id: "VIS-85",
        crop: Crop::Area(|| modal("manage_custom_menus")),
        open: |h| {
            let ctx = h.ctx.clone();
            h.state_mut().open_custom_menus(&ctx);
        },
    },
    Vis {
        id: "VIS-86",
        crop: Crop::Area(|| modal("manage_custom_menus")),
        open: |h| {
            let ctx = h.ctx.clone();
            h.state_mut().open_custom_menus(&ctx);
            h.run_steps(3);
            let tab = custom_menus_ui::t("Custom Menu Sets");
            h.get_by_role_and_label(egui::accesskit::Role::Tab, tab)
                .click();
        },
    },
    Vis {
        id: "VIS-87",
        crop: Crop::Area(|| modal("edit_custom_menu")),
        open: |h| custom_menu_item(h, None),
    },
    Vis {
        id: "VIS-87c",
        crop: Crop::Area(|| modal("create_custom_menu")),
        // Manage Custom Menus › Custom Menus › Create….
        open: |h| {
            let ctx = h.ctx.clone();
            h.state_mut().open_custom_menus(&ctx);
            h.run_steps(3);
            h.get_by_label(custom_menus_ui::t("Create…")).click();
        },
    },
    Vis {
        id: "VIS-88",
        crop: Crop::Area(|| modal("cm_define_shortcut")),
        open: |h| custom_menu_item(h, Some(custom_menus_ui::t("Keyboard Shortcut:"))),
    },
    Vis {
        id: "VIS-89",
        crop: Crop::Area(|| modal("specify_fm_command")),
        open: |h| custom_menu_item(h, Some(custom_menus_ui::t("Based on existing command"))),
    },
    Vis {
        id: "VIS-90",
        crop: Crop::Area(|| modal("select_a_menu")),
        // Custom Menu Sets › Create… › Add….
        open: |h| {
            use custom_menus_ui::t;
            let ctx = h.ctx.clone();
            h.state_mut().open_custom_menus(&ctx);
            h.run_steps(3);
            h.get_by_role_and_label(egui::accesskit::Role::Tab, t("Custom Menu Sets"))
                .click();
            h.run_steps(3);
            h.get_by_label(t("Create…")).click();
            h.run_steps(3);
            h.get_by_label(t("Add…")).click();
        },
    },
    Vis {
        id: "VIS-91",
        crop: Crop::Area(|| modal("app15_ddr")),
        open: |h| h.state_mut().open_ddr(),
    },
    Vis {
        id: "VIS-92",
        crop: Crop::Area(|| modal("app15_about")),
        open: |h| h.state_mut().app15.about = true,
    },
    Vis {
        id: "VIS-93",
        crop: Crop::Area(|| modal("app15_color")),
        // Format › Text Color › Other Color… with the cursor in Nom.
        open: |h| {
            focus_nom(h);
            let ctx = h.ctx.clone();
            h.state_mut().open_other_color(&ctx);
        },
    },
    Vis {
        id: "VIS-94",
        crop: Crop::Area(|| modal("app15_mail")),
        open: |h| h.state_mut().open_mail(),
    },
    Vis {
        id: "VIS-95",
        crop: Crop::Area(|| modal("other_symbol")),
        open: |h| {
            h.state_mut().enter_layout();
            h.run_steps(2);
            h.state_mut().designer.as_mut().unwrap().open_other_symbol();
        },
    },
    Vis {
        id: "VIS-96",
        crop: Crop::Area(|| modal("go_to_record")),
        // Layouts › Go to Layout › Go to… in Layout mode; the analyst's
        // file has 3 layouts: Clients duplicated first.
        open: |h| {
            let ctx = h.ctx.clone();
            h.state_mut().open_manage_layouts(&ctx);
            h.run_steps(3);
            h.get_all_by_label("Clients").next().unwrap().click();
            h.run_steps(2);
            h.get_by_label(manage_layouts::t("Duplicate")).click();
            h.run_steps(2);
            h.state_mut().enter_layout();
            h.run_steps(2);
            h.state_mut().ask_go(browse::GoTo::Layout);
        },
    },
    Vis {
        id: "VIS-97",
        crop: Crop::Area(|| {
            let title = design::controls_ui::t("Popover Button Setup");
            egui::Id::NULL.with(("setup_panel", title))
        }),
        open: |h| setup_panel(h, design::Tool::PopoverButton),
    },
    Vis {
        id: "VIS-98",
        crop: Crop::Area(|| {
            let title = design::controls_ui::t("Button Bar Setup");
            egui::Id::NULL.with(("setup_panel", title))
        }),
        open: |h| setup_panel(h, design::Tool::ButtonBar),
    },
    Vis {
        id: "VIS-99",
        crop: Crop::Area(|| modal("bc_a11y_inspector")),
        // Field Nom selected: its rows enabled.
        open: |h| {
            inspector(h, design::Tab::Position);
            extra_inspectors(false, true);
        },
    },
    Vis {
        id: "VIS-100",
        crop: Crop::Area(|| modal("bc_new_inspector")),
        open: |h| {
            inspector(h, design::Tab::Position);
            extra_inspectors(true, false);
        },
    },
    Vis {
        id: "VIS-101",
        crop: Crop::Area(|| modal("page_setup")),
        open: |h| h.state_mut().open_page_setup(),
    },
    Vis {
        id: "VIS-102",
        crop: Crop::Area(|| modal("data_source_edit")),
        // SCH-05 §2.6: a new source, Type ODBC.
        open: |h| {
            let ctx = h.ctx.clone();
            h.state_mut().open_data_sources_as(&ctx, true);
        },
    },
    Vis {
        id: "VIS-103",
        crop: Crop::Area(|| modal("odbc_dsn")),
        // No DSN listed: the tests leave the driver manager alone.
        open: |h| {
            let ctx = h.ctx.clone();
            h.state_mut().open_data_sources_as(&ctx, true);
            h.run_steps(3);
            let specify = if i18n::french() {
                "Définir..."
            } else {
                "Specify..."
            };
            h.get_all_by_label(specify).next().unwrap().click();
        },
    },
    Vis {
        id: "VIS-104",
        crop: Crop::Area(|| modal("edit_value_list")),
        // Manage Value Lists › New… › Use value list from another file.
        open: |h| {
            let ctx = h.ctx.clone();
            h.state_mut().open_value_lists(&ctx);
            h.run_steps(3);
            h.get_by_label(value_lists_ui::t("New…")).click();
            h.run_steps(3);
            h.get_by_label(value_lists_ui::t("Use value list from another file:"))
                .click();
        },
    },
    Vis {
        id: "VIS-104m",
        crop: Crop::Area(value_lists_ui::dialog_id),
        open: |h| {
            let ctx = h.ctx.clone();
            h.state_mut().open_value_lists(&ctx);
        },
    },
    Vis {
        id: "VIS-102m",
        crop: Crop::Area(|| modal("data_sources")),
        open: |h| {
            let ctx = h.ctx.clone();
            h.state_mut().open_data_sources(&ctx);
        },
    },
    Vis {
        id: "VIS-71",
        crop: Crop::Area(|| modal("m8_xml")),
        open: |h| h.state_mut().open_xml_import(None),
    },
    Vis {
        id: "VIS-74",
        crop: Crop::Area(|| modal("open_url")),
        // A button's Open URL step (111) [« https://example.com/ »].
        open: |h| {
            let mut st = Step::new(111);
            let url =
                fmp12::scripts::Calc(fmp12::save::text_literal_tokens("https://example.com/"));
            st.raw_params.set_calc(0, Some(&url));
            h.state_mut().run_button(st, 0.0);
        },
    },
    Vis {
        id: "VIS-75",
        crop: Crop::Area(|| modal("script_dialog")),
        // Show Custom Dialog [« Titre »; « Message »; « OK », « Annuler »].
        open: |h| {
            let lit = |s: &str| Some(fmp12::scripts::Calc(fmp12::save::text_literal_tokens(s)));
            let mut st = Step::new(id::SHOW_CUSTOM_DIALOG);
            st.params = fmp12::scripts::StepParams::ShowCustomDialog {
                title: lit("Titre"),
                message: lit("Message"),
                buttons: ["OK", "Annuler"]
                    .map(|b| fmp12::scripts::DialogButton {
                        label: lit(b),
                        commit: true,
                    })
                    .into(),
                inputs: Default::default(),
            };
            h.state_mut().run_button(st, 0.0);
        },
    },
    Vis {
        id: "VIS-78",
        crop: Crop::Area(|| modal("tab_order")),
        open: tab_order_state,
    },
    Vis {
        id: "VIS-78b",
        crop: Crop::Frame,
        // The arrows on the layout, the panel open over it.
        open: tab_order_state,
    },
    Vis {
        id: "VIS-77",
        crop: Crop::Area(|| {
            let title = design::controls_ui::t("Slide Control Setup");
            egui::Id::NULL.with(("setup_panel", title))
        }),
        open: |h| setup_panel(h, design::Tool::SlideControl),
    },
    Vis {
        id: "VIS-70",
        crop: Crop::Area(|| modal("save_record")),
        open: |h| h.state_mut().ask_save(),
    },
    Vis {
        id: "VIS-79",
        crop: Crop::Area(|| modal("web_setup")),
        // Insert › Web Viewer… then a click on the layout.
        open: |h| {
            h.state_mut().enter_layout();
            h.run_steps(2);
            let rect = fmp12::layouts::Bounds {
                top: 20.0,
                left: 20.0,
                bottom: 170.0,
                right: 320.0,
            };
            h.state_mut().designer.as_mut().unwrap().new_web_setup(rect);
        },
    },
    Vis {
        id: "VIS-80",
        crop: Crop::Area(|| modal("change_theme")),
        open: |h| {
            h.state_mut().enter_layout();
            h.run_steps(2);
            let app = h.state_mut();
            let d = app.doc.as_ref().unwrap();
            app.designer.as_mut().unwrap().open_change_theme(d);
        },
    },
    Vis {
        id: "VIS-83",
        crop: Crop::Area(|| modal("ml_folder")),
        // Manage Layouts › the arrow of New › Folder.
        open: |h| {
            let ctx = h.ctx.clone();
            h.state_mut().open_manage_layouts(&ctx);
            h.run_steps(3);
            h.get_by_label(manage_layouts::t("New")).click();
            h.run_steps(3);
            h.get_by_label(manage_layouts::t("Folder…")).click();
        },
    },
    Vis {
        id: "VIS-83s",
        crop: Crop::Area(manage_layouts::state_id),
        open: |h| {
            h.state_mut().enter_layout();
            h.run_steps(2);
            let ctx = h.ctx.clone();
            h.state_mut().open_manage_layouts(&ctx);
        },
    },
];

/// Manage Custom Menus › Custom Menus › Create… › empty menu › OK: the
/// menu editor with a new item; then, if given, its control `then`.
fn custom_menu_item(h: &mut Harness<'static, App>, then: Option<&str>) {
    use custom_menus_ui::t;
    let ctx = h.ctx.clone();
    h.state_mut().open_custom_menus(&ctx);
    h.run_steps(3);
    h.get_by_label(t("Create…")).click();
    h.run_steps(3);
    h.get_by_label(t("Start with an empty menu")).click();
    h.run_steps(3);
    h.get_all_by_label("OK").last().unwrap().click();
    h.run_steps(3);
    h.get_by_label(t("Create")).click();
    let Some(then) = then else { return };
    h.run_steps(3);
    h.get_all_by_label(then).last().unwrap().click();
}

/// Layout mode, a popover button or button bar inserted: its setup panel.
/// VIS-78 and VIS-78b's layout (VIS-78b §2): 21 fields in the tab order,
/// a popover button and a slide control outside it, a text label; the
/// fixture's fields completed with copies of Nom in a column. Then
/// Layouts › Set Tab Order….
fn tab_order_state(h: &mut Harness<'static, App>) {
    use fmp12::layouts::kind;
    h.state_mut().enter_layout();
    h.run_steps(2);
    let ds = h.state_mut().designer.as_mut().unwrap();
    let l = &mut ds.layout;
    let nom = l
        .objects
        .iter()
        .find(|o| o.kind == kind::FIELD && o.parent.is_none())
        .unwrap()
        .clone();
    let first = l.objects.iter().map(|o| o.id).max().unwrap_or(0) + 1;
    let have = l.objects.iter().filter(|o| o.kind == kind::FIELD).count();
    for (i, id) in (0..21usize.saturating_sub(have)).zip(first..) {
        let top = 160.0 + 28.0 * i as f64;
        let mut f = nom.clone();
        f.id = id;
        f.name = String::new();
        f.parent = None;
        f.bounds = fmp12::layouts::Bounds {
            top,
            left: 620.0,
            bottom: top + 22.0,
            right: 860.0,
        };
        l.objects.push(f);
    }
    let mut fields: Vec<_> = l
        .objects
        .iter()
        .filter(|o| o.kind == kind::FIELD)
        .map(|o| {
            let b = l.absolute(o);
            (b.top, b.left, o.id)
        })
        .collect();
    fields.sort_by(|a, b| a.partial_cmp(b).unwrap());
    l.tab_order = fields.into_iter().map(|f| f.2).collect();
    // A click left on the layout first: with none, APP-09 v1.2 puts the
    // button right of the layout, off the snapshot; its popover opens
    // 185 pt above it.
    ds.set_place(egui::pos2(20.0, 200.0));
    ds.insert_now(design::Tool::PopoverButton);
    ds.insert_now(design::Tool::SlideControl);
    // The slide control below the portal (its panels follow it).
    if let Some(sc) = ds
        .layout
        .objects
        .iter_mut()
        .find(|o| o.kind == kind::SLIDE_CONTROL)
    {
        sc.bounds = fmp12::layouts::Bounds {
            top: 470.0,
            left: 140.0,
            bottom: 640.0,
            right: 430.0,
        };
    }
    ds.controls.popover = None;
    ds.controls.slide = None;
    ds.select([]);
    ds.open_tab_order();
}

fn setup_panel(h: &mut Harness<'static, App>, tool: design::Tool) {
    h.state_mut().enter_layout();
    h.run_steps(2);
    let ds = h.state_mut().designer.as_mut().unwrap();
    // A click first: with none, the object lands right of the layout
    // (APP-09 v1.2 §2.6), its panel off the snapshot.
    ds.set_place(egui::pos2(20.0, 20.0));
    ds.insert_now(tool);
}

/// View › Inspectors: the New Inspector and the Accessibility Inspector
/// open or closed (the preferences keep them; the language stays).
fn extra_inspectors(new: bool, a11y: bool) {
    let mut p = prefs::get();
    p.french = Some(i18n::french());
    for (key, on) in [(prefs::NEW_INSPECTOR, new), (prefs::A11Y_INSPECTOR, a11y)] {
        p.extra.insert(key.into(), on.to_string());
    }
    prefs::set(p);
}

/// VIS-02's state: Layout mode, field Nom (the topmost) selected, the
/// Objects pane on Add-ons, the Inspector on `tab`.
fn inspector(h: &mut Harness<'static, App>, tab: design::Tab) {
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
    // VIS-02 v1.1: Inspector on Position, Objects pane on Add-ons.
    ds.show_inspector = true;
    ds.show_objects = true;
    ds.objects_tab = 2;
    ds.tab = tab;
}

/// Browse mode, the cursor in field Nom of record 1 (« Dupont »).
fn focus_nom(h: &mut Harness<'static, App>) {
    h.get_all_by_value("Dupont").next().unwrap().click();
    h.run_steps(3);
}

/// Manage Database › Fields › `field` › Options…, then the tab `tab`.
fn field_options(h: &mut Harness<'static, App>, field: &str, tab: Option<&str>) {
    h.state_mut().open_manage_database();
    h.run_steps(4);
    h.get_all_by_label(field).last().unwrap().click();
    h.run_steps(4);
    h.get_by_label("Options...").click();
    if let Some(tab) = tab {
        h.run_steps(4);
        h.get_by_role_and_label(egui::accesskit::Role::Tab, tab)
            .click();
    }
}

/// The analyst's folder: `$BASECRAFT_ANALYSE`, else `basecraft-cleanroom/
/// analyse` beside one of this checkout's parent folders.
pub(crate) fn analyse_dir() -> Option<PathBuf> {
    if let Some(p) = std::env::var_os("BASECRAFT_ANALYSE") {
        return Some(p.into());
    }
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .ancestors()
        .map(|a| a.join("basecraft-cleanroom").join("analyse"))
        .find(|p| p.is_dir())
}

/// A measurement sheet's header: the capture's size in pixels, the
/// display scale (`Window: 800 x 600`, `Scale: 1.25` or `150 %`) and where
/// the client area starts (`Client: 8, 31`); French too.
#[derive(Debug, Default, PartialEq)]
struct Sheet {
    size: Option<[f32; 2]>,
    scale: Option<f32>,
    client: Option<[f32; 2]>,
}

impl Sheet {
    fn parse(text: &str) -> Self {
        let nums = |l: &str| -> Vec<f32> {
            l.split(|c: char| !(c.is_ascii_digit() || c == '.' || c == ','))
                .filter_map(|n| n.replace(',', ".").trim_matches('.').parse().ok())
                .collect()
        };
        let mut s = Sheet::default();
        for line in text.lines() {
            let low = line.to_lowercase();
            let Some((key, value)) = low
                .trim_start_matches(['|', '-', '*', ' '])
                .split_once([':', '|'])
            else {
                continue;
            };
            let has = |ks: &[&str]| ks.iter().any(|k| key.contains(k));
            let n = nums(value);
            if s.size.is_none()
                && has(&["window", "fenêtre", "taille"])
                && let [w, h, ..] = n[..]
            {
                s.size = Some([w, h]);
            } else if s.scale.is_none()
                && has(&["scale", "échelle", "facteur", "pixels_per_point"])
                && let Some(&x) = n.first()
            {
                s.scale = Some(if x > 4.0 { x / 100.0 } else { x });
            } else if s.client.is_none()
                && has(&["client", "cliente"])
                && let [x, y, ..] = n[..]
            {
                s.client = Some([x, y]);
            }
        }
        s
    }

    /// The client area's size in pixels: the capture without the frame
    /// (as wide on the right and at the bottom as on the left).
    fn client_size(&self) -> Option<[f32; 2]> {
        let [w, h] = self.size?;
        let [x, y] = self.client.unwrap_or_default();
        Some([w - 2.0 * x, h - y - x])
    }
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

/// The labelled widgets inside `crop` (physical pixels), relative to it,
/// of the window whose node covers `scope` (logical points) if any.
fn widgets_json(
    h: &Harness<'_, App>,
    vis: &str,
    ppp: f32,
    crop: [u32; 4],
    scope: Option<egui::Rect>,
) -> String {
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
    let notes = fonts::notes(&h.ctx).0;
    let (fx, fy, fw, fh) = (f64::from(x0), f64::from(y0), f64::from(w), f64::from(hgt));
    // The window's own node when there is one (not the widgets it covers).
    let root = h.root();
    let s = scope.map_or((fx, fy, fw, fh), |s| {
        let p = f64::from(ppp);
        let v = |x: f32| f64::from(x) * p;
        (v(s.min.x), v(s.min.y), v(s.width()), v(s.height()))
    });
    let win = root.children_recursive().find(|n| {
        n.accesskit_node().bounding_box().is_some_and(|r| {
            (r.x0 - s.0).abs() <= 1.0
                && (r.y0 - s.1).abs() <= 1.0
                && (r.width() - s.2).abs() <= 1.0
                && (r.height() - s.3).abs() <= 1.0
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
        // Starting inside: a row may run past the window's right edge
        // (VIS-07's Actions list), as FileMaker reports it.
        if x < -1.0 || y < -1.0 || x >= fw || y >= fh {
            continue;
        }
        if !first {
            out.push(',');
        }
        first = false;
        let font = notes
            .iter()
            .find(|(id, _)| id.value() == a.locate().0.0)
            .map_or(String::new(), |(_, (f, s))| {
                format!(
                    ",\"font\":{{\"family\":{},\"size_px\":{}}}",
                    json_str(f),
                    s * ppp
                )
            });
        write!(
            out,
            "\n{{\"role\":{},\"label\":{},\"value\":{},\"rect\":[{:.0},{:.0},{:.0},{:.0}]{font}}}",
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

/// The `vis` fixture in a harness of `client` logical points (default
/// 1060 × 900) at scale `ppp`, `vis`'s window opened; the menu bar's
/// height on top of the client area.
fn opened(
    vis: &Vis,
    bytes: &[u8],
    client: Option<[f32; 2]>,
    ppp: f32,
) -> (Harness<'static, App>, f32) {
    // The Inspectors' windows only where a row opens them.
    extra_inspectors(false, false);
    let logical = client.unwrap_or([1060.0, 900.0]);
    let mut app = App::default();
    app.open("vis".into(), bytes.to_vec());
    let mut h = Harness::builder()
        .with_size(logical)
        .with_pixels_per_point(ppp)
        .with_step_dt(0.25)
        .with_accessibility_check(false)
        .with_context_setup(|ctx| {
            fonts::install_ui_font(ctx);
            fonts::install(ctx);
            ctx.add_font_provider(std::sync::Arc::new(
                egui_system_font_provider::SystemFontProvider::new(),
            ));
        })
        .build_eframe(move |cc| {
            cc.egui_ctx.set_visuals(egui::Visuals::light());
            app
        });
    h.run_steps(3);
    // The menu bar's height on top of the client area.
    let menu = h.state().edits.menu_bar.map_or(0.0, |r| r.max.y);
    if let Some([w, hh]) = client {
        h.set_size(egui::vec2(w, hh + menu));
        h.run_steps(2);
    }
    (vis.open)(&mut h);
    // No mouse pointer in the picture.
    h.event(egui::Event::PointerGone);
    h.run_steps(6);
    (h, menu)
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
        if only
            .as_deref()
            .is_some_and(|o| !o.split(",").any(|x| x == vis.id))
        {
            continue;
        }
        let sheet = sheets
            .as_ref()
            .and_then(|d| std::fs::read_to_string(d.join(format!("{}.md", vis.id))).ok())
            .unwrap_or_default();
        let sheet = Sheet::parse(&sheet);
        let ppp = sheet.scale.unwrap_or(1.0);
        // The sheet's client area is the main window's for whole-frame
        // windows (BaseCraft's menu bar comes on top, cropped off below);
        // dialogs keep egui's own size inside the default frame.
        let client = match (vis.crop, sheet.client_size()) {
            (Crop::Frame, Some([w, h])) => Some([w / ppp, h / ppp]),
            _ => None,
        };
        // The New Inspector (VIS-100) is taller than the default screen.
        let client = client.or((vis.id == "VIS-100").then_some([1060.0, 1000.0]));
        let own = (vis.id == "VIS-104m").then(|| vis_file_with(("vl", "b\rc\ra")));
        let (mut h, menu) = opened(vis, own.as_deref().unwrap_or(&bytes), client, ppp);
        let img = h.render().expect("render");
        let (iw, ih) = img.dimensions();
        let scope = match vis.crop {
            Crop::Area(id) => h.ctx.memory(|m| m.area_rect(id())),
            Crop::Frame => None,
        };
        let [x, y, w, hh] = match vis.crop {
            Crop::Frame => {
                let y = ((menu * ppp).round() as u32).min(ih - 1);
                [0, y, iw, ih - y]
            }
            Crop::Area(id) => {
                // A WPF dialog's client area (wpf::dialog), else the area.
                let r = h
                    .ctx
                    .data(|d| d.get_temp::<egui::Rect>(id().with("client")))
                    .or_else(|| h.ctx.memory(|m| m.area_rect(id())))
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
            widgets_json(&h, vis.id, ppp, [x, y, w, hh], scope),
        )
        .unwrap();
    }
}

#[test]
fn sheet_sizes() {
    let s = Sheet::parse("# VIS-03\n- Fenêtre : 812 × 590 px\n- Échelle : 125 %\n");
    assert_eq!((s.size, s.scale), (Some([812.0, 590.0]), Some(1.25)));
    let s = Sheet::parse("| Window | 800x600 |\nScale: 1.5\n");
    assert_eq!((s.size, s.scale), (Some([800.0, 600.0]), Some(1.5)));
    assert_eq!(Sheet::parse(""), Sheet::default());
    // The client area, first mention only; the frame is cropped off.
    let s =
        Sheet::parse("Fenêtre : 1266 × 793 px\nZone cliente : 1, 51\n| Client area | 1264 × 741 |");
    assert_eq!(s.client, Some([1.0, 51.0]));
    assert_eq!(s.client_size(), Some([1264.0, 741.0]));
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

/// Words only English has, as BaseCraft's dialogs write them (a French
/// label holding one was left untranslated).
const ENGLISH: &[&str] = &[
    "Add",
    "All",
    "Apply",
    "Available",
    "Browse",
    "Cancel",
    "Change",
    "Close",
    "Color",
    "Colors",
    "Command",
    "Create",
    "Custom",
    "Default",
    "Delete",
    "Done",
    "Duplicate",
    "Edit",
    "Field",
    "Fields",
    "File",
    "Files",
    "Find",
    "Help",
    "Hide",
    "Include",
    "Insert",
    "Layout",
    "Layouts",
    "Manage",
    "Name",
    "New",
    "None",
    "Open",
    "Override",
    "Paper",
    "Print",
    "Records",
    "Remove",
    "Save",
    "Select",
    "Send",
    "Setup",
    "Show",
    "Size",
    "Specify",
    "Title",
    "Untitled",
    "Value",
    "View",
    "With",
    "from",
    "of",
    "the",
    "to",
    "with",
];

/// Words only French has (an English label holding one was left in
/// French); accented words count too.
const FRENCH: &[&str] = &[
    "Ajouter",
    "Annuler",
    "Aucun",
    "Afficher",
    "Créer",
    "Couleurs",
    "Définir",
    "Dupliquer",
    "Enregistrer",
    "Fermer",
    "Fichier",
    "Fichiers",
    "Modifier",
    "Modèle",
    "Nouveau",
    "Oui",
    "Rubrique",
    "Rubriques",
    "Supprimer",
    "Sélectionner",
    "Tout",
    "Utiliser",
    "avec",
    "dans",
    "de",
    "des",
    "du",
    "et",
    "le",
    "les",
    "pour",
    "sur",
    "un",
    "une",
];

/// The fixture's own names (data, in French in both languages).
const FIXTURE: &[&str] = &[
    "vis",
    "Clients",
    "Factures",
    "Nom",
    "NomMaj",
    "Id",
    "ClientId",
    "Montant",
    "Total",
    "Liste",
    "Un",
    "Deux",
    "Trois",
    "Dupont",
    "Martin",
    "Bleu",
    "sommet",
    "S",
    "Français",
];

/// One problem a dialog shows by itself (on one line, long texts cut).
fn offender(out: &mut Vec<String>, vis: &str, lang: &str, what: String) {
    let what = what.lines().next().unwrap_or_default();
    let what: String = match what.char_indices().nth(160) {
        Some((i, _)) => format!("{}…", &what[..i]),
        None => what.to_string(),
    };
    let line = format!("{vis} [{lang}] {what}");
    if !out.contains(&line) {
        out.push(line);
    }
}

/// The text shapes of `layer` (its paint list kept by `graphics`), with
/// their clip rectangle.
fn texts(
    graphics: &egui::layers::GraphicLayers,
    id: egui::Id,
) -> Vec<(String, egui::Rect, egui::Rect)> {
    fn walk(s: &egui::Shape, clip: egui::Rect, out: &mut Vec<(String, egui::Rect, egui::Rect)>) {
        match s {
            egui::Shape::Vec(v) => v.iter().for_each(|s| walk(s, clip, out)),
            egui::Shape::Text(t) if !t.galley.text().trim().is_empty() => {
                let r = t.galley.rect.translate(t.pos.to_vec2());
                out.push((t.galley.text().to_string(), r, clip));
            }
            _ => {}
        }
    }
    let mut out = Vec::new();
    use egui::Order::{Background, Debug, Foreground, Middle, Tooltip};
    for order in [Background, Middle, Foreground, Tooltip, Debug] {
        if let Some(list) = graphics.get(egui::LayerId::new(order, id)) {
            for c in list.all_entries() {
                walk(&c.shape, c.clip_rect, &mut out);
            }
        }
    }
    out
}

/// `a` runs past `b` by more than a pixel.
fn past(a: egui::Rect, b: egui::Rect) -> bool {
    !b.expand(1.0).contains_rect(a)
}

/// The checks of `docs/VISUAL.md` § Self-check on one opened dialog.
fn self_check(
    h: &Harness<'_, App>,
    vis: &str,
    id: egui::Id,
    graphics: &egui::layers::GraphicLayers,
    out: &mut Vec<String>,
) {
    use egui::accesskit::Role;
    let fr = i18n::french();
    let lang = if fr { "fr" } else { "en" };
    let Some(scope) = h.ctx.memory(|m| m.area_rect(id)) else {
        return offender(out, vis, lang, "window not open".into());
    };
    let screen = h.ctx.content_rect();
    if past(scope, screen) {
        offender(
            out,
            vis,
            lang,
            format!(
                "window does not fit: {:.0} × {:.0} at {:.0}, {:.0} on a {:.0} × {:.0} screen",
                scope.width(),
                scope.height(),
                scope.min.x,
                scope.min.y,
                screen.width(),
                screen.height()
            ),
        );
    }
    let r = |r: egui::accesskit::Rect| {
        egui::Rect::from_min_max(
            egui::pos2(r.x0 as f32, r.y0 as f32),
            egui::pos2(r.x1 as f32, r.y1 as f32),
        )
    };
    // The window's own node when there is one, else what lies inside it.
    let root = h.root();
    let win = root
        .children_recursive()
        .find(|n| n.accesskit_node().locate().0.0 == id.value())
        .or_else(|| {
            root.children_recursive().find(|n| {
                n.accesskit_node().bounding_box().is_some_and(|b| {
                    r(b).min.distance(scope.min) <= 1.5
                        && (r(b).size() - scope.size()).length() <= 1.5
                })
            })
        });
    let nodes: Vec<(Role, String, egui::Rect)> = win
        .unwrap_or(root)
        .children_recursive()
        .filter_map(|n| {
            let a = n.accesskit_node();
            let b = r(a.bounding_box()?);
            let inside = win.is_some() || scope.expand(1.0).contains_rect(b);
            (inside && b.width() > 0.0 && b.height() > 0.0)
                .then(|| (a.role(), a.label().unwrap_or_default().to_string(), b))
        })
        .collect();
    let texts = texts(graphics, id);
    if std::env::var_os("BASECRAFT_SELF_DEBUG").is_some() {
        println!("{vis} scope {scope:?} window node {}", win.is_some());
        for t in &texts {
            println!("  text {:?} {:?} clip {:?}", t.0, t.1, t.2);
        }
        for n in &nodes {
            println!("  node {:?} {:?} {:?}", n.0, n.1, n.2);
        }
    }
    // Text clipped by its clip rectangle, past the window, past its widget.
    for (s, t, clip) in &texts {
        if !t.intersects(scope) {
            continue;
        }
        if t.intersects(*clip) && (t.left() < clip.left() - 1.0 || t.right() > clip.right() + 1.0) {
            offender(
                out,
                vis,
                lang,
                format!(
                    "text clipped: « {s} » ({:.0} px wide, {:.0} shown)",
                    t.width(),
                    t.intersect(*clip).width()
                ),
            );
        } else if t.intersects(*clip) && t.height() <= 20.0 && clip.height() + 1.0 < t.height() {
            offender(out, vis, lang, format!("text clipped vertically: « {s} »"));
        }
        if t.intersects(*clip) && past(t.intersect(*clip), scope) {
            offender(out, vis, lang, format!("text past the window: « {s} »"));
        }
    }
    let framed = |role: Role| {
        matches!(
            role,
            Role::Button | Role::ComboBox | Role::Tab | Role::CheckBox | Role::RadioButton
        )
    };
    // A widget scrolled out of its list: its caption not shown (egui
    // leaves it unpainted, or clips it all away).
    let hidden = |(role, label, _): &(Role, String, egui::Rect)| {
        let captioned = matches!(
            role,
            Role::Button | Role::CheckBox | Role::RadioButton | Role::Tab
        );
        captioned
            && !label.is_empty()
            && !texts.iter().any(|t| &t.0 == label && t.1.intersects(t.2))
    };
    // What is shown of a widget scrolled half out: inside its caption's
    // clip rectangle.
    let nodes: Vec<_> = nodes
        .into_iter()
        .filter(|n| !hidden(n))
        .map(|(role, label, b)| {
            let clip = texts.iter().find(|t| t.0 == label && t.1.intersects(t.2));
            let b = clip.map_or(b, |t| b.intersect(t.2));
            (role, label, b)
        })
        .collect();
    for (role, label, b) in nodes.iter().filter(|n| framed(n.0)) {
        for (s, t, clip) in &texts {
            let shown = t.intersect(*clip);
            if b.contains(shown.center())
                && t.intersects(*clip)
                && (shown.left() < b.left() - 1.0 || shown.right() > b.right() + 1.0)
            {
                offender(
                    out,
                    vis,
                    lang,
                    format!(
                        "text past its {role:?} « {label} »: « {s} » {:.0} px in {:.0}",
                        t.width(),
                        b.width()
                    ),
                );
            }
        }
    }
    // Widgets overlapping (not one inside the other).
    let interactive = |role: Role| {
        framed(role)
            || matches!(
                role,
                Role::TextInput | Role::MultilineTextInput | Role::Slider | Role::SpinButton
            )
    };
    let widgets: Vec<_> = nodes.iter().filter(|n| interactive(n.0)).collect();
    for (i, a) in widgets.iter().enumerate() {
        for b in &widgets[i + 1..] {
            let x = a.2.intersect(b.2);
            let nested = a.2.expand(1.0).contains_rect(b.2) || b.2.expand(1.0).contains_rect(a.2);
            // A selected tab covers its neighbours' edges (Windows').
            let tabs = a.0 == Role::Tab && b.0 == Role::Tab && x.width() <= 4.0;
            if x.width() > 1.0 && x.height() > 1.0 && !nested && !tabs {
                offender(
                    out,
                    vis,
                    lang,
                    format!("overlap: {:?} « {} » and {:?} « {} »", a.0, a.1, b.0, b.1),
                );
            }
        }
    }
    for (i, (s, a, ca)) in texts.iter().enumerate() {
        for (z, b, cb) in &texts[i + 1..] {
            // What is shown of each.
            let x = a.intersect(*ca).intersect(b.intersect(*cb));
            let same = s == z && (a.min - b.min).length() <= 1.5;
            if x.width() > 2.0 && x.height() > 2.0 && !same && a.intersects(scope) {
                offender(out, vis, lang, format!("text overlap: « {s} » and « {z} »"));
            }
        }
    }
    // A label in the other language.
    let (other, foreign): (&[&str], &str) = if fr {
        (ENGLISH, "English")
    } else {
        (FRENCH, "French")
    };
    // What is shown (accessibility names, such as egui's « Close window »,
    // are not).
    let labels = texts
        .iter()
        .filter(|t| t.1.intersects(scope) && t.1.intersects(t.2))
        .map(|t| t.0.as_str());
    for label in labels {
        let words = label.split(|c: char| !c.is_alphanumeric() && c != '\'');
        let hit = words
            .filter(|w| !FIXTURE.contains(w))
            .find(|w| other.contains(w) || (!fr && w.chars().any(|c| "éèêàùçôîÉ".contains(c))));
        if let Some(w) = hit {
            offender(
                out,
                vis,
                lang,
                format!("{foreign} word « {w} » in « {label} »"),
            );
        }
    }
    // Buttons of one row: one top, one height; OK before Cancel, as wide.
    let buttons: Vec<_> = nodes
        .iter()
        .filter(|n| n.0 == Role::Button && n.1.chars().count() > 1 && n.2.width() >= 40.0)
        .collect();
    for (i, a) in buttons.iter().enumerate() {
        for b in &buttons[i + 1..] {
            let row = (a.2.center().y - b.2.center().y).abs() < 6.0;
            if row
                && ((a.2.top() - b.2.top()).abs() > 0.5
                    || (a.2.height() - b.2.height()).abs() > 0.5)
            {
                offender(
                    out,
                    vis,
                    lang,
                    format!(
                        "button row not aligned: « {} » {:.0}+{:.0}, « {} » {:.0}+{:.0}",
                        a.1,
                        a.2.top(),
                        a.2.height(),
                        b.1,
                        b.2.top(),
                        b.2.height()
                    ),
                );
            }
        }
    }
    let cancel = if fr { "Annuler" } else { "Cancel" };
    for ok in buttons.iter().filter(|b| b.1 == "OK") {
        for c in buttons
            .iter()
            .filter(|b| b.1 == cancel && (b.2.center().y - ok.2.center().y).abs() < 6.0)
        {
            if c.2.left() < ok.2.left() {
                offender(out, vis, lang, "Cancel before OK".into());
            }
            if (c.2.width() - ok.2.width()).abs() > 0.5 {
                offender(
                    out,
                    vis,
                    lang,
                    format!(
                        "OK {:.0} px wide, {cancel} {:.0}",
                        ok.2.width(),
                        c.2.width()
                    ),
                );
            }
        }
    }
}

/// `docs/VISUAL.md` § Self-check: every dialog of [`WINDOWS`] (or
/// `$BASECRAFT_VIS`'s) opened in French then in English, checked by
/// itself, no FileMaker reference needed; the offenders are printed and
/// written to `target/visual/self-check.txt`. Every offender not listed
/// in [`SELF_CHECK_LEFT`] fails the test.
#[test]
#[ignore = "slow; cargo test -p basecraft --bin basecraft visual_self_check -- --ignored"]
fn visual_self_check() {
    use std::sync::{Arc, Mutex};
    let only = std::env::var("BASECRAFT_VIS").ok();
    let _ = prefs::get();
    let bytes = vis_file();
    let mut out = Vec::new();
    for fr in [true, false] {
        for vis in WINDOWS {
            let Crop::Area(id) = vis.crop else { continue };
            if only.as_deref().is_some_and(|o| o != vis.id) {
                continue;
            }
            i18n::set_french(Some(fr));
            let mut p = prefs::get();
            p.french = Some(fr);
            prefs::set(p);
            // An English pass of a row whose steps click French labels.
            let open = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                opened(vis, &bytes, None, 1.0)
            }));
            let Ok((mut h, _)) = open else {
                let lang = if fr { "fr" } else { "en" };
                offender(&mut out, vis.id, lang, "not opened".into());
                continue;
            };
            // The window's paint list at the end of the last pass.
            let kept = Arc::new(Mutex::new(egui::layers::GraphicLayers::default()));
            let k = kept.clone();
            h.ctx.on_end_pass(
                "self_check",
                Arc::new(move |ui| *k.lock().unwrap() = ui.ctx().graphics(Clone::clone)),
            );
            h.run_steps(1);
            let g = kept.lock().unwrap().clone();
            self_check(&h, vis.id, id(), &g, &mut out);
        }
    }
    i18n::set_french(Some(true));
    let text = out.join("\n");
    println!("{text}");
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/visual");
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("self-check.txt"), format!("{text}\n")).unwrap();
    // A window verified against FileMaker has FileMaker's own layout: what
    // the check finds there is the convention, not an offender.
    let tsv = include_str!("../../../docs/visual/windows.tsv");
    let verified = |o: &str| {
        let id = o.split(' ').next().unwrap_or_default();
        tsv.lines()
            .map(|l| l.split('\t').collect::<Vec<_>>())
            .any(|c| c[0] == id && c.get(4).is_some_and(|s| s.starts_with("verified")))
    };
    let new: Vec<_> = out
        .iter()
        .filter(|o| !verified(o) && !SELF_CHECK_LEFT.iter().any(|l| o.starts_with(l)))
        .collect();
    assert!(
        new.is_empty(),
        "{} offenders:\n{}",
        new.len(),
        new.iter()
            .map(|s| s.as_str())
            .collect::<Vec<_>>()
            .join("\n")
    );
}

/// Offenders left as they are (docs/VISUAL.md § Self-check 2026-12-15):
/// only a FileMaker reference can settle them. A prefix of the line.
const SELF_CHECK_LEFT: &[&str] = &[
    // The standard menus' and commands' names are FileMaker's French
    // ones (fmstore::menus), in the English interface too.
    "VIS-87c [en] French word",
    "VIS-89 [en] French word",
    "VIS-90 [en] French word",
    // 289 × 962 px, the Inspector's height: its own OS window on the
    // desktop, taller than the tests' 900 pt screen.
    "VIS-100 [fr] window does not fit",
    "VIS-100 [en] window does not fit",
];
