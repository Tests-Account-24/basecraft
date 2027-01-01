//! FND-08 v1.0: saved finds and recent finds, through
//! [`fmstore::savedfinds`] and the runtime's Perform Find (step 28) and
//! Open Edit Saved Finds (step 149), on a synthetic file: table `fnd`
//! (occurrence `D00001`), fields `t` (6) and `n` (7), records whose `t` is
//! `jean` (3), `Marie` (3) and `x` (2), so that `jean` OR `Marie` finds 6
//! as in R06. The finds' ids start at `80 24` as in the analyst's `q8`.
//! Run with `--nocapture` for the summary.
#![allow(clippy::panic)]

mod common;

use std::collections::BTreeMap;

use cal01::Value;
use common::Tally;
use fmstore::fields::{DataType, NewField, create_field};
use fmstore::header::Header;
use fmstore::record::Record;
use fmstore::records::{FieldInfo, create_record};
use fmstore::runtime::{Calc, Runtime};
use fmstore::savedfinds::{
    self as sf, FindSession, ManagerOrder, criteria_label, criterion_key, menu,
    parse_criterion_key, read_finds, record_find, run_saved_find, save_find,
};
use fmstore::scripts::{
    self, FieldRef, ScriptDef, Step, StoredRequest, create_script, empty_step, perform_find_with,
};
use fmstore::stream::FullKey;
use fmstore::tables::{Author, create_table};
use fmstore::tree::{ItemKey, build_items, scan_items};
use fmstore::update::{Layout, put};

const WHO: Author<'static> = Author {
    user: "user1ab",
    account: "Admin",
};
const T: u32 = 129;
const OCC: u32 = 1_065_089;
const TF: FieldRef = FieldRef {
    occurrence: OCC,
    field: 6,
};
const NF: FieldRef = FieldRef {
    occurrence: OCC,
    field: 7,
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

fn hex(s: &str) -> Vec<u8> {
    let h: String = s.split_whitespace().collect();
    (0..h.len() / 2)
        .map(|i| u8::from_str_radix(&h[2 * i..2 * i + 2], 16).unwrap_or(0))
        .collect()
}

fn x(b: &[u8]) -> String {
    b.iter().map(|b| format!("{b:02X}")).collect()
}

/// The stored value at `path` (`/`-separated hex keys).
fn val(f: &[u8], path: &str) -> Option<Vec<u8>> {
    let p: FullKey = path.split('/').map(hex).collect();
    ok(scan_items(f))
        .into_iter()
        .collect::<BTreeMap<_, _>>()
        .get(&ItemKey::value(p))
        .cloned()
}

fn req(crit: &[(FieldRef, &str)]) -> StoredRequest {
    StoredRequest {
        omit: false,
        criteria: crit.iter().map(|(f, t)| (*f, (*t).to_string())).collect(),
    }
}

fn one(t: &str) -> Vec<StoredRequest> {
    vec![req(&[(TF, t)])]
}

/// The file: `fnd` with `t`, `n` and 8 records; last find id `80 23`.
fn file() -> Vec<u8> {
    let mut f = ok(build_items(Header::new(0x1000), &[], lay()));
    ok(create_table(&mut f, "fnd", WHO, lay()));
    for n in ["t", "n"] {
        let ty = if n == "t" {
            DataType::Text
        } else {
            DataType::Number
        };
        ok(create_field(
            &mut f,
            T,
            n,
            &NewField::standard(ty),
            WHO,
            lay(),
        ));
    }
    let info = ok(FieldInfo::from_catalog(&f, T));
    for t in ["jean", "Marie", "jean", "x", "Marie", "jean", "Marie", "x"] {
        let mut r = Record::default();
        r.fields.entry(6).or_default().insert(1, t.to_string());
        r.fields.entry(7).or_default().insert(1, "10".to_string());
        ok(create_record(&mut f, T, &r, &info, lay()));
    }
    let k = |s: &str| -> FullKey { s.split('/').map(hex).collect() };
    ok(put(
        &mut f,
        ItemKey::value(k("02/5D/10/06/00")),
        hex("02 8023"),
        lay(),
    ));
    f
}

fn labels(f: &[u8], s: &FindSession) -> Vec<String> {
    menu(&ok(read_finds(f)), s)
        .recent
        .into_iter()
        .map(|(_, l)| l)
        .collect()
}

struct Eval;

impl Calc for Eval {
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
    ok(create_script(f, &def, None, WHO, lay()))
}

#[test]
fn fnd08_vectors() {
    let mut t = Tally::default();
    let s0 = FindSession::default();

    // ---- §2.4 storage samples ----
    t.check(
        "S01 criterion key",
        x(&criterion_key(TF)) == "0003D000010106" && x(&criterion_key(NF)) == "0003D000010107",
        || x(&criterion_key(TF)),
    );
    t.check(
        "S02 criterion key read",
        parse_criterion_key(&hex("0003D000010106")) == Some(TF),
        || "parse".into(),
    );
    t.check(
        "S03 jean XOR-5A",
        x(&fmstore::text::encode_text("jean")) == "303F3B34",
        || "xor".into(),
    );

    // ---- R01, R02 ----
    let mut f = file();
    let jean = ok(record_find(&mut f, &one("jean"), 3, lay()));
    ok(record_find(&mut f, &one("Marie"), 3, lay()));
    ok(record_find(&mut f, &one("dup"), 0, lay()));
    t.check(
        "R01 recent dup, Marie, jean",
        labels(&f, &s0) == ["dup", "Marie", "jean"],
        || format!("{:?}", labels(&f, &s0)),
    );
    t.check("R01 first id 80 24", jean == 164, || jean.to_string());
    let again = ok(record_find(&mut f, &one("jean"), 3, lay()));
    let fs = ok(read_finds(&f));
    t.check(
        "R02 jean to the top, no duplicate",
        labels(&f, &s0) == ["jean", "dup", "Marie"] && again == jean && fs.finds.len() == 3,
        || format!("{:?} {}", labels(&f, &s0), fs.finds.len()),
    );
    t.check(
        "R02 order 01..03 oldest first",
        val(&f, "02/5D/10/01/01") == Some(hex("02 8025"))
            && val(&f, "02/5D/10/01/03") == Some(hex("02 8024")),
        || format!("{:?}", fs.recent),
    );

    t.check(
        "R02 run_saved_find on a missing id",
        !ok(run_saved_find(&mut f, 9999, 0, lay())),
        || "true".into(),
    );

    // ---- R03, R04 ----
    let r03 = vec![req(&[(TF, "Marie"), (NF, "10")])];
    let r04 = vec![req(&[(TF, "jean")]), req(&[(TF, "Marie")])];
    t.check(
        "R03 Marie ET 10",
        criteria_label(&r03) == "Marie ET 10",
        || criteria_label(&r03),
    );
    t.check(
        "R04 jean; OU Marie",
        criteria_label(&r04) == "jean; OU Marie",
        || criteria_label(&r04),
    );
    let id4 = ok(record_find(&mut f, &r04, 6, lay()));
    let e = format!(
        "02/5D/10/06/{}",
        x(&ok(fmstore::tables::key_number(id4).ok_or(())))
    );
    t.check(
        "R04 stored bytes",
        val(&f, &format!("{e}/06/00")) == Some(hex("01 02"))
            && val(&f, &format!("{e}/06/01/0003D000010106")) == Some(hex("303F3B34"))
            && val(&f, &format!("{e}/06/02/0003D000010106"))
                == Some(fmstore::text::encode_text("Marie"))
            && val(&f, &format!("{e}/06/01/FC")) == Some(hex("01 01"))
            && val(&f, &format!("{e}/05/00")) == Some(hex("00 00 00 06"))
            && val(&f, "02/5D/10/06/00") == Some(hex("02 8027")),
        || e.clone(),
    );

    // ---- R05: save ----
    let fs = ok(read_finds(&f));
    let proposed = criteria_label(&fs.finds[&id4].requests);
    t.check(
        "R05 proposed name is the label",
        proposed == "jean; OU Marie",
        || proposed.clone(),
    );
    let saved = ok(save_find(&mut f, &r04, 6, "SF_Test", lay()));
    let m = menu(&ok(read_finds(&f)), &s0);
    let nk = x(&ok(fmstore::tables::key_number(saved).ok_or(())));
    t.check(
        "R05 menu and 03 name",
        m.saved == [(saved, "SF_Test".to_string())]
            && val(&f, &format!("02/5D/10/03/{nk}")) == Some(hex("091C050E3F292E"))
            && labels(&f, &s0)[0] == "jean; OU Marie",
        || format!("{m:?}"),
    );

    // ---- R06: run SF_Test (runtime, step 28 set to it) ----
    let p = script(&mut f, "runSF", vec![perform_find_with(one("x"))]);
    let p149 = script(&mut f, "edit", vec![empty_step(sf::OPEN_EDIT_SAVED_FINDS)]);
    let steps = ok(scripts::read_scripts(&f));
    let number = steps[&p].steps[0].number;
    let mut rt = ok(Runtime::new(f.clone(), lay(), T));
    rt.saved_find_steps.insert((p, number), saved);
    ok(rt.run(p, Value::empty(), &mut Eval));
    let after = ok(read_finds(&rt.file));
    t.check(
        "R06 6 records, recent top SF_Test, not copied",
        rt.found_count() == 6
            && labels(&rt.file, &s0)[0] == "SF_Test"
            && after.finds.len() == ok(read_finds(&f)).finds.len(),
        || format!("{} {:?}", rt.found_count(), labels(&rt.file, &s0)),
    );
    t.check(
        "R06 step 28 code, step 149 code",
        scripts::PERFORM_FIND == sf::PERFORM_FIND && sf::OPEN_EDIT_SAVED_FINDS == 149,
        || "codes".into(),
    );

    // Script find (🔸): recorded too, with its stored requests.
    let p2 = script(&mut rt.file, "plain", vec![perform_find_with(one("Marie"))]);
    let mut rt = ok(Runtime::new(rt.file.clone(), lay(), T));
    ok(rt.run(p2, Value::empty(), &mut Eval));
    t.check(
        "SCRIPT find recorded (Marie moves up)",
        rt.found_count() == 3 && labels(&rt.file, &s0)[..2] == ["Marie", "SF_Test"],
        || format!("{:?}", labels(&rt.file, &s0)),
    );

    // Step 149: the manager.
    ok(rt.run(p149, Value::empty(), &mut Eval));
    let rows = rt.saved_finds_manager.clone().unwrap_or_default();
    t.check(
        "M01 manager summary",
        rows.len() == 1
            && rows[0].name == "SF_Test"
            && rows[0].summary == "fnd::t: [ jean ]; OU t: [ Marie ]",
        || format!("{rows:?}"),
    );
    let mut f = rt.file.clone();
    ok(save_find(&mut f, &one("dup"), 0, "Alpha", lay()));
    let by = |o: &ManagerOrder| -> Vec<String> {
        ok(sf::manager(&f, o)).into_iter().map(|r| r.name).collect()
    };
    let custom = ManagerOrder::Custom(vec![saved + 1, saved]);
    t.check(
        "M02 order: creation (default), name, custom",
        by(&ManagerOrder::default()) == ["SF_Test", "Alpha"]
            && by(&ManagerOrder::Name) == ["Alpha", "SF_Test"]
            && by(&custom) == ["Alpha", "SF_Test"],
        || format!("{:?}", by(&ManagerOrder::Name)),
    );
    // Supprimer (🔸): an unrun saved find goes; the list keeps the others.
    let mut g = f.clone();
    let gone = ok(sf::delete_saved_find(&mut g, saved + 1, lay()));
    let left: Vec<String> = ok(sf::manager(&g, &ManagerOrder::default()))
        .into_iter()
        .map(|r| r.name)
        .collect();
    t.check(
        "M03 delete a saved find",
        gone && left == ["SF_Test"]
            && !ok(read_finds(&g)).finds.contains_key(&(saved + 1))
            && !ok(sf::delete_saved_find(&mut g, saved + 1, lay())),
        || format!("{left:?}"),
    );

    // ---- R07: close and reopen ----
    let before = ok(read_finds(&f));
    let reopened = ok(Runtime::new(f.clone(), lay(), T));
    t.check(
        "R07 both lists unchanged",
        ok(read_finds(&reopened.file)) == before,
        || "differs".into(),
    );

    // ---- R08: clear for the session only ----
    let mut s = FindSession::default();
    let bytes = f.clone();
    s.clear_recent(&before);
    let m = menu(&before, &s);
    t.check(
        "R08 cleared in the session",
        m.recent.is_empty() && !m.can_clear && !m.saved.is_empty(),
        || format!("{m:?}"),
    );
    t.check(
        "R08 file unchanged, list back on reopen",
        f == bytes && labels(&f, &FindSession::default()) == labels(&f, &s0),
        || "file".into(),
    );
    let id = ok(record_find(&mut f, &one("new"), 0, lay()));
    s.shown(id);
    t.check(
        "R08 a new find shows after clearing",
        labels(&f, &s) == ["new"],
        || format!("{:?}", labels(&f, &s)),
    );

    // ---- R09, menu 10 ----
    for i in 0..30 {
        ok(record_find(&mut f, &one(&format!("f{i}")), 0, lay()));
    }
    let fs = ok(read_finds(&f));
    let shown = labels(&f, &s0);
    t.check(
        "R09 24 kept, oldest removed, saved kept",
        fs.recent.len() == sf::KEEP
            && fs.finds.len() == sf::KEEP + 2
            && fs.saved().count() == 2
            && val(&f, "02/5D/10/01/18").is_some()
            && val(&f, "02/5D/10/01/19").is_none(),
        || format!("{} {}", fs.recent.len(), fs.finds.len()),
    );
    t.check(
        "MENU 10 shown, newest first",
        shown.len() == sf::SHOWN && shown[0] == "f29" && shown[9] == "f20",
        || format!("{shown:?}"),
    );

    // ---- round trip of the tree ----
    let mut g = file();
    for (reqs, n) in [(one("jean"), 3), (r03.clone(), 1), (r04.clone(), 6)] {
        ok(record_find(&mut g, &reqs, n, lay()));
    }
    let gs = ok(save_find(&mut g, &r04, 6, "SF_Test", lay()));
    let mut omit = one("x");
    omit[0].omit = true;
    ok(record_find(&mut g, &omit, 5, lay()));
    let back = ok(read_finds(&g));
    let want: Vec<Vec<StoredRequest>> = vec![one("jean"), r03, r04.clone(), omit];
    let got: Vec<_> = back
        .recent
        .iter()
        .map(|i| back.finds[i].requests.clone())
        .collect();
    t.check(
        "RT round trip of 02/5d/10",
        got == want
            && back.finds[&gs].name.as_deref() == Some("SF_Test")
            && back.finds[&gs].requests == r04
            && back.finds[&164].found == Some(3)
            && back.last_id == Some(168),
        || format!("{back:?}"),
    );

    t.report("FND-08");
}

/// The manager's changes go into the file as it is now: a find saved or
/// performed meanwhile stays, and nothing changed writes nothing.
#[test]
fn the_managers_changes_keep_the_others() {
    let mut f = file();
    let a = ok(save_find(&mut f, &one("a"), 1, "A", lay()));
    let b = ok(save_find(&mut f, &one("b"), 1, "B", lay()));
    let was = ok(sf::node(&f));
    let mut now = was.clone();
    let before = f.clone();
    assert!(sf::update_in(&mut now, a, &one("a"), "A"));
    assert_eq!(now, was, "the same name and requests");
    ok(sf::write_changes(&mut f, &was, &now, lay()));
    assert_eq!(f, before);
    assert!(sf::update_in(&mut now, a, &one("z"), "A2"));
    assert!(sf::delete_in(&mut now, b));
    ok(save_find(&mut f, &one("c"), 1, "C", lay()));
    ok(sf::write_changes(&mut f, &was, &now, lay()));
    let finds = ok(read_finds(&f));
    let saved = finds.saved().map(|s| {
        let text = s.requests[0].criteria[0].1.as_str();
        (s.name.as_deref().unwrap_or_default(), text)
    });
    assert_eq!(saved.collect::<Vec<_>>(), [("A2", "z"), ("C", "c")]);
}
