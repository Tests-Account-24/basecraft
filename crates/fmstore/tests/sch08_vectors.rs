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
    name_key, read_default_set, read_menu_sets, read_menus, remove_menu_item, write_default_set,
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
    let bar = menu_bar(&menus, s, true, &constant_value);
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
    let no_tools = menu_bar(&menus, s, false, &constant_value);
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
