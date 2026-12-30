//! Lot U02: the stored order of a Sort Records step outlives the writing
//! of its script (FND-D2 R1), and a step on another file's script runs
//! none of this file (SCH-D6 R8).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use cal01::Value;
use fmstore::header::Header;
use fmstore::runtime::{Calc, Runtime};
use fmstore::scripts::{self, ScriptDef, SortEntry, Step, add_steps, create_script, read_scripts};
use fmstore::tables::{Author, create_table};
use fmstore::tree::{ItemKey, build_items, scan_items};
use fmstore::update::Layout;

const WHO: Author<'static> = Author {
    user: "user",
    account: "Admin",
};

fn is_order(k: &ItemKey) -> bool {
    k.full.len() >= 3 && k.full[k.full.len() - 1] == [0x0A] && k.full[k.full.len() - 3] == [5]
}

/// The stored sort orders (`05/<number>/0A`) of the scripts.
fn orders(file: &[u8]) -> Vec<Vec<u8>> {
    let items = scan_items(file).unwrap();
    let orders = items.into_iter().filter(|(k, _)| is_order(k));
    orders.map(|(_, v)| v).collect()
}

struct Lit;
impl Calc for Lit {
    fn eval(&mut self, _: &scripts::Calc, _: &mut Runtime) -> Result<Value, u16> {
        Ok(Value::empty())
    }
    fn text(&self, _: &Value) -> String {
        String::new()
    }
    fn truth(&self, _: &Value) -> bool {
        false
    }
}

fn script(f: &mut Vec<u8>, name: &str, steps: Vec<Step>) -> u32 {
    let def = ScriptDef {
        name: name.into(),
        in_menu: true,
        full_access: false,
        steps,
    };
    create_script(f, &def, None, WHO, Layout::default()).unwrap()
}

fn file() -> Vec<u8> {
    let mut f = build_items(Header::new(0x1000), &[], Layout::default()).unwrap();
    create_table(&mut f, "T", WHO, Layout::default()).unwrap();
    f
}

/// A step added to the script leaves the sort order as it was: with options
/// that are not the default, and even one that does not read.
#[test]
fn a_step_added_keeps_the_stored_sort_order() {
    let key = SortEntry::new(129, 1, true);
    let sort = || scripts::sort_records(Some(vec![key, key]), false);
    for (options, damaged) in [
        ([0, 0], false),
        ([0, 1], false),
        ([0, 2], false),
        ([0, 3], true),
    ] {
        let mut f = file();
        let id = script(&mut f, "Sorts", vec![sort()]);
        let mut items = scan_items(&f).unwrap();
        for (k, v) in &mut items {
            if is_order(k) {
                v[..2].copy_from_slice(&options);
                if damaged {
                    v.truncate(v.len() - 1);
                }
            }
        }
        let head = Header::parse(&f).unwrap();
        let mut f = build_items(head, &items, Layout::default()).unwrap();
        let was = orders(&f);
        assert_eq!((was.len(), &was[0][..2]), (1, &options[..]));
        let beep = scripts::empty_step(scripts::BEEP);
        add_steps(&mut f, id, &[beep], WHO, Layout::default()).unwrap();
        assert_eq!(read_scripts(&f).unwrap()[&id].steps.len(), 2);
        assert_eq!(orders(&f), was, "{options:?} {damaged}");
    }
}

#[test]
fn a_script_of_another_file_is_not_run_as_one_of_this_file() {
    for (source, code, beeps) in [(Some(2), 104, 0), (Some(0), 0, 1), (None, 0, 1)] {
        let mut f = file();
        let beep = script(&mut f, "Beeps", vec![scripts::empty_step(scripts::BEEP)]);
        let mut call = scripts::perform_script(beep, None);
        call.source = source;
        let steps = vec![scripts::set_error_capture(true), call];
        let caller = script(&mut f, "Calls", steps);
        let mut rt = Runtime::new(f, Layout::default(), 129).unwrap();
        rt.run(caller, Value::empty(), &mut Lit).unwrap();
        assert_eq!(
            (rt.last_error(), rt.events.len()),
            (code, beeps),
            "{source:?}"
        );
    }
}
