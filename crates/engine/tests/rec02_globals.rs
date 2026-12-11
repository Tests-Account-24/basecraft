//! REC-02 §3 through BaseCraft's engine, on a copy of the `glb` file made
//! with Manage Database's calls (`add_field`, `add_occurrence`,
//! `add_relationship`): globals `gT`, `gN`, `gR` (3 repetitions), `gD`;
//! `kG` = `gT & "!"` asked stored; `kL` = `List ( H::t ) & "|" & Count
//! ( K::id )` with `H` (`fnd::gN = H::id`) and `K` (`fnd::id = K::gN`);
//! v1.1's `P` (`≠`) and `Q` (`<`). The values are set with
//! `Database::set_values`, found with `engine::find`, saved with
//! `Database::save` and read back with `fmstore` (the `t/08` dumps).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use engine::Database;
use fmp12::graph::JoinOp;
use fmp12::schema::DataType;
use fmp12::schema_edit::{FieldSpec, RelationshipSpec};

struct Glb {
    file: fmp12::File,
    db: Database,
    t: u32,
    fnd: u32,
}

fn global(name: &str, ty: DataType, reps: u16) -> FieldSpec {
    let mut f = FieldSpec::new(name, ty);
    f.storage.global = true;
    f.storage.repetitions = reps;
    f
}

impl Glb {
    fn new() -> Glb {
        let mut file =
            fmp12::File::from_bytes(fmp12::schema_edit::new_file("fnd").unwrap()).unwrap();
        let mut db = Database::load(&file).unwrap();
        let t = db.tables[0].id;
        let fnd = db.occurrences[0].id;
        let add = |db: &mut Database, file: &mut fmp12::File, spec: FieldSpec| {
            db.add_field(file, t, &spec).unwrap()
        };
        let id = add(&mut db, &mut file, FieldSpec::new("id", DataType::Number));
        let txt = add(&mut db, &mut file, FieldSpec::new("t", DataType::Text));
        add(&mut db, &mut file, global("gT", DataType::Text, 1));
        let gn = add(&mut db, &mut file, global("gN", DataType::Number, 1));
        add(&mut db, &mut file, global("gR", DataType::Text, 3));
        add(&mut db, &mut file, global("gD", DataType::Date, 1));
        for (name, op) in [
            ("H", JoinOp::Equal),
            ("K", JoinOp::Equal),
            ("P", JoinOp::NotEqual),
            ("Q", JoinOp::Less),
        ] {
            let to = db.add_occurrence(&mut file, t, name).unwrap();
            let mut rel = match name {
                "H" => RelationshipSpec::equal(fnd, gn, to, id),
                _ => RelationshipSpec::equal(fnd, id, to, gn),
            };
            rel.predicates[0].op = op;
            db.add_relationship(&mut file, &rel).unwrap();
        }
        add(
            &mut db,
            &mut file,
            FieldSpec::calculated("kG", DataType::Text, "gT & \"!\""),
        );
        add(
            &mut db,
            &mut file,
            FieldSpec::calculated(
                "kL",
                DataType::Text,
                "List ( H::t ) & \"|\" & Count ( K::id )",
            ),
        );
        add(
            &mut db,
            &mut file,
            FieldSpec::calculated(
                "kM",
                DataType::Text,
                "Count ( P::id ) & \"|\" & Count ( Q::id )",
            ),
        );
        for i in 1..=50 {
            let r = db.new_record(t).unwrap();
            let name = match i {
                3 => "jean-pierre Martin".to_string(),
                5 => "marié".to_string(),
                _ => format!("n{i}"),
            };
            db.set_values(t, r, &[(id, i.to_string()), (txt, name)]);
        }
        Glb { file, db, t, fnd }
    }

    fn f(&self, name: &str) -> u32 {
        self.db
            .table(self.t)
            .unwrap()
            .field_by_name(name)
            .unwrap()
            .id
    }

    /// `gT=|gN=|gR=a,b,c|gD=|kG=|kL=` from record `r`.
    fn probe(&self, r: usize) -> String {
        let v = |n: &str| self.db.value(self.t, r, self.f(n)).to_text();
        let reps: Vec<String> = (1..=3)
            .map(|i| self.db.value_rep(self.t, r, self.f("gR"), i).to_text())
            .collect();
        format!(
            "gT={}|gN={}|gR={}|gD={}|kG={}|kL={}",
            v("gT"),
            v("gN"),
            reps.join(","),
            // The text as typed, as the Data Viewer shows it.
            self.db
                .table(self.t)
                .unwrap()
                .raw(r, self.f("gD"))
                .cloned()
                .unwrap_or_default(),
            v("kG"),
            v("kL")
        )
    }

    /// A new record; its `id` is filled as in `fnd5` (Count ( K::id )).
    fn new_record(&mut self) -> usize {
        let r = self.db.new_record(self.t).unwrap();
        let n = self.db.tables[0].records.len();
        self.set(r, "id", 1, &n.to_string());
        r
    }

    fn set(&mut self, r: usize, name: &str, rep: u32, text: &str) {
        let key = engine::rep_key(self.f(name), rep);
        self.db.set_values(self.t, r, &[(key, text.into())]);
    }

    /// `Database::save`, then the globals `t/08` holds, as `field[ rep]=text`.
    fn dump(&self) -> (fmp12::File, String) {
        let out = self.db.save(&self.file).unwrap();
        let g = fmstore::records::read_globals(&out, self.t).unwrap();
        let mut keys = Vec::new();
        for (f, reps) in &g.fields {
            for (r, text) in reps {
                let name = &self
                    .db
                    .table(self.t)
                    .unwrap()
                    .field(u32::from(*f))
                    .unwrap()
                    .name;
                keys.push(match r {
                    1 => format!("{name}={text}"),
                    _ => format!("{name} {r}={text}"),
                });
            }
        }
        (fmp12::File::from_bytes(out).unwrap(), keys.join(","))
    }
}

/// REC-02 v1.2 J01: Manage Database leaves « Ne pas évaluer si toutes
/// les rubriques référencées sont vides » unchecked on `kG`, and with it
/// unchecked `gT & "!"` reads `!` when `gT` is empty (G01 and P02 were
/// read with the option checked).
fn unchecked(spec: &str) -> String {
    spec.replace("kG=|", "kG=!|")
}

#[test]
fn rec02_vectors() {
    let mut g = Glb::new();
    let empty = "gT=|gN=|gR=,,|gD=|kG=|kL=|50";
    assert_eq!(g.probe(10), unchecked(empty), "G01");
    assert_eq!(g.dump().1, "", "glb_a");
    g.set(0, "gT", 1, "alpha");
    assert_eq!(g.probe(0), "gT=alpha|gN=|gR=,,|gD=|kG=alpha!|kL=|50", "G03");
    // The record does not change: no modification, nothing stored for it.
    assert!(!g.db.tables[0].records[0].values.contains_key(&g.f("gT")));
    assert_eq!(g.probe(6), "gT=alpha|gN=|gR=,,|gD=|kG=alpha!|kL=|50", "G05");
    g.set(6, "gN", 1, "3");
    assert_eq!(
        g.probe(6),
        "gT=alpha|gN=3|gR=,,|gD=|kG=alpha!|kL=jean-pierre Martin|50",
        "G07"
    );
    g.set(6, "gD", 1, "05/03/2026");
    for (i, v) in ["r1", "r2", "r3"].iter().enumerate() {
        g.set(6, "gR", i as u32 + 1, v);
    }
    let full = "gT=alpha|gN=3|gR=r1,r2,r3|gD=05/03/2026|kG=alpha!|kL=jean-pierre Martin";
    assert_eq!(g.probe(6), format!("{full}|50"), "G13");
    let r = g.new_record();
    assert_eq!(g.probe(r), format!("{full}|51"), "G14");
    g.set(6, "t", 1, "zz");
    assert_eq!(g.probe(6), format!("{full}|51"), "G18");
    g.set(1, "gT", 1, "beta");
    assert_eq!(
        g.probe(r),
        "gT=beta|gN=3|gR=r1,r2,r3|gD=05/03/2026|kG=beta!|kL=jean-pierre Martin|51",
        "G20"
    );
    let r = g.new_record();
    let g21 = "gT=beta|gN=3|gR=r1,r2,r3|gD=05/03/2026|kG=beta!|kL=jean-pierre Martin|52";
    assert_eq!(g.probe(r), g21, "G21b");
    // G22: a criterion in a global does not count: an empty request.
    let find = engine::find_from(
        &g.db,
        g.fnd,
        &[engine::Request {
            criteria: vec![(g.f("gT"), "alpha".into())],
            omit: false,
        }],
    );
    assert_eq!(find, Err(engine::fmfind::FindError::EmptyRequest), "G22");
    assert_eq!(g.probe(r), g21, "G23");
    // glb_b, then P01: closed and reopened.
    let (file, keys) = g.dump();
    assert_eq!(
        keys, "gT=beta,gN=3,gR=r1,gR 2=r2,gR 3=r3,gD=05/03/2026",
        "glb_b"
    );
    g.db = Database::load(&file).unwrap();
    g.file = file;
    assert_eq!(g.probe(51), g21, "P01");
    g.set(51, "gT", 1, "");
    assert_eq!(
        g.probe(51),
        unchecked("gT=|gN=3|gR=r1,r2,r3|gD=05/03/2026|kG=|kL=jean-pierre Martin|52"),
        "P02"
    );
    g.set(51, "gR", 2, "");
    assert!(g.probe(51).contains("|gR=r1,,r3|"), "P04");
    assert_eq!(g.dump().1, "gN=3,gR=r1,gR 3=r3,gD=05/03/2026", "glb_c");
}

/// §2.4: `kG`, asked stored, is unstored (W4 `0002`) because it uses a
/// global; `kL` is unstored like any related calculation.
#[test]
fn rec02_calculation_on_a_global_is_unstored() {
    let g = Glb::new();
    let tb = g.db.table(g.t).unwrap();
    let w4 = |n: &str| {
        let o = &tb.field_by_name(n).unwrap().def.options;
        u16::from_be_bytes([o[8], o[9]])
    };
    assert_eq!(w4("gT") & 0x0001, 0x0001);
    assert_eq!(w4("kG") & 0x0002, 0x0002, "kG");
    // No record holds a value of it once saved.
    let out = fmp12::File::from_bytes(g.db.save(&g.file).unwrap()).unwrap();
    let db = Database::load(&out).unwrap();
    let kg = g.f("kG");
    assert!(
        db.tables[0]
            .records
            .iter()
            .all(|r| !r.values.contains_key(&kg))
    );
}

/// v1.1 H03–H11: a global on the target side relates every record, with
/// `=`, `≠` and `<`, whatever its value.
#[test]
fn rec02_global_on_the_target_side() {
    let mut g = Glb::new();
    let km = |g: &Glb| g.db.value(g.t, 6, g.f("kM")).to_text();
    assert_eq!(km(&g), "50|50");
    g.set(6, "gN", 1, "3");
    assert_eq!(km(&g), "50|50", "H03");
    g.set(6, "gN", 1, "5");
    assert_eq!(g.db.value(g.t, 6, g.f("kL")).to_text(), "marié|50", "H08");
    g.set(6, "gN", 1, "");
    assert_eq!(km(&g), "50|50", "H11");
    assert_eq!(g.db.value(g.t, 6, g.f("kL")).to_text(), "|50", "H11");
}

/// v1.1 H05–H07, v1.2 J07–J09: while the app holds a global being typed
/// (`Table::held_globals`), relationships keep its value from before; the
/// field exited, they follow the new one. Reads of the field itself see
/// the new value at once.
#[test]
fn rec02_held_global_while_typing() {
    let mut g = Glb::new();
    g.set(6, "gN", 1, "3");
    let kl = |g: &Glb| g.db.value(g.t, 6, g.f("kL")).to_text();
    assert_eq!(kl(&g), "jean-pierre Martin|50");
    let gn = g.f("gN");
    g.db.tables[0].held_globals.insert(gn, "3".into());
    g.set(6, "gN", 1, "5");
    assert_eq!(g.db.value(g.t, 6, gn).to_text(), "5");
    assert_eq!(kl(&g), "jean-pierre Martin|50", "H05, H06: the old value");
    g.db.tables[0].held_globals.clear();
    assert_eq!(kl(&g), "marié|50", "H07: exited");
}

/// v1.3 K01–K06: `kU` = `t & "zz"`, unstored, with « Ne pas évaluer si
/// toutes les rubriques référencées sont vides » (W5 `0020`), beside
/// `kU0` without it: where `t` is empty, `kU` has no value in every
/// context.
#[test]
fn rec02_do_not_evaluate_if_all_empty() {
    use fmp12::schema_edit::FieldType;
    let mut g = Glb::new();
    for name in ["kU", "kU0"] {
        let spec = FieldSpec {
            field_type: FieldType::Calculated {
                formula: "t & \"zz\"".into(),
                stored: false,
                context: None,
                skip_empty: false,
            },
            ..FieldSpec::new(name, DataType::Text)
        };
        g.db.add_field(&mut g.file, g.t, &spec).unwrap();
    }
    let ku = g.f("kU");
    let f = g.db.tables[0]
        .fields
        .iter_mut()
        .find(|f| f.id == ku)
        .unwrap();
    f.def.options[11] |= 0x20;
    assert!(f.def.store_options().skip_if_refs_empty());
    g.db.recalc = Default::default();
    // Records 1 and 2 with `t` empty.
    for r in [0, 1] {
        g.set(r, "t", 1, "");
    }
    let to = g.fnd;
    let eval = |g: &Glb, r: usize, src: &str| g.db.eval_source(src, g.t, to, Some(r)).to_text();
    let k01 = "kU & \"|\" & kU0 & \"|\" & Length ( kU ) & \"|\" & IsEmpty ( kU ) & \"|\" & GetField ( \"fnd::kU\" ) & \"|\" & Evaluate ( \"fnd::kU\" )";
    assert_eq!(eval(&g, 0, k01), "|zz|0|1||", "K01");
    assert_eq!(eval(&g, 3, "kU"), "n4zz");
    let find = |g: &Glb, f: u32, q: &str| -> Vec<usize> {
        let req = engine::Request {
            criteria: vec![(f, q.into())],
            omit: false,
        };
        engine::find_from(&g.db, to, &[req]).unwrap_or_default()
    };
    assert!(find(&g, ku, "==zz").is_empty(), "K02");
    assert_eq!(find(&g, ku, "="), [0, 1], "K03");
    assert_eq!(find(&g, g.f("kU0"), "==zz"), [0, 1], "K04");
    assert!(find(&g, g.f("kU0"), "=").is_empty(), "K04");
    let mut all: Vec<usize> = (2..50).chain([0, 1]).collect();
    engine::sort(&g.db, g.t, &mut all, &[(ku, engine::Order::Ascending)]);
    assert_eq!(all[..2], [0, 1], "K05");
    let sql = |q: &str| eval(&g, 0, &format!("ExecuteSQL ( \"{q}\" ; \"\" ; \"\" )"));
    assert_eq!(
        [
            sql("SELECT COUNT(*) FROM fnd WHERE kU IS NULL"),
            sql("SELECT COUNT(*) FROM fnd WHERE kU0 IS NULL"),
            sql("SELECT COUNT(*) FROM fnd WHERE kU = 'zz'"),
            sql("SELECT COUNT(*) FROM fnd WHERE kU0 = 'zz'"),
        ],
        ["2", "0", "0", "2"],
        "K06"
    );
}
