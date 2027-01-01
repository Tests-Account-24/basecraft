//! IO-08 v1.0 (FileMaker clipboard formats): every vector (C1–C9, P1–P3)
//! on a synthetic file, the envelope, malformed input, and a copy →
//! encode → decode → paste round trip for each kind with the « 2 »
//! renames. Formulas are "compiled" by a fake compiler (the text as
//! bytes) and rendered back by a fake `calc_text`. Run with
//! `--nocapture` for the summary.
#![allow(clippy::panic)]

mod common;

use common::Tally;
use fmstore::clipboard::{
    self, CalcSite, ClipError, Kind, Now, Pasted, Selection, Target, copy, decode, encode, paste,
    paste_bytes,
};
use fmstore::customfunctions::{CfDef, create_custom_function, read_custom_functions};
use fmstore::fields::{DataType, Kind as FieldKind, NewField, create_field, read_fields};
use fmstore::header::Header;
use fmstore::layouts::{
    Bounds, NewKind, NewObject, OBJ_FIELD, OBJ_RECTANGLE, Place, SELECTED_AT_SAVE, add_object,
    create_layout, delete_objects, field_record, read_objects, shape_record, text_record,
};
use fmstore::scripts::{
    Calc, FieldRef, ScriptDef, comment, create_script, read_scripts, set_variable,
};
use fmstore::tables::{
    Author, OCCURRENCES, TABLES, create_table, id_value, key_number, read_catalog,
};
use fmstore::themes::{save_style_to_theme, set_local_bold};
use fmstore::tree::{ItemKey, build_items, scan_items};
use fmstore::update::Layout;
use fmstore::valuelists::{CUSTOM, VlDef, create_value_list, read_value_lists};
use fmstore::xmlimport::{Element, parse};

const WHO: Author<'static> = Author {
    user: "user",
    account: "Admin",
};

fn ok<T, E: std::fmt::Debug>(r: Result<T, E>) -> T {
    match r {
        Ok(v) => v,
        Err(e) => panic!("unexpected error: {e:?}"),
    }
}

/// The fake stored form of a formula: its text.
fn calc(t: &str) -> Calc {
    Calc {
        source: t.as_bytes().to_vec(),
        exec: t.as_bytes().to_vec(),
    }
}

fn calc_text(src: &[u8]) -> String {
    String::from_utf8_lossy(src).into_owned()
}

/// Refuses text containing `!!`.
fn compiler(text: &str, _: CalcSite<'_>, _: Now<'_>) -> Option<Calc> {
    (!text.contains("!!")).then(|| calc(text))
}

struct Fixture {
    file: Vec<u8>,
    table: u32,
    t: u32,
    cf1: u32,
    vl1: u32,
    s1: u32,
    layout: u32,
    objects: Vec<u32>,
}

/// Table `fnd` (5 default fields + 13 = 18), field `t` (text), a
/// calculation `c` and an auto-entered `a`; `cf1(x;y) = x + y`; `vl1`
/// = a, b; script `S1` = Set Variable, comment; layout `L` of 26 objects.
fn fixture() -> Fixture {
    let lay = Layout::default();
    let f = &mut ok(build_items(Header::new(0x1000), &[], lay));
    let tb = ok(create_table(f, "fnd", WHO, lay));
    let t = ok(create_field(
        f,
        tb.id,
        "t",
        &NewField::standard(DataType::Text),
        WHO,
        lay,
    ))
    .0;
    let formula = |text: &str| {
        let c = calc(text);
        [
            (
                ItemKey::value(vec![vec![0x04]]),
                id_value(tb.occurrence).unwrap_or_default(),
            ),
            (ItemKey::value(vec![vec![0x05]]), c.source),
            (ItemKey::value(vec![vec![0x06]]), c.exec),
        ]
        .into_iter()
        .collect()
    };
    let cspec = NewField {
        kind: FieldKind::Calculation,
        formula: formula("t & \"x\""),
        ..NewField::standard(DataType::Text)
    };
    ok(create_field(f, tb.id, "c", &cspec, WHO, lay));
    let mut aspec = NewField::standard(DataType::Text);
    aspec.options = aspec.options.with_auto_calc(true).with_not_empty(true);
    aspec.formula = formula("Get ( UUID )");
    ok(create_field(f, tb.id, "a", &aspec, WHO, lay));
    for i in 0..10 {
        ok(create_field(
            f,
            tb.id,
            &format!("n{i}"),
            &NewField::standard(DataType::Number),
            WHO,
            lay,
        ));
    }
    let cf1 = ok(create_custom_function(
        f,
        &CfDef {
            name: "cf1".into(),
            params: vec!["x".into(), "y".into()],
            source: calc("x + y").source,
            exec: calc("x + y").exec,
            all_accounts: true,
        },
        WHO,
        lay,
    ));
    let vl1 = ok(create_value_list(
        f,
        "vl1",
        &VlDef::new(CUSTOM),
        &["a", "b"],
        WHO,
        lay,
    ));
    let s1 = ok(create_script(
        f,
        &ScriptDef {
            name: "S1".into(),
            in_menu: true,
            full_access: false,
            steps: vec![set_variable("$x", calc("1"), calc("1")), comment("note")],
        },
        None,
        WHO,
        lay,
    ));
    let layout = ok(create_layout(
        f,
        "L",
        tb.occurrence,
        NewKind::Form,
        true,
        None,
        WHO,
        lay,
    ));
    let mut objects = vec![];
    for i in 0..13 {
        let top = 100.0 + 25.0 * f64::from(i);
        let b = |l: f64, r: f64| Bounds {
            top,
            left: l,
            bottom: top + 20.0,
            right: r,
        };
        let o: NewObject = match i {
            0 => shape_record(b(10.0, 60.0), OBJ_RECTANGLE).into(),
            _ => NewObject {
                text: Some(format!("lbl{i}")),
                ..text_record(b(10.0, 60.0)).into()
            },
        };
        objects.push(ok(add_object(f, layout, o, Place::Auto, WHO, lay)));
        let fr = FieldRef {
            occurrence: tb.occurrence,
            field: t,
        };
        objects.push(ok(add_object(
            f,
            layout,
            field_record(b(70.0, 200.0), fr, 0, None),
            Place::Auto,
            WHO,
            lay,
        )));
    }
    Fixture {
        file: f.clone(),
        table: tb.id,
        t,
        cf1,
        vl1,
        s1,
        layout,
        objects,
    }
}

fn copied(file: &[u8], sel: Selection<'_>) -> (Kind, String) {
    match ok(copy(file, sel, Some(&calc_text))) {
        Some(c) => c,
        None => panic!("nothing copied"),
    }
}

fn root_of(bytes: &[u8]) -> Element {
    let (_, xml) = ok(decode(bytes));
    ok(parse(&xml))
}

fn count(e: &Element, name: &str) -> usize {
    e.all(name).count()
}

fn pasted(file: &mut Vec<u8>, bytes: &[u8], target: Target) -> Pasted {
    ok(paste_bytes(
        file,
        bytes,
        target,
        Some(&compiler),
        WHO,
        Layout::default(),
    ))
}

fn names(p: &Pasted) -> Vec<String> {
    p.created.iter().map(|c| c.2.clone()).collect()
}

#[test]
fn io08_vectors() {
    let mut t = Tally::default();
    let fx = fixture();
    let f = &fx.file;
    let lay = Layout::default();

    // Format names.
    let all: Vec<&str> = Kind::ALL.iter().map(|k| k.format_name()).collect();
    t.check(
        "formats",
        all == [
            "Mac-XML2", "Mac-XMSS", "Mac-XMSC", "Mac-XMFD", "Mac-XMTB", "Mac-XMFN", "Mac-XMVL",
        ] && Kind::ALL
            .iter()
            .all(|k| Kind::from_format_name(k.format_name()) == Some(*k))
            && clipboard::IMAGE_FORMATS.len() == 3,
        || format!("{all:?}"),
    );

    // C6: custom function, exact bytes.
    let (k, c6) = copied(f, Selection::CustomFunctions(&[fx.cf1]));
    let c6b = encode(k, &c6);
    let want6 = "<fmxmlsnippet type=\"FMObjectList\"><CustomFunction id=\"1\" functionArity=\"2\" visible=\"True\" parameters=\"x;y\" name=\"cf1\"><Calculation><![CDATA[x + y]]></Calculation></CustomFunction></fmxmlsnippet>";
    let (_, x6) = ok(decode(&c6b));
    t.check(
        "C6",
        k == Kind::CustomFunctions
            && x6 == want6
            && c6b.len() == 198
            && c6b[..4] == 194u32.to_le_bytes(),
        || format!("{} {x6}", c6b.len()),
    );

    // C7: value list, exact bytes.
    let (k, c7) = copied(f, Selection::ValueLists(&[fx.vl1]));
    let c7b = encode(k, &c7);
    let want7 = "<fmxmlsnippet type=\"FMObjectList\"><ValueList id=\"1\" name=\"vl1\"><Source value=\"Custom\"></Source><CustomValues><Text>a&#13;b</Text></CustomValues></ValueList></fmxmlsnippet>";
    let (_, x7) = ok(decode(&c7b));
    t.check(
        "C7",
        k == Kind::ValueLists
            && x7 == want7
            && c7b.len() == 175
            && c7b[..4] == 171u32.to_le_bytes(),
        || format!("{} {x7}", c7b.len()),
    );

    // C2: two steps.
    let (k, c2) = copied(
        f,
        Selection::Steps {
            script: fx.s1,
            positions: &[0, 1],
        },
    );
    let c2b = encode(k, &c2);
    let r2 = root_of(&c2b);
    t.check(
        "C2",
        k == Kind::Steps
            && k.format_name() == "Mac-XMSS"
            && r2.attr("type") == Some("FMObjectList")
            && count(&r2, "Step") == 2
            && !c2b[4..].contains(&b'\n')
            && c2b[..4] == (c2b.len() as u32 - 4).to_le_bytes(),
        || c2.clone(),
    );

    // C3: a script with its 2 steps.
    let (k, c3) = copied(f, Selection::Scripts(&[fx.s1]));
    let c3b = encode(k, &c3);
    let r3 = root_of(&c3b);
    let sc = r3.all("Script").next();
    t.check(
        "C3",
        k == Kind::Scripts
            && sc.is_some_and(|s| {
                count(s, "Step") == 2
                    && s.attr("name") == Some("S1")
                    && s.attr("includeInMenu") == Some("True")
                    && s.attr("SiriShortcutVisible") == Some("False")
                    && s.attr("runFullAccess") == Some("False")
            }),
        || c3.clone(),
    );

    // C4: one field.
    let (k, c4) = copied(
        f,
        Selection::Fields {
            table: fx.table,
            ids: &[fx.t],
        },
    );
    let c4b = encode(k, &c4);
    let r4 = root_of(&c4b);
    let fe = r4.all("Field").next();
    let tree = fe.is_some_and(|e| {
        [
            "Comment",
            "AutoEnter",
            "Validation",
            "Storage",
            "Annotation",
            "DisplayNames",
        ]
        .iter()
        .all(|c| count(e, c) == 1)
            && e.attr("dataType") == Some("Text")
            && e.attr("fieldType") == Some("Normal")
            && e.attr("name") == Some("t")
    });
    t.check(
        "C4",
        k == Kind::Fields && count(&r4, "Field") == 1 && tree,
        || c4.clone(),
    );

    // C5: a table with its 18 fields; formulas in the application words.
    let (k, c5) = copied(f, Selection::Tables(&[fx.table]));
    let c5b = encode(k, &c5);
    let r5 = root_of(&c5b);
    let bt = r5.all("BaseTable").next();
    t.check(
        "C5",
        k == Kind::Tables
            && bt.is_some_and(|b| count(b, "Field") == 18 && b.attr("name") == Some("fnd"))
            && c5.contains("<![CDATA[Get ( UUID )]]>")
            && c5.contains("<Calculation table=\"fnd\"><![CDATA[t & \"x\"]]></Calculation>"),
        || c5.clone(),
    );

    // C1: layout objects, declaration and line breaks.
    let (k, c1) = copied(
        f,
        Selection::LayoutObjects {
            layout: fx.layout,
            ids: &fx.objects,
        },
    );
    let c1b = encode(k, &c1);
    let (ty, x1) = ok(decode(&c1b));
    let r1 = ok(parse(&x1));
    let lo = r1.all("Layout").next();
    t.check(
        "C1",
        k == Kind::LayoutObjects
            && ty == "LayoutObjectList"
            && x1.starts_with("<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<fmxmlsnippet type=\"LayoutObjectList\">\n")
            && lo.is_some_and(|l| {
                count(l, "Object") == 26
                    && l.attr("enclosingRectTop") == Some("100")
                    && l.attr("enclosingRectLeft") == Some("10")
                    && l.attr("enclosingRectRight") == Some("200")
            }),
        || x1.chars().take(400).collect(),
    );

    // C8, C9: nothing copied.
    let none = [
        Selection::ManagedLayout(fx.layout),
        Selection::Theme,
        Selection::StandardMenuSet,
        Selection::RelationshipGraph,
    ]
    .into_iter()
    .all(|s| ok(copy(f, s, None)).is_none());
    t.check(
        "C8",
        ok(copy(f, Selection::ManagedLayout(fx.layout), None)).is_none(),
        String::new,
    );
    t.check("C9", none, String::new);

    // P1: C6 into the same file → cf1 2.
    let mut g = f.clone();
    let p1 = pasted(&mut g, &c6b, Target::File);
    let cfs = ok(read_custom_functions(&g));
    let new = cfs.values().find(|c| c.def.name == "cf1 2");
    t.check(
        "P1",
        names(&p1) == ["cf1 2"]
            && new.is_some_and(|c| c.def.params == ["x", "y"] && c.def.source == b"x + y"),
        || format!("{p1:?}"),
    );
    // Third copy (§4 🔸): cf1 3.
    let p1b = pasted(&mut g, &c6b, Target::File);
    t.check("P1-third", names(&p1b) == ["cf1 3"], || format!("{p1b:?}"));

    // P2: hand-written cf2 with id 99.
    let hand = "<fmxmlsnippet type=\"FMObjectList\"><CustomFunction id=\"99\" functionArity=\"1\" visible=\"True\" parameters=\"a\" name=\"cf2\"><Calculation><![CDATA[a * 2]]></Calculation></CustomFunction></fmxmlsnippet>";
    let mut g = f.clone();
    let p2 = pasted(&mut g, &encode_raw(hand), Target::File);
    t.check("P2", names(&p2) == ["cf2"] && p2.created[0].1 != 99, || {
        format!("{p2:?}")
    });

    // P3: C4 into the same table → t 2, options kept.
    let mut g = f.clone();
    let p3 = pasted(&mut g, &c4b, Target::Table(fx.table));
    let fc = ok(read_fields(&g, fx.table));
    t.check(
        "P3",
        names(&p3) == ["t 2"] && fc.named("t 2").is_some(),
        || format!("{p3:?}"),
    );

    // Round trips, each kind.
    // Fields: calculation and auto-enter re-compiled, validation kept.
    let (_, cf) = copied(
        f,
        Selection::Fields {
            table: fx.table,
            ids: &field_ids(f, fx.table, &["c", "a"]),
        },
    );
    let mut g = f.clone();
    let p = pasted(&mut g, &encode(Kind::Fields, &cf), Target::Table(fx.table));
    let fc = ok(read_fields(&g, fx.table));
    let a2 = fc.named("a 2").map(|x| x.options());
    t.check(
        "RT-fields",
        names(&p) == ["c 2", "a 2"]
            && a2.is_some_and(|o| o.auto_calc() && o.not_empty())
            && fc
                .named("c 2")
                .and_then(|x| x.definition)
                .and_then(|d| d.kind())
                == Some(FieldKind::Calculation),
        || format!("{p:?}"),
    );
    // SCH-04 v1.7 §2.9: pasted fields drop the table's field-use node
    // (FileMaker rebuilds it at open); another table's stays.
    let uses = |t: u32| -> Vec<Vec<u8>> {
        vec![
            vec![3],
            vec![0x11],
            vec![1],
            vec![0x0E],
            key_number(t).unwrap_or_default(),
        ]
    };
    let seeded = {
        let mut m: std::collections::BTreeMap<ItemKey, Vec<u8>> =
            ok(scan_items(f)).into_iter().collect();
        for t in [fx.table, 200] {
            let k = [uses(t), vec![vec![0x7F]], vec![vec![5]]].concat();
            for n in 1..k.len() {
                m.entry(ItemKey::marker(k[..n].to_vec())).or_default();
            }
            m.insert(ItemKey::value(k), vec![0xAA]);
        }
        let items: Vec<_> = m.into_iter().collect();
        ok(build_items(Header::new(0x1000), &items, Layout::default()))
    };
    let mut g = seeded.clone();
    pasted(&mut g, &encode(Kind::Fields, &cf), Target::Table(fx.table));
    let under = |f: &[u8], t: u32| {
        ok(scan_items(f))
            .iter()
            .filter(|(k, _)| k.full.starts_with(&uses(t)))
            .count()
    };
    t.check(
        "RT-fields §2.9 node dropped",
        under(&seeded, fx.table) > 0
            && under(&g, fx.table) == 0
            && under(&g, 200) == under(&seeded, 200),
        String::new,
    );
    // Without a compiler: the formulas are listed as skipped.
    let mut g = f.clone();
    let p = ok(paste_bytes(
        &mut g,
        &encode(Kind::Fields, &cf),
        Target::Table(fx.table),
        None,
        WHO,
        lay,
    ));
    t.check(
        "RT-fields-no-compiler",
        names(&p) == ["a 2"] && p.skipped.len() == 2,
        || format!("{p:?}"),
    );

    // Tables: fnd 2 with 18 fields.
    let mut g = f.clone();
    let p = pasted(&mut g, &c5b, Target::File);
    let tid = p.created.first().map(|c| c.1).unwrap_or_default();
    t.check(
        "RT-tables",
        p.created.first().map(|c| c.2.as_str()) == Some("fnd 2")
            && ok(read_fields(&g, tid)).fields.len() == 18
            && ok(read_catalog(&g, &TABLES)).entries.len() == 2,
        || format!("{p:?}"),
    );

    // Scripts: S1 2 with the same steps.
    let mut g = f.clone();
    let p = pasted(&mut g, &c3b, Target::File);
    let ss = ok(read_scripts(&g));
    let orig = &ss[&fx.s1].steps;
    let copy2 = ss.values().find(|s| s.name == "S1 2");
    t.check(
        "RT-scripts",
        names(&p) == ["S1 2"]
            && copy2.is_some_and(|s| {
                s.steps.len() == 2
                    && s.steps
                        .iter()
                        .zip(orig)
                        .all(|(a, b)| a.code == b.code && a.flags == b.flags && a.parts == b.parts)
            }),
        || format!("{p:?}"),
    );

    // Steps: inserted after step 0.
    let mut g = f.clone();
    pasted(
        &mut g,
        &c2b,
        Target::Script {
            id: fx.s1,
            after: Some(0),
        },
    );
    let st = &ok(read_scripts(&g))[&fx.s1].steps;
    let codes: Vec<u16> = st.iter().map(|s| s.code).collect();
    t.check("RT-steps", codes == [141, 141, 89, 89], || {
        format!("{codes:?}")
    });

    // Value lists: vl1 2 = a, b.
    let mut g = f.clone();
    let p = pasted(&mut g, &c7b, Target::File);
    let vls = ok(read_value_lists(&g));
    t.check(
        "RT-valuelists",
        names(&p) == ["vl1 2"]
            && vls
                .values()
                .any(|l| l.name == "vl1 2" && l.values == ["a", "b"]),
        || format!("{p:?}"),
    );

    // Layout objects: 26 more, same texts.
    let mut g = f.clone();
    let p = pasted(&mut g, &c1b, Target::Layout(fx.layout));
    let objs = ok(read_objects(&g, fx.layout));
    let texts = objs
        .objects
        .iter()
        .filter(|o| o.text.as_deref() == Some("lbl5"))
        .count();
    t.check(
        "RT-layout",
        p.created.len() == 26 && objs.objects.len() == 52 && texts == 2 && p.skipped.is_empty(),
        || format!("{p:?}"),
    );

    // LAY-06 v1.3 §2.5 (V02): XML `flags` → stored field 3, and the
    // copy writes them back in the XML form.
    let v02: [(u64, u64); 14] = [
        (0, 0x3000_0000),
        (0x1000_0000, 0x2000_0000),
        (0x2000_0000, 0x1000_0000),
        (0x4000_0000, 0x7000_0000),
        (0x8000_0000, 0xB000_0000),
        (0x1, 0x3000_0001),
        (0x4, 0x3000_0004),
        (0x1_0000, 0x3001_0000),
        (0x20_0000, 0x3020_0000),
        (0x800_0000, 0x3800_0000),
        (0x2, 0x3000_0000),
        (0x2_0000, 0x3000_0000),
        (0x40_0000, 0x3000_0000),
        (0x80_0000, 0x3000_0000),
    ];
    let body: String = v02
        .iter()
        .enumerate()
        .map(|(i, (x, _))| {
            format!(
                "<Object type=\"Text\" flags=\"{x}\"><Bounds top=\"{}\" left=\"0\" bottom=\"{}\" right=\"40\"/><Text><StyledText><Data>v02-{i}</Data></StyledText></Text></Object>",
                10 * i,
                10 * i + 8
            )
        })
        .collect();
    let snippet =
        format!("<fmxmlsnippet type=\"LayoutObjectList\"><Layout>{body}</Layout></fmxmlsnippet>");
    let mut g = f.clone();
    ok(paste(
        &mut g,
        &snippet,
        Target::Layout(fx.layout),
        None,
        WHO,
        lay,
    ));
    let objs = ok(read_objects(&g, fx.layout));
    let got: Vec<u64> = (0..v02.len())
        .map(|i| {
            let t = format!("v02-{i}");
            objs.objects
                .iter()
                .find(|o| o.text.as_deref() == Some(t.as_str()))
                .map_or(0, |o| o.flags)
        })
        .collect();
    let want: Vec<u64> = v02.iter().map(|v| v.1).collect();
    t.check("LAY-06 V02 pasted flags", got == want, || {
        format!("{got:X?}")
    });
    // `Object`'s attribute (LAY-09 v1.5's `<TextObj flags="0">` aside).
    let written = c1b.windows(10).filter(|w| w == b"flags=\"0\" ").count();
    t.check("LAY-06 copied objects carry flags", written == 26, || {
        format!("{written}")
    });
    // LAY-06 v1.5 §2.5 (V20) / IO-08 v1.1: each `Object` carries exactly
    // `type`, `key` (the stored id, not renumbered), `LabelKey`, `name`
    // (named objects only), `flags`, `rotation`, in that order.
    let c1s = String::from_utf8_lossy(&c1b);
    let tags: Vec<&str> = c1s
        .split("<Object ")
        .skip(1)
        .filter_map(|s| s.split('>').next())
        .collect();
    let names = |a: &str| -> Vec<String> {
        a.split("=\"")
            .filter_map(|p| p.rsplit([' ', '"']).next())
            .filter(|n| !n.is_empty())
            .map(str::to_string)
            .collect()
    };
    let shape = tags.iter().all(|a| {
        let n = names(a);
        n == ["type", "key", "LabelKey", "flags", "rotation"]
            || n == ["type", "key", "LabelKey", "name", "flags", "rotation"]
    });
    let keys: Vec<u32> = tags
        .iter()
        .filter_map(|a| a.split(" key=\"").nth(1)?.split('"').next()?.parse().ok())
        .collect();
    t.check(
        "LAY-06 v1.5 V20 Object attributes and keys",
        !tags.is_empty()
            && shape
            && keys == fx.objects
            && tags.iter().all(|a| a.contains(" LabelKey=\"0\" ")),
        || format!("{:?} {keys:?}", tags.first()),
    );
    // `flags` is a signed 32-bit decimal: `-1879048192` is the word
    // `90000000`, read like its unsigned form and written back signed.
    let flags_of = |v: &str| {
        let mut g = f.clone();
        let x = format!(
            "<fmxmlsnippet type=\"LayoutObjectList\"><Layout><Object type=\"Text\" key=\"7\" LabelKey=\"0\" flags=\"{v}\" rotation=\"0\"><Bounds top=\"0\" left=\"0\" bottom=\"8\" right=\"40\"/><Text><StyledText><Data>sg</Data></StyledText></Text></Object></Layout></fmxmlsnippet>"
        );
        ok(paste(&mut g, &x, Target::Layout(fx.layout), None, WHO, lay));
        let o = ok(read_objects(&g, fx.layout))
            .objects
            .into_iter()
            .find(|o| o.text.as_deref() == Some("sg"));
        let copy = o.as_ref().map(|o| {
            let ids = [o.id];
            copied(
                &g,
                Selection::LayoutObjects {
                    layout: fx.layout,
                    ids: &ids,
                },
            )
            .1
        });
        (o.map(|o| o.flags), copy.unwrap_or_default())
    };
    let (signed, copy) = flags_of("-1879048192");
    let (unsigned, _) = flags_of("2415919104");
    t.check(
        "LAY-06 v1.5 signed flags",
        signed.is_some()
            && signed == unsigned
            && copy.contains(" flags=\"-1879048192\" rotation=\"0\">"),
        || format!("{signed:X?} {unsigned:X?} {copy}"),
    );

    // LAY-06 v1.6 §2.5 (V21–V22): a field's `LabelKey` is field 51, its
    // `rotation` the style's entry 613, written back on copy, the bounds
    // as given (the rotated rectangle). v1.7 (V23): on paste, a
    // `LabelKey` naming an object of the same clipboard becomes its new
    // id; `999` (no such object) and `1` (an object of the target layout
    // only) are dropped. The « selected at saving » bit is dropped too.
    let field_xml = c1s
        .split("<Object type=\"Field\"")
        .nth(1)
        .and_then(|s| s.split("</Object>").next())
        .map(|s| format!("<Object type=\"Field\"{s}</Object>"))
        .unwrap_or_default();
    let key = field_xml
        .split(" key=\"")
        .nth(1)
        .and_then(|s| s.split('"').next())
        .unwrap_or_default();
    let field = |k: u32, label: u32, rot: u32| {
        field_xml
            .replacen(&format!(" key=\"{key}\""), &format!(" key=\"{k}\""), 1)
            .replacen("LabelKey=\"0\"", &format!("LabelKey=\"{label}\""), 1)
            .replacen("rotation=\"0\"", &format!("rotation=\"{rot}\""), 1)
    };
    let label = "<Object type=\"Text\" key=\"950\" LabelKey=\"0\" flags=\"4194304\" rotation=\"0\"><Bounds top=\"0\" left=\"0\" bottom=\"8\" right=\"40\"/><Text><StyledText><Data>lb</Data></StyledText></Text></Object>";
    let has_one = ok(read_objects(f, fx.layout)).get(1).is_some();
    let mut g = f.clone();
    let x = format!(
        "<fmxmlsnippet type=\"LayoutObjectList\"><Layout>{}{}{}{label}{}</Layout></fmxmlsnippet>",
        field(960, 950, 2700),
        field(961, 0, 0),
        field(962, 999, 0),
        field(963, 1, 0),
    );
    let p = ok(paste(&mut g, &x, Target::Layout(fx.layout), None, WHO, lay));
    let objs = ok(read_objects(&g, fx.layout)).objects;
    let new: Vec<_> = p
        .created
        .iter()
        .filter_map(|c| objs.iter().find(|o| o.id == c.1))
        .collect();
    let text_id = new
        .iter()
        .find(|o| o.text.as_deref() == Some("lb"))
        .map(|o| o.id);
    let stored: Vec<_> = new
        .iter()
        .filter(|o| o.kind == OBJ_FIELD)
        .map(|o| (o.label_key(), o.rotation()))
        .collect();
    t.check(
        "LAY-06 v1.7 V23 LabelKey renumbered or dropped, rotation in entry 613",
        has_one
            && text_id.is_some()
            && stored == [(text_id, 2700), (None, 0), (None, 0), (None, 0)]
            && new.iter().all(|o| o.flags & SELECTED_AT_SAVE == 0),
        || format!("{stored:?} {text_id:?} {has_one}"),
    );
    let ids: Vec<u32> = new.iter().map(|o| o.id).collect();
    let back = copied(
        &g,
        Selection::LayoutObjects {
            layout: fx.layout,
            ids: &ids,
        },
    )
    .1;
    let want = format!(
        " LabelKey=\"{}\" flags=\"0\" rotation=\"2700\">",
        text_id.unwrap_or(0)
    );
    t.check(
        "LAY-06 v1.6 LabelKey and rotation copied back",
        back.contains(&want) && back.contains(" LabelKey=\"0\" flags=\"0\" rotation=\"0\">"),
        || back.clone(),
    );
    // APP-13 v1.3.1 I14–I19: the title and the help in `05/<id>/04` and
    // `/05`, only with a value, and back right after `Bounds`; a text's
    // `LabelKey` as a field's.
    let acc = |name: &str, s: &str| {
        format!("<{name}><Calculation><![CDATA[\"{s}\"]]></Calculation></{name}>")
    };
    let titled = |k: u32, x: String| {
        let f = field(k, 0, 0);
        let at = f.find("<FieldObj").unwrap_or_default();
        format!("{}{x}{}", &f[..at], &f[at..])
    };
    let mut a = f.clone();
    let x = format!(
        "<fmxmlsnippet type=\"LayoutObjectList\"><Layout>{}{}{}{label}{}</Layout></fmxmlsnippet>",
        titled(960, acc("AccTitle", "TA")),
        titled(961, acc("AccHelp", "HB")),
        titled(962, String::new()),
        label
            .replace("950", "951")
            .replace("LabelKey=\"0\"", "LabelKey=\"950\""),
    );
    let p = ok(paste(
        &mut a,
        &x,
        Target::Layout(fx.layout),
        Some(&compiler),
        WHO,
        lay,
    ));
    let objs = ok(read_objects(&a, fx.layout)).objects;
    let new: Vec<_> = (p.created.iter())
        .filter_map(|c| objs.iter().find(|o| o.id == c.1))
        .collect();
    let of = |c: &Option<fmstore::scripts::Calc>| c.as_ref().map(|c| c.source.clone());
    let got: Vec<_> = (new.iter())
        .map(|o| (of(&o.acc_title), of(&o.acc_help), o.label_key()))
        .collect();
    t.check(
        "APP-13 v1.3.1 I14, I15, I18, I19 title, help and a text's label",
        got == [
            (Some(b"\"TA\"".to_vec()), None, None),
            (None, Some(b"\"HB\"".to_vec()), None),
            (None, None, None),
            (None, None, None),
            (None, None, new.get(3).map(|o| o.id)),
        ],
        || format!("{got:?}"),
    );
    let all: Vec<u32> = new.iter().map(|o| o.id).collect();
    let sel = Selection::LayoutObjects {
        layout: fx.layout,
        ids: &all,
    };
    let back = copied(&a, sel).1;
    let flat = back.split_whitespace().collect::<Vec<_>>().join(" ");
    t.check(
        "APP-13 v1.3 AccTitle and AccHelp after Bounds, only with a value",
        ["AccTitle", "AccHelp"].iter().all(|n| {
            let i = flat.find(&format!("<{n}>"));
            flat.matches(&format!("<{n}>")).count() == 1
                && i.is_some_and(|i| flat[..i].trim_end().ends_with("</Bounds>"))
        }),
        || back.clone(),
    );
    // APP-13 v1.4 §2.6.2 (I22, I23): Save as XML's `Accessibility`, last in
    // its object and only with a value; a deleted label's id stays there,
    // is `0` on the clipboard, and no new object gets it.
    let exported = |f: &[u8]| {
        let o = fmstore::xmlcopy::Options {
            calc_text: Some(&calc_text),
            ..Default::default()
        };
        ok(fmstore::xmlcopy::save_as_xml(f, &o)).replace('\t', "")
    };
    let acc = [
        "<Accessibility>\n<Title>\n<Text><![CDATA[\"TA\"]]></Text>\n</Title>\n</Accessibility>\n</LayoutObject>",
        "<Accessibility>\n<Description>\n<Text><![CDATA[\"HB\"]]></Text>\n</Description>\n</Accessibility>\n</LayoutObject>",
        &format!(
            "<Accessibility>\n<Label>{}</Label>\n</Accessibility>\n</LayoutObject>",
            all[3]
        ),
    ];
    let x = exported(&a);
    t.check(
        "APP-13 v1.4 I23 Accessibility in Save as XML",
        acc.iter().all(|s| x.matches(s).count() == 1) && x.matches("<Accessibility>").count() == 3,
        || x.clone(),
    );
    ok(delete_objects(&mut a, fx.layout, &[all[3]], WHO, lay));
    let one = Selection::LayoutObjects {
        layout: fx.layout,
        ids: &all[4..],
    };
    let (x, clip) = (exported(&a), copied(&a, one).1);
    t.check(
        "APP-13 v1.4 I22 a deleted label",
        x.contains(acc[2]) && clip.contains(" LabelKey=\"0\" "),
        || clip.clone(),
    );
    let mut rec = ok(read_objects(&a, fx.layout))
        .objects
        .into_iter()
        .find(|o| o.id == all[4])
        .map(|o| o.record)
        .expect("the text");
    rec.set(51, fmstore::layouts::Value::Int(u64::from(all[4]) + 2));
    let add = |f: &mut Vec<u8>, rec| ok(add_object(f, fx.layout, rec, Place::Auto, WHO, lay));
    let (n1, n2) = (add(&mut a, rec.clone()), add(&mut a, rec));
    t.check(
        "APP-13 v1.4 a deleted label's id is not given again",
        (n1, n2) == (all[4] + 1, all[4] + 3),
        || format!("{all:?} {n1} {n2}"),
    );
    // Writing the object's style back (Gras on, then off; a new style
    // from it) keeps 613.
    for face in [Some(("Arial", "Bold")), None] {
        ok(set_local_bold(&mut g, fx.layout, ids[0], face, WHO, lay));
    }
    ok(set_local_bold(
        &mut g,
        fx.layout,
        ids[0],
        Some(("Arial", "Bold")),
        WHO,
        lay,
    ));
    ok(save_style_to_theme(
        &mut g, fx.layout, ids[0], "R", WHO, lay,
    ));
    let kept = ok(read_objects(&g, fx.layout))
        .objects
        .into_iter()
        .find(|o| o.id == ids[0])
        .map(|o| (o.label_key(), o.rotation()));
    t.check(
        "LAY-06 v1.6 a style write keeps the rotation",
        kept == Some((text_id, 2700)),
        || format!("{kept:?}"),
    );

    // A formula the compiler refuses is retried as a comment (LOC-01).
    let mut g = f.clone();
    let bad = "<fmxmlsnippet type=\"FMObjectList\"><Step enable=\"True\" id=\"103\" name=\"x\"><Calculation><![CDATA[/* 1 !! 2]]></Calculation></Step></fmxmlsnippet>";
    let p = ok(paste(
        &mut g,
        bad,
        Target::Script {
            id: fx.s1,
            after: None,
        },
        Some(&|_: &str, _: CalcSite<'_>, _: Now<'_>| None),
        WHO,
        lay,
    ));
    let last = ok(read_scripts(&g))[&fx.s1].steps.last().cloned();
    t.check(
        "paste-comment",
        p.skipped == ["step x: formula kept as a comment"]
            && last.is_some_and(|s| {
                // CAL-42a §2.4: one `0D` token, `00` compiled; a formula with
                // its own `/*` is kept as well.
                let kept = [
                    vec![0x0D],
                    ok(fmstore::layouts::text_calc("/* 1 !! 2")).source,
                ];
                s.code == 103
                    && s.parts.get(&0).and_then(|p| p.calc.clone())
                        == Some(Calc {
                            source: kept.concat(),
                            exec: vec![0],
                        })
            }),
        || format!("{p:?}"),
    );

    // Malformed (🔸): errors, the file unchanged, no panic.
    let mut g = f.clone();
    let mut short = c6b.clone();
    short.pop();
    let errs = [
        decode(&[1, 0]).err() == Some(ClipError::Short),
        matches!(
            decode(&short),
            Err(ClipError::Length {
                declared: 194,
                actual: 193
            })
        ),
        matches!(
            decode(&encode_raw("<fmxmlsnippet><a></fmxmlsnippet>")),
            Err(ClipError::Xml(_))
        ),
        matches!(decode(&encode_raw("<other/>")), Err(ClipError::Root(_))),
        matches!(
            decode(&[4, 0, 0, 0, 0xFF, 0xFE, 0, 0]),
            Err(ClipError::NotUtf8)
        ),
        paste(&mut g, "<fmxmlsnippet><Step", Target::File, None, WHO, lay).is_err(),
        matches!(
            paste(&mut g, &c4, Target::File, None, WHO, lay),
            Err(ClipError::Xml(_)) | Err(ClipError::Root(_))
        ),
        paste_bytes(&mut g, &c4b, Target::File, None, WHO, lay)
            == Err(ClipError::Target("a table")),
        paste_bytes(
            &mut g,
            &c2b,
            Target::Script {
                id: 999,
                after: None,
            },
            None,
            WHO,
            lay,
        )
        .is_err(),
    ];
    t.check("malformed", errs.iter().all(|e| *e) && g == fx.file, || {
        format!("{errs:?}")
    });

    t.report("IO-08");
}

/// IO-05 v1.1: Import Records from ODBC pasted (§2.6's XML) is stored as
/// one set up in the dialogs (I10), and copied back as §2.6's tree.
#[test]
fn io05_odbc_step() {
    use fmstore::odbcimport::{OdbcStep, Profile, unliteral};
    let fx = fixture();
    let mut f = fx.file.clone();
    let xml = r#"<fmxmlsnippet type="FMObjectList"><Step enable="True" id="35" name="Importer enregistrements"><NoInteract state="True"/><DisableStepCollapsed state="False"/><Restore state="True"/><VerifySSLCertificates state="False"/><DataSourceType value="ODBCSource"/><Profile QueryType="Query" flags="1600" password="&quot;pX1&quot;" UserName="&quot;u1&quot;" dsn="BCTEST" FieldDelimiter="&#09;" IsPredefined="-1" FieldNameRow="0" DataType="ODBC"><Query>SELECT nom AS t FROM clients WHERE 1=0</Query></Profile><ImportOptions CharacterSet="Windows" KeepOriginalData="False" PreserveContainer="False" MatchFieldNames="True" AutoEnter="True" SplitRepetitions="False" method="Add"/><Table id="1065089" name="fnd"/><TargetFields><Field FieldOptions="0" map="Import" id="6" name="t"/><Field FieldOptions="0" map="DoNotImport" id="7" name="n0"/></TargetFields></Step></fmxmlsnippet>"#;
    // CAL-42a text constants, as the application's compiler makes them.
    let literal = |text: &str, _: CalcSite<'_>, _: Now<'_>| {
        fmstore::layouts::text_calc(&unliteral(text)).ok()
    };
    let target = Target::Script {
        id: fx.s1,
        after: None,
    };
    let p = ok(paste(
        &mut f,
        xml,
        target,
        Some(&literal),
        WHO,
        Layout::default(),
    ));
    assert!(p.skipped.is_empty(), "{:?}", p.skipped);
    let steps = &ok(read_scripts(&f))[&fx.s1].steps;
    let st = &steps[2];
    let k86 = Profile::read(&st.raw[&0x86]).unwrap();
    assert_eq!(
        (k86.dsn.as_str(), k86.user.as_str(), k86.password.as_str()),
        ("BCTEST", "\"u1\"", "\"pX1\"")
    );
    assert_eq!(
        k86.query.as_deref(),
        Some("SELECT nom AS t FROM clients WHERE 1=0")
    );
    let src = |n: u16| st.parts[&n].calc.as_ref().map(|c| c.source.clone());
    assert_eq!(src(1), Some(vec![0x13, 0x02, 0x2F, 0x6B, 0x00]));
    assert_eq!(src(2), Some(vec![0x13, 0x03, 0x2A, 0x02, 0x6B, 0x00]));
    assert!(st.raw.contains_key(&0x84) && st.raw.contains_key(&0xF0));

    // Copied: the same tree, with this file's table and field ids.
    let (k, c) = copied(
        &f,
        Selection::Steps {
            script: fx.s1,
            positions: &[2],
        },
    );
    assert_eq!(k, Kind::Steps);
    let mut want = OdbcStep::from_xml(xml).unwrap();
    let back = OdbcStep::from_xml(&c).unwrap();
    let ids = field_ids(&f, fx.table, &["t", "n0"]);
    want.table.0 = back.table.0;
    for (t, id) in want.targets.iter_mut().zip(ids) {
        t.id = id;
    }
    assert_eq!(back, want);
    assert!(c.contains("<DataSourceType value=\"ODBCSource\"/>"));
    // I12: the step record.
    assert_eq!((st.param, st.flags), (5, 0xC0A2));

    // I13: a query of 128 bytes or more pastes, stores and copies back.
    let long = format!("SELECT {} FROM clients", "a".repeat(200));
    let mut g = fx.file.clone();
    let xml2 = xml.replace("SELECT nom AS t FROM clients WHERE 1=0", &long);
    let target = Target::Script {
        id: fx.s1,
        after: None,
    };
    ok(paste(
        &mut g,
        &xml2,
        target,
        Some(&literal),
        WHO,
        Layout::default(),
    ));
    let st = &ok(read_scripts(&g))[&fx.s1].steps[2];
    let k86 = Profile::read(&st.raw[&0x86]).unwrap();
    assert_eq!(k86.query.as_deref(), Some(long.as_str()));
    let (_, c) = copied(
        &g,
        Selection::Steps {
            script: fx.s1,
            positions: &[2],
        },
    );
    assert_eq!(OdbcStep::from_xml(&c).unwrap().query, long);
}

/// Bytes with a correct length prefix around `xml`.
fn encode_raw(xml: &str) -> Vec<u8> {
    let mut b = (xml.len() as u32).to_le_bytes().to_vec();
    b.extend_from_slice(xml.as_bytes());
    b
}

fn field_ids(f: &[u8], table: u32, names: &[&str]) -> Vec<u32> {
    let fc = ok(read_fields(f, table));
    names
        .iter()
        .filter_map(|n| fc.named(n).map(|x| x.id))
        .collect()
}

/// SCH-03 v1.7 §2.11: « Value from last visited record » with « Data » is
/// copied as `value="PreviousRecord"` and pasted back.
#[test]
fn last_visited_field_xml() {
    let mut fx = fixture();
    let mut spec = NewField::standard(DataType::Text);
    spec.options = spec.options.with_last_visited(true).with_auto_data(true);
    spec.side.data = Some("K".into());
    let made = create_field(&mut fx.file, fx.table, "lvK", &spec, WHO, Layout::default());
    let ids = [ok(made).0];
    let table = fx.table;
    let (k, xml) = copied(&fx.file, Selection::Fields { table, ids: &ids });
    let bytes = encode(k, &xml);
    let auto = |b: &[u8]| {
        let e = root_of(b);
        let a = find(&e, "AutoEnter").map(|a| {
            let at = |n| a.attr(n).map(String::from);
            (at("value"), at("constant"))
        });
        a.unwrap_or_default()
    };
    let want = (Some("PreviousRecord".into()), Some("True".into()));
    assert_eq!(auto(&bytes), want);
    pasted(&mut fx.file, &bytes, Target::Table(table));
    let fields = ok(read_fields(&fx.file, table));
    let back = fields.named("lvK 2").map(|f| f.options());
    assert_eq!(back, fields.named("lvK").map(|f| f.options()));
    assert!(back.is_some_and(|o| o.last_visited() && o.auto_data()));
    // A plain field has no such attribute.
    let (k, xml) = copied(
        &fx.file,
        Selection::Fields {
            table,
            ids: &[fx.t],
        },
    );
    assert_eq!(auto(&encode(k, &xml)).0, None);
}

/// SCR-16 v1.2 §2.4 (W12–W16): New Window's style value through the
/// clipboard. Each spec value pasted as `Styles` is stored in part
/// `0000` key `03` (big-endian) and copied back with the same `Styles`
/// and options attributes; without `Styles` the value comes from
/// `Style` and the options.
#[test]
fn scr16_new_window_styles_xml() {
    let fx = fixture();
    let values: [u32; 18] = [
        0x4027_0602,
        0xC027_0700,
        0xC025_0604,
        0xC011_0010, // W12
        0xC026_0602,
        0xC027_0402,
        0xC025_0602,
        0xC023_0602, // W13
        0x4027_0202,
        0x4007_0602, // W13
        0xC026_0700,
        0xC027_0300,
        0xC007_0700, // W14
        0xC024_0604,
        0xC021_0604,
        0xC005_0604, // W15
        0xC010_0010,
        0xC001_0010, // W16
    ];
    for v in values {
        let mut f = fx.file.clone();
        let xml = format!(
            r#"<fmxmlsnippet type="FMObjectList"><Step enable="True" id="122" name="New Window"><NewWndStyles Style="Document" Styles="{v}"/><Calculation part="0">"w"</Calculation></Step></fmxmlsnippet>"#
        );
        let target = Target::Script {
            id: fx.s1,
            after: None,
        };
        ok(paste(
            &mut f,
            &xml,
            target,
            Some(&compiler),
            WHO,
            Layout::default(),
        ));
        let st = &ok(read_scripts(&f))[&fx.s1].steps[2];
        assert_eq!(st.parts[&0].k03, Some(v.to_be_bytes().to_vec()), "{v:08X}");
        let (_, c) = copied(
            &f,
            Selection::Steps {
                script: fx.s1,
                positions: &[2],
            },
        );
        let e = ok(parse(&c));
        let n = e.all("NewWndStyles").next().unwrap();
        assert_eq!(n.attr("Styles"), Some(v.to_string().as_str()));
        let yn = |b: u32| if v & b != 0 { "Oui" } else { "Non" };
        use fmstore::windows::bits;
        for (a, b) in [
            ("DimParentWindow", bits::DIM),
            ("Toolbars", bits::TOOLBARS),
            ("MenuBar", bits::MENU_BAR),
            ("Close", bits::CLOSE),
            ("Minimize", bits::MINIMIZE),
            ("Maximize", bits::MAXIMIZE),
            ("Resize", bits::RESIZE),
        ] {
            assert_eq!(n.attr(a), Some(yn(b)), "{v:08X} {a}");
        }
        let style =
            ["Document", "Floating", "Dialog", "Card"][usize::from(fmstore::windows::style_of(v))];
        assert_eq!(n.attr("Style"), Some(style));
    }
    // §2.4's example, written as attributes only.
    let mut f = fx.file.clone();
    let xml = r#"<fmxmlsnippet type="FMObjectList"><Step enable="True" id="122" name="New Window"><NewWndStyles DimParentWindow="Non" Toolbars="Oui" MenuBar="Oui" Style="Document" Close="Non" Minimize="Oui" Maximize="Oui" Resize="Oui"/></Step></fmxmlsnippet>"#;
    let target = Target::Script {
        id: fx.s1,
        after: None,
    };
    ok(paste(
        &mut f,
        xml,
        target,
        Some(&compiler),
        WHO,
        Layout::default(),
    ));
    let st = &ok(read_scripts(&f))[&fx.s1].steps[2];
    assert_eq!(st.parts[&0].k03, Some(hex4(0xC026_0602)));
}

/// SCR-16 v1.3 §2.5: Arrange All Windows' `<WindowArrangement>` and
/// Scroll Window's `<ScrollOperation>` through the clipboard; an unknown
/// value is kept as Cascade / ToSelection; a new step has neither.
#[test]
fn scr16_window_options_xml() {
    let fx = fixture();
    let cases = [
        (
            120,
            "Arrange All Windows",
            "WindowArrangement",
            "TileHorizontally",
            "TileHorizontally",
        ),
        (
            120,
            "Arrange All Windows",
            "WindowArrangement",
            "TileVertically",
            "TileVertically",
        ),
        (
            120,
            "Arrange All Windows",
            "WindowArrangement",
            "Cascade",
            "Cascade",
        ),
        (
            120,
            "Arrange All Windows",
            "WindowArrangement",
            "BringAllToFront",
            "BringAllToFront",
        ),
        (
            120,
            "Arrange All Windows",
            "WindowArrangement",
            "Spiral",
            "Cascade",
        ),
        (81, "Scroll Window", "ScrollOperation", "Home", "Home"),
        (81, "Scroll Window", "ScrollOperation", "End", "End"),
        (81, "Scroll Window", "ScrollOperation", "PageUp", "PageUp"),
        (
            81,
            "Scroll Window",
            "ScrollOperation",
            "PageDown",
            "PageDown",
        ),
        (
            81,
            "Scroll Window",
            "ScrollOperation",
            "ToSelection",
            "ToSelection",
        ),
        (
            81,
            "Scroll Window",
            "ScrollOperation",
            "Sideways",
            "ToSelection",
        ),
    ];
    let copy_back = |f: &[u8]| {
        let (_, c) = copied(
            f,
            Selection::Steps {
                script: fx.s1,
                positions: &[2],
            },
        );
        ok(parse(&c))
    };
    for (id, name, tag, v, kept) in cases {
        let mut f = fx.file.clone();
        let xml = format!(
            r#"<fmxmlsnippet type="FMObjectList"><Step enable="True" id="{id}" name="{name}"><{tag} value="{v}"/></Step></fmxmlsnippet>"#
        );
        let target = Target::Script {
            id: fx.s1,
            after: None,
        };
        ok(paste(
            &mut f,
            &xml,
            target,
            Some(&compiler),
            WHO,
            Layout::default(),
        ));
        let e = copy_back(&f);
        let el = e.all(tag).next().unwrap_or_else(|| panic!("{tag} {v}"));
        assert_eq!(el.attr("value"), Some(kept), "{tag} {v}");
    }
    // A new step: neither element.
    for (id, tag) in [(120, "WindowArrangement"), (81, "ScrollOperation")] {
        let mut f = fx.file.clone();
        let xml = format!(
            r#"<fmxmlsnippet type="FMObjectList"><Step enable="True" id="{id}" name="x"></Step></fmxmlsnippet>"#
        );
        let target = Target::Script {
            id: fx.s1,
            after: None,
        };
        ok(paste(
            &mut f,
            &xml,
            target,
            Some(&compiler),
            WHO,
            Layout::default(),
        ));
        assert_eq!(copy_back(&f).all(tag).count(), 0, "{tag}");
    }
}

fn hex4(v: u32) -> Vec<u8> {
    v.to_be_bytes().to_vec()
}

/// Pastes one step's XML at the end of `s1`; the stored step (position 2)
/// and its copy back, parsed.
fn step_round_trip(fx: &Fixture, step: &str) -> (fmstore::scripts::Step, Element) {
    let mut f = fx.file.clone();
    let xml = format!(r#"<fmxmlsnippet type="FMObjectList">{step}</fmxmlsnippet>"#);
    let target = Target::Script {
        id: fx.s1,
        after: None,
    };
    ok(paste(
        &mut f,
        &xml,
        target,
        Some(&compiler),
        WHO,
        Layout::default(),
    ));
    let st = ok(read_scripts(&f))[&fx.s1].steps[2].clone();
    let (_, c) = copied(
        &f,
        Selection::Steps {
            script: fx.s1,
            positions: &[2],
        },
    );
    (st, ok(parse(&c)))
}

/// The first descendant element of `e` named `name`.
fn find<'a>(e: &'a Element, name: &str) -> Option<&'a Element> {
    e.children.iter().find_map(|c| match c {
        fmstore::xmlimport::Node::El(x) if x.name == name => Some(x),
        fmstore::xmlimport::Node::El(x) => find(x, name),
        _ => None,
    })
}

fn find_all<'a>(e: &'a Element, name: &str, out: &mut Vec<&'a Element>) {
    for c in &e.children {
        if let fmstore::xmlimport::Node::El(x) = c {
            if x.name == name {
                out.push(x);
            }
            find_all(x, name, out);
        }
    }
}

/// SCR-21 v1.1 §2.3.1 (D05, D06): Show Custom Dialog's three input fields,
/// variable targets and password option through the clipboard XML, both
/// ways; a new step has no dialog elements.
#[test]
fn scr21_dialog_inputs_xml() {
    use fmstore::scripts::{InputTarget, ObjRef, custom_dialog_of};
    let fx = fixture();
    let field = |name: &str| format!(r#"<Field table="fnd" id="0" name="{name}"/>"#);
    let label = |t: &str| format!(r#"<Label><Calculation><![CDATA["{t}"]]></Calculation></Label>"#);
    let step = |inputs: [(String, bool); 3]| {
        let fields: String = inputs
            .iter()
            .enumerate()
            .map(|(i, (f, pw))| {
                let pw = if *pw { "True" } else { "False" };
                format!(
                    r#"<InputField UsePasswordCharacter="{pw}">{f}{}</InputField>"#,
                    label(&format!("l{i}"))
                )
            })
            .collect();
        format!(
            r#"<Step enable="True" id="87" name="Show Custom Dialog"><Title><Calculation><![CDATA["T"]]></Calculation></Title><Message><Calculation><![CDATA["M"]]></Calculation></Message><Buttons><Button CommitState="True"><Calculation><![CDATA["OK"]]></Calculation></Button><Button CommitState="False"><Calculation><![CDATA["Annuler"]]></Calculation></Button><Button CommitState="False"></Button></Buttons><InputFields>{fields}</InputFields></Step>"#
        )
    };
    let fc = ok(read_fields(&fx.file, fx.table));
    let id = |n: &str| fc.named(n).map(|f| f.id).unwrap_or_default();
    let occ = |s: &fmstore::scripts::Step| match s.reference {
        Some(ObjRef::Field(f)) => f.occurrence,
        _ => 0,
    };
    // D05: three fields, the second with the password character.
    let (st, e) = step_round_trip(
        &fx,
        &step([
            (field("t"), false),
            (field("n0"), true),
            (field("n1"), false),
        ]),
    );
    let d = custom_dialog_of(&st);
    let o = occ(&st);
    let targets: Vec<_> = d
        .inputs
        .iter()
        .map(|i| i.as_ref().map(|i| (i.target.clone(), i.password)))
        .collect();
    let fr = |n| {
        InputTarget::Field(FieldRef {
            occurrence: o,
            field: id(n),
        })
    };
    assert_eq!(
        targets,
        [
            Some((fr("t"), false)),
            Some((fr("n0"), true)),
            Some((fr("n1"), false))
        ]
    );
    assert_eq!(st.flags, 0x4005);
    assert!(st.parts[&1].k10.is_some() && st.parts[&2].k10.is_some());
    let k03: Vec<_> = (0..6)
        .map(|p| st.parts.get(&p).and_then(|x| x.k03.clone()))
        .collect();
    let k = |b: u8| Some(vec![b]);
    assert_eq!(k03, [k(0), k(1), k(0), k(1), k(0), k(0)]);
    let mut buttons = vec![];
    find_all(&e, "Button", &mut buttons);
    let commits: Vec<_> = buttons
        .iter()
        .map(|b| b.attr("CommitState").unwrap_or_default().to_string())
        .collect();
    assert_eq!(commits, ["True", "False", "False"]);
    let mut inputs = vec![];
    find_all(&e, "InputField", &mut inputs);
    let got: Vec<_> = inputs
        .iter()
        .map(|i| {
            (
                i.attr("UsePasswordCharacter")
                    .unwrap_or_default()
                    .to_string(),
                find(i, "Field")
                    .and_then(|f| f.attr("name"))
                    .unwrap_or_default()
                    .to_string(),
            )
        })
        .collect();
    let want = [("False", "t"), ("True", "n0"), ("False", "n1")]
        .map(|(a, b)| (a.to_string(), b.to_string()));
    assert_eq!(got, want);
    assert!(find(&e, "Title").is_some() && find(&e, "Message").is_some());
    // D06: `$v1` (password), `n0`, `$$g3`.
    let (st, e) = step_round_trip(
        &fx,
        &step([
            ("<Field>$v1</Field>".into(), true),
            (field("n0"), false),
            ("<Field>$$g3</Field>".into(), false),
        ]),
    );
    assert_eq!(st.reference, Some(ObjRef::Variable));
    assert_eq!(st.parts[&0x20].name.as_deref(), Some("$v1"));
    assert_eq!(st.parts[&0x22].name.as_deref(), Some("$$g3"));
    let k10 = st.parts[&2].k10.clone().unwrap_or_default();
    assert_eq!((&k10[..3], &k10[6..9]), (&[2, 1, 0][..], &[2, 1, 0x20][..]));
    let d = custom_dialog_of(&st);
    assert_eq!(
        d.inputs
            .iter()
            .map(|i| i.as_ref().map(|i| i.password))
            .collect::<Vec<_>>(),
        [Some(true), Some(false), Some(false)]
    );
    let mut inputs = vec![];
    find_all(&e, "InputField", &mut inputs);
    let texts: Vec<String> = inputs
        .iter()
        .map(|i| find(i, "Field").map(|f| f.text()).unwrap_or_default())
        .collect();
    assert_eq!(texts, ["$v1", "", "$$g3"]);
    // A new step: nothing but the step.
    let (st, e) = step_round_trip(
        &fx,
        r#"<Step enable="True" id="87" name="Show Custom Dialog"></Step>"#,
    );
    assert!(st.parts.is_empty() && st.reference.is_none());
    for tag in ["Title", "Buttons", "InputFields"] {
        assert!(find(&e, tag).is_none(), "{tag}");
    }
}

/// SCR-16 v1.4 §2.4.1 (W20, W21): Go to Related Record's window style
/// through the clipboard: a value is stored in part `0000` key `03`; the
/// « never set » form (`Styles="3606018"`, no `DimParentWindow`,
/// `Toolbars`, `MenuBar`) stores none and is copied back the same.
/// §2.5.1 (W22, W23): the options of Arrange All Windows and Scroll
/// Window in the param with flags `0002`; a new step 0 and `0000`.
#[test]
fn scr16_v14_xml() {
    let fx = fixture();
    let gtrr = |styles: &str| {
        format!(
            r#"<Step enable="True" id="74" name="Go to Related Record"><ShowInNewWindow state="True"/><Name><Calculation><![CDATA["w"]]></Calculation></Name>{styles}</Step>"#
        )
    };
    // W20: the dialog's defaults of the four styles.
    for v in fmstore::windows::DEFAULTS {
        let (st, e) = step_round_trip(
            &fx,
            &gtrr(&format!(r#"<NewWndStyles Style="Document" Styles="{v}"/>"#)),
        );
        assert_eq!(st.parts[&0].k03, Some(hex4(v)), "{v:08X}");
        assert_eq!(fmstore::scripts::related_of(&st).style, Some(v));
        assert!(fmstore::scripts::related_of(&st).new_window);
        assert_eq!(st.parts[&0].calc, Some(calc("\"w\"")));
        let n = find(&e, "NewWndStyles").unwrap();
        assert_eq!(n.attr("Styles"), Some(v.to_string().as_str()));
        assert!(n.attr("DimParentWindow").is_some());
        assert_eq!(
            find(&e, "ShowInNewWindow").and_then(|x| x.attr("state")),
            Some("True")
        );
        let name = find(&e, "Name").and_then(|x| find(x, "Calculation"));
        assert_eq!(name.map(|c| c.text()), Some("\"w\"".into()));
    }
    // W21: never set.
    let never = r#"<NewWndStyles Style="Document" Close="Oui" Minimize="Oui" Maximize="Oui" Resize="Oui" Styles="3606018"/>"#;
    let (st, e) = step_round_trip(&fx, &gtrr(never));
    assert_eq!(st.parts[&0].k03, None);
    assert_eq!(fmstore::scripts::related_of(&st).style, None);
    let n = find(&e, "NewWndStyles").unwrap();
    assert_eq!(n.attr("Styles"), Some("3606018"));
    assert_eq!(n.attr("Style"), Some("Document"));
    for a in ["DimParentWindow", "Toolbars", "MenuBar"] {
        assert!(n.attr(a).is_none(), "{a}");
    }
    // W22, W23.
    for (id, tag, names) in [
        (
            120,
            "WindowArrangement",
            &fmstore::runtime::windowsteps::ARRANGEMENTS[..],
        ),
        (
            81,
            "ScrollOperation",
            &fmstore::runtime::windowsteps::SCROLL_OPS[..],
        ),
    ] {
        let (st, _) = step_round_trip(
            &fx,
            &format!(r#"<Step enable="True" id="{id}" name="x"></Step>"#),
        );
        assert_eq!((st.param, st.flags), (0, 0), "{tag} new");
        for (i, v) in names.iter().enumerate() {
            let (st, _) = step_round_trip(
                &fx,
                &format!(r#"<Step enable="True" id="{id}" name="x"><{tag} value="{v}"/></Step>"#),
            );
            let rec = ok(fmstore::scripts::encode_step(&st));
            assert_eq!(rec[22..24], (i as u16 + 1).to_be_bytes(), "{tag} {v}");
            assert_eq!(rec[24..28], [0, 0, 0, 2], "{tag} {v}");
        }
    }
}

/// PRN-02 v1.4 §2.1a, F24: Save Records as PDF's `<PDFOptions source
/// appearance>` pasted, stored as one value in bytes 22–23 (1–6), and
/// copied back; refused values come back as the defaults (1 or 3).
#[test]
fn prn02_f24_pdf_source_xml() {
    let fx = fixture();
    let cases = [
        (
            "RecordsBeingBrowsed",
            None,
            1,
            ("RecordsBeingBrowsed", None),
        ),
        ("CurrentRecord", None, 2, ("CurrentRecord", None)),
        (
            "BlankRecord",
            Some("AsFormatted"),
            3,
            ("BlankRecord", Some("AsFormatted")),
        ),
        (
            "BlankRecord",
            Some("WithBoxes"),
            4,
            ("BlankRecord", Some("WithBoxes")),
        ),
        (
            "BlankRecord",
            Some("WithUnderlines"),
            5,
            ("BlankRecord", Some("WithUnderlines")),
        ),
        (
            "BlankRecord",
            Some("WithPlaceholderText"),
            6,
            ("BlankRecord", Some("WithPlaceholderText")),
        ),
        ("ActiveRecord", None, 1, ("RecordsBeingBrowsed", None)),
        (
            "BlankRecord",
            Some("Boxes"),
            3,
            ("BlankRecord", Some("AsFormatted")),
        ),
    ];
    for (source, look, param, (src, app)) in cases {
        let mut f = fx.file.clone();
        let a = look.map_or(String::new(), |l| format!(" appearance=\"{l}\""));
        let xml = format!(
            r#"<fmxmlsnippet type="FMObjectList"><Step enable="True" id="144" name="Sauvegarder en PDF"><NoInteract state="False"/><PDFOptions source="{source}"{a}><PDFSaveType>File</PDFSaveType></PDFOptions></Step></fmxmlsnippet>"#
        );
        let target = Target::Script {
            id: fx.s1,
            after: None,
        };
        ok(paste(
            &mut f,
            &xml,
            target,
            Some(&compiler),
            WHO,
            Layout::default(),
        ));
        let st = &ok(read_scripts(&f))[&fx.s1].steps[2];
        assert_eq!(
            (st.code, st.param, st.param2),
            (144, param, 0x0200),
            "{xml}"
        );
        let (_, c) = copied(
            &f,
            Selection::Steps {
                script: fx.s1,
                positions: &[2],
            },
        );
        let e = ok(parse(&c));
        let o = e.all("PDFOptions").next().unwrap_or_else(|| panic!("{c}"));
        assert_eq!(
            (o.attr("source"), o.attr("appearance")),
            (Some(src), app),
            "{c}"
        );
    }
}

/// PRN-02 §2.1a: a step pasted without `<PDFOptions>` has the records
/// being browsed as source (1), as every stored one has a source.
#[test]
fn a_pdf_step_without_options_has_a_source() {
    let fx = fixture();
    let mut f = fx.file.clone();
    let xml = r#"<fmxmlsnippet type="FMObjectList"><Step enable="True" id="144" name="Save Records as PDF"/></fmxmlsnippet>"#;
    let (id, after) = (fx.s1, None);
    let target = Target::Script { id, after };
    ok(paste(
        &mut f,
        xml,
        target,
        Some(&compiler),
        WHO,
        Layout::default(),
    ));
    let st = &ok(read_scripts(&f))[&fx.s1].steps[2];
    assert_eq!((st.code, st.param), (144, 1));
}

/// One step's XML for the vectors below.
fn step144(body: &str) -> String {
    format!(
        r#"<Step enable="True" id="144" name="Sauvegarder en PDF"><NoInteract state="True"/><Restore state="True"/><UniversalPathList>file:p.pdf</UniversalPathList><PDFOptions source="RecordsBeingBrowsed"><PDFSaveType>File</PDFSaveType><Document>{body}</Document></PDFOptions></Step>"#
    )
}

/// The text of `<tag><Calculation>` under `e`.
fn formula(e: &Element, tag: &str) -> Option<String> {
    find(e, tag)
        .and_then(|x| find(x, "Calculation"))
        .map(Element::text)
}

/// PRN-02 v1.5 §2.1b, F25, F26: Save Records as PDF's page numbering.
/// The path in part `0000` key `82`, « Toutes les pages » in part `0001`
/// key `03`, *NumberFrom* / *From* / *To* in parts `0004`–`0006` (none
/// when absent); record bytes 22–27 `0001 0200 40A0`, `00A0` with no
/// formula; copied back as pasted.
#[test]
fn prn02_f25_f26_pdf_page_numbering() {
    let fx = fixture();
    // F25: NumberFrom 7, a formula, absent.
    for (body, number_from, flags) in [
        (
            r#"<Pages AllPages="True"><NumberFrom><Calculation><![CDATA[7]]></Calculation></NumberFrom></Pages>"#,
            Some("7"),
            0x40A0,
        ),
        (
            r#"<Pages AllPages="True"><NumberFrom><Calculation><![CDATA[Get ( FoundCount ) + 2]]></Calculation></NumberFrom></Pages>"#,
            Some("Get ( FoundCount ) + 2"),
            0x40A0,
        ),
        (r#"<Pages AllPages="True"/>"#, None, 0x00A0),
    ] {
        let (st, e) = step_round_trip(&fx, &step144(body));
        let rec = ok(fmstore::scripts::encode_step(&st));
        let f = u16::to_be_bytes(flags);
        assert_eq!(rec[22..28], [0, 1, 2, 0, f[0], f[1]], "{body}");
        assert_eq!(st.parts[&1].k03, Some(vec![1]));
        assert_eq!(
            st.parts.get(&4).and_then(|p| p.calc.clone()),
            number_from.map(calc)
        );
        assert!(!st.parts.contains_key(&5) && !st.parts.contains_key(&6));
        let paths = st.parts[&0].paths.as_ref().map(|l| l[0].display());
        assert_eq!(paths.as_deref(), Some("file:p.pdf"));
        assert_eq!(formula(&e, "NumberFrom").as_deref(), number_from, "{body}");
        let pages = find(&e, "Pages").expect("Pages");
        assert_eq!(pages.attr("AllPages"), Some("True"));
        assert!(find(&e, "PageRange").is_none());
        assert_eq!(
            find(&e, "Restore").and_then(|r| r.attr("state")),
            Some("True")
        );
        assert_eq!(
            find(&e, "UniversalPathList").map(Element::text).as_deref(),
            Some("file:p.pdf")
        );
        let mut calcs = vec![];
        find_all(&e, "Calculation", &mut calcs);
        assert_eq!(calcs.len(), usize::from(number_from.is_some()));
    }
    // F26: AllPages False, NumberFrom 9, pages 2–3; then 4–6 without
    // NumberFrom.
    for (nf, from, to) in [(Some("9"), "2", "3"), (None, "4", "6")] {
        let n = nf.map_or(String::new(), |v| {
            format!("<NumberFrom><Calculation><![CDATA[{v}]]></Calculation></NumberFrom>")
        });
        let body = format!(
            r#"<Pages AllPages="False">{n}<PageRange><From><Calculation><![CDATA[{from}]]></Calculation></From><To><Calculation><![CDATA[{to}]]></Calculation></To></PageRange></Pages>"#
        );
        let (st, e) = step_round_trip(&fx, &step144(&body));
        let rec = ok(fmstore::scripts::encode_step(&st));
        assert_eq!(rec[22..28], [0, 1, 2, 0, 0x40, 0xA0]);
        assert_eq!(st.parts[&1].k03, Some(vec![0]));
        let c = |n: u16| st.parts.get(&n).and_then(|p| p.calc.clone());
        assert_eq!(
            (c(4), c(5), c(6)),
            (nf.map(calc), Some(calc(from)), Some(calc(to)))
        );
        assert_eq!(
            find(&e, "Pages").and_then(|p| p.attr("AllPages")),
            Some("False")
        );
        assert_eq!(formula(&e, "NumberFrom").as_deref(), nf);
        assert_eq!(formula(&e, "From").as_deref(), Some(from));
        assert_eq!(formula(&e, "To").as_deref(), Some(to));
    }
    // Restore off: bytes 24–25 `00 00`.
    let off = step144(r#"<Pages AllPages="True"/>"#)
        .replace(r#"<Restore state="True"/>"#, r#"<Restore state="False"/>"#);
    let (st, e) = step_round_trip(&fx, &off);
    assert_eq!(st.param2, 0);
    assert_eq!(
        find(&e, "Restore").and_then(|r| r.attr("state")),
        Some("False")
    );
}

fn print_step(settings: &str) -> String {
    format!(
        r#"<Step enable="True" id="43" name="Imprimer"><NoInteract state="True"/><DisableStepCollapsed state="False"/><Restore state="True"/>{settings}</Step>"#
    )
}

/// PRN-02 v1.5 §2.1b, F27–F29: Print's options. None: parameter `0000
/// 0200`, flags `0080`, no part, copied back without `<PrintSettings>`.
/// Set: parameter `0001 0200`, flags `8080`, value `88` with the `Comm`
/// block. No printer data is used: only an obvious placeholder block.
#[test]
fn prn02_f27_f29_print_settings() {
    use fmstore::scripts::{PRINT_JOB, print_blocks};
    let fx = fixture();
    // F27.
    let (st, e) = step_round_trip(&fx, &print_step(""));
    let rec = ok(fmstore::scripts::encode_step(&st));
    assert_eq!(rec[22..28], [0, 0, 2, 0, 0, 0x80]);
    assert!(st.parts.is_empty() && st.raw.is_empty());
    assert!(find(&e, "PrintSettings").is_none());
    assert_eq!(
        find(&e, "Restore").and_then(|r| r.attr("state")),
        Some("True")
    );
    // F28, F29.
    for (attrs, comm) in [
        (
            r#"PageNumberingOffset="6" PrintToFile="False" AllPages="True" collated="False" NumCopies="1" PrintType="BrowsedRecords""#,
            [0, 6, 0, 1, 0x7F, 0xFF, 0, 1, 1, 0, 0],
        ),
        (
            r#"PageNumberingOffset="8" PrintToFile="False" AllPages="False" collated="False" NumCopies="1" PrintType="BrowsedRecords" FromPage="2" ToPage="3""#,
            [0, 8, 0, 2, 0, 3, 0, 1, 0, 0, 0],
        ),
    ] {
        let (st, e) = step_round_trip(&fx, &print_step(&format!("<PrintSettings {attrs}/>")));
        let rec = ok(fmstore::scripts::encode_step(&st));
        assert_eq!(rec[22..28], [0, 1, 2, 0, 0x80, 0x80]);
        let blocks = print_blocks(&st.raw[&PRINT_JOB]).expect("blocks");
        assert_eq!(blocks, vec![(*b"Comm", comm.to_vec())]);
        let p = find(&e, "PrintSettings").expect("PrintSettings");
        let pasted = parse(&format!("<PrintSettings {attrs}/>")).unwrap();
        for a in [
            "PageNumberingOffset",
            "PrintToFile",
            "AllPages",
            "collated",
            "NumCopies",
            "PrintType",
            "FromPage",
            "ToPage",
        ] {
            assert_eq!(p.attr(a), pasted.attr(a), "{a}");
        }
        assert!(find(&e, "PlatformData").is_none());
    }
    // A placeholder block, over 1000 bytes (cut in pieces), kept as given.
    let fake = "FAKE-PLACEHOLDER".repeat(80);
    let hex: String = fake.bytes().map(|b| format!("{b:02X}")).collect();
    let xml = print_step(&format!(
        r#"<PrintSettings PageNumberingOffset="0" AllPages="True" NumCopies="2"><PlatformData PlatformType="TEST">{hex}</PlatformData></PrintSettings>"#
    ));
    let (st, e) = step_round_trip(&fx, &xml);
    let blocks = print_blocks(&st.raw[&PRINT_JOB]).expect("blocks");
    assert_eq!(blocks[1], (*b"TEST", fake.into_bytes()));
    let d = find(&e, "PlatformData").expect("PlatformData");
    assert_eq!((d.attr("PlatformType"), d.text()), (Some("TEST"), hex));
    assert_eq!(
        find(&e, "PrintSettings").and_then(|p| p.attr("NumCopies")),
        Some("2")
    );
}

/// SCR-24 v1.0 §2.2–2.8 and SCR-25 v1.0 §2.1–2.2: the option trees of
/// FileMaker's XML read into the stored flags, parameter and parts, and
/// written back.
#[test]
fn scr24_scr25_step_trees_xml() {
    let fx = fixture();
    let attr =
        |e: &Element, tag: &str, a: &str| find(e, tag).and_then(|x| x.attr(a)).map(str::to_string);
    let text = |e: &Element, tag: &str| find(e, tag).map(Element::text).unwrap_or_default();
    let paths = |s: &fmstore::scripts::Step| {
        s.parts[&0]
            .paths
            .as_ref()
            .map(|p| p.iter().map(|x| x.display()).collect::<Vec<_>>())
    };
    // §2.2: Execute URL and Validate Scripts, all options off: 0000.
    for step in [
        r#"<Step enable="True" id="224" name="Execute URL"><DontEncodeURL state="False"></DontEncodeURL><VerifySSLCertificates state="False"></VerifySSLCertificates><CallbackScript></CallbackScript></Step>"#,
        r#"<Step enable="True" id="239" name="Validate Scripts"><Option state="False"></Option><ValidateScript><Scripts></Scripts></ValidateScript></Step>"#,
    ] {
        let (s, _) = step_round_trip(&fx, step);
        assert_eq!((s.flags, s.param, s.param2), (0, 0, 0), "{step}");
    }
    // §2.4: Insert Picture, embedded / reference (External → Reference).
    for (ty, flags, back) in [
        ("Embedded", 0x0020, "Embedded"),
        ("Reference", 0x0820, "Reference"),
        ("External", 0x0820, "Reference"),
    ] {
        let (s, c) = step_round_trip(
            &fx,
            &format!(
                r#"<Step enable="True" id="56" name="Insérer image"><UniversalPathList type="{ty}">image:p1.png</UniversalPathList></Step>"#
            ),
        );
        assert_eq!(s.flags, flags, "{ty}");
        assert_eq!(paths(&s), Some(vec!["image:p1.png".to_string()]));
        assert_eq!(attr(&c, "UniversalPathList", "type").as_deref(), Some(back));
        assert_eq!(text(&c, "UniversalPathList"), "image:p1.png");
    }
    // §2.5: Export Field Contents: field 0001, path 0020, folders 0200;
    // auto-open 0x20 and e-mail 0x40 in param byte 3.
    let (s, c) = step_round_trip(
        &fx,
        r#"<Step enable="True" id="132" name="Exporter contenu de rubrique"><CreateDirectories state="True"></CreateDirectories><AutoOpen state="True"></AutoOpen><CreateEmail state="True"></CreateEmail><UniversalPathList>file:e1.txt</UniversalPathList><Field table="fnd" id="6" name="t"></Field></Step>"#,
    );
    assert_eq!((s.flags, s.param2), (0x0221, 0x6000));
    assert_eq!(
        attr(&c, "CreateDirectories", "state").as_deref(),
        Some("True")
    );
    assert_eq!(attr(&c, "AutoOpen", "state").as_deref(), Some("True"));
    assert_eq!(text(&c, "UniversalPathList"), "file:e1.txt");
    let (s, _) = step_round_trip(
        &fx,
        r#"<Step enable="True" id="132" name="Exporter contenu de rubrique"><CreateDirectories state="False"></CreateDirectories><AutoOpen state="False"></AutoOpen><CreateEmail state="False"></CreateEmail><UniversalPathList>file:e1.txt</UniversalPathList></Step>"#,
    );
    assert_eq!((s.flags, s.param2), (0x0020, 0));
    // §2.6: Save Records as JSONL: fine-tune 1000, calculation 4000,
    // path 0020; the system prompt.
    let (s, c) = step_round_trip(
        &fx,
        r#"<Step enable="True" id="225" name="Sauvegarder les enregistrements au format JSONL"><Option state="False"></Option><CreateDirectories state="False"></CreateDirectories><FineTuneFormat state="True"></FineTuneFormat><DisableStepCollapsed state="False"></DisableStepCollapsed><AutoOpen state="False"></AutoOpen><CreateEmail state="False"></CreateEmail><UniversalPathList>file:j3.jsonl</UniversalPathList><SaveAsJSONL><SystemPrompt><Calculation><![CDATA["sys"]]></Calculation></SystemPrompt></SaveAsJSONL></Step>"#,
    );
    assert_eq!(s.flags, 0x5020);
    assert_eq!(
        calc_text(&s.parts[&2].calc.as_ref().unwrap().source),
        "\"sys\""
    );
    assert_eq!(attr(&c, "FineTuneFormat", "state").as_deref(), Some("True"));
    let sp = find(&c, "SystemPrompt").expect("SystemPrompt");
    assert_eq!(text(sp, "Calculation"), "\"sys\"");
    // APP-13 v1.4 §2.6.2: Save a Copy as XML's file and JSON options.
    let (s, c) = step_round_trip(
        &fx,
        r#"<Step enable="True" id="3" name="Enregistrer en XML"><SpecifyJSONOptions state="True"></SpecifyJSONOptions><UniversalPathList>file:x.xml</UniversalPathList><JSONOptions><Calculation><![CDATA["{}"]]></Calculation></JSONOptions></Step>"#,
    );
    assert_eq!(s.flags, 0xC020);
    assert_eq!(
        calc_text(&s.parts[&1].calc.as_ref().unwrap().source),
        "\"{}\""
    );
    assert_eq!(text(&c, "UniversalPathList"), "file:x.xml");
    let j = find(&c, "JSONOptions").expect("JSONOptions");
    assert_eq!(text(j, "Calculation"), "\"{}\"");
    // §2.7: Save Records as Snapshot Link: CurrentRecord 02 in param
    // byte 2, e-mail 0x40 in byte 3, folders 0200, path 0020.
    let (s, c) = step_round_trip(
        &fx,
        r#"<Step enable="True" id="152" name="Enregistrer en lien snapshot"><CreateDirectories state="True"></CreateDirectories><CreateEmail state="True"></CreateEmail><SaveType value="CurrentRecord"></SaveType><UniversalPathList>file:s2.fmpsl</UniversalPathList></Step>"#,
    );
    assert_eq!((s.flags, s.param, s.param2), (0x0220, 2, 0x4000));
    assert_eq!(
        attr(&c, "SaveType", "value").as_deref(),
        Some("CurrentRecord")
    );
    assert_eq!(text(&c, "UniversalPathList"), "file:s2.fmpsl");
    // §2.8: Recover File without dialog: 0080 + 0020.
    let (s, c) = step_round_trip(
        &fx,
        r#"<Step enable="True" id="95" name="Récupérer fichier"><NoInteract state="True"></NoInteract><UniversalPathList>file:rv.fmp12</UniversalPathList></Step>"#,
    );
    assert_eq!(s.flags, 0x00A0);
    assert_eq!(attr(&c, "NoInteract", "state").as_deref(), Some("True"));
    // SCR-13 v1.6, SCR-14 v1.1: « Avec boîte de dialogue », as copied by
    // FileMaker.
    for (id, name, field) in [
        (40, "Mettre à jour contenu rubrique", true),
        (91, "Remplacer contenu rubrique", true),
        (51, "Rétablir enreg./requête", false),
    ] {
        for (state, flags) in [("False", 0), ("True", 0x80)] {
            let f = r#"<Field table="fnd" id="1" name="t"></Field>"#;
            let f = if field { f } else { "" };
            let xml = format!(
                r#"<Step enable="True" id="{id}" name="{name}"><NoInteract state="{state}"></NoInteract>{f}</Step>"#
            );
            let (s, c) = step_round_trip(&fx, &xml);
            assert_eq!((s.code, s.flags), (id, flags), "{name}");
            assert_eq!(s.reference.is_some(), field);
            assert_eq!(attr(&c, "NoInteract", "state").as_deref(), Some(state));
        }
    }
    // SCR-25 §2.2 (W01, W02): one `P` per parameter; other children dropped.
    let js = |params: &str| {
        format!(
            r#"<Step enable="True" id="175" name="Exécuter JavaScript dans Web Viewer"><DisableStepCollapsed state="False"></DisableStepCollapsed><ObjectName><Calculation><![CDATA["wv"]]></Calculation></ObjectName><FunctionName><Calculation><![CDATA["f"]]></Calculation></FunctionName>{params}</Step>"#
        )
    };
    let (s, c) = step_round_trip(
        &fx,
        &js(
            r#"<Parameters Count="2"><P><Calculation><![CDATA[1]]></Calculation></P><P><Calculation><![CDATA["b"]]></Calculation></P></Parameters>"#,
        ),
    );
    assert_eq!(s.parts[&0].k03, Some(hex4(2)));
    assert_eq!(
        calc_text(&s.parts[&0].calc.as_ref().unwrap().source),
        "\"wv\""
    );
    assert_eq!(
        calc_text(&s.parts[&1].calc.as_ref().unwrap().source),
        "\"f\""
    );
    assert_eq!(
        calc_text(&s.parts[&11].calc.as_ref().unwrap().source),
        "\"b\""
    );
    assert_eq!(attr(&c, "Parameters", "Count").as_deref(), Some("2"));
    let mut ps = Vec::new();
    find_all(&c, "P", &mut ps);
    assert_eq!(ps.len(), 2);
    let (s, c) = step_round_trip(
        &fx,
        &js(
            r#"<Parameters Count="2"><Parameter><Calculation><![CDATA[1]]></Calculation></Parameter><Calculation><![CDATA[2]]></Calculation></Parameters>"#,
        ),
    );
    assert_eq!(s.parts[&0].k03, Some(hex4(0)));
    assert_eq!(attr(&c, "Parameters", "Count").as_deref(), Some("0"));
    // SCR-25 §2.1: Execute FileMaker Data API into a variable.
    let (s, c) = step_round_trip(
        &fx,
        r#"<Step enable="True" id="203" name="Exécuter FileMaker Data API"><SelectAll state="True"></SelectAll><DisableStepCollapsed state="False"></DisableStepCollapsed><Calculation><![CDATA[$request]]></Calculation><Text></Text><Field>$r</Field></Step>"#,
    );
    assert_eq!(s.flags & 0x1000, 0x1000);
    assert_eq!(s.parts[&32].name.as_deref(), Some("$r"));
    assert_eq!(
        calc_text(&s.parts[&0].calc.as_ref().unwrap().source),
        "$request"
    );
    assert_eq!(attr(&c, "SelectAll", "state").as_deref(), Some("True"));
}

/// IO-02 v1.5 §2.5.2: Save Records as Excel, FileMaker's XML pasted,
/// stored and copied back in its element order; `UseFieldNames` is
/// inverted (`False` = the names row = `00`). A step an older BaseCraft
/// copied (`<Options>`, `<Calculation part=>`) keeps its meaning.
#[test]
fn io02v15_save_as_excel_xml() {
    use fmstore::textio::{ExcelOptions, save_excel_of};
    let fx = fixture();
    let st = |tag: &str, on: &str| format!(r#"<{tag} state="{on}"></{tag}>"#);
    let text =
        |tag: &str, v: &str| format!("<{tag}><Calculation><![CDATA[{v}]]></Calculation></{tag}>");
    let step = |restore, options: &str, save: &str, names| {
        [
            st("NoInteract", "True"),
            st("CreateDirectories", "True"),
            st("DisableStepCollapsed", "False"),
            st("Restore", restore),
            st("AutoOpen", "False"),
            st("CreateEmail", "False"),
            options.into(),
            format!(r#"<SaveType value="{save}"></SaveType>"#),
            st("UseFieldNames", names),
        ]
        .concat()
    };
    let paste_copy = |inner: &str| {
        let head = r#"<Step enable="True" id="143" name="Sauvegarder en Excel">"#;
        let xml =
            format!("<fmxmlsnippet type=\"FMObjectList\">{head}{inner}</Step></fmxmlsnippet>");
        let mut f = fx.file.clone();
        let target = Target::Script {
            id: fx.s1,
            after: None,
        };
        let l = Layout::default();
        ok(paste(&mut f, &xml, target, Some(&compiler), WHO, l));
        let s = ok(read_scripts(&f))[&fx.s1].steps[2].clone();
        let positions = &[2];
        let (_, c) = copied(
            &f,
            Selection::Steps {
                script: fx.s1,
                positions,
            },
        );
        // After BaseCraft's own `<Options>`.
        let c = c.split_once("</Options>").map(|c| c.1.to_string());
        (s, c.unwrap_or_default())
    };
    let options = [
        r#"<Profile FieldDelimiter="&#09;" IsPredefined="-1" FieldNameRow="-1" DataType="XLXE"></Profile><UniversalPathList>file:xl.xlsx</UniversalPathList>"#.to_string(),
        text("WorkSheet", "\"FeuilW\""),
        text("Title", "\"TitreT\""),
        text("Subject", "\"ObjetS\""),
        text("Author", "\"AuteurA\""),
    ]
    .concat();
    let x23 = |names_row| ExcelOptions {
        names_row,
        sheet: Some(calc("\"FeuilW\"")),
        title: Some(calc("\"TitreT\"")),
        subject: Some(calc("\"ObjetS\"")),
        author: Some(calc("\"AuteurA\"")),
    };
    for (names, byte) in [("False", 0), ("True", 1)] {
        for (save, current) in [("BrowsedRecords", 1), ("CurrentRecord", 2)] {
            let xml = step("True", &options, save, names);
            let (s, back) = paste_copy(&xml);
            assert_eq!(save_excel_of(&s), (current == 2, x23(byte == 0)));
            assert_eq!(s.parts[&0].k03, Some(vec![byte]), "X22, X24");
            assert_eq!(s.parts[&1].k03, Some(vec![0, current]));
            assert_eq!((s.flags, s.param2), (0x42A0, 0x0200));
            assert!(back.starts_with(&format!("{xml}</Step>")), "{back}");
        }
    }
    // A new step: only the switches; an empty text writes no element.
    let new = step("False", "", "BrowsedRecords", "False");
    let (s, back) = paste_copy(&new);
    assert_eq!(save_excel_of(&s), (false, ExcelOptions::default()));
    assert!(back.starts_with(&format!("{new}</Step>")), "{back}");
    // An older BaseCraft's copy.
    let old = |n: u8, v: &str| format!("<Calculation part=\"{n}\"><![CDATA[{v}]]></Calculation>");
    let four = [
        old(0, "\"FeuilW\""),
        old(2, "\"TitreT\""),
        old(3, "\"ObjetS\""),
        old(4, "\"AuteurA\""),
    ];
    let head = r#"<Options param="0" param2="512" repetition="0">16544</Options>"#;
    let (s, _) = paste_copy(&(head.to_string() + &four.concat()));
    assert_eq!(save_excel_of(&s), (false, x23(true)));
    assert_eq!((s.flags, s.param2), (16544, 512));
}

/// CLP-D1 V10, V31, V32: FileMaker's Go to Layout, which has no
/// `<Options>`, goes to the layout of that name.
#[test]
fn go_to_layout_pasted_from_filemaker() {
    let mut fx = fixture();
    let step = |id: u32| {
        format!(
            r#"<Step enable="True" id="6" name="Go to Layout"><LayoutDestination value="SelectedLayout"/><Layout id="{id}" name="L"/></Step>"#
        )
    };
    let (mut st, _) = step_round_trip(&fx, &step(9999));
    st.number = 0;
    assert_eq!(st, fmstore::scripts::go_to_layout(fx.layout));
    let fnd = ok(read_catalog(&fx.file, &OCCURRENCES)).entries;
    let occ = *fnd.keys().next().unwrap();
    let second = ok(create_layout(
        &mut fx.file,
        "L",
        occ,
        NewKind::Form,
        true,
        None,
        WHO,
        Layout::default(),
    ));
    for (given, want) in [(second, second), (9999, fx.layout.min(second))] {
        let (st, _) = step_round_trip(&fx, &step(given));
        assert_eq!(st.reference, Some(fmstore::scripts::ObjRef::Object(want)));
    }
}

/// SCR-D2 R14, CAL-33 M04: the repetition of a step is the `repetition` of
/// its field, 1 without it, both ways.
#[test]
fn the_repetition_of_a_steps_field() {
    let fx = fixture();
    for (attr, want) in [
        ("", 1),
        (r#" repetition="2""#, 2),
        (r#" repetition="0""#, 0),
    ] {
        let step = format!(
            r#"<Step enable="True" id="76" name="Set Field"><Calculation><![CDATA["x"]]></Calculation><Field table="fnd" id="0" name="t"{attr}/></Step>"#
        );
        let (st, back) = step_round_trip(&fx, &step);
        assert_eq!(st.repetition, want);
        let f = find(&back, "Field").unwrap();
        let written = (want != 1).then(|| want.to_string());
        assert_eq!(f.attr("repetition"), written.as_deref());
    }
}
