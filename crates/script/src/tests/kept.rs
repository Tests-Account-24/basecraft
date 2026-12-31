//! Values a step reads, writes back or passes on, in a French file (D/M/Y
//! dates, decimal comma) and on a repetition other than the first: none is
//! changed or lost on the way.

use super::datafiles::{FileHost, host, run, st};
use super::steps::{calc, exit_c, go, rawp, var_c};
use super::*;
use crate::files::encode_path_list;
use crate::steps::sid;
use fmp12::schema::{DataType, DateOrder, Locale};
use fmp12::schema_edit::FieldSpec;

const WHOLE: u32 = 0x1000;
const SILENT: u32 = 0x80;

/// A French file made with the schema editor: `Keep` with Nom (text),
/// Echu (date) and Prix (number), three repetitions each. Three records.
struct Keep {
    h: TestHost,
    t: u32,
    to: u32,
    nom: u32,
    echu: u32,
    prix: u32,
}

fn french() -> Locale {
    Locale {
        language: 24,
        date_order: DateOrder::Dmy,
        decimal: ',',
        am: String::new(),
        pm: String::new(),
        ..Locale::default()
    }
}

fn keep_with(change: impl Fn(&mut FieldSpec)) -> Keep {
    // The file's formats are the active ones (LOC-01 §2.4.1).
    calc::functions::set_use_system_formats(false);
    let mut file = fmp12::File::from_bytes(fmp12::schema_edit::new_file("Keep").unwrap()).unwrap();
    let mut db = Database::load(&file).unwrap();
    let t = db.tables[0].id;
    let mut add = |name: &str, dt| {
        let mut s = FieldSpec::new(name, dt);
        s.storage.repetitions = 3;
        change(&mut s);
        db.add_field(&mut file, t, &s).unwrap()
    };
    let nom = add("Nom", DataType::Text);
    let echu = add("Echu", DataType::Date);
    let prix = add("Prix", DataType::Number);
    db.locale = french();
    for (n, e, p) in [
        ("a", "05/12/2026", "1,5"),
        ("b", "31/12/2026", "15"),
        ("c", "12/05/2026", "2,25"),
    ] {
        let r = db.new_record(t).unwrap();
        db.set_values(t, r, &[(nom, n.into()), (echu, e.into()), (prix, p.into())]);
    }
    let to = db.occurrences[0].id;
    let layout = db.layouts[0].id;
    db.layouts[0].objects = [nom, echu, prix]
        .iter()
        .map(|&f| fmp12::layouts::LayoutObject {
            id: u64::from(f),
            kind: 1,
            field: Some((0x104000 | u64::from(to), f.into(), 1)),
            ..Default::default()
        })
        .collect();
    let win = Window::new(&db, layout);
    let h = TestHost {
        win,
        db,
        ..TestHost::new(&[])
    };
    Keep {
        h,
        t,
        to,
        nom,
        echu,
        prix,
    }
}

fn keep() -> Keep {
    keep_with(|_| {})
}

impl Keep {
    fn at(&self, field: u32, repetition: u16) -> FieldRef {
        FieldRef {
            to: self.to,
            field,
            repetition,
        }
    }
    /// The text record `r` stores.
    fn text(&self, r: usize, f: u32, rep: u32) -> String {
        let t = self.h.db.table(self.t).unwrap();
        let v = t.records[r].values.get(&engine::rep_key(f, rep));
        v.cloned().unwrap_or_default()
    }
    fn put(&mut self, r: usize, f: u32, rep: u32, v: &str) {
        let key = engine::rep_key(f, rep);
        self.h.db.set_values(self.t, r, &[(key, v.into())]);
    }
    /// A raw step on repetition `rep` of field `f`.
    fn on(&self, id: u16, f: u32, rep: u8, calcs: &[&str], options: u32) -> Step {
        let calcs: Vec<Calc> = calcs.iter().map(|c| calc(&self.h, c)).collect();
        let mut s = raw_step(id, self.to, f, &calcs, options);
        s.raw[19] = rep;
        s
    }
    fn set(&self, f: u32, src: &str) -> Step {
        step(
            id::SET_FIELD,
            StepParams::SetField {
                field: Some(self.at(f, 1)),
                value: Some(calc(&self.h, src)),
                repetition: None,
            },
        )
    }
    fn find(&self, id: u16, requests: &[&[(u32, &str)]]) -> Step {
        let one = |c: &&[(u32, &str)]| FindRequest {
            omit: false,
            criteria: c
                .iter()
                .map(|&(f, t)| (self.at(f, 1), t.to_string()))
                .collect(),
        };
        find_step(id, requests.iter().map(one).collect())
    }
    fn found(&self) -> String {
        let f = self.h.win.found.iter();
        f.map(|&r| self.text(r, self.nom, 1)).collect()
    }
}

fn input(target: Target) -> DialogInput {
    DialogInput {
        target,
        label: None,
        password: false,
    }
}

fn dialog(inputs: [DialogInput; 3]) -> Step {
    let ok = DialogButton {
        label: Some(c("\"OK\"")),
        commit: true,
    };
    step(
        id::SHOW_CUSTOM_DIALOG,
        StepParams::ShowCustomDialog {
            title: None,
            message: None,
            buttons: vec![ok],
            inputs,
        },
    )
}

/// Show Custom Dialog, OK with nothing typed: a date, a decimal number, a
/// second repetition and a date variable are as they were.
#[test]
fn a_dialog_accepted_as_is_changes_nothing() {
    let mut k = keep();
    k.put(0, k.nom, 2, "deux");
    let d = dialog([
        input(Target::Field(k.at(k.echu, 1))),
        input(Target::Field(k.at(k.prix, 1))),
        input(Target::Field(k.at(k.nom, 2))),
    ]);
    let (_, o) = go(&mut k.h, vec![d]);
    assert_eq!(o.last_error, 0);
    let shown: Vec<&str> = k.h.dialogs[0].inputs.iter().map(|i| i.2.as_str()).collect();
    assert_eq!(shown, ["05/12/2026", "1,5", "deux"]);
    assert_eq!(k.text(0, k.echu, 1), "05/12/2026");
    assert_eq!(k.text(0, k.prix, 1), "1,5");
    assert_eq!([k.text(0, k.nom, 1), k.text(0, k.nom, 2)], ["a", "deux"]);
    // A variable holding a date: put back in the field, 5 December.
    let mut k = keep();
    let steps = vec![
        var_c(&k.h, "$d", "Keep::Echu"),
        dialog([
            input(Target::Variable("$d".into())),
            DialogInput::default(),
            DialogInput::default(),
        ]),
        k.set(k.echu, "$d"),
    ];
    go(&mut k.h, steps);
    assert_eq!(k.text(0, k.echu, 1), "05/12/2026");
}

/// Copy, Cut, Clear and Paste: the field's own text, of its repetition.
#[test]
fn the_clipboard_keeps_the_files_formats_and_the_repetition() {
    let mut k = keep();
    for (f, from, to) in [(k.echu, 0, 2), (k.prix, 0, 1)] {
        let text = k.text(from, f, 1);
        k.h.win.current = from;
        let copy = k.on(sid::COPY, f, 1, &[], WHOLE);
        let (e, _) = go(&mut k.h, vec![copy]);
        assert_eq!(e.clipboard.as_deref(), Some(text.as_str()));
        let go_to = step(
            id::GO_TO_RECORD,
            StepParams::GoToRecord {
                dest: fmp12::scripts::RecordDest::ByCalc(c(&(to + 1).to_string())),
                exit_after_last: false,
                dialog: false,
            },
        );
        k.h.win.current = from;
        let steps = vec![
            k.on(sid::COPY, f, 1, &[], WHOLE),
            go_to,
            k.on(id::PASTE, f, 1, &[], WHOLE),
        ];
        go(&mut k.h, steps);
        assert_eq!(k.text(to, f, 1), text);
    }
    k.h.win.current = 0;
    k.put(0, k.nom, 2, "deux");
    let cut = k.on(sid::CUT, k.nom, 2, &[], WHOLE);
    let (e, _) = go(&mut k.h, vec![cut]);
    assert_eq!(e.clipboard.as_deref(), Some("deux"));
    assert_eq!([k.text(0, k.nom, 1), k.text(0, k.nom, 2)], ["a", ""]);
    k.put(0, k.nom, 2, "deux");
    let clear = k.on(sid::CLEAR, k.nom, 2, &[], WHOLE);
    go(&mut k.h, vec![clear]);
    assert_eq!([k.text(0, k.nom, 1), k.text(0, k.nom, 2)], ["a", ""]);
}

/// Insert Calculated Result with no selection adds to repetition 2's own
/// text.
#[test]
fn an_insert_on_repetition_two_keeps_its_text() {
    let mut k = keep();
    k.put(0, k.nom, 2, "deux");
    let ins = k.on(id::INSERT_CALCULATED_RESULT, k.nom, 2, &["\"!\""], 0);
    let (_, o) = go(&mut k.h, vec![ins]);
    assert_eq!(o.last_error, 0);
    assert_eq!([k.text(0, k.nom, 1), k.text(0, k.nom, 2)], ["a", "deux!"]);
}

/// Validation « in range », always and strict, on dates and decimals in
/// the file's formats.
#[test]
fn set_field_checks_ranges_in_the_files_formats() {
    let mut k = keep_with(|s| {
        s.validation.always = true;
        s.validation.allow_override = false;
        s.validation.range = match s.data_type {
            DataType::Date => Some(("01/12/2026".into(), "31/12/2026".into())),
            DataType::Number => Some(("0,5".into(), "9,5".into())),
            _ => None,
        };
    });
    for (f, src, want) in [
        (k.echu, "Date ( 12 ; 15 ; 2026 )", 0),
        (k.echu, "Date ( 1 ; 12 ; 2027 )", 503),
        (k.echu, "Date ( 5 ; 12 ; 2026 )", 503),
        // Its day number, 1, is what is stored.
        (k.prix, "Date ( 1 ; 1 ; 1 )", 0),
        (k.prix, "5.5", 0),
        (k.prix, "\"5,5\"", 0),
        (k.prix, "9.75", 503),
        (k.prix, "0.25", 503),
    ] {
        let s = k.set(f, src);
        let (_, o) = go(&mut k.h, vec![s]);
        assert_eq!(o.last_error, want, "{src}");
    }
    assert_eq!(k.text(0, k.echu, 1), "15/12/2026");
    assert_eq!(k.text(0, k.prix, 1), "5,5");
}

/// A calculation giving `?`: the variable, the field, the parameter and
/// the result are `?`, not the value they had.
#[test]
fn an_error_result_replaces_the_old_value() {
    let mut k = keep();
    let steps = vec![
        var_c(&k.h, "$v", "\"old\""),
        var_c(&k.h, "$v", "1 / 0"),
        k.set(k.nom, "1 / 0"),
        exit_c(&k.h, "$v & \"|\" & Get ( LastError )"),
    ];
    let (_, o) = go(&mut k.h, steps);
    assert_eq!(o.result.to_text(), "?|0");
    assert_eq!(k.text(0, k.nom, 1), "?");
    let call = step(
        id::PERFORM_SCRIPT,
        StepParams::PerformScript {
            script: Some(2),
            parameter: Some(calc(&k.h, "1 / 0")),
        },
    );
    let sub = vec![
        var_c(&k.h, "$$p", "Get ( ScriptParameter )"),
        exit_c(&k.h, "1 / 0"),
    ];
    let main = vec![call, exit_c(&k.h, "$$p & Get ( ScriptResult )")];
    let mut e = Engine::new(vec![script(1, main), script(2, sub)]);
    let o = e.perform(&mut k.h, 1, None);
    assert_eq!(o.result.to_text(), "??");
}

/// SCR-13 v1.5, F40–F42: Set Field of a calculation that gives « ? », and
/// of a date, time or timestamp, into a Number field and a Text field.
#[test]
fn set_field_of_an_error_or_a_date_into_a_number() {
    let mut k = keep();
    let date = "Date ( 2 ; 1 ; 2025 )";
    let stamp = format!("Timestamp ( {date} ; Time ( 1 ; 2 ; 3 ) )");
    for (f, src, want) in [
        (k.prix, date, "739283"),
        (k.prix, "Time ( 1 ; 2 ; 3 )", "3723"),
        (k.prix, &stamp, "63873968523"),
        (k.prix, "Evaluate ( \"1+\" )", "?"),
        (k.nom, "Evaluate ( \"1+\" )", "?"),
        (k.nom, "1/0", "?"),
        (k.prix, "1/0", "?"),
    ] {
        let steps = vec![k.set(f, src), plain(id::COMMIT)];
        let (_, o) = go(&mut k.h, steps);
        assert_eq!(o.last_error, 0, "{src}");
        assert_eq!(k.text(0, f, 1), want, "{src}");
    }
    let sql = |q: &str| format!("ExecuteSQL ( \"SELECT {q}\" ; \"\" ; \"\" )");
    for (src, want) in [
        ("IsEmpty ( Keep::Prix )".into(), "0"),
        ("Length ( Keep::Prix )".into(), "1"),
        ("Code ( Keep::Prix )".into(), "63"),
        ("GetAsNumber ( Keep::Prix )".into(), "?"),
        (sql("Prix FROM Keep WHERE Nom = '?'"), "?"),
        (sql("SUM ( Prix ) FROM Keep"), "?"),
        (sql("COUNT ( * ) FROM Keep WHERE Prix IS NULL"), "0"),
        (sql("SUM ( Prix ) FROM Keep WHERE Nom = 'b'"), "15"),
    ] {
        let out = exit_c(&k.h, &src);
        let (_, o) = go(&mut k.h, vec![out]);
        assert_eq!(o.result.to_text(), want, "{src}");
    }
    // Nothing fails on it: a sort, a find, an export.
    let mut found = vec![0, 1, 2];
    engine::sort(
        &k.h.db,
        k.t,
        &mut found,
        &[(k.prix, engine::Order::Ascending)],
    );
    let ask = |c: &str| engine::Request {
        criteria: vec![(k.prix, c.into())],
        omit: false,
    };
    assert_eq!(engine::find(&k.h.db, k.t, &[ask("15")]).unwrap(), [1]);
    assert_eq!(engine::find(&k.h.db, k.t, &[ask("?")]).unwrap(), [0]);
    let opts = engine::export::Options {
        format: engine::export::Format::Csv,
        fields: vec!["Prix".into()],
        ..Default::default()
    };
    let csv = engine::export::export(&k.h.db, k.to, &[0, 1], None, "", &opts).unwrap();
    let csv = String::from_utf8(csv).unwrap();
    assert_eq!(csv, "\"?\"\r\n\"15\"\r\n");
}

/// Replace Field Contents: `with` as [`RawParams`] key 3 of `[129]`.
fn replace(k: &Keep, f: u32, rep: u8, with: u8, calcs: &[&str], options: u32) -> Step {
    let mut s = k.on(id::REPLACE_FIELD_CONTENTS, f, rep, calcs, options);
    set_byte(&mut s, 1, with);
    s
}

/// « With dialog: On »: Replace, Relookup and Revert ask first; Cancel is
/// error 1 and leaves the data.
#[test]
fn steps_with_dialog_ask_before_they_overwrite() {
    let mut k = keep();
    let relookup = k.on(id::RELOOKUP, k.nom, 1, &[], 0);
    for (s, silent) in [
        (replace(&k, k.nom, 1, 3, &["\"z\""], 0), false),
        (replace(&k, k.nom, 1, 3, &["\"z\""], SILENT), true),
        (relookup, false),
    ] {
        k.h.dialogs.clear();
        k.h.answers = VecDeque::from([DialogAnswer {
            button: 2,
            inputs: vec![],
        }]);
        let (_, o) = go(&mut k.h, vec![s.clone()]);
        assert_eq!(k.h.dialogs.len(), usize::from(!silent), "{s:?}");
        assert_eq!(o.last_error, u32::from(!silent));
        let want = if silent { "zzz" } else { "abc" };
        assert_eq!(k.found(), want);
        for (r, n) in ["a", "b", "c"].iter().enumerate() {
            k.put(r, k.nom, 1, n);
        }
    }
    // The questions name the field and count the records.
    let ask = k.h.dialogs.last().unwrap();
    assert_eq!(ask.message, crate::relookup_question("Nom", 3));
    let (field, records) = ("Nom".into(), 3);
    assert_eq!(ask.ask, Some(crate::Ask::Relookup { field, records }));
    // Agreed: done, one question.
    k.h.dialogs.clear();
    k.h.answers.clear();
    let s = replace(&k, k.nom, 1, 3, &["\"z\""], 0);
    let (_, o) = go(&mut k.h, vec![s.clone(), s]);
    assert_eq!((o.last_error, k.h.dialogs.len()), (0, 2));
    assert_eq!(k.found(), "zzz");
    // Revert: the change stays when refused, goes when agreed.
    let revert = |dialog| {
        step(
            id::REVERT_RECORD,
            StepParams::Records {
                dialog,
                count: None,
            },
        )
    };
    for (button, want) in [(2, "new12"), (1, "z00")] {
        k.put(0, k.nom, 1, "z");
        k.h.dialogs.clear();
        k.h.answers = VecDeque::from([DialogAnswer {
            button,
            inputs: vec![],
        }]);
        let steps = vec![
            k.set(k.nom, "\"new\""),
            revert(true),
            exit_c(
                &k.h,
                "Keep::Nom & Get ( LastError ) & Get ( RecordOpenState )",
            ),
        ];
        let (_, o) = go(&mut k.h, steps);
        assert_eq!(o.result.to_text(), want);
        assert_eq!(k.h.dialogs.len(), 1);
    }
}

/// A formula the user types in the dialog of a full-access script's Replace
/// Field Contents reads with his own privileges; the step's own does not.
#[test]
fn a_formula_typed_in_the_dialog_reads_as_the_user() {
    use crate::{Answer, Ask, Status, Suspend};
    for typed in [false, true] {
        let mut k = keep();
        k.put(0, k.prix, 1, "77");
        k.h.db.access = super::privileges::access(|s| {
            s.records = Some(fmp12::security::RecordAccess {
                view: fmp12::security::Level::No,
                ..fmp12::security::RecordAccess::ALL
            })
        });
        let s = replace(&k, k.nom, 1, 3, &["Keep::Prix"], 0);
        let mut e = Engine::new(vec![script(1, vec![s])]);
        e.full_access.insert(1);
        let mut run = e.start(&mut k.h, 1, None);
        let st = run.resume(&mut e, &mut k.h, Answer::Start);
        let Status::Suspended(Suspend::Dialog(d)) = st else {
            panic!("no dialog")
        };
        let Some(Ask::Replace { mut choice, .. }) = d.ask else {
            panic!("no choice")
        };
        choice.typed = typed;
        run.resume(&mut e, &mut k.h, Answer::Replace(choice));
        assert_eq!(k.text(0, k.nom, 1) == "77", !typed);
    }
}

/// The dialog's increment is the step's, 0 too; 1 where the step has none.
#[test]
fn a_step_offers_its_own_increment() {
    use crate::{Answer, Ask, Status, Suspend};
    for (mode, increment) in [(1, 1), (2, 0), (3, 1)] {
        let mut k = keep();
        let mut s = replace(&k, k.nom, 1, mode, &["1"], 0);
        s.raw_params.put(&[130], 3, vec![0; 4]);
        let mut e = Engine::new(vec![script(1, vec![s])]);
        let mut run = e.start(&mut k.h, 1, None);
        let st = run.resume(&mut e, &mut k.h, Answer::Start);
        let Status::Suspended(Suspend::Dialog(d)) = st else {
            panic!("no dialog")
        };
        let Some(Ask::Replace { choice, .. }) = d.ask else {
            panic!("no choice")
        };
        assert_eq!(choice.increment, increment, "mode {mode}");
    }
}

/// SCR-13 v1.6: how the Script Workspace lists the two steps.
#[test]
fn replace_and_relookup_are_listed_as_filemaker() {
    let k = keep();
    let names = crate::text::Names {
        db: &k.h.db,
        scripts: &[],
    };
    let mut current = replace(&k, k.nom, 1, 1, &[], 0);
    set_byte(&mut current, 6, 0);
    let list = |s: &Step| crate::text::step_text_in(s, &names, true);
    assert_eq!(
        list(&current),
        "Remplacer contenu rubrique [Avec boîte de dialogue:Oui; Keep::Nom; Contenu actuel; Ignorer les options de saisie automatique]"
    );
    assert_eq!(
        list(&k.on(id::RELOOKUP, k.nom, 1, &[], 0)),
        "Mettre à jour contenu rubrique [Avec boîte de dialogue:Oui; Keep::Nom]"
    );
    assert_eq!(
        crate::text::step_text(&replace(&k, k.nom, 1, 3, &["1 + 1"], SILENT), &names),
        "Replace Field Contents [ With dialog: Off ; Keep::Nom ; 1 + 1 ]"
    );
}

/// Replace Field Contents on repetition 2: with a calculation, with the
/// current contents, with serial numbers; repetition 1 is untouched.
#[test]
fn replace_writes_the_repetition_it_names() {
    let mut k = keep();
    k.put(0, k.prix, 2, "7,5");
    let s = replace(&k, k.prix, 2, 1, &[], SILENT);
    go(&mut k.h, vec![s]);
    let reps = |k: &Keep| -> Vec<String> {
        (0..3)
            .map(|r| format!("{} {}", k.text(r, k.prix, 1), k.text(r, k.prix, 2)))
            .collect()
    };
    assert_eq!(reps(&k), ["1,5 7,5", "15 7,5", "2,25 7,5"]);
    let s = replace(&k, k.prix, 2, 3, &["Keep::Prix + 1"], SILENT);
    go(&mut k.h, vec![s]);
    assert_eq!(reps(&k), ["1,5 2,5", "15 16", "2,25 3,25"]);
    // In the field's type, as in repetition 1: a date is its day number.
    let day = calc::value::day_number(2026, 12, 5).to_string();
    let s = replace(&k, k.prix, 2, 3, &["Date ( 12 ; 5 ; 2026 )"], SILENT);
    go(&mut k.h, vec![s]);
    assert_eq!(k.text(1, k.prix, 2), day);
    let (source, to) = ("Keep::Echu".to_string(), k.to);
    let with = engine::replace::ReplaceWith::Calc { source, to };
    let key = engine::rep_key(k.prix, 3);
    engine::replace::replace_field_contents(&mut k.h.db, k.t, &[0], key, &with, true).unwrap();
    assert_eq!(k.text(0, k.prix, 3), day);
}

/// « Current contents » of a container: its file, not its name.
#[test]
fn replace_gives_every_record_the_file() {
    let mut k = keep();
    let f = k.h.db.tables[0].fields.iter_mut();
    f.filter(|f| f.id == k.nom)
        .for_each(|f| f.data_type = DataType::Container);
    (0..3).for_each(|r| k.put(r, k.nom, 1, ""));
    k.h.db
        .insert_file(k.t, 0, k.nom, 2, "a.txt", b"first".to_vec());
    let s = replace(&k, k.nom, 2, 1, &[], SILENT);
    go(&mut k.h, vec![s]);
    match k.h.db.value_rep(k.t, 2, k.nom, 2) {
        Value::Container(c) => assert_eq!((c.name, c.data), ("a.txt".into(), b"first".to_vec())),
        v => panic!("{v:?}"),
    }
}

/// SCR-13 §2.1: the serial increment is four bytes.
#[test]
fn replace_with_serials_keeps_a_large_increment() {
    let mut k = keep();
    for (by, want) in [(1000u32, "2000"), (256, "512"), (70_000, "140000")] {
        let mut s = replace(&k, k.prix, 1, 2, &[], SILENT);
        s.raw_params.put(&[130], 3, by.to_be_bytes().to_vec());
        let zero = "0".bytes().map(|b| b ^ fmp12::XOR).collect();
        s.raw_params.put(&[131], 1, zero);
        go(&mut k.h, vec![s]);
        let last = k.text(2, k.prix, 1);
        assert_eq!(last, want);
    }
}

/// Sort Records by Field: the current record stays the current one.
#[test]
fn sort_by_field_stays_on_the_record() {
    let mut k = keep();
    k.h.win.current = 1;
    let sort = k.on(sid::SORT_BY_FIELD, k.prix, 1, &[], 0);
    let steps = vec![sort, exit_c(&k.h, "Keep::Nom & Get ( RecordNumber )")];
    let (_, o) = go(&mut k.h, steps);
    assert_eq!(o.result.to_text(), "b3");
    assert_eq!(k.found(), "acb");
}

/// FND-08 §2.3.1: variables in stored criteria, in Perform Find, Enter
/// Find Mode, Constrain and Extend.
#[test]
fn stored_criteria_read_variables() {
    let k = keep();
    let vars = [
        ("$nom", "\"b\""),
        ("$$jour", "Date ( 12 ; 5 ; 2026 )"),
        ("$fin", "Date ( 12 ; 31 ; 2026 )"),
        ("$prix", "1.5"),
    ];
    let vars: Vec<Step> = vars.iter().map(|(n, v)| var_c(&k.h, n, v)).collect();
    for (f, criterion, want, code) in [
        (k.nom, "$nom", "b", 0),
        (k.nom, "==$NOM", "b", 0),
        (k.echu, "$$jour", "a", 0),
        (k.echu, "$$jour...$fin", "ab", 0),
        (k.prix, ">$prix", "bc", 0),
        (k.prix, "$prix", "a", 0),
        (k.nom, "\\$nom", "", 401),
    ] {
        let mut k = keep();
        let mut steps = vars.clone();
        steps.push(k.find(id::PERFORM_FIND, &[&[(f, criterion)]]));
        let (_, o) = go(&mut k.h, steps);
        assert_eq!(o.last_error, code, "{criterion}");
        if code == 0 {
            assert_eq!(k.found(), want, "{criterion}");
        }
    }
    let mut k = keep();
    let mut steps = vars;
    steps.push(k.find(id::ENTER_FIND_MODE, &[&[(k.prix, ">$prix")]]));
    let mut perform = find_step(id::PERFORM_FIND, vec![]);
    if let StepParams::Find { restore, .. } = &mut perform.params {
        *restore = false;
    }
    steps.push(perform);
    let (_, o) = go(&mut k.h, steps);
    assert_eq!((o.last_error, k.found()), (0, "bc".into()));
}

/// Find Matching Records in the file's formats, and text with operator
/// characters found as it is.
#[test]
fn find_matching_uses_the_value_as_it_is() {
    for (r, f, want) in [(0, 1, "a"), (2, 1, "c"), (0, 2, "a"), (1, 1, "b")] {
        let mut k = keep();
        let field = [k.nom, k.echu, k.prix][f];
        k.h.win.current = r;
        let s = k.on(sid::FIND_MATCHING, field, 1, &[], 0);
        let (_, o) = go(&mut k.h, vec![s]);
        assert_eq!((o.last_error, k.found()), (0, want.to_string()));
    }
    for odd in [
        "#1",
        "<b",
        "a*",
        "x@y.fr",
        "a...b",
        "!",
        "=",
        "say \"hi\"",
        "\\",
    ] {
        let mut k = keep();
        k.put(1, k.nom, 1, odd);
        k.h.win.current = 1;
        let s = k.on(sid::FIND_MATCHING, k.nom, 1, &[], 0);
        let (_, o) = go(&mut k.h, vec![s]);
        assert_eq!((o.last_error, k.found()), (0, odd.to_string()));
    }
}

/// A `$$` variable set in a calculation field is the session's.
#[test]
fn a_calculation_field_sets_globals() {
    let mut k = keep();
    let mut file = fmp12::File::from_bytes(fmp12::schema_edit::new_file("Calc").unwrap()).unwrap();
    let mut db = Database::load(&file).unwrap();
    let t = db.tables[0].id;
    let n = db
        .add_field(&mut file, t, &FieldSpec::new("N", DataType::Number))
        .unwrap();
    let mut live = FieldSpec::calculated("Live", DataType::Text, "Let ( $$live = N * 2 ; N )");
    live.field_type = fmp12::schema_edit::FieldType::Calculated {
        formula: "Let ( $$live = N * 2 ; N )".into(),
        stored: false,
        context: None,
        skip_empty: true,
    };
    db.add_field(&mut file, t, &live).unwrap();
    let kept = "Let ( $$kept = N * 3 ; N )";
    db.add_field(
        &mut file,
        t,
        &FieldSpec::calculated("Kept", DataType::Text, kept),
    )
    .unwrap();
    db.new_record(t).unwrap();
    let to = db.occurrences[0].id;
    k.h.win = Window::new(&db, db.layouts[0].id);
    k.h.db = db;
    let set = step(
        id::SET_FIELD,
        StepParams::SetField {
            field: Some(FieldRef {
                to,
                field: n,
                repetition: 1,
            }),
            value: Some(calc(&k.h, "7")),
            repetition: None,
        },
    );
    let steps = vec![
        set,
        var_c(&k.h, "$x", "Calc::Live & Calc::Kept"),
        exit_c(&k.h, "$$live & \"/\" & $$kept"),
    ];
    let (e, o) = go(&mut k.h, steps);
    assert_eq!(o.result.to_text(), "14/21");
    let global = |n: &str| e.session.globals.get(&(n.into(), 1)).map(|v| v.to_text());
    assert_eq!(global("$$live").as_deref(), Some("14"));
}

/// Quick Find takes a date in the file's formats too.
#[test]
fn quick_find_reads_a_date_value() {
    let mut k = keep();
    let day = calc(&k.h, "Date ( 12 ; 5 ; 2026 )");
    let (_, o) = go(&mut k.h, vec![rawp(sid::QUICK_FIND, &[day], 0x4000, 0)]);
    assert_eq!((o.last_error, k.found()), (0, "a".into()));
}

/// A French host with a folder of its own.
fn on_disk(name: &str, k: Keep) -> FileHost {
    FileHost {
        h: k.h,
        ..host(name)
    }
}

/// The path list of a step.
fn paths(s: &mut Step, list: &[&str]) {
    s.raw_params
        .kv
        .insert((vec![128], 130), encode_path_list(list));
}

/// Import Records of `src.fmp12`, no dialog: `action` and the map's codes
/// as [`crate::io::ImportSpec`]'s, source field `i` to entry `i`.
fn import_fmp12(to: u32, action: u8, map: &[(u32, u8)], src_to: u32, from: &[u32]) -> Step {
    let mut s = st(35, SILENT, 1, Some("file:src.fmp12"), None, &[]);
    let occ = |to: u32| [4, 3, 0xD0, 0, (to - 128) as u8];
    let mut spec = occ(to).to_vec();
    spec.extend([action, 2, 5, 0, map.len() as u8]);
    for (f, code) in map {
        spec.extend([2, 1, *f as u8, *code]);
    }
    s.raw_params.put(&[], 132, spec);
    let mut key = b"FMPR\0\x01".to_vec();
    key.extend(occ(src_to));
    key.extend([0xF3, 0xDB, 0xDA, 0x7E, 0, 0, 0, 2, 3, 2, 0x80, 1, 0, 0, 0]);
    key.push(from.len() as u8);
    for f in from {
        key.extend([2, 1, *f as u8]);
    }
    s.raw_params.put(&[], 134, key);
    s
}

/// Import Records from a .fmp12 file, updating and replacing: a container
/// comes with its file; a mapped field whose source is a file kept
/// outside, a summary or gone keeps its value, and a match field that is
/// gone, or a container, refuses the import.
#[test]
fn import_keeps_fields_the_source_cannot_give() {
    let mut file = fmp12::File::from_bytes(fmp12::schema_edit::new_file("Src").unwrap()).unwrap();
    let mut db = Database::load(&file).unwrap();
    let t = db.tables[0].id;
    let mut add = |n: &str, dt| db.add_field(&mut file, t, &FieldSpec::new(n, dt)).unwrap();
    let name = add("Name", DataType::Text);
    let due = add("Due", DataType::Date);
    let pic = add("Pic", DataType::Container);
    let total = FieldSpec::summary("Total", fmp12::schema::SummaryOp::Count, name);
    let total = db.add_field(&mut file, t, &total).unwrap();
    let container = |name: &str, data: &[u8]| {
        Value::Container(calc::value::Container {
            name: name.into(),
            data: data.to_vec(),
            ..Default::default()
        })
    };
    let r = db.new_record(t).unwrap();
    let new = db.store_value(t, pic, &container("new.txt", b"new"));
    db.set_values(
        t,
        r,
        &[(name, "a".into()), (due, "01/02/2027".into()), (pic, new)],
    );
    let bytes = db.save(&file).unwrap();
    let src_to = db.occurrences[0].id;
    // The same source, its file kept outside and not there.
    for c in db.tables[0].containers.values_mut() {
        *c = fmp12::containers::Stored::new_open("new.txt", "new.txt", "S/Pic/", b"new".to_vec());
        c.external_data = None;
    }
    let outside = db.save(&file).unwrap();

    let gone = 99;
    let photo = 90;
    let (new, old) = (("new.txt", &b"new"[..]), ("old.txt", &b"old"[..]));
    let (was, now) = ("05/12/2026", "01/02/2027");
    // (source, action, codes of Nom, Photo and Prix, Prix's source, error,
    // Echu and Photo after)
    for (i, (bytes, action, codes, from, code, date, file)) in [
        (&bytes, 2, [2, 0, 0], gone, 0, now, new),
        // Replace, the source two records shorter or more: 727 (IOX-D1 R21).
        (&bytes, 1, [0, 0, 0], total, 727, now, new),
        (&outside, 2, [2, 0, 0], total, 0, now, old),
        (&outside, 1, [0, 0, 0], gone, 727, now, old),
        (&bytes, 2, [2, 0, 2], gone, 102, was, old),
        (&bytes, 2, [2, 0, 2], total, 102, was, old),
        (&bytes, 2, [2, 2, 0], gone, 102, was, old),
        (&outside, 2, [2, 2, 0], gone, 102, was, old),
    ]
    .into_iter()
    .enumerate()
    {
        let mut k = keep();
        let (nom, echu, prix, tid, to) = (k.nom, k.echu, k.prix, k.t, k.to);
        let fields = &mut k.h.db.tables[0].fields;
        let mut f = fields.last().unwrap().clone();
        (f.id, f.name, f.data_type) = (photo, "Photo".into(), DataType::Container);
        fields.push(f);
        let own = container("old.txt", b"old");
        let own = k.h.db.store_value(tid, photo, &own);
        k.put(0, photo, 1, &own);
        let mut h = on_disk(&format!("fmp-import-kept-{i}"), k);
        let dir = h.disk.folder.clone().unwrap();
        std::fs::write(dir.join("src.fmp12"), bytes).unwrap();
        let map = [
            (nom, codes[0]),
            (echu, 0),
            (photo, codes[1]),
            (prix, codes[2]),
        ];
        let s = import_fmp12(to, action, &map, src_to, &[name, due, pic, from]);
        let mut e = Engine::new(Vec::new());
        assert_eq!(run(&mut e, &mut h, s), code, "case {i}");
        let values = &h.h.db.table(tid).unwrap().records[0].values;
        assert_eq!(values.get(&echu).map(String::as_str), Some(date));
        assert_eq!(values.get(&prix).map(String::as_str), Some("1,5"));
        match h.h.db.value(tid, 0, photo) {
            Value::Container(c) => assert_eq!((c.name.as_str(), &c.data[..]), file, "case {i}"),
            v => panic!("case {i}: {v:?}"),
        }
    }
}

/// Import Records from a stored .fmp12 file (IO-04 §2.3): the source
/// fields in the mapping's order, a French file's dates and numbers in
/// the English file's formats, the found set the records imported. The
/// first file of the list that can be read is used.
#[test]
fn import_from_a_stored_filemaker_file() {
    let mut file = fmp12::File::from_bytes(fmp12::schema_edit::new_file("Src").unwrap()).unwrap();
    let mut db = Database::load(&file).unwrap();
    let t = db.tables[0].id;
    let mut add = |n: &str, dt| db.add_field(&mut file, t, &FieldSpec::new(n, dt)).unwrap();
    let price = add("Price", DataType::Number);
    let due = add("Due", DataType::Date);
    let name = add("Name", DataType::Text);
    assert_eq!(db.locale.date_order, DateOrder::Dmy);
    for (n, d, p) in [("x", "05/12/2026", "1,5"), ("y", "31/12/2026", "4")] {
        let r = db.new_record(t).unwrap();
        db.set_values(
            t,
            r,
            &[(name, n.into()), (due, d.into()), (price, p.into())],
        );
    }
    let bytes = db.save(&file).unwrap();
    let src_to = db.occurrences[0].id;

    let mut k = keep();
    k.h.db.locale = Locale::default();
    let (nom, echu, prix, tid, to) = (k.nom, k.echu, k.prix, k.t, k.to);
    let mut h = on_disk("fmp-import", k);
    let dir = h.disk.folder.clone().unwrap();
    std::fs::write(dir.join("src.fmp12"), bytes).unwrap();
    let map = [nom, echu, prix].map(|f| (f, 0));
    let mut s = import_fmp12(to, 0, &map, src_to, &[name, due, price]);
    let mut e = Engine::new(Vec::new());
    let check = |h: &FileHost| {
        let t = h.h.db.table(tid).unwrap();
        let get = |r: usize, f| t.records[r].values.get(&f).cloned().unwrap_or_default();
        let found = h.h.win.found.iter();
        found
            .map(|&r| format!("{} {} {}", get(r, nom), get(r, echu), get(r, prix)))
            .collect::<Vec<_>>()
    };
    let want = ["x 12/5/2026 1.5", "y 12/31/2026 4"];
    assert_eq!(run(&mut e, &mut h, s.clone()), 0);
    assert_eq!(check(&h), want);
    assert_eq!(h.h.db.table(tid).unwrap().records.len(), 5);
    paths(&mut s, &["file:gone.fmp12", "file:src.fmp12"]);
    assert_eq!(run(&mut e, &mut h, s.clone()), 0);
    assert_eq!(check(&h), want);
    paths(&mut s, &["file:gone.fmp12", "file:lost.fmp12"]);
    assert_eq!(run(&mut e, &mut h, s), 100);
}

/// Insert File from the second line of its path list.
#[test]
fn insert_file_tries_every_line() {
    let mut h = host("insert-list");
    h.h.db.tables[0].fields[CITY as usize - 1].data_type = DataType::Container;
    with_layout(&mut h);
    let dir = h.disk.folder.clone().unwrap();
    std::fs::write(dir.join("b.txt"), "here").unwrap();
    let mut s = st(131, 0, 0, None, None, &[]);
    s.raw[6..11].copy_from_slice(&[4, 3, 0xD0, 0, (T - 128) as u8]);
    s.raw[12..15].copy_from_slice(&[2, 1, CITY as u8]);
    s.raw[18..20].copy_from_slice(&[0, 1]);
    paths(&mut s, &["file:a.txt", "file:b.txt"]);
    let mut e = Engine::new(Vec::new());
    assert_eq!(run(&mut e, &mut h, s), 0);
    match h.h.db.value(T, 0, CITY) {
        Value::Container(c) => assert_eq!((c.name.as_str(), &c.data[..]), ("b.txt", &b"here"[..])),
        v => panic!("{v:?}"),
    }
}

fn with_layout(h: &mut FileHost) {
    super::steps::with_fields(&mut h.h);
}

/// Save a Copy as: a variable's path, resolved; one outside the folder is
/// asked for; a host that cannot write gives its error.
#[test]
fn save_a_copy_follows_its_path() {
    let mut h = host("copy");
    let dir = h.disk.folder.clone().unwrap();
    let copy = |p: &str| st(sid::SAVE_A_COPY_AS, 0x200, 1, Some(p), None, &[]);
    let mut e = Engine::new(Vec::new());
    let globals = &mut e.session.globals;
    globals.insert(("$$p".into(), 1), Value::text("file:new/copy.fmp12"));
    assert_eq!(run(&mut e, &mut h, copy("$$p")), 0);
    let target = |h: &FileHost| match h.ui.last() {
        Some(UiRequest::SaveCopy { path, .. }) => path.clone().map(std::path::PathBuf::from),
        r => panic!("{r:?}"),
    };
    assert_eq!(target(&h), Some(dir.join("new").join("copy.fmp12")));
    assert!(dir.join("new").is_dir());
    // Outside the file's folder: asked, then the absolute path.
    let out = super::datafiles::folder("copy-out").join("c.fmp12");
    let fm = format!("/{}", out.to_string_lossy().replace('\\', "/")).replacen("//", "/", 1);
    assert_eq!(run(&mut e, &mut h, copy(&fm)), 0);
    assert_eq!(h.asked, [fm]);
    assert_eq!(target(&h), Some(out));
    h.fail_copies = true;
    assert_eq!(run(&mut e, &mut h, copy("$$p")), 800);
}

/// A file with no folder (never saved): the host asks where a relative
/// path goes; an absolute one is still written there.
#[test]
fn outputs_of_an_unsaved_file_ask_where() {
    let mut h = host("unsaved");
    let dir = h.disk.folder.take().unwrap();
    let mut e = Engine::new(Vec::new());
    let mut go = |h: &mut FileHost, id, p: &str| {
        h.ui.clear();
        assert_eq!(run(&mut e, h, st(id, SILENT, 1, Some(p), None, &[])), 0);
        match h.ui.last() {
            Some(
                UiRequest::SaveCopy { path, .. }
                | UiRequest::SavePdf { path, .. }
                | UiRequest::SaveExcel { path, .. },
            ) => path.clone(),
            r => panic!("{id}: {r:?}"),
        }
    };
    let ids = [sid::SAVE_A_COPY_AS, sid::SAVE_AS_PDF, sid::SAVE_AS_EXCEL];
    for id in ids {
        assert_eq!(go(&mut h, id, "file:out.x"), None, "{id}");
    }
    assert!(h.asked.is_empty());
    let out = dir.join("out.x");
    let fm = format!("/{}", out.to_string_lossy().replace('\\', "/")).replacen("//", "/", 1);
    for id in ids {
        let path = go(&mut h, id, &fm).map(std::path::PathBuf::from);
        assert_eq!(path.as_ref(), Some(&out), "{id}");
    }
}

/// Export Field Contents of a date and a decimal number, as the field
/// shows them.
#[test]
fn export_field_contents_in_the_files_formats() {
    let k = keep();
    let steps = [(k.echu, "05/12/2026"), (k.prix, "1,5")].map(|(f, want)| {
        let mut s = st(132, 0, 0, Some("file:v.txt"), None, &[]);
        s.raw = k.on(132, f, 1, &[], 0).raw;
        (s, want)
    });
    let mut h = on_disk("export-field", k);
    let dir = h.disk.folder.clone().unwrap();
    let mut e = Engine::new(Vec::new());
    for (s, want) in steps {
        assert_eq!(run(&mut e, &mut h, s), 0);
        let b = std::fs::read(dir.join("v.txt")).unwrap();
        let units: Vec<u16> = b[2..]
            .chunks(2)
            .map(|c| u16::from_le_bytes([c[0], c[1]]))
            .collect();
        assert_eq!(String::from_utf16_lossy(&units), want);
    }
}

/// The Data API step writes US dates and numbers in the file's formats,
/// and reads the same back (SCR-25 §2.1).
#[test]
fn data_api_writes_the_files_formats() {
    use super::datafiles::g;
    let k = keep();
    let (t, echu, prix) = (k.t, k.echu, k.prix);
    let layout = k.h.db.layouts[0].name.clone();
    let mut h = on_disk("api-fr", k);
    let mut e = Engine::new(Vec::new());
    let mut api = |h: &mut FileHost, req: serde_json::Value| {
        let key = ("$$req".to_string(), 1);
        e.session.globals.insert(key, Value::text(req.to_string()));
        let s = st(
            crate::net::DATA_API,
            WHOLE,
            0,
            None,
            Some("$$out"),
            &["$$req"],
        );
        let code = run(&mut e, h, s);
        let out: serde_json::Value = serde_json::from_str(&g(&e, "$$out")).unwrap();
        (code, out)
    };
    let stored = |h: &FileHost, r: usize| {
        let v = &h.h.db.table(t).unwrap().records[r].values;
        (v[&echu].clone(), v[&prix].clone())
    };
    let data = serde_json::json!({"Nom": "d", "Echu": "02/03/2026", "Prix": 12.75});
    let (code, _) = api(
        &mut h,
        serde_json::json!({"layouts": layout, "action": "create", "fieldData": data}),
    );
    assert_eq!(code, 0);
    assert_eq!(stored(&h, 3), ("03/02/2026".into(), "12,75".into()));
    let id = h.h.db.table(t).unwrap().records[0].id.to_string();
    let data = serde_json::json!({"Echu": "12/31/2026", "Prix": "0.5"});
    let (code, _) = api(
        &mut h,
        serde_json::json!({"layouts": layout, "action": "update", "recordId": id, "fieldData": data}),
    );
    assert_eq!(code, 0);
    assert_eq!(stored(&h, 0), ("31/12/2026".into(), "0,5".into()));
    // Read back, and found, in the same formats.
    for (field, q) in [
        ("Echu", "02/03/2026"),
        ("Prix", "12.75"),
        ("Echu", "<03/01/2026"),
    ] {
        let query = serde_json::json!([{field: q, "Nom": "d"}]);
        let (code, j) = api(
            &mut h,
            serde_json::json!({"layouts": layout, "query": query}),
        );
        assert_eq!(code, 0, "{q}");
        let got = &j["response"]["data"][0]["fieldData"];
        assert_eq!(got["Echu"], "02/03/2026");
        assert_eq!(got["Prix"], 12.75);
    }
}

/// Insert from Index and auto-complete offer the values as the file
/// writes them: what is chosen is inserted.
#[test]
fn the_index_lists_the_files_formats() {
    let k = keep();
    let index = k.on(sid::INSERT_FROM_INDEX, k.echu, 1, &[], WHOLE);
    let (t, echu) = (k.t, k.echu);
    let mut h = on_disk("index-fr", k);
    let mut e = Engine::new(Vec::new());
    assert_eq!(run(&mut e, &mut h, index), 1);
    match h.ui.last() {
        Some(UiRequest::Index { values, .. }) => {
            assert_eq!(values, &["12/05/2026", "05/12/2026", "31/12/2026"])
        }
        r => panic!("{r:?}"),
    }
    assert_eq!(h.h.db.completions(t, echu, "05"), ["05/12/2026"]);
}

/// SCH-03 v1.6 §2.10's tables on disk: Clients (1 Dupont, 2 Martin, 3 with
/// no Nom) and Factures, on whose layout the window is: ClientId, Montant,
/// Total, Lk (lookup of Nom), cR (`ClientId & "|x"`, replacing), No (a
/// serial number), then REC-06 v1.5 §2.1b's serials on commit, not empty:
/// sC from 100 and sA from 200, always validated, no override. The host, the ids of Factures and its occurrence, and
/// its fields' ids in that order.
fn factures(name: &str) -> (FileHost, u32, u32, Vec<u32>) {
    use fmp12::schema::{Lookup, NoMatch};
    use fmp12::schema_edit::RelationshipSpec;
    calc::functions::set_use_system_formats(false);
    let new = fmp12::schema_edit::new_file("Clients").unwrap();
    let mut file = fmp12::File::from_bytes(new).unwrap();
    let mut db = Database::load(&file).unwrap();
    let c = db.tables[0].id;
    let t = db.add_table(&mut file, "Factures").unwrap();
    let text = |n: &str| FieldSpec::new(n, DataType::Text);
    let id = db.add_field(&mut file, c, &text("Id")).unwrap();
    let nom = db.add_field(&mut file, c, &text("Nom")).unwrap();
    let mut f: Vec<u32> = ["ClientId", "Montant", "Total"]
        .iter()
        .map(|n| db.add_field(&mut file, t, &text(n)).unwrap())
        .collect();
    let occ = |db: &Database, t| {
        db.occurrences
            .iter()
            .find(|o| o.base_table == t)
            .unwrap()
            .id
    };
    let (from, to) = (occ(&db, c), occ(&db, t));
    let rel = RelationshipSpec::equal(from, id, to, f[0]);
    db.add_relationship(&mut file, &rel).unwrap();
    let mut lk = text("Lk");
    lk.auto_enter.lookup = Some(Lookup {
        context: to,
        from,
        field: nom,
        no_match: NoMatch::DontCopy,
        copy_empty: false,
    });
    let mut cr = text("cR");
    cr.auto_enter.calculation = Some("ClientId & \"|x\"".into());
    cr.auto_enter.replace_existing = true;
    let mut no = text("No");
    no.auto_enter.serial = Some("1".into());
    let on_commit = |name: &str, next: &str, always: bool| {
        let mut s = text(name);
        s.auto_enter.serial = Some(next.into());
        s.auto_enter.serial_on_commit = true;
        s.validation.not_empty = true;
        s.validation.always = always;
        s.validation.allow_override = !always;
        s
    };
    let (sc, sa) = (on_commit("sC", "100", false), on_commit("sA", "200", true));
    for s in [lk, cr, no, sc, sa] {
        f.push(db.add_field(&mut file, t, &s).unwrap());
    }
    for (i, n) in [("1", "Dupont"), ("2", "Martin"), ("3", "")] {
        let r = db.new_record(c).unwrap();
        db.set_values(c, r, &[(id, i.into()), (nom, n.into())]);
    }
    let layout = db.layouts.iter().find(|l| l.name == "Factures").unwrap().id;
    let win = Window::new(&db, layout);
    let mut h = host(name);
    h.h = TestHost {
        win,
        db,
        ..TestHost::new(&[])
    };
    (h, t, to, f)
}

/// Import Records of `path`, no dialog: root key 134 `kind`, the method
/// (0 *Ajouter*, 2 *Mettre à jour*) and `options` ([`crate::io::import_opt`]), entries `(field, kind)` and, if
/// given, each one's `FieldOptions`.
fn import_order(
    path: &str,
    (arg, kind): (u16, &[u8]),
    to: u32,
    (method, options): (u8, u8),
    map: &[(u32, u8)],
    field_options: Option<&[u8]>,
) -> Step {
    let mut s = st(35, SILENT, arg, Some(path), None, &[]);
    let mut b = vec![4, 3, 0xD0, 0, (to - 128) as u8];
    b.extend([method, options, 5, 0, map.len() as u8]);
    for &(f, k) in map {
        b.extend([2, 1, f as u8, k]);
    }
    s.raw_params.put(&[], 132, b);
    s.raw_params.put(&[], 134, kind.to_vec());
    if let Some(o) = field_options {
        let mut b = vec![0, 0, o.len() as u8];
        for (&(f, _), &o) in map.iter().zip(o) {
            b.extend([2, 1, f as u8, o]);
        }
        s.raw_params.put(&[], 240, b);
    }
    s
}

const CSV: (u16, &[u8]) = (1, b"COMS\0\x01");

/// The found set's records, `fields` joined with commas.
fn found_rows(h: &FileHost, t: u32, fields: &[u32]) -> Vec<String> {
    let t = h.h.db.table(t).unwrap();
    let get = |r: usize, f: &u32| t.records[r].values.get(f).cloned().unwrap_or_default();
    let row = |&r: &usize| {
        fields
            .iter()
            .map(|f| get(r, f))
            .collect::<Vec<_>>()
            .join(",")
    };
    h.h.win.found.iter().map(row).collect()
}

/// §2.10's import: `auto` its `FieldOptions` (`None`: no root key 240) with
/// the option byte `general`; ClientId, Lk, cR and No of each new record,
/// and the next serial number.
fn import_factures(mapped: bool, general: u8, auto: Option<u8>) -> (Vec<String>, String) {
    let (mut h, t, to, f) = factures(&format!("auto-{mapped}-{general}-{auto:?}"));
    let dir = h.disk.folder.clone().unwrap();
    let csv = "1,E1,EC1\r\n99,E2,EC2\r\n,E3,EC3\r\n3,E4,EC4\r\n";
    std::fs::write(dir.join("in.csv"), csv).unwrap();
    let skip = u8::from(!mapped);
    let map = [(f[0], 0), (f[3], skip), (f[4], skip), (f[5], 1)];
    let auto = auto.map(|a| [0, a, a, a]);
    let auto = auto.as_ref().map(|a| &a[..]);
    let s = import_order("file:in.csv", CSV, to, (0, general), &map, auto);
    assert_eq!(run(&mut Engine::new(Vec::new()), &mut h, s), 0);
    let serial = h.h.db.table(t).unwrap().field(f[5]).unwrap();
    let next = serial.def.serial_next.clone();
    (found_rows(&h, t, &[f[0], f[3], f[4], f[5]]), next)
}

/// SCH-03 v1.6 §2.10 (O61–O64): `FieldOptions` 2 performs the field's
/// auto-enter options over the value imported, 0 does not, whatever the
/// option byte says; a step without root key 240 follows that byte.
#[test]
fn import_auto_enter_is_per_field() {
    use crate::io::import_opt::AUTO_ENTER;
    for (general, auto) in [(0, Some(2)), (AUTO_ENTER, None)] {
        let (mut rows, next) = import_factures(true, general, auto);
        // cR of the empty ClientId: the test below.
        assert!(rows.remove(2).starts_with(",E3,"));
        assert_eq!(rows, ["1,Dupont,1|x,1", "99,E2,99|x,2", "3,E4,3|x,4"]);
        assert_eq!(next, "5");
        let (rows, _) = import_factures(false, general, auto);
        assert_eq!(rows, ["1,Dupont,1|x,1", "99,,99|x,2", ",,,3", "3,,3|x,4"]);
    }
    for (general, auto) in [(AUTO_ENTER, Some(0)), (0, None)] {
        let (rows, next) = import_factures(true, general, auto);
        assert_eq!(rows, ["1,E1,EC1,", "99,E2,EC2,", ",E3,EC3,", "3,E4,EC4,"]);
        assert_eq!(next, "1");
        let (rows, _) = import_factures(false, general, auto);
        assert_eq!(rows, ["1,,,", "99,,,", ",,,", "3,,,"]);
    }
}

/// 🔸 A field made after the step was set up is in none of its lists: it
/// follows the others, a new record is not left without its number.
#[test]
fn import_auto_enter_of_a_field_the_step_does_not_know() {
    for (auto, row) in [(2, "1,Dupont,1|x,1"), (0, "1,,,")] {
        let (mut h, t, to, f) = factures(&format!("newer-{auto}"));
        let dir = h.disk.folder.clone().unwrap();
        std::fs::write(dir.join("in.csv"), "1\r\n").unwrap();
        let map = [(f[0], 0), (f[3], 1)];
        let s = import_order("file:in.csv", CSV, to, (0, 2), &map, Some(&[0, auto]));
        assert_eq!(run(&mut Engine::new(Vec::new()), &mut h, s), 0);
        assert_eq!(found_rows(&h, t, &[f[0], f[3], f[4], f[5]]), [row]);
    }
}

/// §2.10's row with an empty ClientId: cR is emptied (`EC3` is lost).
#[test]
fn import_empties_a_calculation_with_empty_references() {
    let (rows, _) = import_factures(true, 0, Some(2));
    assert_eq!(rows[2], ",E3,,3");
}

/// IO-01 v1.2 §2.6.1: the target at position *k* receives source column
/// *k*, one marked Don't import too, from a text or an XML file; by name,
/// a column goes to its field unless that one is not imported.
#[test]
fn import_mapping_is_by_position() {
    let (mut h, t, to, f) = factures("position");
    let dir = h.disk.folder.clone().unwrap();
    let map: Vec<_> = f[..5]
        .iter()
        .zip([0, 0, 1, 0, 0])
        .map(|(f, k)| (*f, k))
        .collect();
    let mut e = Engine::new(Vec::new());
    let four = ["ClientId", "Montant", "Lk", "cR"];
    let five = ["ClientId", "Montant", "Total", "Lk", "cR"];
    let mut import = |cols: &[&str], xml: bool, options: u8| {
        let values: Vec<String> = cols.iter().map(|c| format!("v{c}")).collect();
        let each = |a: &str, v: &[String], b: &str| -> String {
            v.iter().map(|v| format!("{a}{v}{b}")).collect()
        };
        let names: Vec<String> = cols.iter().map(|c| c.to_string()).collect();
        let (file, text) = match xml {
            false => ("in.csv", values.join(",") + "\r\n"),
            true => (
                "in.xml",
                format!(
                    "<FMPXMLRESULT><METADATA>{}</METADATA><RESULTSET><ROW>{}</ROW></RESULTSET></FMPXMLRESULT>",
                    each("<FIELD NAME=\"", &names, "\"/>"),
                    each("<COL><DATA>", &values, "</DATA></COL>")
                ),
            ),
        };
        std::fs::write(dir.join(file), text).unwrap();
        // The XML source: a file, named in the path list; no style sheet.
        let kind: (u16, &[u8]) = match xml {
            false => CSV,
            true => (crate::io::XML, b"XML \0\x01\x01\0\0"),
        };
        let s = import_order(
            &format!("file:{file}"),
            kind,
            to,
            (0, options),
            &map,
            Some(&[0; 5]),
        );
        assert_eq!(run(&mut e, &mut h, s), 0);
        found_rows(&h, t, &f[..5]).join(" ")
    };
    for xml in [false, true] {
        assert_eq!(import(&four, xml, 0), "vClientId,vMontant,,vcR,");
        assert_eq!(import(&five, xml, 0), "vClientId,vMontant,,vLk,vcR");
    }
    let by_name = crate::io::import_opt::MATCH_NAMES;
    let moved = ["cR", "Total", "Lk", "other", "ClientId"];
    assert_eq!(import(&moved, true, by_name), "vClientId,,,vLk,vcR");
}

/// The next serial number of each of `fields`.
fn next_serials(h: &FileHost, t: u32, fields: &[u32]) -> String {
    let t = h.h.db.table(t).unwrap();
    let next = |f: &u32| t.field(*f).unwrap().def.serial_next.clone();
    fields.iter().map(next).collect::<Vec<_>>().join(",")
}

/// REC-06 v1.5 §2.1b (S52, S53): with its auto-enter options on, a serial
/// on commit replaces the value imported and one on creation does not, not
/// even an empty one; off, the values stay and no number is used, and a
/// required one left empty refuses nothing.
#[test]
fn import_with_serials() {
    for auto in [2, 0] {
        let (mut h, t, to, f) = factures(&format!("serials-{auto}"));
        let dir = h.disk.folder.clone().unwrap();
        std::fs::write(dir.join("in.csv"), "7001,7002,7003\r\n,,\r\n").unwrap();
        let map = [(f[6], 0), (f[7], 0), (f[5], 0)];
        let s = import_order("file:in.csv", CSV, to, (0, 0), &map, Some(&[auto; 3]));
        assert_eq!(run(&mut Engine::new(Vec::new()), &mut h, s), 0);
        let of = [f[6], f[7], f[5]];
        let got = (found_rows(&h, t, &of), next_serials(&h, t, &of));
        let (rows, next) = match auto {
            2 => (["100,200,7003", "101,201,"], "102,202,3"),
            _ => (["7001,7002,7003", ",,"], "100,200,1"),
        };
        assert_eq!(got, (rows.map(String::from).to_vec(), next.into()));
    }
}

/// SCH-03 v1.6.1 §2.10 (O65–O67): *Update matching* performs the
/// auto-enter options of the records it updates too, mapped or not, but
/// gives them no serial number; a record that fails validation stays as it
/// was, for error 729, and the other rows go on.
#[test]
fn import_update_matching_performs_auto_enter() {
    use crate::io::import_opt::ADD_REMAINING;
    let update = |mapped: bool, auto: u8, old: bool| {
        let (mut h, t, to, f) = factures(&format!("update-{mapped}-{auto}-{old}"));
        for (i, montant) in ["10", "20", "30"].into_iter().enumerate() {
            let r = h.h.db.new_record(t).unwrap();
            let v = [(f[0], "2".into()), (f[1], montant.into())];
            h.h.db.set_values(t, r, &v);
            // The last one is older than its required serial number.
            if i < 2 {
                h.h.db.assign_serials(t, r, engine::When::Commit);
            }
        }
        h.h.win.found = vec![0, 1, 2].into();
        let dir = h.disk.folder.clone().unwrap();
        let mut csv = "1,10,W1,WC1\r\n".to_string();
        if old {
            csv += "1,30,W3,WC3\r\n";
        }
        csv += "2,99,W4,WC4\r\n";
        std::fs::write(dir.join("in.csv"), csv).unwrap();
        let skip = u8::from(!mapped);
        let map = [
            (f[0], 0),
            (f[1], 2),
            (f[3], skip),
            (f[4], skip),
            (f[5], 1),
            (f[6], 1),
            (f[7], 1),
        ];
        let on = [0, 0, auto, auto, auto, auto, auto];
        let opt = (2, ADD_REMAINING);
        let s = import_order("file:in.csv", CSV, to, opt, &map, Some(&on));
        let code = run(&mut Engine::new(Vec::new()), &mut h, s);
        let imported = h.h.win.found.to_vec();
        h.h.win.found = vec![0, 1, 2, 3].into();
        let all = [f[0], f[1], f[3], f[4], f[5], f[6], f[7]];
        (code, imported, found_rows(&h, t, &all))
    };
    let kept = ["2,20,Martin,2|x,2,101,201", "2,30,Martin,2|x,3,,"];
    for mapped in [true, false] {
        for (old, code) in [(true, 729), (false, 0)] {
            let (first, last) = ("1,10,Dupont,1|x,1,100,200", "2,99,Martin,2|x,4,102,202");
            let rows = [first, kept[0], kept[1], last].map(String::from).to_vec();
            assert_eq!(update(mapped, 2, old), (code, vec![0, 3], rows));
        }
    }
    // Off: as imported.
    let (first, last) = ("1,10,W1,WC1,1,100,200", "2,99,W4,WC4,,,");
    let rows = [first, kept[0], kept[1], last].map(String::from).to_vec();
    assert_eq!(update(true, 0, false), (0, vec![0, 3], rows));
}

/// ERR-D1 R24, IOX-D1 R16, R21: 729 when a row is not added, 726 and 727
/// when Replace has too many or too few; the found set keeps its records.
#[test]
fn import_codes() {
    use crate::io::import_opt::ADD_REMAINING;
    for (rows, how, code, found, ones) in [
        (1, (0, 0), 729, vec![], 0),
        (1, (1, 0), 727, vec![0, 1, 2], 1),
        (4, (1, 0), 726, vec![0, 1, 2], 3),
        (4, (1, ADD_REMAINING), 0, vec![0, 1, 2, 3], 4),
    ] {
        let (mut h, t, to, f) = factures(&format!("codes-{rows}-{}-{}", how.0, how.1));
        if how.0 == 0 {
            // Montant, which the source does not give: not empty, as sA.
            let t = h.h.db.tables.iter_mut().find(|x| x.id == t).unwrap();
            let sa = t.field(f[7]).unwrap().def.options[14..16].to_vec();
            let montant = t.fields.iter_mut().find(|x| x.id == f[1]).unwrap();
            montant.def.options[14..16].copy_from_slice(&sa);
        } else {
            for _ in 0..3 {
                let r = h.h.db.new_record(t).unwrap();
                h.h.db.set_values(t, r, &[(f[0], "9".into())]);
                h.h.db.assign_serials(t, r, engine::When::Commit);
            }
            h.h.win.found = vec![0, 1, 2].into();
        }
        let dir = h.disk.folder.clone().unwrap();
        std::fs::write(
            dir.join("in.csv"),
            "1
"
            .repeat(rows),
        )
        .unwrap();
        let s = import_order("file:in.csv", CSV, to, how, &[(f[0], 0)], None);
        let got = run(&mut Engine::new(Vec::new()), &mut h, s);
        let first = found_rows(&h, t, &[f[0]]);
        let now = first.iter().filter(|v| *v == "1").count();
        let found_now = h.h.win.found.to_vec();
        assert_eq!((got, found_now, now), (code, found, ones), "{rows} {how:?}");
    }
}

/// REC-06 v1.5 §2.1b (S50): a serial on commit is given before validation,
/// from a script or the Data API: « not empty » does not refuse it. 🔸 One
/// that is taken is refused and used up, so that the next commit passes.
#[test]
fn commit_gives_serials_before_validation() {
    let (mut h, t, _, f) = factures("commit");
    let mut e = Engine::new(Vec::new());
    let of = [f[6], f[7]];
    assert_eq!(run(&mut e, &mut h, plain(id::NEW_RECORD)), 0);
    assert_eq!(run(&mut e, &mut h, plain(id::COMMIT)), 0);
    let row = |h: &FileHost, r: usize| {
        let vals = &h.h.db.table(t).unwrap().records[r].values;
        of.map(|f| vals.get(&f).cloned().unwrap_or_default())
            .join(",")
    };
    assert_eq!(row(&h, 0), "100,200");
    assert_eq!(next_serials(&h, t, &of), "101,201");
    let req = r#"{"action":"create","layouts":"Factures","fieldData":{"Total":"x"}}"#;
    let done = crate::net::dataapi::execute(&mut Engine::new(Vec::new()), &mut h, "Clients", req);
    assert_eq!(done.0, 0, "{}", done.1);
    assert_eq!(row(&h, 1), "101,201");
    // sA is unique, and its next number taken.
    let table = h.h.db.tables.iter_mut().find(|x| x.id == t).unwrap();
    let sa = table.fields.iter_mut().find(|x| x.id == f[7]).unwrap();
    sa.def.options[15] |= 0x10;
    assert!(sa.def.validation().unique);
    sa.def.serial_next = "201".into();
    assert_eq!(run(&mut e, &mut h, plain(id::NEW_RECORD)), 0);
    assert_eq!(run(&mut e, &mut h, plain(id::COMMIT)), 504);
    assert_eq!(
        (row(&h, 2), next_serials(&h, t, &of)),
        (",".into(), "102,202".into()),
        "only the refused one"
    );
    assert_eq!(run(&mut e, &mut h, plain(id::COMMIT)), 0);
    assert_eq!(row(&h, 2), "102,202");
}
