//! PLG-01 v1.0 and PLG-02 v1.1 vectors: step 157 *Installer le fichier de
//! plug-in* on fake files in a MemFs (never the real Extensions folder),
//! and the `Get` values with no plug-in. Run with `--nocapture` for the
//! summary.
#![allow(clippy::panic)]

mod common;

use std::cell::RefCell;
use std::path::{Path, PathBuf};
use std::rc::Rc;

use cal01::Value;
use common::Tally;
use fmstore::containers::{MemDisk, create_container_field, insert};
use fmstore::header::Header;
use fmstore::occurrences::read_occurrences;
use fmstore::plugins::{
    CANCELLED_TEXT, Environment, INSTALL_PLUGIN_FILE, Install, PluginHost, PluginLoader,
    default_folder, install, installed_fm_plugins, installed_fm_plugins_as_json,
};
use fmstore::record::Record;
use fmstore::records::{FieldInfo, create_record};
use fmstore::runtime::{Calc, FileSystem, MemFs, Runtime};
use fmstore::scripts::{
    self, FieldRef, ObjRef, ScriptDef, Step, create_script, empty_step, set_error_capture,
};
use fmstore::tables::{Author, create_table};
use fmstore::tree::build_items;
use fmstore::update::Layout;

const WHO: Author<'static> = Author {
    user: "user1ab",
    account: "Admin",
};
const T: u32 = 129;
const BAD: &[u8] = b"Hello plug-in";

fn ok<T, E: std::fmt::Debug>(r: Result<T, E>) -> T {
    match r {
        Ok(v) => v,
        Err(e) => panic!("unexpected error: {e:?}"),
    }
}

fn ext() -> PathBuf {
    PathBuf::from("/u/FileMaker/FileMaker Pro/26.0/Extensions")
}

/// A MemFs that also remembers the folders created (MemFs has no empty
/// folders), shared so the test can look after the runtime used it.
#[derive(Clone, Default)]
struct Fs(Rc<RefCell<(MemFs, Vec<PathBuf>)>>);

impl Fs {
    fn file(&self, p: &Path) -> Option<Vec<u8>> {
        self.0.borrow().0.files.get(p).cloned()
    }
    fn count(&self) -> usize {
        self.0.borrow().0.files.len()
    }
    fn made(&self, p: &Path) -> bool {
        self.0.borrow().1.iter().any(|d| d == p)
    }
}

impl FileSystem for Fs {
    fn is_file(&self, p: &Path) -> bool {
        self.0.borrow().0.is_file(p)
    }
    fn read(&self, p: &Path) -> Option<Vec<u8>> {
        self.0.borrow().0.read(p)
    }
    fn write(&mut self, p: &Path, d: &[u8]) -> bool {
        self.0.borrow_mut().0.write(p, d)
    }
    fn rename(&mut self, a: &Path, b: &Path) -> bool {
        self.0.borrow_mut().0.rename(a, b)
    }
    fn create_dir_all(&mut self, p: &Path) -> bool {
        self.0.borrow_mut().1.push(p.to_path_buf());
        true
    }
}

fn host(allow: bool, load: bool) -> PluginHost {
    PluginHost {
        allow_install: allow,
        folder: Some(ext()),
        respond: Box::new(move |_| load),
        ..PluginHost::default()
    }
}

/// An unsigned x64 image: `MZ`, 1024 bytes (PLG-01 §1).
fn dll() -> Vec<u8> {
    let mut d = b"MZ".to_vec();
    d.resize(1024, 0);
    d
}

fn run(h: &mut PluginHost, fs: &mut Fs, c: Option<(&str, &[u8])>, capture: bool) -> Install {
    install(h, c, capture, fs)
}

fn init_alert(name: &str) -> Option<String> {
    Some(format!(
        "L'initialisation de \u{201C}{name}\u{201D} a échoué."
    ))
}

fn plg02(t: &mut Tally) {
    let mut fs = Fs::default();
    let mut h = host(true, false);
    let bad = ext().join("bad.fmx64");
    let r = run(&mut h, &mut fs, Some(("bad.fmx64", BAD)), false);
    t.check(
        "I1",
        r.code == 1550
            && r.alert == init_alert("bad.fmx64")
            && r.prompt.is_none()
            && fs.file(&bad).as_deref() == Some(BAD)
            && BAD.len() == 13,
        || format!("{r:?}"),
    );
    t.check(
        "§2.1 folder created with empty Saved",
        fs.made(&ext().join("Saved")) && fs.count() == 1,
        || format!("{:?}", fs.0.borrow().1),
    );
    let r = run(&mut h, &mut fs, Some(("bad.fmx64", BAD)), true);
    t.check(
        "I2",
        r.code == 1550
            && fs.file(&bad).as_deref() == Some(BAD)
            && fs.file(&ext().join("Saved").join("bad.fmx64")).as_deref() == Some(BAD),
        || format!("{r:?}"),
    );
    let mut fs = Fs::default();
    let r = run(&mut h, &mut fs, Some(("bad.txt", b"Hello")), true);
    t.check("I3", r.code == 1551 && fs.count() == 0, || format!("{r:?}"));
    let r = run(&mut h, &mut fs, None, true);
    t.check("I4", r.code == 1551 && fs.count() == 0, || format!("{r:?}"));
    let mut off = host(false, false);
    let r = run(&mut off, &mut fs, Some(("bad.fmx64", BAD)), false);
    t.check(
        "I5",
        r.code == 3 && r.alert.is_none() && fs.count() == 0 && !fs.made(&ext().join("Saved")),
        || format!("{r:?}"),
    );
    let r = run(&mut off, &mut fs, Some(("bad.txt", b"Hello")), true);
    t.check("I6", r.code == 3 && fs.count() == 0, || format!("{r:?}"));
    t.check(
        "G1",
        format!("[{}]", installed_fm_plugins()) == "[]",
        String::new,
    );
    let json = "{\r\t\"APIVers\" : 2,\r\t\"environment\" : \r\t{\r\t\t\"architecture\" : \"x86_64\",\r\t\t\"platform\" : -2,\r\t\t\"version\" : \"10.0\"\r\t},\r\t\"plugins\" : null\r}";
    let got = installed_fm_plugins_as_json(&Environment::default());
    t.check("G2", got == json, || got.clone());
    let env = Environment {
        architecture: "arm64".into(),
        platform: -2,
        version: "11.0".into(),
    };
    let got = installed_fm_plugins_as_json(&env);
    t.check(
        "G2 host values",
        got.contains("\"architecture\" : \"arm64\"") && got.contains("\"version\" : \"11.0\""),
        || got.clone(),
    );
    let d = default_folder();
    t.check(
        "§2.1 default folder",
        d.as_ref()
            .is_none_or(|d| d.ends_with("FileMaker/FileMaker Pro/26.0/Extensions")),
        || format!("{d:?}"),
    );
}

fn plg01(t: &mut Tally) {
    let nodll = ext().join("nodll.fmx64");
    let saved = ext().join("Saved").join("nodll.fmx64");
    let title = "\"nodll.fmplugin\" provient d'un développeur non identifié";
    let mut fs = Fs::default();
    let r = run(
        &mut host(true, false),
        &mut fs,
        Some(("nodll.fmx64", &dll())),
        false,
    );
    let p = r.prompt.clone();
    t.check(
        "A1",
        r.code == 1
            && r.alert.as_deref() == Some(CANCELLED_TEXT)
            && p.as_ref().is_some_and(|p| {
                p.title == title
                    && p.buttons == ["Charger le plug-in", "Annuler"]
                    && p.always_load == ("Toujours charger ce plug-in", false)
            })
            && fs.file(&nodll) == Some(dll()),
        || format!("{r:?}"),
    );
    let mut v2 = dll();
    v2[2] = 1;
    let r = run(
        &mut host(true, false),
        &mut fs,
        Some(("nodll.fmx64", &v2)),
        true,
    );
    t.check(
        "A2 + reinstall moves to Saved",
        r.code == 1550
            && r.prompt.is_none()
            && fs.file(&nodll) == Some(v2.clone())
            && fs.file(&saved) == Some(dll()),
        || format!("{r:?}"),
    );
    let r = run(
        &mut host(true, true),
        &mut fs,
        Some(("nodll.fmx64", &dll())),
        false,
    );
    t.check(
        "A3",
        r.code == 1550
            && r.prompt.as_ref().is_some_and(|p| p.title == title)
            && r.alert == init_alert("nodll.fmx64"),
        || format!("{r:?}"),
    );
    let mut fs = Fs::default();
    let r = run(
        &mut host(true, false),
        &mut fs,
        Some(("bad.fmx", BAD)),
        true,
    );
    t.check("A4", r.code == 1551 && fs.count() == 0, || format!("{r:?}"));
    let r = run(
        &mut host(true, false),
        &mut fs,
        Some(("BAD.FMX64", BAD)),
        true,
    );
    t.check(
        "A5",
        r.code == 1550 && fs.file(&ext().join("BAD.FMX64")).as_deref() == Some(BAD),
        || format!("{r:?}"),
    );
    // §2.2: a text file named .fmx64 gets no signature prompt.
    let r = run(
        &mut host(true, true),
        &mut fs,
        Some(("bad.fmx64", BAD)),
        false,
    );
    t.check(
        "text: no prompt",
        r.prompt.is_none() && r.code == 1550,
        || format!("{r:?}"),
    );
    // The loader is the only way to success; BaseCraft ships none.
    struct Works;
    impl PluginLoader for Works {
        fn init(&mut self, _: &Path) -> bool {
            true
        }
    }
    let mut h = host(true, true);
    h.loader = Box::new(Works);
    let r = run(&mut h, &mut fs, Some(("ok.fmx64", BAD)), false);
    t.check("abstract loader", r.code == 0 && r.alert.is_none(), || {
        format!("{r:?}")
    });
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

/// Through the runtime: table `fnd`, container `fC` holding `bad.fmx64`.
fn runtime(t: &mut Tally) {
    let lay = Layout::default();
    let mut f = ok(build_items(Header::new(0x1000), &[], lay));
    ok(create_table(&mut f, "fnd", WHO, lay));
    let occ = ok(read_occurrences(&f))
        .into_iter()
        .find(|(_, o)| o.def.as_ref().is_some_and(|d| d.table == T))
        .map(|(id, _)| id)
        .unwrap_or_else(|| panic!("no occurrence"));
    let (fc, _) = ok(create_container_field(&mut f, T, "fC", None, WHO, lay));
    let v = ok(insert(
        &mut f,
        T,
        "bad.fmx64",
        BAD,
        None,
        &mut MemDisk::default(),
        lay,
    ));
    let info = ok(FieldInfo::from_catalog(&f, T));
    let mut r = Record::default();
    r.fields
        .entry(ok(u16::try_from(fc)))
        .or_default()
        .insert(1, v.text());
    ok(create_record(&mut f, T, &r, &info, lay));
    let mut step: Step = empty_step(INSTALL_PLUGIN_FILE);
    step.reference = Some(ObjRef::Field(FieldRef {
        occurrence: occ,
        field: fc,
    }));
    step.repetition = 1;
    let ids: Vec<u32> = [vec![step.clone()], vec![set_error_capture(true), step]]
        .into_iter()
        .enumerate()
        .map(|(i, steps)| {
            let def = ScriptDef {
                name: format!("s{i}"),
                in_menu: true,
                full_access: false,
                steps,
            };
            ok(create_script(&mut f, &def, None, WHO, lay))
        })
        .collect();
    let fs = Fs::default();
    let mut rt = ok(Runtime::new(f, lay, T));
    rt.fs = Box::new(fs.clone());
    rt.plugins = host(true, false);
    ok(rt.run(ids[0], Value::empty(), &mut Lit));
    let a = rt.alerts.last().cloned();
    t.check(
        "runtime I1",
        rt.last_error() == 1550
            && a.is_some_and(|a| a.code == 1550 && a.text == init_alert("bad.fmx64"))
            && fs.file(&ext().join("bad.fmx64")).as_deref() == Some(BAD),
        || format!("{} {:?}", rt.last_error(), rt.alerts),
    );
    let n = rt.alerts.len();
    ok(rt.run(ids[1], Value::empty(), &mut Lit));
    t.check(
        "runtime I2",
        rt.last_error() == 1550 && rt.alerts.len() == n,
        || format!("{} {:?}", rt.last_error(), rt.alerts),
    );
    rt.plugins.allow_install = false;
    ok(rt.run(ids[0], Value::empty(), &mut Lit));
    t.check(
        "runtime I5: 3, no alert",
        rt.last_error() == 3 && rt.alerts.len() == n,
        || format!("{} {:?}", rt.last_error(), rt.alerts),
    );
}

#[test]
fn plg01_plg02_vectors() {
    let mut t = Tally::default();
    plg02(&mut t);
    plg01(&mut t);
    runtime(&mut t);
    t.report("PLG-01/PLG-02");
}
