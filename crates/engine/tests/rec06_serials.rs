//! REC-06 §3 through BaseCraft's engine: the vectors N01–N11, R01–R04
//! and E01–E06 replayed with `Database::new_record`, `duplicate_record`,
//! `assign_serials` (the commit of a new record), `delete_record`, and
//! `GetNextSerialValue` evaluated by the engine; then the next values
//! (`0C`) written by `Database::save` and read back with `fmstore`.
//! The serial fields are made with `fmstore::fields::create_field`.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use engine::Database;
use fmstore::fields::{DataType, NewField, SideKeys, create_field};
use fmstore::options::Options;
use fmstore::records::When;
use fmstore::tables::Author;
use fmstore::update::Layout;

const WHO: Author<'static> = Author {
    user: "user1ab",
    account: "Admin",
};

struct Ser {
    file: fmp12::File,
    db: Database,
    t: u32,
    to: u32,
    /// Position in the found set (every record, creation order).
    cur: usize,
    /// The new record being edited.
    open: Option<usize>,
}

impl Ser {
    /// `fnd` with records 1–33 and 52–68, a text field `t`, then `fields` = (name, type,
    /// on commit, start, increment).
    fn new(fields: &[(&str, DataType, bool, &str, u16)]) -> Ser {
        let bytes = fmp12::schema_edit::new_file("fnd").unwrap();
        let mut file = fmp12::File::from_bytes(bytes).unwrap();
        let mut db = Database::load(&file).unwrap();
        let t = db.tables[0].id;
        let to = db.occurrences[0].id;
        db.add_occurrence(&mut file, t, "C").unwrap();
        let tb = db.tables.iter_mut().find(|x| x.id == t).unwrap();
        for _ in 0..68 {
            tb.new_record();
        }
        tb.records.retain(|r| !(34..=51).contains(&r.id));
        let mut bytes = file.bytes().to_vec();
        let plain = NewField::standard(DataType::Text);
        create_field(&mut bytes, t, "t", &plain, WHO, Layout::default()).unwrap();
        for &(name, ty, commit, start, by) in fields {
            let mut spec = NewField::standard(ty);
            spec.options = Options::PLAIN
                .with_serial_on_create(!commit)
                .with_serial_on_commit(commit)
                .with_serial_increment(by);
            spec.side = SideKeys {
                next_serial: Some(start.into()),
                ..SideKeys::default()
            };
            create_field(&mut bytes, t, name, &spec, WHO, Layout::default()).unwrap();
        }
        db.reload_schema(&mut file, bytes).unwrap();
        Ser {
            file,
            db,
            t,
            to,
            cur: 10,
            open: None,
        }
    }

    fn field(&self, name: &str) -> u32 {
        self.db
            .table(self.t)
            .unwrap()
            .field_by_name(name)
            .unwrap()
            .id
    }

    fn record(&self) -> usize {
        self.cur
    }

    /// The stored texts. (A number field holding `A7` reads 7 through
    /// `Database::value`; the Data Viewer shows `A7`, E03.)
    fn values(&self, names: &[&str]) -> String {
        let r = self.record();
        let tb = self.db.table(self.t).unwrap();
        names
            .iter()
            .map(|n| tb.raw(r, self.field(n)).cloned().unwrap_or_default())
            .collect::<Vec<_>>()
            .join("|")
    }

    fn eval(&self, src: &str) -> String {
        self.db
            .eval_source(src, self.t, self.to, Some(self.record()))
            .to_text()
    }

    fn next(&self, names: &[&str]) -> String {
        names
            .iter()
            .map(|n| self.eval(&format!("GetNextSerialValue ( \"\" ; \"{n}\" )")))
            .collect::<Vec<_>>()
            .join(",")
    }

    /// The method's probe: open state, position, id, the five fields and
    /// their next values.
    fn probe(&self) -> String {
        const F: [&str; 5] = ["sN", "sT", "sC", "sI", "sZ"];
        let tb = self.db.table(self.t).unwrap();
        format!(
            "{}|{}/{}|id={}|{}|next={}",
            u8::from(self.open.is_some()),
            self.cur + 1,
            tb.records.len(),
            tb.records[self.cur].id,
            self.values(&F),
            self.next(&F)
        )
    }

    fn new_record(&mut self) {
        let r = self.db.new_record(self.t).unwrap();
        self.open = Some(r);
        self.cur = r;
    }

    fn duplicate(&mut self) {
        let r = self.db.duplicate_record(self.t, self.cur).unwrap();
        self.open = Some(r);
        self.cur = r;
    }

    /// A click outside the fields: the new record takes its on-commit
    /// serials.
    fn commit(&mut self) {
        if let Some(r) = self.open.take() {
            self.db.assign_serials(self.t, r, When::Commit);
        }
    }

    /// Revert of a new record: it goes, its numbers stay used.
    fn revert(&mut self) {
        if let Some(r) = self.open.take() {
            self.db.delete_record(self.t, r);
            self.cur = r - 1;
        }
    }

    fn delete(&mut self) {
        self.db.delete_record(self.t, self.cur);
        self.cur -= 1;
    }

    /// The next values as `Database::save` writes them (`0C`).
    fn saved_next(&self, names: &[&str]) -> String {
        let out = self.db.save(&self.file).unwrap();
        names
            .iter()
            .map(|n| fmstore::records::next_serial_value(&out, self.t, n).unwrap())
            .collect::<Vec<_>>()
            .join(",")
    }
}

fn ser() -> Ser {
    Ser::new(&[
        ("sN", DataType::Number, false, "1", 1),
        ("sT", DataType::Text, false, "INV-0098", 1),
        ("sC", DataType::Text, true, "A7", 2),
        ("sI", DataType::Number, false, "10", 5),
        ("sZ", DataType::Text, false, "x009", 1),
    ])
}

#[test]
fn rec06_n_and_r_vectors() {
    let mut s = ser();
    let check = |s: &Ser, id: &str, want: &str| assert_eq!(s.probe(), want, "{id}");
    check(&s, "N01", "0|11/50|id=11||||||next=1,INV-0098,A7,10,x009");
    s.new_record();
    check(
        &s,
        "N02",
        "1|51/51|id=69|1|INV-0098||10|x009|next=2,INV-0099,A7,15,x010",
    );
    s.commit();
    check(
        &s,
        "N03",
        "0|51/51|id=69|1|INV-0098|A7|10|x009|next=2,INV-0099,A9,15,x010",
    );
    s.new_record();
    check(
        &s,
        "N04",
        "1|52/52|id=70|2|INV-0099||15|x010|next=3,INV-0100,A9,20,x011",
    );
    let t = s.field("t");
    let (tb, r) = (s.t, s.cur);
    s.db.set_values(tb, r, &[(t, "x".into())]);
    check(
        &s,
        "N05",
        "1|52/52|id=70|2|INV-0099||15|x010|next=3,INV-0100,A9,20,x011",
    );
    s.commit();
    check(
        &s,
        "N06",
        "0|52/52|id=70|2|INV-0099|A9|15|x010|next=3,INV-0100,A11,20,x011",
    );
    s.duplicate();
    check(
        &s,
        "N07",
        "1|53/53|id=71|3|INV-0100|A9|20|x011|next=4,INV-0101,A11,25,x012",
    );
    s.commit();
    check(
        &s,
        "N08",
        "0|53/53|id=71|3|INV-0100|A11|20|x011|next=4,INV-0101,A13,25,x012",
    );
    s.delete();
    check(
        &s,
        "N09",
        "0|52/52|id=70|2|INV-0099|A9|15|x010|next=4,INV-0101,A13,25,x012",
    );
    s.new_record();
    check(
        &s,
        "N10",
        "1|53/53|id=72|4|INV-0101||25|x012|next=5,INV-0102,A13,30,x013",
    );
    s.commit();
    check(
        &s,
        "N11",
        "0|53/53|id=72|4|INV-0101|A13|25|x012|next=5,INV-0102,A15,30,x013",
    );
    s.new_record();
    check(
        &s,
        "R01",
        "1|54/54|id=73|5|INV-0102||30|x013|next=6,INV-0103,A15,35,x014",
    );
    s.revert();
    check(
        &s,
        "R02",
        "0|53/53|id=72|4|INV-0101|A13|25|x012|next=6,INV-0103,A15,35,x014",
    );
    s.new_record();
    check(
        &s,
        "R03",
        "1|54/54|id=74|6|INV-0103||35|x014|next=7,INV-0104,A15,40,x015",
    );
    s.commit();
    check(
        &s,
        "R04",
        "0|54/54|id=74|6|INV-0103|A15|35|x014|next=7,INV-0104,A17,40,x015",
    );
    // The next values in the file: `0C` = GetNextSerialValue (§2.2).
    let all = ["sN", "sT", "sC", "sI", "sZ"];
    assert_eq!(s.saved_next(&all), "7,INV-0104,A17,40,x015");
}

/// N12: the field named bare, through any occurrence, without case; a
/// field without serial or unknown gives nothing. (The engine alone has
/// no `Get ( FileName )`: the current file is named "" here.)
#[test]
fn rec06_n12_get_next_serial_value_names() {
    let s = ser();
    let got: Vec<String> = [
        "\"\" ; \"sN\"",
        "\"\" ; \"fnd::sN\"",
        "\"\" ; \"fnd::t\"",
        "\"\" ; \"fnd::nope\"",
        "\"\" ; \"C::sN\"",
        "\"\" ; \"FND::SN\"",
    ]
    .iter()
    .map(|a| s.eval(&format!("GetNextSerialValue ( {a} )")))
    .collect();
    assert_eq!(got.join("|"), "1|1|||1|1");
}

/// E01–E06: text serials without digits, `-3` (text before the digits),
/// a number field keeping `A7`, an increment stored as 1; `eC` (refused
/// by the dialog) does not exist.
#[test]
fn rec06_e_vectors() {
    let mut s = Ser::new(&[
        ("eA", DataType::Text, false, "abc", 1),
        ("eB", DataType::Number, false, "-3", 2),
        ("eE", DataType::Number, false, "A7", 1),
        ("eF", DataType::Text, false, "1", 1),
    ]);
    let f = ["eA", "eB", "eE", "eF"];
    let probe = |s: &Ser| {
        format!(
            "{}|next={}|{}",
            s.values(&f),
            s.next(&["eA", "eB", "eC", "eE", "eF"]),
            u8::from(s.open.is_some())
        )
    };
    assert_eq!(probe(&s), "||||next=abc,-3,,A7,1|0", "E01");
    s.new_record();
    assert_eq!(probe(&s), "abc|-3|A7|1|next=abc1,-5,,A8,2|1", "E03");
    s.commit();
    s.new_record();
    assert_eq!(probe(&s), "abc1|-5|A8|2|next=abc2,-7,,A9,3|1", "E06");
    // v1.2 V04: `A8` in a number field reads as 8 in calculations
    // (`Database::value`).
    let v04 = "eE + 0 & \"|\" & GetAsNumber ( eE ) & \"|\" & eE * 1 & \"|\" & (eE = 7) & \"|\" & (eE > 5)";
    assert_eq!(s.eval(v04), "8|8|8|0|1", "V04");
    assert_eq!(s.db.value(s.t, s.record(), s.field("eE")).to_text(), "8");
    // v1.3 V11–V15: text functions see the stored text.
    assert_eq!(s.eval("Length ( eE ) & \"|\" & eE"), "2|A8", "V11");
    // V05: ExecuteSQL.
    let sql = |q: &str| s.eval(&format!("ExecuteSQL ( \"{q}\" ; \",\" ; \"\" )"));
    assert_eq!(
        sql("SELECT eE FROM fnd WHERE eE IS NOT NULL"),
        "7\r8",
        "V05"
    );
    assert_eq!(sql("SELECT SUM(eE) FROM fnd"), "15", "V05 SUM");
    // V06–V10: finds read it by its digits.
    let ee = s.field("eE");
    let tb = s.db.table(s.t).unwrap();
    let find = |q: &str| -> Vec<String> {
        let req = engine::Request {
            criteria: vec![(ee, q.into())],
            omit: false,
        };
        engine::find_from(&s.db, s.to, &[req])
            .map(|f| {
                f.iter()
                    .map(|&r| tb.raw(r, ee).cloned().unwrap_or_default())
                    .collect()
            })
            .unwrap_or_default()
    };
    for (q, want) in [
        ("7", "A7"),
        ("A7", "A7"),
        ("8", "A8"),
        ("=A7", "A7"),
        ("==7", "A7"),
        (">6", "A7,A8"),
        ("7...8", "A7,A8"),
    ] {
        assert_eq!(find(q).join(","), want, "find {q}");
    }
    assert_eq!(s.saved_next(&["eA", "eB", "eE", "eF"]), "abc2,-7,A9,3");
}

/// A next value set in memory (Set Next Serial Value) is what the next
/// record takes, and what the file keeps (S01); a schema edit keeps it.
#[test]
fn rec06_s01_next_value_survives_schema_edits() {
    let mut s = ser();
    let f = s.field("sN");
    let tb = s.db.tables.iter_mut().find(|x| x.id == s.t).unwrap();
    tb.fields
        .iter_mut()
        .find(|x| x.id == f)
        .unwrap()
        .def
        .serial_next = "100".into();
    assert_eq!(s.next(&["sN"]), "100");
    s.new_record();
    s.commit();
    s.new_record();
    s.commit();
    assert_eq!(s.values(&["sN"]), "101");
    s.db.add_field(
        &mut s.file,
        s.t,
        &fmp12::schema_edit::FieldSpec::new("later", fmp12::schema::DataType::Text),
    )
    .unwrap();
    assert_eq!(s.next(&["sN"]), "102");
    assert_eq!(s.saved_next(&["sN"]), "102");
}

/// v1.2 V01–V03: an emptied next value (Set Next Serial Value `""`) is
/// saved as an empty `0C`; the next new record gets nothing and the next
/// value becomes `1`, then the records get `1`, `2`.
#[test]
fn rec06_v_empty_next_value() {
    let mut s = ser();
    let f = s.field("sN");
    let tb = s.db.tables.iter_mut().find(|x| x.id == s.t).unwrap();
    tb.fields
        .iter_mut()
        .find(|x| x.id == f)
        .unwrap()
        .def
        .serial_next = String::new();
    assert_eq!(s.saved_next(&["sN"]), "", "V03");
    s.new_record();
    assert_eq!(
        (s.values(&["sN"]), s.next(&["sN"])),
        (String::new(), "1".into()),
        "V01"
    );
    s.commit();
    assert_eq!(s.values(&["sN"]), "", "V01 after commit");
    s.new_record();
    s.commit();
    assert_eq!(
        (s.values(&["sN"]), s.next(&["sN"])),
        ("1".into(), "2".into()),
        "V02"
    );
}

/// SCH-03 S01: a serial field whose next value the file does not have
/// counts from 1; its options confirmed, which writes one, do not take the
/// numbers given since back.
#[test]
fn confirmed_options_give_no_number_twice() {
    use fmstore::tree::ItemKey;
    let mut file = fmp12::File::from_bytes(fmp12::schema_edit::new_file("T").unwrap()).unwrap();
    let mut db = engine::Database::load(&file).unwrap();
    let t = db.tables[0].id;
    let mut s = fmp12::schema_edit::FieldSpec::new("n", fmp12::schema::DataType::Number);
    s.auto_enter.serial = Some("1".into());
    let f = db.add_field(&mut file, t, &s).unwrap();
    let mut b = file.bytes().to_vec();
    let key = [t, 3, 5, f, 12].map(|n| fmstore::tables::key_number(n).unwrap());
    let gone = [(ItemKey::value(key.to_vec()), None)].into();
    fmstore::update::commit(&mut b, &gone, Default::default()).unwrap();
    file = fmp12::File::from_bytes(b).unwrap();
    db = engine::Database::load(&file).unwrap();
    let mut numbers = Vec::new();
    for i in 0..3 {
        if i == 2 {
            let mut s = db.editor(&file).unwrap().field_spec(t, f).unwrap();
            s.validation.not_empty = true;
            db.set_field(&mut file, t, f, &s).unwrap();
        }
        let r = db.new_record(t).unwrap();
        numbers.push(db.table(t).unwrap().raw(r, f).unwrap().clone());
    }
    assert_eq!(numbers, ["1", "2", "3"]);
}
