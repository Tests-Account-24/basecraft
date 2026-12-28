//! IO-06 §3 (D01–D07): folder import through the Import Records step of
//! [`fmstore::runtime`] on a synthetic file (table `x`: the five default
//! fields, then `img` (container), `t`, `n`) and the analyst's folder
//! `imp` rebuilt in a [`MemFs`]. Run with `--nocapture` for the summary.
#![allow(clippy::panic)]

mod common;

use std::path::PathBuf;

use cal01::Value;
use common::Tally;
use fmstore::containers::{self, create_container_field};
use fmstore::fields::{DataType, NewField, create_field};
use fmstore::folderimport::{
    NONE_FOUND_ALERT, PICTURE_EXT, PICTURE_SOURCES, TEXT_EXT, skipped_alert,
};
use fmstore::header::Header;
use fmstore::occurrences::{SourcePath, read_occurrences};
use fmstore::record::{Record, read_record};
use fmstore::records::{FieldInfo, create_record, record_path};
use fmstore::runtime::{Calc, MemFs, Runtime};
use fmstore::scripts::{self, SHOW_ALL, ScriptDef, Step, create_script, set_error_capture};
use fmstore::tables::{Author, create_table};
use fmstore::textio::{
    Charset, FolderOptions, Format, ImportOptions, Map, Transfer, import_records_step, transfer_of,
};
use fmstore::tree::build_items;
use fmstore::update::Layout;

const WHO: Author<'static> = Author {
    user: "user1ab",
    account: "Admin",
};
const T: u32 = 129;
const IMG: u32 = 6;
const TF: u32 = 7;
const NF: u32 = 8;

fn ok<T, E: std::fmt::Debug>(r: Result<T, E>) -> T {
    match r {
        Ok(v) => v,
        Err(e) => panic!("unexpected error: {e:?}"),
    }
}

struct Lit;

impl Calc for Lit {
    fn eval(&mut self, f: &scripts::Calc, _rt: &mut Runtime) -> Result<Value, u16> {
        Ok(Value::Text(String::from_utf8_lossy(&f.source).into_owned()))
    }
    fn text(&self, v: &Value) -> String {
        v.to_text(fmlocale::fr_fr())
    }
    fn truth(&self, _v: &Value) -> bool {
        false
    }
}

/// Table `x` with `img`, `t`, `n` and one record; its occurrence.
fn db() -> (Vec<u8>, u32) {
    let mut f = ok(build_items(Header::new(0x1000), &[], Layout::default()));
    ok(create_table(&mut f, "x", WHO, Layout::default()));
    ok(create_container_field(
        &mut f,
        T,
        "img",
        None,
        WHO,
        Layout::default(),
    ));
    for n in ["t", "n"] {
        let spec = NewField::standard(DataType::Text);
        ok(create_field(&mut f, T, n, &spec, WHO, Layout::default()));
    }
    let info = ok(FieldInfo::from_catalog(&f, T));
    let mut r = Record::default();
    r.fields.entry(7).or_default().insert(1, "avant".into());
    ok(create_record(&mut f, T, &r, &info, Layout::default()));
    let occ = ok(read_occurrences(&f))
        .into_iter()
        .find(|(_, o)| o.def.as_ref().is_some_and(|d| d.table == T))
        .map(|(id, _)| id)
        .unwrap_or_else(|| panic!("no occurrence"));
    (f, occ)
}

/// A PNG of `w` × `h` (signature and IHDR only).
fn png(w: u32, h: u32) -> Vec<u8> {
    let mut v = b"\x89PNG\r\n\x1a\n\x00\x00\x00\x0DIHDR".to_vec();
    v.extend(w.to_be_bytes());
    v.extend(h.to_be_bytes());
    v.extend([8, 6, 0, 0, 0]);
    v
}

/// The folder `C:/db/imp` of §3.
fn imp() -> MemFs {
    let mut fs = MemFs::default();
    let mut put = |n: &str, b: &[u8]| {
        fs.files
            .insert(PathBuf::from(format!("C:/db/imp/{n}")), b.to_vec());
    };
    put("a.png", &png(2, 1));
    put("b.jpg", b"\xFF\xD8\xFF\xE0\x00\x10JFIF\x00");
    put("c.png", &png(1, 1));
    put("fake.png", b"not an image!");
    put("t1.txt", "ligne1\r\nligne2 é".as_bytes());
    put("t2.txt", b"deux");
    put("sub/d.png", &png(3, 3));
    fs
}

fn opts(occ: u32, fo: FolderOptions) -> ImportOptions {
    let fields: Vec<u32> = (1..=8).collect();
    ImportOptions::new(
        Format::Folder(fo),
        Charset::Utf8,
        occ,
        &[IMG, TF, NF],
        &fields,
    )
}

fn step(o: &ImportOptions, path: &str) -> Step {
    import_records_step(vec![SourcePath::parse(path)], o).unwrap_or_else(|| panic!("ids"))
}

fn show_all() -> Step {
    Step {
        code: SHOW_ALL,
        enabled: true,
        ..Step::default()
    }
}

fn runtime(f: &[u8], scripts: Vec<(bool, Vec<Step>)>) -> (Runtime, Vec<u32>) {
    let mut f = f.to_vec();
    let mut ids = vec![];
    for (i, (capture, steps)) in scripts.into_iter().enumerate() {
        let def = ScriptDef {
            name: format!("s{i}"),
            in_menu: true,
            full_access: false,
            steps: [vec![set_error_capture(capture), show_all()], steps].concat(),
        };
        ids.push(ok(create_script(
            &mut f,
            &def,
            None,
            WHO,
            Layout::default(),
        )));
    }
    let mut rt = ok(Runtime::new(f, Layout::default(), T));
    rt.path = PathBuf::from("C:/db/x.fmp12");
    rt.fs = Box::new(imp());
    (rt, ids)
}

fn value(file: &[u8], id: u32, field: u32) -> String {
    let rec = ok(read_record(file, &record_path(T, id).unwrap_or_default()));
    rec.fields
        .get(&ok(u16::try_from(field)))
        .and_then(|r| r.get(&1))
        .cloned()
        .unwrap_or_default()
}

/// (img, t, n) of every record of the found set.
fn rows(rt: &Runtime) -> Vec<[String; 3]> {
    let f = &rt.file;
    rt.found_ids()
        .iter()
        .map(|&id| [value(f, id, IMG), value(f, id, TF), value(f, id, NF)])
        .collect()
}

#[test]
fn io06_folder_import() {
    let mut t = Tally::default();
    let (f, occ) = db();
    let pic = |r, s| FolderOptions {
        by_reference: r,
        pictures: true,
        subfolders: s,
    };
    let text = FolderOptions {
        pictures: false,
        ..FolderOptions::default()
    };
    let d01 = opts(occ, pic(true, true));
    let d02 = opts(occ, pic(false, false));
    let d03 = opts(occ, text);
    // v1.0.1: the name's target, not imported, uses up its source field.
    let mut skip = d01.clone();
    skip.mapping[1].1 = Map::Skip;
    let (mut rt, ids) = runtime(
        &f,
        vec![
            (true, vec![step(&d01, "file:imp/")]),
            (true, vec![step(&d02, "file:imp/")]),
            (true, vec![step(&d03, "file:imp/")]),
            (true, vec![step(&d01, "file:nope/")]),
            (true, vec![step(&d03, "file:imp/sub/")]),
            (false, vec![step(&d01, "file:imp/")]),
            (false, vec![step(&d03, "file:imp/sub/")]),
            (true, vec![step(&skip, "file:imp/")]),
        ],
    );
    let run = |rt: &mut Runtime, i: usize| {
        ok(rt.run(ids[i], Value::empty(), &mut Lit));
        (rt.last_error(), rt.found_count())
    };

    // Key 86 round trip (🔸 BTCH).
    let s = step(&d01, "file:imp/");
    let k86 = s.raw.get(&0x86).cloned().unwrap_or_default();
    let back = matches!(transfer_of(&s), Some(Transfer::Import(o)) if o == d01);
    t.check("key 86", k86.starts_with(b"BTCH") && back, || {
        format!("{k86:02X?} {back}")
    });
    t.check(
        "defaults",
        FolderOptions::default() == pic(true, false),
        || format!("{:?}", FolderOptions::default()),
    );

    // D01: images by reference, with subfolders.
    let r = run(&mut rt, 0);
    let got = rows(&rt);
    let names: Vec<&str> = got.iter().map(|r| r[1].as_str()).collect();
    t.check(
        "D01",
        r == (700, 5)
            && names == ["a.png", "b.jpg", "c.png", "fake.png", "d.png"]
            && got[0][0] == "image:/C:/db/imp/a.png"
            && got[3][0] == "image:/C:/db/imp/fake.png"
            && got[0][2] == "file://C:/db/imp/a.png"
            && got[4][2] == "file://C:/db/imp/sub/d.png",
        || format!("{r:?} {got:?}"),
    );
    // D01, read back: a picture by reference, its path and file name.
    let v = containers::Value::parse(&got[0][0]);
    let disk = containers::MemDisk([("C:/db/imp/a.png".to_string(), vec![1, 2])].into());
    let c = v
        .as_ref()
        .and_then(|v| containers::read(&rt.file, T, v, &disk).ok());
    t.check(
        "D01 reader",
        v == Some(containers::Value::Picture {
            path: "/C:/db/imp/a.png".to_string(),
        }) && v.as_ref().and_then(|v| v.file_name()) == Some("a.png")
            && v.as_ref().map(|v| v.text()).as_deref() == Some(got[0][0].as_str())
            && c.is_some_and(|c| {
                c.name == "a.png"
                    && c.bytes == [1, 2]
                    && matches!(c.storage, containers::Storage::Picture { .. })
            }),
        || format!("{v:?}"),
    );

    // D02: embedded, no subfolders; fake.png empty.
    let r = run(&mut rt, 1);
    let got = rows(&rt);
    let text_of = |v: &str| {
        containers::Value::parse(v)
            .and_then(|v| containers::get_as_text(&rt.file, T, &v).ok())
            .unwrap_or_default()
    };
    let texts: Vec<String> = got.iter().map(|r| text_of(&r[0])).collect();
    t.check(
        "D02",
        r == (700, 4) && texts == ["a.png", "b.jpg", "c.png", ""] && got[3][0].is_empty(),
        || format!("{r:?} {got:?} {texts:?}"),
    );

    // D03: text files.
    let r = run(&mut rt, 2);
    let got = rows(&rt);
    t.check(
        "D03",
        r == (700, 2)
            && got[0] == ["ligne1\rligne2 é", "t1.txt", "file://C:/db/imp/t1.txt"]
            && got[1][0] == "deux",
        || format!("{r:?} {got:?}"),
    );

    // D04: missing folder, found set unchanged (all 12 records).
    let r = run(&mut rt, 3);
    t.check("D04", r == (100, 12), || format!("{r:?}"));

    // D05: text files in a folder with only images.
    let r = run(&mut rt, 4);
    t.check("D05", r == (708, 12), || format!("{r:?}"));

    // D06 (and 708's): the alerts without error capture.
    let before = rt.alerts.len();
    run(&mut rt, 5);
    run(&mut rt, 6);
    let texts: Vec<Option<String>> = rt.alerts[before..].iter().map(|a| a.text.clone()).collect();
    let d06 = "2 fichier(s) de “imp” n'ont pu être importés car ils ne sont pas du type spécifié.";
    t.check(
        "D06",
        skipped_alert(2, "imp") == d06
            && texts == [Some(d06.to_string()), Some(NONE_FOUND_ALERT.to_string())],
        || format!("{texts:?}"),
    );

    // D07: source fields.
    t.check(
        "D07",
        PICTURE_SOURCES
            == [
                "Image",
                "Nom du fichier",
                "Chemin d'accès au fichier",
                "Miniature d'image",
            ],
        || format!("{PICTURE_SOURCES:?}"),
    );
    t.check(
        "extensions",
        PICTURE_EXT.contains(&"png") && TEXT_EXT == ["txt"],
        String::new,
    );

    let r = run(&mut rt, 7);
    let got = rows(&rt);
    t.check(
        "position",
        r == (700, 5) && got[0] == ["image:/C:/db/imp/a.png", "", "file://C:/db/imp/a.png"],
        || format!("{r:?} {got:?}"),
    );

    t.report("IO-06");
    assert!(t.fail.is_empty(), "{:?}", t.fail);
}
