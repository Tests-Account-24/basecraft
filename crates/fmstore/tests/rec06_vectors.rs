//! REC-06 v1.0 §3: the serial number vectors N01–N12, R01–R04, E01–E06
//! and the stored next values, replayed on a synthetic file through the
//! record operations; plus the increment rule and limits. The UUID
//! vectors (N13, U01, U02) are cal01's (`tests/rec06.rs`). Each vector is
//! its own test; `rec06_summary` prints them all (`--nocapture`).
//!
//! The record being edited is modelled as the application would hold it:
//! *new* writes an empty record (its id is taken then) and takes the
//! on-creation serials ([`assign_serials`]); *duplicate* copies the record
//! and takes them too; *commit* takes the on-commit serials and writes the
//! values; *revert* deletes a new record (its id and numbers stay used).
#![allow(clippy::panic)]

use fmstore::fields::{DataType, NewField, SideKeys, create_field, read_fields};
use fmstore::occurrences::{OccDef, create_occurrence};
use fmstore::options::{INCREMENT_ALERT, Options, next_serial, serial_increment_input};
use fmstore::record::{Record, read_record};
use fmstore::records::{
    FieldInfo, When, assign_serials, create_record, delete_record, duplicate_record,
    next_serial_value, record_ids, record_path, set_next_serial_value, update_record,
};
use fmstore::tables::{Author, create_table};
use fmstore::tree::build_items;
use fmstore::update::Layout;

const WHO: Author<'static> = Author {
    user: "user1ab",
    account: "Admin",
};

fn ok<T, E: std::fmt::Debug>(r: Result<T, E>) -> T {
    match r {
        Ok(v) => v,
        Err(e) => panic!("unexpected error: {e:?}"),
    }
}

fn lay() -> Layout {
    Layout::default()
}

/// The file `ser` and the Data Viewer's view of it.
struct Ser {
    f: Vec<u8>,
    table: u32,
    /// Field ids by name.
    ids: Vec<(&'static str, u16)>,
    /// Found set: every record, in creation order.
    cur: usize,
    /// The record being edited (its id is in the file already) and whether
    /// it is new.
    open: Option<(u32, Record)>,
}

impl Ser {
    /// `fnd5`'s 50 records (ids 1–33, 52–68), a field `t`, then the five
    /// serial fields of the method, on record 11.
    fn new() -> Ser {
        let mut f = ok(build_items(
            fmstore::header::Header::new(0x1000),
            &[],
            lay(),
        ));
        let c = ok(create_table(&mut f, "fnd", WHO, lay()));
        ok(create_occurrence(
            &mut f,
            "C",
            &OccDef::new(0, c.id),
            WHO,
            lay(),
        ));
        let mut s = Ser {
            f,
            table: c.id,
            ids: Vec::new(),
            cur: 10,
            open: None,
        };
        s.field("t", DataType::Text, None);
        for _ in 0..68 {
            ok(create_record(
                &mut s.f,
                s.table,
                &Record::default(),
                &FieldInfo::default(),
                lay(),
            ));
        }
        for id in 34..=51 {
            ok(delete_record(&mut s.f, s.table, id, lay()));
        }
        s.field("sN", DataType::Number, Some((false, "1", 1)));
        s.field("sT", DataType::Text, Some((false, "INV-0098", 1)));
        s.field("sC", DataType::Text, Some((true, "A7", 2)));
        s.field("sI", DataType::Number, Some((false, "10", 5)));
        s.field("sZ", DataType::Text, Some((false, "x009", 1)));
        s
    }

    /// A field; `serial` = (on commit, start, increment).
    fn field(&mut self, name: &'static str, ty: DataType, serial: Option<(bool, &str, u16)>) {
        let mut spec = NewField::standard(ty);
        if let Some((commit, start, by)) = serial {
            spec.options = Options::PLAIN
                .with_serial_on_create(!commit)
                .with_serial_on_commit(commit)
                .with_serial_increment(by);
            spec.side = SideKeys {
                next_serial: Some(start.into()),
                ..SideKeys::default()
            };
        }
        let (id, _) = ok(create_field(
            &mut self.f,
            self.table,
            name,
            &spec,
            WHO,
            lay(),
        ));
        self.ids.push((name, ok(u16::try_from(id))));
    }

    fn id(&self, name: &str) -> u16 {
        match self.ids.iter().find(|i| i.0 == name) {
            Some(i) => i.1,
            None => panic!("no field {name}"),
        }
    }

    fn found(&self) -> Vec<u32> {
        ok(record_ids(&self.f, self.table))
    }

    fn current(&self) -> (u32, Record) {
        match &self.open {
            Some(o) => o.clone(),
            None => {
                let id = self.found()[self.cur];
                let path = record_path(self.table, id).unwrap_or_default();
                (id, ok(read_record(&self.f, &path)))
            }
        }
    }

    /// Ctrl+N: the record exists at once, with its on-creation serials.
    fn new_record(&mut self) {
        let mut rec = Record::default();
        ok(assign_serials(
            &mut self.f,
            self.table,
            &mut rec,
            When::Create,
            lay(),
        ));
        let id = ok(create_record(
            &mut self.f,
            self.table,
            &Record::default(),
            &FieldInfo::default(),
            lay(),
        ));
        self.open = Some((id, rec));
        self.cur = self.found().len() - 1;
    }

    /// Ctrl+D: a copy, the on-creation serials renumbered.
    fn duplicate(&mut self) {
        let (src, mut rec) = self.current();
        let id = ok(duplicate_record(&mut self.f, self.table, src, lay()));
        ok(assign_serials(
            &mut self.f,
            self.table,
            &mut rec,
            When::Create,
            lay(),
        ));
        self.open = Some((id, rec));
        self.cur = self.found().len() - 1;
    }

    /// Typing in field `name` of the record being edited.
    fn type_in(&mut self, name: &str, text: &str) {
        let f = self.id(name);
        if let Some((_, rec)) = &mut self.open {
            rec.fields.entry(f).or_default().insert(1, text.into());
        }
    }

    fn commit(&mut self) {
        if let Some((id, mut rec)) = self.open.take() {
            ok(assign_serials(
                &mut self.f,
                self.table,
                &mut rec,
                When::Commit,
                lay(),
            ));
            ok(update_record(
                &mut self.f,
                self.table,
                id,
                &rec,
                &FieldInfo::default(),
                lay(),
            ));
        }
    }

    /// *Rétablir* on a new record: it goes, its numbers are not given back.
    fn revert(&mut self) {
        if let Some((id, _)) = self.open.take() {
            ok(delete_record(&mut self.f, self.table, id, lay()));
            self.cur = self.cur.min(self.found().len() - 1);
        }
    }

    fn delete(&mut self) {
        self.open = None;
        let (id, _) = self.current();
        ok(delete_record(&mut self.f, self.table, id, lay()));
        self.cur = self.cur.min(self.found().len() - 1);
    }

    fn value(&self, rec: &Record, name: &str) -> String {
        rec.fields
            .get(&self.id(name))
            .and_then(|r| r.get(&1))
            .cloned()
            .unwrap_or_default()
    }

    fn next(&self, name: &str) -> String {
        ok(next_serial_value(&self.f, self.table, name))
    }

    /// The probe of §3: open state, position, id, `sN|sT|sC|sI|sZ`, and
    /// their `GetNextSerialValue`.
    fn probe(&self) -> String {
        let (id, rec) = self.current();
        let names = ["sN", "sT", "sC", "sI", "sZ"];
        let vals: Vec<String> = names.iter().map(|n| self.value(&rec, n)).collect();
        let next: Vec<String> = names.iter().map(|n| self.next(n)).collect();
        format!(
            "{}|{}/{}|id={id}|{}|next={}",
            u8::from(self.open.is_some()),
            self.cur + 1,
            self.found().len(),
            vals.join("|"),
            next.join(",")
        )
    }

    /// E01–E06: `eA|eB|eE|eF|next=` eA, eB, eC, eE, eF `|` open state.
    fn probe_e(&self) -> String {
        let (_, rec) = self.current();
        let vals: Vec<String> = ["eA", "eB", "eE", "eF"]
            .iter()
            .map(|n| self.value(&rec, n))
            .collect();
        let next: Vec<String> = ["eA", "eB", "eC", "eE", "eF"]
            .iter()
            .map(|n| self.next(n))
            .collect();
        format!(
            "{}|next={}|{}",
            vals.join("|"),
            next.join(","),
            u8::from(self.open.is_some())
        )
    }
}

/// One step of the session and what the probe shows after it.
struct Step {
    id: &'static str,
    act: fn(&mut Ser) -> String,
    want: &'static str,
}

fn probe_after(s: &mut Ser, f: fn(&mut Ser)) -> String {
    f(s);
    s.probe()
}

const STEPS: &[Step] = &[
    Step {
        id: "N01",
        act: |s| s.probe(),
        want: "0|11/50|id=11||||||next=1,INV-0098,A7,10,x009",
    },
    Step {
        id: "N02",
        act: |s| probe_after(s, Ser::new_record),
        want: "1|51/51|id=69|1|INV-0098||10|x009|next=2,INV-0099,A7,15,x010",
    },
    Step {
        id: "N03",
        act: |s| probe_after(s, Ser::commit),
        want: "0|51/51|id=69|1|INV-0098|A7|10|x009|next=2,INV-0099,A9,15,x010",
    },
    Step {
        id: "N04",
        act: |s| probe_after(s, Ser::new_record),
        want: "1|52/52|id=70|2|INV-0099||15|x010|next=3,INV-0100,A9,20,x011",
    },
    Step {
        id: "N05",
        act: |s| probe_after(s, |s| s.type_in("t", "x")),
        want: "1|52/52|id=70|2|INV-0099||15|x010|next=3,INV-0100,A9,20,x011",
    },
    Step {
        id: "N06",
        act: |s| probe_after(s, Ser::commit),
        want: "0|52/52|id=70|2|INV-0099|A9|15|x010|next=3,INV-0100,A11,20,x011",
    },
    Step {
        id: "N07",
        act: |s| probe_after(s, Ser::duplicate),
        want: "1|53/53|id=71|3|INV-0100|A9|20|x011|next=4,INV-0101,A11,25,x012",
    },
    Step {
        id: "N08",
        act: |s| probe_after(s, Ser::commit),
        want: "0|53/53|id=71|3|INV-0100|A11|20|x011|next=4,INV-0101,A13,25,x012",
    },
    Step {
        id: "N09",
        act: |s| probe_after(s, Ser::delete),
        want: "0|52/52|id=70|2|INV-0099|A9|15|x010|next=4,INV-0101,A13,25,x012",
    },
    Step {
        id: "N10",
        act: |s| probe_after(s, Ser::new_record),
        want: "1|53/53|id=72|4|INV-0101||25|x012|next=5,INV-0102,A13,30,x013",
    },
    Step {
        id: "N11",
        act: |s| probe_after(s, Ser::commit),
        want: "0|53/53|id=72|4|INV-0101|A13|25|x012|next=5,INV-0102,A15,30,x013",
    },
    Step {
        id: "N12",
        act: |s| {
            ["sN", "fnd::sN", "fnd::t", "fnd::nope", "C::sN", "FND::SN"]
                .iter()
                .map(|n| s.next(n))
                .collect::<Vec<_>>()
                .join("|")
        },
        want: "5|5|||5|5",
    },
    Step {
        id: "R01",
        act: |s| probe_after(s, Ser::new_record),
        want: "1|54/54|id=73|5|INV-0102||30|x013|next=6,INV-0103,A15,35,x014",
    },
    Step {
        id: "R02",
        act: |s| probe_after(s, Ser::revert),
        want: "0|53/53|id=72|4|INV-0101|A13|25|x012|next=6,INV-0103,A15,35,x014",
    },
    Step {
        id: "R03",
        act: |s| probe_after(s, Ser::new_record),
        want: "1|54/54|id=74|6|INV-0103||35|x014|next=7,INV-0104,A15,40,x015",
    },
    Step {
        id: "R04",
        act: |s| probe_after(s, Ser::commit),
        want: "0|54/54|id=74|6|INV-0103|A15|35|x014|next=7,INV-0104,A17,40,x015",
    },
    Step {
        id: "E01",
        act: |s| {
            s.field("eA", DataType::Text, Some((false, "abc", 1)));
            s.field("eB", DataType::Number, Some((false, "-3", 2)));
            // eC (increment −1) and eD (0) were refused: plain fields.
            s.field("eC", DataType::Text, None);
            s.field("eE", DataType::Number, Some((false, "A7", 1)));
            let by = serial_increment_input(1.5).unwrap_or(0);
            s.field("eF", DataType::Text, Some((false, "1", by)));
            s.probe_e()
        },
        want: "||||next=abc,-3,,A7,1|0",
    },
    Step {
        id: "E03",
        act: |s| {
            s.new_record();
            s.probe_e()
        },
        want: "abc|-3|A7|1|next=abc1,-5,,A8,2|1",
    },
    Step {
        id: "E06",
        act: |s| {
            s.commit();
            s.new_record();
            s.probe_e()
        },
        want: "abc1|-5|A8|2|next=abc2,-7,,A9,3|1",
    },
    Step {
        id: "0C",
        act: |s| {
            s.commit();
            let fc = ok(read_fields(&s.f, s.table));
            ["sN", "sT", "sC", "sI", "sZ", "eA", "eB", "eE", "eF"]
                .iter()
                .map(|n| {
                    let f = &fc.fields[&u32::from(s.id(n))];
                    f.side.next_serial.clone().unwrap_or_default()
                })
                .chain([format!(
                    "{:04X}",
                    fc.fields[&u32::from(s.id("eF"))]
                        .definition
                        .map_or(0, |d| d.options().serial_increment())
                )])
                .collect::<Vec<_>>()
                .join(" ")
        },
        want: "9 INV-0106 A21 50 x017 abc2 -7 A9 3 0001",
    },
];

/// Replays the session up to and including step `id`; the results of
/// every step.
fn replay(upto: &str) -> Vec<(&'static str, String, &'static str)> {
    let mut s = Ser::new();
    let mut out = Vec::new();
    for st in STEPS {
        out.push((st.id, (st.act)(&mut s), st.want));
        if st.id == upto {
            break;
        }
    }
    out
}

fn check(id: &str) {
    let got = replay(id);
    match got.last() {
        Some((i, g, w)) if *i == id => assert_eq!(g, w, "{id}"),
        _ => panic!("no vector {id}"),
    }
}

#[test]
fn n01() {
    check("N01");
}
#[test]
fn n02() {
    check("N02");
}
#[test]
fn n03() {
    check("N03");
}
#[test]
fn n04() {
    check("N04");
}
#[test]
fn n05() {
    check("N05");
}
#[test]
fn n06() {
    check("N06");
}
#[test]
fn n07() {
    check("N07");
}
#[test]
fn n08() {
    check("N08");
}
#[test]
fn n09() {
    check("N09");
}
#[test]
fn n10() {
    check("N10");
}
#[test]
fn n11() {
    check("N11");
}
#[test]
fn n12() {
    check("N12");
}
#[test]
fn r01() {
    check("R01");
}
#[test]
fn r02() {
    check("R02");
}
#[test]
fn r03() {
    check("R03");
}
#[test]
fn r04() {
    check("R04");
}
#[test]
fn e01() {
    check("E01");
}
#[test]
fn e03() {
    check("E03");
}
#[test]
fn e06() {
    check("E06");
}
#[test]
fn stored_next_values() {
    check("0C");
}

#[test]
fn rec06_summary() {
    let all = replay("");
    let fail: Vec<_> = all.iter().filter(|(_, g, w)| g != w).collect();
    println!(
        "REC-06 serial vectors: {} passed, {} failed",
        all.len() - fail.len(),
        fail.len()
    );
    for (id, g, w) in &fail {
        println!("  FAILED: {id}: {g:?}, want {w:?}");
    }
    assert!(fail.is_empty());
}

// ------------------------------------------------ beyond the vectors

/// §2.2: the advance rule and the increment limits.
#[test]
fn increment() {
    for (s, by, want) in [
        ("1", 1, "2"),
        ("INV-0099", 1, "INV-0100"),
        ("x009", 1, "x010"),
        ("A7", 2, "A9"),
        ("10", 5, "15"),
        ("abc", 1, "abc1"),
        ("-3", 2, "-5"),
        ("A7B", 1, "A8B"),
        ("99", 1, "100"),
        ("5", 0, "6"),
    ] {
        assert_eq!(next_serial(s, by), want, "{s} + {by}");
    }
    assert_eq!(serial_increment_input(1.5), Ok(1));
    assert_eq!(serial_increment_input(32767.0), Ok(32767));
    for bad in [0.0, -1.0, 32768.0] {
        assert_eq!(serial_increment_input(bad), Err(INCREMENT_ALERT), "{bad}");
    }
}

/// A committed duplicate in one call, and *Set Next Serial Value*.
#[test]
fn duplicate_with_and_setter() {
    use fmstore::records::{AutoContext, WriteWith, duplicate_record_with};
    let mut s = Ser::new();
    s.new_record();
    s.commit();
    let src = s.current().0;
    let ctx = AutoContext {
        user: "",
        account: "",
        date: "",
        time: "",
        timestamp: "",
    };
    let how = WriteWith {
        auto: Some(&ctx),
        ..WriteWith::default()
    };
    let id = ok(duplicate_record_with(&mut s.f, s.table, src, how, lay()));
    s.cur = s.found().len() - 1;
    assert_eq!(id, src + 1);
    assert_eq!(
        s.probe(),
        "0|52/52|id=70|2|INV-0099|A9|15|x010|next=3,INV-0100,A11,20,x011"
    );
    let st = u32::from(s.id("sT"));
    ok(set_next_serial_value(&mut s.f, s.table, st, "Z-001", lay()));
    assert_eq!(s.next("sT"), "Z-001");
    s.new_record();
    assert_eq!(s.value(&s.current().1, "sT"), "Z-001");
    assert_eq!(s.next("sT"), "Z-002");
}

/// v1.1 S01 (file `scr`): *Set Next Serial Value* [`sN`; `100`] moves the
/// next value from 9 to 100; the next records get 100, then 101 (REC-07
/// X01).
#[test]
fn s01() {
    let mut s = Ser::new();
    for _ in 0..8 {
        s.new_record();
        s.commit();
    }
    assert_eq!(s.next("sN"), "9");
    let sn = u32::from(s.id("sN"));
    ok(set_next_serial_value(&mut s.f, s.table, sn, "100", lay()));
    assert_eq!(ok(next_serial_value(&s.f, s.table, "sN")), "100");
    for want in ["100", "101"] {
        s.new_record();
        assert_eq!(s.value(&s.current().1, "sN"), want);
        s.commit();
    }
    assert_eq!(s.next("sN"), "102");
}
