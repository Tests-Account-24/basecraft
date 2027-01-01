//! Data file steps, PDF documents, Go to List of Records, Configure
//! Persistent Data: what FileMaker 26 returned for the same steps
//! (`tools/oracle/datafiles`, FORMAT.md §8), on a temporary folder.

use super::*;
use crate::datafiles::*;
use crate::files::{Disk, encode_path_list};

pub(super) struct FileHost {
    pub(super) h: TestHost,
    pub(super) disk: Disk,
    pub(super) asked: Vec<String>,
    pub(super) ui: Vec<UiRequest>,
    /// [`Host::file_bytes`].
    pub(super) file: Option<Vec<u8>>,
    /// Save a Copy as cannot write.
    pub(super) fail_copies: bool,
    /// [`Host::save_file`].
    pub(super) saved: Vec<(String, Vec<u8>)>,
}

impl Host for FileHost {
    fn db(&mut self) -> &mut Database {
        &mut self.h.db
    }
    fn window(&mut self) -> &mut Window {
        &mut self.h.win
    }
    fn error_alerts(&mut self, s: &Step, code: u32, text: Option<&str>) -> Vec<Dialog> {
        self.h.error_alerts(s, code, text)
    }
    fn save_external(&mut self) -> Result<(), (u32, String)> {
        self.h.save_external()
    }
    fn file_stat(&mut self, path: &str) -> Result<Option<crate::FileStat>, u32> {
        self.disk.stat(path)
    }
    fn file_read(&mut self, path: &str) -> Result<Vec<u8>, u32> {
        self.disk.read(path)
    }
    fn database_folder(&mut self) -> Option<std::path::PathBuf> {
        self.disk.folder.clone()
    }
    fn folder_source(
        &mut self,
        path: &str,
        o: fmstore::textio::FolderOptions,
    ) -> Result<engine::import::FolderSource, u32> {
        self.disk.folder(path, o)
    }
    fn file_target(&mut self, path: &str, folders: bool) -> Result<std::path::PathBuf, u32> {
        self.disk.target(path, folders)
    }
    fn file_write(&mut self, path: &str, data: &[u8], folders: bool) -> Result<(), u32> {
        self.disk.write(path, data, folders)
    }
    fn file_write_at(&mut self, path: &str, pos: usize, data: &[u8]) -> Result<(), u32> {
        self.disk.write_at(path, pos, data)
    }
    fn file_delete(&mut self, path: &str) -> Result<(), u32> {
        self.disk.delete(path)
    }
    fn file_rename(&mut self, from: &str, to: &str) -> Result<(), u32> {
        self.disk.rename(from, to)
    }
    fn file_confirm(&mut self, path: &str) {
        self.asked.push(path.to_string());
        self.disk.confirm(path);
    }
    fn save_file(&mut self, name: &str, data: &[u8]) -> bool {
        self.saved.push((name.into(), data.into()));
        true
    }
    fn file_bytes(&mut self) -> Option<Vec<u8>> {
        self.file.clone()
    }
    fn save_addon(&mut self, _: &[u8]) -> Result<(), (u32, Option<String>)> {
        Err((100, Some("« absent » (Introuvable)".into())))
    }
    fn ui(&mut self, r: &UiRequest) -> Answer {
        self.ui.push(r.clone());
        match r {
            UiRequest::SaveCopy { .. } if self.fail_copies => Answer::Error(800),
            UiRequest::Index { .. } | UiRequest::FolderPath { .. } => Answer::Cancel,
            _ => Answer::Continue,
        }
    }
}

/// A fresh folder under the system's temporary folder.
pub(super) fn folder(name: &str) -> std::path::PathBuf {
    let d = std::env::temp_dir().join(format!("basecraft-df-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}

pub(super) fn host(name: &str) -> FileHost {
    FileHost {
        h: TestHost::new(PEOPLE),
        disk: Disk {
            folder: Some(folder(name)),
            confirmed: Vec::new(),
            open: Vec::new(),
        },
        asked: Vec::new(),
        ui: Vec::new(),
        file: None,
        fail_copies: false,
        saved: Vec::new(),
    }
}

pub(super) fn compile(src: &str) -> Calc {
    text::Names {
        db: &TestHost::new(PEOPLE).db,
        scripts: &[],
    }
    .compile(src)
    .unwrap()
}

/// A step as FileMaker 26 stores it: option bits, bytes 22–23, a path
/// list (`[128]` key 130, option 0x20), a target variable (`[160]`) and
/// calculations at `[128 + i]`.
pub(super) fn st(
    id: u16,
    opt: u32,
    arg: u16,
    path: Option<&str>,
    target: Option<&str>,
    calcs: &[&str],
) -> Step {
    let mut raw = vec![0u8; 28];
    let mut p = fmp12::scripts::RawParams::default();
    let mut options = opt;
    if let Some(path) = path {
        p.kv.insert((vec![128], 130), encode_path_list(&[path]));
        options |= 0x20;
    }
    if let Some(t) = target {
        p.kv.insert((vec![160], 1), t.bytes().map(|c| c ^ 0x5A).collect());
        raw[6..9].copy_from_slice(&[2, 1, 0]);
        raw[12..15].copy_from_slice(&[2, 1, 0x20]);
        raw[18..20].copy_from_slice(&[0, 1]);
        options |= 0x5;
    }
    for (i, c) in calcs.iter().enumerate() {
        if !c.is_empty() {
            p.kv.insert((vec![128 + i as u32, 5], 5), compile(c).0);
        }
    }
    Step {
        id,
        enabled: true,
        breakpoint: false,
        options,
        arg,
        raw,
        raw_params: p,
        params: StepParams::Other,
    }
}

/// Runs one step; its error.
pub(super) fn run(e: &mut Engine, h: &mut FileHost, s: Step) -> u32 {
    e.run_step(h, &s).last_error
}

pub(super) fn g(e: &Engine, name: &str) -> String {
    e.session
        .globals
        .get(&(name.to_lowercase(), 1))
        .map(|v| v.to_text())
        .unwrap_or_default()
}

#[test]
fn data_files_as_filemaker() {
    let mut h = host("seq");
    let mut e = Engine::new(Vec::new());
    let f = "file:bc.txt";
    // Missing file: Get File Exists 0, Get File Size and Open 100.
    assert_eq!(
        run(
            &mut e,
            &mut h,
            st(GET_FILE_EXISTS, 0, 0, Some(f), Some("$$x"), &[])
        ),
        0
    );
    assert_eq!(g(&e, "$$x"), "0");
    assert_eq!(
        run(
            &mut e,
            &mut h,
            st(GET_FILE_SIZE, 0, 0, Some(f), Some("$$x"), &[])
        ),
        100
    );
    assert_eq!(
        run(
            &mut e,
            &mut h,
            st(OPEN_DATA_FILE, 0, 0, Some(f), Some("$$id"), &[])
        ),
        100
    );
    assert_eq!(
        run(
            &mut e,
            &mut h,
            st(CREATE_DATA_FILE, 0, 0, Some(f), None, &[])
        ),
        0
    );
    assert_eq!(
        run(
            &mut e,
            &mut h,
            st(GET_FILE_EXISTS, 0, 0, Some(f), Some("$$x"), &[])
        ),
        0
    );
    assert_eq!(g(&e, "$$x"), "1");
    assert_eq!(
        run(
            &mut e,
            &mut h,
            st(OPEN_DATA_FILE, 0, 0, Some(f), Some("$$id"), &[])
        ),
        0
    );
    assert_eq!(g(&e, "$$id"), "1");
    // Already open: 300.
    assert_eq!(
        run(
            &mut e,
            &mut h,
            st(OPEN_DATA_FILE, 0, 0, Some(f), Some("$$id2"), &[])
        ),
        300
    );
    let pos = |e: &mut Engine, h: &mut FileHost| {
        let s = st(
            GET_DATA_FILE_POSITION,
            0x4000,
            0,
            None,
            Some("$$pos"),
            &["$$id"],
        );
        assert_eq!(run(e, h, s), 0);
        g(e, "$$pos")
    };
    // Written in place, not swapped in: no temporary file is needed.
    let tmp = h.disk.folder.as_ref().unwrap().join("bc.txt.basecraft-tmp");
    std::fs::create_dir(&tmp).unwrap();
    // Write UTF-8 "héllo" + line feed: 7 bytes; UTF-16 "ab": 4 more.
    e.session
        .globals
        .insert(("$$d".into(), 1), Value::text("héllo"));
    assert_eq!(
        run(
            &mut e,
            &mut h,
            st(WRITE_DATA_FILE, 0x4200, 2, None, Some("$$d"), &["$$id"])
        ),
        0
    );
    assert_eq!(pos(&mut e, &mut h), "7");
    e.session
        .globals
        .insert(("$$d".into(), 1), Value::text("ab"));
    assert_eq!(
        run(
            &mut e,
            &mut h,
            st(WRITE_DATA_FILE, 0x4000, 1, None, Some("$$d"), &["$$id"])
        ),
        0
    );
    assert_eq!(pos(&mut e, &mut h), "11");
    assert_eq!(
        run(
            &mut e,
            &mut h,
            st(CLOSE_DATA_FILE, 0x4000, 0, None, None, &["$$id"])
        ),
        0
    );
    assert_eq!(
        run(
            &mut e,
            &mut h,
            st(GET_FILE_SIZE, 0, 0, Some(f), Some("$$x"), &[])
        ),
        0
    );
    assert_eq!(g(&e, "$$x"), "11");
    let disk = std::fs::read(h.disk.folder.as_ref().unwrap().join("bc.txt")).unwrap();
    assert_eq!(disk, b"h\xc3\xa9llo\na\0b\0");
    // A new file id; closing twice, unknown ids: 100.
    assert_eq!(
        run(
            &mut e,
            &mut h,
            st(CLOSE_DATA_FILE, 0x4000, 0, None, None, &["$$id"])
        ),
        100
    );
    assert_eq!(
        run(
            &mut e,
            &mut h,
            st(OPEN_DATA_FILE, 0, 0, Some(f), Some("$$id"), &[])
        ),
        0
    );
    assert_eq!(g(&e, "$$id"), "2");
    // Overwrite "abcdefghij", then positions and counts (sem5).
    std::fs::write(
        h.disk.folder.as_ref().unwrap().join("bc.txt"),
        b"abcdefghij",
    )
    .unwrap();
    let set = |e: &mut Engine, h: &mut FileHost, n: &str| {
        let s = st(SET_DATA_FILE_POSITION, 0xC000, 0, None, None, &["$$id", n]);
        run(e, h, s)
    };
    let read = |e: &mut Engine, h: &mut FileHost, arg: u16, n: Option<&str>| {
        let s = match n {
            Some(n) => st(READ_DATA_FILE, 0xC000, arg, None, Some("$$r"), &["$$id", n]),
            None => st(READ_DATA_FILE, 0x4000, arg, None, Some("$$r"), &["$$id"]),
        };
        let err = run(e, h, s);
        (err, g(e, "$$r"))
    };
    assert_eq!(set(&mut e, &mut h, "3"), 0);
    assert_eq!(read(&mut e, &mut h, 2, Some("2")), (0, "de".into()));
    assert_eq!(pos(&mut e, &mut h), "5");
    assert_eq!(set(&mut e, &mut h, "100"), 0);
    assert_eq!(pos(&mut e, &mut h), "100");
    assert_eq!(set(&mut e, &mut h, "-2"), 14);
    assert_eq!(pos(&mut e, &mut h), "100");
    assert_eq!(set(&mut e, &mut h, "10"), 0);
    assert_eq!(read(&mut e, &mut h, 2, Some("1")), (10, "".into()));
    // No count: the whole file, whatever the position.
    assert_eq!(read(&mut e, &mut h, 2, None), (0, "abcdefghij".into()));
    assert_eq!(set(&mut e, &mut h, "0"), 0);
    assert_eq!(read(&mut e, &mut h, 2, Some("0")), (0, "".into()));
    assert_eq!(
        read(&mut e, &mut h, 2, Some("100")),
        (10, "abcdefghij".into())
    );
    // UTF-16: the count is in characters, little-endian.
    assert_eq!(set(&mut e, &mut h, "0"), 0);
    let (err, r) = read(&mut e, &mut h, 1, Some("2"));
    assert_eq!(
        (err, r.encode_utf16().collect::<Vec<_>>()),
        (0, vec![0x6261, 0x6463])
    );
    // Bytes: a container named after the file.
    assert_eq!(set(&mut e, &mut h, "0"), 0);
    run(
        &mut e,
        &mut h,
        st(READ_DATA_FILE, 0xC000, 3, None, Some("$$r"), &["$$id", "4"]),
    );
    match e.session.globals.get(&("$$r".into(), 1)) {
        Some(Value::Container(c)) => assert_eq!(
            (c.name.as_str(), c.data.as_slice()),
            ("bc.txt", &b"abcd"[..])
        ),
        v => panic!("{v:?}"),
    }
    // Writes overwrite at the position: "XY" + LF at 2.
    assert_eq!(set(&mut e, &mut h, "2"), 0);
    e.session
        .globals
        .insert(("$$d".into(), 1), Value::text("XY"));
    run(
        &mut e,
        &mut h,
        st(WRITE_DATA_FILE, 0x4200, 2, None, Some("$$d"), &["$$id"]),
    );
    assert_eq!(read(&mut e, &mut h, 2, None), (0, "abXY\nfghij".into()));
    assert_eq!(
        run(
            &mut e,
            &mut h,
            st(CLOSE_DATA_FILE, 0x4000, 0, None, None, &["$$id"])
        ),
        0
    );
    std::fs::remove_dir(&tmp).unwrap();
    // Create Data File empties an existing file.
    assert_eq!(
        run(
            &mut e,
            &mut h,
            st(CREATE_DATA_FILE, 0, 0, Some(f), None, &[])
        ),
        0
    );
    run(
        &mut e,
        &mut h,
        st(GET_FILE_SIZE, 0, 0, Some(f), Some("$$x"), &[]),
    );
    assert_eq!(g(&e, "$$x"), "0");
    // Rename, delete; missing files 100.
    assert_eq!(
        run(
            &mut e,
            &mut h,
            st(RENAME_FILE, 0x4000, 0, Some(f), None, &["\"bc2.txt\""])
        ),
        0
    );
    assert_eq!(
        run(
            &mut e,
            &mut h,
            st(RENAME_FILE, 0x4000, 0, Some(f), None, &["\"bc3.txt\""])
        ),
        100
    );
    assert_eq!(
        run(
            &mut e,
            &mut h,
            st(DELETE_FILE, 0, 0, Some("file:bc2.txt"), None, &[])
        ),
        0
    );
    assert_eq!(
        run(
            &mut e,
            &mut h,
            st(DELETE_FILE, 0, 0, Some("file:bc2.txt"), None, &[])
        ),
        100
    );
    // A folder is not a file: exists 0, size 100.
    std::fs::create_dir(h.disk.folder.as_ref().unwrap().join("sub")).unwrap();
    run(
        &mut e,
        &mut h,
        st(GET_FILE_EXISTS, 0, 0, Some("file:sub"), Some("$$x"), &[]),
    );
    assert_eq!(g(&e, "$$x"), "0");
    assert_eq!(
        run(
            &mut e,
            &mut h,
            st(GET_FILE_SIZE, 0, 0, Some("file:sub"), Some("$$x"), &[])
        ),
        100
    );
    // A path list in a variable: Open takes the first file that exists.
    run(
        &mut e,
        &mut h,
        st(CREATE_DATA_FILE, 0, 0, Some("file:b3.txt"), None, &[]),
    );
    e.session
        .globals
        .insert(("$$p".into(), 1), Value::text("file:nope.txt\rfile:b3.txt"));
    assert_eq!(
        run(
            &mut e,
            &mut h,
            st(OPEN_DATA_FILE, 0, 0, Some("$$p"), Some("$$id"), &[])
        ),
        0
    );
    assert_eq!(g(&e, "$$id"), "3");
    // A step that finds no file system: 3.
    let mut plain = TestHost::new(PEOPLE);
    let s = st(GET_FILE_EXISTS, 0, 0, Some(f), Some("$$x"), &[]);
    assert_eq!(e.run_step(&mut plain, &s).last_error, 3);
}

#[test]
fn writes_outside_the_folder_ask_first() {
    let mut h = host("ask");
    let outside = folder("ask-out").join("x.txt");
    let fm = format!("/{}", outside.to_string_lossy().replace('\\', "/"));
    let fm = fm.replacen("//", "/", 1);
    let mut e = Engine::new(Vec::new());
    let s = st(CREATE_DATA_FILE, 0, 0, Some(&fm), None, &[]);
    let mut run = e.start_step(&mut h, &s);
    match run.resume(&mut e, &mut h, Answer::Start) {
        Status::Suspended(Suspend::Ui(UiRequest::ConfirmFile { path })) => assert_eq!(path, fm),
        st => panic!("{st:?}"),
    }
    assert!(!outside.exists());
    // Allowed: the step runs again and writes.
    match run.resume(&mut e, &mut h, Answer::Continue) {
        Status::Finished(o) => assert_eq!(o.last_error, 0),
        st => panic!("{st:?}"),
    }
    assert!(outside.exists());
    assert_eq!(h.asked, std::slice::from_ref(&fm));
    // Refused: error 1, nothing written.
    let other = fm.replace("x.txt", "y.txt");
    let s = st(CREATE_DATA_FILE, 0, 0, Some(&other), None, &[]);
    let mut run = e.start_step(&mut h, &s);
    assert!(matches!(
        run.resume(&mut e, &mut h, Answer::Start),
        Status::Suspended(_)
    ));
    match run.resume(&mut e, &mut h, Answer::Cancel) {
        Status::Finished(o) => assert_eq!(o.last_error, 1),
        st => panic!("{st:?}"),
    }
    assert!(!outside.with_file_name("y.txt").exists());
}

#[test]
fn pdf_documents_as_filemaker() {
    let mut h = host("pdf");
    let mut e = Engine::new(Vec::new());
    let out = "file:out.pdf";
    // Nothing open: Cancel 0, Close 5, Append 829.
    assert_eq!(
        run(&mut e, &mut h, st(CANCEL_PDF, 0, 0, None, None, &[])),
        0
    );
    assert_eq!(
        run(&mut e, &mut h, st(CLOSE_PDF, 0, 0, Some(out), None, &[])),
        5
    );
    assert_eq!(
        run(&mut e, &mut h, st(APPEND_PDF, 0, 0, Some(out), None, &[])),
        829
    );
    assert_eq!(
        run(&mut e, &mut h, st(CREATE_PDF, 0, 0, None, None, &[])),
        0
    );
    assert_eq!(
        run(&mut e, &mut h, st(CREATE_PDF, 0, 0, None, None, &[])),
        833
    );
    assert_eq!(
        run(
            &mut e,
            &mut h,
            st(APPEND_PDF, 0, 0, Some("file:none.pdf"), None, &[])
        ),
        100
    );
    // Two documents of 1 and 2 pages.
    let dir = h.disk.folder.clone().unwrap();
    for (name, n) in [("a.pdf", 1), ("b.pdf", 2)] {
        use fmstore::pdf::{PdfOptions, PdfPage, write_pdf};
        let pages = vec![PdfPage::default(); n];
        let p = write_pdf(&pages, &Default::default(), &[], &PdfOptions::default()).unwrap();
        std::fs::write(dir.join(name), p).unwrap();
    }
    assert_eq!(
        run(
            &mut e,
            &mut h,
            st(APPEND_PDF, 0, 0, Some("file:a.pdf"), None, &[])
        ),
        0
    );
    assert_eq!(
        run(
            &mut e,
            &mut h,
            st(APPEND_PDF, 0, 0, Some("file:b.pdf"), None, &[])
        ),
        0
    );
    assert_eq!(
        run(&mut e, &mut h, st(CLOSE_PDF, 0, 0, Some(out), None, &[])),
        0
    );
    let merged = std::fs::read(dir.join("out.pdf")).unwrap();
    let pages = |b: &[u8]| fmstore::pdfsteps::PdfDoc::open(b, String::new()).map(|d| d.pages.len());
    assert_eq!(pages(&merged), Some(3));
    // Open PDF, append, cancel: the file stays as it was.
    assert_eq!(
        run(&mut e, &mut h, st(OPEN_PDF, 0, 0, Some(out), None, &[])),
        0
    );
    assert_eq!(
        run(
            &mut e,
            &mut h,
            st(APPEND_PDF, 0, 0, Some("file:a.pdf"), None, &[])
        ),
        0
    );
    assert_eq!(
        run(&mut e, &mut h, st(CANCEL_PDF, 0, 0, None, None, &[])),
        0
    );
    assert_eq!(std::fs::read(dir.join("out.pdf")).unwrap(), merged);
    // P14: a missing folder is 800, the PDF stays open; P15: an empty
    // variable is 3.
    run(&mut e, &mut h, st(CREATE_PDF, 0, 0, None, None, &[]));
    let close = st(CLOSE_PDF, 0, 0, Some("file:none/x.pdf"), None, &[]);
    assert_eq!(run(&mut e, &mut h, close), 800);
    let mut append = st(APPEND_PDF, 0, 0, None, Some("$none"), &[]);
    let variable = 1u32.to_be_bytes().to_vec();
    append.raw_params.kv.insert((vec![], 139), variable);
    assert_eq!(run(&mut e, &mut h, append), 3);
    run(&mut e, &mut h, st(CANCEL_PDF, 0, 0, None, None, &[]));
    // Print PDF of a missing file: 100.
    assert_eq!(
        run(
            &mut e,
            &mut h,
            st(PRINT_PDF, 0x80, 0, Some("file:nope.pdf"), None, &[])
        ),
        100
    );
    // An empty document saves a PDF with no pages.
    run(&mut e, &mut h, st(CREATE_PDF, 0, 0, None, None, &[]));
    assert_eq!(
        run(
            &mut e,
            &mut h,
            st(CLOSE_PDF, 0, 0, Some("file:e.pdf"), None, &[])
        ),
        0
    );
    assert_eq!(pages(&std::fs::read(dir.join("e.pdf")).unwrap()), Some(0));
}

#[test]
fn list_of_records_persistent_data_and_inserts() {
    let mut h = host("misc");
    let mut e = Engine::new(Vec::new());
    let ids: Vec<u32> = h.h.db.tables[0].records.iter().map(|r| r.id).collect();
    // The list at parameter 7, in its order; ids that match nothing: 101.
    let list = |l: &str| {
        let mut calcs = vec![""; 7];
        calcs.push(l);
        st(GO_TO_LIST_OF_RECORDS, 0x4000, 1, None, None, &calcs)
    };
    let l = format!("\"{}¶{}\"", ids[2], ids[0]);
    assert_eq!(run(&mut e, &mut h, list(&l)), 0);
    assert_eq!(*h.h.win.found, [2, 0]);
    let l = format!("\"{}¶999¶{}\"", ids[1], ids[1]);
    assert_eq!(run(&mut e, &mut h, list(&l)), 101);
    assert_eq!(*h.h.win.found, [1]);
    assert_eq!(run(&mut e, &mut h, list("\"999\"")), 401);
    assert!(h.h.win.found.is_empty());
    assert_eq!(run(&mut e, &mut h, list("\"\"")), 401);
    // Configure Persistent Data: the name is required.
    let mut s = st(
        CONFIGURE_PERSISTENT_DATA,
        0xC004,
        0,
        None,
        None,
        &["", "\"v1\""],
    );
    assert_eq!(run(&mut e, &mut h, s.clone()), 5);
    s.raw_params
        .kv
        .insert((vec![128], 1), b"key".iter().map(|c| c ^ 0x5A).collect());
    assert_eq!(run(&mut e, &mut h, s), 0);
    // Claris help: entries by name and instance id, types kept, IDs in
    // creation order, "?" when missing, deleting a missing one 10.
    let named = |calcs: &[&str]| {
        let mut x = st(CONFIGURE_PERSISTENT_DATA, 0xC004, 0, None, None, calcs);
        let name = b"key".iter().map(|c| c ^ 0x5A).collect();
        x.raw_params.kv.insert((vec![128], 1), name);
        x
    };
    assert_eq!(run(&mut e, &mut h, named(&["", "41 + 1", "\"A\""])), 0);
    assert_eq!(run(&mut e, &mut h, named(&["", "\"v2\""])), 0);
    let ev =
        |e: &mut Engine, h: &mut FileHost, c: &str| e.evaluate(h, &compile(c)).unwrap().to_text();
    assert_eq!(
        ev(&mut e, &mut h, "GetPersistentData ( \"key\" ; \"\" )"),
        "v2"
    );
    assert_eq!(
        ev(&mut e, &mut h, "GetPersistentData ( \"key\" ; \"A\" ) + 1"),
        "43"
    );
    assert_eq!(
        ev(&mut e, &mut h, "GetPersistentData ( \"key\" ; \"B\" )"),
        "?"
    );
    assert_eq!(
        ev(&mut e, &mut h, "ListPersistentDataIDs ( \"key\" )"),
        "\rA"
    );
    assert_eq!(run(&mut e, &mut h, named(&[""])), 0);
    assert_eq!(ev(&mut e, &mut h, "ListPersistentDataIDs ( \"key\" )"), "A");
    assert_eq!(run(&mut e, &mut h, named(&[""])), 10);
    // Insert Object is obsolete (4); Insert PDF / Audio-Video with no field 3.
    assert_eq!(run(&mut e, &mut h, Step::new(INSERT_OBJECT)), 4);
    assert_eq!(run(&mut e, &mut h, Step::new(INSERT_PDF)), 3);
    assert_eq!(run(&mut e, &mut h, Step::new(INSERT_AUDIO_VIDEO)), 3);
    // Configure Local Notification / AI Account with no parameters: 5.
    assert_eq!(run(&mut e, &mut h, Step::new(187)), 5);
    assert_eq!(run(&mut e, &mut h, Step::new(212)), 5);
}

/// Import Records, Export Records and Export Field Contents with a stored
/// file and no dialog, laid out as FileMaker 26 writes them (root keys 132
/// and 133, FORMAT.md §8).
#[test]
fn stored_import_and_export() {
    let mut h = host("io");
    let mut e = Engine::new(Vec::new());
    let dir = h.disk.folder.clone().unwrap();
    std::fs::write(dir.join("in.csv"), "Eve,50\r\nFay,60\r\n").unwrap();
    let to = [4, 3, 0xD0, 0, (T - 128) as u8];
    // Add; auto-enter; UTF-8; Name ← 1, Age ← 2.
    let mut imp = st(35, 0x80, 1, Some("file:in.csv"), None, &[]);
    let mut b = to.to_vec();
    b.extend([0, 2, 5, 0, 2, 2, 1, NAME as u8, 0, 2, 1, AGE as u8, 0]);
    imp.raw_params.kv.insert((vec![], 132), b);
    assert_eq!(run(&mut e, &mut h, imp.clone()), 0);
    assert_eq!(h.h.names(), ["Eve", "Fay"]);
    assert_eq!(h.h.db.tables[0].records.len(), 6);
    // A missing file: 100, nothing imported.
    let mut named = imp.clone();
    imp.raw_params
        .kv
        .insert((vec![128], 130), encode_path_list(&["file:none.csv"]));
    assert_eq!(run(&mut e, &mut h, imp), 100);
    assert_eq!(h.h.db.tables[0].records.len(), 6);
    // Export the found set's Name, Age as UTF-16 text.
    let mut exp = st(36, 0x80, 0, Some("file:out.tab"), None, &[]);
    let mut b = vec![0, 2];
    for f in [NAME, AGE] {
        b.extend(to);
        b.extend([2, 1, f as u8, 0, 1, 2, 1, 0, 2, 1, 0, 0, 1]);
    }
    b.extend([0, 0, 0, 3, 1]);
    exp.raw_params.kv.insert((vec![], 133), b);
    assert_eq!(run(&mut e, &mut h, exp), 0);
    let out = std::fs::read(dir.join("out.tab")).unwrap();
    let text: Vec<u16> = out[2..]
        .chunks(2)
        .map(|c| u16::from_le_bytes([c[0], c[1]]))
        .collect();
    assert_eq!(out[..2], [0xFF, 0xFE]);
    assert_eq!(String::from_utf16_lossy(&text), "Eve\t50\r\nFay\t60\r\n");
    // Export Field Contents [People::Name; file:sub/n.txt; create folders].
    let mut ef = st(132, 0x200, 0, Some("file:sub/n.txt"), None, &[]);
    ef.raw[6..11].copy_from_slice(&to);
    ef.raw[12..15].copy_from_slice(&[2, 1, NAME as u8]);
    ef.raw[18..20].copy_from_slice(&[0, 1]);
    assert_eq!(run(&mut e, &mut h, ef), 0);
    // SCR-24 §2.5: UTF-16LE after a byte order mark.
    assert_eq!(
        std::fs::read(dir.join("sub/n.txt")).unwrap(),
        [0xFF, 0xFE, b'E', 0, b'v', 0, b'e', 0]
    );
    // Field names in row 1 (key 135 = 0001…): rows 0 and 1 are skipped.
    std::fs::write(dir.join("in.csv"), "x,1\r\nName,Age\r\nGil,70\r\n").unwrap();
    named
        .raw_params
        .kv
        .insert((vec![], 135), vec![0, 1, 0xFF, 0xFF, 0xFF, 0xFF, 1, 0x53]);
    assert_eq!(run(&mut e, &mut h, named), 0);
    assert_eq!(h.h.names(), ["Gil"]);
    assert_eq!(h.h.db.tables[0].records.len(), 7);
}

fn french() -> fmp12::schema::Locale {
    fmp12::schema::Locale {
        date_order: fmp12::schema::DateOrder::Dmy,
        decimal: ',',
        ..Default::default()
    }
}

/// Import Records [No dialog; an Excel file] reads the sheet its key `86`
/// names (IO-02 §2.6 X17), whose dates and numbers are taken in the
/// file's formats; a sheet the file has no more is error 100, nothing
/// imported.
#[test]
fn import_stored_excel_sheet() {
    let mut h = host("sheet");
    h.h.db.locale = french();
    let dir = h.disk.folder.clone().unwrap();
    let part = |n: &str, x: &str| (n.to_string(), x.as_bytes().to_vec());
    let sheet = |a: &str, b: &str| {
        format!(
            r#"<worksheet><row r="1"><c t="str"><v>{a}</v></c><c t="str"><v>{b}</v></c></row></worksheet>"#
        )
    };
    let parts = [
        part(
            "[Content_Types].xml",
            r#"<Types><Override PartName="/xl/workbook.xml" ContentType="a.sheet.main+xml"/></Types>"#,
        ),
        part(
            "xl/workbook.xml",
            r#"<workbook><sheets><sheet name="Résumé" r:id="r1"/><sheet name="R&amp;D" r:id="r2"/></sheets></workbook>"#,
        ),
        part(
            "xl/_rels/workbook.xml.rels",
            r#"<R><Relationship Id="r1" Target="a.xml"/><Relationship Id="r2" Target="b.xml"/></R>"#,
        ),
        part("xl/a.xml", &sheet("Wrong", "1")),
        part("xl/b.xml", &sheet("31/01/2024", "2,5")),
    ];
    let parts: Vec<_> = parts.iter().map(|(n, x)| (n.as_str(), x.clone())).collect();
    std::fs::write(dir.join("in.xlsx"), fmstore::xlsx::zip(&parts, (0, 0))).unwrap();
    let import = |name: &str| {
        let mut imp = st(35, 0x80, 1, Some("file:in.xlsx"), None, &[]);
        let mut b = vec![4, 3, 0xD0, 0, (T - 128) as u8];
        b.extend([0, 0, 5, 0, 2, 2, 1, NAME as u8, 0, 2, 1, AGE as u8, 0]);
        imp.raw_params.kv.insert((vec![], 132), b);
        let mut k = b"XLSX\x01\0\0\0\0\0".to_vec();
        for s in [name, "in.xlsx"] {
            let s = fmstore::text::encode_text(s);
            k.push(s.len() as u8);
            k.extend(s);
        }
        imp.raw_params.kv.insert((vec![], 134), k);
        imp
    };
    let mut e = Engine::new(Vec::new());
    let total = h.h.db.tables[0].records.len();
    assert_eq!(run(&mut e, &mut h, import("Gone")), 100);
    assert_eq!(h.h.db.tables[0].records.len(), total);
    assert_eq!(run(&mut e, &mut h, import("R&D")), 0);
    assert_eq!(h.h.names(), ["31/01/2024"]);
    let t = &h.h.db.tables[0];
    assert_eq!(t.records[total].values[&AGE], "2,5");
    // The key says Excel, whatever the file's name.
    std::fs::copy(dir.join("in.xlsx"), dir.join("in.xlsm")).unwrap();
    let mut imp = import("Résumé");
    imp.raw_params
        .kv
        .insert((vec![128], 130), encode_path_list(&["file:in.xlsm"]));
    assert_eq!(run(&mut e, &mut h, imp), 0);
    assert_eq!(h.h.names(), ["Wrong"]);
}

/// Text files of a folder are read in the step's character set (Macintosh
/// here), one marked UTF-8 as such.
#[test]
fn import_stored_folder_of_ansi_texts() {
    let mut h = host("ansifolder");
    let dir = h.disk.folder.clone().unwrap().join("imp");
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("a.txt"), b"caf\x8E").unwrap();
    std::fs::write(dir.join("b.txt"), "\u{feff}été").unwrap();
    let mut imp = st(35, 0x80, crate::io::FOLDER, Some("file:imp/"), None, &[]);
    // Add; Macintosh; Name ← the text.
    let mut b = vec![4, 3, 0xD0, 0, (T - 128) as u8];
    b.extend([0, 0, 2, 0, 1, 2, 1, NAME as u8, 0]);
    imp.raw_params.kv.insert((vec![], 132), b);
    imp.raw_params
        .kv
        .insert((vec![], 134), b"BTCH\x00\x01\x00\x00\x00".to_vec());
    let mut e = Engine::new(Vec::new());
    assert_eq!(run(&mut e, &mut h, imp.clone()), 0);
    assert_eq!(h.h.names(), ["café", "été"]);
    // With the dialog: the folder is listed, in the same characters.
    imp.options &= !0x80;
    assert_eq!(run(&mut e, &mut h, imp.clone()), 0);
    let Some(UiRequest::Import {
        stored: Some(crate::io::ImportSource::Folder { name, source }),
        ..
    }) = h.ui.last()
    else {
        panic!("{:?}", h.ui);
    };
    assert_eq!((name.as_str(), source.rows[1][0].as_str()), ("imp", "café"));
    imp.raw_params
        .kv
        .insert((vec![128], 130), encode_path_list(&["file:none/"]));
    assert_eq!(run(&mut e, &mut h, imp), 100);
}

/// ADD-01 D05: the step that makes an add-on shows the alert of a file it
/// does not find.
#[test]
fn add_on_step_shows_its_alert() {
    let mut h = host("addon");
    h.file = Some(vec![]);
    let s = Step::new(crate::steps::sid::SAVE_AS_ADDON);
    assert_eq!(run(&mut Engine::new(Vec::new()), &mut h, s), 100);
    assert_eq!(h.h.alerts, ["« absent » (Introuvable)"]);
}

/// Import Records [No dialog; folder "file:imp/"; pictures by reference,
/// no subfolders] (IO-06, `fmstore::folderimport`): one record per
/// picture by name, source field *n* on the *n*-th field of the mapping
/// (IO-06 v1.0.1: one skipped uses up its source field), 700 for the text
/// file; a missing folder 100.
#[test]
fn import_stored_folder() {
    let mut h = host("folder");
    let mut e = Engine::new(Vec::new());
    let dir = h.disk.folder.clone().unwrap().join("imp");
    std::fs::create_dir_all(&dir).unwrap();
    for f in ["b.jpg", "a.png", "t.txt"] {
        std::fs::write(dir.join(f), "x").unwrap();
    }
    let mut imp = st(35, 0x80, crate::io::FOLDER, Some("file:imp/"), None, &[]);
    let to = [4, 3, 0xD0, 0, (T - 128) as u8];
    let mut b = to.to_vec();
    // Add; UTF-8; City ← Image, Age skipped, Name ← the path.
    b.extend([0, 0, 5, 0, 3]);
    b.extend([2, 1, CITY as u8, 0, 2, 1, AGE as u8, 1, 2, 1, NAME as u8, 0]);
    imp.raw_params.kv.insert((vec![], 132), b);
    imp.raw_params
        .kv
        .insert((vec![], 134), b"BTCH\x00\x01\x01\x01\x00".to_vec());
    assert_eq!(run(&mut e, &mut h, imp.clone()), 700);
    // Its alert names them (IO-06 D06).
    assert_eq!(h.h.alerts, [fmstore::folderimport::skipped_alert(1, "imp")]);
    let names = h.h.names();
    assert_eq!(names.len(), 2);
    for (n, end) in names.iter().zip(["/imp/a.png", "/imp/b.jpg"]) {
        assert!(n.starts_with("file://") && n.ends_with(end), "{n}");
    }
    let t = &h.h.db.tables[0];
    let city = &t.records[h.h.win.found[0]].values[&CITY];
    assert!(
        city.starts_with("image:/") && city.ends_with("/imp/a.png"),
        "{city}"
    );
    imp.raw_params
        .kv
        .insert((vec![128], 130), encode_path_list(&["file:none/"]));
    assert_eq!(run(&mut e, &mut h, imp), 100);
}

/// Import Records whose stored target (key 132's occurrence, IO-01 v1.1
/// §2.6) is another table than the window's: the records go there, the
/// window's found set stays (🔸).
#[test]
fn import_stored_into_another_table() {
    let mut h = host("othertable");
    let db = &mut h.h.db;
    let mut pet = db.tables[0].fields[0].clone();
    (pet.id, pet.name) = (1, "Pet".into());
    db.tables.push(engine::Table::new(131, "Pets", vec![pet]));
    db.occurrences.push(fmp12::graph::TableOccurrence {
        id: 131,
        name: "Pets".into(),
        base_table: 131,
        ..Default::default()
    });
    let people = h.h.names();
    let dir = h.disk.folder.clone().unwrap();
    std::fs::write(
        dir.join("pets.csv"),
        "Cat
Dog
",
    )
    .unwrap();
    let mut imp = st(35, 0x80, 1, Some("file:pets.csv"), None, &[]);
    // Occurrence 131; add; UTF-8; column 1 on field 1.
    let k = vec![4, 3, 0xD0, 0, 3, 0, 0, 5, 0, 1, 2, 1, 1, 0];
    imp.raw_params.kv.insert((vec![], 132), k);
    assert_eq!(run(&mut Engine::new(Vec::new()), &mut h, imp), 0);
    let pets = &h.h.db.tables[1].records;
    let pets: Vec<&str> = pets.iter().map(|r| r.values[&1].as_str()).collect();
    assert_eq!(pets, ["Cat", "Dog"]);
    assert_eq!(h.h.names(), people);
}

/// Import Records into another file's table: written once with every row,
/// the found set those added; when that file cannot be written, none.
#[test]
fn import_stored_into_another_file() {
    let mut h = host("otherfile");
    (h.h, _) = writable();
    let dir = h.disk.folder.clone().unwrap();
    std::fs::write(dir.join("in.csv"), "Eve,50\r\nFay,60\r\n").unwrap();
    let mut imp = st(35, 0x80, 1, Some("file:in.csv"), None, &[]);
    let mut b = vec![4, 3, 0xD0, 0, (T - 128) as u8];
    b.extend([0, 2, 5, 0, 2, 2, 1, NAME as u8, 0, 2, 1, AGE as u8, 0]);
    imp.raw_params.kv.insert((vec![], 132), b);
    let mut e = Engine::new(Vec::new());
    h.h.saves = Err(300);
    assert_eq!(run(&mut e, &mut h, imp.clone()), 300);
    assert_eq!((shown(&h.h).len(), h.h.win.found.len()), (4, 4));
    assert!(!h.h.db.foreign_pending());
    h.h.saves = Ok(());
    assert_eq!(run(&mut e, &mut h, imp), 0);
    assert_eq!(h.h.saved, [["Ann", "Bob", "Cid", "Dee", "Eve", "Fay"]]);
    assert_eq!(*h.h.win.found, [4, 5]);
}

/// Import Records [No dialog; XML data source "people.xml" through the
/// style sheet "people.xsl"] as FileMaker 26 stored it (root key 134), no
/// mapping stored: the columns go to the fields of the same name.
#[test]
fn import_stored_xml_with_style_sheet() {
    let mut h = host("xmlimport");
    let dir = h.disk.folder.clone().unwrap();
    std::fs::write(
        dir.join("people.xml"),
        r#"<people><person city="Lyon"><name>Eve</name></person><person city="Nice"><name>Fay</name></person></people>"#,
    )
    .unwrap();
    std::fs::write(
        dir.join("people.xsl"),
        r#"<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform">
<xsl:template match="/"><FMPXMLRESULT xmlns="http://www.filemaker.com/fmpxmlresult">
<METADATA><FIELD NAME="Name"/><FIELD NAME="City"/></METADATA><RESULTSET>
<xsl:for-each select="people/person"><ROW><COL><DATA><xsl:value-of select="name"/></DATA></COL>
<COL><DATA><xsl:value-of select="@city"/></DATA></COL></ROW></xsl:for-each>
</RESULTSET></FMPXMLRESULT></xsl:template></xsl:stylesheet>"#,
    )
    .unwrap();
    let hex = |s: &str| -> Vec<u8> {
        (0..s.len())
            .step_by(2)
            .map(|i| u8::from_str_radix(&s[i..i + 2], 16).unwrap())
            .collect()
    };
    let mut e = Engine::new(vec![]);
    let mut imp = st(35, 0x80, 4, Some("file:people.xml"), None, &[]);
    imp.raw_params.kv.insert(
        (vec![], 134),
        hex("584d4c200001010a2a3f352a363f742237360100000001043c33363f000a2a3f352a363f74222936"),
    );
    // With the dialog: the dialog opens with the stored source.
    let mut with_dialog = imp.clone();
    with_dialog.options &= !0x80;
    assert_eq!(run(&mut e, &mut h, with_dialog), 0);
    assert_eq!(
        h.ui,
        [UiRequest::Import {
            dialog: true,
            source: 4,
            stored: Some(crate::io::ImportSource::Xml {
                xml: "file:people.xml".into(),
                xsl: Some("file:people.xsl".into()),
            }),
        }]
    );
    assert_eq!(h.h.db.tables[0].records.len(), 4);
    assert_eq!(run(&mut e, &mut h, imp.clone()), 0);
    assert_eq!(h.h.names(), ["Eve", "Fay"]);
    let t = &h.h.db.tables[0];
    assert_eq!(t.records.len(), 6);
    assert_eq!(t.records[5].values[&CITY], "Nice");
    // A style sheet that is not one: FileMaker's XSL error.
    std::fs::write(dir.join("people.xsl"), "<x/>").unwrap();
    assert_eq!(run(&mut e, &mut h, imp.clone()), crate::io::XSL_ERROR);
    // IO-03 v1.2: a result that is not FMPXMLRESULT is 717.
    std::fs::write(
        dir.join("people.xsl"),
        r#"<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform">
<xsl:template match="/"><FMPDSORESULT/></xsl:template></xsl:stylesheet>"#,
    )
    .unwrap();
    assert_eq!(run(&mut e, &mut h, imp.clone()), 717);
    // An ODBC source in a build without ODBC: 1400; with ODBC, a data
    // source that does not exist: 802 (IO-05 I09).
    let mut odbc = st(35, 0x80, 5, None, None, &[]);
    odbc.raw_params.kv.insert(
        (vec![], 134),
        // DSN "BCNoDSN", no account, query "SELECT 1".
        hex("4f444243000107181914351e0914000000000008091f161f190e7a6b"),
    );
    // IO-05 v1.2: a step stored by `fmstore` (source 0005, key 134 =
    // I13's form, a query of 128 bytes or more); with an import order its
    // line names the table, the method and the character set (I11), and
    // holds the whole query.
    let q = format!("SELECT {} FROM t", "a".repeat(200));
    let profile = fmstore::odbcimport::Profile {
        dsn: "BCNoDSN".into(),
        query: Some(q.clone()),
        ..Default::default()
    };
    let mut pasted = st(35, 0x80, fmstore::odbcimport::SOURCE, None, None, &[]);
    pasted
        .raw_params
        .kv
        .insert((vec![], 134), profile.bytes().unwrap());
    let to = h.db().occurrences[0].id;
    let occ = h.db().occurrences[0].name.clone();
    let [hi, lo] = u16::try_from(to - 128).unwrap().to_be_bytes();
    // The occurrence, Add, no option, Windows ANSI, no field.
    let k132 = vec![4, 3, 0xD0, hi, lo, 0, 0, 0, 0, 0];
    pasted.raw_params.kv.insert((vec![], 132), k132);
    // IO-05 §2.6: the step's line.
    let names = crate::text::Names {
        db: h.db(),
        scripts: &[],
    };
    assert_eq!(
        crate::text::step_text_in(&odbc, &names, true),
        "Importer enregistrements [Avec boîte de dialogue:Non; DSN : BCNoDSN; Texte SQL : SELECT 1]"
    );
    assert_eq!(
        crate::text::step_text_in(&pasted, &names, true),
        format!(
            "Importer enregistrements [Avec boîte de dialogue:Non; Table: {occ}; DSN : BCNoDSN; Texte SQL : {q}; Ajouter; Windows ANSI]"
        )
    );
    // IO-05 §2.6: the account and the password are calculations.
    let mut asked = odbc.clone();
    asked.options &= !0x80;
    let (user, password) = (compile("\"u\" & 1"), compile("Upper ( \"p\" )"));
    asked.raw_params.kv.insert((vec![129, 5], 5), user.0);
    asked.raw_params.kv.insert((vec![130, 5], 5), password.0);
    assert_eq!(run(&mut e, &mut h, asked), 0);
    let Some(UiRequest::Import {
        stored: Some(crate::io::ImportSource::Odbc { user, password, .. }),
        ..
    }) = h.ui.last()
    else {
        panic!("{:?}", h.ui.last());
    };
    assert_eq!((user.as_str(), password.0.as_str()), ("u1", "P"));
    let want = match engine::odbc::AVAILABLE {
        true => u32::from(fmstore::odbcimport::DSN_ERROR),
        false => crate::io::ODBC_UNAVAILABLE,
    };
    assert_eq!(run(&mut e, &mut h, odbc), want);
    assert_eq!(run(&mut e, &mut h, pasted), want);
}

/// REC-08 v1.3 R01–R06: Insert File by reference stores `file:` +
/// the path relative to the database's folder, then the absolute line;
/// Insert Picture `size:w,h`, `image:` + the relative path, then the
/// absolute line; Insert Picture given a file path: 100, nothing stored.
#[test]
fn insert_by_reference() {
    const C: u32 = 20;
    let mut h = host("ref");
    let def = fmp12::schema::Field {
        name: "C".into(),
        options: [&[1u8, 6][..], &fmstore::options::Options::PLAIN.bytes()].concat(),
        ..Default::default()
    };
    h.h.db.tables[0].fields.push(engine::Field {
        id: C,
        name: "C".into(),
        kind: def.kind(),
        data_type: def.data_type(),
        calc: None,
        auto_calc: None,
        validation_calc: None,
        range: None,
        context: 0,
        def,
    });
    // SCR-13 v1.2 V13: the field must be on the layout.
    h.h.db.layouts[0]
        .objects
        .push(fmp12::layouts::LayoutObject {
            kind: 1,
            field: Some((u64::from(T), u64::from(C), 1)),
            ..Default::default()
        });
    let src_name = format!("basecraft-df-src-{}", std::process::id());
    let src = h
        .disk
        .folder
        .clone()
        .unwrap()
        .parent()
        .unwrap()
        .join(&src_name);
    std::fs::create_dir_all(&src).unwrap();
    std::fs::write(src.join("ref.txt"), b"a reference file....").unwrap();
    let mut png = b"\x89PNG\r\n\x1a\n\0\0\0\x0dIHDR".to_vec();
    png.extend([0, 0, 0, 3, 0, 0, 0, 2, 8, 6, 0, 0, 0, 0, 0, 0, 0]);
    std::fs::write(src.join("pn.png"), &png).unwrap();
    let fm = |p: std::path::PathBuf| {
        let s = p.to_string_lossy().replace('\\', "/");
        if s.starts_with('/') {
            s
        } else {
            format!("/{s}")
        }
    };
    let plat = if cfg!(windows) { "win" } else { "mac" };
    let mut e = Engine::new(vec![]);
    let mut insert = |h: &mut FileHost, id: u16, path: &str| {
        let mut s = raw_step(id, T, C, &[], crate::io::REFERENCE);
        s.raw_params
            .kv
            .insert((vec![128], 130), encode_path_list(&[path]));
        let code = e.run_step(h, &s).last_error;
        let text = h.h.db.tables[0]
            .raw(0, engine::rep_key(C, 1))
            .cloned()
            .unwrap_or_default();
        (code, text)
    };
    let rel = format!("../{src_name}/ref.txt");
    let abs = fm(src.join("ref.txt"));
    let want = (0, format!("file:{rel}\rfile{plat}:{abs}"));
    assert_eq!(insert(&mut h, 131, &format!("file:{rel}")), want, "R03");
    if cfg!(windows) {
        assert_eq!(insert(&mut h, 131, &format!("filewin:{abs}")), want, "R01");
    }
    h.h.db.tables[0].records[0]
        .values
        .remove(&engine::rep_key(C, 1));
    let rel = format!("../{src_name}/pn.png");
    let abs = fm(src.join("pn.png"));
    assert_eq!(
        insert(&mut h, 56, &format!("image:{rel}")),
        (0, format!("size:3,2\rimage:{rel}\rimage{plat}:{abs}")),
        "R04"
    );
    h.h.db.tables[0].records[0]
        .values
        .remove(&engine::rep_key(C, 1));
    assert_eq!(
        insert(&mut h, 56, &format!("file:{rel}")),
        (100, String::new()),
        "R06"
    );
    // v1.5 R07-R11: no picture by its content: 735, stored as a file.
    std::fs::write(src.join("no.png"), b"no picture").unwrap();
    let rel = format!("../{src_name}/no.png");
    let abs = fm(src.join("no.png"));
    assert_eq!(
        insert(&mut h, 56, &format!("image:{rel}")),
        (735, format!("file:{rel}\rfile{plat}:{abs}")),
        "R07"
    );
    // The other image types of FileMaker's picture dialog are pictures
    // (LAY-13); a text that starts with « BM » is not.
    let mut emf = vec![1, 0, 0, 0];
    emf.resize(40, 0);
    emf.extend(b" EMF");
    for (name, data, code) in [
        ("a.emf", &emf[..], 0),
        ("a.wmf", b"\xD7\xCD\xC6\x9A\0\0", 0),
        ("b.wmf", b"\x01\0\x09\0\0\x03", 0),
        ("a.eps", b"%!PS-Adobe-3.0 EPSF-3.0", 0),
        ("b.eps", b"\xC5\xD0\xD3\xC6\x1E\0\0\0", 0),
        ("a.bmp", b"BMF\0\0\0\0\0\0\0\x36\0\0\0(\0\0\0", 0),
        ("no.bmp", b"BMW list, a plain text", 735),
    ] {
        std::fs::write(src.join(name), data).unwrap();
        let (got, text) = insert(&mut h, 56, &format!("image:../{src_name}/{name}"));
        assert_eq!(got, code, "{name}");
        let start = if code == 0 {
            "size:0,0\rimage:"
        } else {
            "file:"
        };
        assert!(name == "a.bmp" || text.starts_with(start), "{name} {text}");
    }
    // The size of a BMP (its rows going down) and of a TIFF.
    let mut bmp = b"BM".to_vec();
    for v in [58i32, 0, 54, 40, 3, -2, 24 << 16 | 1, 0] {
        bmp.extend(v.to_le_bytes());
    }
    let mut tiff = b"MM\x00*\x00\x00\x00\x08\x00\x02".to_vec();
    tiff.extend([1, 0, 0, 3, 0, 0, 0, 1, 0, 3, 0, 0]);
    tiff.extend([1, 1, 0, 4, 0, 0, 0, 1, 0, 0, 0, 2]);
    for (name, data) in [("s.bmp", bmp), ("s.tif", tiff)] {
        std::fs::write(src.join(name), data).unwrap();
        let (code, text) = insert(&mut h, 56, &format!("image:../{src_name}/{name}"));
        assert_eq!(code, 0, "{name}");
        assert!(text.starts_with("size:3,2\rimage:"), "{name} {text}");
    }
    // Export Field Contents, no file stored: the host's dialog gets the
    // file referred to; that file gone, error 100.
    insert(&mut h, 56, &format!("image:../{src_name}/pn.png"));
    let export = raw_step(132, T, C, &[], 0);
    assert_eq!(e.run_step(&mut h, &export).last_error, 0);
    assert_eq!(h.saved, [("pn.png".to_string(), png)]);
    std::fs::remove_file(src.join("pn.png")).unwrap();
    assert_eq!(e.run_step(&mut h, &export).last_error, 100);
    let _ = std::fs::remove_dir_all(&src);
}

/// IO-02 §2.1: Export Records with the stored type `XLXE` and the four
/// *Options Excel* calculations; key `03` = `01`: no name row.
#[test]
fn stored_excel_options() {
    let mut h = host("xlxe");
    let mut e = Engine::new(Vec::new());
    let dir = h.disk.folder.clone().unwrap();
    let calcs = ["\"Fe\" & 1", "\"Ti1\"", "\"Ob1\"", "\"Au1\""];
    for names in [0u8, 1] {
        let mut exp = st(36, 0x80, 0, Some("file:o.txt"), None, &calcs);
        let mut b = vec![0, 1, 4, 3, 0xD0, 0, (T - 128) as u8];
        b.extend([2, 1, NAME as u8, 0, 1, 2, 1, 0, 2, 1, 0, 0, 1]);
        b.extend([0, 0, 0, 4, 1]);
        exp.raw_params.kv.insert((vec![], 133), b);
        exp.raw_params
            .kv
            .insert((vec![], 134), b"XLXE\x00\x01".to_vec());
        exp.raw_params.kv.insert((vec![128], 3), vec![names]);
        assert_eq!(run(&mut e, &mut h, exp), 0);
        let z = std::fs::read(dir.join("o.txt")).unwrap();
        let rows = engine::import::read_rows(engine::export::Format::Xlsx, &z).unwrap();
        assert_eq!(rows[0][0] == "Name", names == 0, "{rows:?}");
        let parts = fmstore::xlsx::unzip(&z).unwrap();
        let has = |s: &str| {
            parts
                .iter()
                .any(|p| String::from_utf8_lossy(&p.1).contains(s))
        };
        for s in [
            "<sheet name=\"Fe1\"",
            "<dc:title>Ti1<",
            "<dc:subject>Ob1<",
            "<dc:creator>Au1<",
        ] {
            assert!(has(s), "{s}");
        }
    }
}

/// IO-01 v1.1 §2.6: the file type stored in key `86` (`TABS`, `COMS`,
/// `MRGE`) decides over the path's extension; the character set byte of
/// key `85` gives Windows (ANSI) 0, ASCII (DOS) 1 and Macintosh 2.
#[test]
fn stored_file_type_and_character_sets() {
    let mut h = host("type");
    let mut e = Engine::new(Vec::new());
    let dir = h.disk.folder.clone().unwrap();
    h.h.db.tables[0].records[0]
        .values
        .insert(NAME, "Anné".into());
    let to = [4, 3, 0xD0, 0, (T - 128) as u8];
    let export = |path: &str, code: &[u8], charset: u8| {
        let mut exp = st(36, 0x80, 0, Some(path), None, &[]);
        let mut b = vec![0, 1];
        b.extend(to);
        b.extend([2, 1, NAME as u8, 0, 1, 2, 1, 0, 2, 1, 0, 0, 1]);
        b.extend([0, 0, 0, charset, 1]);
        exp.raw_params.kv.insert((vec![], 133), b);
        let mut k86 = code.to_vec();
        k86.extend([0, 1]);
        exp.raw_params.kv.insert((vec![], 134), k86);
        exp
    };
    // COMS in a .txt file: CSV, every value quoted; Windows (ANSI).
    assert_eq!(run(&mut e, &mut h, export("file:o1.txt", b"COMS", 0)), 0);
    let o1 = std::fs::read(dir.join("o1.txt")).unwrap();
    assert!(o1.starts_with(b"\"Ann\xE9\"\r\n\"Bob\"\r\n"), "{o1:?}");
    // MRGE: the field names first, `;` between values; Macintosh: é = 8E.
    assert_eq!(run(&mut e, &mut h, export("file:o2.csv", b"MRGE", 2)), 0);
    let o2 = std::fs::read(dir.join("o2.csv")).unwrap();
    assert!(o2.starts_with(b"Name\r\n\"Ann\x8E\"\r\n"), "{o2:?}");
    // TABS in a .csv file: tab text; ASCII (DOS).
    assert_eq!(run(&mut e, &mut h, export("file:o3.csv", b"TABS", 1)), 0);
    let o3 = std::fs::read(dir.join("o3.csv")).unwrap();
    assert!(o3.starts_with(b"Ann?\r\nBob\r\n"), "{o3:?}");
    // IO-02 X11: type codes FileMaker does not know: 800, no file.
    for code in [b"XLSX", b"XLXS", b"XL97", b"EXCL"] {
        let exp = export("file:o4.csv", code, 0);
        assert_eq!(run(&mut e, &mut h, exp), 800);
        assert!(!dir.join("o4.csv").exists());
    }
    // IO-03 §2.1: XMLE is XML of the grammar stored after it.
    let mut exp = export("file:o5.txt", b"XMLE", 0);
    for (g, root) in [(1, "<FMPXMLRESULT "), (2, "<FMPDSORESULT ")] {
        let k86 = [&b"XMLE"[..], &[0, 1, 0, g, 0, 0]].concat();
        exp.raw_params.kv.insert((vec![], 134), k86);
        assert_eq!(run(&mut e, &mut h, exp.clone()), 0);
        let xml = std::fs::read_to_string(dir.join("o5.txt")).unwrap();
        assert!(xml.contains(root) && xml.contains("Anné"), "{xml}");
    }
    // A missing folder: 800, as Close PDF and Export Field Contents.
    let exp = export("file:none/o5.csv", b"COMS", 0);
    assert_eq!(run(&mut e, &mut h, exp), 800);
    // Import: COMS from a .txt file splits at commas and drops quotes.
    std::fs::write(dir.join("in.txt"), "\"Eve\",50\r\n").unwrap();
    let mut imp = st(35, 0x80, 1, Some("file:in.txt"), None, &[]);
    let mut b = to.to_vec();
    b.extend([0, 2, 5, 0, 2, 2, 1, NAME as u8, 0, 2, 1, AGE as u8, 0]);
    imp.raw_params.kv.insert((vec![], 132), b);
    imp.raw_params
        .kv
        .insert((vec![], 134), b"COMS\x00\x01".to_vec());
    assert_eq!(run(&mut e, &mut h, imp), 0);
    assert_eq!(h.h.names(), ["Eve"]);
}

/// SCR-24 v1.0 §2.4 (I01–I04) and §2.5 (E01–E05): Insert Picture into the
/// active field, and Export Field Contents of text and of a container.
#[test]
fn scr24_insert_picture_and_export_field() {
    const C: u32 = 20;
    let mut h = host("scr24");
    let def = fmp12::schema::Field {
        name: "cz".into(),
        options: [&[1u8, 6][..], &fmstore::options::Options::PLAIN.bytes()].concat(),
        ..Default::default()
    };
    h.h.db.tables[0].fields.push(engine::Field {
        id: C,
        name: "cz".into(),
        kind: def.kind(),
        data_type: def.data_type(),
        calc: None,
        auto_calc: None,
        validation_calc: None,
        range: None,
        context: 0,
        def,
    });
    let dir = h.disk.folder.clone().unwrap();
    let mut png = b"\x89PNG\r\n\x1a\n\0\0\0\x0dIHDR".to_vec();
    png.extend([0, 0, 0, 3, 0, 0, 0, 2, 8, 6, 0, 0, 0, 0, 0, 0, 0]);
    std::fs::write(dir.join("p.png"), &png).unwrap();
    std::fs::write(dir.join("t.txt"), b"text").unwrap();
    let mut e = Engine::new(Vec::new());
    let picture = |path: &str| st(56, 0, 0, Some(path), None, &[]);
    let cz = |h: &FileHost| h.h.db.tables[0].raw(0, engine::rep_key(C, 1)).cloned();
    // I01: no active field: 3.
    h.h.win.field = None;
    assert_eq!(run(&mut e, &mut h, picture("image:p.png")), 3);
    // I02: the active field is a text field: 3, unchanged.
    h.h.win.field = Some(FieldRef {
        to: T,
        field: NAME,
        repetition: 1,
    });
    assert_eq!(run(&mut e, &mut h, picture("image:p.png")), 3);
    assert_eq!(h.h.names()[0], "Ann");
    // I03: into the container, embedded, `image:` relative to the file.
    h.h.win.field = Some(FieldRef {
        to: T,
        field: C,
        repetition: 1,
    });
    assert_eq!(run(&mut e, &mut h, picture("image:p.png")), 0);
    let v = h.h.db.value(T, 0, C);
    assert_eq!(v.to_text(), "p.png");
    let calc::Value::Container(c) = v else {
        panic!("a container")
    };
    assert_eq!(c.data, png);
    // I04: a `file:` path to a text file, a missing image: 100, kept.
    let before = cz(&h);
    assert_eq!(run(&mut e, &mut h, picture("file:t.txt")), 100);
    assert_eq!(run(&mut e, &mut h, picture("image:none.png")), 100);
    assert_eq!(cz(&h), before);
    // E05: the container's file byte for byte, no extension added.
    let to = [4, 3, 0xD0, 0, (T - 128) as u8];
    let export = |field: u32, path: &str, opt: u32| {
        let mut s = st(132, opt | 1, 0, Some(path), None, &[]);
        s.raw[6..11].copy_from_slice(&to);
        s.raw[12..15].copy_from_slice(&[2, 1, field as u8]);
        s.raw[18..20].copy_from_slice(&[0, 1]);
        s
    };
    h.h.win.field = None;
    assert_eq!(run(&mut e, &mut h, export(C, "file:z1.png", 0)), 0);
    assert_eq!(std::fs::read(dir.join("z1.png")).unwrap(), png);
    assert_eq!(run(&mut e, &mut h, export(C, "file:z1b", 0)), 0);
    assert_eq!(std::fs::read(dir.join("z1b")).unwrap(), png);
    // E01: `é€a¶b` as UTF-16LE with a BOM, ¶ as CR, no line end.
    h.h.db.tables[0].records[0]
        .values
        .insert(NAME, "é€a\rb".into());
    assert_eq!(run(&mut e, &mut h, export(NAME, "file:e1.txt", 0)), 0);
    let e1 = [
        0xFF, 0xFE, 0xE9, 0x00, 0xAC, 0x20, 0x61, 0x00, 0x0D, 0x00, 0x62, 0x00,
    ];
    assert_eq!(std::fs::read(dir.join("e1.txt")).unwrap(), e1);
    // E02: a missing folder without « create folders »: 800, nothing.
    assert_eq!(run(&mut e, &mut h, export(NAME, "file:sub/e2.txt", 0)), 800);
    assert!(!dir.join("sub").exists());
    // E03: with it, the folder is made.
    assert_eq!(
        run(&mut e, &mut h, export(NAME, "file:sub/e3.txt", 0x200)),
        0
    );
    assert_eq!(std::fs::read(dir.join("sub/e3.txt")).unwrap(), e1);
    // E04: an empty field: the byte order mark only.
    h.h.db.tables[0].records[0].values.remove(&NAME);
    assert_eq!(run(&mut e, &mut h, export(NAME, "file:e6.txt", 0)), 0);
    assert_eq!(std::fs::read(dir.join("e6.txt")).unwrap(), [0xFF, 0xFE]);
}

/// SCR-24 v1.0 §2.2, §2.3, §2.5, §2.6 and SCR-25 v1.0 §2.2, §2.3, §2.5,
/// §2.6: Execute URL and Validate Scripts 4 (X01, X02); Close Popover 0
/// (X03); Install Plug-In File 1551 (P01); Save Records as JSONL with no
/// table 10 and no file (J01); Perform JavaScript without a web viewer
/// 116 (J01); Flush Web Viewer Cookies 0 (J02); Set Dictionary and
/// Execute SQL with no options 5 (S01, Q01).
#[test]
fn scr24_scr25_step_errors() {
    let mut h = host("scr25");
    let mut e = Engine::new(Vec::new());
    let dir = h.disk.folder.clone().unwrap();
    assert_eq!(run(&mut e, &mut h, Step::new(224)), 4);
    assert_eq!(run(&mut e, &mut h, Step::new(239)), 4);
    assert_eq!(run(&mut e, &mut h, st(239, 0, 0, None, None, &[])), 4);
    h.ui.clear();
    assert_eq!(run(&mut e, &mut h, Step::new(169)), 0);
    assert!(matches!(h.ui.as_slice(), [UiRequest::ClosePopover]));
    assert_eq!(run(&mut e, &mut h, Step::new(157)), 1551);
    let jsonl = st(
        225,
        0x5000,
        0,
        Some("file:j3.jsonl"),
        None,
        &["", "", "\"sys\""],
    );
    assert_eq!(run(&mut e, &mut h, jsonl), 10);
    assert!(!dir.join("j3.jsonl").exists());
    let js = st(175, 0, 0, None, None, &["\"wv\"", "\"f\""]);
    assert_eq!(run(&mut e, &mut h, js), 116);
    assert_eq!(run(&mut e, &mut h, Step::new(237)), 0);
    assert_eq!(run(&mut e, &mut h, Step::new(209)), 5);
    let mut uk = Step::new(209);
    uk.arg = 0x000D;
    assert_eq!(run(&mut e, &mut h, uk), 0);
    assert_eq!(run(&mut e, &mut h, st(117, 0x80, 0, None, None, &[])), 5);
}

/// SCR-24 v1.0 §2.8 (R01): Recover File without dialog writes
/// `rv Récupéré.fmp12` and `Recuperer.log` next to the source; with its
/// dialog it is refused as before.
#[test]
fn scr24_recover_file_without_dialog() {
    let mut h = host("recover");
    let mut e = Engine::new(Vec::new());
    let dir = h.disk.folder.clone().unwrap();
    let blank = include_bytes!("../../../fmp12/assets/blank.fmp12");
    std::fs::write(dir.join("rv.fmp12"), blank).unwrap();
    assert_eq!(
        run(
            &mut e,
            &mut h,
            st(95, 0x80, 0, Some("file:rv.fmp12"), None, &[])
        ),
        0
    );
    let out = std::fs::read(dir.join("rv Récupéré.fmp12")).unwrap();
    assert!(fmp12::File::from_bytes(out).is_ok());
    let log = std::fs::read_to_string(dir.join("Recuperer.log")).unwrap();
    assert!(log.starts_with('\u{FEFF}'), "{log}");
    assert!(log.contains("rv.fmp12"), "{log}");
    assert_eq!(std::fs::read(dir.join("rv.fmp12")).unwrap(), blank);
    assert_eq!(
        run(
            &mut e,
            &mut h,
            st(95, 0, 0, Some("file:rv.fmp12"), None, &[])
        ),
        3
    );
}

/// SCR-24 v1.0 §2.7, APP-15 §2.3.2: Save Records as Snapshot Link writes
/// the `.fmpsl` file of the found set (`01`) or the current record (`02`).
#[test]
fn scr24_save_records_as_snapshot_link() {
    let mut h = host("fmpsl");
    let mut e = Engine::new(Vec::new());
    let dir = h.disk.folder.clone().unwrap();
    h.h.win.host.file_path = "file:/C:/x/People.fmp12".into();
    assert_eq!(
        run(
            &mut e,
            &mut h,
            st(152, 0x200, 1, Some("file:s1.fmpsl"), None, &[])
        ),
        0
    );
    let x = std::fs::read_to_string(dir.join("s1.fmpsl")).unwrap();
    assert!(x.starts_with("<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<FPSL><UIState><UniversalPathList>filewin:/C:/x/People.fmp12"), "{x}");
    assert!(
        x.contains(&format!(
            "<Rows type=\"nativeIDList\" rowCount=\"4\" baseTableId=\"{T}\"><![CDATA[1-4]]></Rows>"
        )),
        "{x}"
    );
    assert!(
        x.ends_with("<Mode value=\"browseMode\"></Mode></UIState></FPSL>"),
        "{x}"
    );
    h.h.win.current = 2;
    assert_eq!(
        run(
            &mut e,
            &mut h,
            st(152, 0, 2, Some("file:s2.fmpsl"), None, &[])
        ),
        0
    );
    let x = std::fs::read_to_string(dir.join("s2.fmpsl")).unwrap();
    assert!(x.contains("rowCount=\"1\""), "{x}");
    assert!(x.contains("<![CDATA[3]]>"), "{x}");
    // A file without a path gets no link.
    h.h.win.host.file_path = String::new();
    let s = st(152, 0, 2, Some("file:s3.fmpsl"), None, &[]);
    assert_eq!(run(&mut e, &mut h, s), crate::files::FILE_WRITE);
    assert!(!dir.join("s3.fmpsl").exists());
}

/// Import Records [No dialog; Update matching records; Add remaining]
/// whose stored target is another table than the window's: the records of
/// that table (all of them: nothing has narrowed its found set) that match
/// are updated, the other rows are added; none is added twice.
#[test]
fn import_update_into_another_table_matches_its_records() {
    let mut h = host("othertable-update");
    let db = &mut h.h.db;
    let mut key = db.tables[0].fields[0].clone();
    (key.id, key.name) = (1, "Key".into());
    let mut pet = key.clone();
    (pet.id, pet.name) = (2, "Pet".into());
    let mut pets = engine::Table::new(131, "Pets", vec![key, pet]);
    for (k, p) in [("1", "Cat"), ("2", "Dog")] {
        let r = pets.new_record();
        pets.records[r].values = [(1, k.to_string()), (2, p.to_string())].into();
    }
    db.tables.push(pets);
    db.occurrences.push(fmp12::graph::TableOccurrence {
        id: 131,
        name: "Pets".into(),
        base_table: 131,
        ..Default::default()
    });
    let dir = h.disk.folder.clone().unwrap();
    std::fs::write(dir.join("pets.csv"), "1,Chat\r\n2,Chien\r\n3,Fish\r\n").unwrap();
    let mut imp = st(35, 0x80, 1, Some("file:pets.csv"), None, &[]);
    // Occurrence 131; update matching, add remaining; UTF-8; column 1
    // matches field 1, column 2 goes to field 2.
    let add = crate::io::import_opt::ADD_REMAINING;
    let k = vec![4, 3, 0xD0, 0, 3, 2, add, 5, 0, 2, 2, 1, 1, 2, 2, 1, 2, 0];
    imp.raw_params.kv.insert((vec![], 132), k);
    assert_eq!(run(&mut Engine::new(Vec::new()), &mut h, imp), 0);
    let pets = &h.h.db.tables[1].records;
    let pets: Vec<String> = (pets.iter())
        .map(|r| format!("{} {}", r.values[&1], r.values[&2]))
        .collect();
    assert_eq!(pets, ["1 Chat", "2 Chien", "3 Fish"]);
}

/// Export Field Contents of a container kept outside the file, whose file
/// was not read (it is not beside the database): nothing to export, so an
/// error, and the file already at the stored path stays.
#[test]
fn export_field_contents_of_an_unread_outside_file_writes_nothing() {
    const DOC: u32 = 90;
    let mut h = host("efc-outside");
    let db = &mut h.h.db;
    let mut f = db.tables[0].fields.last().unwrap().clone();
    (f.id, f.name, f.data_type) = (DOC, "Doc".into(), fmp12::schema::DataType::Container);
    db.tables[0].fields.push(f);
    let file = Value::Container(calc::value::Container {
        name: "doc.txt".into(),
        data: b"contents".to_vec(),
        ..Default::default()
    });
    let raw = db.store_value(T, DOC, &file);
    for r in db.tables[0].records.iter_mut() {
        r.values.insert(DOC, raw.clone());
    }
    let dir = h.disk.folder.clone().unwrap();
    let mut ef = st(132, 0, 0, Some("file:out.bin"), None, &[]);
    ef.raw[6..11].copy_from_slice(&[4, 3, 0xD0, 0, (T - 128) as u8]);
    ef.raw[12..15].copy_from_slice(&[2, 1, DOC as u8]);
    ef.raw[18..20].copy_from_slice(&[0, 1]);
    let mut e = Engine::new(Vec::new());
    // The file read: exported byte for byte.
    assert_eq!(run(&mut e, &mut h, ef.clone()), 0);
    assert_eq!(std::fs::read(dir.join("out.bin")).unwrap(), b"contents");
    // Kept outside (REC-08 §2.3), and its file not found when the database
    // was opened.
    for c in h.h.db.tables[0].containers.values_mut() {
        *c = fmp12::containers::Stored::new_open("doc.txt", "doc.txt", "S/Doc/", vec![1]);
        c.external_data = None;
    }
    let code = run(&mut e, &mut h, ef);
    let there = std::fs::read(dir.join("out.bin")).unwrap();
    assert_eq!(
        (code != 0, String::from_utf8_lossy(&there).as_ref()),
        (true, "contents")
    );
}

/// A variable after a path prefix (`file:$$p`) is replaced by its value, as
/// a variable alone is. (That FileMaker reads this form so is not in a
/// spec: IO-06 lists `$Variable` alone among the examples.)
#[test]
fn a_variable_after_a_path_prefix_is_replaced() {
    let mut h = host("prefixed-variable");
    let mut e = Engine::new(Vec::new());
    let dir = h.disk.folder.clone().unwrap();
    let key = ("$$p".to_string(), 1);
    // Export Field Contents [People::Name] to the stored path.
    let export = |path: &str| {
        let mut ef = st(132, 0, 0, Some(path), None, &[]);
        ef.raw[6..11].copy_from_slice(&[4, 3, 0xD0, 0, (T - 128) as u8]);
        ef.raw[12..15].copy_from_slice(&[2, 1, NAME as u8]);
        ef.raw[18..20].copy_from_slice(&[0, 1]);
        ef
    };
    // The variable alone.
    e.session
        .globals
        .insert(key.clone(), Value::text("file:alone.txt"));
    assert_eq!(run(&mut e, &mut h, export("$$p")), 0);
    assert!(dir.join("alone.txt").exists());
    // After the prefix.
    e.session.globals.insert(key, Value::text("report.txt"));
    assert_eq!(run(&mut e, &mut h, export("file:$$p")), 0);
    let mut made: Vec<String> = std::fs::read_dir(&dir)
        .unwrap()
        .map(|f| f.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    made.sort();
    assert_eq!(made, ["alone.txt", "report.txt"]);
}

/// Rename File on a file outside the database's folder: once the user has
/// agreed (to the file, and at most to its new name), the file is renamed.
#[test]
fn rename_file_outside_the_folder_ends_once_allowed() {
    let mut h = host("ren");
    let out = folder("ren-out");
    std::fs::write(out.join("a.txt"), "x").unwrap();
    let fm = format!(
        "/{}",
        out.join("a.txt").to_string_lossy().replace('\\', "/")
    );
    let fm = fm.replacen("//", "/", 1);
    let mut e = Engine::new(Vec::new());
    let s = st(RENAME_FILE, 0x4000, 0, Some(&fm), None, &["\"b.txt\""]);
    let mut run = e.start_step(&mut h, &s);
    let (mut answer, mut asked) = (Answer::Start, 0);
    let o = loop {
        match run.resume(&mut e, &mut h, answer) {
            Status::Finished(o) => break o,
            // Allow, each time; five times is already three too many.
            Status::Suspended(Suspend::Ui(UiRequest::ConfirmFile { .. })) if asked < 5 => {
                asked += 1;
                answer = Answer::Continue;
            }
            st => panic!("allowed {asked} times ({:?}), then {st:?}", h.asked),
        }
    };
    assert_eq!(o.last_error, 0);
    assert!(out.join("b.txt").exists());
    let _ = std::fs::remove_dir_all(&out);
}

/// Rename File outside the folder to a name that differs at each
/// evaluation: each path is agreed to once, and the file gets the name the
/// user saw.
#[test]
fn rename_file_keeps_the_name_agreed_to() {
    let mut h = host("ren-uuid");
    let out = folder("ren-uuid-out");
    std::fs::write(out.join("a.txt"), "x").unwrap();
    let fm = out.join("a.txt").to_string_lossy().replace('\\', "/");
    let fm = format!("/{}", fm.trim_start_matches('/'));
    let s = st(RENAME_FILE, 0x4000, 0, Some(&fm), None, &["Get ( UUID )"]);
    assert_eq!(run(&mut Engine::new(Vec::new()), &mut h, s), 0);
    let asked = h.asked.clone();
    assert_eq!((asked.len(), &asked[0]), (2, &fm));
    let to = asked[1].rsplit('/').next().unwrap();
    assert!(out.join(to).exists(), "{asked:?}");
    let _ = std::fs::remove_dir_all(&out);
}

/// A prefixed name whose variable has no value stays the file's name, and
/// a value's own prefix wins.
#[test]
fn prefixed_variables_without_a_value() {
    let mut e = Engine::new(Vec::new());
    e.session
        .globals
        .insert(("$$p".into(), 1), Value::text("file:a.txt"));
    let f = crate::bare_frame(1);
    let paths = |p: &str| e.paths(&f, &st(132, 0, 0, Some(p), None, &[]));
    assert_eq!(paths("file:$$none"), ["file:$$none"]);
    assert_eq!(paths("image:$$p"), ["file:a.txt"]);
}

/// ERR-D1 R18, SCR-D1 R33: Rename File never writes over what has the new
/// name, and a file step's error does not revert the open transaction.
#[test]
fn rename_file_keeps_what_has_the_name() {
    let mut h = host("ren-taken");
    let dir = h.disk.folder.clone().unwrap();
    for (n, text) in [("a.txt", "a"), ("b.txt", "b")] {
        std::fs::write(dir.join(n), text).unwrap();
    }
    std::fs::create_dir(dir.join("sub")).unwrap();
    let mut e = Engine::new(Vec::new());
    let mut rename = |h: &mut FileHost, from: &str, to: &str| {
        let s = st(RENAME_FILE, 0x4000, 0, Some(from), None, &[to]);
        run(&mut e, h, s)
    };
    assert_eq!(rename(&mut h, "file:a.txt", "\"b.txt\""), 300);
    assert_eq!(rename(&mut h, "file:a.txt", "\"sub\""), 300);
    assert_eq!(rename(&mut h, "file:a.txt", "\"\""), 300);
    assert_eq!(rename(&mut h, "file:none.txt", "\"\""), 100);
    if cfg!(windows) {
        assert_eq!(rename(&mut h, "file:a.txt", "\"a?b.txt\""), 5);
    }
    let read = |n: &str| std::fs::read_to_string(dir.join(n)).unwrap_or_default();
    assert_eq!((read("a.txt"), read("b.txt")), ("a".into(), "b".into()));
    assert_eq!(rename(&mut h, "file:a.txt", "\"c.txt\""), 0);
    assert_eq!((read("a.txt"), read("c.txt")), (String::new(), "a".into()));

    let taken = st(
        RENAME_FILE,
        0x4000,
        0,
        Some("file:c.txt"),
        None,
        &["\"b.txt\""],
    );
    let steps = vec![
        step(id::OPEN_TRANSACTION, StepParams::None),
        set_field(NAME, "\"Zoe\""),
        taken,
        step(id::COMMIT_TRANSACTION, StepParams::None),
    ];
    let o = Engine::new(vec![script(1, steps)]).perform(&mut h, 1, None);
    assert_eq!((o.last_error, h.h.names()[0].as_str()), (0, "Zoe"));
}

/// SCR-D3: Export Field Contents of an empty container: 10, and the file
/// there stays; an empty text writes its two bytes.
#[test]
fn an_empty_container_is_not_exported() {
    const DOC: u32 = 90;
    let mut h = host("efc-empty");
    let db = &mut h.h.db;
    let mut f = db.tables[0].fields.last().unwrap().clone();
    (f.id, f.name, f.data_type) = (DOC, "Doc".into(), fmp12::schema::DataType::Container);
    db.tables[0].fields.push(f);
    let dir = h.disk.folder.clone().unwrap();
    std::fs::write(dir.join("out.bin"), "kept").unwrap();
    for (field, path, code, there) in [
        (DOC, Some("file:out.bin"), 10, &b"kept"[..]),
        // Without a path no file is asked for.
        (DOC, None, 10, b"kept"),
        (CITY, Some("file:out.bin"), 0, b"\xFF\xFE"),
    ] {
        h.h.db.tables[0].records[0].values.remove(&CITY);
        let mut ef = st(132, 0, 0, path, None, &[]);
        ef.raw[6..11].copy_from_slice(&[4, 3, 0xD0, 0, (T - 128) as u8]);
        ef.raw[12..15].copy_from_slice(&[2, 1, field as u8]);
        ef.raw[18..20].copy_from_slice(&[0, 1]);
        assert_eq!(run(&mut Engine::new(Vec::new()), &mut h, ef), code);
        assert!(h.ui.is_empty(), "{:?}", h.ui);
        assert_eq!(std::fs::read(dir.join("out.bin")).unwrap(), there);
    }
}

/// IOX-D1 R28: a DBF's names are no record, whatever the step stores.
/// IOX-D1 R7, ERR-D1 R25: a grouped export of records that are not
/// sorted has them all; one without a field left writes nothing.
#[test]
fn dbf_names_and_unsorted_groups() {
    let mut h = host("dbf-groups");
    let dir = h.disk.folder.clone().unwrap();
    let mut e = Engine::new(Vec::new());
    let to = [4, 3, 0xD0, 0, (T - 128) as u8];
    let export = |by: bool, path: &str| {
        let mut s = st(36, 0x80, 0, Some(path), None, &[]);
        let mut b = vec![0, 1];
        b.extend(to);
        b.extend([2, 1, NAME as u8, 0, 1]);
        match by {
            true => b.extend([&to[..], &[2, 1, CITY as u8, 0, 1]].concat()),
            false => b.extend([2, 1, 0, 2, 1, 0, 0, 1]),
        }
        // Group by City, ticked.
        b.extend([0, 1]);
        b.extend(to);
        b.extend([2, 1, CITY as u8, 0, 1, 1, 0, 4, 1]);
        s.raw_params.kv.insert((vec![], 133), b);
        s
    };
    let r = &mut h.h.db.tables[0].records;
    for r in r.iter_mut() {
        r.values.insert(CITY, "Nice".into());
    }
    assert_eq!(run(&mut e, &mut h, export(false, "file:out.dbf")), 0);
    assert_eq!(run(&mut e, &mut h, export(true, "file:out.dbf")), 410);
    let dbf = std::fs::read(dir.join("out.dbf")).unwrap();
    let o = engine::import::Options {
        format: engine::export::Format::Dbf,
        ..Default::default()
    };
    let rows = engine::import::read_source(&o, &dbf).unwrap();
    assert_eq!(rows, [["NAME"], ["Ann"], ["Bob"], ["Cid"], ["Dee"]]);
    // Key 135: FFFF, no names row.
    let mut imp = st(35, 0x80, 1, Some("file:out.dbf"), None, &[]);
    let mut b = to.to_vec();
    b.extend([0, 2, 5, 0, 1, 2, 1, NAME as u8, 0]);
    imp.raw_params.kv.insert((vec![], 132), b);
    let names = vec![0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 1, 0x53];
    for names in [names, vec![0, 0, 0xFF, 0xFF, 0xFF, 0xFF, 1, 0x53]] {
        let mut s = imp.clone();
        s.raw_params.kv.insert((vec![], 135), names);
        assert_eq!(run(&mut e, &mut h, s), 0);
        assert_eq!(h.h.names(), ["Ann", "Bob", "Cid", "Dee"]);
    }
}

/// SCR-D7 R8 to R10: ranges, JSON and the layout of Go to List of Records.
#[test]
fn go_to_list_reads_ranges_json_and_layouts() {
    let mut h = host("list-ranges");
    // Records 1 to 10; another occurrence of the table, with its layout.
    for _ in 4..10 {
        h.h.db.tables[0].new_record();
    }
    for (i, r) in h.h.db.tables[0].records.iter_mut().enumerate() {
        r.id = i as u32 + 1;
    }
    let mut o = h.h.db.occurrences[0].clone();
    (o.id, o.name) = (T + 7, "Others".into());
    h.h.db.occurrences.push(o);
    let mut l = h.h.db.layouts[0].clone();
    (l.id, l.name, l.table_occurrence) = (77, "Others".into(), u64::from(T + 7));
    h.h.db.layouts.push(l);
    let first = h.h.win.layout;
    let mut e = Engine::new(Vec::new());
    let mut go = |h: &mut FileHost, list: &str, layout: &str, options: u32, arg: u16| {
        let calcs = ["", "", "", "", "", layout, "", list];
        let s = st(GO_TO_LIST_OF_RECORDS, options, arg, None, None, &calcs);
        let code = run(&mut e, h, s);
        (
            code,
            h.h.win.found.iter().map(|r| r + 1).collect::<Vec<_>>(),
        )
    };
    for (list, code, found) in [
        ("1-4", 0, &[1, 2, 3, 4][..]),
        ("3¶1¶3¶5-6", 0, &[3, 1, 5, 6]),
        (" 3 - 5 ¶", 0, &[3, 4, 5]),
        ("2abc", 0, &[2]),
        ("9-4000000000", 101, &[9, 10]),
        ("2¶¶3", 101, &[2, 3]),
        ("-2", 101, &[1, 2]),
        ("1--5¶2", 0, &[2]),
        ("5-3¶2", 0, &[2]),
        ("[1,\\\"3-4\\\",{\\\"recordId\\\":6}]", 0, &[1, 3, 4, 6]),
        ("[2,3.0,-1,\\\"abc\\\",true]", 101, &[2]),
        ("[2,{\\\"id\\\":1}]", 0, &[2]),
        ("[1¶2", 0, &[1, 2]),
        ("[]", 401, &[]),
        ("4-3", 401, &[]),
    ] {
        let got = go(&mut h, &format!("\"{list}\""), "", 0x4002, 1);
        assert_eq!(got, (code, found.to_vec()), "{list}");
    }
    // The record shown stays the current one when it is in the list.
    go(&mut h, "\"1-9\"", "", 0x4002, 1);
    h.h.win.current = 4;
    go(&mut h, "\"2¶5\"", "", 0x4002, 1);
    assert_eq!(h.h.win.current, 1);
    // A layout that is not there, or no record: all stays as it was.
    let kept = vec![2, 5];
    let zz = go(&mut h, "\"1\"", "\"zz\"", 0x400A, 3);
    assert_eq!(zz, (105, kept.clone()));
    let none = go(&mut h, "\"99\"", "\"Others\"", 0x400A, 3);
    assert_eq!((none, h.h.win.layout), ((401, kept.clone()), first));
    let none = go(&mut h, "\"99\"", "\"Others\"", 0x2_400A, 3);
    assert_eq!((none, h.h.win.layout), ((401, kept), first));
    // By name, then by number, in a new window.
    let there = go(&mut h, "\"7¶6\"", "\"Others\"", 0x400A, 3);
    assert_eq!((there, h.h.win.layout), ((0, vec![7, 6]), 77));
    let id = h.h.win.id;
    let there = go(&mut h, "\"3\"", "1", 0x2_400A, 4);
    assert_eq!((there, h.h.win.layout), ((0, vec![3]), first));
    assert_ne!(h.h.win.id, id);
    assert_eq!((e.windows.len(), e.windows[0].layout), (1, 77));
    assert_eq!(*e.windows[0].found, [6, 5]);
}

/// SCR-D1 R21 to R25: the variables of a path.
#[test]
fn variables_anywhere_in_a_path() {
    let mut e = Engine::new(Vec::new());
    for (name, rep, v) in [
        ("$$dir", 1, "out"),
        ("$$name", 1, "a.txt"),
        ("$$name", 2, "b.txt"),
        ("$$name.txt", 1, "long"),
        ("$$empty", 1, ""),
        ("$$two", 1, "a.txt\rfile:b.txt"),
    ] {
        e.session.globals.insert((name.into(), rep), Value::text(v));
    }
    let f = crate::bare_frame(1);
    let paths = |p: &str| expand(&e.session.globals, &f, p);
    for (p, want) in [
        ("file:$$dir/$$name", &["file:out/a.txt"][..]),
        ("file:/C:/data/$$NAME", &["file:/C:/data/a.txt"]),
        ("file:$$name[2]", &["file:b.txt"]),
        ("file:$$name[9]", &["file:$$name[9]"]),
        ("file:$$name.txt", &["file:long"]),
        ("file:ab$$name", &["file:ab$$name"]),
        ("file:$$dir/$$zz", &["file:out/$$zz"]),
        ("file:$$dir$$empty/$$empty", &["file:$$dir$$empty/"]),
        ("file:$$empty", &["file:"]),
        ("$$empty", &[]),
        ("$$zz", &["$$zz"]),
        ("file:$$two", &["file:a.txt", "file:b.txt"]),
        ("file: a.txt", &["file: a.txt"]),
    ] {
        assert_eq!(paths(p), want, "{p}");
    }
    // As the step stores it.
    let s = st(132, 0, 0, Some("file:$$dir/$$name"), None, &[]);
    assert_eq!(e.paths(&f, &s), ["file:out/a.txt"]);
}
