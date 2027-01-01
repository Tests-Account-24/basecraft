//! APP-02 v1.1 vectors: key `02 18` (§2.1 samples, A01–A13, §2.6 O1–O6) through
//! [`fmstore::file_options`], and the trigger order (A14, A15, §2.3)
//! through [`fmstore::runtime`] on a synthetic file: table `fnd` with a
//! text field `log` and one record, layouts `fnd` and `P`, and the six
//! logging scripts. Window 1 is named `app`, the others `second`. Run with
//! `--nocapture` for the summary.
#![allow(clippy::panic)]

mod common;

use cal01::Value;
use common::Tally;
use fmstore::fields::{DataType, NewField, create_field};
use fmstore::file_options::{FileOptions, Flags, TextEntry, read_file_options, write_file_options};
use fmstore::header::Header;
use fmstore::layouts::{NewKind, create_layout};
use fmstore::occurrences::read_occurrences;
use fmstore::record::Record;
use fmstore::records::{FieldInfo, create_record};
use fmstore::runtime::{Calc, Runtime};
use fmstore::scripts::{
    self, FieldRef, ScriptDef, Step, close_window, commit_records, create_script, new_window,
    set_field, set_variable,
};
use fmstore::tables::{Author, create_table};
use fmstore::tree::build_items;
use fmstore::update::Layout;

const WHO: Author<'static> = Author {
    user: "user1ab",
    account: "Admin",
};
const T: u32 = 129;

fn ok<T, E: std::fmt::Debug>(r: Result<T, E>) -> T {
    match r {
        Ok(v) => v,
        Err(e) => panic!("unexpected error: {e:?}"),
    }
}

fn lay() -> Layout {
    Layout::default()
}

fn hex(s: &str) -> Vec<u8> {
    let s: String = s.split_whitespace().collect();
    (0..s.len())
        .step_by(2)
        .map(|i| ok(u8::from_str_radix(&s[i..i + 2], 16)))
        .collect()
}

const NO_TRIGGER: &str =
    "0000 8403 0101 00 00 020102 0001000000010000 0200 00 00 00000000 00 00640001 00 00";
const SIX: &str = "0000 021C 0101 020103 020104 020101 0001000000010000 0200 020105 020106 \
                   00000000 020107 00640001 020108 00";

fn samples(t: &mut Tally) {
    let a = hex(NO_TRIGGER);
    let b = hex(SIX);
    let da = FileOptions::decode(&a);
    let db = FileOptions::decode(&b);
    t.check(
        "§2.1 no trigger: 34 bytes, round-trip",
        a.len() == 34 && da.as_ref().map(FileOptions::encode) == Some(a.clone()),
        || format!("{da:?}"),
    );
    t.check(
        "§2.1 no trigger: fields",
        da.as_ref().is_some_and(|o| {
            o.flags == Flags::default()
                && o.flags.word() == 0x8403
                && o.open_layout == Some(2)
                && o.on_first_window_open.is_none()
                && o.on_window_transaction.is_none()
                && o.transaction_field == [0]
        }) && da.as_ref().map(|o| FileOptions {
            open_layout: None,
            ..o.clone()
        }) == Some(FileOptions::default()),
        || format!("{da:?}"),
    );
    t.check(
        "§2.1 six triggers: 46 bytes, round-trip",
        b.len() == 46 && db.as_ref().map(FileOptions::encode) == Some(b.clone()),
        || format!("{db:?}"),
    );
    t.check(
        "§2.1 six triggers: references",
        db.as_ref().is_some_and(|o| {
            [
                o.on_first_window_open,
                o.on_last_window_close,
                o.open_layout,
                o.on_window_open,
                o.on_window_close,
                o.on_file_av_player_change,
                o.on_window_transaction,
            ] == [3, 4, 1, 5, 6, 7, 8].map(Some)
                && o.flags.word() == 0x021C
        }),
        || format!("{db:?}"),
    );
    // The key form of SCR-01 §2.3.1 and SCR-04 §2.5 (128, 141, 163), and
    // the plain big-endian one BaseCraft wrote before, read only.
    let plain = FileOptions::default().encode();
    for (id, form, old) in [
        (127, "02 01 7F", "02 01 7F"),
        (128, "03 02 8000", "02 01 80"),
        (141, "03 02 800D", "02 01 8D"),
        (163, "03 02 8023", "02 01 A3"),
        (300, "03 02 80AC", "03 01 012C"),
        (0x1234, "03 02 91B4", "03 01 1234"),
    ] {
        let o = FileOptions {
            on_first_window_open: Some(id),
            ..FileOptions::default()
        };
        let with = |r: &str| [&plain[..6], &hex(r), &plain[7..]].concat();
        let e = o.encode();
        t.check(
            &format!("§2.1 reference to {id}: {form}"),
            e == with(form)
                && FileOptions::decode(&e).as_ref() == Some(&o)
                && FileOptions::decode(&with(old)).as_ref() == Some(&o),
            || format!("{e:02X?}"),
        );
    }
    // §2.6 O6: the 32-byte form reads as the 34-byte one, written as 34.
    let short = FileOptions::decode(&a[..32]);
    t.check(
        "O6 32-byte form: empty OnWindowTransaction and field, written as 34",
        short.as_ref().map(FileOptions::encode) == Some(a.clone()) && short == da,
        || format!("{short:?}"),
    );
    // Older files' values end right after OnWindowClose; their triggers and
    // opening layout are read.
    let older = [(NO_TRIGGER, 23), (SIX, 31)].map(|(s, end)| {
        let all = hex(s);
        (FileOptions::decode(&all[..end]), FileOptions::decode(&all))
    });
    let want = older.clone().map(|(_, full)| {
        full.map(|f| FileOptions {
            on_file_av_player_change: None,
            on_window_transaction: None,
            ..f
        })
    });
    t.check(
        "older form without OnFileAVPlayerChange",
        older
            .iter()
            .zip(&want)
            .all(|(o, w)| o.0.is_some() && o.0 == *w),
        || format!("{older:?}"),
    );
    t.check(
        "malformed refused",
        FileOptions::decode(&a[..20]).is_none()
            && FileOptions::decode(&hex("0000 8403 0101 0202 03")).is_none(),
        || "decode".into(),
    );
}

/// A01–A13: each option changed alone, in the spec's order.
fn words(t: &mut Tally) {
    let mut o = FileOptions::decode(&hex(NO_TRIGGER)).unwrap_or_default();
    let mut step = |id: &str, want: u16, layout: u32, f: &dyn Fn(&mut FileOptions)| {
        f(&mut o);
        let enc = o.encode();
        let back = FileOptions::decode(&enc);
        t.check(
            id,
            o.flags.word() == want
                && enc[2..4] == want.to_be_bytes()
                && o.open_layout == Some(layout)
                && back.as_ref() == Some(&o)
                && back.is_some_and(|b| b.flags == Flags::from_word(want)),
            || format!("{:04X} {enc:02X?}", o.flags.word()),
        );
    };
    step("A01 default 8403", 0x8403, 2, &|_| {});
    step("A02 layout P, toolbars hidden: C443", 0xC443, 2, &|o| {
        o.flags.switch_layout = true;
        o.flags.hide_toolbars = true;
    });
    step("A03 layout fnd: C443, 020101", 0xC443, 1, &|o| {
        o.open_layout = Some(1)
    });
    step("A04 toolbars shown: 8443", 0x8443, 1, &|o| {
        o.flags.hide_toolbars = false
    });
    step("A05 default fields off: 0443", 0x0443, 1, &|o| {
        o.flags.default_fields = false
    });
    step("A06 underline off: 0453", 0x0453, 1, &|o| {
        o.flags.underline_questionable = false
    });
    step("A07 smart quotes: 045B", 0x045B, 1, &|o| {
        o.flags.smart_quotes = true
    });
    step("A08 Asian line break off: 045A", 0x045A, 1, &|o| {
        o.flags.asian_line_breaking = false
    });
    step("A09 Latin line break off: 0458", 0x0458, 1, &|o| {
        o.flags.roman_line_breaking = false
    });
    step("A10 IME overwrite: 045C", 0x045C, 1, &|o| {
        o.flags.ime_overwrite = true
    });
    step("A11 file settings: 005C", 0x005C, 1, &|o| {
        o.flags.text_entry = TextEntry::File
    });
    step("A12 ask: 025C", 0x025C, 1, &|o| {
        o.flags.text_entry = TextEntry::Ask
    });
    step(
        "A13 switch layout off: 021C, reference kept",
        0x021C,
        1,
        &|o| o.flags.switch_layout = false,
    );
    // The A13 state with the six triggers is the §2.1 sample.
    o.on_first_window_open = Some(3);
    o.on_last_window_close = Some(4);
    o.on_window_open = Some(5);
    o.on_window_close = Some(6);
    o.on_file_av_player_change = Some(7);
    o.on_window_transaction = Some(8);
    t.check(
        "A13 + triggers 3–8 = §2.1 sample",
        o.encode() == hex(SIX),
        || format!("{:02X?}", o.encode()),
    );
    let other = Flags::from_word(0x2803);
    t.check(
        "unknown bits kept",
        other.word() == 0x2803 && other.other == 0x2800,
        || format!("{other:?}"),
    );
}

// ---- the runtime ----

fn c(src: &str) -> scripts::Calc {
    scripts::Calc {
        source: src.as_bytes().to_vec(),
        exec: src.as_bytes().to_vec(),
    }
}

fn text(v: &Value) -> String {
    match v {
        Value::Text(s) => s.clone(),
        v => v.to_text(fmlocale::fr_fr()),
    }
}

/// `LOG name`: the log field + `name@window/record;`. `COUNT`: `$$owt`
/// + 1. `PARAM`: `$$p` + `[parameter]`.
struct Log {
    log: u16,
}

impl Log {
    fn field(&self, rt: &Runtime) -> String {
        rt.window()
            .record
            .record(&rt.file)
            .ok()
            .and_then(|r| r.fields.get(&self.log)?.get(&1).cloned())
            .unwrap_or_default()
    }
}

impl Calc for Log {
    fn eval(&mut self, f: &scripts::Calc, rt: &mut Runtime) -> Result<Value, u16> {
        let src = String::from_utf8_lossy(&f.source).into_owned();
        let v = |s: String| Ok(Value::Text(s));
        if let Some(name) = src.strip_prefix("LOG ") {
            let w = if rt.window().id == 1 { "app" } else { "second" };
            let n = rt.record_number();
            return v(format!("{}{name}@{w}/{n};", self.field(rt)));
        }
        match src.as_str() {
            "COUNT" => {
                let n: u32 = text(&rt.variable("$$owt", 1)).parse().unwrap_or(0);
                v((n + 1).to_string())
            }
            "PARAM" => v(format!(
                "{}[{}]",
                text(&rt.variable("$$p", 1)),
                text(&rt.script_parameter())
            )),
            s => v(s.trim_matches('"').into()),
        }
    }
    fn text(&self, v: &Value) -> String {
        text(v)
    }
    fn truth(&self, v: &Value) -> bool {
        let s = text(v);
        !s.is_empty() && s != "0"
    }
}

struct App {
    f: Vec<u8>,
    log: FieldRef,
    layouts: (u32, u32),
}

fn sv(name: &str, src: &str) -> Step {
    set_variable(name, c(src), c("1"))
}

impl App {
    fn new() -> Self {
        let mut f = ok(build_items(Header::new(0x1000), &[], lay()));
        ok(create_table(&mut f, "fnd", WHO, lay()));
        let occ = ok(read_occurrences(&f))
            .into_iter()
            .find(|(_, o)| o.def.as_ref().is_some_and(|d| d.table == T))
            .map(|(id, _)| id)
            .unwrap_or_else(|| panic!("no occurrence"));
        let field = ok(create_field(
            &mut f,
            T,
            "log",
            &NewField::standard(DataType::Text),
            WHO,
            lay(),
        ))
        .0;
        let info = ok(FieldInfo::from_catalog(&f, T));
        ok(create_record(&mut f, T, &Record::default(), &info, lay()));
        let l1 = ok(create_layout(
            &mut f,
            "fnd",
            occ,
            NewKind::Form,
            true,
            None,
            WHO,
            lay(),
        ));
        let l2 = ok(create_layout(
            &mut f,
            "P",
            occ,
            NewKind::Form,
            true,
            None,
            WHO,
            lay(),
        ));
        App {
            f,
            log: FieldRef {
                occurrence: occ,
                field,
            },
            layouts: (l1, l2),
        }
    }

    fn script(&mut self, name: &str, steps: Vec<Step>) -> u32 {
        let def = ScriptDef {
            name: name.into(),
            in_menu: true,
            full_access: false,
            steps,
        };
        ok(create_script(&mut self.f, &def, None, WHO, lay()))
    }

    /// A logging trigger script: parameter check, log, commit.
    fn logger(&mut self, name: &str) -> u32 {
        let steps = vec![
            sv("$$p", "PARAM"),
            set_field(self.log, c(&format!("LOG {name}"))),
            commit_records(false),
        ];
        self.script(name, steps)
    }
}

/// The §3 file: six triggers (TWT only counts, or commits too when
/// `twt_commits`), options written to `02 18`.
fn triggered(twt_commits: bool, flags: Flags) -> (App, FileOptions) {
    let mut app = App::new();
    let mut o = FileOptions {
        flags,
        open_layout: Some(app.layouts.1),
        ..FileOptions::default()
    };
    o.on_first_window_open = Some(app.logger("TFW"));
    o.on_last_window_close = Some(app.logger("TLW"));
    o.on_window_open = Some(app.logger("TWO"));
    o.on_window_close = Some(app.logger("TWC"));
    o.on_file_av_player_change = Some(app.logger("TAV"));
    let mut twt = vec![sv("$$owt", "COUNT")];
    if twt_commits {
        twt.push(set_field(app.log, c("LOG TWT")));
        twt.push(commit_records(false));
    }
    o.on_window_transaction = Some(app.script("TWT", twt));
    ok(write_file_options(&mut app.f, &o, lay()));
    (app, o)
}

fn var(rt: &Runtime, n: &str) -> String {
    text(&rt.variable(n, 1))
}

fn runtime(t: &mut Tally) {
    let (app, o) = triggered(false, Flags::default());
    t.check(
        "§2.1 written and read back",
        ok(read_file_options(&app.f)).as_ref() == Some(&o),
        || "02 18".into(),
    );
    let tf = ok(u16::try_from(app.log.field));
    let mut calc = Log { log: tf };
    let mut rt = ok(Runtime::new(app.f.clone(), lay(), T));

    // A14: open, then close.
    let code = ok(rt.open_file(&mut calc));
    let opened = calc.field(&rt);
    t.check(
        "A14 open: TFW then TWO",
        code == 0 && opened == "TFW@app/1;TWO@app/1;",
        || opened.clone(),
    );
    t.check(
        "§2.3 OnWindowTransaction after each commit of the opening (2)",
        var(&rt, "$$owt") == "2",
        || var(&rt, "$$owt"),
    );
    t.check(
        "§2.3 Get ( ScriptParameter ) empty in file triggers",
        var(&rt, "$$p") == "[][]",
        || var(&rt, "$$p"),
    );
    t.check(
        "O4 option 0040 off: the named layout is still applied",
        rt.window().layout == Some(app.layouts.1),
        || format!("{:?}", rt.window().layout),
    );
    ok(rt.close_file(&mut calc));
    let closed = calc.field(&rt);
    t.check(
        "A14 close: TWC then TLW",
        closed == format!("{opened}TWC@app/1;TLW@app/1;") && var(&rt, "$$owt") == "4",
        || format!("{closed} owt={}", var(&rt, "$$owt")),
    );

    // A15: reopened, New Window, Close Window (public operations).
    let mut rt = ok(Runtime::new(rt.file.clone(), lay(), T));
    ok(rt.open_file(&mut calc));
    let before = calc.field(&rt);
    ok(rt.new_window_run(&mut calc));
    ok(rt.close_window_run(&mut calc));
    let log = calc.field(&rt);
    t.check(
        "A15 New Window / Close Window: TWO@second, TWC@second only",
        log == format!("{before}TWO@second/1;TWC@second/1;") && rt.windows().len() == 1,
        || log.clone(),
    );

    // A15 through the script steps.
    let mut app2 = App {
        f: rt.file.clone(),
        ..App::new()
    };
    let s = app2.script("nw", vec![new_window(), sv("$$mid", "x"), close_window()]);
    let mut rt = ok(Runtime::new(app2.f, lay(), T));
    rt.file_options = Some(o.clone());
    let before = calc.field(&rt);
    ok(rt.run(s, Value::empty(), &mut calc));
    let log = calc.field(&rt);
    t.check(
        "A15 by script steps",
        log == format!("{before}TWO@second/1;TWC@second/1;")
            && var(&rt, "$$mid") == "x"
            && var(&rt, "$$owt") == "2"
            && rt.windows().len() == 1,
        || format!("{log} owt={}", var(&rt, "$$owt")),
    );

    // Re-entry: TWT's own commit does not run it again.
    let (app, _) = triggered(true, Flags::default());
    let mut rt = ok(Runtime::new(app.f, lay(), T));
    ok(rt.open_file(&mut calc));
    let log = calc.field(&rt);
    t.check(
        "§2.3 OnWindowTransaction not re-entered by its own commit",
        log == "TFW@app/1;TWT@app/1;TWO@app/1;TWT@app/1;" && var(&rt, "$$owt") == "2",
        || format!("{log} owt={}", var(&rt, "$$owt")),
    );
    // A commit outside a script: run_pending.
    ok(rt.commit_records());
    rt.set_variable("$$owt", 1, Value::empty());
    ok(rt.run_pending(&mut calc));
    t.check(
        "no open record: no commit, no OnWindowTransaction",
        var(&rt, "$$owt").is_empty(),
        || var(&rt, "$$owt"),
    );

    // Open layout with « Activer le modèle ».
    let flags = Flags {
        switch_layout: true,
        ..Flags::default()
    };
    let (app, _) = triggered(false, flags);
    let p = app.layouts.1;
    let mut rt = ok(Runtime::new(app.f, lay(), T));
    ok(rt.open_file(&mut calc));
    t.check(
        "O1 option 0040: open layout applied before the triggers",
        rt.window().layout == Some(p) && calc.field(&rt).starts_with("TFW@app/1;"),
        || format!("{:?}", rt.window().layout),
    );
    // O2: the 10-byte group's second byte `02` changes nothing.
    let (mut app, mut o) = triggered(false, flags);
    o.fixed2[1] = 2;
    ok(write_file_options(&mut app.f, &o, lay()));
    let mut rt = ok(Runtime::new(app.f, lay(), T));
    ok(rt.open_file(&mut calc));
    t.check(
        "O2 group byte 02: same layout",
        rt.window().layout == Some(app.layouts.1),
        || format!("{:?}", rt.window().layout),
    );

    // No options: nothing runs.
    let app = App::new();
    let mut rt = ok(Runtime::new(app.f, lay(), T));
    ok(rt.open_file(&mut calc));
    ok(rt.close_file(&mut calc));
    t.check(
        "no key 02 18: no trigger",
        rt.file_options.is_none() && calc.field(&rt).is_empty(),
        || calc.field(&rt),
    );
}

#[test]
fn app02_vectors() {
    let mut t = Tally::default();
    samples(&mut t);
    words(&mut t);
    runtime(&mut t);
    t.report("APP-02 v1.1");
}
