//! Whole damaged files through the full reader: thousands of variants of a
//! file built here (fixed seed), then hand-made damage. Each gives an error
//! or opens; none panics, hangs or overflows the stack.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::panic::{AssertUnwindSafe, catch_unwind};
use std::time::Duration;

use engine::Database;
use fmp12::File;
use fmp12::layouts::{Bounds, LayoutObject};
use fmp12::schema::DataType;
use fmp12::schema_edit::{Editor, FieldSpec, RelationshipSpec};
use fmp12::scripts::{Calc, Script, Step, StepParams, id};
use fmstore::tree::ItemKey;
use fmstore::update::{Layout as Pages, put};

const PAGE: usize = 4096;

struct NoNames;
impl fmp12::calc::Resolve for NoNames {
    fn occurrences(&self) -> Vec<(u32, String)> {
        vec![]
    }
    fn fields(&self, _: u32) -> Vec<(u32, String)> {
        vec![]
    }
}

/// Tables, a calculation, a relationship, records,
/// a layout with nested objects and a script.
fn sample() -> Vec<u8> {
    let f = File::from_bytes(fmp12::schema_edit::new_file("Shop").unwrap()).unwrap();
    let t = fmp12::schema::tables(&f).unwrap()[0].id;
    let mut ed = Editor::open(&f).unwrap();
    let name = ed
        .add_field(t, &FieldSpec::new("Name", DataType::Text))
        .unwrap();
    let price = ed
        .add_field(t, &FieldSpec::new("Price", DataType::Number))
        .unwrap();
    ed.add_field(
        t,
        &FieldSpec::calculated("Twice", DataType::Number, "Price * 2 + Length ( Name )"),
    )
    .unwrap();
    let (t2, to2, _) = ed.add_table("Lines").unwrap();
    let key = ed
        .add_field(t2, &FieldSpec::new("Key", DataType::Number))
        .unwrap();
    let to1 = ed.occurrence_id("Shop").unwrap();
    ed.add_relationship(&RelationshipSpec::equal(to1, price, to2, key))
        .unwrap();
    let f = f.replaced(ed.finish().unwrap()).unwrap();
    let mut db = Database::load(&f).unwrap();
    for i in 0..40 {
        let r = db.new_record(t).unwrap();
        let v = [
            (name, format!("item {i} {}", "x".repeat(i))),
            (price, i.to_string()),
        ];
        db.set_values(t, r, &v);
        db.new_record(t2).unwrap();
    }
    let f = f.replaced(db.save(&f).unwrap()).unwrap();
    let mut ls = fmp12::layouts::layouts(&f).unwrap();
    let l = ls.iter_mut().find(|l| l.is_layout()).unwrap();
    let first = l.objects.iter().map(|o| o.id).max().unwrap_or(0) + 1;
    let box_at = |k: u64, kind, parent, text: Option<&str>| LayoutObject {
        id: first + k,
        kind,
        parent,
        bounds: Bounds {
            top: 1.0,
            left: 1.0,
            bottom: 90.0 - 20.0 * k as f64,
            right: 90.0 - 20.0 * k as f64,
        },
        text: text.map(Into::into),
        ..Default::default()
    };
    l.objects.extend([
        box_at(0, 8, None, None),
        box_at(1, 8, Some(first), None),
        box_at(2, 2, Some(first + 1), Some("Hello")),
    ]);
    let f = f
        .replaced(fmp12::save::save_layouts(&f, &ls).unwrap())
        .unwrap();
    let tokens = fmp12::calc::compile("1 + 2", 0, &NoNames).unwrap().tokens;
    let mut step = Step::new(id::SET_VARIABLE);
    step.params = StepParams::SetVariable {
        name: "$x".into(),
        value: Some(Calc(tokens)),
        repetition: None,
    };
    let script = Script {
        id: 1,
        name: "Go".into(),
        options: 0,
        steps: vec![step],
    };
    fmp12::scripts_save::save_scripts(&f, &[script]).unwrap()
}

/// Everything the app reads when it opens and shows a file, then a `save`.
fn exercise(bytes: Vec<u8>, save: bool) {
    let _ = fmstore::recover::check(&bytes);
    let _ = fmstore::session::Session::open(fmstore::session::MemIo::new(bytes.clone()));
    let Ok(f) = File::from_bytes(bytes) else {
        return;
    };
    for l in fmp12::layouts::layouts(&f).unwrap_or_default() {
        for o in &l.objects {
            l.absolute(o);
        }
    }
    let _ = fmp12::scripts::scripts(&f);
    let _ = fmp12::triggers::triggers(&f);
    let _ = fmp12::security::accounts(&f);
    let Ok(mut db) = Database::load(&f) else {
        return;
    };
    let fields: Vec<(u32, usize, Vec<u32>)> = db
        .tables
        .iter()
        .map(|t| {
            let ids = t.fields.iter().map(|f| f.id).collect();
            (t.id, t.records.len().min(3), ids)
        })
        .collect();
    for (t, n, ids) in fields {
        for (r, &f) in (0..n).flat_map(|r| ids.iter().map(move |f| (r, f))) {
            db.value(t, r, f);
        }
        db.new_record(t);
    }
    if save {
        let _ = db.save(&f);
    }
}

/// xorshift, as `fmstore/tests/common`.
struct Rng(u64);

impl Rng {
    fn below(&mut self, n: usize) -> usize {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 % n as u64) as usize
    }
}

/// Variant `n` of `good`: the damage kinds in turn.
fn damage(good: &[u8], n: u64) -> Vec<u8> {
    let mut r = Rng(0x9E37_79B9_7F4A_7C15 ^ n.wrapping_mul(0x2545_F491_4F6C_DD1D));
    r.below(2);
    let mut f = good.to_vec();
    let pages = f.len() / PAGE;
    // An offset in the data of a page, not in its free end.
    let in_data = |r: &mut Rng| {
        let p = 1 + r.below(pages - 1);
        let free = usize::from(u16::from_be_bytes([
            good[p * PAGE + 14],
            good[p * PAGE + 15],
        ]));
        p * PAGE + 20 + r.below((PAGE - 20).saturating_sub(free).max(1))
    };
    match n % 8 {
        0..=3 => {
            for _ in 0..1 + r.below(3) {
                let at = in_data(&mut r);
                f[at] = match r.below(4) {
                    0 => 0,
                    1 => 0xFF,
                    2 => f[at] ^ (1 << r.below(8)),
                    _ => r.below(256) as u8,
                };
            }
        }
        // A page header: links, kind, free count.
        4 => {
            let at = r.below(pages) * PAGE + r.below(20);
            f[at] = r.below(256) as u8;
        }
        // A link or a child page number changed.
        5 => {
            let at = in_data(&mut r).min(f.len() - 4);
            f[at..at + 4].copy_from_slice(&(r.below(pages + 2) as u32).to_be_bytes());
        }
        6 => f.truncate(r.below(f.len())),
        _ => {
            let (a, b) = (r.below(pages) * PAGE, (1 + r.below(pages - 1)) * PAGE);
            match r.below(2) {
                0 => f[b..b + PAGE].fill(0),
                _ => f.copy_within(a..a + PAGE, b),
            }
        }
    }
    f
}

/// Runs `jobs` on another thread, and fails on a panic or when one variant
/// takes over 20 seconds. Saving takes most of the time: one numbered
/// variant in `saved` is.
fn run(jobs: Vec<(String, Vec<u8>)>, saved: u64) {
    let (send, done) = std::sync::mpsc::channel();
    let names: Vec<String> = jobs.iter().map(|j| j.0.clone()).collect();
    std::thread::spawn(move || {
        for (n, bytes) in jobs {
            let save = n.parse::<u64>().map_or(true, |n| n % saved == 0);
            let r = catch_unwind(AssertUnwindSafe(|| exercise(bytes, save)));
            if send.send(r.is_ok()).is_err() {
                return;
            }
        }
    });
    let bad: Vec<String> = names
        .into_iter()
        .filter(|n| match done.recv_timeout(Duration::from_secs(20)) {
            Ok(ok) => !ok,
            Err(_) => panic!("{n}: no end"),
        })
        .collect();
    assert!(bad.is_empty(), "panicked: {bad:?}");
}

/// `DAMAGED_FROM` and `DAMAGED_COUNT` widen the search.
#[test]
fn mutations_never_panic_or_hang() {
    let var = |n: &str| std::env::var(n).ok().and_then(|v| v.parse::<u64>().ok());
    let (from, count) = (
        var("DAMAGED_FROM").unwrap_or(0),
        var("DAMAGED_COUNT").unwrap_or(2000),
    );
    let good = sample();
    let start = std::time::Instant::now();
    std::thread::scope(|s| {
        for k in 0..4 {
            let good = &good;
            s.spawn(move || {
                for chunk in (from..from + count)
                    .filter(|n| n / 8 % 4 == k)
                    .collect::<Vec<_>>()
                    .chunks(64)
                {
                    let one = |n: &u64| (n.to_string(), damage(good, *n));
                    run(
                        chunk.iter().map(one).collect(),
                        if count == 1 { 1 } else { 5 },
                    );
                }
            });
        }
    });
    println!("{count} variants in {:?}", start.elapsed());
}

/// `value` put at `path` / `key`.
fn with(file: &[u8], path: &[&[u8]], value: &[u8]) -> Vec<u8> {
    let mut f = file.to_vec();
    let key = ItemKey::value(path.iter().map(|k| k.to_vec()).collect());
    put(&mut f, key, value.to_vec(), Pages::default()).unwrap();
    f
}

#[test]
fn hand_made_damage() {
    let good = sample();
    // The privilege flags (key 0A) of a set, empty.
    let flags = with(&good, &[&[23], &[2], &[5], &[1], &[0x0A]], &[]);
    // A group that holds itself, and two that hold each other.
    let f = File::from_bytes(good.clone()).unwrap();
    let ls = fmp12::layouts::layouts(&f).unwrap();
    let l = ls.iter().find(|l| l.objects.len() >= 3).unwrap();
    let ids: Vec<u64> = {
        let nested = l.objects.iter().find(|o| o.kind == 2 && o.parent.is_some());
        let inner = nested.unwrap().parent.unwrap();
        let outer = l.objects.iter().find(|o| o.id == inner).unwrap().parent;
        vec![inner, outer.unwrap()]
    };
    let cycle = |list: &[(u64, u64)]| {
        use fmstore::layouts::{Block, Value};
        let mut block = fmstore::layouts::read_objects(&good, l.id).unwrap().block;
        let items = fmstore::tree::scan_items(&good).unwrap();
        let (key, _) = items.iter().find(|i| i.1 == block.encode()).unwrap();
        for (_, v) in block.0.iter_mut().filter(|(n, _)| *n == 2) {
            let Value::Bytes(b) = v else { continue };
            let mut o = Block::decode(b).unwrap();
            for &(id, child) in list {
                if o.0.contains(&(2, Value::Int(id))) {
                    o.0.retain(|(n, _)| *n != 6);
                    o.0.push((6, Value::Int(child)));
                }
            }
            *b = o.encode();
        }
        let mut b = good.clone();
        put(&mut b, key.clone(), block.encode(), Pages::default()).unwrap();
        let ls = fmp12::layouts::layouts(&File::from_bytes(b.clone()).unwrap()).unwrap();
        let l = ls.iter().find(|x| x.id == l.id).unwrap();
        // One link of the cycle is cut; the group stays on the layout.
        assert!(l.objects.iter().any(|o| o.id == list[0].0));
        b
    };
    let own = cycle(&[(ids[1], ids[1])]);
    let two = cycle(&[(ids[1], ids[0]), (ids[0], ids[1])]);
    // 120 groups one in the other by their places, no list of children; and
    // a portal of endless rows.
    let deep = {
        use fmstore::layouts::{Block, Value};
        let block = fmstore::layouts::read_objects(&good, l.id).unwrap().block;
        let items = fmstore::tree::scan_items(&good).unwrap();
        let (key, _) = items.iter().find(|i| i.1 == block.encode()).unwrap();
        let mut o: Vec<_> = (1..=120)
            .map(|id| Block(vec![(1, Value::Int(8)), (2, Value::Int(id))]))
            .collect();
        let rows = Block(vec![(2, Value::Int(1)), (6, Value::Float(f64::INFINITY))]);
        o.push(Block(vec![
            (1, Value::Int(9)),
            (2, Value::Int(200)),
            (15, Value::Bytes(rows.encode())),
        ]));
        let o = o.iter().map(|o| (2, Value::Bytes(o.encode()))).collect();
        let mut b = good.clone();
        put(&mut b, key.clone(), Block(o).encode(), Pages::default()).unwrap();
        let ls = fmp12::layouts::layouts(&File::from_bytes(b.clone()).unwrap()).unwrap();
        let l = ls.iter().find(|x| x.id == l.id).unwrap();
        let up = |o: &&LayoutObject| l.objects.iter().find(|p| Some(p.id) == o.parent);
        for o in &l.objects {
            let above = std::iter::successors(Some(o), up).count();
            assert!(above <= 102, "{above}");
        }
        let portal = l.objects.iter().find_map(|o| o.portal).unwrap();
        assert!(portal.1 <= 10_000, "{portal:?}");
        b
    };
    // A calculation of 60 000 repetitions, all with a value.
    let mut ed = Editor::open(&f).unwrap();
    let t = ed.table_id("Shop").unwrap();
    let mut spec = FieldSpec::calculated("Many", DataType::Number, "1");
    spec.storage.repetitions = 60_000;
    ed.add_field(t, &spec).unwrap();
    let many = ed.finish().unwrap();
    run(
        vec![
            ("many".into(), many),
            ("flags".into(), flags),
            ("own".into(), own),
            ("deep".into(), deep),
            ("two".into(), two),
            ("good".into(), good),
        ],
        1,
    );
}

/// Pages made to decode to megabytes each (deep paths, tiny items) are
/// refused with a message that says so.
#[test]
fn pages_that_expand_without_measure() {
    let mut f = sample();
    let data = [[0x20, 1].repeat(64), vec![0x80; 3900]].concat();
    // The opening checks read the lowest leaf: such a file is « damaged ».
    let lowest = fmstore::tree::lowest_leaf(&f).unwrap() as usize;
    for p in (2..f.len() / PAGE).filter(|p| *p != lowest) {
        let page = &mut f[p * PAGE..(p + 1) * PAGE];
        if page[12..14] == [0, 0] {
            page[14..16].copy_from_slice(&((PAGE - 20 - data.len()) as u16).to_be_bytes());
            page[20..].fill(0);
            page[20..20 + data.len()].copy_from_slice(&data);
        }
    }
    let e = File::from_bytes(f).and_then(|f| fmp12::write::entries(&f));
    let e = e.unwrap_err().to_string();
    assert!(e.contains("far more data than a FileMaker page"), "{e}");
}

/// A file of `leaves` leaves, each just under the limit of one page: 15
/// nodes deep, 14 of them with long names, then values of two bytes.
fn dense(leaves: u32) -> Vec<u8> {
    let page = |next: u32, prev: u32, kind: u16, data: &[u8]| {
        let mut p = [[0; 4], next.to_be_bytes(), prev.to_be_bytes()].concat();
        p.extend(kind.to_be_bytes());
        p.extend(((PAGE - 20 - data.len()) as u16).to_be_bytes());
        p.extend(1u32.to_be_bytes());
        p.extend(data);
        p.resize(PAGE, 0);
        p
    };
    // Children by their first key's rank; the first without a key.
    let index = |children: &mut dyn Iterator<Item = (u32, u32)>| {
        let (_, first) = children.next().unwrap();
        let mut d = [&[0x1B, 0, 1][..], &first.to_be_bytes()].concat();
        for (rank, p) in children {
            d.extend([0x28, (rank >> 8) as u8, rank as u8, 0xC3, 1]);
            d.extend(p.to_be_bytes());
        }
        d
    };
    let deep = [&[0x38, 125][..], &[7; 125]].concat().repeat(14);
    let small: Vec<u8> = (0..1000).flat_map(|i| [0, (i / 4) as u8]).collect();
    const EACH: u32 = 400;
    let tops = leaves.div_ceil(EACH);
    let mut f = sample()[..PAGE].to_vec();
    let root = index(&mut (0..tops).map(|t| (t * EACH, 2 + leaves + t)));
    f.extend(page(0, 1 + leaves + tops, 2, &root));
    for r in 0..leaves {
        let up = if r + 1 < leaves { r + 3 } else { 0 };
        let down = if r > 0 { r + 1 } else { 0 };
        let rank = [0x28, (r >> 8) as u8, r as u8];
        f.extend(page(down, up, 0, &[&rank[..], &deep, &small].concat()));
    }
    for t in 0..tops {
        let up = if t + 1 < tops { 3 + leaves + t } else { 0 };
        let down = if t > 0 { 1 + leaves + t } else { 0 };
        let ranks = t * EACH..leaves.min((t + 1) * EACH);
        f.extend(page(down, up, 1, &index(&mut ranks.map(|r| (r, r + 2)))));
    }
    f
}

/// A file made only of the densest pages: each passes, the whole is
/// refused before it takes a thousand times its size in memory.
#[test]
fn files_that_expand_without_measure() {
    let expands = |e: String| assert!(e.contains("the file expands to far more data"), "{e}");
    let small = dense(4);
    assert_eq!(fmstore::tree::scan_items(&small).unwrap().len(), 4000);
    let f = dense(200);
    expands(fmstore::tree::scan_items(&f).unwrap_err().to_string());
    expands(fmstore::tree::scan_under(&f, &[]).unwrap_err().to_string());
    let file = File::from_bytes(f.clone()).unwrap();
    expands(fmp12::write::entries(&file).unwrap_err().to_string());
    let all = fmp12::write::entries_where(&file, |_, _| true);
    expands(all.unwrap_err().to_string());
    // Recover keeps the pages that fit, and says that it left some out.
    let o = fmstore::recover::Options::default();
    let (out, report) = fmstore::recover::recover("f.fmp12", &f, &o).unwrap();
    assert!(report.pages > 0 && report.skipped.structure > 0);
    assert_eq!(report.pages + report.skipped.total(), 200);
    assert!(!fmstore::tree::scan_items(&out).unwrap().is_empty());
}

/// A chain of 15 000 terms, or nesting without end, is refused rather than
/// overflow the stack; 1 900 terms still evaluate.
#[test]
fn endless_formulas() {
    let sum = |n: usize| vec!["1"; n].join("+");
    for (src, want) in [
        (sum(1_900), Some("1900")),
        (sum(15_000), None),
        ("(".repeat(30_000), None),
        (format!("{}1", "-".repeat(30_000)), None),
    ] {
        // The debug build's frames are large; 2 MB as any thread has.
        let r = std::thread::spawn(move || {
            calc::evaluate(&src, &mut calc::MemoryContext::default()).map(|v| v.to_text())
        });
        assert_eq!(r.join().unwrap().ok().as_deref(), want);
    }
}

/// What a file shows: its records, layouts and scripts; the first error.
fn shown(bytes: &[u8]) -> Result<(String, Database, File), String> {
    let e = |e: fmp12::Error| e.to_string();
    let f = File::from_bytes(bytes.to_vec()).map_err(e)?;
    let db = Database::load(&f).map_err(e)?;
    let mut all = String::new();
    for t in &db.tables {
        for r in &t.records {
            all += &format!(
                "{} {} {:?}
",
                t.id, r.id, r.values
            );
        }
    }
    all += &format!("{:?}", fmp12::layouts::layouts(&f).map_err(e)?);
    all += &format!("{:?}", fmp12::scripts::scripts(&f).map_err(e)?);
    Ok((all, db, f))
}

/// STO-02 §2.5: a leaf of zeros or with a wrong free count, and links that
/// lead anywhere: the file shows all it holds, or is not opened, with an
/// error that says to use Recover.
#[test]
fn a_damaged_leaf_is_said_and_links_hide_nothing() {
    // Scripts over many leaves.
    let f = File::from_bytes(sample()).unwrap();
    let one = fmp12::scripts::scripts(&f).unwrap().remove(0);
    let many: Vec<Script> = (1..=60)
        .map(|id| Script {
            id,
            name: format!("Go {id}"),
            steps: vec![one.steps[0].clone(); 10],
            ..one.clone()
        })
        .collect();
    let good = fmp12::scripts_save::save_scripts(&f, &many).unwrap();
    let (all, ..) = shown(&good).unwrap();
    let leaves = fmstore::tree::leaf_starts(&good).unwrap();
    let n = good.len() / PAGE;
    for &(_, p) in &leaves {
        let at = p as usize * PAGE;
        for to in [0, 1, p as usize, n / 2, n + 7] {
            for link in [4, 8] {
                let mut f = good.clone();
                f[at + link..at + link + 4].copy_from_slice(&(to as u32).to_be_bytes());
                let got = shown(&f).unwrap_or_else(|e| panic!("page {p}, link {link}, {to}: {e}"));
                assert!(got.0 == all, "page {p}, link {link}, {to}");
            }
        }
        let mut zeroed = good.clone();
        zeroed[at..at + PAGE].fill(0);
        let mut empty = good.clone();
        empty[at + 14..at + 16].copy_from_slice(&4076u16.to_be_bytes());
        for f in [zeroed, empty] {
            // At opening: the app takes scripts it cannot read for none.
            let f = File::from_bytes(f).and_then(|f| Database::load(&f));
            let e = f
                .err()
                .unwrap_or_else(|| panic!("page {p}: less without a word"));
            assert!(e.to_string().contains("use Recover"), "page {p}: {e}");
        }
    }
}

/// A leaf the index does not name (a commit cut by a crash, damage): Recover
/// reads it, and a save in place keeps it as it is.
#[test]
fn a_leaf_out_of_the_index_is_never_erased() {
    let good = sample();
    let (all, ..) = shown(&good).unwrap();
    let root = fmstore::pages::Page::at(&good, 1).unwrap();
    assert_eq!(root.kind(), 1);
    let entries = fmstore::tree::index_entries(&root).unwrap();
    let mut saved = 0;
    for gone in 1..entries.len() {
        let page = entries[gone].child;
        let mut kept: Vec<_> = entries.iter().map(|e| (e.start.clone(), e.child)).collect();
        kept.remove(gone);
        let data = fmstore::tree::encode_entries(&kept).unwrap();
        let mut f = good.clone();
        f[PAGE + 14..PAGE + 16].copy_from_slice(&((PAGE - 20 - data.len()) as u16).to_be_bytes());
        f[PAGE + 20..2 * PAGE].fill(0);
        f[PAGE + 20..PAGE + 20 + data.len()].copy_from_slice(&data);
        let o = fmstore::recover::Options::default();
        let (out, _) = fmstore::recover::recover("f.fmp12", &f, &o).unwrap();
        assert!(shown(&out).unwrap().0 == all, "page {page}: recovered");
        let there = |f: &[u8]| {
            let data = &good[page as usize * PAGE + 20..][..PAGE - 20];
            f.chunks(PAGE).any(|p| p[20..] == *data)
        };
        // Any writer of `fmstore`, and one that frees the pages it added.
        let k = |i: u8| ItemKey::value(vec![vec![2], vec![0x77, i]]);
        let mut b = f.clone();
        for i in 0..40 {
            put(&mut b, k(i), vec![1; 1000], Pages::default()).unwrap();
        }
        assert!(there(&b), "page {page}: {}", b.len());
        b.extend_from_within(page as usize * PAGE..(page as usize + 1) * PAGE);
        b[page as usize * PAGE..(page as usize + 1) * PAGE].fill(0);
        for i in 0..40 {
            fmstore::update::delete(&mut b, &k(i), Pages::default()).unwrap();
        }
        assert!(b.len() < f.len() + 5 * PAGE && there(&b), "page {page}");
        // It may hold what every reading needs.
        let Ok((_, mut db, file)) = shown(&f) else {
            continue;
        };
        let t = db.tables[0].id;
        let name = db.tables[0].fields.iter().find(|x| x.name == "Name");
        let Some(name) = name.map(|x| x.id) else {
            continue;
        };
        let r = db.new_record(t).unwrap();
        db.set_values(t, r, &[(name, "new".into())]);
        // The records are saved, unless what the save needs is missing.
        if let Ok(b) = db.save(&file) {
            saved += 1;
            assert!(there(&b), "page {page}: erased");
        }
    }
    assert!(saved > 0);
}

/// REC-D1 R7, R8: a file whose page 1 is filled with zeros is refused at
/// opening, and Recover rebuilds it from its data pages, page 1 counting
/// as one left out. The other ways to recover still refuse it.
#[test]
fn recover_rebuilds_a_file_without_its_page_1() {
    use fmp12::schema::DataType;
    use fmp12::schema_edit::FieldSpec;
    use fmstore::recover::{Mode, Options, recover};
    let mut file = fmp12::File::from_bytes(fmp12::schema_edit::new_file("A").unwrap()).unwrap();
    let mut db = engine::Database::load(&file).unwrap();
    let t = db.tables[0].id;
    let spec = FieldSpec::new("Name", DataType::Text);
    let name = db.add_field(&mut file, t, &spec).unwrap();
    for i in 0..300 {
        let r = db.new_record(t).unwrap();
        db.set_values(t, r, &[(name, format!("record {i}"))]);
    }
    let whole = db.save(&file).unwrap();
    let mut f = whole.clone();
    f[4096..8192].fill(0);
    let before = f.clone();
    assert!(fmp12::File::from_bytes(f.clone()).is_err());
    let (out, report) = recover("f.fmp12", &f, &Options::default()).unwrap();
    assert_eq!(f, before);
    assert_eq!(report.skipped.zero_header, 1);
    assert!(report.lines.iter().any(|l| l.code == 8451));
    let rows = |bytes: Vec<u8>| {
        let db = engine::Database::load(&fmp12::File::from_bytes(bytes).unwrap()).unwrap();
        let t = &db.tables[0];
        let all = t.records.iter().map(|r| (r.id, r.values.clone()));
        all.collect::<Vec<_>>()
    };
    assert_eq!(rows(out), rows(whole));
    for mode in [Mode::AsIs, Mode::Logical] {
        let o = Options {
            mode,
            ..Options::default()
        };
        assert!(recover("f.fmp12", &f, &o).is_err());
    }
    // Page 0 is still needed.
    f[..4096].fill(0);
    assert!(recover("f.fmp12", &f, &Options::default()).is_err());
}
