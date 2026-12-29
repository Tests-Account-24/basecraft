//! What a field keeps and what follows it: results in the field's type
//! (CAL-02 §2.10), number fields' typed text (REC-06 §2.4), auto-enter
//! calculations and lookups in chain, import between FileMaker files.
//! Every case runs in an English and, where values are written, in a
//! French file (D/M/Y, decimal comma).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use engine::import::{Mapping, Mode, Options, fmp12_source, import};
use engine::replace::{ReplaceWith, replace_field_contents};
use engine::{Database, rep_key};
use fmp12::schema::{DataType, DateOrder, Locale, Lookup, NoMatch};
use fmp12::schema_edit::{FieldSpec, FieldType, RelationshipSpec};

fn french() -> Locale {
    Locale {
        language: 24,
        date_order: DateOrder::Dmy,
        decimal: ',',
        list_separator: ';',
        thousands: '\u{A0}',
        am: String::new(),
        pm: String::new(),
        ..Locale::default()
    }
}

fn new_file() -> (fmp12::File, Database, u32) {
    let file = fmp12::File::from_bytes(fmp12::schema_edit::new_file("Values").unwrap()).unwrap();
    let db = Database::load(&file).unwrap();
    let t = db.tables[0].id;
    (file, db, t)
}

fn add(db: &mut Database, file: &mut fmp12::File, t: u32, specs: &[FieldSpec]) -> Vec<u32> {
    let mut add = |s| db.add_field(file, t, s).unwrap();
    specs.iter().map(&mut add).collect()
}

fn raw(db: &Database, t: u32, r: usize, f: u32) -> String {
    let t = db.table(t).unwrap();
    t.raw(r, f).cloned().unwrap_or_default()
}

fn auto(name: &str, dt: DataType, calc: &str, replace: bool) -> FieldSpec {
    let mut s = FieldSpec::new(name, dt);
    s.auto_enter.calculation = Some(calc.into());
    s.auto_enter.replace_existing = replace;
    s
}

fn reps(name: &str, dt: DataType, n: u16) -> FieldSpec {
    let mut s = FieldSpec::new(name, dt);
    s.storage.repetitions = n;
    s
}

fn unstored(name: &str, dt: DataType, calc: &str) -> FieldSpec {
    let mut s = FieldSpec::calculated(name, dt, calc);
    if let FieldType::Calculated { stored, .. } = &mut s.field_type {
        *stored = false;
    }
    s
}

/// A result takes the type of its field: stored and unstored
/// calculations, auto-enter, Set Field's `store_value`, Replace.
#[test]
fn results_take_the_type_of_their_field() {
    for (loc, day, pay) in [
        (Locale::default(), "12/28/2026", "8:00:00"),
        (french(), "28/12/2026", "08:00:00"),
    ] {
        let fr = loc.decimal == ',';
        let (mut file, mut db, t) = new_file();
        let mut specs = vec![
            FieldSpec::new("Start", DataType::Time),
            FieldSpec::new("End", DataType::Time),
            FieldSpec::new("Day", DataType::Date),
            FieldSpec::new("Hours", DataType::Number),
        ];
        let calcs = [
            ("Duration", DataType::Number, "End - Start"),
            ("Pay", DataType::Time, "Hours * 3600"),
            ("DayNo", DataType::Number, "Day"),
            ("Next", DataType::Date, "GetAsNumber ( Day )"),
            ("Half", DataType::Text, "Hours + 1 / 2"),
            ("Bad", DataType::Date, "\"abc\""),
        ];
        specs.extend(calcs.map(|(n, d, c)| FieldSpec::calculated(n, d, c)));
        specs.extend(calcs.map(|(n, d, c)| unstored(&format!("u{n}"), d, c)));
        specs.push(auto("aDay", DataType::Number, "Day", true));
        specs.push(FieldSpec::new("Free", DataType::Number));
        let f = add(&mut db, &mut file, t, &specs);
        db.locale = loc;
        let r = db.new_record(t).unwrap();
        let set = [
            (f[0], "9:00:00".to_string()),
            (f[1], "10:00:00".into()),
            (f[2], day.into()),
            (f[3], "8".into()),
        ];
        db.set_values(t, r, &set);
        let n = calc::value::day_number(2026, 12, 28).to_string();
        for at in [4, 10] {
            let v = |i: usize| db.value(t, r, f[at + i]).to_text();
            assert_eq!(v(0), "3600", "{at}");
            assert_eq!(v(1), "8:00:00", "{at}");
            assert_eq!(v(2), n, "{at}");
            assert_eq!(v(3), "12/28/2026", "{at}");
            assert_eq!(v(4), if fr { "8,5" } else { "8.5" }, "{at}");
            assert_eq!(v(5), "?", "{at}");
        }
        assert_eq!(raw(&db, t, r, f[4]), "3600");
        assert_eq!(raw(&db, t, r, f[5]), pay);
        assert_eq!(raw(&db, t, r, f[7]), day);
        assert_eq!(raw(&db, t, r, f[16]), n);
        // Set Field and Replace Field Contents.
        let date = db.value(t, r, f[2]);
        assert_eq!(db.store_value(t, f[17], &date), n);
        assert_eq!(db.store_value(t, f[2], &calc::Value::text(day)), day);
        assert_eq!(
            db.store_value(t, f[17], &calc::Value::text("001.50 kg")),
            "001.50 kg"
        );
        let with = ReplaceWith::Calc {
            source: "Day".into(),
            to: 0,
        };
        replace_field_contents(&mut db, t, &[r], f[17], &with, true).unwrap();
        assert_eq!(raw(&db, t, r, f[17]), n);
    }
}

/// A default auto-enter calculation waits for a field it reads to have a
/// value; one that reads none is evaluated at once.
#[test]
fn auto_enter_waits_for_its_fields() {
    for (loc, given, due) in [
        (Locale::default(), "12/1/2026", "12/31/2026"),
        (french(), "01/12/2026", "31/12/2026"),
    ] {
        let (mut file, mut db, t) = new_file();
        let mut always = auto("Always", DataType::Text, "\"<\" & Day & \">\"", false);
        always.auto_enter.always_evaluate = true;
        let f = add(
            &mut db,
            &mut file,
            t,
            &[
                FieldSpec::new("Day", DataType::Date),
                auto("Due", DataType::Date, "Day + 30", false),
                auto("Uid", DataType::Text, "\"u\" & 1", false),
                always,
            ],
        );
        db.locale = loc;
        let r = db.new_record(t).unwrap();
        assert_eq!(raw(&db, t, r, f[1]), "");
        assert_eq!(raw(&db, t, r, f[2]), "u1");
        assert_eq!(raw(&db, t, r, f[3]), "<>");
        db.set_values(t, r, &[(f[0], given.into())]);
        assert_eq!(raw(&db, t, r, f[1]), due);
    }
}

/// SCH-03 v1.5 §2.9: `Nom`, then `uR` `uK` `iR` `iK` `tR` `tK` `nR` `nK`
/// `gR` `gK` (R replaces the existing value, K does not) and `nA` (R,
/// always evaluated), then `more`.
fn du(more: &[FieldSpec]) -> (Database, u32, Vec<u32>) {
    let (mut file, mut db, t) = new_file();
    let mut specs = vec![FieldSpec::new("Nom", DataType::Text)];
    for (n, c) in [
        ("u", "Get ( UUID )"),
        ("i", "If ( IsEmpty ( Self ) ; Get ( UUID ) ; Self )"),
        ("t", "Trim ( Self )"),
        ("n", "Nom & \"|x\""),
        ("g", "Get ( RecordID )"),
    ] {
        for (k, replace) in [("R", true), ("K", false)] {
            specs.push(auto(&format!("{n}{k}"), DataType::Text, c, replace));
        }
    }
    let mut na = auto("nA", DataType::Text, "Nom & \"|x\"", true);
    na.auto_enter.always_evaluate = true;
    specs.push(na);
    specs.extend_from_slice(more);
    let f = add(&mut db, &mut file, t, &specs);
    (db, t, f)
}

/// O56, O57: on a duplicate, what replaces the existing value is evaluated
/// on the copied values, the rest is the original's.
#[test]
fn o56_o57_auto_enter_calculations_on_a_duplicate() {
    let (mut db, t, f) = du(&[]);
    let r = db.new_record(t).unwrap();
    let id = |db: &Database, r: usize| db.table(t).unwrap().records[r].id.to_string();
    db.set_values(t, r, &[(f[0], "A".into())]);
    for (i, v) in [(3, "keep"), (4, "keep"), (5, "  ab  "), (6, "  ab  ")] {
        db.set_values(t, r, &[(f[i], v.into())]);
    }
    let c = db.duplicate_record(t, r).unwrap();
    let of = |db: &Database, r: usize| f.iter().map(|f| raw(db, t, r, *f)).collect::<Vec<_>>();
    let (was, is) = (of(&db, r), of(&db, c));
    assert!(!is[1].is_empty() && is[1] != was[1]);
    assert_eq!(is[2], was[2]);
    let own = id(&db, c);
    let want = [
        "keep",
        "keep",
        "ab",
        "  ab  ",
        "A|x",
        "A|x",
        &own,
        &id(&db, r),
        "A|x",
    ];
    assert_eq!(is[3..], want);
    // O57: the UUIDs of the creation.
    let r = db.new_record(t).unwrap();
    db.set_values(t, r, &[(f[0], "B".into())]);
    let c = db.duplicate_record(t, r).unwrap();
    let (was, is) = (of(&db, r), of(&db, c));
    assert!(!was[3].is_empty() && !was[4].is_empty());
    assert_eq!(is[2..5], was[2..5]);
    assert!(is[1] != was[1]);
    assert_eq!(is[9..11], [id(&db, c), id(&db, r)]);
}

/// O58 to O60: `Nom` emptied, set again, and the duplicate in between.
#[test]
fn o58_o60_the_referenced_field_becomes_empty() {
    let (mut db, t, f) = du(&[]);
    let r = db.new_record(t).unwrap();
    let n = |db: &Database, r| [7, 8, 11].map(|i| raw(db, t, r, f[i]));
    db.set_values(t, r, &[(f[0], "C".into())]);
    db.set_values(t, r, &[(f[0], String::new())]);
    assert_eq!(n(&db, r), ["", "C|x", "|x"], "O58");
    let c = db.duplicate_record(t, r).unwrap();
    assert_eq!(n(&db, c), ["", "C|x", "|x"], "O60");
    db.set_values(t, r, &[(f[0], "D".into())]);
    assert_eq!(n(&db, r), ["D|x", "C|x", "D|x"], "O59");
}

/// Nothing but a field that becomes empty empties another: not one that
/// was empty, nor a later repetition, nor a value given with it, nor (🔸)
/// a calculation on `Self`.
#[test]
fn a_typed_value_is_not_emptied() {
    let (mut db, t, f) = du(&[
        auto(
            "Kept",
            DataType::Text,
            "If ( IsEmpty ( Nom ) ; Self ; Nom )",
            true,
        ),
        FieldSpec::new("Suite", DataType::Text),
        auto("Two", DataType::Text, "Nom & Suite", true),
    ]);
    let r = db.new_record(t).unwrap();
    let set = |db: &mut Database, v: &[(u32, &str)]| {
        let v: Vec<_> = v.iter().map(|(k, v)| (*k, v.to_string())).collect();
        db.set_values(t, r, &v);
    };
    set(&mut db, &[(f[7], "typed")]);
    set(&mut db, &[(f[0], "")]);
    set(&mut db, &[(rep_key(f[0], 2), "x")]);
    set(&mut db, &[(rep_key(f[0], 2), "")]);
    assert_eq!(raw(&db, t, r, f[7]), "typed");
    // The copy keeps it too.
    let c = db.duplicate_record(t, r).unwrap();
    assert_eq!(raw(&db, t, c, f[7]), "typed");
    set(&mut db, &[(f[0], "C"), (f[13], "o")]);
    assert_eq!(raw(&db, t, r, f[14]), "Co");
    set(&mut db, &[(f[0], ""), (f[7], "given")]);
    assert_eq!(raw(&db, t, r, f[7]), "given");
    assert_eq!(raw(&db, t, r, f[12]), "C");
    // Not all of them are empty, then they are.
    assert_eq!(raw(&db, t, r, f[14]), "o");
    set(&mut db, &[(f[13], "")]);
    assert_eq!(raw(&db, t, r, f[14]), "");
}

/// An import that empties a field follows the rule; one that maps a field
/// already empty empties nothing, except the value imported with it into the
/// calculated field, in a new record too (SCH-03 v1.6.1 §2.10).
#[test]
fn import_empties_only_what_follows_an_emptied_field() {
    let (mut db, t, f) = du(&[FieldSpec::new("No", DataType::Text)]);
    for (no, nom, n) in [("1", "C", None), ("2", "", Some("typed")), ("3", "C", None)] {
        let r = db.new_record(t).unwrap();
        db.set_values(t, r, &[(f[12], no.into()), (f[0], nom.into())]);
        if let Some(n) = n {
            db.set_values(t, r, &[(f[7], n.into())]);
        }
    }
    let row = |v: &[&str]| v.iter().map(|s| s.to_string()).collect::<Vec<_>>();
    let mut go = |found: &[usize], rows| {
        let o = Options {
            first_row_names: true,
            auto_enter: true,
            mode: Mode::Update {
                match_fields: vec!["No".into()],
                add_remaining: true,
            },
            ..Default::default()
        };
        import(&mut db, t, found, rows, &o).unwrap();
    };
    let rows = vec![
        row(&["No", "Nom"]),
        row(&["1", ""]),
        row(&["2", ""]),
        row(&["4", ""]),
    ];
    go(&[0, 1], rows);
    go(
        &[2],
        vec![
            row(&["No", "Nom", "nR"]),
            row(&["3", "", "mapped"]),
            row(&["5", "", "mapped"]),
        ],
    );
    go(
        &[1],
        vec![row(&["No", "Nom", "nK"]), row(&["2", "", "kept"])],
    );
    let got: Vec<_> = (0..5)
        .map(|r| [7, 8].map(|i| raw(&db, t, r, f[i])))
        .collect();
    assert_eq!(
        got,
        [
            ["", "C|x"],
            ["typed", "kept"],
            ["", "C|x"],
            ["", ""],
            ["", ""]
        ]
    );
}

/// A new record checked before its commit, then reverted, was not visited:
/// the last one edited still gives its value (SCH-03 v1.7 §2.11). Of its
/// serials on commit only the refused one is used up (REC-06 §2.1).
#[test]
fn a_refused_commit_visits_nothing() {
    use engine::When::Commit;
    let (mut file, mut db, t) = new_file();
    let mut lv = FieldSpec::new("lv", DataType::Text);
    lv.auto_enter.last_visited = true;
    let serial = |n: &str, unique| {
        let mut s = FieldSpec::new(n, DataType::Number);
        s.auto_enter.serial = Some("1".into());
        s.auto_enter.serial_on_commit = true;
        s.validation.unique = unique;
        s
    };
    let specs = [lv, serial("Free", false), serial("Taken", true)];
    let f = add(&mut db, &mut file, t, &specs);
    let r = db.new_record(t).unwrap();
    db.set_values(t, r, &[(f[0], "a1".into()), (f[2], "1".into())]);
    db.commit_record(t, r);
    let r = db.new_record(t).unwrap();
    assert_eq!(raw(&db, t, r, f[0]), "a1");
    assert_eq!(db.validate_commit(t, r, true, true).len(), 1);
    let next = |db: &Database| {
        [1, 2].map(|i| {
            db.table(t)
                .unwrap()
                .field(f[i])
                .unwrap()
                .def
                .serial_next
                .clone()
        })
    };
    db.drop_new(t, r);
    let r = db.new_record(t).unwrap();
    assert_eq!(raw(&db, t, r, f[0]), "a1", "the last one edited");
    assert_eq!(next(&db), ["1", "2"]);
    assert!(db.validate_commit(t, r, true, true).is_empty());
    db.assign_serials(t, r, Commit);
    assert_eq!([1, 2].map(|i| raw(&db, t, r, f[i])), ["1", "2"]);
}

/// A refused import row gives back the numbers that were not refused.
#[test]
fn a_refused_row_uses_up_only_the_refused_number() {
    let (mut file, mut db, t) = new_file();
    let serial = |n: &str, unique| {
        let mut s = FieldSpec::new(n, DataType::Number);
        s.auto_enter.serial = Some("1".into());
        s.auto_enter.serial_on_commit = true;
        s.validation.unique = unique;
        s.validation.always = unique;
        s
    };
    let specs = [
        FieldSpec::new("Nom", DataType::Text),
        serial("Free", false),
        serial("Taken", true),
    ];
    let f = add(&mut db, &mut file, t, &specs);
    let r = db.new_record(t).unwrap();
    db.set_values(t, r, &[(f[2], "1".into())]);
    let o = Options {
        mapping: Mapping::ByOrder(vec!["Nom".into()]),
        auto_enter: true,
        ..Default::default()
    };
    let rows = vec![vec!["a".to_string()], vec!["b".into()]];
    let rep = import(&mut db, t, &[], rows, &o).unwrap();
    assert_eq!((rep.added.len(), rep.skipped), (1, 1));
    assert_eq!([0, 1, 2].map(|i| raw(&db, t, 1, f[i])), ["b", "1", "2"]);
}

/// The copy's own serial number, the kept lookup and « Data » values, and
/// what reads the new number: with « replace » only.
#[test]
fn a_duplicate_has_its_own_serial() {
    let serial = |n: &str| {
        let mut s = FieldSpec::new(n, DataType::Text);
        s.auto_enter.serial = Some("1".into());
        s
    };
    let mut code = serial("Code");
    code.auto_enter.calculation = Some("\"INV-\" & Self".into());
    code.auto_enter.replace_existing = true;
    let mut once = serial("Once");
    once.auto_enter.calculation = Some("\"K-\" & Self".into());
    let (mut file, mut db, t) = new_file();
    let mut specs = vec![serial("Id"), code, once];
    specs.push(auto("cR", DataType::Text, "\"C\" & Id", true));
    specs.push(auto("cK", DataType::Text, "\"C\" & Id", false));
    let f = add(&mut db, &mut file, t, &specs);
    let r = db.new_record(t).unwrap();
    let of = |db: &Database, r: usize| f.iter().map(|f| raw(db, t, r, *f)).collect::<Vec<_>>();
    assert_eq!(of(&db, r), ["1", "INV-1", "K-1", "C1", "C1"]);
    let c = db.duplicate_record(t, r).unwrap();
    assert_eq!(of(&db, c), ["2", "INV-2", "K-2", "C2", "C1"]);
    // Lines: the copied price stays when the product's has changed.
    let mut s = lines(Locale::default());
    let (t, l) = (s.lines, s.l.clone());
    let r = s.db.new_record(t).unwrap();
    s.db.set_values(t, r, &[(l[1], "2".into()), (l[0], "1".into())]);
    s.db.set_values(s.products, 0, &[(s.p[1], "99".into())]);
    let c = s.db.duplicate_record(t, r).unwrap();
    assert_eq!([l[3], l[2]].map(|f| raw(&s.db, t, c, f)), ["10", "20"]);
    // A price emptied empties what reads only it.
    let only = auto("Double", DataType::Number, "Price * 2", true);
    let only = s.db.add_field(&mut s.file, t, &only).unwrap();
    s.db.set_values(t, r, &[(l[3], "10".into())]);
    assert_eq!(raw(&s.db, t, r, only), "20");
    s.db.set_values(t, r, &[(l[3], String::new())]);
    assert_eq!(raw(&s.db, t, r, only), "");
}

/// Products (Id, Price, Region, Photo) and Regions (Id, Rate), looked up
/// from Lines.
struct Lines {
    file: fmp12::File,
    db: Database,
    products: u32,
    lines: u32,
    /// Products: Id, Price, Region, Photo.
    p: Vec<u32>,
    /// Lines: Product, Qty, Total, Price, Region, Rate, Photo, Id.
    l: Vec<u32>,
}

fn lines(loc: Locale) -> Lines {
    let (mut file, mut db, products) = new_file();
    let num = |n: &str| FieldSpec::new(n, DataType::Number);
    let p = add(
        &mut db,
        &mut file,
        products,
        &[
            num("Id"),
            num("Price"),
            num("Region"),
            FieldSpec::new("Photo", DataType::Container),
        ],
    );
    let regions = db.add_table(&mut file, "Regions").unwrap();
    let g = add(&mut db, &mut file, regions, &[num("Id"), num("Rate")]);
    let lines = db.add_table(&mut file, "Lines").unwrap();
    // Total comes before what it reads, Rate before its key.
    let mut l = add(
        &mut db,
        &mut file,
        lines,
        &[num("Product"), num("Qty"), num("Total")],
    );
    let to = |db: &Database, t: u32| {
        let o = db.occurrences.iter().find(|o| o.base_table == t);
        o.unwrap().id
    };
    let (pto, gto, lto) = (to(&db, products), to(&db, regions), to(&db, lines));
    let look = |n: &str, dt, from, field| {
        let mut s = FieldSpec::new(n, dt);
        s.auto_enter.lookup = Some(Lookup {
            context: lto,
            from,
            field,
            no_match: NoMatch::DontCopy,
            copy_empty: false,
        });
        s
    };
    let rel = RelationshipSpec::equal(lto, l[0], pto, p[0]);
    db.add_relationship(&mut file, &rel).unwrap();
    let price = look("Price", DataType::Number, pto, p[1]);
    let region = look("Region", DataType::Number, pto, p[2]);
    l.extend(add(&mut db, &mut file, lines, &[price, region]));
    let total = auto("Total", DataType::Number, "Qty * Price", true);
    db.set_field(&mut file, lines, l[2], &total).unwrap();
    let rel = RelationshipSpec::equal(lto, l[4], gto, g[0]);
    db.add_relationship(&mut file, &rel).unwrap();
    let rate = look("Rate", DataType::Number, gto, g[1]);
    let photo = look("Photo", DataType::Container, pto, p[3]);
    l.extend(add(
        &mut db,
        &mut file,
        lines,
        &[rate, photo, FieldSpec::new("Id", DataType::Number)],
    ));
    db.locale = loc;
    let dec = db.locale.decimal;
    let n = |s: &str| s.replace('.', &dec.to_string());
    for (id, price, region) in [("1", "10", "1"), ("2", "50.5", "2")] {
        let r = db.new_record(products).unwrap();
        let v = [(p[0], id.into()), (p[1], n(price)), (p[2], region.into())];
        db.set_values(products, r, &v);
    }
    for (id, rate) in [("1", "0.1"), ("2", "0.2")] {
        let r = db.new_record(regions).unwrap();
        db.set_values(regions, r, &[(g[0], id.into()), (g[1], n(rate))]);
    }
    Lines {
        file,
        db,
        products,
        lines,
        p,
        l,
    }
}

/// A lookup or an auto-enter calculation follows a field another one has
/// just filled: on entry, by Relookup, on import.
#[test]
fn auto_enter_follows_in_chain() {
    for loc in [Locale::default(), french()] {
        let mut s = lines(loc);
        let (t, l, dec) = (s.lines, s.l.clone(), s.db.locale.decimal);
        let n = |s: &str| s.replace('.', &dec.to_string());
        let r = s.db.new_record(t).unwrap();
        s.db.set_values(t, r, &[(l[1], "2".into()), (l[0], "1".into())]);
        assert_eq!(raw(&s.db, t, r, l[2]), "20");
        assert_eq!(raw(&s.db, t, r, l[5]), n("0.1"));
        s.db.set_values(t, r, &[(l[0], "2".into())]);
        assert_eq!(raw(&s.db, t, r, l[2]), "101");
        assert_eq!(raw(&s.db, t, r, l[5]), n("0.2"));
        // Relookup after the price changed.
        s.db.set_values(s.products, 1, &[(s.p[1], n("7.5"))]);
        s.db.relookup(t, &[r], l[0]);
        assert_eq!(raw(&s.db, t, r, l[2]), "15");
        // Import: the calculation sees the imported and looked-up values.
        let rows = vec![
            vec!["Product".to_string(), "Qty".into()],
            vec!["2".into(), "4".into()],
        ];
        let o = Options {
            first_row_names: true,
            auto_enter: true,
            ..Default::default()
        };
        import(&mut s.db, t, &[], rows, &o).unwrap();
        assert_eq!(raw(&s.db, t, 1, l[2]), "30");
        assert_eq!(raw(&s.db, t, 1, l[5]), n("0.2"));
    }
}

/// A looked-up container is the picture, not the other table's store id.
#[test]
fn lookup_copies_a_container() {
    let mut s = lines(Locale::default());
    let (t, l) = (s.lines, s.l.clone());
    let photo = |db: &Database, r| match db.value(t, r, l[6]) {
        calc::Value::Container(c) => (c.name, c.data),
        v => panic!("{v:?}"),
    };
    let r = s.db.new_record(t).unwrap();
    // The destination already has an entry 1.
    s.db.insert_file(t, r, l[6], 1, "own.txt", b"own".to_vec());
    s.db.insert_file(s.products, 0, s.p[3], 1, "one.txt", b"one".to_vec());
    s.db.insert_file(s.products, 1, s.p[3], 1, "two.txt", b"two".to_vec());
    s.db.set_values(t, r, &[(l[0], "1".into())]);
    assert_eq!(photo(&s.db, r), ("one.txt".into(), b"one".to_vec()));
    s.db.set_values(t, r, &[(l[0], "2".into())]);
    let db =
        Database::load(&fmp12::File::from_bytes(s.db.save(&s.file).unwrap()).unwrap()).unwrap();
    assert_eq!(photo(&db, r), ("two.txt".into(), b"two".to_vec()));
}

/// A container whose file was not read (kept outside the file, missing) is
/// not looked up: the field keeps its own.
#[test]
fn lookup_of_an_unread_container_erases_nothing() {
    let mut s = lines(Locale::default());
    let (t, l) = (s.lines, s.l.clone());
    let r = s.db.new_record(t).unwrap();
    s.db.insert_file(t, r, l[6], 1, "own.txt", b"own".to_vec());
    s.db.insert_file(s.products, 0, s.p[3], 1, "one.txt", b"one".to_vec());
    let products = s.db.tables.iter_mut().find(|x| x.id == s.products);
    for c in products.unwrap().containers.values_mut() {
        let one = b"one".to_vec();
        *c = fmp12::containers::Stored::new_open("one.txt", "one.txt", "P/Photo/", one);
        c.external_data = None;
    }
    s.db.set_values(t, r, &[(l[0], "1".into())]);
    assert_eq!(raw(&s.db, t, r, l[3]), "10");
    match s.db.value(t, r, l[6]) {
        calc::Value::Container(c) => {
            assert_eq!((c.name, c.data), ("own.txt".into(), b"own".to_vec()))
        }
        v => panic!("{v:?}"),
    }
}

/// Files join the container store without all those before being hashed
/// again (75 s for these before), each distinct one once.
#[test]
fn many_containers_import_quickly() {
    let (mut file, mut db, t) = new_file();
    let photo = FieldSpec::new("Photo", DataType::Container);
    add(&mut db, &mut file, t, &[photo]);
    let mut rows = vec![vec!["Photo".to_string()]];
    let mut o = Options {
        first_row_names: true,
        ..Default::default()
    };
    // The last one is the first again.
    for i in 0..=200usize {
        let name = format!("{}.bin", i % 200);
        let mut data = vec![7; 100_000];
        data[99_999] = (i % 200) as u8;
        rows.push(vec![name.clone()]);
        o.containers.insert((i + 2, 0, 1), (name, data));
    }
    let start = std::time::Instant::now();
    import(&mut db, t, &[], rows, &o).unwrap();
    let took = start.elapsed();
    let table = db.table(t).unwrap();
    assert_eq!((table.records.len(), table.containers.len()), (201, 200));
    assert!(took.as_secs() < 20, "{took:?}");
}

/// A text is not the same as one without its line breaks or tabs.
#[test]
fn unique_tells_line_breaks_apart() {
    let (mut file, mut db, t) = new_file();
    let mut u = FieldSpec::new("U", DataType::Text);
    u.validation.unique = true;
    u.validation.always = true;
    let f = add(&mut db, &mut file, t, &[u]);
    for _ in 0..2 {
        db.new_record(t).unwrap();
    }
    for (one, other, same) in [
        ("a\rb", "ab", false),
        ("a\rb", "a\r\rb", false),
        ("a\rb", "\rab", false),
        ("a\tb", "ab", false),
        ("a\tb", "a\rb", false),
        ("a\r-", "a\r", false),
        ("Éa\rb", "éA\rB", true),
    ] {
        db.set_values(t, 0, &[(f[0], one.into())]);
        db.set_values(t, 1, &[(f[0], other.into())]);
        assert_eq!(!db.validate(t, 1).is_empty(), same, "{one:?} {other:?}");
    }
}

/// Unique and existing values are told by the field's value, not by the
/// text typed.
#[test]
fn unique_compares_values() {
    use engine::Rule;
    for (loc, cases) in [
        (
            Locale::default(),
            [
                (DataType::Number, "12", "012", "13"),
                (DataType::Number, "1.5", "1.50", "15"),
                (DataType::Date, "1/3/2026", "01/03/2026", "3/1/2026"),
                (DataType::Time, "8:30", "08:30:00", "8:31"),
                (DataType::Text, "\u{c9}lodie", "\u{e9}lodie", "Elsa"),
            ],
        ),
        (
            french(),
            [
                (DataType::Number, "12", "012", "13"),
                (DataType::Number, "1,5", "1,50", "15"),
                (DataType::Date, "1/3/2026", "01/03/2026", "3/1/2026"),
                (DataType::Time, "8:30", "08:30:00", "8:31"),
                (DataType::Text, "\u{c9}lodie", "\u{e9}lodie", "Elsa"),
            ],
        ),
    ] {
        for (dt, one, equal, other) in cases {
            let (mut file, mut db, t) = new_file();
            let mut u = FieldSpec::new("U", dt);
            u.validation.unique = true;
            u.validation.always = true;
            u.validation.allow_override = false;
            let mut e = FieldSpec::new("E", dt);
            e.validation.existing = true;
            let f = add(&mut db, &mut file, t, &[u, e]);
            db.locale = loc.clone();
            for _ in 0..2 {
                db.new_record(t).unwrap();
            }
            db.set_values(t, 0, &[(f[0], one.into()), (f[1], one.into())]);
            let rules = |db: &mut Database, v: &str| -> Vec<Rule> {
                db.set_values(t, 1, &[(f[0], v.into()), (f[1], v.into())]);
                db.validate(t, 1).iter().map(|e| e.rule).collect()
            };
            assert_eq!(rules(&mut db, equal), [Rule::Unique], "{equal}");
            assert_eq!(rules(&mut db, other), [Rule::Existing], "{other}");
            // The same during an import (counts kept over the rows).
            db.set_values(t, 1, &[(f[0], String::new()), (f[1], String::new())]);
            let rows = [["U"], [equal], [other], [other]];
            let rows = rows.map(|r| r.map(String::from).to_vec()).to_vec();
            let o = Options {
                first_row_names: true,
                ..Default::default()
            };
            let rep = import(&mut db, t, &[], rows, &o).unwrap();
            let bad: Vec<usize> = rep.errors.iter().map(|e| e.row).collect();
            assert_eq!(bad, [2, 4], "{equal}");
        }
    }
}

/// Import from a FileMaker file: number and date texts kept, containers
/// with their files, Update matching by value. (A new file's formats are
/// French.)
#[test]
fn import_from_a_file_keeps_values() {
    let (mut file, mut db, t) = new_file();
    let f = add(
        &mut db,
        &mut file,
        t,
        &[
            FieldSpec::new("Code", DataType::Number),
            FieldSpec::new("Day", DataType::Date),
            reps("Photo", DataType::Container, 3),
            FieldSpec::new("Note", DataType::Text),
        ],
    );
    let r = db.new_record(t).unwrap();
    let note = "12 rue X".to_string();
    db.set_values(
        t,
        r,
        &[(f[0], "01,50 kg".into()), (f[1], "1/2/2020".into())],
    );
    db.set_values(t, r, &[(f[3], note.clone())]);
    db.insert_file(t, r, f[2], 1, "a.txt", b"first".to_vec());
    db.insert_file(t, r, f[2], 3, "c.txt", b"third".to_vec());
    let bytes = db.save(&file).unwrap();
    for (loc, code, day, other) in [
        (None, "01,50 kg", "1/2/2020", "1,5"),
        (Some(Locale::default()), "01.50 kg", "2/1/2020", "1.5"),
    ] {
        let mut dst = Database::load(&fmp12::File::from_bytes(bytes.clone()).unwrap()).unwrap();
        dst.locale = loc.unwrap_or(dst.locale);
        dst.tables
            .iter_mut()
            .find(|x| x.id == t)
            .unwrap()
            .records
            .clear();
        let src = fmp12_source(&bytes, &dst.locale).unwrap();
        let table = src.into_iter().find(|x| x.rows[0][0] == "Code").unwrap();
        assert_eq!(table.rows[0], ["Code", "Day", "Photo", "Note"]);
        let mut o = Options {
            first_row_names: true,
            mapping: Mapping::ByName,
            containers: table.containers,
            ..Default::default()
        };
        import(&mut dst, t, &[], table.rows.clone(), &o).unwrap();
        assert_eq!(raw(&dst, t, 0, f[0]), code);
        assert_eq!(raw(&dst, t, 0, f[1]), day);
        assert_eq!(raw(&dst, t, 0, f[3]), note);
        let file = |rep| match dst.value_rep(t, 0, f[2], rep) {
            calc::Value::Container(c) => (c.name, c.data),
            v => (v.to_text(), Vec::new()),
        };
        assert_eq!(file(1), ("a.txt".into(), b"first".to_vec()));
        assert_eq!(file(2), (String::new(), Vec::new()));
        assert_eq!(file(3), ("c.txt".into(), b"third".to_vec()));
        // The same value written otherwise is the same record.
        dst.set_values(t, 0, &[(f[0], other.into()), (f[3], String::new())]);
        o.mode = Mode::Update {
            match_fields: vec!["Code".into(), "Day".into()],
            add_remaining: true,
        };
        // Files kept outside the source are not there: the field stays.
        o.containers.values_mut().for_each(|c| c.1.clear());
        let rep = import(&mut dst, t, &[0], table.rows, &o).unwrap();
        assert_eq!((rep.updated.len(), rep.added.len()), (1, 0));
        assert_eq!(raw(&dst, t, 0, f[3]), note);
        assert!(!raw(&dst, t, 0, f[2]).is_empty());
    }
}

/// REC-06 V11–V18: as text, a number field is what was typed; as a
/// number, its number.
#[test]
fn a_number_field_keeps_its_text_in_calculations() {
    for (loc, typed, sum, cast) in [
        (Locale::default(), "01234", "1235", "01234"),
        (Locale::default(), "A8", "9", "A8"),
        (Locale::default(), "1.50", "2.5", "1.50"),
        (french(), "1.50", "151", "1.50"),
        (french(), "001,50", "2,5", "001.50"),
    ] {
        let (mut file, mut db, t) = new_file();
        let f = add(
            &mut db,
            &mut file,
            t,
            &[
                FieldSpec::new("Zip", DataType::Number),
                FieldSpec::calculated("Label", DataType::Text, "Zip & \" x\""),
                FieldSpec::calculated("Same", DataType::Number, "Zip"),
            ],
        );
        db.locale = loc;
        let to = db.occurrences.iter().find(|o| o.base_table == t).unwrap();
        let (to, name) = (to.id, to.name.clone());
        let r = db.new_record(t).unwrap();
        db.set_values(t, r, &[(f[0], typed.into())]);
        let eval = |src: &str| db.eval_source(src, t, to, Some(r)).to_text();
        assert_eq!(eval("Zip & \"\""), typed);
        assert_eq!(eval("Length ( Zip )"), typed.len().to_string());
        assert_eq!(eval("GetAsText ( Zip )"), typed);
        assert_eq!(eval(&format!("Left ( {name}::Zip ; 9 )")), typed);
        assert_eq!(eval("Zip + 1"), sum);
        assert_eq!(eval("Zip = GetAsNumber ( Zip )"), "1");
        assert_eq!(eval("List ( Zip )"), typed);
        assert_eq!(eval("Max ( Zip ; 0 ) + 1"), sum);
        assert_eq!(raw(&db, t, r, f[1]), format!("{typed} x"));
        assert_eq!(raw(&db, t, r, f[2]), typed);
        // As a find criterion too (the file's formats are the active ones).
        calc::functions::set_use_system_formats(false);
        let zip = db.eval_source("Zip", t, to, Some(r));
        assert_eq!(db.typed_text(&zip), typed);
        let sql = |what: &str| {
            let q = format!("SELECT {what} FROM \\\"{name}\\\"");
            eval(&format!("ExecuteSQL ( \"{q}\" ; \"\" ; \"\" )"))
        };
        assert_eq!(sql("CAST ( Zip AS VARCHAR )"), cast, "{typed}");
        assert_eq!(sql("Zip + 1"), sum.replace(',', "."), "{typed}");
    }
}

/// Inside repetition n of a calculation only a plain reference reads
/// repetition n (CAL-03 §2.7, CAL-16 §2.1).
#[test]
fn an_explicit_repetition_is_that_one() {
    let (mut file, mut db, t) = new_file();
    let calc = |n: &str, src: &str| {
        let mut s = FieldSpec::calculated(n, DataType::Number, src);
        s.storage.repetitions = 3;
        s
    };
    let f = add(
        &mut db,
        &mut file,
        t,
        &[
            reps("r", DataType::Number, 3),
            FieldSpec::new("single", DataType::Number),
            calc("Plain", "r"),
            calc("First", "r[1]"),
            calc("Total", "Sum ( r )"),
            calc(
                "Step",
                "r - GetRepetition ( r ; Get ( CalculationRepetitionNumber ) - 1 )",
            ),
            calc("One", "single[1]"),
            calc("Bare", "single"),
            calc("Ext", "Extend ( single )"),
        ],
    );
    let r = db.new_record(t).unwrap();
    db.set_values(
        t,
        r,
        &[
            (f[0], "2".into()),
            (rep_key(f[0], 2), "5".into()),
            (rep_key(f[0], 3), "6".into()),
            (f[1], "7".into()),
        ],
    );
    let all = |i: usize| [1, 2, 3].map(|n| db.value_rep(t, r, f[i], n).to_text());
    assert_eq!(all(2), ["2", "5", "6"]);
    assert_eq!(all(3), ["2", "2", "2"]);
    assert_eq!(all(4), ["13", "13", "13"]);
    assert_eq!(all(5)[1..], ["3", "1"]);
    assert_eq!(all(6), ["7", "7", "7"]);
    assert_eq!(all(7), ["7", "", ""]);
    assert_eq!(all(8), ["7", "7", "7"]);
}

/// CAL-04 §2.5 (FE07, FE08): a Date calculation that failed is `?` as
/// text, 0 as a number, and not valid.
#[test]
fn a_failed_date_is_not_valid() {
    for loc in [Locale::default(), french()] {
        let (mut file, mut db, t) = new_file();
        let bad = "Date ( 1 ; 1 ; 0 )";
        let f = add(
            &mut db,
            &mut file,
            t,
            &[
                FieldSpec::calculated("cE2", DataType::Date, bad),
                unstored("uE2", DataType::Date, bad),
                FieldSpec::new("Day", DataType::Date),
            ],
        );
        db.locale = loc;
        let r = db.new_record(t).unwrap();
        db.set_values(t, r, &[(f[2], "soon enough".into())]);
        let eval = |src: &str| db.eval_source(src, t, 0, Some(r)).to_text();
        for (n, text) in [("cE2", "?"), ("uE2", "?"), ("Day", "soon enough")] {
            assert_eq!(eval(&format!("IsValid ( {n} )")), "0", "{n}");
            assert_eq!(eval(&format!("{n} + 0")), "0", "{n}");
            assert_eq!(eval(&format!("{n} & \"\"")), text, "{n}");
        }
        assert_eq!(db.value(t, r, f[0]).to_text(), "?");
        assert_eq!(db.value(t, r, f[2]).to_text(), "soon enough");
    }
}

/// Auto-enter « Name » is the user's name, « Account Name » the account.
#[test]
fn name_stamp_is_the_user_name() {
    use fmp12::schema::AutoStamp::*;
    let (mut file, mut db, t) = new_file();
    let stamps = [
        CreationName,
        ModificationName,
        CreationAccountName,
        ModificationAccountName,
    ];
    let specs = stamps.map(|s| {
        let mut f = FieldSpec::new(&format!("{s:?}"), DataType::Text);
        f.auto_enter.stamp = Some(s);
        f
    });
    let f = add(&mut db, &mut file, t, &specs);
    let r = db.new_record(t).unwrap();
    let user = db.eval_source("Get ( UserName )", t, 0, None).to_text();
    assert_ne!(user, "Admin");
    let got: Vec<String> = f.iter().map(|f| raw(&db, t, r, *f)).collect();
    assert_eq!(got, [user.as_str(), &user, "Admin", "Admin"]);
}

/// A value list taken from date, time and number fields is in the file's
/// formats whatever they are, its labels too, and a value picked from it
/// is a member of it (SCH-06 §2.3).
#[test]
fn a_field_list_is_in_the_files_formats() {
    let source = |to, field, second: Option<u32>| fmp12::valuelists::Source::Field {
        to,
        field,
        second: second.map(|f| (to, f)),
        second_only: second.is_some(),
        sort_by_second: false,
        related_from: None,
        resort: None,
    };
    let iso = fmlocale::iso();
    let mut same = fmlocale::fr_fr().clone();
    same.time_sep = same.decimal_sep;
    let same = Box::leak(Box::new(same));
    let year_first = Locale {
        date_order: DateOrder::Ymd,
        elements: Some(iso),
        decimal: iso.decimal_sep,
        ..Locale::default()
    };
    for (locale, days, times, costs) in [
        (
            french(),
            ["02/12/2019", "15/01/2020"],
            ["08:30:00", "13:45:30,5"],
            ["1,5", "10"],
        ),
        (
            year_first,
            ["2019-12-02", "2020-01-15"],
            ["08:30:00", "13:45:30.5"],
            ["1.5", "10"],
        ),
        // Its times are written with its decimal separator (LOC-01 §2.7).
        (
            Locale {
                elements: Some(same),
                ..french()
            },
            ["02/12/2019", "15/01/2020"],
            ["08:30:00", "13:45:30"],
            ["1,5", "10"],
        ),
    ] {
        let (mut file, mut db, t) = new_file();
        db.locale = locale.clone();
        let mut picked = FieldSpec::new("Picked", DataType::Date);
        let f = add(
            &mut db,
            &mut file,
            t,
            &[
                FieldSpec::new("Due", DataType::Date),
                FieldSpec::new("At", DataType::Time),
                FieldSpec::new("Cost", DataType::Number),
            ],
        );
        let to = db.occurrences[0].id;
        let mut list = |name: &str, field, second| {
            db.add_value_list(&mut file, name, &source(to, field, second))
                .unwrap()
        };
        let lists = [
            list("days", f[0], None),
            list("times", f[1], None),
            list("costs", f[2], None),
        ];
        let labelled = list("labelled", f[0], Some(f[2]));
        picked.validation.value_list = Some(lists[0]);
        let picked = add(&mut db, &mut file, t, &[picked])[0];
        db.locale = locale;
        for i in [1, 0] {
            let r = db.new_record(t).unwrap();
            let of = [days[i], times[i], costs[i]];
            let v = [0, 1, 2].map(|k| (f[k], of[k].to_string()));
            db.set_values(t, r, &v);
        }
        assert_eq!(db.value_list_shown(lists[0], None), days);
        assert_eq!(db.value_list_shown(lists[1], None), times);
        assert_eq!(db.value_list_shown(lists[2], None), costs);
        let labels = db.value_list_labels(labelled, None).unwrap();
        assert_eq!(labels[days[0]], costs[0]);
        // `ValueListItems` reads them in a calculation.
        let v = db.eval_source("ValueListItems ( \"\" ; \"days\" )", t, to, Some(0));
        assert_eq!(v.to_text(), days.join("\r"));
        // A pick stores the item: the day it says, a member of the list.
        db.set_values(t, 0, &[(picked, days[0].into())]);
        assert_eq!(db.value(t, 0, picked), db.value(t, 1, f[0]));
        assert!(db.validate(t, 0).is_empty(), "{:?}", db.validate(t, 0));
    }
}

/// A time with a fraction of a second is written with the file's decimal
/// separator and read back (LOC-01 §2.6, LC19).
#[test]
fn a_fraction_of_a_second_is_read_back() {
    use calc::Value;
    let (mut file, mut db, t) = new_file();
    let f = add(
        &mut db,
        &mut file,
        t,
        &[
            FieldSpec::new("At", DataType::Time),
            FieldSpec::new("Seen", DataType::Timestamp),
        ],
    );
    db.locale = french();
    let r = db.new_record(t).unwrap();
    let v = [
        (f[0], "13:45:30,5".to_string()),
        (f[1], "25/11/2020 13:45:30,5".into()),
    ];
    db.set_values(t, r, &v);
    for (f, raw) in v {
        let v = db.value(t, r, f);
        assert!(matches!(v, Value::Time(_) | Value::Timestamp(_)), "{v:?}");
        assert_eq!(engine::stored_text(&v, &db.locale), raw);
    }
}

/// A global field's validation looks at its value, the table's: filled, it
/// is not empty in any record.
#[test]
fn a_global_field_is_validated_by_its_own_value() {
    let (mut file, mut db, t) = new_file();
    let mut must = FieldSpec::new("gMust", DataType::Number);
    must.storage.global = true;
    must.validation.not_empty = true;
    must.validation.existing = true;
    must.validation.range = Some(("1".into(), "9".into()));
    let g = add(&mut db, &mut file, t, &[must])[0];
    let r = db.new_record(t).unwrap();
    let rules = |db: &Database| -> Vec<_> {
        let all = db.validate(t, r);
        all.into_iter().map(|e| (e.field, e.rule)).collect()
    };
    assert_eq!(rules(&db), [(g, engine::Rule::NotEmpty)]);
    db.set_values(t, r, &[(g, "5".into())]);
    assert_eq!(rules(&db), []);
    db.set_values(t, r, &[(g, "50".into())]);
    assert_eq!(rules(&db), [(g, engine::Rule::Range)]);
}

/// No record holds a value of a global field (REC-02 §2.2), whatever the
/// field enters by itself; the global keeps its value.
#[test]
fn auto_enter_options_of_a_global_leave_the_record_alone() {
    let (mut file, mut db, t) = new_file();
    let mut specs = vec![
        FieldSpec::new("Name", DataType::Text),
        auto("gCalc", DataType::Text, "Name & \"!\"", true),
        FieldSpec::new("gMade", DataType::Date),
        FieldSpec::new("gChanged", DataType::Date),
    ];
    specs[2].auto_enter.stamp = Some(fmp12::schema::AutoStamp::CreationDate);
    specs[3].auto_enter.stamp = Some(fmp12::schema::AutoStamp::ModificationDate);
    for s in &mut specs[1..] {
        s.storage.global = true;
    }
    let f = add(&mut db, &mut file, t, &specs);
    db.set_values(t, 0, &[(f[1], "kept".into())]);
    let r = db.new_record(t).unwrap();
    db.set_values(t, r, &[(f[0], "Ada".into())]);
    let held: Vec<u32> = db.tables[0].records[r].values.keys().copied().collect();
    assert_eq!(held, [f[0]]);
    assert_eq!(raw(&db, t, r, f[1]), "kept");
}
