//! Copy and paste of the options of script steps, into another file and
//! from FileMaker's XML.
#![allow(clippy::panic, clippy::unwrap_used)]

use fmstore::accountsteps::{AccountAction, AccountStep};
use fmstore::clipboard::{self as clip, CalcSite, Now, Selection, Target};
use fmstore::copies::{CopyKind, save_copy_step};
use fmstore::editing::{UndoAction, undo_redo};
use fmstore::fields::{DataType, NewField, create_field, read_fields};
use fmstore::header::Header;
use fmstore::layouts::{NewKind, create_layout};
use fmstore::menus::create_menu_set;
use fmstore::occurrences::{OccDef, SourcePath, add_source, create_occurrence, set_source};
use fmstore::scripts::{self, Calc, FieldRef, ObjRef, ScriptDef, SortEntry, Step, StoredRequest};
use fmstore::scripts::{create_script, read_scripts};
use fmstore::tables::{Author, create_table};
use fmstore::textio;
use fmstore::tree::{ItemKey, build_items};
use fmstore::update::Layout;
use fmstore::valuelists::{CUSTOM, VlDef, create_value_list};

const WHO: Author<'static> = Author {
    user: "u",
    account: "a",
};
const LAY: fn() -> Layout = Layout::default;

fn ok<T, E: std::fmt::Debug>(r: Result<T, E>) -> T {
    r.unwrap_or_else(|e| panic!("{e:?}"))
}

fn calc(t: &str) -> Calc {
    Calc {
        source: t.as_bytes().to_vec(),
        exec: t.as_bytes().to_vec(),
    }
}

fn compiler(t: &str, _: CalcSite<'_>, _: Now<'_>) -> Option<Calc> {
    Some(calc(t))
}

fn text(b: &[u8]) -> String {
    String::from_utf8_lossy(b).into_owned()
}

struct Fx {
    file: Vec<u8>,
    script: u32,
    layout: u32,
    source: u32,
    menus: u32,
    list: u32,
    table: u32,
    /// The occurrence of `Invoices`, and of a table of `Other`.
    occ: u32,
    far: u32,
    /// Fields `A` and `B`.
    f: [u32; 2],
}

/// The same names in each, other numbers with `shift`.
fn file(shift: bool) -> Fx {
    let f = &mut ok(build_items(Header::new(0x1000), &[], LAY()));
    let path = |p: &str| vec![SourcePath::parse(p)];
    if shift {
        ok(create_table(f, "Zero", WHO, LAY()));
        ok(add_source(f, "Zero", &path("file:Zero"), WHO, LAY()));
        ok(create_menu_set(f, "Zero", "", &[3], WHO, LAY()));
        ok(create_value_list(
            f,
            "Zero",
            &VlDef::new(CUSTOM),
            &["z"],
            WHO,
            LAY(),
        ));
    }
    let t = ok(create_table(f, "Invoices", WHO, LAY()));
    if shift {
        ok(create_field(
            f,
            t.id,
            "Zero",
            &NewField::standard(DataType::Text),
            WHO,
            LAY(),
        ));
    }
    let fields = ["A", "B"].map(|n| {
        ok(create_field(
            f,
            t.id,
            n,
            &NewField::standard(DataType::Text),
            WHO,
            LAY(),
        ))
        .0
    });
    let source = ok(add_source(f, "Other", &path("file:Other"), WHO, LAY()));
    let far = ok(create_occurrence(
        f,
        "Far",
        &OccDef::new(source, 1),
        WHO,
        LAY(),
    ));
    let menus = ok(create_menu_set(f, "Short", "", &[3], WHO, LAY()));
    let list = ok(create_value_list(
        f,
        "Sizes",
        &VlDef::new(CUSTOM),
        &["S"],
        WHO,
        LAY(),
    ));
    if shift {
        ok(create_layout(
            f,
            "Zero",
            t.occurrence,
            NewKind::Form,
            true,
            None,
            WHO,
            LAY(),
        ));
    }
    let layout = ok(create_layout(
        f,
        "L",
        t.occurrence,
        NewKind::Form,
        true,
        None,
        WHO,
        LAY(),
    ));
    let def = ScriptDef {
        name: "S".into(),
        in_menu: true,
        full_access: false,
        steps: vec![],
    };
    let script = ok(create_script(f, &def, None, WHO, LAY()));
    Fx {
        file: f.clone(),
        script,
        layout,
        source,
        menus,
        list,
        table: t.id,
        occ: t.occurrence,
        far,
        f: fields,
    }
}

/// Every kind of option, in the numbers of `x`.
fn steps(x: &Fx) -> Vec<Step> {
    let [a, b] = x.f;
    let field = |field| FieldRef {
        occurrence: x.occ,
        field,
    };
    let path = |p: &str| vec![SourcePath::parse(p)];
    let named = |code: u16, n: &str| Step {
        reference: Some(ObjRef::Variable),
        repetition: 1,
        parts: [(
            0x20,
            scripts::Part {
                name: Some(n.into()),
                ..Default::default()
            },
        )]
        .into(),
        ..scripts::empty_step(code)
    };
    let mut by_list = SortEntry::new(x.occ, b, false);
    by_list.direction = 2;
    by_list.value_list = Some(x.list);
    let order = vec![SortEntry::new(x.occ, a, true), by_list];
    let request = |omit, f, t: &str| StoredRequest {
        omit,
        criteria: vec![(field(f), t.into())],
    };
    let requests = vec![request(false, a, ">1\r& <2"), request(true, b, "x")];
    let related = |table, layout, external_layouts| scripts::Related {
        table,
        layout,
        show_only: true,
        new_window: false,
        match_all: true,
        external_layouts,
        style: None,
    };
    let import = textio::ImportOptions {
        format: textio::Format::Csv,
        charset: textio::Charset::Utf8,
        occurrence: x.occ,
        method: textio::Method::Update,
        options: textio::BY_NAME | textio::AUTO_ENTER,
        mapping: vec![(a, textio::Map::Match), (b, textio::Map::Import)],
        auto_enter: vec![(a, 2), (b, 0)],
        source: None,
        xlsx: None,
        xml_file: None,
    };
    let export = textio::ExportOptions {
        format: textio::Format::Tab,
        charset: textio::Charset::Windows,
        occurrence: x.occ,
        fields: vec![b, a],
        layout_formats: true,
    };
    let mut url = named(scripts::INSERT_FROM_URL, "$u");
    url.flags |= 0x1185;
    url.param2 = 0x1000;
    url.parts.entry(0).or_default().calc = Some(calc("\"https://x.test\""));
    url.parts.entry(1).or_default().calc = Some(calc("\"-X POST\""));
    let mut exists = named(scripts::GET_FILE_EXISTS, "$e");
    exists.flags |= 0x0025;
    exists.parts.entry(0).or_default().paths = Some(path("file:$p"));
    let mut pdf = named(fmstore::pdfsteps::CLOSE_PDF, "$pdf");
    pdf.flags |= 0x0002;
    pdf.parts.entry(1).or_default().calc = Some(calc("\"n.pdf\""));
    pdf.kept
        .insert(ItemKey::value(vec![vec![0, 0x0B]]), vec![0, 0, 0, 1]);
    vec![
        scripts::sort_records(Some(order), false),
        scripts::perform_find_with(requests),
        scripts::go_to_related_record(related(x.occ, Some(x.layout), false)),
        // A layout of the other file.
        scripts::go_to_related_record(related(x.far, Some(77), true)),
        scripts::set_field(
            FieldRef {
                occurrence: x.far,
                field: 9,
            },
            calc("1"),
        ),
        Step {
            source: Some(x.source),
            ..scripts::perform_script(78, None)
        },
        scripts::open_file(x.source, true),
        scripts::close_file(x.source),
        Step {
            reference: Some(ObjRef::Object(x.menus)),
            flags: 0x0208,
            ..scripts::install_menu_set()
        },
        Step {
            reference: Some(ObjRef::Object(x.table)),
            param: 1,
            ..scripts::empty_step(182)
        },
        undo_redo(UndoAction::Toggle),
        save_copy_step(CopyKind::Clone, path("file:c.fmp12")),
        // (Its name in FileMaker's XML is not known.)
        save_copy_step(CopyKind::Compacted, path("file:c.fmp12")),
        textio::import_records_step(path("file:in.csv"), &import).unwrap(),
        textio::export_records_step(path("file:out.tab"), &export).unwrap(),
        url,
        exists,
        pdf,
    ]
}

fn copy(x: &Fx) -> String {
    let n = ok(read_scripts(&x.file))[&x.script].steps.len();
    let all: Vec<usize> = (0..n).collect();
    let sel = Selection::Steps {
        script: x.script,
        positions: &all,
    };
    let (kind, xml) = ok(clip::copy(&x.file, sel, Some(&text))).unwrap();
    clip::snippet(kind, &xml)
}

/// Pastes `xml` in the script of `x`: its steps, and what was left out.
fn paste(x: &mut Fx, xml: &str) -> (Vec<Step>, Vec<String>) {
    let at = Target::Script {
        id: x.script,
        after: None,
    };
    let p = ok(clip::paste(
        &mut x.file,
        xml,
        at,
        Some(&compiler),
        WHO,
        LAY(),
    ));
    let mut s = ok(read_scripts(&x.file))[&x.script].steps.clone();
    for s in &mut s {
        (s.number, s.uid) = (0, None);
        s.kept.retain(|k, _| k.full != [vec![0xD9]]);
    }
    (s, p.skipped)
}

fn snippet(steps: &str) -> String {
    format!(r#"<fmxmlsnippet type="FMObjectList">{steps}</fmxmlsnippet>"#)
}

fn same(got: &[Step], want: &[Step]) {
    for (g, w) in got.iter().zip(want) {
        assert_eq!(g, w);
    }
    assert_eq!(got.len(), want.len());
}

/// To a file with the same names and other numbers, and back.
#[test]
fn every_option_is_pasted_by_name() {
    let (mut a, mut b) = (file(false), file(true));
    assert_ne!((a.occ, a.f, a.source), (b.occ, b.f, b.source));
    assert_ne!((a.menus, a.list), (b.menus, b.list));
    let want = steps(&a);
    ok(scripts::add_steps(&mut a.file, a.script, &want, WHO, LAY()));
    let (got, skipped) = paste(&mut b, &copy(&a));
    assert!(skipped.is_empty(), "{skipped:?}");
    same(&got, &steps(&b));
    let mut c = file(false);
    let (got, skipped) = paste(&mut c, &copy(&b));
    assert!(skipped.is_empty(), "{skipped:?}");
    same(&got, &want);
}

/// What the other file does not have is said, and a step that would do
/// more without it is off.
#[test]
fn a_missing_object_is_said() {
    let (mut a, mut b) = (file(false), file(true));
    let all = steps(&a);
    ok(scripts::add_steps(&mut a.file, a.script, &all, WHO, LAY()));
    let id = b.f[1];
    ok(fmstore::fields::rename_field(
        &mut b.file,
        b.table,
        id,
        "B2",
        WHO,
        LAY(),
    ));
    let other = vec![SourcePath::parse("file:Elsewhere")];
    ok(set_source(
        &mut b.file,
        b.source,
        "Else",
        &other,
        WHO,
        LAY(),
    ));
    let (got, skipped) = paste(&mut b, &copy(&a));
    for why in [
        "sort order, unknown field B",
        "find requests with an unknown field",
        "import order, unknown field B",
        "export order, unknown field B",
        "unknown data source Other",
    ] {
        assert!(
            skipped.iter().any(|s| s.contains(why)),
            "{why}: {skipped:?}"
        );
    }
    assert_eq!(got[0].sort.as_ref().map(Vec::len), Some(1));
    assert!(!got[1].enabled && got[1].requests.is_none());
    // A layout, a field and a script of a file that is not the same one.
    assert_eq!((got[3].reference, got[4].reference), (None, None));
    assert!(!got[5].enabled && got[5].reference.is_none());
    assert!(!got[7].enabled, "Close File would close this file");
    assert!(!got[13].raw.contains_key(&0x84), "no column may move");
}

/// Enter Find Mode without its requests stays on: the steps after it would
/// write in the record instead of the request.
#[test]
fn enter_find_mode_stays_on() {
    let mut x = file(false);
    let step = |id: u16| {
        format!(
            r#"<Step enable="True" id="{id}" name="s"><Options param="0" param2="0" repetition="1">0</Options><BaseCraft><Requests><Request omit="False"><Find><Field table="Nowhere" id="1" name="Z"/><Text>x</Text></Find></Request></Requests></BaseCraft></Step>"#
        )
    };
    let both = step(scripts::ENTER_FIND_MODE) + &step(scripts::PERFORM_FIND);
    let (got, skipped) = paste(&mut x, &snippet(&both));
    let on: Vec<bool> = got.iter().map(|s| s.enabled).collect();
    assert_eq!(on, [true, false]);
    assert!(got.iter().all(|s| s.requests.is_none()));
    assert_eq!(skipped.len(), 2, "{skipped:?}");
}

/// CLP-D1 R11 and R13: FileMaker's XML; a step of an unknown kind is
/// refused, an option that is not read is said.
#[test]
fn what_is_not_read_of_filemakers_xml_is_said() {
    let mut x = file(false);
    let (got, skipped) = paste(
        &mut x,
        &snippet(
            r#"<Step enable="True" id="999" name="Dance"/><Step enable="True" id="39" name="Sort Records"><NoInteract state="True"/><Restore state="True"/><SortList Maintain="True" value="True"><Sort type="Ascending"><PrimaryField><Field table="Invoices" id="1" name="A"/></PrimaryField></Sort></SortList></Step><Step enable="True" id="160" name="Insert from URL"><NoInteract state="True"/><DontEncodeURL state="True"/><SelectAll state="True"/><VerifySSLCertificates state="True"/><CURLOptions><Calculation><![CDATA["-k"]]></Calculation></CURLOptions><Calculation><![CDATA["u"]]></Calculation><Text/><Field>$v</Field></Step><Step enable="True" id="142" name="Install Menu Set"><UseAsFileDefault state="True"/><CustomMenuSet id="9" name="Short"/></Step>"#,
        ),
    );
    assert_eq!(got.len(), 3, "{skipped:?}");
    assert!(skipped[0].contains("Dance: unknown step"), "{skipped:?}");
    assert!(
        skipped[1].contains("options not pasted") && skipped[1].contains("SortList"),
        "{skipped:?}"
    );
    assert_eq!(skipped.len(), 2, "{skipped:?}");
    let url = &got[1];
    assert_eq!((url.flags & 0x1180, url.param2), (0x1180, 0x1000));
    assert_eq!(url.parts[&1].calc, Some(calc("\"-k\"")));
    assert_eq!(url.reference, Some(ObjRef::Variable));
    assert_eq!(got[2].reference, Some(ObjRef::Object(x.menus)));
}

/// No password leaves the file, and no account step becomes more
/// permissive than the one copied.
#[test]
fn account_steps() {
    let mut a = file(false);
    let step = |action| AccountStep::<Calc> {
        enabled: true,
        collapsed: false,
        action,
        name: Some(calc("\"who ]]> x\"")),
        password: Some(fmstore::accountsteps::Secret(calc("\"test123\""))),
        no_dialog: true,
        option_given: false,
    };
    let add = step(AccountAction::Add {
        set: 3,
        change_on_next_login: true,
    });
    let off = step(AccountAction::Enable { deactivate: true });
    let all = [
        add.to_step(),
        step(AccountAction::ReLogin).to_step(),
        off.to_step(),
    ];
    ok(scripts::add_steps(&mut a.file, a.script, &all, WHO, LAY()));
    let xml = copy(&a);
    assert!(!xml.contains("test123"), "{xml}");
    let mut b = file(true);
    let (got, skipped) = paste(&mut b, &xml);
    let read = |s: &Step| AccountStep::<Calc>::from_step(s).unwrap();
    for (g, w) in got.iter().zip(&all) {
        assert_eq!(read(g).action, read(w).action);
        assert_eq!(read(g).name, read(w).name);
        assert!(read(g).password.is_none() && g.enabled);
    }
    let asked = skipped.iter().filter(|s| s.contains("password")).count();
    assert_eq!((asked, skipped.len()), (2, 2), "{skipped:?}");
    // A set and an operation this file does not know.
    let (got, skipped) = paste(
        &mut file(true),
        &snippet(
            r#"<Step enable="True" id="134" name="Add Account"><PrivilegeSet id="40" name="Clerks"/></Step><Step enable="True" id="137" name="Enable Account"><AccountOperation value="Odd"/></Step>"#,
        ),
    );
    let set = |s: &Step| match read(s).action {
        AccountAction::Add { set, .. } => set,
        _ => 99,
    };
    assert_eq!(set(&got[0]), 0);
    assert!(
        skipped
            .iter()
            .any(|s| s.contains("unknown privilege set Clerks"))
    );
    assert!(!got[1].enabled, "{skipped:?}");
}

/// Nothing odd in the clipboard stops the program.
#[test]
fn hostile_steps() {
    let mut x = file(false);
    let odd = r#"<Step id="39"><BaseCraft><Sort options="x"><Key direction="999"><Field/></Key><Key/></Sort><Requests><Request><Find/></Request></Requests><Part n="70000"/><Part n="1" value="0é" table="?"/><Raw key="999">ZZ</Raw><Raw key="134">0</Raw><Item key="00">00</Item><Item key="000B">000000000000000000</Item><ImportOrder options="00"/><ExportOrder options="zz"><Field/></ExportOrder><Object id="-1"/><Source file="|"/><Lost/></BaseCraft></Step>"#;
    let all: String = [35u16, 36, 39, 28, 142, 143, 144, 160, 169, 182, 245, 246]
        .iter()
        .map(|c| odd.replace("39", &c.to_string()))
        .collect();
    let (got, skipped) = paste(&mut x, &snippet(&all));
    assert_eq!(got.len(), 12);
    assert!(!skipped.is_empty());
    assert!(ok(read_fields(&x.file, x.table)).fields.len() >= 2);
}

/// A value list from fields keeps its second field's options, and one of
/// another file its file.
#[test]
fn value_lists_keep_their_options() {
    use fmstore::valuelists::{self as vl, read_value_lists};
    let (mut a, mut b) = (file(false), file(true));
    let defs = |x: &Fx| {
        let f = |n: usize| vl::FieldRef::new(x.occ, x.f[n]);
        [
            VlDef {
                second_options: vl::RELATED | vl::BY_SECOND | vl::SECOND_ONLY,
                second: f(1),
                related_from: x.occ,
                resort: Some(vl::Resort {
                    block: vl::RESORT_BLOCK,
                    language: 2,
                }),
                ..VlDef::field(f(0))
            },
            VlDef {
                data_source: x.source,
                external_list: 4,
                ..VlDef::new(vl::EXTERNAL)
            },
        ]
    };
    let ids = defs(&a).map(|d| {
        ok(create_value_list(
            &mut a.file,
            &format!("v{}", d.kind),
            &d,
            &[],
            WHO,
            LAY(),
        ))
    });
    let (kind, xml) = ok(clip::copy(
        &a.file,
        Selection::ValueLists(&ids),
        Some(&text),
    ))
    .unwrap();
    let xml = clip::snippet(kind, &xml);
    let to = Target::File;
    let p = ok(clip::paste(
        &mut b.file,
        &xml,
        to,
        Some(&compiler),
        WHO,
        LAY(),
    ));
    assert!(p.skipped.is_empty(), "{:?}", p.skipped);
    let all = ok(read_value_lists(&b.file));
    let got: Vec<_> = p.created.iter().map(|c| all[&c.1].def.clone()).collect();
    assert_eq!(got, defs(&b).map(Some));
}

/// An object's XML (`LayoutObjectList`) of `kind` holding `inner`.
fn object(kind: &str, inner: &str) -> String {
    format!(
        r#"<fmxmlsnippet type="LayoutObjectList"><Layout><Object type="{kind}" key="1" LabelKey="0" flags="0" rotation="0"><Bounds top="10" left="10" bottom="40" right="90"/>{inner}</Object></Layout></fmxmlsnippet>"#
    )
}

fn paste_object(x: &mut Fx, xml: &str) -> (u32, Vec<String>, String) {
    let to = Target::Layout(x.layout);
    let p = ok(clip::paste(
        &mut x.file,
        xml,
        to,
        Some(&compiler),
        WHO,
        LAY(),
    ));
    let id = p.created[0].1;
    let sel = Selection::LayoutObjects {
        layout: x.layout,
        ids: &[id],
    };
    let (kind, back) = ok(clip::copy(&x.file, sel, Some(&text))).unwrap();
    (id, p.skipped, clip::snippet(kind, &back))
}

/// LAY-10 §2.4: a button's icon goes with it, one copy in the library.
#[test]
fn a_buttons_icon_is_copied_and_pasted() {
    use fmstore::icons::{fnam, read_icons};
    let hex = |b: &[u8]| b.iter().map(|x| format!("{x:02X}")).collect::<String>();
    let svg = "<svg viewBox=\"0 0 9 9\"><g class=\"fm_fill\"><rect/></g></svg>";
    let stream = |t: &str, b: &[u8]| {
        let n = b.len();
        format!(
            "<Stream size=\"{n}\"><Type>{t}</Type><HexData>{}</HexData></Stream>",
            hex(b)
        )
    };
    let streams = [
        stream("FNAM", &fnam("ic.svg").unwrap()),
        stream("GLPH", &[1]),
        stream("SVG ", svg.as_bytes()),
    ]
    .concat();
    let button = format!(
        r#"<ButtonObj buttonFlags="0" iconSize="24" displayType="2">{streams}</ButtonObj>"#
    );
    let mut x = file(false);
    let (id, skipped, back) = paste_object(&mut x, &object("Button", &button));
    assert!(skipped.is_empty(), "{skipped:?}");
    let objs = ok(fmstore::layouts::read_objects(&x.file, x.layout));
    let i = objs.get(id).unwrap().button_icon().unwrap();
    assert_eq!((i.icon, i.size, i.display), (Some(1), 24, 2));
    let (_, _, again) = paste_object(&mut x, &back);
    assert_eq!(ok(read_icons(&x.file)).len(), 1);
    for xml in [back, again] {
        let flat = xml.replace(['\n', '\t', '\r'], "");
        assert!(flat.contains(&streams), "{flat}");
        assert!(flat.contains(r#"iconSize="24" displayType="2""#), "{flat}");
    }
    let odd = r#"<ButtonObj iconSize="-3" displayType="99"><Stream><Type>SVG </Type><HexData>0</HexData></Stream></ButtonObj>"#;
    let (_, skipped, _) = paste_object(&mut x, &object("Button", odd));
    assert_eq!(skipped, ["button: its icon"]);
}

/// LAY-04 §2.6: alignment, border styles and a portal's alternate rows; a
/// style no one reads is said.
#[test]
fn alignment_and_border_styles() {
    let mut x = file(false);
    let css = "self:normal .self\n{\n\ttext-align: right;\n\tborder-top-style: dashed;\n\t-fm-portal-alt-background: true;\n\tpadding-top: 3pt;\n}\n";
    let css = format!("<LocalCSS><![CDATA[{css}]]></LocalCSS>");
    let (_, skipped, back) = paste_object(&mut x, &object("Rectangle", &css));
    assert_eq!(skipped, ["styles not pasted: padding-top"]);
    for want in [
        "text-align: right;",
        "border-top-style: dashed;",
        "-fm-portal-alt-background: true;",
    ] {
        assert!(back.contains(want), "{back}");
    }
}

/// Save a Copy as XML: an overridden shortcut and action, a sub-menu, the
/// containers' base folder and the names of every step.
#[test]
fn what_the_xml_copy_says() {
    use fmstore::menus::{
        NewItem, NewMenu, OPTIONS_OBSERVED, add_menu_item, create_menu, set_item_overrides,
    };
    use fmstore::xmlcopy::{Options, save_as_xml};
    let mut x = file(false);
    let f = &mut x.file;
    let new = NewMenu {
        name: "M",
        comment: "",
        title: None,
        options: OPTIONS_OBSERVED,
    };
    let m = ok(create_menu(f, &new, WHO, LAY()));
    let blank = NewItem::Command {
        command: 0,
        name: None,
    };
    ok(add_menu_item(f, m, &blank, None, WHO, LAY()));
    ok(add_menu_item(f, m, &NewItem::Submenu(3), None, WHO, LAY()));
    ok(set_item_overrides(
        f,
        m,
        0,
        Some((0x4B, 5)),
        true,
        WHO,
        LAY(),
    ));
    ok(fmstore::containers::set_base_folder(f, Some("fnd/"), LAY()));
    let odd = [10, 132, 160, 999].map(scripts::empty_step);
    ok(scripts::add_steps(f, x.script, &odd, WHO, LAY()));
    let xml = ok(save_as_xml(f, &Options::default()));
    for want in [
        r#"<Shortcut key="75" modifier="5">"#,
        r#"action="True" Shortcut="True""#,
        r#"isSubMenuItem="True""#,
        r#"<BaseDirectory name="fnd/""#,
        r#"name="Delete All Records""#,
        r#"name="Export Field Contents""#,
        r#"name="Insert from URL""#,
        r#"name="&lt;unknown&gt; [999]""#,
    ] {
        assert!(xml.contains(want), "{want}");
    }
}

/// PRN-02 §2.1b, SCR-24: a dialog asked for stays, and the options of
/// Save Records as PDF, Convert File and Execute SQL are read or said.
#[test]
fn filemakers_dialogs_and_options() {
    let step = |id: u16, name: &str, inner: &str| {
        format!(r#"<Step enable="True" id="{id}" name="{name}">{inner}</Step>"#)
    };
    let on = |t: &str| format!(r#"<{t} state="True"/>"#);
    let asks = r#"<NoInteract state="False"/>"#;
    let all = [
        step(43, "Print", asks),
        step(43, "Print", &on("NoInteract")),
        step(
            144,
            "Save Records as PDF",
            &[
                asks,
                &on("CreateDirectories"),
                &on("AutoOpen"),
                &on("CreateEmail"),
            ]
            .concat(),
        ),
        step(
            139,
            "Convert File",
            &(on("NoInteract")
                + r#"<DataSourceType value="File"/><UniversalPathList>file:a.csv</UniversalPathList>"#),
        ),
        step(117, "Execute SQL", r#"<Query>x</Query>"#),
    ];
    let (got, skipped) = paste(&mut file(false), &snippet(&all.concat()));
    let dialog = |s: &Step| s.flags & scripts::NO_DIALOG == 0;
    assert!(dialog(&got[0]) && !dialog(&got[1]) && dialog(&got[2]));
    assert_eq!(got[2].flags & 0x0200, 0x0200);
    assert_eq!(got[2].param2 & 0x6000, 0x6000, "open it, mail it");
    assert_eq!((got[3].param, dialog(&got[3])), (1, false));
    assert!(got[3].parts[&0].paths.is_some());
    assert_eq!(
        skipped,
        ["step Execute SQL: options not pasted: Query"],
        "said"
    );
}
