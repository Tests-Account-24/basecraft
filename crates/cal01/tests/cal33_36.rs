//! CAL-33 and CAL-36 v1.0 §3: the 21 `Get` functions concatenated at the
//! 8 moments of script `gA` and in the Data Viewer. Each moment is a
//! [`MemoryContext`] fixture; the spec elides parts of most strings (`…`),
//! so the result must match the spec's pieces in order. `cal33_36_summary`
//! prints the results (`--nocapture`).
#![allow(clippy::panic, clippy::type_complexity)]

use cal01::{LocaleElements, MemoryContext, Value, evaluate, get_default};

fn loc() -> &'static LocaleElements {
    fmlocale::fr_fr()
}

/// `(label, parameter)` in the order of the spec's formula.
const F: [(&str, &str); 21] = [
    ("SP", "ScriptParameter"),
    ("SN", "ScriptName"),
    ("SR", "ScriptResult"),
    ("LE", "LastError"),
    ("LMC", "LastMessageChoice"),
    ("SAS", "ScriptAnimationState"),
    ("TOS", "TransactionOpenState"),
    ("AAS", "AllowAbortState"),
    ("ECS", "ErrorCaptureState"),
    ("RN", "RecordNumber"),
    ("RID", "RecordID"),
    ("FC", "FoundCount"),
    ("TRC", "TotalRecordCount"),
    ("ROS", "RecordOpenState"),
    ("ROC", "RecordOpenCount"),
    ("RMC", "RecordModificationCount"),
    ("LN", "LayoutName"),
    ("LNo", "LayoutNumber"),
    ("LTN", "LayoutTableName"),
    ("WN", "WindowName"),
    ("WM", "WindowMode"),
];

/// `SP=…|SN=…|…|WM=…`.
fn formula() -> String {
    F.iter()
        .enumerate()
        .map(|(i, (l, p))| format!("\"{}{l}=\" & Get ( {p} )", if i > 0 { "|" } else { "" }))
        .collect::<Vec<_>>()
        .join(" & ")
}

/// G1, then each moment's changes from the one before; DV last, from G8.
const MOMENTS: &[(&str, &[(&str, &str)], &str)] = &[
    (
        "G1",
        &[
            ("SN", "gA"),
            ("LE", "0"),
            ("LMC", "0"),
            ("SAS", "0"),
            ("TOS", "0"),
            ("AAS", "1"),
            ("ECS", "0"),
            ("RN", "1"),
            ("RID", "3"),
            ("FC", "69"),
            ("TRC", "69"),
            ("ROS", "0"),
            ("ROC", "0"),
            ("RMC", "2"),
            ("LN", "fnd"),
            ("LNo", "1"),
            ("LTN", "fnd"),
            ("WN", "gt"),
            ("WM", "0"),
        ],
        "SP=|SN=gA|SR=|LE=0|LMC=0|SAS=0|TOS=0|AAS=1|ECS=0|RN=1|RID=3|FC=69|TRC=69|ROS=0|ROC=0|RMC=2|LN=fnd|LNo=1|LTN=fnd|WN=gt|WM=0",
    ),
    (
        "G2",
        &[("SP", "P"), ("SN", "gB")],
        "SP=P|SN=gB|SR=|LE=0|LMC=0|SAS=0|TOS=0|AAS=1|ECS=0|RN=1|RID=3|FC=69|…|WM=0",
    ),
    (
        "G3",
        &[("SP", ""), ("SN", "gA"), ("SR", "res")],
        "SP=|SN=gA|SR=res|LE=0|…|AAS=1|ECS=0|RN=1|…",
    ),
    (
        "G4",
        &[("TOS", "1"), ("AAS", "0"), ("ECS", "1")],
        "…|SR=res|LE=0|LMC=0|SAS=0|TOS=1|AAS=0|ECS=1|RN=1|RID=3|…",
    ),
    (
        "G5",
        &[
            ("TOS", "0"),
            ("LE", "101"),
            ("RN", "69"),
            ("RID", "98"),
            ("RMC", "0"),
        ],
        "…|LE=101|LMC=0|SAS=0|TOS=0|AAS=0|ECS=1|RN=69|RID=98|FC=69|TRC=69|ROS=0|ROC=0|RMC=0|…|WM=0",
    ),
    (
        "G6",
        &[("LE", "0"), ("LMC", "2")],
        "…|LE=0|LMC=2|…|RN=69|RID=98|…",
    ),
    (
        "G7",
        &[("RN", "1"), ("RID", "1"), ("FC", "1"), ("WM", "1")],
        "…|LMC=2|SAS=0|TOS=0|AAS=0|ECS=1|RN=1|RID=1|FC=1|TRC=69|ROS=0|ROC=0|RMC=0|LN=fnd|LNo=1|LTN=fnd|WN=gt|WM=1",
    ),
    (
        "G8",
        &[
            ("RN", "2"),
            ("RID", "4"),
            ("FC", "69"),
            ("ROS", "2"),
            ("ROC", "1"),
            ("RMC", "2"),
            ("WM", "0"),
        ],
        "…|RN=2|RID=4|FC=69|TRC=69|ROS=2|ROC=1|RMC=2|…|WM=0",
    ),
    // The Data Viewer, after the run: no script; LastMessageChoice kept,
    // the run settings back to their defaults, the record committed.
    (
        "DV",
        &[
            ("SP", ""),
            ("SN", ""),
            ("SR", ""),
            ("AAS", "1"),
            ("ECS", "0"),
            ("ROS", "0"),
            ("ROC", "0"),
        ],
        "SP=|SN=|SR=|LE=0|LMC=2|SAS=0|TOS=0|AAS=1|ECS=0|RN=2|RID=4|FC=69|TRC=69|ROS=0|ROC=0|RMC=2|LN=fnd|LNo=1|LTN=fnd|WN=gt|WM=0",
    ),
];

/// Whether `s` holds the pieces of `pattern` between `…`, in order, the
/// first at the start and the last at the end unless `…` stands there.
fn matches(s: &str, pattern: &str) -> bool {
    let pieces: Vec<&str> = pattern.split('…').collect();
    if pieces.len() == 1 {
        return s == pattern;
    }
    let (first, last) = (pieces[0], pieces[pieces.len() - 1]);
    if !s.starts_with(first) || !s.ends_with(last) || s.len() < first.len() + last.len() {
        return false;
    }
    let mut rest = &s[first.len()..s.len() - last.len()];
    for p in &pieces[1..pieces.len() - 1] {
        match rest.find(p) {
            Some(i) => rest = &rest[i + p.len()..],
            None => return false,
        }
    }
    true
}

fn ctx(values: &[(String, String)]) -> MemoryContext {
    MemoryContext {
        gets: values
            .iter()
            .map(|(l, v)| {
                let p = F.iter().find(|f| f.0 == l).map_or("", |f| f.1);
                (p.to_string(), Value::Text(v.clone()))
            })
            .collect(),
        current_year: 2026,
        ..Default::default()
    }
}

/// `(id, result, expected)` of every moment.
fn run() -> Vec<(&'static str, String, &'static str)> {
    let mut state: Vec<(String, String)> = Vec::new();
    let mut out = Vec::new();
    for (id, changes, expected) in MOMENTS {
        for (l, v) in *changes {
            state.retain(|(k, _)| k != l);
            state.push((l.to_string(), v.to_string()));
        }
        let got = evaluate(&formula(), loc(), &mut ctx(&state)).text(loc());
        out.push((*id, got, *expected));
    }
    out
}

#[test]
fn moments() {
    for (id, got, expected) in run() {
        assert!(
            matches(&got, expected),
            "{id}: {got}\n  expected {expected}"
        );
    }
}

/// Outside any script, with no record: CAL-36's defaults.
#[test]
fn defaults() {
    let got = evaluate(&formula(), loc(), &mut ctx(&[])).text(loc());
    assert_eq!(
        got,
        "SP=|SN=|SR=|LE=0|LMC=0|SAS=0|TOS=0|AAS=1|ECS=0|RN=|RID=|FC=|TRC=|ROS=|ROC=|RMC=|LN=|LNo=|LTN=|WN=|WM="
    );
    assert_eq!(
        get_default("AllowAbortState"),
        Value::number(cal02::Number::from_i64(1))
    );
    assert_eq!(get_default("ScriptName"), Value::empty());
}

/// 🔸 Result types: numbers for counts, states and ids, text for names,
/// whatever type the context gives.
#[test]
fn types() {
    let state: Vec<(String, String)> = [("FC", "69"), ("SP", "12"), ("LN", "fnd")]
        .iter()
        .map(|(a, b)| (a.to_string(), b.to_string()))
        .collect();
    for (p, number) in [
        ("FoundCount", true),
        ("AllowAbortState", true),
        ("ScriptParameter", false),
        ("LayoutName", false),
    ] {
        let r = evaluate(&format!("Get ( {p} )"), loc(), &mut ctx(&state)).result;
        assert_eq!(matches!(r, Ok(Value::Number(_))), number, "{p}: {r:?}");
    }
    // Case-insensitive names; an unknown parameter is refused.
    let r = evaluate("Get ( windowmode )", loc(), &mut ctx(&[])).result;
    assert_eq!(r, Ok(Value::empty()));
    assert!(
        evaluate("Get ( NoSuchThing )", loc(), &mut ctx(&[]))
            .result
            .is_err()
    );
}

#[test]
fn cal33_36_summary() {
    let r = run();
    for (id, got, _) in &r {
        println!("{id}  {got}");
    }
    let ok = r.iter().filter(|(_, g, e)| matches(g, e)).count();
    println!("CAL-33/36: {ok}/{} moments match", r.len());
}
