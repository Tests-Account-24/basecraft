//! Damaged and malicious files: opening one gives an error or a partly
//! readable file, never a panic, a stack overflow, an endless loop or an
//! allocation out of proportion.
//!
//! [`damaged_files_open_or_fail`] damages synthetic files, seed by seed, at
//! two levels: the bytes of the pages, and the items of the tree, written
//! back as a well-formed tree so that the damage reaches the readers behind
//! the page checks. A longer run:
//! `BASECRAFT_HOSTILE=0..100000 cargo test -p basecraft hostile`; a stack
//! overflow ends the process: the thread's name is the seed.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::collections::BTreeMap;
use std::sync::OnceLock;
use std::time::Duration;

use fmp12::pb::{Field, MsgBuf};
use fmstore::pages::page_count;
use fmstore::tree::{Item, ItemKey, ItemKind, build_items, scan_items};

use super::*;

const PAGE: usize = fmp12::SECTOR;
/// What one file may take (debug build, loaded machine).
const LIMIT: Duration = Duration::from_secs(20);

/// xorshift64*.
struct Rng(u64);

impl Rng {
    fn new(seed: u64) -> Rng {
        Rng(seed.wrapping_add(1).wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1)
    }
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 >> 12;
        self.0 ^= self.0 << 25;
        self.0 ^= self.0 >> 27;
        self.0.wrapping_mul(0x2545_F491_4F6C_DD1D)
    }
    /// 0 … n−1.
    fn below(&mut self, n: usize) -> usize {
        (self.next() >> 16) as usize % n.max(1)
    }
    fn byte(&mut self) -> u8 {
        match self.below(6) {
            0 => 0,
            1 => 0xFF,
            2 => 0x80,
            _ => (self.next() >> 24) as u8,
        }
    }
    /// A number a reader may not expect.
    fn number(&mut self) -> u64 {
        const ODD: [u64; 9] = [
            0,
            1,
            0x7F,
            0xFFFF,
            0x7FFF_FFFF,
            0xFFFF_FFFF,
            0x7FFF_FFFF_FFFF_FFFF,
            u64::MAX,
            1 << 32,
        ];
        match self.below(3) {
            0 => self.below(300) as u64,
            1 => self.next(),
            _ => ODD[self.below(ODD.len())],
        }
    }
    fn float(&mut self) -> f64 {
        const ODD: [f64; 8] = [
            f64::NAN,
            f64::INFINITY,
            f64::NEG_INFINITY,
            1e300,
            -1e9,
            1e9,
            1e-300,
            0.0,
        ];
        match self.below(4) {
            0 => f64::from_bits(self.next()),
            _ => ODD[self.below(ODD.len())],
        }
    }
}

/// A good file and its items, by the first two elements of their keys: a
/// small catalogue is damaged as often as the large theme.
struct Base {
    bytes: Vec<u8>,
    items: Vec<Item>,
    groups: Vec<Vec<usize>>,
}

fn base(bytes: Vec<u8>) -> Base {
    let items = scan_items(&bytes).unwrap();
    let mut groups: BTreeMap<Vec<Vec<u8>>, Vec<usize>> = BTreeMap::new();
    for (i, (k, _)) in items.iter().enumerate() {
        let g = k.full.iter().take(2).cloned().collect();
        groups.entry(g).or_default().push(i);
    }
    Base {
        bytes,
        items,
        groups: groups.into_values().collect(),
    }
}

/// The `vis` fixture (tables, a relationship, a value list, a layout with
/// a portal, a script) with a custom function, a container's picture, a
/// styled value, a long text, an account and two kinds of value lists.
fn rich() -> Vec<u8> {
    use fmp12::schema::DataType;
    use fmp12::schema_edit::{CustomFunctionSpec, FieldSpec};
    let bytes = crate::visual_tests::vis_file();
    let mut file = fmp12::File::from_bytes(bytes).unwrap();
    let mut db = Database::load(&file).unwrap();
    let t = db.tables[0].id;
    let cf = CustomFunctionSpec {
        name: "Twice".into(),
        params: vec!["x".into()],
        formula: "x & x".into(),
        ..Default::default()
    };
    db.add_custom_function(&mut file, &cf).unwrap();
    let mut field = |db: &mut Database, spec: &FieldSpec| db.add_field(&mut file, t, spec).unwrap();
    let png = include_bytes!("../../../assets/icon/basecraft-16.png").to_vec();
    let photo = field(&mut db, &FieldSpec::new("Photo", DataType::Container));
    let note = field(&mut db, &FieldSpec::new("Note", DataType::Text));
    let calc =
        "Let ( [ a = Id * 2 ; b = \"x\" ] ; Case ( a > 1 ; Twice ( b ) ; Date ( 1 ; 2 ; 2003 ) ) )";
    field(
        &mut db,
        &FieldSpec::calculated("Calc", DataType::Text, calc),
    );
    let mut global = FieldSpec::new("G", DataType::Text);
    global.storage.global = true;
    field(&mut db, &global);
    let mut indexed = FieldSpec::new("Indexed", DataType::Text);
    indexed.storage.indexing = fmp12::schema::Indexing::All;
    indexed.validation.calculation = Some("Length ( Self ) < 9".into());
    let indexed = field(&mut db, &indexed);
    db.set_values(
        t,
        0,
        &[(note, "word ".repeat(700)), (indexed, "été".into())],
    );
    db.insert_file(t, 0, photo, 1, "p.png", png);
    file = fmp12::File::from_bytes(db.save(&file).unwrap()).unwrap();
    file.bytes().to_vec()
}

fn bases() -> &'static [Base] {
    static BASES: OnceLock<Vec<Base>> = OnceLock::new();
    BASES.get_or_init(|| {
        vec![
            base(rich()),
            base(include_bytes!("../../fmp12/tests/fixtures/charts.fmp12").to_vec()),
            base(include_bytes!("../../fmp12/tests/fixtures/secure/plain/sec.fmp12").to_vec()),
        ]
    })
}

/// `bytes` with damaged pages: bytes, page headers, whole pages, length.
fn damage_pages(r: &mut Rng, bytes: &mut Vec<u8>) {
    let n = page_count(bytes);
    for _ in 0..1 + r.below(3) {
        let p = r.below(n) * PAGE;
        let kind = r.below(7);
        if p + PAGE > bytes.len() {
            continue;
        }
        match kind {
            0 | 1 => {
                for _ in 0..1 + r.below(8) {
                    let at = p + r.below(PAGE);
                    bytes[at] = r.byte();
                }
            }
            2 => {
                let at = r.below(PAGE);
                let len = r.below(64).min(PAGE - at);
                let v = r.byte();
                bytes[p + at..p + at + len].fill(v);
            }
            // A link, a level or a free count: itself, another page, odd.
            3 | 4 => {
                let v = match r.below(4) {
                    0 => (p / PAGE) as u32,
                    1 => r.number() as u32,
                    _ => r.below(n) as u32,
                };
                match r.below(4) {
                    0 => bytes[p + 4..p + 8].copy_from_slice(&v.to_be_bytes()),
                    1 => bytes[p + 8..p + 12].copy_from_slice(&v.to_be_bytes()),
                    2 => bytes[p + 12..p + 14].copy_from_slice(&(r.below(4) as u16).to_be_bytes()),
                    _ => bytes[p + 14..p + 16].copy_from_slice(&(v as u16).to_be_bytes()),
                }
            }
            // A page over another, or the two swapped.
            5 => {
                let q = r.below(n) * PAGE;
                let (a, b) = (bytes[p..p + PAGE].to_vec(), bytes.get(q..q + PAGE));
                let Some(b) = b.map(<[u8]>::to_vec) else {
                    continue;
                };
                bytes[q..q + PAGE].copy_from_slice(&a);
                if r.below(2) == 0 {
                    bytes[p..p + PAGE].copy_from_slice(&b);
                }
            }
            _ => bytes.truncate(r.below(bytes.len())),
        }
    }
}

/// Damages a message, or one nested in it, with every length around the
/// change kept right.
fn damage_message(r: &mut Rng, m: &mut MsgBuf, deep: usize) {
    let i = r.below(m.0.len());
    let Some((number, field)) = m.0.get_mut(i) else {
        return;
    };
    match (r.below(8), &mut *field) {
        (0, _) => *number = 1 + r.below(40) as u32,
        (1, _) => {
            let f = m.0[i].clone();
            m.0.insert(r.below(m.0.len()), f);
        }
        (2, _) => {
            m.0.remove(i);
        }
        (_, Field::Varint(v)) => *v = r.number(),
        (_, Field::F64(v)) => *v = r.float(),
        (_, Field::F32(v)) => *v = r.float() as f32,
        (_, Field::Bytes(b)) => damage_value(r, b, deep + 1),
    }
}

/// Damages a stored value: as a message when it reads as one.
fn damage_value(r: &mut Rng, v: &mut Vec<u8>, deep: usize) {
    if deep < 8
        && r.below(4) != 0
        && let Some(mut m) = MsgBuf::parse(v).filter(|m| !m.0.is_empty())
    {
        damage_message(r, &mut m, deep);
        *v = m.encode();
        return;
    }
    match r.below(8) {
        0 => v.truncate(r.below(v.len() + 1)),
        1 => v.clear(),
        2 => {
            for _ in 0..1 + r.below(40) {
                v.push(r.byte());
            }
        }
        // A big-endian number somewhere, at a likely place.
        3 | 4 => {
            let at = r.below(v.len()) & !1;
            let n = (r.number() as u32).to_be_bytes();
            for (o, b) in v.iter_mut().skip(at).zip(n) {
                *o = b;
            }
        }
        5 => {
            let at = r.below(v.len());
            let len = 1 + r.below(16);
            let x = r.byte();
            v.iter_mut().skip(at).take(len).for_each(|b| *b = x);
        }
        _ => {
            for _ in 0..1 + r.below(4) {
                let at = r.below(v.len());
                let x = r.byte();
                if let Some(b) = v.get_mut(at) {
                    *b = x;
                }
            }
        }
    }
}

/// The file of `b` with damaged items.
fn damage_items(r: &mut Rng, b: &Base) -> Vec<u8> {
    let mut items = b.items.clone();
    for _ in 0..1 + r.below(4) {
        let g = &b.groups[r.below(b.groups.len())];
        let i = g[r.below(g.len())];
        let other = g[r.below(g.len())];
        match r.below(10) {
            // Another item's value, and another key.
            0 => items[i].1 = b.items[other].1.clone(),
            1 => {
                let full = &mut items[i].0.full;
                let at = r.below(full.len());
                if let Some(k) = full.get_mut(at) {
                    *k = (0..1 + r.below(3)).map(|_| r.byte()).collect();
                }
            }
            2 => {
                items[i].0.full.insert(0, vec![r.byte()]);
            }
            _ if items[i].0.kind == ItemKind::Value => damage_value(r, &mut items[i].1, 0),
            // A marker gone, or a value where a node was.
            _ => {
                items[i].0 = ItemKey::value(items[i].0.full.clone());
                items[i].1 = vec![r.byte(); r.below(12)];
            }
        }
    }
    file_of(&b.bytes, items)
}

/// A well-formed file of `items`, in any order.
fn file_of(page0: &[u8], mut items: Vec<Item>) -> Vec<u8> {
    items.retain(|(k, v)| {
        // What no page can hold (STO-03c).
        (k.kind == ItemKind::Marker || !k.full.is_empty())
            && !(k.full.last().is_some_and(Vec::is_empty))
            && v.len() < 3000
    });
    items.sort_by(|a, b| a.0.cmp(&b.0));
    items.dedup_by(|a, b| a.0 == b.0);
    let header = fmstore::header::Header::from_page(&page0[..PAGE]).unwrap();
    loop {
        match build_items(header.clone(), &items, Default::default()) {
            Ok(b) => return b,
            // Another the page writer refuses.
            Err(fmstore::stream::EncodeError::BadEntry(i)) => drop(items.remove(i)),
            Err(e) => panic!("{e:?}"),
        }
    }
}

fn damaged(seed: u64) -> Vec<u8> {
    let mut r = Rng::new(seed);
    let b = &bases()[[0, 0, 0, 1, 2][r.below(5)]];
    match r.below(4) {
        0 => {
            let mut v = b.bytes.clone();
            damage_pages(&mut r, &mut v);
            v
        }
        _ => damage_items(&mut r, b),
    }
}

/// Damage behind the encryption: the pages of a good file damaged, then
/// encrypted; and an encrypted file damaged as it is on disk.
#[test]
fn damaged_encrypted_files() {
    use fmstore::ear::{Encryption, decrypt, encrypt};
    // One key derivation for all: it is slow on purpose.
    let enc = Encryption::new("test123", "", "id").unwrap();
    let good = encrypt(&bases()[0].bytes, &enc).unwrap();
    assert!(decrypt(&good, &enc).is_ok());
    for seed in 0..40 {
        let mut r = Rng::new(seed);
        let mut plain = bases()[0].bytes.clone();
        damage_pages(&mut r, &mut plain);
        let mut disk = good.clone();
        damage_pages(&mut r, &mut disk);
        let enc = enc.clone();
        let run = move || {
            let _ = fmstore::ear::read_header(&disk);
            for b in [encrypt(&plain, &enc).unwrap_or_default(), disk] {
                if let Ok(b) = decrypt(&b, &enc) {
                    let _ = fmp12::File::from_bytes(b).map(|f| Database::load(&f));
                }
            }
        };
        let bad = guarded(format!("encrypted seed {seed}"), run);
        assert_eq!(bad, None);
    }
}

/// A picture longer than a card's textures draws, made smaller; an icon
/// larger than any screen is left out.
#[test]
fn endless_pictures() {
    let mut png = std::io::Cursor::new(Vec::new());
    image::RgbImage::new(3000, 1)
        .write_to(&mut png, image::ImageFormat::Png)
        .unwrap();
    let png = png.into_inner();
    let mut h = egui_kittest::Harness::new_ui(move |ui| {
        let r = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(50.0, 50.0));
        crate::container::picture(ui.ctx(), ui.painter(), r, &png);
        let far = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1e9, 1e9));
        let svg = fmstore::icons::PLACEHOLDER_SVG.as_bytes();
        crate::svg::paint(ui.ctx(), ui.painter(), far, svg, egui::Color32::RED);
    });
    h.run_steps(1);
}

/// The app's window. A character no font has draws a box, as in the app:
/// `ui_tests::harness_for` panics.
fn window(app: App) -> egui_kittest::Harness<'static, App> {
    egui_kittest::Harness::builder()
        .with_size([1060.0, 900.0])
        .with_accessibility_check(false)
        .allow_missing_glyphs()
        .build_eframe(|_| app)
}

/// A part without end, or a footer that leaves next to no room, previews
/// on a limited number of pages.
#[test]
fn endless_pages() {
    for (part, height) in [
        (4, 1e300),
        (4, f64::INFINITY),
        (6, f64::NAN),
        (6, 817.999_999),
    ] {
        let run = move || {
            let mut app = App::default();
            app.open("x".into(), bases()[0].bytes.clone());
            let d = app.doc.as_mut().unwrap();
            let l = (d.layouts.iter_mut())
                .find(|l| l.parts.iter().any(|p| p.kind == 4))
                .unwrap();
            l.parts.retain(|p| p.kind == 4);
            if part != 4 {
                l.parts.push(l.parts[0].clone());
            }
            let p = l.parts.last_mut().unwrap();
            (p.kind, p.height) = (part, height);
            let id = l.id;
            let i = d.layouts.iter().position(|l| l.id == id).unwrap();
            app.go_to_layout(i);
            app.mode = Some(Mode::Preview);
            window(app).run_steps(2);
        };
        assert_eq!(guarded(format!("part {part}, {height} high"), run), None);
    }
}

/// The damaged files that opened all the same.
static OPENED: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

/// What the app does with an opened file, and the readers it calls later.
/// Then edits and saves it ([`edit_and_save`]). `draw`: the first frames of
/// each layout too.
fn use_file(bytes: Vec<u8>, draw: bool) {
    // `load_path`'s check, and File › Recover.
    fmstore::recover::check(&bytes);
    let o = fmstore::recover::Options::default();
    let _ = fmstore::recover::recover("x.fmp12", &bytes, &o);
    // The encryption fields.
    fmp12::ear::is_encrypted(&bytes);
    let _ = fmstore::ear::read_header(&bytes);
    // Readers of dialogs and menus.
    let _ = fmstore::menus::read_menus(&bytes);
    let _ = fmstore::menus::read_menu_sets(&bytes);
    let _ = fmstore::occurrences::read_sources(&bytes);
    let _ = fmstore::savedfinds::read_finds(&bytes);
    let _ = fmstore::icons::read_icons(&bytes);
    let _ = fmstore::scripts::read_script_tree(&bytes);
    let _ = fmstore::file_options::read_file_options(&bytes);
    let _ = fmstore::themes::read_fonts(&bytes);
    let mut app = App::default();
    app.open("x".into(), bytes);
    let Some(d) = app.doc.as_ref() else {
        return;
    };
    OPENED.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let scripts = app.engine.as_ref().map_or(&[][..], |e| &e.scripts);
    let names = script::text::Names { db: &d.db, scripts };
    for step in scripts.iter().flat_map(|s| &s.steps) {
        script::text::step_text(step, &names);
    }
    for t in &d.db.tables {
        for f in &t.fields {
            for r in 0..t.records.len().min(3) {
                d.db.value(t.id, r, f.id);
            }
            d.db.index_values(t.id, f.id);
        }
        if !t.records.is_empty() {
            d.db.validate(t.id, 0);
            for o in &d.db.occurrences {
                d.db.related(t.id, 0, o.id);
            }
        }
    }
    for l in &d.db.value_lists {
        d.db.value_list_values(l.id);
    }
    if let Some(d) = app.doc.as_mut() {
        edit_and_save(d);
    }
    if !draw {
        return;
    }
    let Some(d) = app.doc.as_ref() else { return };
    let layouts = d.layouts.len().min(6);
    let mut h = window(app);
    h.run_steps(2);
    for i in 0..layouts {
        for mode in [Mode::Browse, Mode::Find, Mode::Preview, Mode::Layout] {
            let app = h.state_mut();
            app.go_to_layout(i);
            app.mode = Some(mode);
            h.run_steps(1);
        }
    }
}

/// Records, layouts and scripts edited and saved, then the copies, then the
/// schema: each is refused, or gives a file that opens. `d` ends as it was
/// but for its records and first layout. How many files were written.
fn edit_and_save(d: &mut Doc) -> usize {
    let written = std::cell::Cell::new(0);
    let opens = |what: &str, bytes: Vec<u8>| -> fmp12::File {
        written.set(written.get() + 1);
        fmp12::File::from_bytes(bytes).unwrap_or_else(|e| panic!("{what}: does not open: {e}"))
    };
    let _ = saved_bytes(d, None).map(|b| opens("unchanged", b));
    let tables: Vec<(u32, Vec<u32>)> = (d.db.tables.iter().take(3))
        .map(|t| (t.id, t.fields.iter().take(8).map(|f| f.id).collect()))
        .collect();
    for (t, fields) in &tables {
        let values: Vec<(u32, String)> = fields.iter().map(|f| (*f, "12 été".into())).collect();
        if d.db.table(*t).is_some_and(|t| !t.records.is_empty()) {
            d.db.set_values(*t, 0, &values);
            d.db.duplicate_record(*t, 0);
        }
        if let Some(r) = d.db.new_record(*t) {
            d.db.set_values(*t, r, &values);
        }
        d.db.delete_records(*t, &[1]);
    }
    let scripts = fmp12::scripts::scripts(&d.file).ok();
    let l = d.db.layouts.iter_mut().find(|l| l.is_layout());
    if let Some(l) = l {
        l.name.push_str(" bis");
        l.width += 10.0;
        if let Some(o) = l.objects.first_mut() {
            o.bounds.left += 1.0;
        }
        l.objects.pop();
    }
    if let Ok(bytes) = saved_bytes(d, scripts.as_deref()) {
        // In place, as File › Save writes it.
        let disk = fmstore::session::MemIo::new(d.file.bytes().to_vec());
        if let Ok(mut s) = fmstore::session::Session::open(disk) {
            let write = |img: &mut Vec<u8>| {
                img.clone_from(&bytes);
                Ok::<_, std::convert::Infallible>(())
            };
            s.commit(write).unwrap();
            opens("in place", s.image().to_vec());
        }
        for kind in [CopyKind::Copy, CopyKind::Compacted, CopyKind::Clone] {
            let _ = copy_bytes(d, &bytes, kind, true).map(|c| opens("copy", c.0));
        }
        let _ = Database::load(&opens("saved", bytes));
    }
    // The schema, on a copy of the file.
    let mut db = d.db.clone();
    let mut file = opens("again", d.file.bytes().to_vec());
    let _ = db.add_table(&mut file, "Another");
    for (t, fields) in &tables {
        let new = fmp12::schema_edit::FieldSpec::new("Another", fmp12::schema::DataType::Text);
        let _ = db.add_field(&mut file, *t, &new);
        if let Some(f) = fields.first() {
            let _ = db.rename_field(&mut file, *t, *f, "Renamed");
        }
        if let Some(f) = fields.last() {
            let _ = db.delete_field(&mut file, *t, *f);
        }
    }
    let _ = db.edit_schema(&mut file, |ed| ed.new_layout(1, "Another"));
    if let Some((t, _)) = tables.last() {
        let _ = db.delete_table(&mut file, *t, true);
    }
    let _ = db.save(&file).map(|b| opens("schema", b));
    written.get()
}

/// Runs `f` on a thread named `name`; what went wrong, if anything did.
fn guarded(name: String, f: impl FnOnce() + Send + 'static) -> Option<String> {
    let (done, wait) = std::sync::mpsc::channel();
    let t = std::thread::Builder::new()
        .name(name.clone())
        // The stack of a program's main thread on Windows is 1 MB, but its
        // frames are several times smaller in release than here.
        .stack_size(4 << 20)
        .spawn(move || {
            f();
            let _ = done.send(());
        })
        .unwrap();
    use std::sync::mpsc::RecvTimeoutError::{Disconnected, Timeout};
    match wait.recv_timeout(LIMIT) {
        Ok(()) => None,
        // A thread cannot be stopped, and this one may be filling the memory.
        Err(Timeout) => {
            eprintln!("{name}: still running after {LIMIT:?}");
            std::process::exit(1);
        }
        Err(Disconnected) => {
            let _ = t.join();
            Some(format!("{name}: panicked"))
        }
    }
}

#[test]
fn damaged_files_open_or_fail() {
    let range = std::env::var("BASECRAFT_HOSTILE").ok().map(|v| {
        let (a, b) = v.split_once("..").expect("BASECRAFT_HOSTILE=from..to");
        (a.parse::<u64>().unwrap(), b.parse::<u64>().unwrap())
    });
    let (from, to) = range.unwrap_or((0, 60));
    // The undamaged files open.
    for b in bases() {
        let mut app = App::default();
        app.open("x".into(), b.bytes.clone());
        assert!(app.doc.is_some(), "{:?}", app.error);
        // Unchanged, edited, in place, three copies, twice the schema's.
        assert_eq!(edit_and_save(app.doc.as_mut().unwrap()), 8);
    }
    let next = std::sync::atomic::AtomicU64::new(from);
    let bad = std::sync::Mutex::new(Vec::new());
    std::thread::scope(|s| {
        for _ in 0..4 {
            s.spawn(|| {
                loop {
                    let seed = next.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                    if seed >= to {
                        break;
                    }
                    let run = move || use_file(damaged(seed), seed % 4 == 0);
                    let r = guarded(format!("seed {seed}"), run);
                    bad.lock().unwrap().extend(r);
                }
            });
        }
    });
    let bad = bad.into_inner().unwrap();
    assert!(bad.is_empty(), "{} files: {bad:#?}", bad.len());
    // Most of the damage gets behind the first checks.
    let opened = OPENED.load(std::sync::atomic::Ordering::Relaxed);
    println!("{opened} of {} opened", to - from);
    assert!(2 * opened > to - from, "{opened} opened");
}
