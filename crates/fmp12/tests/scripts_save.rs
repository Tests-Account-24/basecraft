//! Script writer on the FileMaker starter templates (skipped when they are
//! not installed; override the directory with FMP12_TEMPLATES).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::path::PathBuf;

use fmp12::scripts::{
    Calc, DialogButton, FieldRef, LayoutDest, Script, SortOrder, Step, StepParams, id, scripts,
};
use fmp12::scripts_save::{save_scripts, step_entries};
use fmp12::write::{self, Entry};

fn template_files() -> Vec<PathBuf> {
    let dir = std::env::var_os("FMP12_TEMPLATES")
        .map(PathBuf::from)
        .unwrap_or_else(|| r"C:\Program Files\FileMaker\FileMaker Pro\DynamicTemplates".into());
    let mut out = Vec::new();
    for t in std::fs::read_dir(dir).into_iter().flatten().flatten() {
        for f in std::fs::read_dir(t.path()).into_iter().flatten().flatten() {
            if f.path().extension().is_some_and(|e| e == "fmp12") {
                out.push(f.path());
            }
        }
    }
    // Plus the oracle files (FMP12_ORACLE), e.g. a script of 57 pasted steps.
    if let Some(d) = std::env::var_os("FMP12_ORACLE") {
        for f in std::fs::read_dir(d).into_iter().flatten().flatten() {
            if f.path().extension().is_some_and(|e| e == "fmp12") {
                out.push(f.path());
            }
        }
    }
    out.sort();
    out
}

fn ipath(e: &Entry) -> Option<Vec<u32>> {
    e.path.iter().map(|p| fmp12::path_int(p)).collect()
}

/// Step list and parameter entries of script `s` as stored.
fn stored(entries: &[Entry], s: u32) -> (Vec<Entry>, u32) {
    let mut out = Vec::new();
    let mut last = 0;
    for e in entries {
        let Some(p) = ipath(e) else { continue };
        let list = p == [17, 5, s] && e.item.get(1) == Some(&4) && e.item[0] <= 7;
        let sub = p.len() >= 4 && p[..3] == [17, 5, s] && matches!(p[3], 4 | 5);
        if list || sub {
            if p == [17, 5, s, 5]
                && let Ok(c) = fmp12::chunk::parse(&e.item)
                && let Some(fmp12::Chunk::Kv { key: 0, data }) = c.first()
            {
                last = fmp12::save::read_len_int(data).unwrap() as u32;
            }
            out.push(e.clone());
        }
    }
    (out, last)
}

#[test]
fn template_scripts_reencode_byte_for_byte() {
    let (mut n, mut steps) = (0, 0);
    for path in template_files() {
        let file = fmp12::File::open(&path).unwrap();
        let entries = write::entries(&file).unwrap();
        for s in scripts(&file).unwrap() {
            if s.steps.is_empty() {
                continue;
            }
            let (mut want, last) = stored(&entries, s.id);
            let (mut got, count) = step_entries(&s);
            assert_eq!(count, last, "{} {}", path.display(), s.name);
            write::sort(&mut want);
            write::sort(&mut got);
            if got != want {
                let extra: Vec<_> = got.iter().filter(|e| !want.contains(e)).collect();
                let missing: Vec<_> = want.iter().filter(|e| !got.contains(e)).collect();
                panic!(
                    "{} script {} {}:
 ours {:02x?}
 theirs {:02x?}",
                    path.display(),
                    s.id,
                    s.name,
                    extra,
                    missing
                );
            }
            n += 1;
            steps += s.steps.len();
        }
    }
    eprintln!("{n} scripts ({steps} steps) re-encode byte for byte");
}

#[test]
fn typed_parameters_encode_back() {
    let (mut n, mut bad) = (0, 0);
    for path in template_files() {
        let file = fmp12::File::open(&path).unwrap();
        for s in scripts(&file).unwrap() {
            for st in &s.steps {
                if matches!(st.params, StepParams::Other | StepParams::None) {
                    continue;
                }
                let mut a = st.clone();
                a.raw.resize(28, 0);
                let mut b = a.clone();
                b.rewrite();
                n += 1;
                // Text keys may differ by SCSU window choice only.
                let same_text = a.raw_params.kv.len() == b.raw_params.kv.len()
                    && a.raw_params.kv.iter().zip(&b.raw_params.kv).all(|(x, y)| {
                        x.0 == y.0 && (x.1 == y.1 || fmp12::text(x.1) == fmp12::text(y.1))
                    });
                let mut b2 = b.raw_params.clone();
                b2.kv = a.raw_params.kv.clone();
                // Non-Latin text: our SCSU windows differ, so the chunk
                // lengths do too; the text must still read the same.
                let cjk = a.raw_params.kv.keys().eq(b.raw_params.kv.keys())
                    && (0..40).all(|p| a.raw_params.text(p) == b.raw_params.text(p))
                    && a.raw_params.text(0).is_some_and(|t| !t.is_ascii());
                if a.raw != b.raw || !cjk && (!same_text || b2 != a.raw_params) {
                    bad += 1;
                    if bad <= 12 {
                        eprintln!(
                            "{} {} step {:?}
  raw {:02x?}
  got {:02x?}
  kv {:02x?}
  got {:02x?}",
                            path.display(),
                            s.name,
                            st.name(),
                            a.raw,
                            b.raw,
                            a.raw_params.kv,
                            b.raw_params.kv
                        );
                    }
                }
            }
        }
    }
    eprintln!("{n} typed steps, {bad} differ");
    assert_eq!(bad, 0);
}

#[test]
fn unchanged_save_keeps_the_file() {
    let Some(path) = template_files()
        .into_iter()
        .find(|p| p.ends_with(r"Tasks\en.fmp12"))
    else {
        return;
    };
    let file = fmp12::File::open(&path).unwrap();
    let list = scripts(&file).unwrap();
    assert_eq!(save_scripts(&file, &list).unwrap(), file.bytes());
}

#[test]
fn edited_and_new_scripts_read_back() {
    let Some(path) = template_files()
        .into_iter()
        .find(|p| p.ends_with(r"Tasks\en.fmp12"))
    else {
        return;
    };
    let file = fmp12::File::open(&path).unwrap();
    let names = fmp12::calc::FileNames::load(&file).unwrap();
    let calc = |s: &str| Calc(fmp12::calc::compile(s, 0, &names).unwrap().tokens);
    let mut list = scripts(&file).unwrap();
    // Edit "Sort by Name": a comment, an If block around a Set Variable,
    // a disabled Beep; descending sort.
    let i = list.iter().position(|s| s.name == "Sort by Name").unwrap();
    let mut comment = Step::new(id::COMMENT);
    comment.params = StepParams::Comment("Edited by BaseCraft".into());
    let mut if_ = Step::new(id::IF);
    if_.params = StepParams::Condition(Some(calc("Get ( FoundCount ) > 0")));
    let mut set = Step::new(id::SET_VARIABLE);
    set.params = StepParams::SetVariable {
        name: "$count".into(),
        value: Some(calc("Get ( FoundCount ) & \" tasks\"")),
        repetition: None,
    };
    let end = Step::new(id::END_IF);
    let mut beep = Step::new(id::BEEP);
    beep.enabled = false;
    let s = &mut list[i];
    s.steps.insert(0, comment);
    s.steps.extend([if_, set, end, beep]);
    for st in &mut s.steps {
        if let StepParams::Sort { keys, .. } = &mut st.params {
            keys[0].order = SortOrder::Descending;
        }
    }
    s.name = "Sort by Name (edited)".into();
    // A new script with a dialog and a layout change.
    let mut dialog = Step::new(id::SHOW_CUSTOM_DIALOG);
    dialog.params = StepParams::ShowCustomDialog {
        title: Some(calc("\"Hello\"")),
        message: Some(calc("\"Count: \" & $count")),
        buttons: vec![
            DialogButton {
                label: Some(calc("\"OK\"")),
                commit: true,
            },
            DialogButton {
                label: Some(calc("\"Cancel\"")),
                commit: false,
            },
        ],
        inputs: Default::default(),
    };
    let mut go = Step::new(id::GO_TO_LAYOUT);
    go.params = StepParams::GoToLayout {
        dest: LayoutDest::Layout(2),
        animation: 0,
    };
    let new_id = list.iter().map(|s| s.id).max().unwrap() + 1;
    list.push(Script {
        id: new_id,
        name: "New Script".into(),
        options: 0,
        steps: vec![dialog, go],
    });
    // Delete "Sort by Status".
    list.retain(|s| s.name != "Sort by Status");

    let bytes = save_scripts(&file, &list).unwrap();
    let back = scripts(&fmp12::File::from_bytes(bytes).unwrap()).unwrap();
    assert_eq!(back.len(), list.len());
    assert!(back.iter().all(|s| s.name != "Sort by Status"));
    let ed = back
        .iter()
        .find(|s| s.name == "Sort by Name (edited)")
        .unwrap();
    let ids: Vec<(u16, bool)> = ed.steps.iter().map(|s| (s.id, s.enabled)).collect();
    assert_eq!(ids.first(), Some(&(id::COMMENT, true)));
    assert_eq!(ids.last(), Some(&(id::BEEP, false)));
    assert_eq!(
        ed.steps[0].params,
        StepParams::Comment("Edited by BaseCraft".into())
    );
    let n = ed.steps.len();
    // If → End If link.
    assert_eq!(ed.steps[n - 4].arg as usize, n - 2);
    let StepParams::SetVariable { name, value, .. } = &ed.steps[n - 3].params else {
        panic!()
    };
    assert_eq!(name, "$count");

    assert_eq!(
        value.as_ref().unwrap().text(&names).unwrap(),
        "Get ( FoundCount ) & \" tasks\""
    );
    assert!(ed.steps.iter().any(|s| matches!(&s.params,
        StepParams::Sort { keys, .. } if keys[0].order == SortOrder::Descending)));
    let new = back.iter().find(|s| s.name == "New Script").unwrap();
    assert_eq!(new.id, new_id);
    let StepParams::ShowCustomDialog { buttons, title, .. } = &new.steps[0].params else {
        panic!()
    };
    assert_eq!(buttons.len(), 3);
    assert!(buttons[0].commit && !buttons[1].commit);
    assert_eq!(title.as_ref().unwrap().text(&names).unwrap(), "\"Hello\"");
    assert_eq!(
        new.steps[1].params,
        StepParams::GoToLayout {
            dest: LayoutDest::Layout(2),
            animation: 0
        }
    );
    let _ = FieldRef::default();
}

/// Stored `[17].[1]` key 8.
fn key8(f: &fmp12::File) -> Option<[u8; 16]> {
    let mut out = None;
    f.walk(|path, c| {
        if let fmp12::Chunk::Kv { key: 8, data } = c
            && fmp12::int_path(path).as_deref() == Some(&[17, 1])
        {
            out = (*data).try_into().ok();
        }
    })
    .unwrap();
    out
}

fn hex(b: &[u8]) -> String {
    b.iter().map(|x| format!("{x:02x}")).collect()
}

/// The script catalog digest reproduces key 8 of every committed fixture
/// (none has scripts, hence none has a key 8) and of every template.
#[test]
fn catalog_digest_matches_stored_key8() {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    let mut files = vec![root.join("assets/blank.fmp12")];
    for f in std::fs::read_dir(root.join("tests/fixtures"))
        .unwrap()
        .flatten()
    {
        if f.path().extension().is_some_and(|e| e == "fmp12") {
            files.push(f.path());
        }
    }
    files.extend(template_files());
    for p in files {
        let f = fmp12::File::open(&p).unwrap();
        let d = fmp12::scripts_save::catalog_digest(&write::entries(&f).unwrap());
        assert_eq!(d, key8(&f), "{}", p.display());
    }
}

/// FileMaker 26 writes `786c087f…62da` for one script "Nouveau script"
/// (in a blank file and in an emptied Tasks); a new file gets the same.
#[test]
fn new_script_key8_as_filemaker() {
    let blank = fmp12::File::from_bytes(fmp12::schema_edit::new_file("T").unwrap()).unwrap();
    let list = vec![Script {
        id: 1,
        name: "Nouveau script".into(),
        options: 0,
        steps: vec![Step::new(id::BEEP)],
    }];
    let out = fmp12::File::from_bytes(save_scripts(&blank, &list).unwrap()).unwrap();
    assert_eq!(
        key8(&out).map(|k| hex(&k)).as_deref(),
        Some("786c087fff6b2b8133833d37f78462da")
    );
    // Renamed to that name, it has the same one (issue 2).
    let mut other = list.clone();
    other[0].name = "改名".into();
    let named = fmp12::File::from_bytes(save_scripts(&out, &other).unwrap()).unwrap();
    assert_ne!(key8(&named), key8(&out));
    let again = fmp12::File::from_bytes(save_scripts(&named, &list).unwrap()).unwrap();
    assert_eq!(key8(&again), key8(&out));
    // Deleting it again leaves no key 8, as in a file without scripts.
    let empty = fmp12::File::from_bytes(save_scripts(&out, &[]).unwrap()).unwrap();
    assert_eq!(key8(&empty), None);
}

/// Adding, renaming (also to a non-Latin name) and deleting scripts on the
/// templates: key 8 follows the new list and the names read back.
#[test]
fn script_list_changes_update_key8() {
    for p in template_files() {
        let f = fmp12::File::open(&p).unwrap();
        let mut list = scripts(&f).unwrap();
        let next = list.iter().map(|s| s.id).max().unwrap() + 1;
        let first = list.iter().position(|s| s.options == 8).unwrap();
        list[first].name = "Renommé 改名".into();
        let gone = list.iter().rposition(|s| s.options == 8).unwrap();
        list.remove(gone);
        list.push(Script {
            id: next,
            name: "BC Added".into(),
            options: 0,
            steps: vec![Step::new(id::BEEP)],
        });
        let out = fmp12::File::from_bytes(save_scripts(&f, &list).unwrap()).unwrap();
        let d = fmp12::scripts_save::catalog_digest(&write::entries(&out).unwrap());
        assert!(d.is_some() && d != key8(&f), "{}", p.display());
        assert_eq!(d, key8(&out), "{}", p.display());
        let back: Vec<String> = scripts(&out).unwrap().into_iter().map(|s| s.name).collect();
        let want: Vec<String> = list.into_iter().map(|s| s.name).collect();
        assert_eq!(back, want, "{}", p.display());
    }
}

/// The first script of a file with none (the blank asset): every node of
/// the catalog gets its marker, as FileMaker 26 writes them; without the
/// markers of `[17].[1].[1]` and `[17].[1].[7]` FileMaker Server's
/// consistency check reports a damaged block (error 805).
#[test]
fn first_script_of_a_blank_file_marks_its_nodes() {
    let blank = fmp12::File::from_bytes(include_bytes!("../assets/blank.fmp12").to_vec()).unwrap();
    assert!(scripts(&blank).unwrap().is_empty());
    let list = vec![Script {
        id: 1,
        name: "Nouveau script".into(),
        options: 0,
        steps: vec![Step::new(id::BEEP)],
    }];
    let out = fmp12::File::from_bytes(save_scripts(&blank, &list).unwrap()).unwrap();
    let es = write::entries(&out).unwrap();
    for node in [
        vec![0x11u8],
        vec![0x11, 0x01],
        vec![0x11, 0x01, 0x01],
        vec![0x11, 0x01, 0x07],
        vec![0x11, 0x01, 0x07, 0x01],
    ] {
        let path: Vec<Vec<u8>> = node.iter().map(|b| vec![*b]).collect();
        assert!(
            es.iter()
                .any(|e: &Entry| e.path == path && e.item == [0x80]),
            "no marker for {node:02x?}"
        );
    }
    assert_eq!(scripts(&out).unwrap()[0].name, "Nouveau script");
}

/// New steps whose options differ from their defaults keep them through
/// save and read: `Step::new` puts its default options in the record, so
/// `Step::sync` sees a change (a new Set Error Capture switched Off was
/// saved On).
#[test]
fn new_steps_keep_non_default_options() {
    let blank = fmp12::File::from_bytes(include_bytes!("../assets/blank.fmp12").to_vec()).unwrap();
    let mut capture = Step::new(id::SET_ERROR_CAPTURE);
    assert_eq!(capture.params, StepParams::Switch(true));
    capture.params = StepParams::Switch(false);
    let mut abort = Step::new(id::ALLOW_USER_ABORT);
    let on = !matches!(abort.params, StepParams::Switch(true));
    abort.params = StepParams::Switch(on);
    let list = vec![Script {
        id: 1,
        name: "S".into(),
        options: 0,
        steps: vec![capture, abort],
    }];
    let out = fmp12::File::from_bytes(save_scripts(&blank, &list).unwrap()).unwrap();
    let back = scripts(&out).unwrap();
    let params: Vec<&StepParams> = back[0].steps.iter().map(|s| &s.params).collect();
    assert_eq!(
        params,
        [&StepParams::Switch(false), &StepParams::Switch(on)]
    );
}

/// A script of 140 steps: step node 128 and up is spelled `80 xx`, its
/// parameters `00 xx`, and the step record says `03 02 80 xx` (length 3,
/// a path integer of 2 bytes), as FileMaker 26 writes them; `[S].[5]`
/// key 0 is the count as an id (`02 80 0C`). With `03 01 80 00` FileMaker
/// Server's XML export showed no parameters from step 129 on.
/// `BASECRAFT_STEPS140=<out.fmp12>` keeps the file (checked with
/// `tools/oracle/fms_check.sh`).
#[test]
fn scripts_of_128_steps_and_more_keep_their_parameters() {
    let blank = fmp12::File::from_bytes(include_bytes!("../assets/blank.fmp12").to_vec()).unwrap();
    let names = fmp12::calc::FileNames::load(&blank).unwrap();
    let steps: Vec<Step> = (1..=140)
        .map(|i| {
            let mut s = Step::new(id::SET_VARIABLE);
            s.params = StepParams::SetVariable {
                name: format!("$v{i}"),
                value: Some(Calc(
                    fmp12::calc::compile(&i.to_string(), 0, &names)
                        .unwrap()
                        .tokens,
                )),
                repetition: None,
            };
            s
        })
        .collect();
    let list = vec![Script {
        id: 1,
        name: "Long".into(),
        options: 0,
        steps,
    }];
    let bytes = save_scripts(&blank, &list).unwrap();
    if let Some(p) = std::env::var_os("BASECRAFT_STEPS140") {
        std::fs::write(p, &bytes).unwrap();
    }
    let out = fmp12::File::from_bytes(bytes).unwrap();
    let back = &scripts(&out).unwrap()[0];
    assert_eq!(back.steps.len(), 140);
    for (i, s) in back.steps.iter().enumerate() {
        let StepParams::SetVariable { name, value, .. } = &s.params else {
            panic!("step {i}: {:?}", s.params)
        };
        assert_eq!(name, &format!("$v{}", i + 1));
        assert!(value.is_some(), "step {i}");
    }
    assert_eq!(back.steps[126].raw[..4], [2, 1, 0x7F, 0]);
    assert_eq!(back.steps[127].raw[..4], [3, 2, 0x80, 0]);
    assert_eq!(back.steps[139].raw[..4], [3, 2, 0x80, 0x0C]);
    let es = write::entries(&out).unwrap();
    let count = es
        .iter()
        .find(|e| {
            e.path == [vec![0x11], vec![5], vec![1], vec![5]] && e.item.starts_with(&[0x06, 0])
        })
        .unwrap();
    assert_eq!(count.item, [0x06, 0, 3, 2, 0x80, 0x0C]);
}

/// Script ids from 128 on are written in the catalog as FileMaker writes
/// ids in its catalogs (`02 80 xx`, as in the base table catalog): the
/// display order `[17].[1].[3]`, the name index and the last id. With
/// len-ints (`01 80`) FileMaker Server's XML export listed them as
/// `<unknown>` scripts.
#[test]
fn script_ids_from_128_in_the_catalog() {
    let blank = fmp12::File::from_bytes(include_bytes!("../assets/blank.fmp12").to_vec()).unwrap();
    let list: Vec<Script> = (1..=130)
        .map(|n| Script {
            id: n,
            name: format!("S{n}"),
            options: 0,
            steps: vec![Step::new(id::BEEP)],
        })
        .collect();
    let out = fmp12::File::from_bytes(save_scripts(&blank, &list).unwrap()).unwrap();
    let es = write::entries(&out).unwrap();
    let order: Vec<&Entry> = es
        .iter()
        .filter(|e| e.path == [vec![0x11], vec![1], vec![3]] && e.item != [0x80])
        .collect();
    assert!(order.last().unwrap().item.ends_with(&[3, 2, 0x80, 2]));
    let last = es
        .iter()
        .find(|e| e.path == [vec![0x11], vec![1]] && e.item.starts_with(&[0x06, 0]))
        .unwrap();
    assert_eq!(last.item, [0x06, 0, 3, 2, 0x80, 2]);
    let back = scripts(&out).unwrap();
    assert_eq!(back.len(), 130);
    assert_eq!((back[129].id, back[129].name.as_str()), (130, "S130"));
}

/// SCR-01 v1.2 §2.6: editing a script's steps keeps key 8 as it is
/// (FileMaker does not change it, and opens the file). Renaming it gives the
/// digest of the new name (issue 2: FileMaker refused a file with the old).
#[test]
fn key8_follows_the_names_and_not_the_steps() {
    let blank = fmp12::File::from_bytes(include_bytes!("../assets/blank.fmp12").to_vec()).unwrap();
    let list = vec![Script {
        id: 1,
        name: "A".into(),
        options: 0,
        steps: vec![Step::new(id::BEEP)],
    }];
    let one = fmp12::File::from_bytes(save_scripts(&blank, &list).unwrap()).unwrap();
    let before = key8(&one);
    assert!(before.is_some());
    let mut list = scripts(&one).unwrap();
    list[0].steps.push(Step::new(id::HALT_SCRIPT));
    let out = fmp12::File::from_bytes(save_scripts(&one, &list).unwrap()).unwrap();
    assert_eq!(scripts(&out).unwrap()[0].steps.len(), 2);
    assert_eq!(key8(&out), before);
    list[0].name = "Renamed".into();
    let out = fmp12::File::from_bytes(save_scripts(&out, &list).unwrap()).unwrap();
    assert_eq!(scripts(&out).unwrap()[0].name, "Renamed");
    let d = fmp12::scripts_save::catalog_digest(&write::entries(&out).unwrap());
    assert!(key8(&out) == d && d != before);
}

/// SCR-01 v1.3 §2.6, V1213: reordering scripts or moving one into a
/// folder keeps key 8; creating a folder changes it (🔸 BaseCraft's own
/// digest, the formula is unknown).
#[test]
fn reorder_and_folders_keep_key8() {
    let blank = fmp12::File::from_bytes(include_bytes!("../assets/blank.fmp12").to_vec()).unwrap();
    let s = |id, name: &str, options| Script {
        id,
        name: name.into(),
        options,
        steps: vec![],
    };
    let list = vec![s(1, "p001", 0), s(2, "nm", 0)];
    let one = fmp12::File::from_bytes(save_scripts(&blank, &list).unwrap()).unwrap();
    let before = key8(&one);
    // `nm` dragged to the top.
    let mut list = scripts(&one).unwrap();
    list.reverse();
    let out = fmp12::File::from_bytes(save_scripts(&one, &list).unwrap()).unwrap();
    assert_eq!(scripts(&out).unwrap()[0].name, "nm");
    assert_eq!(key8(&out), before);
    // Creating folder `FX`: changed.
    list.push(s(3, "FX", 1));
    let fx = fmp12::File::from_bytes(save_scripts(&out, &list).unwrap()).unwrap();
    let with_folder = key8(&fx);
    assert_ne!(with_folder, before);
    // `p001` moved after the folder: unchanged.
    let mut list = scripts(&fx).unwrap();
    let p = list.remove(1);
    list.push(p);
    let moved = fmp12::File::from_bytes(save_scripts(&fx, &list).unwrap()).unwrap();
    assert_eq!(scripts(&moved).unwrap()[2].name, "p001");
    assert_eq!(key8(&moved), with_folder);
}

/// SCR-01 v1.2 §2.3, V1203: the steps keep their numbers when reordered
/// (5, 1, 3, 4 after moving step 5 up and deleting step 2) and their
/// parameters; `[S].[5]` key 0 is the highest number.
#[test]
fn step_numbers_are_kept_on_save() {
    let blank = fmp12::File::from_bytes(include_bytes!("../assets/blank.fmp12").to_vec()).unwrap();
    let names = fmp12::calc::FileNames::load(&blank).unwrap();
    let steps: Vec<Step> = (1..=5)
        .map(|i| {
            let mut s = Step::new(id::SET_VARIABLE);
            s.params = StepParams::SetVariable {
                name: format!("$v{i}"),
                value: Some(Calc(
                    fmp12::calc::compile(&i.to_string(), 0, &names)
                        .unwrap()
                        .tokens,
                )),
                repetition: None,
            };
            s
        })
        .collect();
    let list = vec![Script {
        id: 1,
        name: "nm".into(),
        options: 0,
        steps,
    }];
    let one = fmp12::File::from_bytes(save_scripts(&blank, &list).unwrap()).unwrap();
    let mut list = scripts(&one).unwrap();
    let st = &mut list[0].steps;
    st.remove(1);
    let five = st.pop().unwrap();
    st.insert(0, five);
    let out = fmp12::File::from_bytes(save_scripts(&one, &list).unwrap()).unwrap();
    let back = &scripts(&out).unwrap()[0];
    let numbers: Vec<u8> = back.steps.iter().map(|s| s.raw[2]).collect();
    assert_eq!(numbers, [5, 1, 3, 4]);
    let vars: Vec<String> = back
        .steps
        .iter()
        .map(|s| match &s.params {
            StepParams::SetVariable { name, .. } => name.clone(),
            p => panic!("{p:?}"),
        })
        .collect();
    assert_eq!(vars, ["$v5", "$v1", "$v3", "$v4"]);
    assert_eq!(step_entries(back).1, 5);
}

/// SCR-01 §2.1–2.2 (SCR-02 v1.1 §2.6): a folder (`F0` = 1), a script
/// inside it, its end `--` (`F0` = 2), a separator `-` (no flag) and a
/// script left out of the Scripts menu (`F0` = 8) are written in that
/// display order and read back the same, by this crate and by
/// `fmstore`'s tree; clearing « include in menu » on a saved script
/// writes `F0` = 8, setting it again removes `F0`.
#[test]
fn folders_and_menu_flag_round_trip() {
    use fmstore::scripts::{TreeNode, read_script_tree, read_scripts};
    let blank = fmp12::File::from_bytes(include_bytes!("../assets/blank.fmp12").to_vec()).unwrap();
    let s = |id, name: &str, options| Script {
        id,
        name: name.into(),
        options,
        steps: vec![],
    };
    let list = vec![
        s(1, "a", 0),
        s(2, "F", 1),
        s(4, "inF", 0),
        s(3, "--", 2),
        s(5, "-", 0),
        s(6, "hid", 8),
    ];
    let out = save_scripts(&blank, &list).unwrap();
    let f = fmp12::File::from_bytes(out.clone()).unwrap();
    let back = scripts(&f).unwrap();
    assert_eq!(back, list);
    assert!(back[1].is_folder() && back[3].is_separator() && back[4].is_separator());
    assert!(back[0].in_menu() && !back[5].in_menu());
    let tree = read_script_tree(&out).unwrap();
    assert_eq!(
        tree,
        vec![
            TreeNode::Script(1),
            TreeNode::Folder {
                id: 2,
                end: Some(3),
                children: vec![TreeNode::Script(4)],
            },
            TreeNode::Separator(5),
            TreeNode::Script(6),
        ]
    );
    let all = read_scripts(&out).unwrap();
    assert!(all[&1].in_menu() && !all[&6].in_menu());
    // « Include in menu » cleared on `a`, set again on `hid`.
    let mut edited = back.clone();
    edited[0].options = Script::HIDDEN;
    edited[5].options = 0;
    let out = save_scripts(&f, &edited).unwrap();
    assert_eq!(
        scripts(&fmp12::File::from_bytes(out.clone()).unwrap()).unwrap(),
        edited
    );
    let all = read_scripts(&out).unwrap();
    assert!(!all[&1].in_menu() && all[&6].in_menu());
}

/// A script with the full-access flag: the list of scripts cannot change,
/// everything else can.
#[test]
fn a_full_access_script_keeps_the_list_as_it_is() {
    let mut b = include_bytes!("../assets/blank.fmp12").to_vec();
    let def = fmstore::scripts::ScriptDef {
        name: "Admin".into(),
        in_menu: true,
        full_access: true,
        ..Default::default()
    };
    let who = fmstore::tables::Author {
        user: "u",
        account: "Admin",
    };
    fmstore::scripts::create_script(&mut b, &def, None, who, Default::default()).unwrap();
    let f = fmp12::File::from_bytes(b).unwrap();
    let list = scripts(&f).unwrap();
    let mut more = list.clone();
    more.push(Script {
        id: 9,
        name: "New".into(),
        ..Default::default()
    });
    let mut renamed = list.clone();
    renamed[0].name = "Admin 2".into();
    for l in [&more[..], &renamed, &[]] {
        let e = save_scripts(&f, l).unwrap_err().to_string();
        assert!(e.contains("full access"), "{e}");
    }
    let mut edited = list;
    edited[0].steps.push(Step::new(id::BEEP));
    let out = fmp12::File::from_bytes(save_scripts(&f, &edited).unwrap()).unwrap();
    assert_eq!(key8(&out), key8(&f));
    let s = fmstore::scripts::read_scripts(out.bytes()).unwrap();
    let s = s.values().next().unwrap();
    assert!(s.full_access() && s.name == "Admin" && s.steps.len() == 1);
}

/// New steps carry the bytes FileMaker gives them, as the constructors of
/// `fmstore` write them from the specs: (bytes 22–23, options).
#[test]
fn new_steps_have_filemakers_bytes() {
    use fmp12::scripts::{Calc, LayoutDest, RecordDest};
    let of = |s: &Step| {
        let mut s = s.clone();
        s.sync();
        (s.arg, s.options)
    };
    for (step, want) in [
        (id::SET_ERROR_CAPTURE, (0, 0x3_0000)),
        (id::ALLOW_USER_ABORT, (0, 0x1_0000)),
        (id::SET_REVERT_ON_ERROR, (0, 0x3_0000)),
        (id::LOOP, (0, 0x100)),
        (id::PAUSE_RESUME, (0, 2)),
        (id::GO_TO_LAYOUT, (0, 0)),
        (id::GO_TO_RECORD, (4, 2)),
        (id::INSTALL_MENU_SET, (0, 8)),
        (id::SET_FIELD_BY_NAME, (0, 0x800_0000)),
        (46, (0, 0x1000)),
        (48, (0, 0x1200)),
        (74, (0, 2)),
        (97, (0, 2)),
        (132, (0, 0x200)),
    ] {
        assert_eq!(of(&Step::new(step)), want, "step {step}");
    }
    assert_eq!(Step::new(id::INSTALL_MENU_SET).raw[6..9], [2, 1, 0]);
    let calc = Calc(
        fmp12::calc::compile("2", 0, &fmp12::calc::FileNames::default())
            .unwrap()
            .tokens,
    );
    let made = |step: u16, p: StepParams| {
        let mut s = Step::new(step);
        s.params = p;
        s.sync();
        s
    };
    // Off: `0001`. A pause: 1 and `4002`, then 0 and `0002`.
    let s = made(id::SET_REVERT_ON_ERROR, StepParams::Switch(false));
    assert_eq!(of(&s), (0, 0x1_0000));
    let mut s = made(id::PAUSE_RESUME, StepParams::Pause(Some(calc.clone())));
    assert_eq!(of(&s), (1, 0x4002));
    s.params = StepParams::Pause(None);
    assert_eq!(of(&s), (0, 2));
    // Go to Layout, by name with an empty reference.
    let to = |dest| StepParams::GoToLayout { dest, animation: 0 };
    let s = made(id::GO_TO_LAYOUT, to(LayoutDest::Original));
    assert_eq!(of(&s), (1, 2));
    let s = made(id::GO_TO_LAYOUT, to(LayoutDest::Layout(3)));
    assert_eq!((of(&s), &s.raw[6..9]), ((5, 0xA), &[2, 1, 3][..]));
    let s = made(id::GO_TO_LAYOUT, to(LayoutDest::NameByCalc(calc.clone())));
    assert_eq!((of(&s), &s.raw[6..9]), ((3, 0x400A), &[2, 1, 0][..]));
    // `FFFFFFFF` for every record destination.
    let s = made(
        id::GO_TO_RECORD,
        StepParams::GoToRecord {
            dest: RecordDest::First,
            exit_after_last: false,
            dialog: true,
        },
    );
    assert_eq!(s.arg, 1);
    assert_eq!(s.raw_params.get(&[128], 3), Some(vec![0xFF; 4]));
    // Set Variable's repetition 1 is written, and reads as none given.
    let set = StepParams::SetVariable {
        name: "$a".into(),
        value: Some(calc),
        repetition: None,
    };
    let s = made(id::SET_VARIABLE, set.clone());
    assert!(s.raw_params.calc(2).is_some());
    // The flag says a formula is there, and only then.
    let none = StepParams::SetVariable {
        name: "$a".into(),
        value: None,
        repetition: None,
    };
    let n = made(id::SET_VARIABLE, none);
    assert_eq!(n.options & 0x4000 != 0, n.raw_params.calc(2).is_some());
    let blank = fmp12::File::from_bytes(include_bytes!("../assets/blank.fmp12").to_vec()).unwrap();
    let list = [Script {
        id: 1,
        name: "S".into(),
        steps: vec![s],
        ..Default::default()
    }];
    let out = fmp12::File::from_bytes(save_scripts(&blank, &list).unwrap()).unwrap();
    assert_eq!(scripts(&out).unwrap()[0].steps[0].params, set);
}

/// A formula over 1000 bytes is cut as every long value is, in the form
/// `fmstore` reads, and comes back whole.
#[test]
fn long_formulas_are_cut() {
    use fmp12::scripts::Calc;
    let src = format!("\"{}\"", "abcdefghij".repeat(90)) + &" & \"abcdefghij\"".repeat(80);
    let calc = Calc(
        fmp12::calc::compile(&src, 0, &fmp12::calc::FileNames::default())
            .unwrap()
            .tokens,
    );
    assert!(calc.0.len() > 1000);
    let mut s = Step::new(id::EXIT_SCRIPT);
    s.params = StepParams::ExitScript(Some(calc.clone()));
    let blank = fmp12::File::from_bytes(include_bytes!("../assets/blank.fmp12").to_vec()).unwrap();
    let list = [Script {
        id: 1,
        name: "S".into(),
        steps: vec![s],
        ..Default::default()
    }];
    let out = fmp12::File::from_bytes(save_scripts(&blank, &list).unwrap()).unwrap();
    let node = [17, 5, 1, 5, 1, 128, 5];
    for e in write::entries(&out).unwrap() {
        if ipath(&e).is_some_and(|p| p.starts_with(&node)) {
            assert!(e.item.len() < 1010);
        }
    }
    let back = scripts(&out).unwrap();
    assert_eq!(
        back[0].steps[0].params,
        StepParams::ExitScript(Some(calc.clone()))
    );
    let f = &fmstore::scripts::read_scripts(out.bytes()).unwrap()[&1].steps[0];
    assert_eq!(f.parts[&0].calc.as_ref().map(|c| &c.source), Some(&calc.0));
}

/// `list` saved in a blank file and read again.
fn saved(list: &[Script]) -> fmp12::File {
    let blank = fmp12::File::from_bytes(include_bytes!("../assets/blank.fmp12").to_vec()).unwrap();
    fmp12::File::from_bytes(save_scripts(&blank, list).unwrap()).unwrap()
}

/// Steps as BaseCraft 0.1.2 stored them keep their meaning: Go to Layout
/// [original layout] as added (0, `000A`), and a pause given a duration
/// where FileMaker had stored « indefinitely » (0, `4002`).
#[test]
fn steps_of_older_versions_keep_their_meaning() {
    let calc = fmp12::calc::compile("2", 0, &fmp12::calc::FileNames::default()).unwrap();
    let calc = Calc(calc.tokens);
    let old = |step: u16, options: u32, params: StepParams| {
        let mut s = Step::new(step);
        s.options = options;
        s.raw[24..28].copy_from_slice(&options.to_be_bytes());
        s.params = params;
        s
    };
    let original = StepParams::GoToLayout {
        dest: LayoutDest::Original,
        animation: 0,
    };
    let two = StepParams::Pause(Some(calc.clone()));
    let mut steps = vec![old(id::GO_TO_LAYOUT, 0xA, original.clone())];
    for options in [0x4002, 0x4000] {
        let mut s = old(id::PAUSE_RESUME, options, two.clone());
        s.raw_params.set_calc(0, Some(&calc));
        steps.push(s);
    }
    let list = [Script {
        id: 1,
        name: "S".into(),
        steps,
        ..Default::default()
    }];
    let back = scripts(&saved(&list)).unwrap().remove(0).steps;
    // Stored as given: nothing was written anew.
    let bytes: Vec<_> = back.iter().map(|s| (s.arg, s.options)).collect();
    assert_eq!(bytes, [(0, 0xA), (0, 0x4002), (0, 0x4000)]);
    assert_eq!(back[0].params, original);
    assert_eq!((&back[1].params, &back[2].params), (&two, &two));
}

/// Formulas of many sizes, around the 1000-byte cut and far over it, come
/// back whole through both readers, then shorter, then none.
#[test]
fn formulas_of_any_size_come_back() {
    let names = fmp12::calc::FileNames::default();
    let formula = |n: usize| {
        let src = format!("\"{}\"", "a".repeat(n % 97 + 1)) + &" & \"abcdefghij\"".repeat(n / 15);
        Calc(fmp12::calc::compile(&src, 0, &names).unwrap().tokens)
    };
    let mut seed = 0x2545_F491_u64;
    let mut sizes: Vec<usize> = (0..60)
        .map(|_| {
            seed = seed.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1);
            (seed >> 33) as usize % 6000
        })
        .collect();
    sizes.extend(850..1100);
    // Near the 30 000 characters a formula may have.
    sizes.push(29_000);
    let of = |sizes: &[usize]| {
        let steps = sizes.iter().map(|n| {
            let mut s = Step::new(id::EXIT_SCRIPT);
            s.params = StepParams::ExitScript(Some(formula(*n)));
            s
        });
        [Script {
            id: 1,
            name: "S".into(),
            steps: steps.collect(),
            ..Default::default()
        }]
    };
    let same = |f: &fmp12::File, want: &[Script]| {
        let got = scripts(f).unwrap();
        let stored = fmstore::scripts::read_scripts(f.bytes()).unwrap();
        for ((g, w), s) in (got[0].steps.iter().zip(&want[0].steps)).zip(&stored[&1].steps) {
            assert!(g.params == w.params, "{:?}", w.params);
            let c = s.parts[&0].calc.as_ref().map(|c| &c.source);
            assert!(c == g.raw_params.calc(0).map(|c| c.0).as_ref());
        }
    };
    let list = of(&sizes);
    let f = saved(&list);
    same(&f, &list);
    sizes.reverse();
    let mut edited = scripts(&f).unwrap();
    for (s, w) in edited[0].steps.iter_mut().zip(&of(&sizes)[0].steps) {
        s.params = w.params.clone();
    }
    let g = fmp12::File::from_bytes(save_scripts(&f, &edited).unwrap()).unwrap();
    same(&g, &edited);
    for s in &mut edited[0].steps {
        s.params = StepParams::ExitScript(None);
    }
    let h = fmp12::File::from_bytes(save_scripts(&g, &edited).unwrap()).unwrap();
    assert!(
        scripts(&h).unwrap()[0].steps.iter().all(|s| s
            .raw_params
            .kv
            .keys()
            .all(|(p, _)| p.is_empty()))
    );
}

/// `fmstore` reads FileMaker's own scripts and writes them back with
/// no step, option or formula lost (the fillers after a reference become
/// zeros, SCR-01 v1.2 §2.3.1).
#[test]
fn template_steps_replaced_by_themselves() {
    let mut n = 0;
    for path in template_files() {
        let before = std::fs::read(&path).unwrap();
        let mut b = before.clone();
        for (id, s) in fmstore::scripts::read_scripts(&before).unwrap() {
            if s.steps.is_empty() || s.kind() != fmstore::scripts::Kind::Script {
                continue;
            }
            let who = fmp12::save::AUTHOR;
            fmstore::scripts::replace_steps(&mut b, id, &s.steps, who, Default::default()).unwrap();
            let back = fmstore::scripts::read_scripts(&b).unwrap();
            for (x, y) in back[&id].steps.iter().zip(&s.steps) {
                let mut y = y.clone();
                y.leftovers[4] = x.leftovers[4];
                assert!(*x == y, "{} {}", path.display(), s.name);
            }
            assert_eq!(back[&id].steps.len(), s.steps.len());
            n += 1;
        }
    }
    eprintln!("{n} scripts unchanged");
}

/// SCR-D8 R12, R13: the second position of Else If (its End If) and of Go
/// to Record (the End Loop around it) follows the steps when one is put
/// before them, and a step number from 16 512 on is read (R5).
#[test]
fn second_positions_follow_the_steps() {
    let steps = [
        id::LOOP,
        id::GO_TO_RECORD,
        id::END_LOOP,
        id::IF,
        id::ELSE_IF,
        id::ELSE,
        id::END_IF,
        id::GO_TO_RECORD,
    ];
    let list = [Script {
        id: 1,
        name: "S".into(),
        steps: steps.map(Step::new).to_vec(),
        ..Default::default()
    }];
    let second = |f: &fmp12::File| -> Vec<u32> {
        let s = scripts(f).unwrap().remove(0).steps;
        let v = s.iter().filter_map(|s| s.raw_params.get(&[128], 3));
        v.map(|v| u32::from_be_bytes(v.try_into().unwrap()))
            .collect()
    };
    let f = saved(&list);
    assert_eq!(second(&f), [2, 6, u32::MAX]);
    let mut more = scripts(&f).unwrap();
    more[0].steps.insert(0, Step::new(id::BEEP));
    let g = fmp12::File::from_bytes(save_scripts(&f, &more).unwrap()).unwrap();
    assert_eq!(second(&g), [3, 7, u32::MAX]);

    let mut far = scripts(&f).unwrap();
    far[0].steps.clear();
    let mut s = Step::new(id::EXIT_SCRIPT);
    s.raw[..6].copy_from_slice(&[4, 3, 0xC0, 0, 5, 0]);
    let calc = fmp12::calc::compile("2", 0, &fmp12::calc::FileNames::default()).unwrap();
    s.params = StepParams::ExitScript(Some(Calc(calc.tokens)));
    far[0].steps.push(s.clone());
    let h = fmp12::File::from_bytes(save_scripts(&f, &far).unwrap()).unwrap();
    let back = scripts(&h).unwrap().remove(0).steps;
    assert_eq!(back[0].raw[..5], [4, 3, 0xC0, 0, 5]);
    assert_eq!(back[0].params, s.params);
}
