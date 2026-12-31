//! SCH-08 v1.1 §2.3, §2.4 and §3 (custom menus, menu sets, the file
//! default set): the test menu `MM` and set `MS1` rebuilt on a synthetic
//! file, then read back. Run with
//! `--nocapture` for the summary.
#![allow(clippy::panic)]

mod common;

use common::Tally;
use fmstore::header::Header;
use fmstore::layouts::{NewKind, create_layout, read_layouts, set_layout_menu_set};
use fmstore::menus::{
    COPY, FIRST_MENU, NewItem, NewMenu, OPTIONS_OBSERVED, add_menu_item, calc_one, command_info,
    constant_value, create_menu, create_menu_set, custom_menu_set_name, layout_set, menu_bar,
    name_key, opt, read_default_set, read_menu_sets, read_menus, remove_menu_item,
    write_default_set,
};
use fmstore::scripts::Calc;
use fmstore::tables::{Author, create_table};
use fmstore::tree::{ItemKey, build_items, scan_items};
use fmstore::update::Layout;

const WHO: Author<'static> = Author {
    user: "user1ab",
    account: "Admin",
};

fn ok<T, E: std::fmt::Debug>(r: Result<T, E>) -> T {
    match r {
        Ok(v) => v,
        Err(e) => panic!("unexpected error: {e:?}"),
    }
}

fn hex(b: &[u8]) -> String {
    b.iter().map(|x| format!("{x:02X}")).collect()
}

fn value(f: &[u8], path: &[&[u8]]) -> Option<Vec<u8>> {
    let k = ItemKey::value(path.iter().map(|s| s.to_vec()).collect());
    ok(scan_items(f))
        .into_iter()
        .find(|(i, _)| *i == k)
        .map(|(_, v)| v)
}

/// A text-constant calculation (CAL-42a §2.3).
fn text(t: &str) -> Calc {
    let c = fmstore::containers::text_constant(t).unwrap_or_default();
    Calc {
        source: c.clone(),
        exec: c,
    }
}

#[test]
fn sch08_vectors() {
    let mut t = Tally::default();
    let lay = Layout::default();
    let mut f = ok(build_items(Header::new(0x1000), &[], lay));
    let tbl = ok(create_table(&mut f, "P", WHO, lay));
    let p = ok(create_layout(
        &mut f,
        "P",
        tbl.occurrence,
        NewKind::Form,
        true,
        None,
        WHO,
        lay,
    ));

    // Name index keys (§2.3).
    for (s, want) in [
        ("MM", "0301135F135F0302000000"),
        ("a", "0301120F0302000000"),
        ("c", "0301123D0302000000"),
        ("eéê", "0301126B126B126B0302000000"),
        ("f", "030112A30302000000"),
        ("lmn", "03011330135F136D0302000000"),
        ("rst", "030113DA141014330302000000"),
        (" /'", "0301020A035C02EE0302000000"),
        ("MS1", "0301135F1410"),
    ] {
        let k = hex(&name_key(s));
        t.check(&format!("key {s:?}"), k.starts_with(want), || k.clone());
    }

    // M04: the first custom menu is 25, node 41/05/19.
    let mm = ok(create_menu(
        &mut f,
        &NewMenu {
            name: "MM",
            comment: "c1",
            title: Some(text("Mon menu")),
            options: OPTIONS_OBSERVED,
        },
        WHO,
        lay,
    ));
    t.check("M04 id", mm == FIRST_MENU && mm == 25, || mm.to_string());
    let e: &[u8] = &[0x19];
    let v = |k: &[u8]| value(&f, &[&[0x41], &[0x05], e, k]).map(|v| hex(&v));
    t.check("M04 10", v(&[0x10]).as_deref() == Some("1717"), || {
        format!("{:?}", v(&[0x10]))
    });
    t.check("03 c1", v(&[0x03]).as_deref() == Some("396B"), || {
        format!("{:?}", v(&[0x03]))
    });
    t.check(
        "02 options",
        v(&[0x02]).as_deref() == Some("000000000000001F"),
        || format!("{:?}", v(&[0x02])),
    );
    let idx = value(&f, &[&[0x41], &[0x01], &[0x01], &name_key("MM")]);
    t.check(
        "41/01/01 MM",
        idx.as_deref() == Some(&[1, 0x19][..]),
        || format!("{idx:?}"),
    );

    // The three items.
    ok(add_menu_item(
        &mut f,
        mm,
        &NewItem::Command {
            command: 0,
            name: Some(text("It1")),
        },
        None,
        WHO,
        lay,
    ));
    ok(add_menu_item(
        &mut f,
        mm,
        &NewItem::Separator,
        None,
        WHO,
        lay,
    ));
    ok(add_menu_item(
        &mut f,
        mm,
        &NewItem::Command {
            command: COPY,
            name: None,
        },
        None,
        WHO,
        lay,
    ));
    let table = value(&f, &[&[0x41], &[0x05], e, &[0x07]]).unwrap_or_default();
    let item = |n: usize| table.get(2 + n * 37..2 + (n + 1) * 37).unwrap_or_default();
    let want = |sep: u8, b3: u8, cmd: u32, n: u8| {
        let mut b = [0u8; 37];
        b[0] = sep;
        b[3] = b3;
        b[4..8].copy_from_slice(&cmd.to_be_bytes());
        b[13] = 1;
        b[19..25].copy_from_slice(&[0x40, 2, 1, n, 2, 1]);
        b
    };
    let w = [
        want(0, 0x41, 0, 1),
        want(0x80, 0x40, 0, 2),
        want(0, 0x40, COPY, 3),
    ];
    t.check("07 count", table.get(..2) == Some(&[0, 3][..]), || {
        hex(&table)
    });
    for (n, w) in w.iter().enumerate() {
        t.check(&format!("07 item {}", n + 1), item(n) == w, || hex(item(n)));
    }
    t.check(
        "M07 Copier 0000E122",
        hex(&item(2)[4..8]) == "0000E122",
        || hex(item(2)),
    );
    let sub = value(&f, &[&[0x41], &[0x05], e, &[0x05], &[0x00]]);
    t.check("05/00 = 0103", sub.as_deref() == Some(&[1, 3][..]), || {
        format!("{sub:?}")
    });
    let name1 = value(
        &f,
        &[&[0x41], &[0x05], e, &[0x05], &[0x01], &[0x10], &[0x05]],
    );
    t.check("05/01/10 It1", name1 == Some(text("It1").source), || {
        format!("{name1:?}")
    });
    let inst = value(
        &f,
        &[&[0x41], &[0x05], e, &[0x05], &[0x03], &[0x25], &[0x06]],
    );
    t.check("05/03/25 = 1", inst == Some(calc_one().exec), || {
        format!("{inst:?}")
    });
    let no_name = value(
        &f,
        &[&[0x41], &[0x05], e, &[0x05], &[0x03], &[0x10], &[0x05]],
    );
    t.check("05/03/10 absent", no_name.is_none(), || {
        format!("{no_name:?}")
    });

    // M05: MS1 = MM + [Fenêtre].
    let ms1 = ok(create_menu_set(&mut f, "MS1", "k1", &[mm, 3], WHO, lay));
    t.check("set id 2", ms1 == 2, || ms1.to_string());
    let sv = |k: u8| value(&f, &[&[0x40], &[0x05], &[0x02], &[k]]).map(|v| hex(&v));
    t.check(
        "M05 07",
        sv(0x07).as_deref() == Some("0002020119020103"),
        || format!("{:?}", sv(0x07)),
    );
    t.check("set 10 MS1", sv(0x10).as_deref() == Some("17096B"), || {
        format!("{:?}", sv(0x10))
    });
    t.check("set 03 k1", sv(0x03).as_deref() == Some("316B"), || {
        format!("{:?}", sv(0x03))
    });

    // M06: layout field 3, 0 → 2.
    let before = ok(read_layouts(&f)).get(&p).map(|l| l.menu_set());
    ok(set_layout_menu_set(&mut f, p, ms1, WHO, lay));
    let after = ok(read_layouts(&f)).get(&p).map(|l| l.menu_set());
    t.check("M06", before == Some(0) && after == Some(2), || {
        format!("{before:?} → {after:?}")
    });
    let summary = value(&f, &[&[0x04], &[0x01], &[0x07], &[p as u8], &[0x02]]);
    let entry = value(&f, &[&[0x04], &[0x05], &[p as u8], &[0x02]]);
    t.check(
        "M06 summary = entry",
        summary.is_some() && summary == entry,
        || format!("{summary:?} / {entry:?}"),
    );

    // Round-trip read.
    let menus = ok(read_menus(&f));
    let sets = ok(read_menu_sets(&f));
    let m = &menus[&mm];
    t.check(
        "read menu",
        m.name == "MM"
            && m.comment == "c1"
            && m.title == Some(text("Mon menu"))
            && m.options.as_deref() == Some(&OPTIONS_OBSERVED[..])
            && m.items.len() == 3
            && m.items[1].separator()
            && m.items[0].overridden()
            && m.items[2].command() == COPY,
        || format!("{m:?}"),
    );
    t.check(
        "standard menus",
        menus.len() == 25 && menus[&3].name == "Fenêtre" && menus[&3].standard,
        || format!("{}", menus.len()),
    );
    let s = &sets[&ms1];
    t.check(
        "read set",
        s.name == "MS1" && s.comment == "k1" && s.menus == [25, 3] && sets[&1].standard,
        || format!("{s:?}"),
    );

    // M01 / M02: the bar.
    let bar = menu_bar(&menus, s, opt::BROWSE, true, &constant_value);
    let titles: Vec<&str> = bar.iter().map(|b| b.title.as_str()).collect();
    t.check("M01", titles == ["Mon menu", "Outils", "Fenêtre"], || {
        format!("{titles:?}")
    });
    let items: Vec<(String, bool, Option<&str>)> = bar[0]
        .items
        .iter()
        .map(|i| (i.name.clone(), i.separator, i.shortcut))
        .collect();
    let want2 = vec![
        ("It1".to_string(), false, None),
        (String::new(), true, None),
        ("Copier".to_string(), false, Some("Ctrl+C")),
        ("Quitter".to_string(), false, Some("Ctrl+Q")),
    ];
    t.check("M02", items == want2, || format!("{items:?}"));
    let no_tools = menu_bar(&menus, s, opt::BROWSE, false, &constant_value);
    t.check("no Outils without full access", no_tools.len() == 2, || {
        format!("{no_tools:?}")
    });

    // M03.
    let name = ok(custom_menu_set_name(&f, after.unwrap_or(0)));
    let std = ok(custom_menu_set_name(&f, 1));
    t.check("M03", name == "MS1" && std.is_empty(), || {
        format!("{name:?} {std:?}")
    });

    // M08.
    t.check(
        "M08",
        command_info(COPY).map(|c| c.0) == Some("Copi&er"),
        || format!("{:?}", command_info(COPY)),
    );

    // Remove the separator: the table and sub-node follow.
    ok(remove_menu_item(&mut f, mm, 1, WHO, lay));
    let m = &ok(read_menus(&f))[&mm];
    let gone = value(
        &f,
        &[&[0x41], &[0x05], e, &[0x05], &[0x02], &[0x25], &[0x05]],
    );
    t.check(
        "remove item",
        m.items.len() == 2
            && m.items[1].command() == COPY
            && m.items[1].sub_node() == Some(3)
            && gone.is_none(),
        || format!("{m:?}"),
    );
    let mm2 = ok(create_menu(
        &mut f,
        &NewMenu {
            name: "Second",
            comment: "",
            title: None,
            options: OPTIONS_OBSERVED,
        },
        WHO,
        lay,
    ));
    let s3 = ok(create_menu_set(&mut f, "S3", "", &[mm2], WHO, lay));
    t.check("next ids", mm2 == 26 && s3 == 3, || format!("{mm2} {s3}"));
    t.check(
        "duplicate menu name refused",
        create_menu(
            &mut f,
            &NewMenu {
                name: "mm",
                comment: "",
                title: None,
                options: OPTIONS_OBSERVED,
            },
            WHO,
            lay,
        )
        .is_err(),
        String::new,
    );

    // v1.1 §2.4: the file default set, key `40/01/18`.
    let before = ok(read_default_set(&f));
    let name0 = ok(custom_menu_set_name(&f, 0));
    let others: Vec<_> = ok(scan_items(&f));
    ok(write_default_set(&mut f, ms1, lay));
    let key = value(&f, &[&[0x40], &[0x01], &[0x18]]);
    let changed: Vec<_> = ok(scan_items(&f))
        .into_iter()
        .filter(|kv| !others.contains(kv))
        .map(|(k, _)| k)
        .collect();
    t.check(
        "§2.4 M10 default set 01 02, nothing else; M11 standard: empty name",
        before == 1
            && name0.is_empty()
            && key.as_deref().map(hex).as_deref() == Some("0102")
            && ok(read_default_set(&f)) == ms1
            && changed.len() == 1,
        || format!("{before} {key:?} {changed:?}"),
    );
    t.check(
        "§2.4 M11 set 0 uses the default set",
        ok(custom_menu_set_name(&f, 0)) == "MS1"
            && layout_set(0, ms1) == ms1
            && layout_set(3, ms1) == 3,
        String::new,
    );
    ok(write_default_set(&mut f, 1, lay));
    let key = value(&f, &[&[0x40], &[0x01], &[0x18]]);
    t.check(
        "§2.4 a new file's 01 01",
        key.as_deref().map(hex).as_deref() == Some("0101"),
        || format!("{key:?}"),
    );

    t.report("SCH-08 v1.1");
}

/// SCH-08 v1.4 §2.5–§2.7, CM10–CM14: menus started from a standard menu,
/// the bits of key `02`, the step *Installer jeu de menus*.
#[test]
fn sch08_v14_vectors() {
    use fmstore::menus::{
        FROM_STANDARD, InstallMenuSet, NewMenu, create_menu_from_standard, encode_options,
        update_menu,
    };
    let mut t = Tally::default();
    let lay = Layout::default();
    let mut f = ok(build_items(Header::new(0x1000), &[], lay));
    ok(create_table(&mut f, "P", WHO, lay));
    let v = |f: &[u8], id: u8, k: u8| value(f, &[&[0x41], &[0x05], &[id], &[k]]).map(|v| hex(&v));

    // CM10: from *Edition*, *Recherche* off, *Ignorer le titre* "&Edition".
    let ed = ok(create_menu_from_standard(&mut f, 3, WHO, lay));
    let m = ok(read_menus(&f)).remove(&ed).unwrap_or_default();
    t.check(
        "§2.5 new copy: name, default title, every mode",
        m.name == "Edition Copie"
            && m.title.is_none()
            && v(&f, 0x19, 0x02).as_deref() == Some("0000000300000038"),
        || format!("{m:?}"),
    );
    let new = NewMenu {
        name: "Edition Copie",
        comment: "",
        title: Some(text("&Edition")),
        options: encode_options(3, opt::TITLE | opt::BROWSE | opt::PREVIEW),
    };
    ok(update_menu(&mut f, ed, &new, WHO, lay));
    let name = value(&f, &[&[0x41], &[0x05], &[0x19], &[0x10]]);
    let want_name = Some(fmstore::text::encode_text("Edition Copie"));
    t.check(
        "CM10 10 = Edition Copie",
        ed == 25 && name == want_name,
        || format!("{name:?}"),
    );
    t.check(
        "CM10 02",
        v(&f, 0x19, 0x02).as_deref() == Some("0000000300000029"),
        || format!("{:?}", v(&f, 0x19, 0x02)),
    );
    let title = value(&f, &[&[0x41], &[0x05], &[0x19], &[0x01], &[0x05]]);
    t.check(
        "CM10 01 = \"&Edition\"",
        title == Some(text("&Edition").source),
        || format!("{title:?}"),
    );
    let table = value(&f, &[&[0x41], &[0x05], &[0x19], &[0x07]]).unwrap_or_default();
    let items: Vec<&[u8]> = table.get(2..).unwrap_or_default().chunks(37).collect();
    t.check(
        "CM10 07: 16 items, byte 3 = 70 for the commands (v1.5), Copier E122",
        table.get(..2) == Some(&[0, 16][..])
            && items.len() == 16
            && items
                .iter()
                .filter(|i| i[0] != 0x80 && i[4..8] != [0; 4] && i[4..8] != 49153u32.to_be_bytes())
                .all(|i| i[3] == FROM_STANDARD)
            && hex(&items[4][4..8]) == "0000E122"
            && items[2][0] == 0x80,
        || hex(&table),
    );
    let menus = ok(read_menus(&f));
    let m = &menus[&ed];
    t.check(
        "§2.6 read back: base 3, no Recherche",
        m.base() == 3 && m.in_mode(opt::BROWSE) && !m.in_mode(opt::FIND) && m.in_mode(opt::PREVIEW),
        || format!("{:?}", m.options),
    );

    // CM11: empty menus, one setting changed at a time.
    let empty = opt::TITLE | opt::STARTED_EMPTY | opt::MODES;
    for (n, (name, bits, low)) in [
        ("mA", empty, "3F"),
        ("mB", empty & !opt::BROWSE, "37"),
        ("mF", empty & !opt::FIND, "2F"),
        ("mP", empty & !opt::PREVIEW, "1F"),
    ]
    .into_iter()
    .enumerate()
    {
        let id = ok(create_menu(
            &mut f,
            &NewMenu {
                name,
                comment: "",
                title: Some(text("Sans titre")),
                options: encode_options(0, bits),
            },
            WHO,
            lay,
        ));
        let got = v(&f, id as u8, 0x02);
        t.check(
            &format!("CM11 {name}"),
            id == 26 + n as u32 && got.as_deref() == Some(&format!("00000000000000{low}")[..]),
            || format!("{got:?}"),
        );
    }

    // CM12: from *Affichage*, default title.
    let ms = ok(create_menu_from_standard(&mut f, 4, WHO, lay));
    let m = ok(read_menus(&f)).remove(&ms).unwrap_or_default();
    t.check(
        "CM12",
        ms == 0x1E
            && v(&f, 0x1E, 0x02).as_deref() == Some("0000000400000038")
            && m.items.len() == 20,
        || format!("{ms} {:?} {}", v(&f, 0x1E, 0x02), m.items.len()),
    );
    let mt = ok(create_menu(
        &mut f,
        &NewMenu {
            name: "mT",
            comment: "",
            title: Some(text("TT")),
            options: encode_options(0, empty),
        },
        WHO,
        lay,
    ));
    t.check(
        "CM11 mT",
        v(&f, mt as u8, 0x02).as_deref() == Some("000000000000003F"),
        String::new,
    );

    // CM13: set MSx = [mS]; its bar.
    let msx = ok(create_menu_set(&mut f, "MSx", "", &[ms], WHO, lay));
    let sv = |k: u8| value(&f, &[&[0x40], &[0x05], &[0x02], &[k]]).map(|v| hex(&v));
    t.check(
        "CM13 40/05/02",
        msx == 2 && sv(0x10).is_some() && sv(0x07).as_deref() == Some("000102011E"),
        || format!("{:?}", sv(0x07)),
    );
    let menus = ok(read_menus(&f));
    let sets = ok(read_menu_sets(&f));
    let bar = menu_bar(&menus, &sets[&msx], opt::BROWSE, true, &constant_value);
    let titles: Vec<&str> = bar.iter().map(|b| b.title.as_str()).collect();
    t.check(
        "CM13 bar Affichage | Outils",
        titles == ["Affichage", "Outils"],
        || format!("{titles:?}"),
    );
    let first: Vec<(String, Option<&str>, bool)> = bar[0]
        .items
        .iter()
        .take(6)
        .map(|i| (i.name.clone(), i.shortcut, i.submenu))
        .collect();
    t.check(
        "§2.5 the standard items and shortcuts",
        first
            == [
                ("Mode Utilisation".into(), Some("Ctrl+B"), false),
                ("Mode Recherche".into(), Some("Ctrl+F"), false),
                ("Mode Modèle".into(), Some("Ctrl+L"), false),
                ("Mode Prévisualisation".into(), Some("Ctrl+U"), false),
                (String::new(), None, false),
                ("Activer le modèle".into(), None, true),
            ],
        || format!("{first:?}"),
    );
    // §2.6 applied: a menu without *Recherche* is not in Find mode's bar.
    let both = ok(create_menu_set(&mut f, "S2", "", &[ed, ms], WHO, lay));
    let menus = ok(read_menus(&f));
    let sets = ok(read_menu_sets(&f));
    let count = |mode| menu_bar(&menus, &sets[&both], mode, false, &constant_value).len();
    t.check(
        "§2.6 modes",
        count(opt::BROWSE) == 2 && count(opt::FIND) == 1 && count(opt::PREVIEW) == 2,
        || format!("{} {}", count(opt::BROWSE), count(opt::FIND)),
    );
    let ed_bar = menu_bar(&menus, &sets[&both], opt::BROWSE, false, &constant_value);
    let copy = ed_bar[0]
        .items
        .get(4)
        .map(|i| (i.name.as_str(), i.shortcut));
    t.check(
        "§2.5 Edition copy: title Edition (& marks the access key), Copier Ctrl+C",
        ed_bar[0].title == "Edition" && copy == Some(("Copier", Some("Ctrl+C"))),
        || format!("{:?}", ed_bar[0]),
    );

    // §2.7 / CM13 / CM14: the step's XML and storage round trip.
    let xml = "<fmxmlsnippet type=\"FMObjectList\"><Step enable=\"True\" id=\"142\" \
               name=\"Installer jeu de menus\"><UseAsFileDefault state=\"True\"/>\
               <DisableStepCollapsed state=\"False\"/><CustomMenuSet id=\"2\" name=\"MSx\"/>\
               </Step></fmxmlsnippet>";
    let s = InstallMenuSet::from_xml(xml).unwrap_or_default();
    t.check(
        "CM14 XML read",
        s.set == 2 && s.name == "MSx" && s.file_default && s.enabled,
        || format!("{s:?}"),
    );
    let back = InstallMenuSet::from_xml(&s.to_xml());
    t.check("§2.7 XML round trip", back.as_ref() == Some(&s), || {
        s.to_xml()
    });
    let fresh = InstallMenuSet::default().to_xml();
    t.check(
        "§2.7 a new step: id 0, empty name",
        fresh.contains("<UseAsFileDefault state=\"False\"/><DisableStepCollapsed state=\"False\"/><CustomMenuSet id=\"0\" name=\"\"/>"),
        || fresh.clone(),
    );
    let stored = InstallMenuSet::from_step(&s.to_step(), &sets);
    t.check(
        "CM13 stored step round trip",
        stored.as_ref() == Some(&s),
        || format!("{stored:?}"),
    );
    let key = value(&f, &[&[0x40], &[0x01], &[0x18]]);
    t.check(
        "CM14 the file default untouched",
        ok(read_default_set(&f)) == 1 && key.as_deref().is_none_or(|k| k == [1, 1]),
        || format!("{key:?}"),
    );

    t.report("SCH-08 v1.4");
}

/// SCH-08 v1.5 §2.7–§2.8, CM15–CM16: the stored *Installer jeu de menus*
/// record, and the command ids of the *Edition* and *Affichage* copies.
#[test]
fn sch08_v15_vectors() {
    use fmstore::menus::{InstallMenuSet, MenuSet, create_menu_from_standard, update_menu_item};
    use fmstore::scripts::{decode_steps, encode_step};
    let mut t = Tally::default();
    let lay = Layout::default();

    // CM15: `IMx` (new step), `IM1` (set 2), `IM2` (set 2, UseAsFileDefault).
    let step = |set: u32, file_default: bool| InstallMenuSet {
        set,
        file_default,
        ..Default::default()
    };
    for (case, s, ref_, flags) in [
        ("CM15 IMx", step(0, false), "020100", "0008"),
        ("CM15 IM1", step(2, false), "020102", "0008"),
        ("CM15 IM2", step(2, true), "020102", "0208"),
    ] {
        let r = ok(encode_step(&s.to_step()));
        t.check(
            case,
            hex(&r[6..9]) == ref_
                && r[9..20].iter().all(|&b| b == 0)
                && hex(&r[20..22]) == "008E"
                && hex(&r[22..26]) == "00000000"
                && hex(&r[26..28]) == flags,
            || hex(&r),
        );
        let back = ok(decode_steps(&r));
        let back = back
            .first()
            .and_then(|b| InstallMenuSet::from_step(b, &Default::default()));
        t.check(
            &format!("{case} read back"),
            back.is_some_and(|b| b.set == s.set && b.file_default == s.file_default),
            || hex(&r),
        );
    }
    let fresh = ok(encode_step(&fmstore::scripts::install_menu_set()));
    t.check(
        "CM15 a new step: 02 01 00",
        hex(&fresh[6..9]) == "020100",
        || hex(&fresh),
    );

    // CM16: the copies' item tables.
    let mut f = ok(build_items(Header::new(0x1000), &[], lay));
    ok(create_table(&mut f, "P", WHO, lay));
    const SEP: (u8, u32) = (0, 0);
    let edition: [(u8, u32); 16] = [
        (0x70, 49320),
        (0x70, 49321),
        SEP,
        (0x70, 57635),
        (0x70, 57634),
        (0x70, 57637),
        (0x70, 57632),
        SEP,
        (0x70, 57642),
        SEP,
        (0x30, 0),
        (0x30, 0),
        SEP,
        (0x70, 50217),
        SEP,
        (0x40, 49153),
    ];
    let affichage: [(u8, u32); 20] = [
        (0x70, 49155),
        (0x70, 49158),
        (0x70, 49156),
        (0x70, 49157),
        SEP,
        (0x30, 0),
        SEP,
        (0x70, 50197),
        (0x70, 50198),
        (0x70, 50199),
        SEP,
        (0x70, 49173),
        (0x70, 49322),
        (0x70, 50204),
        SEP,
        (0x70, 50200),
        SEP,
        (0x70, 55821),
        (0x70, 49254),
        (0x70, 49255),
    ];
    for (number, want) in [(3, &edition[..]), (4, &affichage[..])] {
        let id = ok(create_menu_from_standard(&mut f, number, WHO, lay));
        let node = fmstore::tables::key_number(id).unwrap_or_default();
        let table = value(&f, &[&[0x41], &[0x05], &node, &[0x07]]).unwrap_or_default();
        let items: Vec<&[u8]> = table.get(2..).unwrap_or_default().chunks(37).collect();
        let got: Vec<(u8, u32)> = items
            .iter()
            .map(|i| {
                let c = u32::from_be_bytes([i[4], i[5], i[6], i[7]]);
                if i[0] == 0x80 { SEP } else { (i[3], c) }
            })
            .collect();
        t.check(
            &format!("CM16 standard menu {number}: byte 3 and ids"),
            got == want,
            || format!("{got:?}"),
        );
        // §2.10: byte 0 `40` for a sub-menu, bytes 23–25 its menu (§2.3).
        let subs: Vec<[u8; 4]> = items
            .iter()
            .filter(|i| i[3] == 0x30)
            .map(|i| [i[0], i[23], i[24], i[25]])
            .collect();
        let want_subs: &[[u8; 4]] = match number {
            3 => &[[0x40, 2, 1, 10], [0x40, 2, 1, 18]],
            _ => &[[0x40, 2, 1, 7]],
        };
        t.check(
            &format!("§2.10 standard menu {number}: its sub-menus"),
            subs == want_subs,
            || format!("{subs:x?}"),
        );
        // The ids name the items: read back by id, not by place.
        let menus = ok(read_menus(&f));
        let m = &menus[&id];
        let names: Vec<&str> = m
            .items
            .iter()
            .filter(|i| i.command() != 0)
            .filter_map(|i| command_info(i.command()).map(|c| c.0))
            .collect();
        t.check(
            &format!("CM16 standard menu {number}: items found by id"),
            names.len() == want.iter().filter(|w| w.1 != 0).count(),
            || format!("{names:?}"),
        );
    }
    // §2.5: an item no longer based on a command: byte 3 `40`, nothing
    // left of *Annuler*; a sub-menu copied by BaseCraft 0.1.3 (byte 0
    // `00`) is still one, and an edit gives it its menu.
    let menu = FIRST_MENU;
    let mut none = |pos, item: NewItem| {
        let mut was = ok(read_menus(&f));
        ok(update_menu_item(&mut f, menu, pos, &item, None, WHO, lay));
        let mut now = ok(read_menus(&f));
        let m = now.remove(&menu).unwrap_or_default();
        let mut old = was.remove(&menu).unwrap_or_default();
        old.items[pos] = m.items[pos].clone();
        assert!(old.items == m.items && was == now, "the others");
        let i = m.items[pos].clone();
        (i.bytes[0], i.bytes[3], i.command(), m)
    };
    let blank = NewItem::Command {
        command: 0,
        name: None,
    };
    for pos in [0, 2] {
        let (b0, b3, cmd, _) = none(pos, blank.clone());
        t.check(
            &format!("item {pos} detached"),
            (b0, b3, cmd) == (0, 0x40, 0),
            || format!("{b0:x} {b3:x} {cmd}"),
        );
    }
    let (b0, b3, _, mut m) = none(10, NewItem::Submenu(10));
    t.check("sub-menu kept", (b0, b3) == (0x40, 0x30), || {
        format!("{b0:x} {b3:x}")
    });
    m.items[10].bytes[0] = 0;
    m.items[10].bytes[23..26].copy_from_slice(&[2, 1, 0]);
    t.check(
        "sub-menu as 0.1.3 wrote it",
        m.submenu_of(&m.items[10]) == Some(10) && m.submenu_of(&m.items[1]).is_none(),
        String::new,
    );
    // Made a command since (FileMaker keeps the `30`: MNU-D1 R15), known
    // here or not, or given a name: not a sub-menu.
    for (at, b) in [(5, 0xC0), (5, 1), (3, 0x31)] {
        let mut i = m.items[10].clone();
        i.bytes[at] = b;
        t.check("a command at its place", m.submenu_of(&i).is_none(), || {
            hex(&i.bytes)
        });
    }
    // A command BaseCraft does not know is not the one of its place.
    m.items[1].bytes[4..8].copy_from_slice(&[0, 0, 0xE1, 1]);
    let set = MenuSet {
        menus: vec![menu],
        ..Default::default()
    };
    let menus = [(menu, m)].into();
    let bar = menu_bar(&menus, &set, opt::BROWSE, false, &constant_value);
    let it = &bar[0].items;
    t.check(
        "bar",
        it[0].name == "<inconnu>"
            && it[0].shortcut.is_none()
            && (it[1].name.as_str(), it[1].shortcut) == ("<inconnu>", None)
            && [&it[10], &it[11]].map(|i| (i.name.as_str(), i.submenu, i.link))
                == [
                    ("Rechercher et remplacer", true, 10),
                    ("Orthographe", true, 18),
                ],
        || format!("{it:?}"),
    );
    t.check(
        "§2.8 command names",
        command_info(49320) == Some(("Annuler", "Ctrl+Z"))
            && command_info(49254) == Some(("Agrandir", "F3"))
            && command_info(COPY) == Some(("Copi&er", "Ctrl+C"))
            && command_info(49273).is_some()
            && command_info(1).is_none(),
        || format!("{:?}", command_info(49320)),
    );

    t.report("SCH-08 v1.5");
}

/// GAPS B8 through the editors: the §2.3 items of `MM` made as new items
/// (« <inconnu> », a separator) then edited (`update_menu_item`), and
/// `MS1` made as « Nouveau jeu de menus » then edited (`update_menu_set`),
/// give the same bytes as the vectors (§2.3, M05, M07).
#[test]
fn sch08_editors() {
    use fmstore::menus::{update_menu_item, update_menu_set};
    let mut t = Tally::default();
    let lay = Layout::default();
    let mut f = ok(build_items(Header::new(0x1000), &[], lay));
    let mm = ok(create_menu(
        &mut f,
        &NewMenu {
            name: "MM",
            comment: "c1",
            title: Some(text("Mon menu")),
            options: OPTIONS_OBSERVED,
        },
        WHO,
        lay,
    ));
    let blank = NewItem::Command {
        command: 0,
        name: None,
    };
    for _ in 0..3 {
        ok(add_menu_item(&mut f, mm, &blank, None, WHO, lay));
    }
    let it1 = NewItem::Command {
        command: 0,
        name: Some(text("It1")),
    };
    ok(update_menu_item(&mut f, mm, 0, &it1, None, WHO, lay));
    ok(update_menu_item(
        &mut f,
        mm,
        1,
        &NewItem::Separator,
        None,
        WHO,
        lay,
    ));
    let copy = NewItem::Command {
        command: COPY,
        name: None,
    };
    ok(update_menu_item(&mut f, mm, 2, &copy, None, WHO, lay));
    let e: &[u8] = &[0x19];
    let table = value(&f, &[&[0x41], &[0x05], e, &[0x07]]).unwrap_or_default();
    let want = |sep: u8, b3: u8, cmd: u32, n: u8| {
        let mut b = [0u8; 37];
        b[0] = sep;
        b[3] = b3;
        b[4..8].copy_from_slice(&cmd.to_be_bytes());
        b[13] = 1;
        b[19..25].copy_from_slice(&[0x40, 2, 1, n, 2, 1]);
        b
    };
    let w: Vec<u8> = [
        &[0u8, 3][..],
        &want(0, 0x41, 0, 1),
        &want(0x80, 0x40, 0, 2),
        &want(0, 0x40, COPY, 3),
    ]
    .concat();
    t.check("§2.3 07 / M07", table == w, || hex(&table));
    let name1 = value(
        &f,
        &[&[0x41], &[0x05], e, &[0x05], &[0x01], &[0x10], &[0x05]],
    );
    t.check("05/01/10 It1", name1 == Some(text("It1").source), || {
        format!("{name1:?}")
    });
    // The name goes when the override is dropped.
    ok(update_menu_item(&mut f, mm, 0, &blank, None, WHO, lay));
    let gone = value(
        &f,
        &[&[0x41], &[0x05], e, &[0x05], &[0x01], &[0x10], &[0x05]],
    );
    let b3 = ok(read_menus(&f))[&mm].items[0].bytes[3];
    t.check("override dropped", gone.is_none() && b3 == 0x40, || {
        format!("{gone:?} {b3:02X}")
    });
    // Installer si: a stored calculation, read back.
    ok(update_menu_item(
        &mut f,
        mm,
        0,
        &it1,
        Some(text("0")),
        WHO,
        lay,
    ));
    let i = &ok(read_menus(&f))[&mm].items[0];
    t.check(
        "05/01/25 kept",
        i.install.as_ref().and_then(constant_value).as_deref() == Some("0"),
        || format!("{:?}", i.install),
    );

    // M05 through the set editor.
    let s = ok(create_menu_set(
        &mut f,
        "Nouveau jeu de menus",
        "",
        &[],
        WHO,
        lay,
    ));
    ok(update_menu_set(&mut f, s, "MS1", "k1", &[mm, 3], WHO, lay));
    let sv = |k: u8| value(&f, &[&[0x40], &[0x05], &[0x02], &[k]]).map(|v| hex(&v));
    t.check(
        "M05 07",
        sv(0x07).as_deref() == Some("0002020119020103"),
        || format!("{:?}", sv(0x07)),
    );
    t.check(
        "10 MS1, 03 k1",
        sv(0x10).as_deref() == Some("17096B") && sv(0x03).as_deref() == Some("316B"),
        || format!("{:?} {:?}", sv(0x10), sv(0x03)),
    );
    let old = value(
        &f,
        &[&[0x40], &[0x01], &[0x01], &name_key("Nouveau jeu de menus")],
    );
    let new = value(&f, &[&[0x40], &[0x01], &[0x01], &name_key("MS1")]);
    t.check(
        "40/01/01 follows the name",
        old.is_none() && new.as_deref() == Some(&[1, 2][..]),
        || format!("{old:?} {new:?}"),
    );
    t.check(
        "standard set refused",
        update_menu_set(&mut f, 1, "x", "", &[], WHO, lay).is_err(),
        String::new,
    );
    t.report("SCH-08 editors");
}

/// SCH-08 v1.6 §2.9–§2.10 (CM21–CM23, CM25, CM26): *Dupliquer*,
/// *Supprimer* (the file default back to `0101`, a layout's field 3
/// kept), the menu's *Installer si* at `41/05/<menu>/25`, and the item
/// record's flags, shortcut, action and sub-menu link.
#[test]
fn sch08_v16_vectors() {
    use fmstore::menus::{
        delete_menu_set, duplicate_menu_set, set_item_overrides, set_menu_install, shortcut_text,
        update_menu_item,
    };
    let mut t = Tally::default();
    let lay = Layout::default();
    let mut f = ok(build_items(Header::new(0x1000), &[], lay));
    let tbl = ok(create_table(&mut f, "P", WHO, lay));
    let cp = ok(create_layout(
        &mut f,
        "CP",
        tbl.occurrence,
        NewKind::Form,
        true,
        None,
        WHO,
        lay,
    ));

    // CM21: S1 = [Fenêtre], k1; Dupliquer gives `S1 Copie` at 40/05/03.
    let s1 = ok(create_menu_set(&mut f, "S1", "k1", &[3], WHO, lay));
    let last = |f: &[u8]| value(f, &[&[0x40], &[0x01], &[0x00]]).map(|v| hex(&v));
    t.check(
        "§2.9 40/01/00",
        last(&f).as_deref() == Some("0102"),
        || format!("{:?}", last(&f)),
    );
    let copy = ok(duplicate_menu_set(&mut f, s1, WHO, lay));
    t.check(
        "§2.9 40/01/00 moves on",
        last(&f).as_deref() == Some("0103"),
        || format!("{:?}", last(&f)),
    );
    let sv = |f: &[u8], k: u8| value(f, &[&[0x40], &[0x05], &[0x03], &[k]]).map(|v| hex(&v));
    let sets = ok(read_menu_sets(&f));
    t.check(
        "CM21 S1 Copie",
        copy == 3
            && sets.len() == 3
            && sets[&3].name == "S1 Copie"
            && sets[&3].comment == "k1"
            && sv(&f, 0x07).as_deref() == Some("0001020103")
            && sv(&f, 0x03).as_deref() == Some("316B"),
        || format!("{copy} {:?} {:?}", sets.get(&3), sv(&f, 0x07)),
    );
    let mut g = f.clone();
    let again = ok(duplicate_menu_set(&mut g, s1, WHO, lay));
    t.check(
        "S1 duplicated again",
        ok(read_menu_sets(&g))[&again].name == "S1 Copie 2",
        String::new,
    );
    t.check(
        "standard set not duplicated",
        duplicate_menu_set(&mut f, 1, WHO, lay).is_err(),
        String::new,
    );

    // CM22: SA as the file default (0102), deleted → 0101.
    let sa = ok(create_menu_set(&mut f, "SA", "", &[3], WHO, lay));
    ok(write_default_set(&mut f, sa, lay));
    let key18 = |f: &[u8]| value(f, &[&[0x40], &[0x01], &[0x18]]).map(|v| hex(&v));
    t.check("CM22 before", key18(&f).as_deref() == Some("0104"), || {
        format!("{:?}", key18(&f))
    });
    ok(delete_menu_set(&mut f, sa, WHO, lay));
    let idx = value(&f, &[&[0x40], &[0x01], &[0x01], &name_key("SA")]);
    t.check(
        "CM22 0101, SA gone",
        key18(&f).as_deref() == Some("0101")
            && !ok(read_menu_sets(&f)).contains_key(&sa)
            && idx.is_none(),
        || format!("{:?} {idx:?}", key18(&f)),
    );

    // CM23: layout CP on SB; SB deleted; field 3 kept.
    let sb = ok(create_menu_set(&mut f, "SB", "", &[1], WHO, lay));
    ok(set_layout_menu_set(&mut f, cp, sb, WHO, lay));
    ok(delete_menu_set(&mut f, sb, WHO, lay));
    let field3 = ok(read_layouts(&f)).get(&cp).map(|l| l.menu_set());
    t.check(
        "CM23 field 3 kept",
        field3 == Some(sb) && key18(&f).as_deref() == Some("0101"),
        || format!("{field3:?}"),
    );
    t.check(
        "a deleted id is not reused",
        ok(create_menu_set(&mut f, "SC", "", &[], WHO, lay)) == sb + 1,
        String::new,
    );
    t.check(
        "standard set not deleted",
        delete_menu_set(&mut f, 1, WHO, lay).is_err(),
        String::new,
    );

    // CM25: the second custom menu (0x1A) with an *Installer si*.
    let new = |name| NewMenu {
        name,
        comment: "",
        title: None,
        options: OPTIONS_OBSERVED,
    };
    let ms = ok(create_menu(&mut f, &new("MS"), WHO, lay));
    let mm = ok(create_menu(&mut f, &new("MM"), WHO, lay));
    let cond = text("x");
    let before = f.clone();
    ok(set_menu_install(&mut f, mm, None, WHO, lay));
    t.check("no Installer si: unchanged", f == before, String::new);
    ok(set_menu_install(&mut f, mm, Some(&cond), WHO, lay));
    let at = value(&f, &[&[0x41], &[0x05], &[0x1A], &[0x25], &[0x05]]);
    t.check(
        "CM25 41/05/1A/25",
        mm == 0x1A
            && at == Some(cond.source.clone())
            && ok(read_menus(&f))[&mm].install == Some(cond.clone()),
        || format!("{mm} {at:?}"),
    );
    ok(set_menu_install(&mut f, mm, None, WHO, lay));
    t.check(
        "Installer si removed",
        value(&f, &[&[0x41], &[0x05], &[0x1A], &[0x25], &[0x05]]).is_none(),
        String::new,
    );

    // CM26: five items.
    let blank = NewItem::Command {
        command: 0,
        name: None,
    };
    for _ in 0..5 {
        ok(add_menu_item(&mut f, mm, &blank, None, WHO, lay));
    }
    let named = NewItem::Command {
        command: 0,
        name: Some(text("A")),
    };
    ok(update_menu_item(&mut f, mm, 0, &named, None, WHO, lay));
    let before = f.clone();
    ok(set_item_overrides(&mut f, mm, 1, None, false, WHO, lay));
    t.check("no override: unchanged", f == before, String::new);
    ok(set_item_overrides(
        &mut f,
        mm,
        1,
        Some((0x4B, 0x05)),
        false,
        WHO,
        lay,
    ));
    ok(set_item_overrides(&mut f, mm, 2, None, true, WHO, lay));
    ok(update_menu_item(
        &mut f,
        mm,
        3,
        &NewItem::Submenu(ms),
        None,
        WHO,
        lay,
    ));
    ok(update_menu_item(
        &mut f,
        mm,
        4,
        &NewItem::Separator,
        None,
        WHO,
        lay,
    ));
    let m = &ok(read_menus(&f))[&mm];
    let b: Vec<[u8; 37]> = m.items.iter().map(|i| i.bytes).collect();
    let got: Vec<(u8, u8, u8, u8, u8, u8)> = b
        .iter()
        .map(|x| (x[0], x[3], x[9], x[11], x[15], x[25]))
        .collect();
    t.check(
        "CM26 bytes 0, 3, 9, 11, 15, 25",
        got == [
            (0, 0x41, 0, 0, 0, 0),
            (0, 0x42, 0x4B, 0x05, 0, 0),
            (0, 0x48, 0, 0, 0, 0),
            (0x40, 0x40, 0, 0, 0, 0x19),
            (0x80, 0x40, 0, 0, 0, 0),
        ],
        || format!("{got:x?}"),
    );
    t.check(
        "readers",
        m.items[1].shortcut() == Some((0x4B, 5))
            && m.items[2].action()
            && m.items[3].submenu() == Some(25)
            && m.items[4].submenu().is_none()
            && shortcut_text(0x4B, 5).as_deref() == Some("Ctrl+Maj+K"),
        || format!("{:?}", m.items[1]),
    );
    // Cleared again: the bytes go back.
    ok(set_item_overrides(&mut f, mm, 1, None, false, WHO, lay));
    let back = ok(read_menus(&f))[&mm].items[1].bytes;
    t.check(
        "shortcut cleared",
        (back[3], back[9], back[11]) == (0x40, 0, 0),
        || format!("{back:x?}"),
    );

    // The bar: the sub-menu item shows MS's title and items, the custom
    // shortcut; a menu whose *Installer si* is false is not shown.
    let set = ok(create_menu_set(&mut f, "SX", "", &[mm], WHO, lay));
    let menus = ok(read_menus(&f));
    let sets = ok(read_menu_sets(&f));
    let bar = menu_bar(&menus, &sets[&set], opt::BROWSE, false, &constant_value);
    type Row = (String, Option<(u8, u8)>, bool, u32);
    let it: Vec<Row> = bar[0]
        .items
        .iter()
        .map(|i| (i.name.clone(), i.keys, i.action.is_some(), i.link))
        .collect();
    t.check(
        "bar items",
        it[..4]
            == [
                ("A".to_string(), None, false, 0),
                ("<inconnu>".to_string(), None, false, 0),
                ("<inconnu>".to_string(), None, true, 0),
                ("MS".to_string(), None, false, 25),
            ],
        || format!("{it:?}"),
    );
    ok(set_menu_install(&mut f, mm, Some(&text("0")), WHO, lay));
    let menus = ok(read_menus(&f));
    let bar = menu_bar(&menus, &sets[&set], opt::BROWSE, false, &constant_value);
    t.check("menu Installer si false", bar.is_empty(), || {
        format!("{bar:?}")
    });
    t.report("SCH-08 v1.6");
}
