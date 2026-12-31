//! A tester's pie: « current record (delimited data) » in a German file,
//! four names from a text calculation, four values from a stored number
//! calculation, one per line (CHT-02 §2.7, CAL-02 §2.4).

#![allow(clippy::unwrap_used)]

use engine::Database;
use fmp12::File;
use fmp12::schema::DataType;
use fmp12::schema_edit::{Editor, FieldSpec, FieldType, RelationshipSpec, new_file_in};
use fmstore::charts::{Chart, ChartKind, ChartTheme, Settings, Source, X_DATA, Y_DATA};
use print::chart::{Data, Shape, data, shapes};

/// The file's names: its occurrences, all of the one table, and its fields.
struct Names {
    occurrences: Vec<(u32, String)>,
    fields: Vec<(u32, String)>,
}

impl fmp12::calc::Resolve for Names {
    fn occurrences(&self) -> Vec<(u32, String)> {
        self.occurrences.clone()
    }
    fn fields(&self, _: u32) -> Vec<(u32, String)> {
        self.fields.clone()
    }
}

struct Made {
    file: File,
    db: Database,
    names: Names,
    table: u32,
    /// The layout's occurrence, `R`, and `Rel`: every record, by `One`.
    to: u32,
    rel: u32,
}

const LINES: &str = "CH0 & ¶ & CH1 & ¶ & CH2 & ¶ & CH3";
const TITLES: &str = "\"Gewinn\" & ¶ & \"Selbst\" & ¶ & \"Waren\" & ¶ & \"Steuern\"";

/// `stored`: whether the calculations are.
fn made(stored: bool) -> Made {
    let new = new_file_in("R", calc::value::preset(25)).unwrap();
    let mut ed = Editor::open(&File::from_bytes(new).unwrap()).unwrap();
    let (table, to) = (ed.table_id("R").unwrap(), ed.occurrence_id("R").unwrap());
    let mut fields = vec![];
    let mut add = |ed: &mut Editor, name: &str, ty, formula: Option<&str>| {
        let mut spec = FieldSpec::new(name, ty);
        if let Some(f) = formula {
            spec.field_type = FieldType::Calculated {
                formula: f.into(),
                stored,
                context: None,
                skip_empty: true,
            };
        }
        let id = ed.add_field(table, &spec).unwrap();
        fields.push((id, name.to_string()));
        id
    };
    for i in 0..4 {
        add(&mut ed, &format!("v{i}"), DataType::Number, None);
    }
    for i in 0..4 {
        let round = format!("Round ( v{i} ; 2 )");
        add(&mut ed, &format!("CH{i}"), DataType::Number, Some(&round));
    }
    add(&mut ed, "Ergebnis", DataType::Text, Some(TITLES));
    add(&mut ed, "ChartText", DataType::Number, Some(LINES));
    add(&mut ed, "Dauer", DataType::Time, None);
    let one = add(&mut ed, "One", DataType::Number, None);
    let rel = ed.add_occurrence(table, "Rel").unwrap();
    ed.add_relationship(&RelationshipSpec::equal(to, one, rel, one))
        .unwrap();
    let file = File::from_bytes(ed.finish().unwrap()).unwrap();
    let db = Database::load(&file).unwrap();
    assert_eq!((db.locale.language, db.locale.decimal), (25, ','));
    let names = Names {
        occurrences: vec![(to, "R".into()), (rel, "Rel".into())],
        fields,
    };
    Made {
        file,
        db,
        names,
        table,
        to,
        rel,
    }
}

impl Made {
    fn set(&mut self, record: usize, values: &[(&str, &str)]) {
        for (name, v) in values {
            let f = self.names.fields.iter().find(|f| f.1 == *name).unwrap().0;
            self.db
                .set_values(self.table, record, &[(f, v.to_string())]);
        }
    }

    /// The pie of record `record`: its data and the number of its slices.
    fn pie(&self, source: Source, x: &str, y: &str, record: Option<usize>) -> (Data, usize) {
        let mut s = Settings::default_block(&ChartTheme::basecraft_default());
        s.set_kind(ChartKind::Pie).unwrap();
        s.set_source(source).unwrap();
        if source == Source::Related {
            s.set_related_table(Some(0x10_4000 | self.rel)).unwrap();
        }
        let b = fmstore::layouts::Bounds {
            top: 0.0,
            left: 0.0,
            bottom: 300.0,
            right: 400.0,
        };
        let mut c = Chart::new(b, s).unwrap();
        for (sub, v) in [(X_DATA, x), (Y_DATA, y)] {
            let k = fmp12::calc::compile(v, self.to, &self.names).unwrap();
            let (source, exec) = (k.tokens, k.compiled);
            c.set_calc(sub, Some(fmstore::scripts::Calc { source, exec }));
        }
        let set = engine::FoundSet {
            table: self.db.table_of(self.to).unwrap().id,
            records: &[0],
            sort: &[],
        };
        let d = data(&self.db, &c, self.to, set, record, &Default::default());
        let drawn = shapes(&c, &d, (0.0, 0.0, 400.0, 300.0));
        let slice = |s: &&Shape| matches!(s, Shape::Polygon { .. });
        let slices = drawn.iter().filter(slice).count();
        (d, slices)
    }
}

const NAMES: [&str; 4] = ["Gewinn", "Selbst", "Waren", "Steuern"];
const VALUES: [(&str, &str); 4] = [
    ("v0", "6,351"),
    ("v1", "4,2"),
    ("v2", "3,8"),
    ("v3", "1,44"),
];

#[test]
fn four_lines_with_decimal_commas_are_four_slices() {
    let mut m = made(true);
    let r = m.db.new_record(m.table).unwrap();
    m.set(r, &VALUES);
    let (d, slices) = m.pie(
        Source::CurrentRecord,
        "R::Ergebnis",
        "R::ChartText",
        Some(r),
    );
    assert_eq!(d.categories, NAMES);
    assert_eq!(d.series[0].1, [6.35, 4.2, 3.8, 1.44]);
    assert_eq!(slices, 4);
}

/// The same once the file is saved and opened again.
#[test]
fn four_slices_after_saving() {
    let mut m = made(true);
    let r = m.db.new_record(m.table).unwrap();
    m.set(r, &VALUES);
    m.db.commit_record(m.table, r);
    let saved = File::from_bytes(m.db.save(&m.file).unwrap()).unwrap();
    m.db = Database::load(&saved).unwrap();
    let (d, slices) = m.pie(
        Source::CurrentRecord,
        "R::Ergebnis",
        "R::ChartText",
        Some(0),
    );
    assert_eq!(d.series[0].1, [6.35, 4.2, 3.8, 1.44]);
    assert_eq!(slices, 4);
}

/// The same from calculations that are not stored: no record holds the text.
#[test]
fn four_slices_of_an_unstored_calculation() {
    let mut m = made(false);
    let r = m.db.new_record(m.table).unwrap();
    m.set(r, &VALUES);
    let x = "R::Ergebnis";
    let (d, slices) = m.pie(Source::CurrentRecord, x, "R::ChartText", Some(r));
    assert_eq!(d.categories, NAMES);
    assert_eq!(d.series[0].1, [6.35, 4.2, 3.8, 1.44]);
    assert_eq!(slices, 4);
}

/// Related records: numbers with a decimal comma, and times.
#[test]
fn related_values_are_not_their_digits() {
    let mut m = made(true);
    for (v, time) in [("3,5", "0:59:00"), ("12,75", "1:00:00")] {
        let r = m.db.new_record(m.table).unwrap();
        m.set(r, &[("One", "1"), ("v0", v), ("Dauer", time)]);
    }
    let y = |y| m.pie(Source::Related, "Rel::v0", y, Some(0));
    let (d, slices) = y("Rel::v0");
    assert_eq!((d.series[0].1.as_slice(), slices), (&[3.5, 12.75][..], 2));
    assert_eq!(d.categories, ["3,5", "12,75"]);
    assert_eq!(y("Rel::Dauer").0.series[0].1, [3540.0, 3600.0]);
}

/// What draws no slice at all: no value above zero in the slices' values.
#[test]
fn a_pie_without_a_number_has_no_slice() {
    let mut m = made(true);
    let r = m.db.new_record(m.table).unwrap();
    let (x, y) = ("R::Ergebnis", "R::ChartText");
    // A record whose inputs are still empty.
    assert_eq!(m.pie(Source::CurrentRecord, x, y, Some(r)).1, 0);
    m.set(r, &VALUES);
    assert_eq!(m.pie(Source::CurrentRecord, x, y, Some(r)).1, 4);
    // No current record; names and values the wrong way round; related
    // records when there are none.
    assert_eq!(m.pie(Source::CurrentRecord, x, y, None).1, 0);
    assert_eq!(m.pie(Source::CurrentRecord, y, x, Some(r)).1, 0);
    assert_eq!(m.pie(Source::Related, x, "Rel::ChartText", Some(r)).1, 0);
}
