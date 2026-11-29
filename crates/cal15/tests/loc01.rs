//! LOC-01 vectors that go through cal15 (§3.2, §3.2b, §3.3, §3.4, §3.5).
//! The TSV files are generated from the spec by
//! `crates/locale/tests/extract_loc01.py`.
//!
//! Calculations run in the file locale (§2.4). Data entry, find requests
//! and display run in the active locale: the en-US file (state 0) or the
//! French system (state 1).

use cal15::eval::evaluate;
use cal15::{AsLocale, Ctx, LocaleElements, Num, Value, call};

/// A file locale as its LOC-01 elements.
type Loc = &'static LocaleElements;
use fmlocale::{AskChoice, DataEntryOption, UseSystemFormats};
use std::collections::BTreeMap;

fn ctx(locale: Loc) -> Ctx<Loc> {
    Ctx {
        locale,
        current_year: 2026,
    }
}

fn locale(file: &str) -> Loc {
    match file {
        "fr-FR" => fmlocale::fr_fr(),
        "en-US" => fmlocale::en_us(),
        "de-DE" => fmlocale::de_de(),
        "ja-JP" => fmlocale::ja_jp(),
        _ => fmlocale::fr_custom(),
    }
}

/// `(text, error code)` of an evaluated expression, as in the Data Viewer.
fn eval(expr: &str, loc: Loc) -> Result<Value, String> {
    evaluate(expr, &ctx(loc), &|_| None).map_err(|e| format!("{e:?}"))
}

fn text_of(v: &Value, loc: Loc) -> String {
    match v {
        Value::Error(_) => "?".into(),
        v => v.to_text(loc),
    }
}

fn err_of(v: &Value) -> u32 {
    match v {
        Value::Error(e) => *e,
        _ => 0,
    }
}

/// The number of `v`, compared by value with `want` (CAL-02 text forms).
fn number_is(v: &Value, want: &str, loc: Loc) -> bool {
    let got = call("GetAsNumber", std::slice::from_ref(v), &ctx(loc));
    match want {
        "?" => matches!(got, Value::Error(_)),
        w => {
            matches!((got, Num::parse_exact(w, loc.decimal_sep())), (Value::Number(g), Some(n)) if g == n)
        }
    }
}

#[derive(Default)]
struct Tally {
    // section -> (passed, skipped, failed)
    rows: BTreeMap<&'static str, (u32, u32, u32)>,
    failures: Vec<String>,
    skips: Vec<String>,
}

impl Tally {
    fn record(&mut self, sec: &'static str, id: &str, r: Result<(), String>) {
        let e = self.rows.entry(sec).or_default();
        match r {
            Ok(()) => e.0 += 1,
            Err(m) => {
                e.2 += 1;
                self.failures.push(format!("{id}: {m}"));
            }
        }
    }
    fn skip(&mut self, sec: &'static str, id: &str, why: &str) {
        self.rows.entry(sec).or_default().1 += 1;
        self.skips.push(format!("{id}: {why}"));
    }
    fn finish(self) {
        println!(
            "{:<10} {:>6} {:>7} {:>6}",
            "section", "passed", "skipped", "failed"
        );
        for (k, (p, s, f)) in &self.rows {
            println!("{k:<10} {p:>6} {s:>7} {f:>6}");
        }
        for s in &self.skips {
            println!("SKIP {s}");
        }
        for f in &self.failures {
            println!("FAIL {f}");
        }
        assert!(
            self.failures.is_empty(),
            "{} vector(s) failed",
            self.failures.len()
        );
    }
}

fn rows(tsv: &str) -> impl Iterator<Item = Vec<&str>> {
    tsv.lines().skip(1).map(|l| l.split('\t').collect())
}

/// §3.2 and §3.5 probe cells: `text`, `text [number]` or `error n`.
fn probe(expr: &str, file: &str, cell: &str) -> Result<(), String> {
    let loc = locale(file);
    let v = eval(expr, loc)?;
    let (text, err) = (text_of(&v, loc), err_of(&v));
    let ok = if let Some(code) = cell.strip_prefix("error ") {
        text == "?" && err.to_string() == code
    } else if let Some((t, n)) = cell.strip_suffix(']').and_then(|c| c.split_once(" [")) {
        text == t && err == 0 && number_is(&v, n, loc)
    } else {
        text == cell && err == 0
    };
    if ok {
        Ok(())
    } else {
        Err(format!(
            "{file} `{expr}`: got {text:?} err {err}, want {cell}"
        ))
    }
}

fn probes(t: &mut Tally) {
    for r in rows(include_str!("loc01_probes.tsv")) {
        let (id, expr, file, cell) = (r[0], r[1], r[2], r[3]);
        let sec = if id.starts_with("LC") { "3.2" } else { "3.5" };
        let id = format!("{id} {file}");
        match expr {
            "Get(UseSystemFormatsState)" => {
                // A new file has the default option (§3.3 ST-A).
                let f = locale(file).elements();
                let s = UseSystemFormats::on_open(DataEntryOption::default(), f, f, || {
                    AskChoice::System
                });
                let r = (s.state().to_string() == cell)
                    .then_some(())
                    .ok_or(format!("state {}", s.state()));
                t.record(sec, &id, r);
            }
            "Get(SystemLanguage)" | "Get(ApplicationLanguage)" => t.skip(
                sec,
                &id,
                "system/application language: not a locale element (LOC-02, host state)",
            ),
            _ => t.record(sec, &id, probe(expr, file, cell)),
        }
    }
}

fn custom(t: &mut Tally) {
    let loc = locale("fr-custom");
    for r in rows(include_str!("loc01_cu.tsv")) {
        let (id, expr, text, number, err) = (r[0], r[1], r[2], r[3], r[4]);
        let res = eval(expr, loc).and_then(|v| {
            let (gt, ge) = (text_of(&v, loc), err_of(&v));
            if gt == text && ge.to_string() == err && number_is(&v, number, loc) {
                Ok(())
            } else {
                Err(format!("`{expr}`: got {gt:?} err {ge}"))
            }
        });
        t.record("3.2b", id, res);
    }
}

/// `Misc.Active` read from the JSON text.
fn active_in(json: &str) -> &'static str {
    match json.split("\"Active\" : ").nth(1) {
        Some(r) if r.starts_with("true") => "1",
        _ => "0",
    }
}

fn state(t: &mut Tally) {
    let (file, system) = (fmlocale::en_us(), fmlocale::fr_fr());
    let open =
        |o: DataEntryOption, a: AskChoice| UseSystemFormats::on_open(o, file, system, move || a);
    for r in rows(include_str!("loc01_state.tsv")) {
        let id = r[0];
        let s = match id {
            "ST-A" => open(DataEntryOption::AlwaysSystem, AskChoice::System),
            "ST-B" => {
                let mut s = open(DataEntryOption::AlwaysSystem, AskChoice::System);
                s.toggle();
                s
            }
            "ST-C" => {
                let mut s = open(DataEntryOption::AlwaysSystem, AskChoice::System);
                s.option_changed(DataEntryOption::AlwaysFile);
                s
            }
            "ST-D" => open(DataEntryOption::AlwaysFile, AskChoice::System),
            "ST-E" => open(DataEntryOption::Ask, AskChoice::File),
            _ => open(DataEntryOption::Ask, AskChoice::System),
        };
        let calc = eval("GetAsText(Date(1;2;2019))", fmlocale::en_us())
            .map(|v| text_of(&v, fmlocale::en_us()));
        let got = [
            s.state().to_string(),
            active_in(&s.file_locale_elements(file)).to_string(),
            active_in(&s.system_locale_elements(system)).to_string(),
            calc.unwrap_or_default(),
        ];
        let ok =
            got[0] == r[1] && got[1] == r[2] && (r[3] == "—" || got[2] == r[3]) && got[3] == r[4];
        let res = if ok {
            Ok(())
        } else {
            Err(format!("got {got:?}"))
        };
        t.record("3.3", id, res);
    }
}

fn active(state: &str) -> Loc {
    if state == "1" {
        fmlocale::fr_fr()
    } else {
        fmlocale::en_us()
    }
}

/// A typed text parsed into a field of type `field` with the active locale.
fn entered(field: &str, typed: &str, loc: Loc) -> Value {
    let f = match field {
        "dE" => "GetAsDate",
        "tE" => "GetAsTime",
        "sE" => "GetAsTimestamp",
        _ => "GetAsNumber",
    };
    let v = call(f, &[Value::Text(typed.into())], &ctx(loc));
    // A field stores the value, not the display attributes of the text.
    match v {
        Value::Date { serial, .. } => Value::Date { serial, sep: None },
        Value::Time { micros, .. } => Value::Time {
            micros,
            twelve_hour: false,
            hour_only: false,
        },
        Value::Timestamp(us, _) => Value::Timestamp(us, None),
        v => v,
    }
}

fn entry_and_display(t: &mut Tally) {
    let entry: Vec<Vec<&str>> = rows(include_str!("loc01_entry.tsv")).collect();
    let mut stored: BTreeMap<(&str, &str), Value> = BTreeMap::new();
    for r in &entry {
        let (id, field, typed, state, value, calc) = (r[0], r[1], r[2], r[3], r[4], r[5]);
        let v = entered(field, typed, active(state));
        stored.insert((state, field), v.clone());
        let mut ok = number_is(&v, value, fmlocale::en_us());
        if calc == "—" {
        } else if field == "nE" && state == "0" {
            t.skips.push(format!(
                "{id} calc text: a number entered with state 0 keeps its typed form `1,5` (rule not established, §2.4 🔸); value checked"
            ));
        } else {
            ok &= text_of(&v, fmlocale::en_us()) == calc;
        }
        let res = if ok {
            Ok(())
        } else {
            Err(format!("got {v:?}"))
        };
        t.record("3.4 DE", id, res);
    }

    for r in rows(include_str!("loc01_find.tsv")) {
        let (id, state, record) = (r[0], r[1], r[3]);
        let want = entry.iter().find(|e| e[0] == record).map(|e| e[3]);
        let request = entered("dE", "1/2/2019", active(state));
        let found: Vec<&str> = ["1", "0"]
            .into_iter()
            .filter(|s| stored.get(&(*s, "dE")) == Some(&request))
            .collect();
        let res = if found.len() == 1 && want == Some(found[0]) {
            Ok(())
        } else {
            Err(format!("found records of state {found:?}"))
        };
        t.record("3.4 FN", id, res);
    }

    let ctm = eval("GetAsTime(\"2:30 PM\")", fmlocale::en_us());
    for r in rows(include_str!("loc01_display.tsv")) {
        let (id, record, loc) = (r[0], r[1], active(r[2]));
        let rec_state = if record.starts_with("DE01") { "1" } else { "0" };
        let mut bad = Vec::new();
        for (field, want) in ["dE", "nE", "tE", "sE", "cTm"].iter().zip(&r[3..]) {
            if rec_state == "0" && matches!(*field, "nE" | "sE") {
                t.skips.push(format!(
                    "{id} {field}: a value entered with state 0 is shown in its typed form `{want}` (display rule not established, §2.4 🔸, LAY-03)"
                ));
                continue;
            }
            let v = if *field == "cTm" {
                ctm.clone().unwrap_or(Value::Error(0))
            } else {
                stored[&(rec_state, *field)].clone()
            };
            let got = text_of(&v, loc);
            if got != *want {
                bad.push(format!("{field} {got:?} want {want:?}"));
            }
        }
        let res = if bad.is_empty() {
            Ok(())
        } else {
            Err(bad.join("; "))
        };
        t.record("3.4 DS", id, res);
    }
}

#[test]
fn loc01_vectors() {
    let mut t = Tally::default();
    probes(&mut t);
    custom(&mut t);
    state(&mut t);
    entry_and_display(&mut t);
    t.finish();
}
