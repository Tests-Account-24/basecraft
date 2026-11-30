//! FND-06 §2.3–§2.5 and §3: summary fields on the file `sum` (a copy of
//! FND-04's `srt3`): the FND-01 data (`fnd_data.tsv`, records 1–33) with
//! FND-04's changes (record 6 `n` = 500, record 13 `n` = 600, new records
//! 52 and 53 with `n` = 7,5) and a record 54 with `n` = 1,25 and an empty
//! `t`. 54 is derived from the spec's results: 36 records, Σ`id` = 720
//! (`rp` repetition 2), the empty-`t` group total 16,25 and the `k` = 0
//! total 1578,25. `k` = `Mod ( id ; 3 )`, `rp` = 100 − id; id, `tU` and
//! `tP` = `t`.

#![allow(clippy::panic, clippy::unwrap_used)]

use cal02::Locale;
use fmfind::sort::{Order, SortKey, SortSpec, group_key, sort};
use fmfind::summary::{
    Operation, Summary, Value, groups, over, per_record, sub_summaries, summary_by,
};
use fmfind::{FieldType, Language, MemTable, RecordId};

fn sum_file() -> MemTable {
    let mut t = MemTable::new(fmlocale::fr_fr());
    for (name, ty, lang) in [
        ("t", FieldType::Text, Language::French),
        ("tU", FieldType::Text, Language::Unicode),
        ("tP", FieldType::Text, Language::Default),
        ("n", FieldType::Number, Language::French),
        ("id", FieldType::Number, Language::French),
        ("k", FieldType::Number, Language::French),
        ("rp", FieldType::Number, Language::French),
    ] {
        t.add_field(name, ty, lang);
    }
    t.set_repetitions("rp", 2);
    let mut rows: Vec<(RecordId, String, String)> = include_str!("fnd_data.tsv")
        .lines()
        .skip(1)
        .filter_map(|l| {
            let c: Vec<&str> = l.split('\t').collect();
            let id: RecordId = c[0].parse().ok()?;
            (id <= 33).then(|| (id, c[1].to_string(), c[2].to_string()))
        })
        .collect();
    rows[5].2 = "500".into();
    rows[12].2 = "600".into();
    for (id, n) in [(52, "7,5"), (53, "7,5"), (54, "1,25")] {
        rows.push((id, String::new(), n.into()));
    }
    for (id, text, n) in rows {
        let (sid, k, r1) = (
            id.to_string(),
            (id % 3).to_string(),
            (100 - id as i64).to_string(),
        );
        t.add_record(
            id,
            &[
                ("t", &text),
                ("tU", &text),
                ("tP", &text),
                ("n", &n),
                ("id", &sid),
                ("k", &k),
                ("rp", &r1),
                ("rp[2]", &sid),
            ],
        );
    }
    t
}

fn sm(op: Operation, field: &str, f: impl FnOnce(&mut Summary)) -> Summary {
    let mut s = Summary::new(op, field);
    f(&mut s);
    s
}

fn plain(op: Operation, field: &str) -> Summary {
    Summary::new(op, field)
}

fn s_rt() -> Summary {
    sm(Operation::Total, "n", |s| s.running = true)
}
fn s_rc() -> Summary {
    sm(Operation::Count, "n", |s| s.running = true)
}
fn s_rr(op: Operation) -> Summary {
    sm(op, "n", |s| {
        s.running = true;
        s.restart = true;
        s.second = Some("k".into());
    })
}
fn s_g3() -> Summary {
    sm(Operation::Fraction, "n", |s| {
        s.variant = true;
        s.second = Some("k".into());
    })
}

fn txt(v: &Value) -> String {
    match v {
        Value::Empty => String::new(),
        // The spec writes a leading 0 that number → text (CAL-02) drops.
        Value::Number(n) => match n.to_text(&Locale::FR_FR) {
            s if s.starts_with(',') => format!("0{s}"),
            s => s,
        },
        Value::Text(t) => t.clone(),
    }
}

fn one(v: Vec<Value>) -> String {
    assert_eq!(v.len(), 1, "{v:?}");
    txt(&v[0])
}

fn keys(spec: &str) -> Vec<SortKey> {
    spec.split_whitespace()
        .map(|f| SortKey::new(f, Order::Ascending))
        .collect()
}

/// The found set sorted by `spec` (field names, ascending), and its keys.
fn sorted(t: &MemTable, spec: &str) -> (Vec<RecordId>, Vec<SortKey>) {
    use fmfind::Table;
    let k = keys(spec);
    let recs = sort(t, &(), &t.records(), &SortSpec::new(k.clone())).unwrap();
    (recs, k)
}

fn at(recs: &[RecordId], id: RecordId) -> usize {
    recs.iter().position(|&r| r == id).unwrap()
}

/// Section results, printed as a summary.
struct Tally(Vec<(&'static str, usize)>);

impl Tally {
    fn check(&mut self, section: &'static str, got: String, want: &str, what: &str) {
        assert_eq!(got, want, "{section}: {what}");
        match self.0.iter_mut().find(|(s, _)| *s == section) {
            Some((_, n)) => *n += 1,
            None => self.0.push((section, 1)),
        }
    }
}

impl Drop for Tally {
    fn drop(&mut self) {
        for (s, n) in &self.0 {
            println!("{s}: {n} passed");
        }
    }
}

#[test]
fn fnd06_vectors() {
    use fmfind::Table;
    let t = sum_file();
    let all = t.records();
    assert_eq!(all.len(), 36);
    let mut y = Tally(Vec::new());
    let unsorted: Vec<SortKey> = Vec::new();

    // §3 S01–S04: over the found set, unsorted.
    let ov = |s: &Summary| over(&t, s, &all);
    y.check(
        "S01",
        one(ov(&plain(Operation::Total, "n"))),
        "2453,75",
        "sTot",
    );
    y.check(
        "S01",
        one(ov(&plain(Operation::Average, "n"))),
        "74,3560606060606061",
        "sAvg",
    );
    y.check("S01", one(ov(&plain(Operation::Count, "n"))), "34", "sCnt");
    y.check(
        "S02",
        one(ov(&plain(Operation::StdDev, "n"))),
        "212,1907771313852654",
        "sSD",
    );
    let sdp = sm(Operation::StdDev, "n", |s| s.variant = true);
    y.check("S02", one(ov(&sdp)), "208,9510330333240937", "sSDP");
    let wb = sm(Operation::Average, "n", |s| {
        s.variant = true;
        s.second = Some("id".into());
    });
    y.check("S03", one(ov(&wb)), "39,6022222222222222", "sWB");
    let pi = sm(Operation::Total, "rp", |s| s.individual = true);
    let v = ov(&pi);
    y.check("S04", txt(&v[0]), "2880", "sPI");
    y.check("S04", txt(&v[1]), "720", "GetRepetition ( sPI ; 2 )");
    y.check(
        "S04",
        one(ov(&plain(Operation::Total, "rp"))),
        "3600",
        "sPT",
    );

    // §3 S05–S06: running values, unsorted.
    let rt = per_record(&t, &s_rt(), &all, &unsorted);
    let rc = per_record(&t, &s_rc(), &all, &unsorted);
    let i4 = at(&all, 4);
    y.check("S05", txt(&rt[i4][0]), "13", "sRT on id 4");
    y.check("S05", txt(&rc[i4][0]), "3", "sRC on id 4");
    let i33 = at(&all, 33);
    y.check("S06", txt(&rt[i33][0]), "2437,5", "sRT on id 33");
    y.check("S06", txt(&rt[i33 - 1][0]), "2437,5", "sRT on id 32");
    y.check("S06", txt(&rc[i33][0]), "31", "sRC on id 33");
    y.check("S06", txt(&rc[i33 - 1][0]), "30", "sRC on id 32");

    // §3 S07–S08: sorted by k.
    let (bk, kk) = sorted(&t, "k");
    let rr = per_record(&t, &s_rr(Operation::Total), &bk, &kk);
    let cr = per_record(&t, &s_rr(Operation::Count), &bk, &kk);
    let i1 = at(&bk, 1);
    y.check("S07", txt(&rr[i1][0]), "", "sRR on id 1");
    y.check("S07", txt(&cr[i1][0]), "0", "sCR on id 1");
    // §2.4: then 10, 10, 22,5…
    let next: Vec<String> = (1..4).map(|d| txt(&rr[i1 + d][0])).collect();
    y.check("S07", next.join(" "), "10 10 22,5", "sRR after id 1");
    let i3 = at(&bk, 3);
    let g3 = per_record(&t, &s_g3(), &bk, &kk);
    y.check("S08", txt(&g3[i3][0]), "0,0012672263583083", "sG3 on id 3");
    let tot = plain(Operation::Total, "n");
    y.check(
        "S08",
        one(summary_by(&t, &tot, &bk, &kk, "k", i3)),
        "1578,25",
        "GetSummary ( sTot ; k )",
    );
    // §2.5: the three k groups.
    let subs: Vec<String> = sub_summaries(&t, &tot, &bk, &kk, "k")
        .unwrap()
        .into_iter()
        .map(|(_, v)| one(v))
        .collect();
    y.check("S08", subs.join(" / "), "1578,25 / 687,5 / 188", "k groups");

    // §3 S09: unsorted.
    let g3u = per_record(&t, &s_g3(), &all, &unsorted);
    y.check("S09", txt(&g3u[i4][0]), "", "sG3");
    y.check(
        "S09",
        one(summary_by(&t, &tot, &all, &unsorted, "k", i4)),
        "",
        "GetSummary ( sTot ; k )",
    );

    // §3 S10–S14: groups by language.
    let cnt = plain(Operation::Count, "n");
    let (bt, kt) = sorted(&t, "t");
    let gs = |recs: &[RecordId], ks: &[SortKey], s: &Summary, by: &str, id| {
        one(summary_by(&t, s, recs, ks, by, at(recs, id)))
    };
    y.check(
        "S10",
        gs(&bt, &kt, &cnt, "t", 4),
        "2",
        "GetSummary ( sCnt ; t ) Marie",
    );
    y.check(
        "S10",
        gs(&bt, &kt, &tot, "t", 4),
        "510",
        "GetSummary ( sTot ; t ) Marie",
    );
    for id in [5, 19, 15] {
        y.check(
            "S11",
            gs(&bt, &kt, &cnt, "t", id),
            "1",
            "marié / Straße / élève",
        );
    }
    let (bu, ku) = sorted(&t, "tU");
    y.check("S12", gs(&bu, &ku, &cnt, "tU", 4), "1", "tU Marie");
    let (bp, kp) = sorted(&t, "tP");
    y.check("S13", gs(&bp, &kp, &cnt, "tP", 6), "2", "tP MARIE");
    y.check(
        "S14",
        gs(&bt, &kt, &cnt, "t", 1),
        "3",
        "GetSummary ( sCnt ; t ) empty",
    );
    y.check(
        "S14",
        gs(&bt, &kt, &tot, "t", 1),
        "16,25",
        "GetSummary ( sTot ; t ) empty",
    );

    // §3 S15: sorted by t only, the restart does not apply.
    let rr_t = per_record(&t, &s_rr(Operation::Total), &bt, &kt);
    let rt_t = per_record(&t, &s_rt(), &bt, &kt);
    y.check(
        "S15",
        format!("{:?}", rr_t == rt_t),
        "true",
        "sRR = running total",
    );
    y.check(
        "S15",
        format!("{:?}", rr_t == rr),
        "false",
        "sRR sorted by t differs from by k",
    );

    // §2.3: the other values over the found set.
    y.check(
        "§2.3",
        one(ov(&plain(Operation::Count, "t"))),
        "31",
        "Count of t",
    );
    y.check(
        "§2.3",
        one(ov(&plain(Operation::Minimum, "n"))),
        "0",
        "Minimum",
    );
    y.check(
        "§2.3",
        one(ov(&plain(Operation::Maximum, "n"))),
        "1000",
        "Maximum",
    );
    let list_t: Vec<String> = all
        .iter()
        .map(|&r| t.value(r, "t"))
        .filter(|v| !v.is_empty())
        .collect();
    y.check(
        "§2.3",
        one(ov(&plain(Operation::List, "t"))),
        &list_t.join("\r"),
        "List of t",
    );
    let list_n = one(ov(&plain(Operation::List, "n")));
    let entries: Vec<&str> = list_n.split('\r').collect();
    y.check(
        "§2.3",
        entries.len().to_string(),
        "34",
        "List of n: entries",
    );
    y.check(
        "§2.3",
        format!("{}", entries.contains(&"1,50") && entries.contains(&"abc")),
        "true",
        "List of n: 1,50 and abc as entered",
    );
    let pc = sm(Operation::Count, "rp", |s| s.individual = true);
    let v = ov(&pc);
    y.check(
        "§2.3",
        format!("{} {}", txt(&v[0]), txt(&v[1])),
        "36 36",
        "sPC",
    );
    // §2.2: a stale second field: a plain total.
    let stale = sm(Operation::Total, "n", |s| s.second = Some("k".into()));
    let v = per_record(&t, &stale, &bk, &kk);
    y.check("§2.2", txt(&v[i1][0]), "2453,75", "Total with a stored k");

    // §2.4: running values and fractions.
    y.check("§2.4", txt(&rt[0][0]), "", "running total before any value");
    y.check(
        "§2.4",
        txt(&rc[0][0]),
        "0",
        "running count before any value",
    );
    let f1 = per_record(&t, &plain(Operation::Fraction, "n"), &all, &unsorted);
    let fr = |id| txt(&f1[at(&all, id)][0]);
    y.check("§2.4", fr(5), "0,0006113092205807", "sF1 on 1,5");
    y.check("§2.4", fr(1), "", "sF1 on empty");
    y.check("§2.4", fr(33), "", "sF1 on abc");
    y.check("§2.4", fr(7), "0", "sF1 on 0");
    // Running total with the restart, sorted by k: the k = 0 group ends
    // at its total and the k = 1 group starts again.
    let last0 = bk.iter().rposition(|r| r % 3 == 0).unwrap();
    y.check(
        "§2.4",
        txt(&rr[last0][0]),
        "1578,25",
        "sRR at the end of k = 0",
    );
    // §2.6: inside a group, creation order.
    y.check(
        "§2.6",
        format!("{:?}", &bk[..4]),
        "[3, 6, 9, 12]",
        "k = 0 group order",
    );

    // §2.5: what makes a group, per language.
    let same =
        |f: &str, a: &str, b: &str| group_key(&t, f, a).unwrap() == group_key(&t, f, b).unwrap();
    for (f, lang) in [("t", "Français"), ("tP", "Par défaut"), ("tU", "Unicode")] {
        let unicode = f == "tU";
        y.check(
            "§2.5",
            format!("{}", same(f, "Marie", "MARIE")),
            &(!unicode).to_string(),
            lang,
        );
        y.check(
            "§2.5",
            format!("{}", same(f, "Marie", "marié")),
            "false",
            lang,
        );
        y.check(
            "§2.5",
            format!("{}", same(f, "élève", "Eleve")),
            "false",
            lang,
        );
        y.check(
            "§2.5",
            format!("{}", same(f, "Straße", "strasse")),
            "false",
            lang,
        );
        y.check("§2.5", format!("{}", same(f, "", "")), "true", lang);
    }
    y.check(
        "§2.5",
        format!("{}", same("t", "Æsop", "aesop")),
        "false",
        "æ not ae",
    );
    y.check(
        "§2.5",
        format!("{}", same("n", "1,5", "1,50")),
        "true",
        "numbers by value",
    );

    // §2.5: nested groups, sorted by k then t.
    let (bkt, kkt) = sorted(&t, "k t");
    let nested = groups(&t, &bkt, &kkt, "t").unwrap();
    let flat = groups(&t, &bt, &kt, "t").unwrap();
    y.check(
        "§2.5",
        format!("{}", nested.len() > flat.len()),
        "true",
        "t groups nested in k",
    );
    // Marie (k = 1) and MARIE (k = 0) are apart inside k.
    y.check(
        "§2.5",
        gs(&bkt, &kkt, &cnt, "t", 4),
        "1",
        "GetSummary ( sCnt ; t ) in k",
    );
}
