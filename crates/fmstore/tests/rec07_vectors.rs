//! REC-07 v1.0 §3: the 14 vectors X01–X14, replayed in order through
//! [`fmstore::transactions`] on a synthetic copy of the `scr` file: table
//! `fnd` with 56 records (ids 1–56), `t` (record 1 empty, record 5
//! `marié`), the serial `sN` (on creation, next value 9, then 100 by
//! *Set Next Serial Value*, REC-06 S01), the calculation `id` and the
//! global `gS`. Each script is a straight sequence of API calls; the
//! harness keeps `Get ( LastError )` and the `$$L` log as the runtime
//! would. Run with `--nocapture` for the summary.
#![allow(clippy::panic)]

mod common;

use common::Tally;
use fmstore::fields::{
    DataType, Kind, NewField, SideKeys, create_calc_field, create_field, read_fields,
};
use fmstore::header::Header;
use fmstore::options::Options;
use fmstore::record::Record;
use fmstore::records::{
    AutoContext, Browse, FieldInfo, WriteWith, create_record, next_serial_value, read_global,
    record_ids, set_next_serial_value,
};

use fmstore::tables::{Author, create_table};
use fmstore::transactions::{
    FIELD_NOT_MODIFIABLE, Flow, INVALID_STEP, Locks, RECORD_LOCKED, RECORD_MISSING, StepKind,
    Transaction, check_blocks,
};
use fmstore::tree::build_items;
use fmstore::update::Layout;

const WHO: Author<'static> = Author {
    user: "user1ab",
    account: "Admin",
};
const T: u32 = 129;
const CTX: AutoContext<'static> = AutoContext {
    user: "",
    account: "",
    date: "",
    time: "",
    timestamp: "",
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

/// The file, its fields, and one running script.
struct Scr {
    f: Vec<u8>,
    info: FieldInfo,
    t: u16,
    sn: u16,
    id: u16,
    gs: u16,
    /// The window's record.
    b: Browse,
    tx: Transaction,
    /// `Get ( LastError )`.
    last: u16,
    /// `$$L`.
    log: String,
}

impl Scr {
    fn new() -> Self {
        let mut f = ok(build_items(Header::new(0x1000), &[], lay()));
        ok(create_table(&mut f, "fnd", WHO, lay()));
        let mut add = |name: &str, spec: NewField| {
            let id = ok(create_field(&mut f, T, name, &spec, WHO, lay())).0;
            ok(u16::try_from(id))
        };
        let t = add("t", NewField::standard(DataType::Text));
        let mut serial = NewField::standard(DataType::Number);
        serial.options = Options::PLAIN
            .with_serial_on_create(true)
            .with_serial_increment(1);
        serial.side = SideKeys {
            next_serial: Some("9".into()),
            ..SideKeys::default()
        };
        let sn = add("sN", serial);
        let gs = add(
            "gS",
            NewField {
                options: Options::PLAIN.with_global(true),
                ..NewField::standard(DataType::Text)
            },
        );
        let calc = NewField {
            kind: Kind::Calculation,
            ..NewField::standard(DataType::Number)
        };
        let id = ok(create_calc_field(&mut f, T, "id", &calc, &[], WHO, lay())).0;
        let info = ok(FieldInfo::from_catalog(&f, T));
        for i in 1..=56u32 {
            let mut r = Record::default();
            let text = match i {
                1 => String::new(),
                5 => "marié".into(),
                _ => format!("nom {i}"),
            };
            r.fields.entry(t).or_default().insert(1, text);
            ok(create_record(&mut f, T, &r, &info, lay()));
        }
        Scr {
            f,
            info,
            t,
            sn,
            id: ok(u16::try_from(id)),
            gs,
            b: Browse::go(T, 1),
            tx: Transaction::new(),
            last: 0,
            log: String::new(),
        }
    }

    /// A new script: a fresh transaction state and log.
    fn script(&mut self) {
        self.tx = Transaction::new();
        self.log.clear();
        self.last = 0;
    }

    fn log(&mut self, label: &str) {
        self.log += &format!("{label}={}/{};", self.last, self.tx.open_state());
    }

    fn open(&mut self) {
        self.tx.open();
        self.last = 0;
    }

    fn commit_tx(&mut self) {
        ok(self.tx.commit(&mut self.f, &mut self.b, lay()));
        self.last = 0;
    }

    fn revert_tx(&mut self) -> Flow {
        self.last = 0;
        ok(self.tx.revert(&mut self.f, &mut self.b, lay()))
    }

    fn commit_records(&mut self) {
        ok(self.tx.commit_record(&mut self.f, &mut self.b, lay()));
        self.last = 0;
    }

    /// *Nouvel enreg./requête*: the open record is committed first.
    fn new_record(&mut self) {
        self.commit_records();
        let how = WriteWith {
            auto: Some(&CTX),
            ..WriteWith::default()
        };
        let id = ok(self
            .tx
            .create_record(&mut self.f, T, &Record::default(), how, lay()));
        self.b = Browse::created(T, id);
    }

    /// *Définir rubrique*: a calculation gives 201 (and maybe a revert).
    fn set(&mut self, field: u16, text: &str) -> Flow {
        let fc = ok(read_fields(&self.f, T));
        let calc = fc.fields[&u32::from(field)]
            .definition
            .is_some_and(|d| d.kind() == Some(Kind::Calculation));
        if calc {
            self.last = FIELD_NOT_MODIFIABLE;
            return ok(self.tx.error(self.last, &mut self.f, &mut self.b, lay()));
        }
        ok(self
            .b
            .type_value(&mut self.f, &self.info, field, 1, text, lay()));
        self.last = 0;
        Flow::Continue
    }

    /// *Afficher enreg/requête/page* [n].
    fn goto(&mut self, n: usize) -> Flow {
        let ids = ok(record_ids(&self.f, T));
        match ids.get(n.wrapping_sub(1)) {
            Some(&id) => {
                self.commit_records();
                self.b = Browse::go(T, id);
                Flow::Continue
            }
            None => {
                self.last = RECORD_MISSING;
                ok(self.tx.error(self.last, &mut self.f, &mut self.b, lay()))
            }
        }
    }

    fn delete(&mut self) {
        ok(self.tx.delete_record(&mut self.f, T, self.b.id, lay()));
        self.last = 0;
    }

    fn n(&self) -> usize {
        ok(record_ids(&self.f, T)).len()
    }

    fn value(&self, field: u16) -> String {
        ok(self.b.record(&self.f))
            .fields
            .get(&field)
            .and_then(|r| r.get(&1).cloned())
            .unwrap_or_default()
    }

    fn next(&self) -> String {
        ok(next_serial_value(&self.f, T, "sN"))
    }

    /// ` n=… t=… sN=… next=…` after a run.
    fn probe(&self) -> String {
        format!(
            "{} n={} t={} sN={} next={}",
            self.log,
            self.n(),
            self.value(self.t),
            self.value(self.sn),
            self.next()
        )
    }
}

#[test]
fn rec07_vectors() {
    let mut tc = Tally::default(); // §2.2–2.3 open, commit, revert
    let mut te = Tally::default(); // §2.4 revert on error
    let mut tl = Tally::default(); // §2.5 locking
    let mut tg = Tally::default(); // §2.3 globals, §2.1 editor
    let mut s = Scr::new();
    let field_t = s.t;
    let starts = |got: &str, want: &str| got.starts_with(want);

    // REC-06 S01: the next value goes from 9 to 100.
    let before = s.next();
    ok(set_next_serial_value(
        &mut s.f,
        T,
        u32::from(s.sn),
        "100",
        lay(),
    ));
    tc.check("S01", before == "9" && s.next() == "100", || {
        format!("{before} → {}", s.next())
    });

    // X01
    s.script();
    s.open();
    s.log("open");
    s.new_record();
    s.log("new");
    s.set(field_t, "tx1");
    s.log("set");
    s.new_record();
    s.set(field_t, "tx2");
    s.log("new2");
    s.commit_tx();
    s.log("commit");
    let got = s.probe();
    tc.check(
        "X01",
        got == "open=0/1;new=0/1;set=0/1;new2=0/1;commit=0/0; n=58 t=tx2 sN=101 next=102",
        || got.clone(),
    );

    // X02
    s.script();
    s.open();
    s.new_record();
    s.log("new");
    s.set(field_t, "rv");
    let flow = s.revert_tx();
    s.log("commitAfter");
    let got = s.probe();
    tc.check(
        "X02",
        flow == Flow::AfterCommit
            && starts(&got, "new=0/1;commitAfter=0/0; n=58 ")
            && got.ends_with("next=103"),
        || format!("{flow:?} {got}"),
    );

    // X03
    s.script();
    s.tx.set_revert_on_error(true);
    s.open();
    s.new_record();
    s.log("new");
    s.set(field_t, "e1");
    let flow = s.goto(9999);
    s.log("goto9999");
    s.new_record();
    s.log("new2");
    s.commit_tx();
    s.log("commit");
    let got = s.probe();
    te.check(
        "X03",
        flow == Flow::Continue
            && got == "new=0/1;goto9999=101/1;new2=0/1;commit=0/0; n=60 t= sN=104 next=105",
        || format!("{flow:?} {got}"),
    );

    // X04
    s.script();
    s.open();
    s.log("open1");
    s.commit_tx();
    s.log("commit1");
    let got = s.probe();
    tc.check("X04", starts(&got, "open1=0/1;commit1=0/0; n=60 "), || {
        got.clone()
    });

    // X05
    s.script();
    s.goto(1);
    s.open();
    s.set(field_t, "edit-in-tx");
    s.log("set");
    let flow = s.revert_tx();
    s.log("commitAfter");
    let got = s.probe();
    tc.check(
        "X05",
        flow == Flow::AfterCommit && starts(&got, "set=0/1;commitAfter=0/0; n=60 t= "),
        || format!("{flow:?} {got}"),
    );

    // X06
    s.script();
    s.goto(2);
    let deleted = s.b.id;
    s.open();
    s.delete();
    s.log("del");
    let gone = !ok(record_ids(&s.f, T)).contains(&deleted);
    let flow = s.revert_tx();
    s.log("commitAfter");
    let back = ok(record_ids(&s.f, T)).contains(&deleted);
    s.b = Browse::go(T, deleted);
    let got = s.probe();
    tc.check(
        "X06",
        deleted == 2
            && gone
            && back
            && flow == Flow::AfterCommit
            && starts(&got, "del=0/1;commitAfter=0/0; n=60 t=nom 2 "),
        || format!("{flow:?} {gone} {back} {got}"),
    );

    // X07
    s.script();
    s.open();
    s.new_record();
    s.set(field_t, "c1");
    s.commit_records();
    s.log("commitRec");
    let flow = s.revert_tx();
    s.log("commitAfter");
    let got = s.probe();
    tc.check(
        "X07",
        flow == Flow::AfterCommit
            && starts(&got, "commitRec=0/1;commitAfter=0/0; n=60 ")
            && got.ends_with("next=106"),
        || format!("{flow:?} {got}"),
    );

    // X08
    s.script();
    s.tx.set_revert_on_error(false);
    s.open();
    s.new_record();
    s.set(field_t, "e2");
    let flow = s.goto(9999);
    s.log("goto9999");
    s.commit_tx();
    s.log("commit");
    let got = s.probe();
    te.check(
        "X08",
        flow == Flow::Continue && starts(&got, "goto9999=101/1;commit=0/0; n=61 t=e2 sN=106 "),
        || format!("{flow:?} {got}"),
    );

    // X09
    s.script();
    s.tx.set_revert_on_error(true);
    s.open();
    s.new_record();
    s.log("new");
    let id = s.id;
    let flow = s.set(id, "1");
    // Skipped: New, Commit. The log after the block:
    s.log("commit");
    let got = s.probe();
    te.check(
        "X09",
        flow == Flow::AfterCommit
            && starts(&got, "new=0/1;commit=201/0; n=61 ")
            && got.ends_with("next=108"),
        || format!("{flow:?} {got}"),
    );

    // X10: two windows on record 5.
    s.script();
    let mut locks = Locks::default();
    s.goto(5);
    let r5 = s.b.id;
    s.last = 0;
    if let Err(e) = locks.open(1, T, r5) {
        s.last = e;
    }
    s.log("open");
    let w2 = Browse::go(T, r5);
    s.last = 0;
    s.log("newWin");
    s.last = locks.open(2, T, w2.id).err().unwrap_or(0);
    s.log("open2");
    // Set Field opens the record first; locked, nothing is typed.
    s.last = locks.open(2, T, w2.id).err().unwrap_or(0);
    s.log("set2");
    locks.close_window(2);
    s.last = 0;
    s.log("closeWin");
    s.commit_records();
    locks.release(1, T, r5);
    s.log("commit");
    let got = s.probe();
    tl.check(
        "X10",
        starts(
            &got,
            "open=0/0;newWin=0/0;open2=301/0;set2=301/0;closeWin=0/0;commit=0/0; n=61 t=marié ",
        ) && locks.holder(T, r5).is_none()
            && RECORD_LOCKED == 301,
        || got.clone(),
    );

    // X11
    s.script();
    s.tx.set_revert_on_error(false);
    s.open();
    s.new_record();
    s.log("new");
    let flow = s.set(id, "1");
    s.log("setCalc");
    s.new_record();
    s.log("new2");
    s.commit_tx();
    s.log("commit");
    let got = s.probe();
    te.check(
        "X11",
        flow == Flow::Continue
            && got == "new=0/1;setCalc=201/1;new2=0/1;commit=0/0; n=63 t= sN=109 next=110",
        || format!("{flow:?} {got}"),
    );

    // X12: no revert-on-error step; the previous script's Non is gone.
    s.script();
    s.open();
    s.new_record();
    s.log("new");
    let flow = s.set(id, "1");
    s.log("commit");
    let got = s.probe();
    te.check(
        "X12",
        flow == Flow::AfterCommit
            && starts(&got, "new=0/1;commit=201/0; n=63 ")
            && got.ends_with("next=111"),
        || format!("{flow:?} {got}"),
    );

    // X13: a global set in a reverted block keeps its value, in t/08.
    s.script();
    let gs = s.gs;
    s.set(gs, "before");
    s.open();
    s.set(gs, "inTx");
    let inside = (
        ok(read_global(&s.f, T, gs)).unwrap_or_default(),
        s.b.open_state(),
    );
    let flow = s.revert_tx();
    let after = ok(read_global(&s.f, T, gs)).unwrap_or_default();
    tg.check(
        "X13",
        inside == ("inTx".into(), 0) && flow == Flow::AfterCommit && after == "inTx" && s.n() == 63,
        || format!("{inside:?} {after} n={}", s.n()),
    );

    // X14: the script editor.
    use StepKind::{Commit, Open, Other, Revert};
    let ends_with_revert = check_blocks(&[Open, Other, Revert]);
    let nested = check_blocks(&[Open, Open, Commit, Commit]);
    let good = check_blocks(&[Open, Other, Revert, Other, Commit, Open, Commit]);
    tg.check(
        "X14",
        ends_with_revert == Err(INVALID_STEP)
            && nested == Err("Action de script incorrecte.")
            && good.is_ok(),
        || format!("{ends_with_revert:?} {nested:?} {good:?}"),
    );

    for (name, t) in [
        ("REC-07 §2.2–2.3 open, commit, revert", &tc),
        ("REC-07 §2.4 revert on error", &te),
        ("REC-07 §2.5 locking", &tl),
        ("REC-07 §2.1, §2.3 editor and globals", &tg),
    ] {
        t.report(name);
    }
}

/// [`fmstore::transactions::reverts_on_error`] (v1.3 §2.4): 201, 301, 503
/// and 509 revert; 101, 112, 400 and 401 do not (X26–X29).
#[test]
fn revert_on_error_codes() {
    use fmstore::transactions::reverts_on_error;
    for c in [201, 301, 503, 509] {
        assert!(reverts_on_error(c), "{c}");
    }
    for c in [0, 101, 112, 400, 401, 5001] {
        assert!(!reverts_on_error(c), "{c}");
    }
}

/// v1.3 §2.1 (X24, X25): Commit needs its Open; Revert stands anywhere.
#[test]
fn editor_check_v13() {
    use StepKind::{Commit, Open, Other, Revert};
    assert_eq!(check_blocks(&[Commit]), Err(INVALID_STEP));
    assert_eq!(check_blocks(&[Open, Commit, Commit]), Err(INVALID_STEP));
    assert_eq!(check_blocks(&[Revert, Other]), Ok(()));
    assert_eq!(check_blocks(&[Open, Commit, Revert, Other]), Ok(()));
}

/// v1.3 §2.9 (X32, X36–X41): the code counts in 5000–5499 only.
#[test]
fn revert_options_v13() {
    use fmstore::transactions::revert_error;
    let at = "d2\rAnnuler la transaction\r8";
    assert_eq!(
        revert_error(Some("5001"), "boom", at),
        (5001, format!("{at}\rboom"))
    );
    assert_eq!(revert_error(Some("5499"), "", at), (5499, at.into()));
    for c in [Some("42"), Some("5500"), Some("abc"), None] {
        assert_eq!(revert_error(c, "msg", at), (0, String::new()), "{c:?}");
    }
}
