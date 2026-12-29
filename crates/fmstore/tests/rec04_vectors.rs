//! REC-04 v1.0 vectors: index keys of numbers, dates, times and
//! timestamps (§2.2–2.5, §3 I01–I15), byte-exact, and their upkeep in a
//! synthetic file (one key per record, the `01` empty set, rebuild =
//! upkeep). Run with `--nocapture` for the summary.
#![allow(clippy::panic)]

mod common;

use std::collections::{BTreeMap, BTreeSet};

use common::Tally;
use fmstore::fields::{DataType, NewField};
use fmstore::header::Header;
use fmstore::index::{
    EMPTY_KEY, INVALID_KEY, Index, Lang, Sub, build_index, index_lines, read_index, typed_keys,
    verify_index,
};
use fmstore::options::{IndexLang, Options};
use fmstore::record::Record;
use fmstore::records::{WriteWith, create_record_with, delete_record, update_record_with};
use fmstore::tables::{Author, create_table};
use fmstore::tree::{build_items, scan_items};
use fmstore::update::Layout;

const WHO: Author<'static> = Author {
    user: "user1ab",
    account: "Admin",
};
const T: u32 = 129;
const CATALOG: WriteWith<'static> = WriteWith {
    info: None,
    auto: None,
    drop_weighted: false,
};

fn ok<T, E: std::fmt::Debug>(r: Result<T, E>) -> T {
    match r {
        Ok(v) => v,
        Err(e) => panic!("unexpected error: {e:?}"),
    }
}

/// `"80 01 20"` → bytes; `"…"` is not allowed.
fn h(s: &str) -> Vec<u8> {
    s.split_whitespace()
        .map(|b| ok(u8::from_str_radix(b, 16)))
        .collect()
}

fn hex(k: &[u8]) -> String {
    k.iter()
        .map(|b| format!("{b:02X}"))
        .collect::<Vec<_>>()
        .join(" ")
}

fn keys(text: &str, ty: DataType) -> Vec<Vec<u8>> {
    typed_keys(text, ty, fmlocale::fr_fr())
}

/// One byte-exact check: `text` of type `ty` has the single key `want`.
fn one(t: &mut Tally, id: &str, text: &str, ty: DataType, want: &[u8]) {
    let got = keys(text, ty);
    t.check(id, got == [want.to_vec()], || {
        format!(
            "{text}: {:?} ≠ {}",
            got.iter().map(|k| hex(k)).collect::<Vec<_>>(),
            hex(want)
        )
    });
}

/// `80 C8 21` + 99 × `11`: every number of 200 integer digits or more.
fn huge() -> Vec<u8> {
    let mut k = h("80 C8 21");
    k.resize(102, 0x11);
    k
}

#[test]
fn rec04_key_vectors() {
    let mut t = Tally::default();
    use DataType::{Date, Number, Time, Timestamp};

    // §2.2 table.
    for (v, k) in [
        ("0", "80 00"),
        ("-0", "80 00"),
        ("1", "80 01 20"),
        ("1,5", "80 01 26"),
        ("1,50", "80 01 26"),
        ("2", "80 01 30"),
        ("7,5", "80 01 86"),
        ("10", "80 02 21"),
        ("12,5", "80 02 23 60"),
        ("100", "80 03 21 10"),
        ("1000", "80 04 21 11"),
        ("0,5", "80 00 60"),
        ("0,1", "80 00 20"),
        ("0,000001", "80 00 11 11 12"),
        ("1E-10", "80 00 11 11 11 11 12"),
        ("1E10", "80 0B 21 11 11 11 11 10"),
        (
            "99999999999999999999",
            "80 14 AA AA AA AA AA AA AA AA AA AA",
        ),
        (
            "123456789012345678901234567890",
            "80 1E 23 45 67 89 A1 23 45 67 89 A1 23 45 67 89 A1",
        ),
        ("-1", "7F FE DF"),
        ("-0,5", "7F FF 9F"),
        ("-123456789012345", "7F F0 DC BA 98 76 5E DC BA 9F"),
        ("-3600", "7F FB B8 EE FF"),
    ] {
        one(&mut t, &format!("N {v}"), v, Number, &h(k));
    }
    let mut neg = h("7F 37 DE");
    neg.resize(102, 0xEE);
    neg.push(0xFF);
    one(&mut t, "N -1E300 (103 bytes)", "-1E300", Number, &neg);
    // Precision: 36 significant digits kept.
    let pi = "3,14159265358979323846264338327950288";
    let mut pk = vec![0x80, 0x01];
    let ds: Vec<u8> = pi
        .bytes()
        .filter(u8::is_ascii_digit)
        .map(|d| d - b'0' + 1)
        .collect();
    pk.extend(
        ds.chunks(2)
            .map(|p| p[0] << 4 | p.get(1).copied().unwrap_or(0)),
    );
    one(&mut t, "N 36 digits", pi, Number, &pk);
    for v in [
        "1E199", "1E200", "1E201", "1E250", "1E300", "1E399", "1E400",
    ] {
        one(&mut t, &format!("N {v} (cap 200)"), v, Number, &huge());
    }
    t.check("N 1E199 102 bytes", huge().len() == 102, String::new);

    // §2.2 entries as typed.
    one(&mut t, "E 000012", "000012", Number, &h("80 02 23"));
    one(&mut t, "E 12abc", "12abc", Number, &h("80 02 23"));
    one(&mut t, "E +5", "+5", Number, &h("80 01 60"));
    one(&mut t, "E abc", "abc", Number, &INVALID_KEY);

    // §2.3 table.
    for (ty, v, k) in [
        (Date, "01/01/0001", "80 04 41 80 00"),
        (Date, "02/01/0001", "80 04 42 80 00"),
        (Date, "31/12/1899", "9D AF 1F 80 00"),
        (Date, "01/01/1900", "9D B0 41 80 00"),
        (Date, "01/03/1900", "9D B0 C1 80 00"),
        (Date, "01/01/2000", "9F 40 41 80 00"),
        (Date, "15/06/2021", "9F 95 8F 80 00"),
        (Date, "31/12/4000", "BE 83 1F 80 00"),
        (Time, "00:00:00", "80 00 00 80 00"),
        (Time, "0:0:1", "80 00 00 80 01 20"),
        (Time, "00:00:01", "80 00 00 80 01 20"),
        (Time, "00:00:00,001", "80 00 00 80 00 11 20"),
        (Time, "01:00:00", "80 00 00 80 04 47 11"),
        (Time, "01:00:00,5", "80 00 00 80 04 47 11 60"),
        (Time, "24:00:00", "80 00 00 80 05 97 51 10"),
        (Time, "25:30:00", "80 00 00 80 05 A2 91 10"),
        (Time, "100:00:00", "80 00 00 80 06 47 11 11"),
        (Time, "-00:00:01", "80 00 00 7F FE DF"),
        (Time, "-01:00:00", "80 00 00 7F FB B8 EE FF"),
        (Timestamp, "01/01/0001 00:00:00", "80 04 41 80 00"),
        (Timestamp, "01/01/2000 12:00:00", "9F 40 41 80 05 54 31 10"),
        (
            Timestamp,
            "01/01/2000 12:00:00,25",
            "9F 40 41 80 05 54 31 13 60",
        ),
        (Timestamp, "31/12/1899 23:59:59", "9D AF 1F 80 05 97 4A A0"),
        (Timestamp, "01/01/2000", "9F 40 41 80 00"),
        // Two-digit year completed on entry (CAL-15 window).
        (Date, "01/01/1", "9F 44 41 80 00"),
    ] {
        one(&mut t, &format!("{ty:?} {v}"), v, ty, &h(k));
    }
    for v in ["29/02/2001", "abc", "31/12/9999", "01/01/10000"] {
        one(&mut t, &format!("Date {v} invalid"), v, Date, &INVALID_KEY);
    }
    // 🔸 Indexed twice: `FE FF` and the date.
    let two = keys("01/01/2000 25:00:00", Timestamp);
    t.check(
        "TS 01/01/2000 25:00:00 twice",
        two == [INVALID_KEY.to_vec(), h("9F 40 41 80 00")],
        || format!("{two:02X?}"),
    );
    one(&mut t, "empty", "", Number, &EMPTY_KEY);

    // §3 I01–I14 (I07 and I15 in the upkeep test).
    for (id, v, ty, k) in [
        ("I01", "1", Number, h("80 01 20")),
        ("I02", "-1", Number, h("7F FE DF")),
        ("I03", "1,50", Number, h("80 01 26")),
        ("I03", "1,5", Number, h("80 01 26")),
        ("I04", "0,000001", Number, h("80 00 11 11 12")),
        ("I05", "abc", Number, INVALID_KEY.to_vec()),
        ("I06", "12abc", Number, h("80 02 23")),
        ("I06", "000012", Number, h("80 02 23")),
        ("I08", "1E199", Number, huge()),
        ("I08", "1E400", Number, huge()),
        ("I09", "01/01/2000", Date, h("9F 40 41 80 00")),
        ("I10", "31/12/1899", Date, h("9D AF 1F 80 00")),
        ("I11", "31/12/9999", Date, INVALID_KEY.to_vec()),
        ("I12", "25:30:00", Time, h("80 00 00 80 05 A2 91 10")),
        ("I13", "-01:00:00", Time, h("80 00 00 7F FB B8 EE FF")),
        (
            "I14",
            "01/01/2000 12:00:00,25",
            Timestamp,
            h("9F 40 41 80 05 54 31 13 60"),
        ),
    ] {
        one(&mut t, id, v, ty, &k);
    }

    // §2.4 « Afficher l'index »: entries in scrambled order; `1,50`, `0` and
    // `1E300` come before `1,5`, `-0` and `1E400`.
    let shown = [
        "-1E300",
        "-123456789012345",
        "-1",
        "-0,5",
        "0",
        "1E-10",
        "0,000001",
        "0,1",
        "0,5",
        "1",
        "1,25",
        "1,50",
        "2",
        "3",
        "3,14159265358979323846264338327950288",
        "4",
        "5",
        "20",
        "100",
        "600",
        "1000",
        "1E10",
        "99999999999999999999",
        "123456789012345678901234567890",
        "1E300",
        "?",
    ];
    let mut entries: Vec<&str> = shown.iter().copied().filter(|&s| s != "?").collect();
    entries.extend(["abc", "1,5", "1E400", "", "-0"]);
    let mut order: Vec<&str> = Vec::new();
    for i in 0..entries.len() {
        order.push(entries[(i * 7) % entries.len()]);
    }
    // 7 is prime to the length: a permutation; then put the shown
    // duplicates first.
    order.sort_by_key(|&e| !matches!(e, "1,50" | "1E300" | "0"));
    let lines = index_lines(order.iter().copied(), Number, fmlocale::fr_fr());
    t.check(
        "§2.4 view index",
        lines == shown.iter().map(|s| s.to_string()).collect::<Vec<_>>(),
        || lines.join(" | "),
    );
    // Byte order: negatives, zero and positives, `FE FF`; times before dates.
    let mut ks: Vec<Vec<u8>> = ["1", "-1", "abc", "0"]
        .iter()
        .flat_map(|v| keys(v, Number))
        .chain([EMPTY_KEY.to_vec()])
        .collect();
    ks.sort();
    t.check(
        "§2.4 order",
        ks == [
            EMPTY_KEY.to_vec(),
            h("7F FE DF"),
            h("80 00"),
            h("80 01 20"),
            INVALID_KEY.to_vec(),
        ],
        || format!("{ks:02X?}"),
    );
    t.check(
        "§2.4 times before dates",
        keys("100:00:00", Time)[0] < keys("01/01/0001", Date)[0],
        String::new,
    );
    t.report("REC-04 keys");
}

/// Number fields n, nr (3 repetitions), nU (Unicode); d, h, ts.
fn file() -> (Vec<u8>, [u16; 6]) {
    let mut f = ok(build_items(Header::new(0x1000), &[], Layout::default()));
    common::french(&mut f);
    ok(create_table(&mut f, "idx", WHO, Layout::default()));
    let fields = [
        ("n", DataType::Number, 1, Lang::French),
        ("nr", DataType::Number, 3, Lang::French),
        ("nU", DataType::Number, 1, Lang::Unicode),
        ("d", DataType::Date, 1, Lang::French),
        ("h", DataType::Time, 1, Lang::French),
        ("ts", DataType::Timestamp, 1, Lang::French),
    ];
    let ids = fields.map(|(name, ty, reps, lang)| {
        let spec = NewField {
            repetitions: reps,
            options: Options::PLAIN
                .with_value_index(true)
                .with_index_lang(IndexLang::Known(lang)),
            ..NewField::standard(ty)
        };
        let (id, _) = ok(fmstore::fields::create_field(
            &mut f,
            T,
            name,
            &spec,
            WHO,
            Layout::default(),
        ));
        id as u16
    });
    (f, ids)
}

fn rec(vals: &[(u16, u16, &str)]) -> Record {
    let mut r = Record::default();
    for &(f, rep, t) in vals {
        r.fields.entry(f).or_default().insert(rep, t.to_string());
    }
    r
}

/// The keys record `id` is listed under.
fn keys_of(idx: &Index, id: u32) -> Vec<Vec<u8>> {
    idx.iter()
        .filter(|(_, s)| s.contains(&id))
        .map(|((_, k), _)| k.clone())
        .collect()
}

#[test]
fn rec04_upkeep() {
    let mut t = Tally::default();
    let (mut f, [n, nr, nu, d, hh, ts]) = file();
    let lay = Layout::default();
    let values = ["1", "-1", "1,50", "1,5", "abc", "12abc", "", "1E300", "0"];
    let mut by_value = BTreeMap::new();
    for v in values {
        let r = if v.is_empty() {
            rec(&[])
        } else {
            rec(&[(n, 1, v), (nu, 1, v)])
        };
        by_value.insert(v, ok(create_record_with(&mut f, T, &r, CATALOG, lay)));
    }
    let dates = ok(create_record_with(
        &mut f,
        T,
        &rec(&[
            (d, 1, "01/01/2000"),
            (hh, 1, "25:30:00"),
            (ts, 1, "01/01/2000 12:00:00,25"),
        ]),
        CATALOG,
        lay,
    ));
    let idx = ok(read_index(&f, T, n));
    let id = |v: &str| by_value[v];
    let set = |k: &[u8]| {
        idx.get(&(Sub::Whole, k.to_vec()))
            .cloned()
            .unwrap_or_default()
    };
    t.check(
        "U I01/I02",
        set(&h("80 01 20")) == [id("1")].into() && set(&h("7F FE DF")) == [id("-1")].into(),
        || format!("{idx:02X?}"),
    );
    t.check(
        "U I03",
        set(&h("80 01 26")) == [id("1,50"), id("1,5")].into(),
        || format!("{:?}", set(&h("80 01 26"))),
    );
    t.check(
        "U I05/I06",
        set(&INVALID_KEY) == [id("abc")].into() && set(&h("80 02 23")) == [id("12abc")].into(),
        String::new,
    );
    // I07: the empty record and the date record are under `01`.
    t.check(
        "U I07 empty set",
        set(&EMPTY_KEY) == [id(""), dates].into(),
        || format!("{:?}", set(&EMPTY_KEY)),
    );
    t.check(
        "U one key per record, no word index",
        idx.keys().all(|(s, _)| *s == Sub::Whole)
            && (1..=dates).all(|r| keys_of(&idx, r).len() == 1),
        || format!("{idx:02X?}"),
    );
    let order: Vec<Vec<u8>> = idx.keys().map(|(_, k)| k.clone()).collect();
    t.check(
        "U byte order",
        order.first() == Some(&EMPTY_KEY.to_vec())
            && order.last() == Some(&INVALID_KEY.to_vec())
            && order.windows(2).all(|w| w[0] < w[1]),
        || format!("{order:02X?}"),
    );
    // `01` is the node REC-03a saw as `t/01/f/00/01`.
    let node = vec![
        vec![0x80, 0x01],
        vec![0x01],
        vec![n as u8],
        vec![0x00],
        vec![0x01],
    ];
    t.check(
        "U 01 node on disk",
        ok(scan_items(&f))
            .iter()
            .any(|(k, _)| k.full.starts_with(&node)),
        String::new,
    );
    // Language changes nothing.
    t.check(
        "U Unicode = Français",
        ok(read_index(&f, T, nu)) == idx,
        String::new,
    );
    for (field, k, name) in [
        (d, h("9F 40 41 80 00"), "U I09 date"),
        (hh, h("80 00 00 80 05 A2 91 10"), "U I12 time"),
        (ts, h("9F 40 41 80 05 54 31 13 60"), "U I14 timestamp"),
    ] {
        let i = ok(read_index(&f, T, field));
        t.check(name, keys_of(&i, dates) == [k], || format!("{i:02X?}"));
    }

    // §2.5 repetitions: the value written last.
    let r = |f: &mut Vec<u8>, v: &[(u16, &str)]| {
        let vals: Vec<(u16, u16, &str)> = v.iter().map(|&(rep, s)| (nr, rep, s)).collect();
        ok(create_record_with(f, T, &rec(&vals), CATALOG, lay))
    };
    let r1 = r(&mut f, &[(1, "1"), (2, "2"), (3, "3")]);
    let r2 = r(&mut f, &[(1, "3"), (3, "1")]);
    let r3 = r(&mut f, &[(2, "5")]);
    let r4 = r(&mut f, &[(1, "abc"), (2, "1"), (3, "1")]);
    let r26 = r(&mut f, &[(1, "7")]);
    let upd = |f: &mut Vec<u8>, id: u32, v: &[(u16, u16, &str)]| {
        ok(update_record_with(f, T, id, &rec(v), CATALOG, lay));
    };
    upd(&mut f, r26, &[(nr, 1, "7"), (nr, 2, "8")]);
    upd(&mut f, r26, &[(nr, 1, "7"), (nr, 2, "8"), (nr, 3, "9")]);
    let r27 = r(&mut f, &[(3, "40")]);
    upd(&mut f, r27, &[(nr, 1, "41"), (nr, 3, "40")]);
    // Another field changes: r27 keeps 41.
    upd(&mut f, r27, &[(nr, 1, "41"), (nr, 3, "40"), (n, 1, "2")]);
    let ri = ok(read_index(&f, T, nr));
    for (name, id, v) in [
        ("§2.5 r1", r1, "3"),
        ("§2.5 r2", r2, "1"),
        ("§2.5 r3", r3, "5"),
        ("§2.5 r4", r4, "1"),
        ("I15 r26", r26, "9"),
        ("§2.5 r27", r27, "41"),
    ] {
        let got = keys_of(&ri, id);
        t.check(name, got == keys(v, DataType::Number), || {
            format!("{got:02X?}")
        });
    }
    t.check("I15 key", keys_of(&ri, r26) == [h("80 01 A0")], String::new);

    // Round trips: a rebuild of a non-repeating field equals the upkeep.
    for (field, name) in [(n, "n"), (nu, "nU"), (d, "d"), (hh, "h"), (ts, "ts")] {
        let lang = if field == nu {
            Lang::Unicode
        } else {
            Lang::French
        };
        let diff = ok(verify_index(&f, T, field, lang));
        let mut g = f.clone();
        ok(build_index(&mut g, T, field, lang, lay));
        t.check(
            &format!("round trip {name}"),
            diff.is_empty() && ok(read_index(&g, T, field)) == ok(read_index(&f, T, field)),
            || format!("{diff:02X?}"),
        );
    }
    // Delete: the record leaves its key, the empty one leaves `01`.
    ok(delete_record(&mut f, T, id("1"), lay));
    ok(delete_record(&mut f, T, id(""), lay));
    let after = ok(read_index(&f, T, n));
    let gone: BTreeSet<u32> = after.values().flatten().copied().collect();
    t.check(
        "delete",
        !gone.contains(&id("1"))
            && !gone.contains(&id(""))
            && !after.contains_key(&(Sub::Whole, h("80 01 20"))),
        || format!("{after:02X?}"),
    );
    // Clearing a value moves the record to `01`.
    upd(&mut f, id("-1"), &[(nu, 1, "-1")]);
    let cleared = ok(read_index(&f, T, n));
    t.check(
        "clear → 01",
        keys_of(&cleared, id("-1")) == [EMPTY_KEY.to_vec()],
        || format!("{cleared:02X?}"),
    );
    t.report("REC-04 upkeep");
}
